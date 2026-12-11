//! Tests for `wolf_gnome::liveness_ui::liveness_ui_of`, the seam through which a GNOME tab asks
//! its core whether to restart a crashed Neovim: once core's `AUTO_RESTART_LIMIT` refuses, the
//! tab is left in its stopped state, the crash overlay saying the automatic restart failed, with
//! no restart scheduled and nothing painted.
//!
//! Requires `WOLF_NVIM_BIN`; `common::require_nvim_bin` panics rather than skipping. No display
//! and no compositor: `liveness_ui_of` takes the tab's core, not a widget, and the test restarts
//! the core itself where `shell.rs` would schedule a restart.

mod common;

use std::time::{Duration, Instant};

use wolf_core::{CoreApi, InputEvent, Key, KeyEvent, Liveness, SessionClient, AUTO_RESTART_LIMIT};
use wolf_gnome::liveness_ui::{
    liveness_ui_of, overlay_message, LivenessUi, OverlayMode, CRASHED_FAILED_MESSAGE,
};

use common::{start_served_sized, FlushWaiter, DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT};

/// The `:lua` line that SIGKILLs the Neovim that runs it: a crash, which leaves the core `Dead`.
const SELF_KILL: &str = "lua (vim.uv or vim.loop).kill(vim.fn.getpid(), 9)";

/// How often the death poll reads the core's liveness again.
const POLL: Duration = Duration::from_millis(50);

/// One unmodified key press of `key`.
fn press(core: &SessionClient, key: Key) {
    core.send_input(InputEvent::Key(KeyEvent {
        key,
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    }));
}

/// Types [`SELF_KILL`] as an Ex command, so the core's Neovim dies inside its own `:lua` line.
fn crash_own_nvim(core: &SessionClient) {
    press(core, Key::Char(':'));
    for c in SELF_KILL.chars() {
        press(core, Key::Char(c));
    }
    press(core, Key::Enter);
}

/// Polls until `core` reports `Dead`, panicking naming `what` killed it after [`FLUSH_TIMEOUT`].
fn wait_until_dead(core: &SessionClient, waiter: &FlushWaiter, what: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let liveness = core.liveness();
        if liveness == Liveness::Dead {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "liveness() must become Dead within {FLUSH_TIMEOUT:?} of {what}; it reads \
             {liveness:?}, so the kill never ran or the supervisor never saw the death"
        );
        waiter.drain();
        std::thread::sleep(POLL);
    }
}

/// G1.
#[test]
fn a_refused_restart_leaves_the_stopped_state() {
    let (core, waiter) = start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);

    let mut restarts = 0;
    let mut last = None;
    for round in 1..=AUTO_RESTART_LIMIT + 1 {
        let what = format!("SIGKILL round {round}");
        crash_own_nvim(&core);
        wait_until_dead(&core, &waiter, &what);
        let ui = liveness_ui_of(&core);
        if !ui.auto_restart {
            last = Some(ui);
            break;
        }
        assert_eq!(
            ui.overlay,
            OverlayMode::Crashed { retrying: true },
            "after {what}, a crash that core still restarts must show the overlay that promises \
             the restart: anything else tells the user to press the button for a restart that \
             is coming anyway"
        );
        let respawned = core
            .restart_nvim()
            .unwrap_or_else(|e| panic!("restart_nvim after {what} must be Ok, got {e:?}"));
        assert!(
            respawned,
            "restart_nvim after {what} must respawn (Ok(true)); Ok(false) left the dead nvim"
        );
        restarts += 1;
    }

    assert_eq!(
        restarts, AUTO_RESTART_LIMIT,
        "a tab must restart a Neovim that dies after each respawn exactly AUTO_RESTART_LIMIT \
         ({AUTO_RESTART_LIMIT}) times: more means liveness_ui_of does not take core's answer and \
         the tab restarts it forever; fewer means it refuses a restart core allows"
    );
    let stopped = LivenessUi {
        overlay: OverlayMode::Crashed { retrying: false },
        auto_restart: false,
        paint: false,
    };
    assert_eq!(
        last,
        Some(stopped),
        "the refused crash must leave the tab in its stopped state: None means no round was \
         refused; an auto_restart of true schedules the restart core refused; retrying: true \
         promises a restart that will never come; paint: true repaints a dead frame"
    );
    let ui = liveness_ui_of(&core);
    assert_eq!(
        ui, stopped,
        "asked again, the stopped tab must stay stopped: a stopped tab keeps getting wakes, from \
         its terminals and from tab switches, and a changed answer restarts the loop"
    );
    assert_eq!(
        overlay_message(ui.overlay),
        Some(CRASHED_FAILED_MESSAGE),
        "the stopped tab's overlay must say the automatic restart failed, leaving the button"
    );

    let respawned = core
        .restart_nvim()
        .expect("the user's restart of the stopped tab should be Ok");
    assert!(
        respawned,
        "the user's restart must respawn the stopped tab whatever core's count; Ok(false) means \
         the limit refuses the user too"
    );
    core.shutdown().expect("shutdown should be Ok");
}
