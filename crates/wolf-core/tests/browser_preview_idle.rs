//! Integration test for the browser preview server's idle stop: the server behind
//! `WolfCore::open_in_browser` stops once it has accepted no connection, and no
//! `open_in_browser` has re-pointed it, for its idle period, and the next `open_in_browser`
//! starts another under a prefix of its own.
//!
//! It is the only case in its binary because it sets `WOLF_BROWSER_PREVIEW_IDLE_MS`, which
//! the server reads when it starts, to [`TEST_IDLE_MS`]; libtest would run a neighbour's
//! server under it too. It drives a real, hermetic Neovim and a real loopback socket.
//!
//! Every connection the server accepts renews its period, a bare probe's included, so the
//! case waits out the period without connecting and then connects once.

mod common;

use std::time::Duration;

use common::{
    http_request, loopback_connect, own_host, path_from_url, port_from_url, prefix_from_url,
    wait_for_markdown_active, HttpResponse, LOOPBACK_URL_PREFIX,
};

/// The variable the server reads its idle period from, in milliseconds.
const IDLE_ENV: &str = "WOLF_BROWSER_PREVIEW_IDLE_MS";

/// The idle period this binary gives the server, in milliseconds.
const TEST_IDLE_MS: u64 = 4000;

/// How long after a request the case re-points the server, and then how long after the
/// re-point it requests again: each under [`TEST_IDLE_MS`], their sum over it.
///
/// So the second request lands 1.5 s before a renewed period ends and 1 s after an unrenewed
/// one did. A flake widens both constants, never narrows them.
const RENEW_AFTER: Duration = Duration::from_millis(2500);

/// How long past the idle period the case waits before it expects the port to refuse.
const STOP_MARGIN: Duration = Duration::from_millis(2000);

/// The text of the pinned document, which tells a served page from anything else.
const DOC: &str = "# Idle\n\nidlepreviewtoken\n";
/// The token of [`DOC`].
const DOC_TOKEN: &str = "idlepreviewtoken";

/// GETs `url`'s path from its port with the server's own `Host`, or `None` when refused.
fn get_url(url: &str) -> Option<HttpResponse> {
    let port = port_from_url(url);
    let path = path_from_url(url);
    http_request(port, &path, Some(&own_host(port)))
}

/// Asserts that `response` is the pinned document, served. `when` names the step, and
/// `refused` what a refused connection means there.
fn assert_served(response: Option<HttpResponse>, url: &str, when: &str, refused: &str) {
    let response = response.unwrap_or_else(|| {
        panic!("GET {url} {when} was refused, so the server had stopped: {refused}")
    });
    assert!(
        response.status == 200 && response.text().contains(DOC_TOKEN),
        "GET {url} {when} must serve the pinned document holding {DOC_TOKEN:?}; got {}",
        response.summary()
    );
}

/// The server's idle period is renewed by a re-point, it stops once the period passes with
/// no connection, and the next `open_in_browser` serves from a fresh server under another
/// prefix.
#[test]
fn the_server_stops_once_idle_and_the_next_open_starts_another() {
    std::env::set_var(IDLE_ENV, TEST_IDLE_MS.to_string());
    let test_idle = Duration::from_millis(TEST_IDLE_MS);

    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    wait_for_markdown_active(&core, &waiter);

    let url_a = core.open_in_browser();
    assert!(
        url_a.starts_with(LOOPBACK_URL_PREFIX),
        "open_in_browser() must return a loopback url; got {url_a:?}"
    );
    assert_served(
        get_url(&url_a),
        &url_a,
        "right after open_in_browser",
        "it stopped at once, or never listened",
    );

    std::thread::sleep(RENEW_AFTER);
    let url_renewed = core.open_in_browser();
    assert_eq!(
        url_renewed, url_a,
        "open_in_browser() within the idle period must re-point the running server and \
         return its same URL"
    );
    std::thread::sleep(RENEW_AFTER);
    assert_served(
        get_url(&url_a),
        &url_a,
        "after a re-point and a sleep that together outlast one idle period",
        "the re-point did not renew the idle period, so it ran out from the first GET",
    );

    // No connection until the period after that GET has passed: an accepted probe would
    // renew it.
    std::thread::sleep(test_idle + STOP_MARGIN);
    let port_a = port_from_url(&url_a);
    assert!(
        loopback_connect(port_a).is_none(),
        "127.0.0.1:{port_a} must refuse a connection {:?} after the last request, past the \
         {test_idle:?} idle period set through {IDLE_ENV}. An accepted connection means the \
         server never stops, or it ignored {IDLE_ENV} and kept its default period.",
        test_idle + STOP_MARGIN
    );

    let url_b = core.open_in_browser();
    assert!(
        url_b.starts_with(LOOPBACK_URL_PREFIX),
        "open_in_browser() after the server stopped must return a loopback url; got {url_b:?}"
    );
    assert_served(
        get_url(&url_b),
        &url_b,
        "from the open_in_browser() after the first server stopped",
        "open_in_browser re-pointed the stopped server and returned its URL instead of \
         starting another",
    );
    assert_ne!(
        prefix_from_url(&url_b),
        prefix_from_url(&url_a),
        "the server started after the first one stopped must draw a prefix of its own. The \
         same prefix means the token is not random, so a process that saw one URL can name \
         every later server's files."
    );

    core.shutdown().expect("shutdown should be Ok");
}
