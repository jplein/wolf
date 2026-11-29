//! Integration test for `wolf-core`'s BROWSER PREVIEW server: the lazily-started,
//! loopback-only HTTP server behind `WolfCore::open_in_browser`.
//!
//! This drives a REAL, hermetic Neovim (no mocks) via the shared `tests/common`
//! harness — exactly like `theme.rs` / `commands.rs` — AND a REAL loopback TCP
//! socket. The HTTP client is HAND-ROLLED on `std::net::TcpStream` (see
//! [`http_get`]): an HTTP-client crate (reqwest/hyper/ureq) is denylisted from
//! the Bazel test deps, and `std::net` adds zero dependency nodes.
//!
//! The server is a tiny static site rooted at the project root (falling back to
//! the pinned file's parent dir — the case these tests exercise, since the temp
//! `.md` is outside nvim's cwd):
//!   * binds `127.0.0.1:0` (a random OS-assigned port), loopback ONLY;
//!   * serves the PINNED file at its ROOT-relative path (the URL
//!     `open_in_browser` returns) = `markdown::render_html` of the source buffer,
//!     with an injected auto-reload script that polls `GET /tick` and calls
//!     `location.reload()` when the buffer's `changedtick` advances;
//!   * `GET /` 302-redirects to that relpath;
//!   * serves a linked sibling `.md` as a STATIC disk render (no reload script);
//!   * serves a linked asset (e.g. `.png`) as RAW bytes with a guessed content type;
//!   * serves `GET /tick` = the current `changedtick` as text;
//!   * REJECTS path traversal (`..` / `%2e%2e`) and 404s everything else.
//!
//! Because the `wolf_current_file` / `wolf_markdown_dirty` notifications are
//! out-of-band (they wake but do not bump redraw `seq`), the waits here POLL —
//! `is_markdown_active()` for the initial markdown gate, and `GET /tick` for the
//! post-edit tick bump — each bounded by [`FLUSH_TIMEOUT`] so a hang fails loudly.
//!
//! Assumptions:
//!   * `WolfCore::open_in_browser(&self) -> String` returns the loopback URL
//!     pointing at the pinned file's ROOT-relative path
//!     (`http://127.0.0.1:<port>/<relpath>`) or an EMPTY string when the active
//!     buffer is not markdown / on error.
//!   * The rendered page carries the `wolf-markdown` body wrapper (verified in
//!     `markdown::render_html`), the `/tick` poll endpoint, and a `location.reload`
//!     call — the three robust body markers asserted below.
//!   * The buffer is mutated the same way `save_open.rs` does: `i` + typed text +
//!     `<Esc>`, then a flush wait.

mod common;

use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::{
    ch, config, key, poll_until, type_str, wake_channel, FlushWaiter, DEFAULT_COLS, DEFAULT_ROWS,
    FLUSH_TIMEOUT,
};
use tempfile::TempDir;
use wolf_core::{InputEvent, Key, WolfCore};

/// Gap between polls while waiting for an out-of-band condition (markdown gate,
/// tick bump) to settle. Mirrors `theme.rs`.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The markdown document opened for the happy-path test.
const DOC: &str = "# Title\n\nhello world\n";

/// A unique, markdown-inert token typed into the buffer for the live-reload leg,
/// so the post-edit `GET /` body can be searched for it unambiguously.
const EDIT_TOKEN: &str = "freshinserttoken";

/// The exact loopback URL prefix `open_in_browser` must return; also used to
/// carve the port back out of the returned URL.
const URL_PREFIX: &str = "http://127.0.0.1:";

/// HTTP status for a served page / tick.
const HTTP_OK: u16 = 200;
/// HTTP status for a redirect (`GET /` -> the pinned file's relpath).
const HTTP_FOUND: u16 = 302;
/// HTTP status for an unknown path.
const HTTP_NOT_FOUND: u16 = 404;

/// The HTTP head/body separator, matched byte-wise when reading a raw response.
const HEADER_SEP: &[u8] = b"\r\n\r\n";

