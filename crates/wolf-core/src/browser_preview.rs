//! The lazily-started, loopback-only HTTP server behind
//! [`crate::api::WolfCore::open_in_browser`].
//!
//! One server per [`crate::api::WolfCore`]. It binds
//! `127.0.0.1:0` — a random OS-assigned port, LOOPBACK ONLY, never `0.0.0.0` (a
//! hard security requirement) — and serves the pinned document and the files it
//! links from a root (the project root, `getcwd()`, falling back to the pinned
//! file's parent directory), so relative links in the rendered Markdown resolve in
//! URL space. The server is hand-rolled HTTP/1.1 on the core's existing tokio
//! runtime (only tokio's `net` and `time` features; NO HTTP-server crate), honoring
//! the crate's one hard rule (no GUI toolkit in the dependency tree). Its rules are
//! `specs/preview-trust.md`, section 6.
//!
//! It answers only a request carrying one `Host` header equal to its own
//! `127.0.0.1:<port>`; any other gets `403 Forbidden`. Every route sits under
//! `<prefix>`, `/` plus [`TOKEN_BYTES`] random bytes in hex drawn at [`spawn`], which
//! the URL [`BrowserPreview::url`] returns carries; a path without it is `404`.
//!
//! Routes (`root` = the server's canonical root; `relpath` = the pinned file's
//! root-relative path):
//!   * `GET <prefix>/` — 302-redirects to `<prefix>/<relpath>` (or, when `relpath` is
//!     empty, as for an unnamed buffer, renders the pinned buffer live in place).
//!   * `GET <prefix>/<relpath>` (the PINNED file) — [`crate::nvim::render_source_html`]
//!     of the pinned buffer, with an injected auto-reload `<script>` (see
//!     [`reload_script`]) that polls `GET <prefix>/tick` every second and calls
//!     `location.reload()` when the buffer's `changedtick` advances past the
//!     render-time baseline. It is the one script [`crate::markdown::PREVIEW_CSP`]
//!     admits, by hash. This is the ONLY live page, and it is served at its own path
//!     even when that path has a dot segment.
//!   * `GET <prefix>/<other.md>` (a linked Markdown file under `root`) — a STATIC
//!     snapshot rendered from DISK via [`crate::markdown::render_html`], with NO
//!     reload script (`tick` tracks only the pinned buffer).
//!   * `GET <prefix>/<asset>` (an image or font under `root`, of a type
//!     [`content_type_for`] names) — the RAW bytes. The write path is `Vec<u8>`
//!     end-to-end so binary assets are never lossily transcoded.
//!   * `GET <prefix>/tick` — the pinned buffer's current `changedtick`
//!     ([`crate::render::Snapshot::markdown_ticks`]) as plain text.
//!   * anything else — `404 Not Found`: a file of any other type, a path with a
//!     segment starting with `.` (in the request, or below `root` once canonical),
//!     a target that escapes `root` (the path-traversal guard, a hard security
//!     requirement), and every file at all when the target has no root
//!     ([`Target::root`] is `None`).
//!
//! Every framed response carries [`crate::markdown::PREVIEW_CSP`] as a
//! `Content-Security-Policy` header, so an SVG opened as a page runs no script. The
//! server stops once it has accepted no connection and had no re-point for
//! [`IDLE_TIMEOUT`] (or `WOLF_BROWSER_PREVIEW_IDLE_MS`, read at [`spawn`]).
//!
//! The pinned target is an [`Arc<Mutex<Target>>`]: each `open_in_browser` STORES a
//! fresh [`Target`] (via [`BrowserPreview::set_target`]) and returns the
//! root-relative URL, so the server re-points on each invocation but does not
//! live-follow between them.

use std::fmt::Write as _;
use std::io::{self, Read};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio::task::AbortHandle;

use crate::highlight_cache::HighlightCache;
use crate::input::Nvim;
use crate::nvim::render_source_html;
use crate::open_channel::ACCEPT_BACKOFF;
use crate::render::SharedSnapshot;

/// Cap on the request head we read before parsing (a GET request line + headers
/// is tiny; anything larger is malformed or hostile, so we stop reading).
const MAX_HEAD_BYTES: usize = 8 * 1024;

/// How long the server runs with no accepted connection and no re-point before its
/// accept loop returns and the port closes. [`IDLE_ENV`] overrides it.
const IDLE_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// The environment variable that overrides [`IDLE_TIMEOUT`], in milliseconds, read once
/// at [`spawn`]. An unset, unparsable or zero value keeps the default.
const IDLE_ENV: &str = "WOLF_BROWSER_PREVIEW_IDLE_MS";

/// How many random bytes the URL's path prefix carries, hex-encoded, so a local process
/// that finds the port cannot name a file.
const TOKEN_BYTES: usize = 16;

/// The pinned target the loopback server serves: the source buffer to render
/// live, the canonical root the static site is served from, and the pinned file's
/// absolute path plus its root-relative URL path.
///
/// Rebuilt by [`build_target`] on each `open_in_browser` and swapped in via
/// [`BrowserPreview::set_target`].
#[derive(Clone)]
pub(crate) struct Target {
    /// The PINNED Markdown source buffer the server re-renders live at `<prefix>/<relpath>`.
    pub bufnr: i64,
    /// The canonical root the static site is served from (the traversal guard's
    /// containment boundary). `None` when no root resolves: only the pinned buffer
    /// is then served.
    pub root: Option<PathBuf>,
    /// The pinned file's canonical absolute path (empty for an unnamed buffer).
    pub pinned_abs: PathBuf,
    /// The pinned file's `/`-joined path relative to `root` (empty when the buffer
    /// is unnamed, there is no root, or the pinned path is not under `root`).
    pub pinned_relpath: String,
}

/// What every connection of one server shares: the RPC handle, snapshot and core's
/// code-block highlight cache it renders from, the pinned target, and the `Host` and
/// path prefix it answers.
struct Server {
    nvim: Nvim,
    snapshot: SharedSnapshot,
    highlights: HighlightCache,
    target: Arc<Mutex<Target>>,
    /// The one `Host` header value answered: `127.0.0.1:<port>`.
    host: String,
    /// `/` and the hex token every served path starts with.
    prefix: String,
}

