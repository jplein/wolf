//! Real-nvim coverage of the wakes and `Snapshot::generation` advances that core's out-of-band
//! `wolf_*` notifications cause: one that repeats the published value fires no wake and leaves
//! `generation` where it was, and one that changes its facet wakes once and advances it once.
//!
//! The typed `:` lines that drive each case draw, and every redraw flush publishes once, which
//! advances `seq` and `generation` by one each, and wakes once. So across two quiet readings the
//! handlers' own wakes are the wakes less the flushes, and their own advances of `generation` are
//! its advance less `seq`'s. A typed key dismisses a showing toast, which advances `generation`
//! with no flush, so each case first asserts that no toast shows.
//!
//! `updatetime` is raised first, so `CursorHold` sends nothing during a case.

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{
    active_window, count_notifications, ex_command, fresh_cwd, notification_count,
    start_core_recording, FlushWaiter, WakeLog, FLUSH_TIMEOUT, POLL_INTERVAL,
};
use wolf_core::WolfCore;

/// How long the wake count, `seq` and `generation` must hold still for a reading to count as
/// quiet. Widen it if a case flakes on a late flush.
const QUIET_FOR: Duration = Duration::from_millis(500);

/// Triggers that make `init.lua` send a notification repeating what core already publishes,
/// each with the notification counted to prove it was sent.
const UNCHANGED_TRIGGERS: &[(&str, &str)] = &[
    (
        "lua _G.wolf_emit_full_width(); _G.wolf_emit_previews()",
        "wolf_full_width",
    ),
    ("lua vim.cmd('doautocmd WinEnter')", "wolf_active_win"),
    ("lua vim.cmd('doautocmd TabEnter')", "wolf_tabpage"),
    ("lua vim.cmd('doautocmd DirChanged')", "wolf_tab_cwds"),
    ("lua vim.cmd('doautocmd ColorScheme')", "wolf_theme"),
];

/// The trigger that flips the active window's buffer to full width and sends the change.
const FULL_WIDTH_ON: &str = "lua vim.b.wolf_full_width = true; _G.wolf_emit_full_width()";

/// What a front-end can count at one moment: wakes so far, and the published `seq` and
/// `generation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reading {
    /// Wakes the recording channel has seen since the core started.
    wakes: usize,
    /// The published redraw `seq`.
    seq: u64,
    /// The published change counter.
    generation: u64,
}

impl Reading {
    /// One reading, its snapshot fields taken under one read guard.
    fn now(core: &WolfCore, log: &WakeLog) -> Self {
        let wakes = log.instants().len();
        let snap = core.read_snapshot();
        Self {
            wakes,
            seq: snap.seq,
            generation: snap.generation,
        }
    }
}

/// A [`Reading`] that held still for [`QUIET_FOR`], so no flush or wake is in flight. Panics,
/// naming `when`, when none holds still within [`FLUSH_TIMEOUT`].
fn quiet_reading(core: &WolfCore, waiter: &FlushWaiter, log: &WakeLog, when: &str) -> Reading {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut last = Reading::now(core, log);
    let mut since = Instant::now();
    loop {
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
        let seen = Reading::now(core, log);
        if seen != last {
            last = seen;
            since = Instant::now();
        } else if since.elapsed() >= QUIET_FOR {
            return seen;
        }
        assert!(
            Instant::now() < deadline,
            "{when}: wakes, seq and generation never held still for {QUIET_FOR:?} within \
             {FLUSH_TIMEOUT:?}; the last reading was {last:?}"
        );
    }
}

/// What happened between two quiet readings, with the flushes taken out.
#[derive(Debug)]
struct Delta {
    /// Wakes in all.
    wakes: usize,
    /// Flushes, each of which advanced `seq` once.
    flushes: u64,
    /// Advances of `generation` in all.
    generations: u64,
}

impl Delta {
    /// The change from `before` to `after`.
    fn between(before: Reading, after: Reading) -> Self {
        Self {
            wakes: after.wakes - before.wakes,
            flushes: after.seq.wrapping_sub(before.seq),
            generations: after.generation.wrapping_sub(before.generation),
        }
    }