/// A sibling Markdown file linked from the pinned page: recognizable content so a
/// `GET /build.md` render can be asserted unambiguously.
const BUILD_DOC: &str = "# Building\n\nbuildmarkertoken\n";
/// The unique token embedded in [`BUILD_DOC`], searched for in the served body.
const BUILD_TOKEN: &str = "buildmarkertoken";

/// A small, fixed byte blob standing in for a linked binary asset (need NOT be a
/// valid PNG). Served verbatim so the raw-bytes path can be byte-checked.
const PNG_BYTES: [u8; 7] = [0x89, 0x50, 0x4E, 0x47, 0x01, 0x02, 0x03];

/// Minimal HTTP/1.1 GET against `127.0.0.1:<port><path>`, returning
/// `(status_code, body)`. Built ONLY on `std::net::TcpStream` + `std::io` (no HTTP
/// crate): writes a `GET … HTTP/1.1` request with `Connection: close`, reads the
/// whole response to EOF, splits on the FIRST `\r\n\r\n` into head/body, and parses
/// the status code from the first line (`HTTP/1.1 <code> <reason>`).
///
/// Every socket operation is bounded by [`FLUSH_TIMEOUT`] (connect/read/write
/// timeouts) so a misbehaving or absent server fails LOUDLY instead of hanging.
fn http_get(port: u16, path: &str) -> (u16, String) {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, FLUSH_TIMEOUT)
        .unwrap_or_else(|e| panic!("failed to connect to 127.0.0.1:{port}{path}: {e}"));
    stream
        .set_read_timeout(Some(FLUSH_TIMEOUT))
        .expect("failed to set read timeout");
    stream
        .set_write_timeout(Some(FLUSH_TIMEOUT))
        .expect("failed to set write timeout");

    let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .unwrap_or_else(|e| panic!("failed to write GET {path}: {e}"));
    stream
        .flush()
        .unwrap_or_else(|e| panic!("failed to flush GET {path}: {e}"));

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .unwrap_or_else(|e| panic!("failed to read response for GET {path}: {e}"));

    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or_else(|| {
        panic!("response for GET {path} has no header/body separator: {text:?}")
    });
    let status_line = head
        .lines()
        .next()
        .unwrap_or_else(|| panic!("empty response head for GET {path}"));
    // e.g. "HTTP/1.1 200 OK" -> the second whitespace-separated field is the code.
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("could not parse status from {status_line:?} for GET {path}"));

    (status, body.to_string())
}

/// Parses the port out of an `http://127.0.0.1:<port>/` URL, panicking loudly if
/// the URL is not the expected loopback shape.
fn port_from_url(url: &str) -> u16 {
    let rest = url
        .strip_prefix(URL_PREFIX)
        .unwrap_or_else(|| panic!("url {url:?} must start with {URL_PREFIX:?}"));
    let port_str = rest
        .split('/')
        .next()
        .unwrap_or_else(|| panic!("url {url:?} has no port segment"));
    port_str
        .parse::<u16>()
        .unwrap_or_else(|e| panic!("port {port_str:?} in url {url:?} is not a u16: {e}"))
}

/// Extracts the URL PATH (everything from the first `/` that follows
/// `127.0.0.1:<port>`) out of an `http://127.0.0.1:<port>/<relpath>` URL, so a
/// test can GET the exact path `open_in_browser` handed back rather than assuming
/// `/`. Panics loudly if the URL is not the expected loopback shape.
fn path_from_url(url: &str) -> String {
    let rest = url
        .strip_prefix(URL_PREFIX)
        .unwrap_or_else(|| panic!("url {url:?} must start with {URL_PREFIX:?}"));
    let slash = rest
        .find('/')
        .unwrap_or_else(|| panic!("url {url:?} has no path segment after the port"));
    rest[slash..].to_string()
}