/// A loopback preview server: its bound port and path prefix, the pinned target,
/// its last activity, and a handle on the accept loop.
///
/// Owned by [`crate::api::WolfCore`] so it outlives any single `open_in_browser`
/// call; dropping the core's runtime cancels the accept task.
pub struct BrowserPreview {
    /// The OS-assigned loopback port the server is listening on.
    port: u16,
    /// `/` and the hex token every served path starts with.
    prefix: String,
    /// The PINNED target the server serves. Behind a `Mutex` so `open_in_browser`
    /// can re-point it; the accept loop clones it out under a SHORT lock (never
    /// held across an `.await`).
    target: Arc<Mutex<Target>>,
    /// The last accepted connection or re-point, from which the idle period runs.
    activity: Arc<Mutex<Instant>>,
    /// The accept loop, read by [`BrowserPreview::is_running`]. It ends by itself
    /// once idle, and the core runtime's drop cancels it.
    task: AbortHandle,
}

impl BrowserPreview {
    /// The loopback port the server is listening on (the `<port>` of
    /// `http://127.0.0.1:<port>/`).
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The URL of `relpath` on this server, `http://127.0.0.1:<port><prefix>/<relpath>`,
    /// with `relpath` percent-encoded; an empty `relpath` gives the prefix's `/`.
    pub(crate) fn url(&self, relpath: &str) -> String {
        format!(
            "http://127.0.0.1:{}{}/{}",
            self.port,
            self.prefix,
            encode_url_path(relpath)
        )
    }

    /// Whether the accept loop still runs: `false` once it stopped idle, after
    /// which the server answers nothing and must be replaced.
    pub(crate) fn is_running(&self) -> bool {
        !self.task.is_finished()
    }

    /// Re-points the server at `target` and renews its idle period (a short-lived
    /// lock; no coordination with the accept loop needed — each connection clones
    /// the current target out).
    pub(crate) fn set_target(&self, target: Target) {
        *self.target.lock() = target;
        *self.activity.lock() = Instant::now();
    }
}

/// Starts the loopback preview server on `runtime`, pinned initially at `initial`.
///
/// Binds `127.0.0.1:0` (loopback only, random port), reads the assigned port back
/// from `local_addr()`, draws the path prefix, and spawns the accept loop on
/// `runtime`. `nvim` is a clone of the captive Neovim RPC handle (see
/// [`crate::nvim::NvimProcess::handle`]) used to re-render the pinned buffer;
/// `snapshot` supplies the live `changedtick`; `highlights` is the core's code-block
/// highlight cache, shared with the in-app preview. A bind failure, or a failure to
/// read the system's random source, is surfaced as an [`io::Error`] (the caller logs
/// it and returns no URL).
pub(crate) fn spawn(
    runtime: &Runtime,
    nvim: Nvim,
    snapshot: SharedSnapshot,
    initial: Target,
    highlights: HighlightCache,
) -> io::Result<BrowserPreview> {
    // Loopback ONLY, random port. NEVER 0.0.0.0.
    let listener = runtime.block_on(async { TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await })?;
    let port = listener.local_addr()?.port();
    let idle = idle_timeout();
    let prefix = format!("/{}", random_token()?);

    let target = Arc::new(Mutex::new(initial));
    let activity = Arc::new(Mutex::new(Instant::now()));
    let server = Arc::new(Server {
        nvim,
        snapshot,
        highlights,
        target: target.clone(),
        host: format!("{}:{port}", Ipv4Addr::LOCALHOST),
        prefix: prefix.clone(),
    });
    let handle = runtime.spawn(accept_loop(listener, server, activity.clone(), idle));
    let task = handle.abort_handle();

    Ok(BrowserPreview {
        port,
        prefix,
        target,
        activity,
        task,
    })
}

/// The idle period: [`IDLE_ENV`] in milliseconds when it is set to a positive
/// integer, else [`IDLE_TIMEOUT`].
fn idle_timeout() -> Duration {
    std::env::var(IDLE_ENV)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&ms| ms > 0)
        .map_or(IDLE_TIMEOUT, Duration::from_millis)
}

/// [`TOKEN_BYTES`] bytes of `/dev/urandom` in lowercase hex. The system's random
/// source, so the token cannot be worked out from the time the server started.
fn random_token() -> io::Result<String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let mut hex = String::with_capacity(2 * TOKEN_BYTES);
    for b in bytes {
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

/// Accepts connections, spawning a per-connection [`handle_conn`] task, until
/// `idle` passes with no accepted connection and no re-point; returning drops the
/// listener, so the port then refuses. A failed accept is logged and the loop waits
/// [`ACCEPT_BACKOFF`] before it accepts again, never tearing the server down.
async fn accept_loop(
    listener: TcpListener,
    server: Arc<Server>,
    activity: Arc<Mutex<Instant>>,
    idle: Duration,
) {
    loop {
        let quiet = activity.lock().elapsed();
        if quiet >= idle {
            tracing::info!("browser preview stopped after {idle:?} with no request");
            return;
        }
        match tokio::time::timeout(idle - quiet, listener.accept()).await {
            Ok(Ok((stream, _addr))) => {
                *activity.lock() = Instant::now();
                tokio::spawn(handle_conn(stream, server.clone()));
            }
            Ok(Err(e)) => {
                tracing::warn!("browser preview accept failed: {e}");
                tokio::time::sleep(ACCEPT_BACKOFF).await;
            }
            // Checked again at the top, since a re-point may have renewed the period.
            Err(_elapsed) => {}
        }
    }
}

/// Serves one HTTP/1.1 request: reads the head, refuses a foreign `Host`, routes
/// on the parsed target, and writes the response (best-effort; a broken pipe is
/// ignored).
async fn handle_conn(mut stream: TcpStream, server: Arc<Server>) {
    let Some(head) = read_head(&mut stream).await else {
        return;
    };

    let response = if host_matches(&head, &server.host) {
        match parse_request_target(&head) {
            Some(raw_target) => route(raw_target, &server).await,
            None => not_found_response(),
        }
    } else {
        forbidden_response()
    };

    let _ = stream.write_all(&response).await;
    let _ = stream.flush().await;
}

/// Whether the request `head` carries exactly one `Host` header (its name in any
/// case) whose trimmed value is `host`. A page whose name an attacker rebinds to
/// `127.0.0.1` sends its own name here, so this is what keeps it out.
fn host_matches(head: &str, host: &str) -> bool {
    let mut values = head
        .lines()
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.trim());
    matches!((values.next(), values.next()), (Some(value), None) if value == host)
}