    /// Wakes that were not a flush's, as an `i128` so an excess of flushes shows as negative.
    fn handler_wakes(&self) -> i128 {
        i128::try_from(self.wakes).expect("a wake count fits an i128") - i128::from(self.flushes)
    }

    /// Advances of `generation` that were not a flush's.
    fn out_of_band_generations(&self) -> i128 {
        i128::from(self.generations) - i128::from(self.flushes)
    }
}

/// Asserts, naming `when`, that no toast shows, since the next typed key would dismiss it.
fn assert_no_toast(core: &WolfCore, when: &str) {
    let visible = core.read_snapshot().toast.visible;
    assert!(
        !visible,
        "premise, {when}: no toast may show, because a typed key dismisses it and that \
         advances generation with no flush; the toast is visible"
    );
}

/// Starts a core in a fresh cwd with `updatetime` raised, recording its wakes.
fn start() -> (WolfCore, FlushWaiter, WakeLog) {
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("the fresh cwd canonicalizes");
    let (core, waiter, log) = start_core_recording(cwd);
    ex_command(&core, "set updatetime=600000");
    (core, waiter, log)
}

/// Each notification that repeats the published value fires no wake and advances no generation.
#[test]
fn an_unchanged_notification_fires_no_wake_and_leaves_generation() {
    let (core, waiter, log) = start();
    let probe_dir = tempfile::tempdir().expect("failed to create the count probe dir");
    let probe = probe_dir.path().join("count.txt");

    for &(trigger, name) in UNCHANGED_TRIGGERS {
        count_notifications(&core);
        let before = quiet_reading(&core, &waiter, &log, &format!("before `{trigger}`"));
        assert_no_toast(&core, &format!("before `{trigger}`"));

        ex_command(&core, trigger);
        let after = quiet_reading(&core, &waiter, &log, &format!("after `{trigger}`"));
        let delta = Delta::between(before, after);

        assert_eq!(
            delta.handler_wakes(),
            0,
            "`{trigger}` re-sends values core already publishes, so no handler may wake: left is \
             the wakes less the flushes. {delta:?}, from {before:?} to {after:?}"
        );
        assert_eq!(
            delta.out_of_band_generations(),
            0,
            "`{trigger}` re-sends values core already publishes, so generation may advance only \
             with the flushes: left is its advance less seq's. {delta:?}, from {before:?} to \
             {after:?}"
        );
        assert_no_toast(&core, &format!("after `{trigger}`"));
        assert_counted(&core, name, trigger, &probe);
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// Asserts that `trigger` made Neovim send at least one `name`, so its case tested a notification.
fn assert_counted(core: &WolfCore, name: &str, trigger: &str, probe: &Path) {
    let sent = notification_count(core, name, probe);
    assert!(
        sent >= 1,
        "premise: `{trigger}` must make init.lua send {name}, or its case tested no \
         notification; Neovim sent {sent}"
    );
}

/// A notification that changes its facet wakes once and advances generation once.
#[test]
fn a_changed_facet_wakes_once_and_advances_generation_once() {
    let (core, waiter, log) = start();
    let win = active_window(&core, &waiter);
    let before = quiet_reading(&core, &waiter, &log, "before the full-width flip");
    assert!(
        !core.full_width_for_win(win),
        "premise: the active window {win} must not be full width before the flip, or the flip \
         changes nothing"
    );
    assert_no_toast(&core, "before the full-width flip");

    ex_command(&core, FULL_WIDTH_ON);
    let after = quiet_reading(&core, &waiter, &log, "after the full-width flip");
    let delta = Delta::between(before, after);

    assert!(
        core.full_width_for_win(win),
        "premise: `{FULL_WIDTH_ON}` must make the active window {win} full width, or the case \
         changed no facet"
    );
    assert_eq!(
        delta.handler_wakes(),
        1,
        "one changed wolf_full_width must wake exactly once beyond the flushes: left is the \
         wakes less the flushes. {delta:?}, from {before:?} to {after:?}"
    );
    assert_eq!(
        delta.out_of_band_generations(),
        1,
        "one changed wolf_full_width must advance generation exactly once beyond the flushes: \
         left is its advance less seq's. {delta:?}, from {before:?} to {after:?}"
    );
    assert_no_toast(&core, "after the full-width flip");

    core.shutdown().expect("shutdown should be Ok");
}
