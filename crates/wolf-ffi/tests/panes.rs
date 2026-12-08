//! Integration test for the `wolf-ffi` split-panes bridge surface.
//!
//! This drives the RUST half of the swift-bridge pane machinery against a REAL,
//! hermetic Neovim — NO mocks, per the project testing policy. It is the sibling
//! of `tree_search.rs` / `file_search.rs` (same staging, reusing
//! `tests/common/mod.rs`) but exercises the pane surface:
//!
//!   * `WolfCoreHandle::windows() -> Vec<FfiWinInfo>` (`grid()`, `win()`,
//!     `hidden()`)
//!   * `WolfCoreHandle::active_win() -> i64`
//!   * `WolfCoreHandle::grid_for_win(win: i64) -> u64`
//!   * `WolfCoreHandle::read_frame_for_grid(grid: u64) -> FfiFrame`
//!   * `WolfCoreHandle::drain_intents() -> Vec<FfiLayoutIntent>` (`kind()`,
//!     `orientation()`, `dir()`, `from()`, `win()`)
//!   * `WolfCoreHandle::resize_grid(grid: u64, cols: u16, rows: u16)`
//!   * `WolfCoreHandle::focus_win(win: i64)`
//!
//! The `//crates/wolf-ffi:panes` `rust_test` target runs this file under Bazel.
//!
//! ## Discriminant contract
//!
//! Intent kind: SPLIT = 0, FOCUS_DIR = 1. Orientation: HORIZONTAL = 0,
//! VERTICAL = 1. These MUST match `mod intent_kind` / `mod orientation` in
//! `wolf-ffi/src/discriminants.rs` and the Swift `Orientation` / `FocusDir` ports.
//!
//! ## What this asserts
//!
//! Starting from a single editor window, a `:vsplit` emits a VERTICAL SPLIT intent
//! naming a new window distinct from the original; the new window grid then
//! appears in `windows()` and reads a non-empty per-grid frame; `resize_grid`
//! drives that grid's authoritative size; `focus_win` moves `active_win`; and a
//! `:close` from the focused window makes its grid vanish from `windows()` (no
//! close intent — close is observed via the window disappearing), with the outer
//! grid 1 still present for the cmdline strip.

mod common;

use common::{live_windows, poll_last, send_ex_command, start_attached, WINDOW_GRID_MIN};

// -- Layout-intent discriminants (mirror `mod intent_kind`) -------------------
/// `FfiLayoutIntent::kind()` for a window SPLIT.
const INTENT_KIND_SPLIT: u8 = 0;
/// `SplitOrientation::Vertical` discriminant (side-by-side, `:vsplit`).
const ORIENTATION_VERTICAL: u8 = 1;

// -- Window grids -------------------------------------------------------------
/// The outer global grid id (painted by the cmdline strip).
const OUTER_GRID: u64 = 1;

// -- Resize target ------------------------------------------------------------
/// New-pane resize width — clearly smaller than the 80-col start so the change is
/// unambiguous.
const RESIZE_COLS: u16 = 40;
/// New-pane resize height.
const RESIZE_ROWS: u16 = 20;

