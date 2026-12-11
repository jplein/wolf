//! Tests for `wolf_gnome::refusal`, the surface every refused or failed user action says why
//! through: `shows_in_toast`'s table over a tab's liveness, and `refuse` reaching a real
//! Neovim's message toast, sentence-cased, through a tab's core served inside the app.
//!
//! The toast case requires `WOLF_NVIM_BIN`; `common::require_nvim_bin` panics rather than
//! skipping. No display and no compositor: `refuse` takes the tab's core cell, not a widget.

mod common;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use wolf_core::{ClientOptions, CoreApi, Liveness, SessionClient};
use wolf_gnome::refusal::{refuse, shows_in_toast};
use wolf_gnome::tab_core::TabCore;
use wolf_gnome::tab_view::CoreCell;

use common::{config, wake_channel, FlushWaiter, FLUSH_TIMEOUT};

/// The site text the toast case refuses with, lowercase as a site writes it.
const SITE_TEXT: &str = "save not performed: the refusal test's reason";

/// What the toast must show for [`SITE_TEXT`]: its first character uppercased.
const TOAST_TEXT: &str = "Save not performed: the refusal test's reason";

/// How often the toast case reads the snapshot again.
const POLL: Duration = Duration::from_millis(50);

/// G1.
#[test]
fn only_an_alive_neovim_shows_a_refusal() {
    let rows = [
        (
            Some(Liveness::Alive),
            true,
            "a live Neovim, the only one whose toast the user sees in context",
        ),
        (
            Some(Liveness::NotResponding),
            false,
            "a stalled Neovim, under the stall overlay, which already says why",
        ),
        (
            Some(Liveness::Dead),
            false,
            "a dead Neovim, under the crash overlay; an echo queued to it would show after a \
             restart",
        ),
        (
            None,
            false,
            "a tab whose core is gone, with no Neovim to echo in",
        ),
    ];
    for (liveness, want, case) in rows {
        assert_eq!(
            shows_in_toast(liveness),
            want,
            "shows_in_toast({liveness:?}), {case}, must be {want}. True for a stalled or dead \
             Neovim queues an echo that shows out of context after a restart; false for a live \
             one leaves the refusal in the log alone, where a user launched from the desktop \
             never sees it"
        );
    }
}

/// The toast's lines, each its chunks' text, joined with `\n`.
fn toast_text(cell: &CoreCell) -> String {
    let core = cell.borrow();
    let core = core.as_ref().expect("the toast case's core was taken out");
    let snap = core.read_snapshot();
    snap.toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|chunk| chunk.text.as_str()).collect())
        .collect::<Vec<String>>()
        .join("\n")
}

/// Reads the toast until it holds `want` or [`FLUSH_TIMEOUT`] passes, and returns the last read.
fn wait_for_toast(cell: &CoreCell, waiter: &FlushWaiter, want: &str) -> String {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let seen = toast_text(cell);
        if seen.contains(want) || Instant::now() >= deadline {
            return seen;
        }
        waiter.drain();
        std::thread::sleep(POLL);
    }
}

/// G2.
#[test]
fn a_refusal_reaches_an_alive_cores_toast() {
    let (wake, waiter) = wake_channel();
    let client = SessionClient::start_in_process(
        config(common::DEFAULT_COLS, common::DEFAULT_ROWS),
        wake,
        ClientOptions::default(),
    )
    .expect("SessionClient::start_in_process failed (is WOLF_NVIM_BIN a valid nvim?)");
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    assert_eq!(
        client.liveness(),
        Liveness::Alive,
        "premise: a core that just flushed must be Alive, or refuse rightly echoes nothing"
    );
    let cell: CoreCell = Rc::new(RefCell::new(Some(TabCore {
        client: Box::new(client),
        session: None,
        machine: None,
    })));
    let before = toast_text(&cell);
    assert!(
        !before.contains(TOAST_TEXT),
        "premise: the toast must not hold {TOAST_TEXT:?} before the refusal; it reads {before:?}"
    );

    refuse(Some(&cell), SITE_TEXT);

    let seen = wait_for_toast(&cell, &waiter, TOAST_TEXT);
    assert!(
        seen.contains(TOAST_TEXT),
        "refuse on an Alive core must show {TOAST_TEXT:?} in its toast; after {FLUSH_TIMEOUT:?} it \
         reads {seen:?}. An empty toast means refuse only logged; {SITE_TEXT:?} itself means it \
         echoed the site's text without sentence-casing it"
    );

    let Some(core) = cell.borrow_mut().take() else {
        panic!("the toast case's core was taken out");
    };
    core.close(false);
}
