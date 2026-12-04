//! Integration tests for the Neovim->shell INTENT CHANNEL plus the init.lua
//! command/chord overrides and active-window tracking. These exercise CORE ONLY:
//! no front-end runs here, so nothing in these tests "acts" on a `FocusDir`
//! intent — which is exactly what makes the "focus is pure" assertion (test 4)
//! load-bearing.
//!
//! All tests drive a REAL, hermetic nvim (no mocks) via `WOLF_NVIM_BIN`; the
//! common helpers panic loudly if it is unset.
//!
//! Testing conventions (mirroring `redraw_multigrid.rs` / `current_file.rs`):
//!   * We NEVER assert literal `WinInfo.win` / `active_win` handle values. We use
//!     relative / membership assertions (a handle round-trips through
//!     `grid_for_win`; `active_win` equals a window present in `windows`; a focus
//!     target is "the window whose handle differs from the current `active_win`").
//!   * We never assume HashMap iteration order.
//!   * Intents arrive out-of-band (a `wolf_layout` rpcnotify), and structural
//!     snapshot changes (`win_pos` / grid creation / `win_close` / `wolf_active_win`)
//!     may lag and arrive across several flushes, so we POLL with a generous
//!     timeout, draining wakes / draining the intent queue each iteration, rather
//!     than waiting for a single flush.
//!
//! These tests rely on `LayoutIntent` deriving `Debug` (used in panic messages)
//! and on `SplitOrientation` / `FocusDir` deriving `Debug + Copy` (`expect_split`
//! returns a copied `SplitOrientation`, and both are formatted in panic messages).
//! `PartialEq` is not required by this file.

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{ch, ctrl, ex_command, key, poll_until, FlushWaiter, FLUSH_TIMEOUT, POLL_INTERVAL};
use wolf_core::{FocusDir, InputEvent, Key, LayoutIntent, Snapshot, SplitOrientation, WolfCore};

/// The outer/global grid id. Window content lives on grids `>= 2`; grid 1 is
/// never a window grid in these scenarios.
const GLOBAL_GRID: u64 = 1;

/// How long to let a (non-)event settle before asserting that something did NOT
/// change — long enough that a stray `wolf_active_win` would have arrived if it
/// were going to. Generous on purpose so the "focus is pure" negative assertion
/// cannot pass by mere luck of timing.
const SETTLE: Duration = Duration::from_secs(1);

/// Placeholder content for temp markdown files.
const DOC: &str = "# Layout Intents\nbody\n";