/// Routes a parsed request `raw_target` to a framed `Vec<u8>` response.
///
/// The pinned [`Target`] is cloned out of the lock and the guard is DROPPED before
/// any `.await` — locking a `parking_lot::Mutex` across an await point can deadlock
/// a concurrent [`BrowserPreview::set_target`] and is flagged by
/// `clippy::await_holding_lock`.
async fn route(raw_target: &str, server: &Server) -> Vec<u8> {
    let Some(rest) = raw_target
        .strip_prefix(server.prefix.as_str())
        .filter(|rest| rest.starts_with('/'))
    else {
        return not_found_response();
    };

    // `tick` reads only the pinned bufnr; keep the lock SHORT and release it here.
    if rest == "/tick" {
        let bufnr = server.target.lock().bufnr;
        let tick = current_tick(&server.snapshot, bufnr);
        return http_response("200 OK", "text/plain; charset=utf-8", &tick.to_string());
    }

    // Clone the target out and drop the guard BEFORE any `.await`.
    let Target {
        bufnr,
        root,
        pinned_abs,
        pinned_relpath,
    } = server.target.lock().clone();

    // `/` -> render the pinned buffer live when it is unnamed (empty relpath),
    // else redirect to its root-relative URL.
    if rest == "/" {
        if pinned_relpath.is_empty() {
            return render_pinned_live(&server.nvim, &server.snapshot, bufnr, &server.highlights)
                .await;
        }
        let location = format!("{}/{}", server.prefix, encode_url_path(&pinned_relpath));
        return redirect_response(&location);
    }

    // The pinned file itself is served live (matched on its stored relpath), before
    // the dot rule, so a pinned `.github/README.md` is still served.
    let no_query = rest.split(['?', '#']).next().unwrap_or("");
    let rel = percent_decode(no_query.trim_start_matches('/'));
    if !pinned_relpath.is_empty() && rel == pinned_relpath {
        return render_pinned_live(&server.nvim, &server.snapshot, bufnr, &server.highlights).await;
    }
    if has_dot_segment(&rel) {
        return not_found_response();
    }

    // Everything else resolves against the root (with the traversal guard).
    let Some(root) = root else {
        return not_found_response();
    };
    let Some(path) = resolve_path(&root, rest) else {
        return not_found_response();
    };
    // Defensive: the pinned file reached by any other URL form is still live.
    if !pinned_abs.as_os_str().is_empty() && path == pinned_abs {
        return render_pinned_live(&server.nvim, &server.snapshot, bufnr, &server.highlights).await;
    }
    if is_markdown_path(&path) {
        match std::fs::read_to_string(&path) {
            Ok(src) => {
                let html = crate::markdown::render_html(
                    &src,
                    crate::markdown::PreviewTheme::Default,
                    crate::markdown::WidthMode::Capped,
                );
                http_response("200 OK", "text/html; charset=utf-8", &html)
            }
            Err(_) => not_found_response(),
        }
    } else if let Some(content_type) = content_type_for(&path) {
        match std::fs::read(&path) {
            Ok(bytes) => http_response_bytes("200 OK", content_type, &bytes),
            Err(_) => not_found_response(),
        }
    } else {
        not_found_response()
    }
}

/// Whether any `/`-separated segment of `path` starts with `.`: `.git`, `.env`, `.`
/// and `..` alike. It splits the string because `Path::components` drops a `.`.
fn has_dot_segment(path: &str) -> bool {
    path.split('/').any(|segment| segment.starts_with('.'))
}

/// Renders the pinned source buffer `bufnr` live (with the injected auto-reload
/// script), falling back to [`fallback_page`] on a render error.
async fn render_pinned_live(
    nvim: &Nvim,
    snapshot: &SharedSnapshot,
    bufnr: i64,
    highlights: &HighlightCache,
) -> Vec<u8> {
    let tick = current_tick(snapshot, bufnr);
    let capped = crate::markdown::WidthMode::Capped;
    let body = match render_source_html(nvim, bufnr, capped, highlights).await {
        Ok(html) => render_page(&html, tick),
        Err(e) => {
            tracing::warn!("browser preview render_source_html({bufnr}) failed: {e}");
            fallback_page(tick)
        }
    };
    http_response("200 OK", "text/html; charset=utf-8", &body)
}

/// Reads the request head into a `String`, stopping at the `\r\n\r\n` header
/// terminator, at EOF, or once [`MAX_HEAD_BYTES`] is exceeded. Returns `None` if
/// nothing could be read.
async fn read_head(stream: &mut TcpStream) -> Option<String> {
    let mut buf: Vec<u8> = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() >= MAX_HEAD_BYTES {
            break;
        }
    }
    if buf.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Reads the pinned buffer's live `changedtick` from the snapshot
/// ([`crate::render::Snapshot::markdown_ticks`]), `0` until a `wolf_markdown_dirty` for it
/// lands, which the pin sends at once. The read guard is dropped before the caller `.await`s a render.
fn current_tick(snapshot: &SharedSnapshot, bufnr: i64) -> u64 {
    snapshot
        .read()
        .markdown_ticks
        .get(&bufnr)
        .copied()
        .unwrap_or(0)
}

/// Extracts the request target from a raw HTTP request head, or `None` for a
/// non-`GET` or malformed request. Parses only the first line
/// (`GET <target> HTTP/1.1`); the target is the second whitespace-delimited field.
fn parse_request_target(request: &str) -> Option<&str> {
    let first_line = request.lines().next()?;
    let mut parts = first_line.split_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    parts.next()
}

/// Injects the auto-reload [`reload_script`] immediately before the single
/// `</body>` of the rendered document (via `replacen(…, 1)`, so a stray later
/// `</body>` in content is untouched). If the document has no `</body>`, the page
/// is returned unchanged.
fn render_page(html: &str, tick: u64) -> String {
    let script = reload_script(tick);
    html.replacen("</body>", &format!("{script}</body>"), 1)
}