/// Like [`http_get`], but returns the RAW response body as `Vec<u8>` (binary-safe,
/// for asset bytes that are not valid UTF-8) plus the parsed `Content-Type` header
/// value. Built ONLY on `std::net::TcpStream` + `std::io` (no HTTP crate): splits
/// the response at the FIRST `\r\n\r\n` into head/body on the BYTE buffer (never
/// lossily transcoding the body), parses the status code from the first line, and
/// reads `Content-Type` with a case-insensitive header-name match.
///
/// Every socket operation is bounded by [`FLUSH_TIMEOUT`] so an absent or wedged
/// server fails LOUDLY instead of hanging.
fn http_get_bytes(port: u16, path: &str) -> (u16, Vec<u8>, String) {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, FLUSH_TIMEOUT)
        .unwrap_or_else(|e| panic!("failed to connect to 127.0.0.1:{port}{path}: {e}"));
    stream
        .set_read_timeout(Some(FLUSH_TIMEOUT))
        .expect("failed to set read timeout");
    stream
        .set_write_timeout(Some(FLUSH_TIMEOUT))
        .expect("failed to set write timeout");

    let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .unwrap_or_else(|e| panic!("failed to write GET {path}: {e}"));
    stream
        .flush()
        .unwrap_or_else(|e| panic!("failed to flush GET {path}: {e}"));

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .unwrap_or_else(|e| panic!("failed to read response for GET {path}: {e}"));

    let sep = raw
        .windows(HEADER_SEP.len())
        .position(|w| w == HEADER_SEP)
        .unwrap_or_else(|| panic!("response for GET {path} has no header/body separator"));
    let body = raw[sep + HEADER_SEP.len()..].to_vec();
    let head = String::from_utf8_lossy(&raw[..sep]).into_owned();

    let status_line = head
        .lines()
        .next()
        .unwrap_or_else(|| panic!("empty response head for GET {path}"));
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("could not parse status from {status_line:?} for GET {path}"));

    let content_type = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-type")
                .then(|| value.trim().to_string())
        })
        .unwrap_or_default();

    (status, body, content_type)
}

