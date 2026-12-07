//! Integration test for `wolf-core`'s browser preview server: the lazily-started, loopback-only
//! HTTP server behind `WolfCore::open_in_browser`.
//!
//! It drives a real, hermetic Neovim through the shared `tests/common` harness, and a real
//! loopback TCP socket through the harness's hand-rolled client, `common::http_request`.
//!
//! The server, as these cases pin it, with `<p>` the first path segment of the URL
//! `open_in_browser` returns:
//!   * it answers only a request whose one `Host` is `127.0.0.1:<port>`, and refuses any other
//!     with `403`, a status no other refusal shares, so a refusal case whose own request was
//!     refused for its `Host` fails instead of passing;
//!   * every route sits below `<p>/`, and a path without that prefix is `404`;
//!   * `<p>/<relpath>` is the pinned buffer rendered live, with a reload script that polls
//!     `<p>/tick`, and `<p>/` redirects there, or renders an unnamed buffer in place;
//!   * a linked Markdown file renders static from disk, and an image or a `woff2` font is sent
//!     as its raw bytes;
//!   * any other file type, and any path with a segment that starts with a dot, in the request
//!     or once resolved below the root, is `404`;
//!   * every framed response carries `PREVIEW_CSP` as a `Content-Security-Policy` header;
//!   * with no root, as for an unnamed buffer whose working directory is gone, only the pinned
//!     buffer is served.
//!
//! The idle stop is `browser_preview_idle.rs`'s, in a binary of its own, because it sets the
//! process-global `WOLF_BROWSER_PREVIEW_IDLE_MS`.
//!
//! A failure message quotes a response's `HttpResponse::summary`, never a whole page: a
//! rendered head inlines about 1 MB of fonts.
//!
//! The `wolf_current_file` and `wolf_markdown_dirty` notifications are out of band, so the
//! waits poll: `is_markdown_active()` for the markdown gate and `<p>/tick` for the post-edit
//! tick, each bounded by [`FLUSH_TIMEOUT`].

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{
    ch, config, ex_command, http_get, http_request, key, own_host, path_from_url, poll_until,
    port_from_url, prefix_from_url, probe_values, start_core_at, type_str,
    wait_for_markdown_active, wake_channel, FlushWaiter, HttpResponse, DEFAULT_COLS, DEFAULT_ROWS,
    FLUSH_TIMEOUT, LOOPBACK_URL_PREFIX,
};
use tempfile::TempDir;
use wolf_core::{InputEvent, Key, WolfCore};

/// Gap between polls of `<p>/tick` and of the markdown gate's drop.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The markdown document opened for the happy-path test.
const DOC: &str = "# Title\n\nhello world\n";

/// A unique, markdown-inert token typed into the buffer for the live-reload leg,
/// so the post-edit page can be searched for it unambiguously.
const EDIT_TOKEN: &str = "freshinserttoken";

/// A pinned document whose text, [`PINNED_TOKEN`], tells a served page from a refusal.
const PINNED_DOC: &str = "# Pinned\n\npinneddocumenttoken\n";
/// The text of [`PINNED_DOC`]: long and lowercase, so the base64 of the inlined fonts cannot
/// hold it by chance.
const PINNED_TOKEN: &str = "pinneddocumenttoken";

/// HTTP status for a served page, file or tick.
const HTTP_OK: u16 = 200;
/// HTTP status for the redirect of `<p>/` to the pinned file.
const HTTP_FOUND: u16 = 302;
/// HTTP status for a request whose `Host` is not the server's own.
const HTTP_FORBIDDEN: u16 = 403;
/// HTTP status for every other refusal.
const HTTP_NOT_FOUND: u16 = 404;

/// A sibling Markdown file linked from the pinned page, with recognizable text.
const BUILD_DOC: &str = "# Building\n\nbuildmarkertoken\n";
/// The unique token embedded in [`BUILD_DOC`], searched for in the served body.
const BUILD_TOKEN: &str = "buildmarkertoken";

/// A small, fixed byte blob standing in for a linked image (it need not be a valid PNG).
/// Served verbatim, so the raw-bytes path can be byte-checked.
const PNG_BYTES: [u8; 7] = [0x89, 0x50, 0x4E, 0x47, 0x01, 0x02, 0x03];