/// The text of the live-reload `<script>`: polls `GET <prefix>/tick` every 1000ms with
/// `fetch(..., {cache:'no-store'})`, `parseInt`s the reply, and calls
/// `location.reload()` when it is a number that differs from the render-time
/// `baseline`, read from the element's `data-wolf-tick`. The prefix is the first segment
/// of the page's `location.pathname`. A fetch error is swallowed so polling continues.
///
/// The text is constant so that the one `script-src` hash of
/// [`crate::markdown::PREVIEW_CSP`] admits it: editing a byte of it means re-hashing it there.
const RELOAD_SCRIPT: &str = "\n\
     (function() {\n\
     var baseline = parseInt(document.currentScript.dataset.wolfTick, 10);\n\
     setInterval(function() {\n\
     fetch('/' + location.pathname.split('/')[1] + '/tick', { cache: 'no-store' })\n\
     .then(function(r) { return r.text(); })\n\
     .then(function(t) {\n\
     var n = parseInt(t, 10);\n\
     if (!isNaN(n) && n !== baseline) { location.reload(); }\n\
     })\n\
     .catch(function() {});\n\
     }, 1000);\n\
     })();\n";

/// The injected live-reload `<script>`: [`RELOAD_SCRIPT`], with the render-time tick in its
/// `data-wolf-tick` attribute rather than its text, so the policy's hash still matches.
fn reload_script(tick: u64) -> String {
    format!("<script data-wolf-tick=\"{tick}\">{RELOAD_SCRIPT}</script>")
}

/// A minimal document served when rendering the source buffer fails (e.g. the
/// buffer was unloaded, or the core is tearing down). Still carries the
/// [`reload_script`], so the tab recovers automatically once the buffer renders
/// again, and the same [`crate::markdown::PREVIEW_CSP`] as every rendered page.
fn fallback_page(tick: u64) -> String {
    let script = reload_script(tick);
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{csp}\"></head>\
         <body class=\"wolf-markdown\">{script}</body></html>",
        csp = crate::markdown::PREVIEW_CSP,
    )
}

/// Frames a string `body` as a complete HTTP/1.1 response. Delegates to
/// [`http_response_bytes`] over the body's UTF-8 bytes (the binary-safe write path).
fn http_response(status: &str, content_type: &str, body: &str) -> Vec<u8> {
    http_response_bytes(status, content_type, body.as_bytes())
}

/// Frames `body` bytes as a complete HTTP/1.1 response with `status` (e.g.
/// `"200 OK"`), the given `content_type`, a byte-accurate `Content-Length`, and
/// [`crate::markdown::PREVIEW_CSP`] as a `Content-Security-Policy` header, and
/// `Connection: close` (the client reads to EOF).
///
/// The head is ASCII; the raw `body` bytes are appended VERBATIM after the
/// `\r\n\r\n` terminator, so binary assets (images) are never lossily transcoded.
fn http_response_bytes(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
    let head = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {len}\r\n\
         Content-Security-Policy: {csp}\r\n\
         Connection: close\r\n\
         \r\n",
        len = body.len(),
        csp = crate::markdown::PREVIEW_CSP,
    );
    let mut response = Vec::with_capacity(head.len() + body.len());
    response.extend_from_slice(head.as_bytes());
    response.extend_from_slice(body);
    response
}

/// A `302 Found` redirect to `location` with an empty body (`Content-Length: 0`).
fn redirect_response(location: &str) -> Vec<u8> {
    let head = format!(
        "HTTP/1.1 302 Found\r\n\
         Location: {location}\r\n\
         Content-Length: 0\r\n\
         Connection: close\r\n\
         \r\n"
    );
    head.into_bytes()
}

/// A `404 Not Found` response for an unknown path.
fn not_found_response() -> Vec<u8> {
    http_response("404 Not Found", "text/plain; charset=utf-8", "not found")
}

/// A `403 Forbidden` response for a request whose `Host` is not the server's own.
fn forbidden_response() -> Vec<u8> {
    http_response("403 Forbidden", "text/plain; charset=utf-8", "forbidden")
}

/// Builds the [`Target`] the server serves from the pinned `bufnr`, the captive
/// nvim's `cwd` (`getcwd()`, `None` when the query failed), and the pinned file's
/// raw absolute path `pinned_raw` (empty for an unnamed buffer).
///
/// `pinned_abs` is `pinned_raw` canonicalized (`pinned_raw` itself when that fails;
/// empty when `pinned_raw` is). The `root` is `canonicalize(cwd)` when that succeeds
/// AND the pinned file is under it or the buffer is unnamed; otherwise it is
/// `canonicalize(pinned_abs.parent())`, and `None` when that fails too, never an
/// empty or relative path. `pinned_relpath` is [`relpath_between`]`(root, pinned_abs)`,
/// empty without a root.
pub(crate) fn build_target(bufnr: i64, cwd: Option<PathBuf>, pinned_raw: &str) -> Target {
    let pinned_abs = if pinned_raw.is_empty() {
        PathBuf::new()
    } else {
        std::fs::canonicalize(pinned_raw).unwrap_or_else(|_| PathBuf::from(pinned_raw))
    };

    let cwd_root = canonical_dir(cwd.as_deref());
    let root = match cwd_root {
        // Prefer the cwd root, but only when the pinned file lives under it.
        Some(r) if pinned_abs.as_os_str().is_empty() || pinned_abs.starts_with(&r) => Some(r),
        _ => canonical_dir(pinned_abs.parent()),
    };
    let pinned_relpath = root
        .as_deref()
        .map_or_else(String::new, |root| relpath_between(root, &pinned_abs));

    Target {
        bufnr,
        root,
        pinned_abs,
        pinned_relpath,
    }
}

/// `dir` canonicalized, or `None` when there is no `dir` or it does not resolve (a
/// removed directory, or the empty path of a failed lookup).
fn canonical_dir(dir: Option<&Path>) -> Option<PathBuf> {
    std::fs::canonicalize(dir?).ok()
}