/// Polls `core.drain_intents()` until it yields a non-empty batch (or panics
/// after `timeout`), returning the first non-empty drain. Draining is what wakes
/// the queue side, so we simply call it on a fixed interval. `desc` describes the
/// awaited intent for the panic message.
///
/// Each <C-w> chord / ex-command under test enqueues exactly one `LayoutIntent`,
/// so the first non-empty drain is the batch we want; callers then assert on the
/// specific variant inside it.
fn drain_until_intent(core: &WolfCore, timeout: Duration, desc: &str) -> Vec<LayoutIntent> {
    let deadline = Instant::now() + timeout;
    loop {
        let intents = core.drain_intents();
        if !intents.is_empty() {
            return intents;
        }
        if Instant::now() >= deadline {
            panic!("timed out after {timeout:?} waiting for intent: {desc}");
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Sends a `<C-w>` chord followed by a single trailing key `c`. The harness sends
/// the ctrl-chord and the plain key as two separate input events (they coalesce
/// into one `nvim_input` in the pump), matching how `redraw_multigrid.rs` drives
/// `<C-w>w`.
fn ctrl_w_then(core: &WolfCore, c: char) {
    core.send_input(ctrl(Key::Char('w')));
    core.send_input(ch(c));
}

/// Waits until a single editor window grid (`>= 2`) exists and returns the
/// initial window count (the per-test baseline).
fn wait_for_initial_window(core: &WolfCore, waiter: &FlushWaiter) -> usize {
    poll_until(
        waiter,
        "the initial editor window grid (id != 1) to appear",
        || {
            let snap = core.read_snapshot();
            !snap.windows.is_empty() && snap.grids.keys().any(|&id| id != GLOBAL_GRID)
        },
        |&ok| ok,
    );
    core.read_snapshot().windows.len()
}

/// Returns the first `Split` intent in `intents`, or panics.
fn expect_split(intents: &[LayoutIntent], desc: &str) -> (SplitOrientation, i64, i64) {
    for i in intents {
        if let LayoutIntent::Split {
            orientation,
            from,
            win,
        } = i
        {
            return (*orientation, *from, *win);
        }
    }
    panic!("expected a Split intent ({desc}); got {intents:?}");
}

/// Convenience: does `snap.current_file` canonical-equal `expected`?
fn current_file_is(snap: &Snapshot, expected: &Path) -> bool {
    let want = std::fs::canonicalize(expected).ok();
    match (&snap.current_file, want) {
        (Some(have), Some(want)) => have == &want,
        _ => false,
    }
}

/// `<C-w>s` performs a real horizontal (stacked) split AND emits a
/// `Split { orientation: Horizontal, .. }` intent. The split must actually grow
/// the window count, and the new window handle must round-trip through
/// `grid_for_win`.
#[test]
fn ctrl_w_s_emits_horizontal_split() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    let base = wait_for_initial_window(&core, &waiter);
    // Discard any intents emitted during setup so we observe only the chord's.
    let _ = core.drain_intents();

    ctrl_w_then(&core, 's');

    let intents = drain_until_intent(&core, FLUSH_TIMEOUT, "Split from <C-w>s");
    let (orientation, from, win) = expect_split(&intents, "<C-w>s");
    assert!(
        matches!(orientation, SplitOrientation::Horizontal),
        "<C-w>s must map to a HORIZONTAL (stacked) split; got {orientation:?}"
    );
    assert_ne!(
        win, 0,
        "the split's new window handle should be a real (nonzero) i64"
    );
    assert_ne!(
        from, win,
        "the split's `from` (origin window) and `win` (new window) must differ"
    );

    // The split was PERFORMED: a second window now exists...
    poll_until(
        &waiter,
        "windows.len() to grow by one after <C-w>s",
        || core.read_snapshot().windows.len() == base + 1,
        |&ok| ok,
    );
    // ...and the intent's new window handle is bound to a grid we know about.
    poll_until(
        &waiter,
        "the split's new window handle to appear via grid_for_win",
        || core.read_snapshot().grid_for_win(win).is_some(),
        |&ok| ok,
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `<C-w>v` performs a real vertical (side-by-side) split AND emits a
/// `Split { orientation: Vertical, .. }` intent.
#[test]
fn ctrl_w_v_emits_vertical_split() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    let base = wait_for_initial_window(&core, &waiter);
    let _ = core.drain_intents();

    ctrl_w_then(&core, 'v');

    let intents = drain_until_intent(&core, FLUSH_TIMEOUT, "Split from <C-w>v");
    let (orientation, _from, win) = expect_split(&intents, "<C-w>v");
    assert!(
        matches!(orientation, SplitOrientation::Vertical),
        "<C-w>v must map to a VERTICAL (side-by-side) split; got {orientation:?}"
    );

    poll_until(
        &waiter,
        "windows.len() to grow by one after <C-w>v",
        || core.read_snapshot().windows.len() == base + 1,
        |&ok| ok,
    );
    poll_until(
        &waiter,
        "the split's new window handle to appear via grid_for_win",
        || core.read_snapshot().grid_for_win(win).is_some(),
        |&ok| ok,
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `has_pending_intents` reports an intent from the moment it is queued until `drain_intents`
/// takes it, and nothing before or after.
#[test]
fn a_pending_intent_is_reported_until_drained() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    wait_for_initial_window(&core, &waiter);
    let _ = core.drain_intents();
    assert!(
        !core.has_pending_intents(),
        "right after a drain no intent waits, so has_pending_intents must be false; true means it \
         reports something other than the queue drain_intents empties."
    );

    ctrl_w_then(&core, 'v');
    poll_until(
        &waiter,
        "has_pending_intents to report the Split intent <C-w>v queues; false throughout means it \
         never reads the queue",
        || core.has_pending_intents(),
        |&pending| pending,
    );
    // Lets any second intent of the chord land, so the drain below takes all of them.
    std::thread::sleep(SETTLE);
    let drained = core.drain_intents();
    expect_split(&drained, "the drain after has_pending_intents reported one");
    assert!(
        !core.has_pending_intents(),
        "drain_intents took {drained:?}, so has_pending_intents must be false again; true means \
         it does not read the queue drain_intents empties."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Typing `:vsplit<CR>`, which `init.lua`'s command-line routing hands to Wolf's split, emits a
/// vertical split intent and performs the split. `ex_interception.rs` covers the other
/// spellings.
#[test]
fn ex_vsplit_emits_vertical_split() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    let base = wait_for_initial_window(&core, &waiter);
    let _ = core.drain_intents();

    ex_command(&core, "vsplit");

    let intents = drain_until_intent(&core, FLUSH_TIMEOUT, "Split from :vsplit");
    let (orientation, _from, _win) = expect_split(&intents, ":vsplit");
    assert!(
        matches!(orientation, SplitOrientation::Vertical),
        ":vsplit must map to a VERTICAL split; got {orientation:?}"
    );

    poll_until(
        &waiter,
        "windows.len() to grow by one after :vsplit",
        || core.read_snapshot().windows.len() == base + 1,
        |&ok| ok,
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `<C-w>l` emits a `FocusDir { dir: Right, .. }` intent but, because focus moves
/// are PURE intents (the SHELL performs the focus change, and in this core-only
/// test nothing acts on the intent), the nvim focus — and hence `active_win` —
/// does NOT change. This is the load-bearing "focus is pure" assertion.
#[test]
fn ctrl_w_l_emits_focus_dir_and_does_not_change_nvim_focus() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    let base = wait_for_initial_window(&core, &waiter);
    let _ = core.drain_intents();

    // Make two side-by-side windows so a "focus right" is meaningful, then drain
    // (and discard) that split intent.
    ctrl_w_then(&core, 'v');
    let _ = drain_until_intent(&core, FLUSH_TIMEOUT, "Split from <C-w>v (setup)");
    poll_until(
        &waiter,
        "two windows after the setup <C-w>v",
        || core.read_snapshot().windows.len() == base + 1,
        |&ok| ok,
    );

    // Capture the active window AFTER the split settles (call it A). The vsplit
    // moved nvim focus to the new window, which fires WinEnter -> wolf_active_win.
    poll_until(
        &waiter,
        "active_win to be populated after the split",
        || core.read_snapshot().active_win.is_some(),
        |&ok| ok,
    );
    let win_a = core
        .read_snapshot()
        .active_win
        .expect("active_win should be Some after a split");

    // Now the focus chord: a PURE intent. It must NOT run the real <C-w>l.
    ctrl_w_then(&core, 'l');

    let intents = drain_until_intent(&core, FLUSH_TIMEOUT, "FocusDir from <C-w>l");
    assert!(
        intents.iter().any(|i| matches!(
            i,
            LayoutIntent::FocusDir {
                dir: FocusDir::Right,
                ..
            }
        )),
        "<C-w>l must emit a FocusDir {{ dir: Right, .. }} intent; got {intents:?}"
    );

    // Let any (erroneous) focus change settle, then assert focus did NOT move:
    // active_win is still A because no shell acted on the pure intent.
    let settle_deadline = Instant::now() + SETTLE;
    while Instant::now() < settle_deadline {
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
    let win_after = core.read_snapshot().active_win;
    assert_eq!(
        win_after,
        Some(win_a),
        "a <C-w>l focus move is a PURE intent: with no shell acting on it, nvim focus \
         (active_win) must stay put"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `focus_win(other)` changes `active_win` to the requested window, and
/// `current_file` follows to that window's buffer.
#[test]
fn focus_win_changes_active_and_current_file() {
    let (core, waiter, file_a) = common::start_core_with_temp_md(DOC);
    let base = wait_for_initial_window(&core, &waiter);
    let _ = core.drain_intents();

    // Two windows, focus now on the NEW window (both showing file A for the moment).
    ctrl_w_then(&core, 'v');
    let _ = drain_until_intent(&core, FLUSH_TIMEOUT, "Split from <C-w>v (setup)");
    poll_until(
        &waiter,
        "two windows after the setup <C-w>v",
        || core.read_snapshot().windows.len() == base + 1,
        |&ok| ok,
    );

    // Open a DIFFERENT file in the focused (new) window so the two panes show
    // distinct buffers; then current_file should track file B.
    let file_b = common::temp_md(DOC);
    core.send_input(InputEvent::Open {
        path: file_b.path().to_path_buf(),
    });
    poll_until(
        &waiter,
        "active_win populated and current_file == file B after :edit in the new window",
        || {
            let snap = core.read_snapshot();
            snap.active_win.is_some() && current_file_is(&snap, file_b.path())
        },
        |&ok| ok,
    );

    // The focus target is the window other than active_win (showing A), picked by membership,
    // never by literal handle value.
    let (active_b, target) = {
        let snap = core.read_snapshot();
        let active = snap.active_win.expect("active_win should be Some");
        let target = snap
            .windows
            .values()
            .map(|w| w.win)
            .find(|&w| w != 0 && w != active)
            .expect("a second, distinct window handle should exist after the split");
        (active, target)
    };
    assert_ne!(
        target, active_b,
        "the focus target must differ from the active window"
    );

    // Drive focus from the shell side.
    core.focus_win(target);

    // active_win flips to the requested window...
    poll_until(
        &waiter,
        "active_win to become the focus_win target",
        || core.read_snapshot().active_win == Some(target),
        |&ok| ok,
    );
    // ...and current_file follows to the target window's buffer (file A).
    poll_until(
        &waiter,
        "current_file to follow focus back to file A",
        || current_file_is(&core.read_snapshot(), file_a.path()),
        |&ok| ok,
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `<C-w>c` with multiple windows performs a guarded `nvim_win_close`, so the
/// window count drops back by one (observed via the `win_close` redraw event).
#[test]
fn ctrl_w_c_closes_pane_when_multiple() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    let base = wait_for_initial_window(&core, &waiter);
    let _ = core.drain_intents();

    // Make two windows to have one to close.
    ctrl_w_then(&core, 'v');
    let _ = drain_until_intent(&core, FLUSH_TIMEOUT, "Split from <C-w>v (setup)");
    poll_until(
        &waiter,
        "two windows after the setup <C-w>v",
        || core.read_snapshot().windows.len() == base + 1,
        |&ok| ok,
    );

    // Close the focused window.
    ctrl_w_then(&core, 'c');
    poll_until(
        &waiter,
        "windows.len() to drop back by one after <C-w>c",
        || core.read_snapshot().windows.len() == base,
        |&ok| ok,
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Typing `:q<CR>` (routed to `do_quit` by `init.lua`) with multiple windows
/// performs a guarded `nvim_win_close`, so the window count drops back by one —
/// exactly like `<C-w>c`. The buffer is unmodified, so `force = false` closes the
/// active pane cleanly. Mirrors `ctrl_w_c_closes_pane_when_multiple`.
#[test]
fn ex_q_closes_pane_when_multiple() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    let base = wait_for_initial_window(&core, &waiter);
    let _ = core.drain_intents();

    // Make two windows to have one to close.
    ctrl_w_then(&core, 'v');
    let _ = drain_until_intent(&core, FLUSH_TIMEOUT, "Split from <C-w>v (setup)");
    poll_until(
        &waiter,
        "two windows after the setup <C-w>v",
        || core.read_snapshot().windows.len() == base + 1,
        |&ok| ok,
    );

    // Close the focused pane via `:q`, which init.lua's command-line routing hands to do_quit.
    ex_command(&core, "q");
    poll_until(
        &waiter,
        "windows.len() to drop back by one after :q",
        || core.read_snapshot().windows.len() == base,
        |&ok| ok,
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Types the normal-mode `keys` with two panes open and asserts the pane count drops back to
/// `base`: `keys` closed the current pane alone, rather than the tab through `close_tab`,
/// which in this core-only test leaves the count at `base + 1`.
fn assert_normal_keys_close_one_of_two_panes(keys: &str) {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    let base = wait_for_initial_window(&core, &waiter);
    let _ = core.drain_intents();

    // Make two windows to have one to close.
    ctrl_w_then(&core, 'v');
    let _ = drain_until_intent(&core, FLUSH_TIMEOUT, "Split from <C-w>v (setup)");
    poll_until(
        &waiter,
        "two windows after the setup <C-w>v",
        || core.read_snapshot().windows.len() == base + 1,
        |&ok| ok,
    );

    for c in keys.chars() {
        core.send_input(ch(c));
    }
    poll_until(
        &waiter,
        &format!(
            "windows.len() to drop back by one after {keys}; staying at two panes means {keys} \
             closed the tab through close_tab instead of the current pane"
        ),
        || core.read_snapshot().windows.len() == base,
        |&ok| ok,
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Normal-mode `ZZ` with multiple windows closes only the current pane, as `:q` does above.
#[test]
fn zz_closes_pane_when_multiple() {
    assert_normal_keys_close_one_of_two_panes("ZZ");
}

/// Normal-mode `ZQ` with multiple windows closes only the current pane, as `:q!` does.
#[test]
fn zq_closes_pane_when_multiple() {
    assert_normal_keys_close_one_of_two_panes("ZQ");
}

/// Typing `:qa<CR>` (routed to `do_quit({ all = true })` by `init.lua`) with multiple
/// windows must NOT merely drop the pane count — unlike `:q`, which closes just the
/// active pane (see `ex_q_closes_pane_when_multiple` above). `:qa` always takes the
/// close-tab branch, notifying `close_tab` for the front-end to close the tab, and in
/// this core-only test nothing acts on that command, so the nvim pane count stays put.
/// This is the NEGATIVE half of the differentiator; the POSITIVE close_tab proof lives
/// in `commands.rs::ex_qa_emits_close_tab_when_multiple_panes`. Mirrors
/// `ex_q_closes_pane_when_multiple`'s setup and the SETTLE style of
/// `ctrl_w_c_noop_on_last_window`.
#[test]
fn ex_qa_does_not_merely_drop_pane_count() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    let base = wait_for_initial_window(&core, &waiter);
    let _ = core.drain_intents();

    // Make two windows so this is genuinely the multi-pane case.
    ctrl_w_then(&core, 'v');
    let _ = drain_until_intent(&core, FLUSH_TIMEOUT, "Split from <C-w>v (setup)");
    poll_until(
        &waiter,
        "two windows after the setup <C-w>v",
        || core.read_snapshot().windows.len() == base + 1,
        |&ok| ok,
    );

    // `:qa` reaches do_quit's always-close branch, which notifies `close_tab` (see commands.rs),
    // not a pane close, so the nvim pane count must not drop back to `base`.
    ex_command(&core, "qa");

    // Let any (erroneous) pane close settle, draining wakes on the interval like the
    // negative tests do, then assert the pane count did NOT drop to `base`.
    let settle_deadline = Instant::now() + SETTLE;
    while Instant::now() < settle_deadline {
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
    assert_ne!(
        core.read_snapshot().windows.len(),
        base,
        "with multiple panes, :qa must NOT merely drop the pane count (it closes the whole \
         tab via close_tab instead); the pane count should stay above the single-pane base"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `<C-w>c` on the LAST window is a no-op (the Lua guard refuses to close the
/// final window), so the window count is unchanged and nvim stays alive (a
/// subsequent edit still produces a flush).
#[test]
fn ctrl_w_c_noop_on_last_window() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    let base = wait_for_initial_window(&core, &waiter);
    // A freshly opened single file is exactly one editor window, so `base == 1`
    // here; the guard must refuse to close it.
    assert_eq!(
        base, 1,
        "expected exactly one window before the last-window close test"
    );
    let _ = core.drain_intents();

    // Attempt to close the only window.
    ctrl_w_then(&core, 'c');

    // Let any (erroneous) close settle, then assert nothing was removed.
    let settle_deadline = Instant::now() + SETTLE;
    while Instant::now() < settle_deadline {
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
    assert_eq!(
        core.read_snapshot().windows.len(),
        base,
        "the last-window guard must refuse to close the only window"
    );

    // nvim is still alive: a subsequent edit draws its `x` on row 0. `DOC` holds no `x`, so a
    // late frame that is not the edit's cannot pass this.
    core.send_input(ch('i'));
    core.send_input(ch('x'));
    core.send_input(key(Key::Esc));
    poll_until(
        &waiter,
        "the typed `x` on row 0 of the active grid; never means nvim was not still alive and \
         taking input after the refused close",
        || core.read_snapshot().active_grid().row_text(0),
        |row| row.contains('x'),
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A `WinEnter` (here triggered by a split and then by `focus_win`) updates
/// `active_win`, and the value always names a window present in `windows`.
#[test]
fn win_enter_updates_active_win() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    let base = wait_for_initial_window(&core, &waiter);
    let _ = core.drain_intents();

    // Split: WinEnter on the new window updates active_win.
    ctrl_w_then(&core, 'v');
    let _ = drain_until_intent(&core, FLUSH_TIMEOUT, "Split from <C-w>v (setup)");
    poll_until(
        &waiter,
        "two windows after the setup <C-w>v",
        || core.read_snapshot().windows.len() == base + 1,
        |&ok| ok,
    );
    poll_until(
        &waiter,
        "active_win to be populated and present in windows after the split",
        || {
            let snap = core.read_snapshot();
            snap.active_win
                .is_some_and(|a| snap.windows.values().any(|w| w.win == a))
        },
        |&ok| ok,
    );

    // Focus the other window; active_win updates to it (also a WinEnter).
    let (active, target) = {
        let snap = core.read_snapshot();
        let active = snap.active_win.expect("active_win should be Some");
        let target = snap
            .windows
            .values()
            .map(|w| w.win)
            .find(|&w| w != 0 && w != active)
            .expect("a second, distinct window handle should exist after the split");
        (active, target)
    };
    assert_ne!(
        target, active,
        "the focus target must differ from the active window"
    );

    core.focus_win(target);
    poll_until(
        &waiter,
        "active_win to update to the focused window via WinEnter",
        || {
            let snap = core.read_snapshot();
            snap.active_win == Some(target) && snap.windows.values().any(|w| w.win == target)
        },
        |&ok| ok,
    );

    core.shutdown().expect("shutdown should be Ok");
}