/// Starts a `WolfCore` on a `test.md` inside a FRESH, DEDICATED temp dir (returned
/// so the caller can write sibling files that resolve under the server root), waits
/// for the initial attach flush, opens the file, and waits until it is the current file.
///
/// A dedicated dir (rather than the shared OS temp dir used by
/// `common::start_core_with_temp_md`) is required here so sibling names like
/// `build.md` / `pic.png` cannot collide with other tests running in parallel and
/// so the server root (the pinned file's parent, per the parent-dir fallback) holds
/// exactly the files this test wrote.
fn start_core_in_dir(content: &str) -> (WolfCore, FlushWaiter, TempDir) {
    let dir = tempfile::tempdir().expect("failed to create dedicated temp dir");
    let path: PathBuf = dir.path().join("test.md");
    std::fs::write(&path, content).expect("failed to write test.md");

    let (wake, waiter) = wake_channel();
    let core = WolfCore::start(config(DEFAULT_COLS, DEFAULT_ROWS), wake)
        .expect("WolfCore::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    waiter.wait_for_initial_flush(&core, FLUSH_TIMEOUT);

    // The core canonicalizes `current_file` (macOS `/var` -> `/private/var`).
    let expected = std::fs::canonicalize(&path).expect("failed to canonicalize test.md");
    core.send_input(InputEvent::Open { path });
    // One flush may be a late frame of the startup `Untitled.md`, also markdown, which would pass
    // the callers' markdown gate before the open lands and let `open_in_browser()` pin it.
    poll_until(
        &waiter,
        "current_file to become the opened test.md; never means the Open was not applied, so \
         the startup Untitled.md is still the buffer the preview would pin",
        || core.read_snapshot().current_file.clone(),
        |current| current.as_deref() == Some(expected.as_path()),
    );

    (core, waiter, dir)
}

/// Polls `core.is_markdown_active()` until it is `true`, draining wakes each
/// iteration, or panics after [`FLUSH_TIMEOUT`]. The markdown gate is fed by the
/// out-of-band `wolf_current_file` notification, so it may lag the open flush.
fn wait_for_markdown_active(core: &WolfCore, waiter: &FlushWaiter) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        if core.is_markdown_active() {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {FLUSH_TIMEOUT:?} waiting for is_markdown_active() to \
                 become true after opening a .md buffer"
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Fetches `GET /tick` and parses the body as a `u64` changedtick, panicking with
/// context if the body does not trim-and-parse as an integer.
fn fetch_tick(port: u16) -> u64 {
    let (status, body) = http_get(port, "/tick");
    assert_eq!(status, HTTP_OK, "GET /tick must return 200; body: {body:?}");
    body.trim()
        .parse::<u64>()
        .unwrap_or_else(|e| panic!("GET /tick body {body:?} must parse as u64: {e}"))
}

/// Polls `GET /tick` until it DIFFERS from `baseline`, or panics after
/// [`FLUSH_TIMEOUT`]. Proves the live-reload signal (`markdown_ticks` for the
/// pinned source buffer) advanced after the edit.
fn wait_for_tick_change(port: u16, baseline: u64) -> u64 {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let tick = fetch_tick(port);
        if tick != baseline {
            return tick;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {FLUSH_TIMEOUT:?} waiting for GET /tick to advance past \
                 the baseline {baseline} following a buffer edit"
            );
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// End-to-end: open a markdown buffer, start the loopback preview server via
/// `open_in_browser`, and exercise every route — `GET /` (rendered HTML + reload
/// markers), `GET /tick` (integer changedtick), the live-reload tick bump after an
/// edit, the freshly-typed text surfacing in a re-render, a 404 for an unknown
/// path, and server REUSE (a second `open_in_browser` returns the same port).
#[test]
fn open_in_browser_serves_rendered_markdown_and_live_tick() {
    // (1) Start core, open `# Title\n\nhello world\n`, wait for the markdown gate.
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    wait_for_markdown_active(&core, &waiter);

    // (2) open_in_browser returns a non-empty loopback URL; carve out the port.
    let url = core.open_in_browser();
    assert!(
        url.starts_with(URL_PREFIX),
        "open_in_browser() must return a http://127.0.0.1:<port>/<relpath> url; got {url:?}"
    );
    let port = port_from_url(&url);
    // The pinned file is now served at its ROOT-relative path (not `/`); derive it
    // from the returned URL rather than hardcoding.
    let path = path_from_url(&url);
    assert_ne!(
        path, "/",
        "the pinned file must be served at its relpath, not the bare root: {url:?}"
    );

    // (3) GET <relpath> -> 200 with the rendered body: `wolf-markdown` is render_html's body
    // wrapper, `hello` the source text, and `/tick` + `location.reload` the injected reload poller.
    let (status, body) = http_get(port, &path);
    assert_eq!(
        status, HTTP_OK,
        "GET {path} must return 200; body: {body:?}"
    );
    assert!(
        body.contains(r#"class="wolf-markdown""#),
        "GET {path} body must carry the wolf-markdown body wrapper: {body:?}"
    );
    assert!(
        body.contains("hello"),
        "GET {path} body must contain the rendered source text 'hello': {body:?}"
    );
    assert!(
        body.contains("/tick"),
        "GET {path} body must reference the /tick poll endpoint: {body:?}"
    );
    assert!(
        body.contains("location.reload"),
        "GET {path} body must inject a location.reload() auto-refresh: {body:?}"
    );

    // (3b) GET / now 302-redirects to the pinned relpath (do NOT follow it here).
    let (redirect_status, _redirect_body) = http_get(port, "/");
    assert_eq!(
        redirect_status, HTTP_FOUND,
        "GET / must 302-redirect to the pinned file's relpath"
    );

    // (4) GET /tick -> 200, body trims-and-parses as a u64.
    let tick_before = fetch_tick(port);

    // (5) Edit the buffer so TextChanged fires and markdown_ticks advances. Same
    // mutation mechanism as save_open.rs: `i` + typed text + <Esc>, then a flush.
    core.send_input(ch('i'));
    type_str(&core, EDIT_TOKEN);
    core.send_input(key(Key::Esc));
    waiter.wait_for_flush(&core, FLUSH_TIMEOUT);

    // Poll /tick until it differs from the pre-edit value (bounded, fails loudly).
    let tick_after = wait_for_tick_change(port, tick_before);
    assert_ne!(
        tick_after, tick_before,
        "the changedtick must advance after editing the source buffer"
    );

    // (6) After the edit, a fresh GET <relpath> re-render contains the newly typed
    // text (the pinned file is served live at its relpath).
    let (status, body) = http_get(port, &path);
    assert_eq!(
        status, HTTP_OK,
        "GET {path} after the edit must still return 200; body: {body:?}"
    );
    assert!(
        body.contains(EDIT_TOKEN),
        "GET {path} after the edit must contain the newly typed text {EDIT_TOKEN:?}: {body:?}"
    );

    // (7) GET /nope -> 404.
    let (status, body) = http_get(port, "/nope");
    assert_eq!(
        status, HTTP_NOT_FOUND,
        "GET /nope must return 404; body: {body:?}"
    );

    // (8) A second open_in_browser reuses the SAME server (same port).
    let url_again = core.open_in_browser();
    assert!(
        url_again.starts_with(URL_PREFIX),
        "the second open_in_browser() must also return a loopback url; got {url_again:?}"
    );
    assert_eq!(
        port_from_url(&url_again),
        port,
        "the second open_in_browser() must REUSE the lazily-started server (same port)"
    );

    // (9) Clean teardown.
    core.shutdown().expect("shutdown should be Ok");
}

/// A sibling markdown file the pinned page links to renders as a STATIC snapshot
/// from disk: `GET /build.md` returns 200 with the render_html body wrapper and the
/// file's text, and does NOT carry the live-reload script (only the pinned file is
/// live; linked pages are static).
#[test]
fn linked_markdown_sibling_renders_static() {
    let (core, waiter, dir) = start_core_in_dir(DOC);
    wait_for_markdown_active(&core, &waiter);
    std::fs::write(dir.path().join("build.md"), BUILD_DOC).expect("failed to write build.md");

    let url = core.open_in_browser();
    assert!(
        url.starts_with(URL_PREFIX),
        "open_in_browser() must return a loopback url; got {url:?}"
    );
    let port = port_from_url(&url);

    let (status, body) = http_get(port, "/build.md");
    assert_eq!(
        status, HTTP_OK,
        "GET /build.md must render the sibling file; body: {body:?}"
    );
    assert!(
        body.contains(r#"class="wolf-markdown""#),
        "GET /build.md body must carry the wolf-markdown wrapper: {body:?}"
    );
    assert!(
        body.contains(BUILD_TOKEN),
        "GET /build.md body must contain the sibling's text {BUILD_TOKEN:?}: {body:?}"
    );
    assert!(
        !body.contains("location.reload"),
        "a linked (static) page must NOT carry the live-reload script: {body:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Security: the path-traversal guard REJECTS any target that escapes the server
/// root, both as literal `..` and percent-encoded `%2e%2e` — each yields a 404 and
/// NEVER leaks the contents of a file outside the root (e.g. `/etc/passwd`).
#[test]
fn path_traversal_is_rejected() {
    let (core, waiter, _dir) = start_core_in_dir(DOC);
    wait_for_markdown_active(&core, &waiter);

    let url = core.open_in_browser();
    let port = port_from_url(&url);

    for target in ["/../../etc/passwd", "/%2e%2e/%2e%2e/etc/passwd"] {
        let (status, body) = http_get(port, target);
        assert_eq!(
            status, HTTP_NOT_FOUND,
            "GET {target} must be rejected as 404 (path-traversal guard); body: {body:?}"
        );
        assert!(
            !body.contains("root:"),
            "GET {target} must NOT leak file contents outside the root: {body:?}"
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// A linked binary ASSET is served RAW: `GET /pic.png` returns 200 with an
/// image content type and the exact bytes written to disk (binary-safe path — the
/// body is never lossily transcoded).
#[test]
fn linked_asset_serves_raw_bytes() {
    let (core, waiter, dir) = start_core_in_dir(DOC);
    wait_for_markdown_active(&core, &waiter);
    std::fs::write(dir.path().join("pic.png"), PNG_BYTES).expect("failed to write pic.png");

    let url = core.open_in_browser();
    let port = port_from_url(&url);

    let (status, body, content_type) = http_get_bytes(port, "/pic.png");
    assert_eq!(
        status, HTTP_OK,
        "GET /pic.png must serve the asset; content_type: {content_type:?}"
    );
    assert!(
        content_type.contains("image/png"),
        "GET /pic.png must carry an image/png content type; got {content_type:?}"
    );
    assert_eq!(
        body, PNG_BYTES,
        "GET /pic.png body must equal the written bytes VERBATIM: {body:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A link to a non-existent markdown file 404s (the target resolves to no file
/// under the root).
#[test]
fn missing_markdown_target_is_404() {
    let (core, waiter, _dir) = start_core_in_dir(DOC);
    wait_for_markdown_active(&core, &waiter);

    let url = core.open_in_browser();
    let port = port_from_url(&url);

    let (status, body) = http_get(port, "/does-not-exist.md");
    assert_eq!(
        status, HTTP_NOT_FOUND,
        "GET /does-not-exist.md must return 404; body: {body:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Edge case: with a NON-markdown buffer active, `open_in_browser` returns an
/// EMPTY string (there is no markdown source to preview).
///
/// The startup buffer is markdown — the anonymous-buffer feature names it
/// `Untitled.md` and sets `filetype=markdown` — so this drives a genuinely
/// NON-markdown buffer by opening a real `.txt` file and waiting for the markdown
/// gate to drop to false.
#[test]
fn non_markdown_buffer_returns_empty_url() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    // Open a real plain-text file so the active buffer is a genuinely NON-markdown
    // document (empty/`text` filetype), not the markdown-named startup `Untitled.md`.
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let txt = dir.path().join("notes.txt");
    std::fs::write(&txt, "plain text, not markdown\n").expect("failed to write notes.txt");
    core.send_input(InputEvent::Open { path: txt });
    waiter.wait_for_flush(&core, FLUSH_TIMEOUT);

    // The markdown gate is fed by the out-of-band `wolf_current_file` notification,
    // so poll until it drops to false after the `.txt` open lands.
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while core.is_markdown_active() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for is_markdown_active() to become false after opening a .txt file"
        );
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }

    assert!(
        !core.is_markdown_active(),
        "an opened .txt buffer must not be markdown"
    );

    let url = core.open_in_browser();
    assert!(
        url.is_empty(),
        "open_in_browser() on a non-markdown buffer must return an empty string; got {url:?}"
    );

    // Keep the temp dir alive until the assertions above have run.
    drop(dir);
    core.shutdown().expect("shutdown should be Ok");
}

/// The text of `html` through its first `</head>`, inclusive.
fn page_head(html: &str) -> &str {
    let end = html
        .find("</head>")
        .unwrap_or_else(|| panic!("the served page has no `</head>`: {html}"));
    &html[..end + "</head>".len()]
}

/// The sources of the `script-src` directive in `head`'s content security policy meta.
fn served_script_sources(head: &str) -> Vec<String> {
    const OPEN: &str = "<meta http-equiv=\"Content-Security-Policy\" content=\"";
    let start = head.find(OPEN).unwrap_or_else(|| {
        panic!("the served head carries no content security policy meta: {head}")
    }) + OPEN.len();
    let value = &head[start..start + head[start..].find('"').expect("unclosed policy content")];
    value
        .split(';')
        .map(|directive| directive.split_whitespace().collect::<Vec<_>>())
        .find(|words| words.first() == Some(&"script-src"))
        .unwrap_or_else(|| panic!("the served policy has no `script-src`: {value:?}"))[1..]
        .iter()
        .map(|source| (*source).to_owned())
        .collect()
}

/// The SHA-256 round constants, FIPS 180-4 section 4.2.2.
const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 of `data`, written out here because no hash crate is a test dependency.
fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());

    for start in (0..message.len()).step_by(64) {
        let block = &message[start..start + 64];
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let at = 4 * i;
            *word = u32::from_be_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(majority);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (state, add) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *state = state.wrapping_add(add);
        }
    }

    let mut digest = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        digest[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

/// Standard, padded base64 of `data`, the encoding a `'sha256-…'` source uses.
fn base64_standard(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let bytes = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 0x3f) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The hash helpers agree with SHA-256's published digests, so a hash the browser
/// test computes from a served script can be trusted.
#[test]
fn sha256_helper_matches_known_digests() {
    for (input, expected) in [
        ("", "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="),
        ("abc", "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="),
        (
            "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
            "JI1qYdIGOLjlwCaTDD5gOaM85Flk/yFn9uzt1BnbBsE=",
        ),
    ] {
        assert_eq!(
            base64_standard(&sha256(input.as_bytes())),
            expected,
            "the test-local SHA-256 or base64 of {input:?} disagrees with its published \
             digest, so the reload script's hash check below cannot be trusted either way"
        );
    }
}

/// Every page the server renders carries the in-app head, policy included, and the
/// pinned page's one script is the one that policy admits by hash.
#[test]
fn browser_pages_carry_the_policy_head_and_admit_their_reload_script() {
    let (core, waiter, dir) = start_core_in_dir(DOC);
    wait_for_markdown_active(&core, &waiter);
    std::fs::write(dir.path().join("build.md"), BUILD_DOC).expect("failed to write build.md");

    let url = core.open_in_browser();
    assert!(
        url.starts_with(URL_PREFIX),
        "open_in_browser() must return a loopback url; got {url:?}"
    );
    let port = port_from_url(&url);
    let path = path_from_url(&url);

    let expected = wolf_core::markdown::render_html(
        "",
        wolf_core::PreviewTheme::Default,
        wolf_core::WidthMode::Capped,
    );
    let expected_head = page_head(&expected);

    // A tick read on each side of the page, so the page's tick is the one /tick reports.
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let (tick, pinned) = loop {
        let before = fetch_tick(port);
        let (status, body) = http_get(port, &path);
        assert_eq!(
            status, HTTP_OK,
            "GET {path} must return 200; body: {body:?}"
        );
        if fetch_tick(port) == before {
            break (before, body);
        }
        assert!(
            Instant::now() < deadline,
            "GET /tick never held still across a page fetch with nothing editing the buffer"
        );
    };

    assert!(
        page_head(&pinned) == expected_head,
        "the pinned page's head must equal the head `render_html` emits, policy included. \
         A difference means the server served another head, or injected something into \
         it, such as its reload script ahead of the policy. Served head: {:?}",
        page_head(&pinned)
    );

    let (status, sibling) = http_get(port, "/build.md");
    assert_eq!(
        status, HTTP_OK,
        "GET /build.md must return 200; body: {sibling:?}"
    );
    assert!(
        page_head(&sibling) == expected_head,
        "a linked sibling's head must equal the in-app head too. A difference means a \
         static page is rendered with another width mode or theme, or without the policy. \
         Served head: {:?}",
        page_head(&sibling)
    );

    let open = format!("<script data-wolf-tick=\"{tick}\">");
    assert_eq!(
        pinned.matches("<script").count(),
        1,
        "the pinned page must carry exactly one script, the reload script: none means live \
         reload is gone, more means the server or the document added one: {pinned:?}"
    );
    let start = pinned.find(&open).unwrap_or_else(|| {
        panic!(
            "the pinned page's one script must open `{open}`, its tick in the attribute and \
             equal to GET /tick. A tick written into the script text instead changes the \
             text, and so its hash, on every edit: {pinned:?}"
        )
    }) + open.len();
    let text = &pinned[start..start + pinned[start..].find("</script>").expect("unclosed script")];
    let computed = format!("'sha256-{}'", base64_standard(&sha256(text.as_bytes())));
    let served = served_script_sources(page_head(&pinned));
    assert_eq!(
        served,
        vec![computed.clone()],
        "the policy's `script-src` must be exactly the hash of the reload script, \
         {computed}. A different hash means the script text and `PREVIEW_CSP` disagree, so \
         the browser refuses the reload script and the tab never reloads; another source \
         alongside it admits what a document embeds. Script text: {text:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}