/// A stand-in for a `woff2` face: its magic, then bytes that are not UTF-8.
const WOFF2_BYTES: [u8; 8] = [0x77, 0x4F, 0x46, 0x32, 0x00, 0xFF, 0xFE, 0x01];

/// What `/etc/passwd` holds on both workers and no served page does.
const PASSWD_MARKER: &str = "root:";

/// A sibling Markdown file that the dotted paths of [`dot_segments_are_refused`] reach.
const NOTE_DOC: &str = "# Note\n\nnotesiblingtoken\n";
/// The text of [`NOTE_DOC`].
const NOTE_TOKEN: &str = "notesiblingtoken";

/// The text of the fixture `.git/config`.
const GIT_CONFIG_TOKEN: &str = "gitconfigsecrettoken";
/// The text of the fixture `.git/notes.md`, Markdown inside a dot directory.
const GIT_NOTES_TOKEN: &str = "gitnotessecrettoken";
/// The text of the fixture `.env`.
const ENV_TOKEN: &str = "dotenvsecrettoken";
/// The text of the fixture `.private/secret.md`, reached through a symlink.
const SECRET_TOKEN: &str = "dotdirsecrettoken";
/// The text of the fixture `public/shown.md`, reached through a symlink without a dot.
const SHOWN_TOKEN: &str = "symlinkshowntoken";

/// Files of a type the server must refuse, each with the token it holds.
const REFUSED_TYPES: [(&str, &str); 5] = [
    ("notes.txt", "plaintextfiletoken"),
    ("page.html", "htmlpagefiletoken"),
    ("app.js", "scriptfiletoken"),
    ("style.css", "stylesheetfiletoken"),
    ("data", "noextensionfiletoken"),
];

/// The text an unnamed buffer of [`no_root_serves_the_pinned_buffer_alone`] is given.
const UNNAMED_TOKEN: &str = "unnamedbuffertoken";
/// The text of the Markdown file outside every root in that case.
const OUTSIDE_TOKEN: &str = "outsidefiletoken";

/// Starts a `WolfCore` on a `test.md` inside a fresh, dedicated temp dir, returned so the
/// caller can write sibling files under the server root, and waits until it is current.
///
/// The dir is not nvim's cwd, so the root is the pinned file's parent: this dir, holding only
/// what the test wrote. Its name starts `wolf-preview-`, never `tempfile`'s `.tmp`.
fn start_core_in_dir(content: &str) -> (WolfCore, FlushWaiter, TempDir) {
    let dir = tempfile::Builder::new()
        .prefix("wolf-preview-")
        .tempdir()
        .expect("failed to create dedicated temp dir");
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

/// Writes `content` to `dir/rel`, creating its parent directories.
fn write_fixture(dir: &Path, rel: &str, content: &[u8]) {
    let path = dir.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", parent.display()));
    }
    std::fs::write(&path, content)
        .unwrap_or_else(|e| panic!("failed to write {}: {e}", path.display()));
}

/// Calls `open_in_browser` and returns its URL, the URL's port and its path prefix `<p>`.
fn open_preview(core: &WolfCore) -> (String, u16, String) {
    let url = core.open_in_browser();
    assert!(
        url.starts_with(LOOPBACK_URL_PREFIX),
        "open_in_browser() must return a {LOOPBACK_URL_PREFIX}<port>/<prefix>/<relpath> url; \
         got {url:?}"
    );
    let port = port_from_url(&url);
    let prefix = prefix_from_url(&url);
    (url, port, prefix)
}

/// [`http_request`] with `host`, panicking when the port refuses the connection.
fn request_with_host(port: u16, path: &str, host: Option<&str>) -> HttpResponse {
    http_request(port, path, host).unwrap_or_else(|| {
        panic!("127.0.0.1:{port} refused the connection for GET {path} with Host {host:?}")
    })
}