/// The `/`-joined path of `pinned_abs` relative to `root`, or the EMPTY string when
/// `pinned_abs` is empty or not under `root`. Pure (no filesystem access): both
/// paths are assumed already canonical.
fn relpath_between(root: &Path, pinned_abs: &Path) -> String {
    if pinned_abs.as_os_str().is_empty() {
        return String::new();
    }
    match pinned_abs.strip_prefix(root) {
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => String::new(),
    }
}

/// Percent-encodes each `/`-split segment of `rel`, PRESERVING the slashes as URL
/// path separators. Unreserved characters (`A-Za-z0-9-_.~`) pass through; every
/// other byte becomes `%XX` (uppercase hex), so `a b.md` -> `a%20b.md`.
fn encode_url_path(rel: &str) -> String {
    rel.split('/')
        .map(|seg| {
            let mut out = String::with_capacity(seg.len());
            for &b in seg.as_bytes() {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                    out.push(b as char);
                } else {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
            out
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Decodes `%XX` percent-escapes in `s` (byte-wise; e.g. `%20` -> space,
/// `%2e%2e` -> `..`). A malformed or truncated escape is passed through literally.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Resolves a URL `url_target` to a canonical filesystem path UNDER `root`, or
/// `None` when it does not exist, ESCAPES the root (the hard path-traversal guard),
/// or has a dot segment below the root once canonical (a symlink into `.git`).
///
/// Strips any `?query`/`#fragment`, percent-decodes, trims a leading `/`, joins
/// onto `root`, canonicalizes (resolving `..`/symlinks; a non-existent path yields
/// `None`), and requires the result to be under `root` — so `root` MUST itself
/// be canonical (on macOS `/var` -> `/private/var`). A `root` that is not absolute
/// is refused outright: every path `starts_with` the empty path.
fn resolve_path(root: &Path, url_target: &str) -> Option<PathBuf> {
    if !root.is_absolute() {
        return None;
    }
    let no_query = url_target.split(['?', '#']).next().unwrap_or("");
    let rel = percent_decode(no_query);
    let canonical = std::fs::canonicalize(root.join(rel.trim_start_matches('/'))).ok()?;
    let below = canonical.strip_prefix(root).ok()?;
    let dotted = has_dot_segment(&below.to_string_lossy());
    (!dotted).then_some(canonical)
}

/// Whether `path` has one of [`crate::markdown::MARKDOWN_EXTENSIONS`]
/// (case-insensitive).
fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            crate::markdown::MARKDOWN_EXTENSIONS
                .iter()
                .any(|md| ext.eq_ignore_ascii_case(md))
        })
}

/// The `Content-Type` of an asset the server sends, from `path`'s extension
/// (case-insensitive), via a hand-written table (no `mime` crate): the image types a
/// document links and `woff2`, the stylesheet's font type. `None` for every other
/// path, which the server refuses; it reads the canonical path, so a symlink is
/// judged by its target.
fn content_type_for(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "svg" => Some("image/svg+xml"),
        "webp" => Some("image/webp"),
        "ico" => Some("image/x-icon"),
        "woff2" => Some("font/woff2"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;

    /// A render-time baseline `changedtick`. Named so the magic-number lint stays
    /// quiet and every assertion can search for the SAME embedded value.
    const BASELINE_TICK: u64 = 42;

    /// A deliberately NON-UTF8 body (a stand-in for image/binary bytes) used to
    /// prove `http_response_bytes` never lossily transcodes the body.
    const NON_UTF8_BODY: [u8; 3] = [0xFF, 0x00, 0xFE];

    /// The HTTP head/body separator, matched byte-wise in the framed response.
    const HEADER_SEP: &[u8] = b"\r\n\r\n";

    /// A well-formed `GET / HTTP/1.1` request line yields the root target.
    #[test]
    fn parse_request_target_root() {
        let request = "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
        assert_eq!(
            parse_request_target(request),
            Some("/"),
            "a GET / request line must resolve to the \"/\" target"
        );
    }

    /// The `/tick` poll path is parsed out of its request line unchanged.
    #[test]
    fn parse_request_target_tick() {
        let request = "GET /tick HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
        assert_eq!(
            parse_request_target(request),
            Some("/tick"),
            "a GET /tick request line must resolve to the \"/tick\" target"
        );
    }

    /// An empty request (no first line) has no target.
    #[test]
    fn parse_request_target_empty_is_none() {
        assert_eq!(
            parse_request_target(""),
            None,
            "an empty request must not yield a target"
        );
    }

    /// A malformed first line whose first field is not a method is rejected.
    #[test]
    fn parse_request_target_malformed_is_none() {
        assert_eq!(
            parse_request_target("garbage\r\n\r\n"),
            None,
            "a first line that is not `GET <target> ...` must yield no target"
        );
    }

    /// The parser gates on the `GET` method: a non-GET request (here `POST`) is
    /// rejected even though it is otherwise well formed.
    #[test]
    fn parse_request_target_non_get_is_rejected() {
        let request = "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
        assert_eq!(
            parse_request_target(request),
            None,
            "only GET is served; a POST request line must yield no target"
        );
    }

    /// `render_page` injects the reload poller immediately before the document's
    /// single `</body>`: the original body text survives, the poll endpoint and
    /// reload call are present, the baseline tick is embedded, and there is still
    /// EXACTLY ONE `</body>` (the `replacen(…, 1)` guarantee).
    #[test]
    fn render_page_injects_reload_before_single_body_close() {
        let page = render_page("<html><body>X</body></html>", BASELINE_TICK);

        assert!(
            page.contains('X'),
            "the original body text must survive injection: {page:?}"
        );
        assert!(
            page.contains("/tick"),
            "the injected poller must reference the /tick endpoint: {page:?}"
        );
        assert!(
            page.contains("location.reload"),
            "the injected poller must call location.reload(): {page:?}"
        );
        assert!(
            page.contains(&BASELINE_TICK.to_string()),
            "the render-time tick {BASELINE_TICK} must be embedded as the JS baseline: {page:?}"
        );
        assert_eq!(
            page.matches("</body>").count(),
            1,
            "injection must leave EXACTLY one </body> in the document: {page:?}"
        );

        let script_at = page
            .find("<script ")
            .expect("the injected reload <script> must be present");
        let body_close_at = page
            .find("</body>")
            .expect("the document must still have a </body>");
        assert!(
            script_at < body_close_at,
            "the injected <script> must sit BEFORE </body>: {page:?}"
        );
    }

    /// A document with no `</body>` is returned unchanged (the injection point is
    /// absent, so `replacen` is a no-op).
    #[test]
    fn render_page_without_body_close_is_unchanged() {
        let html = "<html><head></head></html>";
        assert_eq!(
            render_page(html, BASELINE_TICK),
            html,
            "a document without </body> must pass through unchanged"
        );
    }

    /// `reload_script` embeds the passed tick as its `data-wolf-tick` and references the
    /// `/tick` poll endpoint and the `location.reload` refresh call.
    #[test]
    fn reload_script_embeds_tick_and_markers() {
        let script = reload_script(BASELINE_TICK);
        assert!(
            script.contains(&format!("data-wolf-tick=\"{BASELINE_TICK}\"")),
            "the reload script must embed the tick {BASELINE_TICK} as its data-wolf-tick: {script:?}"
        );
        assert!(
            script.contains("/tick"),
            "the reload script must poll the /tick endpoint: {script:?}"
        );
        assert!(
            script.contains("location.reload"),
            "the reload script must call location.reload(): {script:?}"
        );
    }

    /// `fallback_page` (served when a render fails) carries a head of only the charset and
    /// the preview's content security policy, and still carries the reload poller, so the
    /// tab recovers automatically once the buffer renders again.
    #[test]
    fn fallback_page_carries_reload_script() {
        let page = fallback_page(BASELINE_TICK);
        assert!(
            page.contains("/tick"),
            "the fallback page must still poll /tick so it self-recovers: {page:?}"
        );
        assert!(
            page.contains("location.reload"),
            "the fallback page must still call location.reload(): {page:?}"
        );
        assert!(
            page.contains(&BASELINE_TICK.to_string()),
            "the fallback page must embed the baseline tick {BASELINE_TICK}: {page:?}"
        );
        let head_end = page
            .find("</head>")
            .expect("the fallback page must have a </head>");
        let policy = crate::markdown::PREVIEW_CSP;
        let expected_head = format!(
            "<!doctype html><html><head><meta charset=\"utf-8\">\
             <meta http-equiv=\"Content-Security-Policy\" content=\"{policy}\">"
        );
        assert_eq!(
            &page[..head_end],
            expected_head,
            "the fallback page's head must hold only the charset and the preview's policy"
        );
    }

    /// `http_response` frames the body with the given status line and content type,
    /// a byte-accurate `Content-Length`, and echoes the body last. Now returns
    /// `Vec<u8>` (the binary-safe write path); a UTF-8 body still frames identically
    /// once viewed lossily.
    #[test]
    fn http_response_frames_status_headers_and_body() {
        let body = "hello";
        let response = http_response("200 OK", "text/plain; charset=utf-8", body);
        let s = String::from_utf8_lossy(&response);
        assert!(
            s.starts_with("HTTP/1.1 200 OK\r\n"),
            "the response must open with the HTTP/1.1 status line: {s:?}"
        );
        assert!(
            s.contains("Content-Type: text/plain; charset=utf-8\r\n"),
            "the response must carry the given content type: {s:?}"
        );
        assert!(
            s.contains(&format!("Content-Length: {}\r\n", body.len())),
            "the response must carry a byte-accurate Content-Length: {s:?}"
        );
        assert!(
            s.ends_with(body),
            "the response must end with the framed body: {s:?}"
        );
    }

    /// `not_found_response` (now `Vec<u8>`) opens with a `404` HTTP status line.
    #[test]
    fn not_found_response_is_404() {
        let response = not_found_response();
        assert!(
            response.starts_with(b"HTTP/1.1 404 Not Found\r\n"),
            "an unknown path must produce a 404 status line: {:?}",
            String::from_utf8_lossy(&response)
        );
    }

    /// Security guard: binding the preview listener the same way [`spawn`] does —
    /// `(Ipv4Addr::LOCALHOST, 0)` — yields a LOOPBACK address, never `0.0.0.0`.
    /// This is the hard requirement stated in the module doc.
    #[tokio::test]
    async fn preview_listener_binds_loopback_only() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("binding 127.0.0.1:0 must succeed");
        let addr = listener
            .local_addr()
            .expect("the bound listener must report a local_addr");
        assert!(
            addr.ip().is_loopback(),
            "the preview server must bind LOOPBACK only (127.0.0.1), never 0.0.0.0; got {addr}"
        );
    }

    /// A non-UTF8 body (an image would look like this) framed by
    /// `http_response_bytes` survives BYTE-EXACT after the `\r\n\r\n` header
    /// terminator and carries a byte-accurate `Content-Length`. This is the
    /// binary-safety regression guard: the body must NOT be routed through
    /// `from_utf8_lossy`, which would mangle `0xFF`/`0xFE`.
    #[test]
    fn http_response_bytes_preserves_non_utf8_body() {
        let response = http_response_bytes("200 OK", "application/octet-stream", &NON_UTF8_BODY);

        // The head is UTF-8 (ASCII); split it off at the first \r\n\r\n and check
        // the trailing bytes equal the body verbatim.
        let sep = response
            .windows(HEADER_SEP.len())
            .position(|w| w == HEADER_SEP)
            .expect("the framed response must contain a \\r\\n\\r\\n header terminator");
        let body = &response[sep + HEADER_SEP.len()..];
        assert_eq!(
            body, &NON_UTF8_BODY,
            "the framed body must equal the non-UTF8 input bytes VERBATIM: {body:?}"
        );

        let head = String::from_utf8_lossy(&response[..sep]);
        assert!(
            head.contains(&format!("Content-Length: {}\r\n", NON_UTF8_BODY.len())),
            "the response must carry a byte-accurate Content-Length: {head:?}"
        );
        assert!(
            head.contains("Content-Type: application/octet-stream\r\n"),
            "the response must carry the given content type: {head:?}"
        );
    }

    /// `redirect_response` frames a `302` with the `Location` header set to the
    /// passed target and an empty (`Content-Length: 0`) body.
    #[test]
    fn redirect_response_302_with_location() {
        let response = redirect_response("/build.md");
        let s = String::from_utf8_lossy(&response);
        assert!(
            s.starts_with("HTTP/1.1 302"),
            "a redirect must open with a 302 status line: {s:?}"
        );
        assert!(
            s.contains("Location: /build.md"),
            "the redirect must point Location at the passed target: {s:?}"
        );
        assert!(
            s.contains("Content-Length: 0\r\n"),
            "the redirect must carry an empty body (Content-Length: 0): {s:?}"
        );
    }

    /// `content_type_for` maps the served image and font extensions to their MIME type
    /// (matching the hand-written extension table), is CASE-INSENSITIVE, and refuses
    /// (`None`) every other type, `css` and `js` included, and an extension-less path.
    #[test]
    fn content_type_for_maps_known_extensions() {
        let cases = [
            ("pic.png", Some("image/png")),
            ("pic.PNG", Some("image/png")),
            ("photo.jpg", Some("image/jpeg")),
            ("photo.jpeg", Some("image/jpeg")),
            ("photo.JPEG", Some("image/jpeg")),
            ("anim.gif", Some("image/gif")),
            ("icon.svg", Some("image/svg+xml")),
            ("photo.webp", Some("image/webp")),
            ("favicon.ico", Some("image/x-icon")),
            ("font.woff2", Some("font/woff2")),
            ("style.css", None),
            ("app.js", None),
            ("notes.txt", None),
            ("data.unknownext", None),
            ("noextension", None),
        ];
        for (path, expected) in cases {
            assert_eq!(
                content_type_for(Path::new(path)),
                expected,
                "content_type_for({path:?}) must be {expected:?}"
            );
        }
    }

    /// `is_markdown_path` recognizes the Markdown extensions (case-insensitive) and
    /// rejects non-Markdown and extension-less paths.
    #[test]
    fn is_markdown_path_recognizes_markdown_extensions() {
        for ok in ["README.md", "notes.markdown", "a.mdown", "b.mkd", "C.MD"] {
            assert!(
                is_markdown_path(Path::new(ok)),
                "{ok:?} must be recognized as Markdown"
            );
        }
        for not in ["notes.txt", "pic.png", "plainfile"] {
            assert!(
                !is_markdown_path(Path::new(not)),
                "{not:?} must NOT be recognized as Markdown"
            );
        }
    }

    /// `relpath_between` (pure; no FS access) returns the `/`-joined path of `abs`
    /// relative to `root` for files under the root — direct child or nested subdir —
    /// and an EMPTY string when `abs` is not under `root` or is empty.
    #[test]
    fn relpath_between_computes_url_relative_path() {
        let root = PathBuf::from("/home/user/project");

        assert_eq!(
            relpath_between(&root, &root.join("build.md")),
            "build.md",
            "a direct child must map to its bare filename"
        );
        assert_eq!(
            relpath_between(&root, &root.join("sub").join("nested").join("f.md")),
            "sub/nested/f.md",
            "a nested file must map to a /-joined relative path"
        );
        assert_eq!(
            relpath_between(&root, Path::new("/etc/passwd")),
            "",
            "a path outside the root must map to an empty relpath"
        );
        assert_eq!(
            relpath_between(&root, Path::new("")),
            "",
            "an empty pinned path must map to an empty relpath"
        );
    }

    /// `encode_url_path` percent-encodes each `/`-split segment but PRESERVES the
    /// slashes, so a nested relpath stays a valid multi-segment URL path and a space
    /// becomes `%20`.
    #[test]
    fn encode_url_path_encodes_segments_preserving_slashes() {
        assert_eq!(
            encode_url_path("build.md"),
            "build.md",
            "an unreserved filename must pass through unchanged"
        );
        assert_eq!(
            encode_url_path("sub/f.md"),
            "sub/f.md",
            "the segment separators must be preserved"
        );
        assert_eq!(
            encode_url_path("a b.md"),
            "a%20b.md",
            "a space must be percent-encoded as %20"
        );
    }

    /// `percent_decode` decodes `%XX` escapes (including `%20` -> space and
    /// `%2e%2e` -> `..`) and passes an escape-free string through unchanged.
    #[test]
    fn percent_decode_decodes_escapes() {
        assert_eq!(percent_decode("a%20b"), "a b", "%20 must decode to a space");
        assert_eq!(
            percent_decode("%2e%2e"),
            "..",
            "%2e%2e must decode to .. (the traversal-guard bypass attempt)"
        );
        assert_eq!(
            percent_decode("plain.md"),
            "plain.md",
            "an escape-free string must pass through unchanged"
        );
    }

    /// `resolve_path` maps a URL target to a canonical filesystem path under the
    /// (canonical) root: it decodes percent-escapes, strips a query string, and
    /// REJECTS (`None`) any target that escapes the root or does not exist — the
    /// hard path-traversal security guard.
    #[test]
    fn resolve_path_canonicalizes_and_guards_traversal() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let root = std::fs::canonicalize(dir.path()).expect("failed to canonicalize temp root");

        let note = root.join("note.md");
        std::fs::write(&note, b"# note\n").expect("failed to write note.md");
        let spaced = root.join("my note.md");
        std::fs::write(&spaced, b"# spaced\n").expect("failed to write 'my note.md'");

        assert_eq!(
            resolve_path(&root, "/note.md").as_deref(),
            Some(note.as_path()),
            "an existing file must resolve to its canonical path"
        );
        assert_eq!(
            resolve_path(&root, "/my%20note.md").as_deref(),
            Some(spaced.as_path()),
            "a percent-encoded existing name must decode and resolve"
        );
        assert_eq!(
            resolve_path(&root, "/note.md?x=1").as_deref(),
            Some(note.as_path()),
            "a query string must be stripped before resolving"
        );
        assert_eq!(
            resolve_path(&root, "/../../etc/passwd"),
            None,
            "a `..` traversal escaping the root must be rejected"
        );
        assert_eq!(
            resolve_path(&root, "/%2e%2e/%2e%2e/etc/passwd"),
            None,
            "a percent-encoded `..` traversal escaping the root must be rejected"
        );
        assert_eq!(
            resolve_path(&root, "/does-not-exist.md"),
            None,
            "a non-existent target must resolve to None"
        );
    }

    /// The pinned bufnr every `build_target` case passes through unchanged.
    const BUFNR: i64 = 7;

    /// A fresh temp dir and its canonical path.
    fn canonical_tempdir() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        let canonical = std::fs::canonicalize(dir.path()).expect("failed to canonicalize temp dir");
        (dir, canonical)
    }

    /// Writes `doc.md` under `dir/rel_dir`, creating the directory, and returns its path.
    fn write_doc(dir: &Path, rel_dir: &str) -> PathBuf {
        let parent = dir.join(rel_dir);
        std::fs::create_dir_all(&parent).expect("failed to create the doc's dir");
        let doc = parent.join("doc.md");
        std::fs::write(&doc, b"# doc\n").expect("failed to write doc.md");
        doc
    }

    /// A directory path under `dir` that existed and has been removed, as a cwd that
    /// vanished under the captive Neovim.
    fn removed_dir(dir: &Path) -> PathBuf {
        let gone = dir.join("gone");
        std::fs::create_dir(&gone).expect("failed to create the dir to remove");
        std::fs::remove_dir(&gone).expect("failed to remove the dir");
        gone
    }

    /// A pinned file under the cwd is served from the cwd, at its path below it.
    #[test]
    fn build_target_roots_at_the_cwd_holding_the_pinned_file() {
        let (_dir, cwd) = canonical_tempdir();
        let doc = write_doc(&cwd, "sub");

        let target = build_target(BUFNR, Some(cwd.clone()), &doc.to_string_lossy());

        assert_eq!(
            target.root.as_deref(),
            Some(cwd.as_path()),
            "a pinned file under the cwd must root the server at the canonical cwd"
        );
        assert_eq!(target.pinned_relpath, "sub/doc.md");
        assert_eq!(target.bufnr, BUFNR);
    }

    /// A pinned file outside the cwd is served from its own directory, never the cwd.
    #[test]
    fn build_target_roots_outside_the_cwd_at_the_pinned_parent() {
        let (_dir, base) = canonical_tempdir();
        let cwd = base.join("project");
        std::fs::create_dir(&cwd).expect("failed to create the cwd");
        let doc = write_doc(&base, "elsewhere");

        let target = build_target(BUFNR, Some(cwd), &doc.to_string_lossy());

        assert_eq!(
            target.root.as_deref(),
            Some(base.join("elsewhere").as_path()),
            "a pinned file outside the cwd must root the server at its own canonical parent"
        );
        assert_eq!(target.pinned_relpath, "doc.md");
    }

    /// With no cwd (a failed `getcwd()`), the pinned file's directory is the root.
    #[test]
    fn build_target_without_a_cwd_roots_at_the_pinned_parent() {
        let (_dir, base) = canonical_tempdir();
        let doc = write_doc(&base, "docs");

        let target = build_target(BUFNR, None, &doc.to_string_lossy());

        assert_eq!(
            target.root.as_deref(),
            Some(base.join("docs").as_path()),
            "without a cwd the root must be the pinned file's canonical parent"
        );
        assert_eq!(target.pinned_relpath, "doc.md");
    }

    /// With a cwd that no longer exists, the pinned file's directory is the root.
    #[test]
    fn build_target_with_a_vanished_cwd_roots_at_the_pinned_parent() {
        let (_dir, base) = canonical_tempdir();
        let doc = write_doc(&base, "docs");
        let gone = removed_dir(&base);

        let target = build_target(BUFNR, Some(gone), &doc.to_string_lossy());

        assert_eq!(
            target.root.as_deref(),
            Some(base.join("docs").as_path()),
            "with a vanished cwd the root must be the pinned file's canonical parent"
        );
        assert_eq!(target.pinned_relpath, "doc.md");
    }

    /// An unnamed buffer is served from the cwd, with no pinned path.
    #[test]
    fn build_target_of_an_unnamed_buffer_roots_at_the_cwd() {
        let (_dir, cwd) = canonical_tempdir();

        let target = build_target(BUFNR, Some(cwd.clone()), "");

        assert_eq!(
            target.root.as_deref(),
            Some(cwd.as_path()),
            "an unnamed buffer must root the server at the canonical cwd"
        );
        assert_eq!(target.pinned_abs, PathBuf::new());
        assert_eq!(target.pinned_relpath, "");
    }

    /// An unnamed buffer with no cwd has no root, never the empty path.
    #[test]
    fn build_target_of_an_unnamed_buffer_without_a_cwd_has_no_root() {
        let target = build_target(BUFNR, None, "");

        assert_eq!(
            target.root, None,
            "an unnamed buffer without a cwd must have no root, not an empty path"
        );
        assert_eq!(target.pinned_relpath, "");
    }

    /// An unnamed buffer whose cwd vanished has no root.
    #[test]
    fn build_target_of_an_unnamed_buffer_with_a_vanished_cwd_has_no_root() {
        let (_dir, base) = canonical_tempdir();
        let gone = removed_dir(&base);

        let target = build_target(BUFNR, Some(gone), "");

        assert_eq!(
            target.root, None,
            "an unnamed buffer whose cwd vanished must have no root"
        );
        assert_eq!(target.pinned_relpath, "");
    }

    /// A pinned file whose own directory vanished, with no cwd, has no root, never the
    /// raw removed path.
    #[test]
    fn build_target_of_a_file_in_a_vanished_dir_has_no_root() {
        let (_dir, base) = canonical_tempdir();
        let gone = removed_dir(&base);
        let doc = gone.join("doc.md");

        let target = build_target(BUFNR, None, &doc.to_string_lossy());

        assert_eq!(
            target.root, None,
            "a pinned file in a removed directory must have no root, not that raw path"
        );
        assert_eq!(target.pinned_relpath, "");
    }

    /// `resolve_path` refuses a root that is not absolute: the empty root, which every
    /// path `starts_with`, and `.`, so a traversal from the process's cwd reaches nothing.
    #[test]
    fn resolve_path_refuses_a_root_that_is_not_absolute() {
        let escape = format!("/{}etc/passwd", "../".repeat(64));
        assert_eq!(
            resolve_path(Path::new(""), &escape),
            None,
            "an empty root must resolve nothing, or {escape:?} reaches /etc/passwd"
        );
        assert_eq!(
            resolve_path(Path::new("."), &escape),
            None,
            "a relative root must resolve nothing"
        );
    }
}