#[test]
fn panes_split_resize_focus_close() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // A fresh temp cwd (it is nvim's working dir + search root, so it must outlive the session), kept
    // alive until after `shutdown()`, then dropped explicitly at the end.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");

    // --- 1. Attach ---------------------------------------------------------
    let handle = start_attached(tmp.path());

    // --- 2. Baseline: exactly one window grid >= 2, which may surface a beat after the first frame.
    let baseline = poll_last(|| live_windows(&handle), |baseline| !baseline.is_empty());
    assert_eq!(
        baseline.len(),
        1,
        "exactly one editor window grid at startup (got {baseline:?})"
    );
    let (original_grid, original_win) = baseline[0];
    assert!(
        original_grid >= WINDOW_GRID_MIN,
        "the editor window grid should be >= {WINDOW_GRID_MIN} (got {original_grid})"
    );

    // active_win() is nonzero and equals the only window.
    let active = handle.active_win();
    assert_ne!(
        active, 0,
        "active_win() should be nonzero with a live window"
    );
    assert_eq!(
        active, original_win,
        "active_win() should equal the only window (active={active}, win={original_win})"
    );

    // grid_for_win(win) round-trips to the baseline grid.
    assert_eq!(
        handle.grid_for_win(original_win),
        original_grid,
        "grid_for_win(original_win) should equal the baseline grid"
    );

    // The baseline grid reads a non-empty per-grid frame.
    assert!(
        handle.read_frame_for_grid(original_grid).cols() > 0,
        "read_frame_for_grid(original_grid) should report a non-empty frame"
    );

    // --- 3. Trigger a vsplit; poll drain_intents() for a SPLIT intent.
    // `:vsplit` over `<C-w>v`: both emit the intent, but the Ex path is deterministic headless.
    send_ex_command(&handle, ":vsplit");

    // drain_intents() DRAINS, so poll until a drain holds a SPLIT, capturing the
    // (orientation, from, win) scalars of its last one.
    let split = poll_last(
        || {
            handle
                .drain_intents()
                .iter()
                .rev()
                .find(|intent| intent.kind() == INTENT_KIND_SPLIT)
                .map(|intent| (intent.orientation(), intent.from(), intent.win()))
        },
        Option::is_some,
    );
    let (split_orientation, split_from, new_win) =
        split.expect("a :vsplit should emit a SPLIT layout intent within the timeout");
    assert_eq!(
        split_orientation, ORIENTATION_VERTICAL,
        "a :vsplit should carry orientation VERTICAL ({ORIENTATION_VERTICAL})"
    );
    assert_eq!(
        split_from, original_win,
        "the SPLIT intent's from() should be the original window \
         (from={split_from}, original={original_win})"
    );
    assert_ne!(
        new_win, 0,
        "the SPLIT intent's win() should be a nonzero new handle"
    );
    assert_ne!(
        new_win, original_win,
        "the SPLIT intent's win() should be DISTINCT from the original window"
    );

    // --- 4. Poll windows() until TWO window grids ---------------------------
    let after_split = poll_last(
        || live_windows(&handle),
        |after_split| after_split.len() >= 2,
    );
    assert_eq!(
        after_split.len(),
        2,
        "after :vsplit there should be exactly two window grids (got {after_split:?})"
    );
    assert!(
        after_split.iter().any(|(_, win)| *win == new_win),
        "the new window {new_win} should be present in windows() (got {after_split:?})"
    );

    // grid_for_win(newWin) is nonzero and distinct from the original grid.
    let new_grid = handle.grid_for_win(new_win);
    assert_ne!(
        new_grid, 0,
        "grid_for_win(new_win) should be a nonzero grid"
    );
    assert_ne!(
        new_grid, original_grid,
        "the new window's grid should be DISTINCT from the original grid \
         (new={new_grid}, original={original_grid})"
    );
    assert!(
        handle.read_frame_for_grid(new_grid).cols() > 0,
        "read_frame_for_grid(new_grid) should report a non-empty frame"
    );

    // --- 5. resize_grid(newGrid, 40, 20): nvim echoes the size back via grid_resize, so cols()
    // settles to exactly RESIZE_COLS.
    handle.resize_grid(new_grid, RESIZE_COLS, RESIZE_ROWS);

    let resized = poll_last(
        || handle.read_frame_for_grid(new_grid),
        |resized| resized.cols() == RESIZE_COLS,
    );
    assert_eq!(
        resized.cols(),
        RESIZE_COLS,
        "the new grid's width should settle to the requested {RESIZE_COLS} \
         (got {}); fallback if flaky: 0 < cols <= {RESIZE_COLS}",
        resized.cols()
    );

    // --- 6. focus_win(originalWin); poll active_win() until it matches ------
    handle.focus_win(original_win);

    let focused = poll_last(|| handle.active_win(), |&focused| focused == original_win);
    assert_eq!(
        focused, original_win,
        "active_win() should follow focus_win(original_win) (got {focused})"
    );

    // --- 7. `:close` the original window focused in step 6. No close intent exists: the close is
    // observed by the window leaving windows().
    let closed_win = original_win;
    send_ex_command(&handle, ":close");

    let after_close = poll_last(
        || live_windows(&handle),
        |after_close| after_close.len() == 1 && handle.grid_for_win(closed_win) == 0,
    );
    assert_eq!(
        after_close.len(),
        1,
        "after :close there should be exactly one window grid again (got {after_close:?})"
    );
    assert_eq!(
        handle.grid_for_win(closed_win),
        0,
        "grid_for_win(closed_win) should be 0 once the window has vanished"
    );

    // --- 8. Outer grid 1 stays present for the cmdline strip ----------------
    assert!(
        handle.read_frame_for_grid(OUTER_GRID).rows() > 0,
        "the outer grid {OUTER_GRID} should still report rows for the cmdline strip"
    );

    // --- 9. Shutdown: clean teardown ----------------------------------------
    handle.shutdown();
    drop(tmp);
}