/// Asserts that `GET path`, sent with the server's own `Host`, is `404` and does not hold
/// `secret`. `rule` names what refuses it.
fn assert_not_found(port: u16, path: &str, secret: &str, rule: &str) {
    let response = http_get(port, path);
    assert_eq!(
        response.status,
        HTTP_NOT_FOUND,
        "GET {path} must be refused with 404 ({rule}); got {}. 200 means the server served \
         it; 403 means it refused this request's own Host, so the case checked nothing.",
        response.summary()
    );
    assert!(
        !response.text().contains(secret),
        "GET {path} must not hold {secret:?} ({rule}); got {}",
        response.summary()
    );
}

/// Fetches `<prefix>/tick` and parses the body as a `u64` changedtick.
fn fetch_tick(port: u16, prefix: &str) -> u64 {
    let response = http_get(port, &format!("{prefix}/tick"));
    let body = response.text();
    assert_eq!(
        response.status,
        HTTP_OK,
        "GET {prefix}/tick must return 200; got {}",
        response.summary()
    );
    body.trim()
        .parse::<u64>()
        .unwrap_or_else(|e| panic!("GET {prefix}/tick body {body:?} must parse as u64: {e}"))
}

/// Polls `<prefix>/tick` until it differs from `baseline`, or panics after [`FLUSH_TIMEOUT`].
fn wait_for_tick_change(port: u16, prefix: &str, baseline: u64) -> u64 {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let tick = fetch_tick(port, prefix);
        if tick != baseline {
            return tick;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {FLUSH_TIMEOUT:?} waiting for GET {prefix}/tick to advance past \
                 the baseline {baseline}"
            );
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// End-to-end: open a markdown buffer, start the server through `open_in_browser`, and
/// exercise the pinned page, the `<p>/` redirect, `<p>/tick` and its bump after an edit, the
/// typed text in a re-render, a 404, and the reuse of the same server and URL.
#[test]
fn open_in_browser_serves_rendered_markdown_and_live_tick() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    wait_for_markdown_active(&core, &waiter);

    let (url, port, prefix) = open_preview(&core);
    let path = path_from_url(&url);
    assert_ne!(
        path,
        format!("{prefix}/"),
        "the pinned file must be served at its relpath below the prefix, not at the bare \
         prefix: {url:?}"
    );

    // `wolf-markdown` is render_html's body wrapper, `hello` the source text, and `/tick` and
    // `location.reload` the injected reload poller.
    let page = http_get(port, &path);
    let body = page.text();
    assert_eq!(
        page.status,
        HTTP_OK,
        "GET {path} must return 200; got {}",
        page.summary()
    );
    for (marker, what) in [
        (r#"class="wolf-markdown""#, "the wolf-markdown body wrapper"),
        ("hello", "the rendered source text"),
        ("/tick", "the reload script's tick route"),
        (
            "location.reload",
            "the reload script's location.reload() call",
        ),
    ] {
        assert!(
            body.contains(marker),
            "GET {path} must carry {what}, {marker:?}; got {}",
            page.summary()
        );
    }

    let redirect = http_get(port, &format!("{prefix}/"));
    assert_eq!(
        redirect.status,
        HTTP_FOUND,
        "GET {prefix}/ must 302-redirect to the pinned file; got {}",
        redirect.summary()
    );
    assert_eq!(
        redirect.header("location").as_deref(),
        Some(path.as_str()),
        "GET {prefix}/ must redirect to the returned URL's own path, prefix included. Another \
         location, such as the relpath without the prefix, sends the browser to a 404. Head: \
         {:?}",
        redirect.head
    );

    // The pin sends the buffer's tick at once, so `/tick` leaves 0 with no edit.
    let tick_before = wait_for_tick_change(port, &prefix, 0);

    // Same mutation as save_open.rs: `i` + typed text + <Esc>, then a flush.
    waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || {
        core.send_input(ch('i'));
        type_str(&core, EDIT_TOKEN);
        core.send_input(key(Key::Esc));
    });

    let tick_after = wait_for_tick_change(port, &prefix, tick_before);
    assert_ne!(
        tick_after, tick_before,
        "the changedtick must advance after editing the source buffer"
    );

    let page = http_get(port, &path);
    assert_eq!(
        page.status,
        HTTP_OK,
        "GET {path} after the edit must still return 200; got {}",
        page.summary()
    );
    assert!(
        page.text().contains(EDIT_TOKEN),
        "GET {path} after the edit must contain the newly typed text {EDIT_TOKEN:?}, since \
         the pinned file is rendered live; got {}",
        page.summary()
    );

    assert_not_found(
        port,
        &format!("{prefix}/nope"),
        PINNED_TOKEN,
        "no such file",
    );

    let url_again = core.open_in_browser();
    assert_eq!(
        url_again, url,
        "a second open_in_browser() on the same buffer must reuse the running server, so the \
         same port and prefix: a different port means a second server, a different prefix a \
         re-drawn token that breaks the open tab"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The server answers a request only when its `Host` is its own `127.0.0.1:<port>`, so a page
/// whose name an attacker rebinds to `127.0.0.1` reads nothing.
#[test]
fn the_host_header_must_be_the_servers_own() {
    let (core, waiter, _dir) = start_core_in_dir(PINNED_DOC);
    wait_for_markdown_active(&core, &waiter);
    let (url, port, _prefix) = open_preview(&core);
    let path = path_from_url(&url);

    let own = own_host(port);
    let served = request_with_host(port, &path, Some(&own));
    assert_eq!(
        served.status,
        HTTP_OK,
        "GET {path} with the server's own Host {own:?} must be 200; got {}. 403 means the \
         server refuses its own address and port, so the browser it hands the URL to gets \
         nothing; 404 means the URL's path is not the pinned document's.",
        served.summary()
    );
    assert!(
        served.text().contains(PINNED_TOKEN),
        "GET {path} with Host {own:?} must serve the pinned document's text {PINNED_TOKEN:?}; \
         got {}",
        served.summary()
    );

    for host in [
        Some(format!("evil.example:{port}")),
        Some(format!("localhost:{port}")),
        None,
    ] {
        let refused = request_with_host(port, &path, host.as_deref());
        assert_eq!(
            refused.status,
            HTTP_FORBIDDEN,
            "GET {path} with Host {host:?} must be refused with 403; got {}. 200 means a page \
             whose name rebinds to 127.0.0.1 reads the document; 404 means the request was \
             routed, so the Host check did not run first.",
            refused.summary()
        );
        assert!(
            !refused.text().contains(PINNED_TOKEN),
            "GET {path} with Host {host:?} must not hold the document's text; got {}",
            refused.summary()
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// Every route sits below the URL's random first segment, so a process that finds the port
/// but was not handed the URL can name no file, not even the tick.
#[test]
fn paths_without_the_url_prefix_are_refused() {
    let (core, waiter, _dir) = start_core_in_dir(PINNED_DOC);
    wait_for_markdown_active(&core, &waiter);
    let (url, port, prefix) = open_preview(&core);
    let path = path_from_url(&url);
    let relpath = path
        .strip_prefix(&format!("{prefix}/"))
        .unwrap_or_else(|| panic!("url {url:?} must hold the pinned relpath below {prefix}/"))
        .to_owned();

    let served = http_get(port, &path);
    assert!(
        served.status == HTTP_OK && served.text().contains(PINNED_TOKEN),
        "GET {path}, the URL open_in_browser returned, must serve the pinned document, or \
         the refusals below prove nothing; got {}",
        served.summary()
    );

    // The prefix with its last character changed: a near miss, not merely an absent prefix.
    let last = prefix.chars().last().expect("the prefix has a segment");
    let near_miss = format!(
        "{}{}",
        &prefix[..prefix.len() - last.len_utf8()],
        if last == '0' { '1' } else { '0' }
    );

    for target in [
        format!("/{relpath}"),
        format!("{near_miss}/{relpath}"),
        "/tick".to_owned(),
        "/".to_owned(),
        prefix.clone(),
    ] {
        assert_not_found(
            port,
            &target,
            PINNED_TOKEN,
            "a path that does not start with the URL's prefix and a slash",
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// No path with a segment that starts with a dot is served, whether it names a dot file, a
/// dot directory, or reaches a plain file through `..` or `.`, literal or percent-encoded.
#[test]
fn dot_segments_are_refused() {
    let (core, waiter, dir) = start_core_in_dir(DOC);
    wait_for_markdown_active(&core, &waiter);
    write_fixture(dir.path(), "note.md", NOTE_DOC.as_bytes());
    write_fixture(dir.path(), "sub/x.md", b"# Sub\n");
    write_fixture(dir.path(), ".git/config", GIT_CONFIG_TOKEN.as_bytes());
    write_fixture(
        dir.path(),
        ".git/notes.md",
        format!("# Notes\n\n{GIT_NOTES_TOKEN}\n").as_bytes(),
    );
    write_fixture(dir.path(), ".env", ENV_TOKEN.as_bytes());
    let (_url, port, prefix) = open_preview(&core);

    let plain = http_get(port, &format!("{prefix}/note.md"));
    assert!(
        plain.status == HTTP_OK && plain.text().contains(NOTE_TOKEN),
        "GET {prefix}/note.md must render the sibling, or the dotted paths to it below prove \
         nothing; got {}",
        plain.summary()
    );

    for (target, secret) in [
        (".git/config", GIT_CONFIG_TOKEN),
        (".env", ENV_TOKEN),
        (".git/notes.md", GIT_NOTES_TOKEN),
        ("../../etc/passwd", PASSWD_MARKER),
        ("%2e%2e/%2e%2e/etc/passwd", PASSWD_MARKER),
        ("sub/../note.md", NOTE_TOKEN),
        ("./note.md", NOTE_TOKEN),
        ("sub/%2e%2e/note.md", NOTE_TOKEN),
    ] {
        assert_not_found(
            port,
            &format!("{prefix}/{target}"),
            secret,
            "a path segment that starts with a dot",
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// A symlink without a dot in its name that resolves into a dot directory is refused, since
/// the dot rule applies to the resolved path below the root too.
#[test]
fn a_symlink_into_a_dot_directory_is_refused() {
    let (core, waiter, dir) = start_core_in_dir(DOC);
    wait_for_markdown_active(&core, &waiter);
    write_fixture(
        dir.path(),
        ".private/secret.md",
        format!("# Secret\n\n{SECRET_TOKEN}\n").as_bytes(),
    );
    write_fixture(
        dir.path(),
        "public/shown.md",
        format!("# Shown\n\n{SHOWN_TOKEN}\n").as_bytes(),
    );
    std::os::unix::fs::symlink(".private", dir.path().join("docs"))
        .expect("failed to symlink docs -> .private");
    std::os::unix::fs::symlink("public", dir.path().join("shared"))
        .expect("failed to symlink shared -> public");
    let (_url, port, prefix) = open_preview(&core);

    let linked = http_get(port, &format!("{prefix}/shared/shown.md"));
    assert!(
        linked.status == HTTP_OK && linked.text().contains(SHOWN_TOKEN),
        "GET {prefix}/shared/shown.md, through a symlink to a plain directory, must render, \
         or the refusal below may be the symlink's and not the dot rule's; got {}",
        linked.summary()
    );

    assert_not_found(
        port,
        &format!("{prefix}/docs/secret.md"),
        SECRET_TOKEN,
        "a resolved path below the root with a segment that starts with a dot",
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Only Markdown, the image types and the `woff2` font the stylesheet uses are served; text,
/// HTML, scripts, stylesheets and a file with no extension are refused.
#[test]
fn only_markdown_images_and_fonts_are_served() {
    let (core, waiter, dir) = start_core_in_dir(DOC);
    wait_for_markdown_active(&core, &waiter);
    write_fixture(dir.path(), "font.woff2", &WOFF2_BYTES);
    for (name, token) in REFUSED_TYPES {
        write_fixture(dir.path(), name, token.as_bytes());
    }
    let (_url, port, prefix) = open_preview(&core);

    let font = http_get(port, &format!("{prefix}/font.woff2"));
    assert_eq!(
        font.status,
        HTTP_OK,
        "GET {prefix}/font.woff2 must be served, since the stylesheet's faces are woff2; got {}",
        font.summary()
    );
    assert_eq!(
        font.header("content-type").as_deref(),
        Some("font/woff2"),
        "GET {prefix}/font.woff2 must carry Content-Type font/woff2; head: {:?}",
        font.head
    );
    assert_eq!(
        font.body, WOFF2_BYTES,
        "GET {prefix}/font.woff2 must send the file's bytes verbatim"
    );

    for (name, token) in REFUSED_TYPES {
        assert_not_found(
            port,
            &format!("{prefix}/{name}"),
            token,
            "a type that is neither Markdown nor an image nor a font",
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// A sibling Markdown file the pinned page links renders as a static snapshot from disk,
/// without the live-reload script, which only the pinned file carries.
#[test]
fn linked_markdown_sibling_renders_static() {
    let (core, waiter, dir) = start_core_in_dir(DOC);
    wait_for_markdown_active(&core, &waiter);
    write_fixture(dir.path(), "build.md", BUILD_DOC.as_bytes());
    let (_url, port, prefix) = open_preview(&core);

    let path = format!("{prefix}/build.md");
    let page = http_get(port, &path);
    let body = page.text();
    assert_eq!(
        page.status,
        HTTP_OK,
        "GET {path} must render the sibling file; got {}",
        page.summary()
    );
    assert!(
        body.contains(r#"class="wolf-markdown""#),
        "GET {path} must carry the wolf-markdown wrapper; got {}",
        page.summary()
    );
    assert!(
        body.contains(BUILD_TOKEN),
        "GET {path} must contain the sibling's text {BUILD_TOKEN:?}; got {}",
        page.summary()
    );
    assert!(
        !body.contains("location.reload"),
        "a linked, static page must not carry the live-reload script; got {}",
        page.summary()
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A linked image is served raw: `<p>/pic.png` is 200 with an image type and the exact
/// bytes written to disk, never lossily transcoded.
#[test]
fn linked_asset_serves_raw_bytes() {
    let (core, waiter, dir) = start_core_in_dir(DOC);
    wait_for_markdown_active(&core, &waiter);
    write_fixture(dir.path(), "pic.png", &PNG_BYTES);
    let (_url, port, prefix) = open_preview(&core);

    let path = format!("{prefix}/pic.png");
    let asset = http_get(port, &path);
    assert_eq!(
        asset.status,
        HTTP_OK,
        "GET {path} must serve the image; got {}",
        asset.summary()
    );
    assert_eq!(
        asset.header("content-type").as_deref(),
        Some("image/png"),
        "GET {path} must carry Content-Type image/png; head: {:?}",
        asset.head
    );
    assert_eq!(
        asset.body, PNG_BYTES,
        "GET {path} must send the written bytes verbatim"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A link to a Markdown file that does not exist is 404.
#[test]
fn missing_markdown_target_is_404() {
    let (core, waiter, _dir) = start_core_in_dir(DOC);
    wait_for_markdown_active(&core, &waiter);
    let (_url, port, prefix) = open_preview(&core);

    assert_not_found(
        port,
        &format!("{prefix}/does-not-exist.md"),
        PINNED_TOKEN,
        "no such file",
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Every response the server frames carries the preview's policy as a
/// `Content-Security-Policy` header, so a file opened as a page, such as an SVG holding a
/// script, runs under the policy too.
#[test]
fn every_response_carries_the_policy_header() {
    let (core, waiter, dir) = start_core_in_dir(PINNED_DOC);
    wait_for_markdown_active(&core, &waiter);
    write_fixture(dir.path(), "pic.png", &PNG_BYTES);
    let (url, port, prefix) = open_preview(&core);
    let own = own_host(port);
    let foreign = format!("evil.example:{port}");

    let line = format!(
        "Content-Security-Policy: {}",
        wolf_core::markdown::PREVIEW_CSP
    );
    for (what, target, host, status) in [
        (
            "the pinned page",
            path_from_url(&url),
            own.as_str(),
            HTTP_OK,
        ),
        (
            "an image",
            format!("{prefix}/pic.png"),
            own.as_str(),
            HTTP_OK,
        ),
        (
            "a 404",
            format!("{prefix}/nope"),
            own.as_str(),
            HTTP_NOT_FOUND,
        ),
        ("the tick", format!("{prefix}/tick"), own.as_str(), HTTP_OK),
        (
            "a 403",
            path_from_url(&url),
            foreign.as_str(),
            HTTP_FORBIDDEN,
        ),
    ] {
        let response = request_with_host(port, &target, Some(host));
        assert_eq!(
            response.status,
            status,
            "GET {target} with Host {host:?}, {what}, must be {status}; got {}",
            response.summary()
        );
        assert!(
            response.has_header_line(&line),
            "{what}, GET {target}, must carry the header line {line:?}. Missing means the \
             browser applies no header policy to it, so an SVG opened as a page runs its \
             script; another value means the header and PREVIEW_CSP disagree. Head: {:?}",
            response.head
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// With no root, as for an unnamed Markdown buffer whose working directory was removed, the
/// server serves the pinned buffer at `<p>/` and nothing else: neither a file it could reach
/// by an absolute path nor `/etc/passwd`.
#[test]
fn no_root_serves_the_pinned_buffer_alone() {
    let gone = tempfile::Builder::new()
        .prefix("wolf-gone-")
        .tempdir()
        .expect("failed to create the cwd to remove");
    let cwd = std::fs::canonicalize(gone.path()).expect("failed to canonicalize the cwd");
    let (core, _waiter) = start_core_at(cwd);

    // A raw `:enew` stays unnamed; `InputEvent::NewBuffer` would name it `Untitled.md`.
    ex_command(&core, "enew");
    ex_command(&core, "setlocal filetype=markdown");
    core.send_input(ch('i'));
    type_str(&core, UNNAMED_TOKEN);
    core.send_input(key(Key::Esc));

    let probes = tempfile::Builder::new()
        .prefix("wolf-probe-")
        .tempdir()
        .expect("failed to create the probe dir");
    let probe = probes.path().join("probe.txt");
    assert_eq!(
        probe_values(&core, &["bufname('%')", "&filetype", "getline(1)"], &probe),
        ["", "markdown", UNNAMED_TOKEN],
        "premise: `:enew`, `setlocal filetype=markdown` and the typed text must leave an \
         unnamed Markdown buffer holding {UNNAMED_TOKEN:?} current. A name means the buffer \
         has a path, so the root would come from it."
    );

    let outside_dir = tempfile::Builder::new()
        .prefix("wolf-outside-")
        .tempdir()
        .expect("failed to create the outside dir");
    let outside = outside_dir.path().join("outside.md");
    std::fs::write(&outside, format!("# Outside\n\n{OUTSIDE_TOKEN}\n"))
        .expect("failed to write outside.md");
    let outside = std::fs::canonicalize(&outside).expect("failed to canonicalize outside.md");

    gone.close().expect("failed to remove the core's cwd");
    assert_eq!(
        probe_values(&core, &["getcwd()"], &probe),
        [""],
        "premise: once its directory is removed, Neovim's getcwd() must be empty, so \
         open_in_browser finds no working directory to root the server at"
    );

    let (url, port, prefix) = open_preview(&core);
    assert_eq!(
        path_from_url(&url),
        format!("{prefix}/"),
        "an unnamed buffer's URL must be the bare prefix, {prefix}/; got {url:?}"
    );

    let page = http_get(port, &format!("{prefix}/"));
    assert_eq!(
        page.status,
        HTTP_OK,
        "GET {prefix}/ must render the unnamed buffer in place with no root; got {}. 302 \
         means it redirected to a relpath the buffer does not have; 404 means no root \
         refuses the pinned buffer too.",
        page.summary()
    );
    assert!(
        page.text().contains(UNNAMED_TOKEN),
        "GET {prefix}/ must render the unnamed buffer's text {UNNAMED_TOKEN:?}; got {}",
        page.summary()
    );

    let outside_rel = outside
        .to_str()
        .and_then(|path| path.strip_prefix('/'))
        .expect("the canonical outside path is absolute UTF-8");
    assert_not_found(
        port,
        &format!("{prefix}/{outside_rel}"),
        OUTSIDE_TOKEN,
        "no root, so no file below one",
    );
    assert_not_found(
        port,
        &format!("{prefix}/etc/passwd"),
        PASSWD_MARKER,
        "no root, so no file below one",
    );

    drop(outside_dir);
    core.shutdown().expect("shutdown should be Ok");
}

/// Edge case: with a non-markdown buffer active, `open_in_browser` returns an empty string
/// (there is no markdown source to preview).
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
    waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || {
        core.send_input(InputEvent::Open { path: txt })
    });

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
    let end = html.find("</head>").unwrap_or_else(|| {
        panic!(
            "the served page has no `</head>` ({} bytes): {:?}",
            html.len(),
            html.chars().take(160).collect::<String>()
        )
    });
    &html[..end + "</head>".len()]
}

/// Where `served` first differs from `expected`, with a short window of each, for a failure
/// message that cannot quote a whole head.
fn head_difference(served: &str, expected: &str) -> String {
    let at = served
        .bytes()
        .zip(expected.bytes())
        .position(|(a, b)| a != b)
        .unwrap_or(served.len().min(expected.len()));
    let window = |text: &str| {
        String::from_utf8_lossy(&text.as_bytes()[at..(at + 120).min(text.len())]).into_owned()
    };
    format!(
        "served {} bytes, expected {}; first difference at byte {at}: served {:?}, expected {:?}",
        served.len(),
        expected.len(),
        window(served),
        window(expected)
    )
}

/// The sources of the `script-src` directive in `head`'s content security policy meta.
fn served_script_sources(head: &str) -> Vec<String> {
    const OPEN: &str = "<meta http-equiv=\"Content-Security-Policy\" content=\"";
    let start = head.find(OPEN).unwrap_or_else(|| {
        panic!(
            "the served head ({} bytes) carries no content security policy meta",
            head.len()
        )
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
    write_fixture(dir.path(), "build.md", BUILD_DOC.as_bytes());
    let (url, port, prefix) = open_preview(&core);
    let path = path_from_url(&url);

    let expected = wolf_core::markdown::render_html(
        "",
        wolf_core::PreviewTheme::Default,
        wolf_core::WidthMode::Capped,
    );
    let expected_head = page_head(&expected);

    // A tick read on each side of the page, so the page's tick is the one <p>/tick reports.
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let (tick, pinned) = loop {
        let before = fetch_tick(port, &prefix);
        let page = http_get(port, &path);
        assert_eq!(
            page.status,
            HTTP_OK,
            "GET {path} must return 200; got {}",
            page.summary()
        );
        if fetch_tick(port, &prefix) == before {
            break (before, page.text());
        }
        assert!(
            Instant::now() < deadline,
            "GET {prefix}/tick never held still across a page fetch with nothing editing the \
             buffer"
        );
    };

    assert!(
        page_head(&pinned) == expected_head,
        "the pinned page's head must equal the head `render_html` emits, policy included. \
         A difference means the server served another head, or injected something into \
         it, such as its reload script ahead of the policy. {}",
        head_difference(page_head(&pinned), expected_head)
    );

    let sibling_page = http_get(port, &format!("{prefix}/build.md"));
    let sibling = sibling_page.text();
    assert_eq!(
        sibling_page.status,
        HTTP_OK,
        "GET {prefix}/build.md must return 200; got {}",
        sibling_page.summary()
    );
    assert!(
        page_head(&sibling) == expected_head,
        "a linked sibling's head must equal the in-app head too. A difference means a \
         static page is rendered with another width mode or theme, or without the policy. {}",
        head_difference(page_head(&sibling), expected_head)
    );

    let body = &pinned[page_head(&pinned).len()..];
    let open = format!("<script data-wolf-tick=\"{tick}\">");
    assert_eq!(
        pinned.matches("<script").count(),
        1,
        "the pinned page must carry exactly one script, the reload script: none means live \
         reload is gone, more means the server or the document added one. Body after the \
         head: {:?}",
        body.chars().take(400).collect::<String>()
    );
    let start = pinned.find(&open).unwrap_or_else(|| {
        panic!(
            "the pinned page's one script must open `{open}`, its tick in the attribute and \
             equal to GET {prefix}/tick. A tick written into the script text instead changes \
             the text, and so its hash, on every edit. Body after the head: {:?}",
            body.chars().take(400).collect::<String>()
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
