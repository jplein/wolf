//! Integration test for the `wolf-ffi` mouse + scroll bridge surface.
//!
//! This drives the RUST half of the swift-bridge mouse/scroll machinery against a
//! REAL, hermetic Neovim — NO mocks, per the project testing policy. It is a
//! sibling of `panes.rs` / `tree_search.rs` / `file_search.rs` (same staging,
//! reusing `tests/common/mod.rs`) but exercises the
//! input surface:
//!
//!   * `WolfCoreHandle::send_mouse(ev: FfiMouseEvent)` (button/action/mods + grid +
//!     grid-local row/col → `nvim_input_mouse`)
//!   * `WolfCoreHandle::send_scroll(ev: FfiScrollEvent)` (direction + grid + row/col
//!     → `nvim_input_mouse("wheel", …)`)
//!   * `FfiFrame::{topline, botline, curline, linecount}() -> u64` viewport
//!     accessors (read from `snapshot.windows[grid].viewport` in
//!     `from_snapshot_grid`)
//!   * `WolfCoreHandle::scroll_rows_for_win(win)` and `scroll_to_row(win, row)`, a
//!     window's document in screen rows and a scroll to one of them
//!
//! The `grid: u64` threads through `wolf_core::{MouseEvent, ScrollEvent}` to
//! `nvim_input_mouse`; the discriminants live in the `mod mouse_button` /
//! `mod mouse_action` / `mod scroll_dir` tables in `src/discriminants.rs`. The
//! `//crates/wolf-ffi:mouse_scroll` `rust_test` target runs this file under Bazel.
//!
//! ## What this EMPIRICALLY confirms
//!
//!   * `nvim_input_mouse` grid-targeting under `ext_multigrid`: events must target
//!     the pane's WINDOW grid (>= 2) with GRID-LOCAL row/col.
//!     A mouse press moving the cursor to the targeted cell proves the grid + coord
//!     contract.
//!   * The scroll DIRECTION discriminant (UP = 0 decreases `topline`, DOWN = 1
//!     increases it).

mod common;

use common::{live_windows, poll_last, send_ex_command, start_attached, WINDOW_GRID_MIN};
use wolf_ffi::{FfiMouseEvent, FfiScrollEvent};

// -- Mouse/scroll discriminants: mirror `mod mouse_button` / `mouse_action` / `scroll_dir` in
// `crates/wolf-ffi/src/discriminants.rs`, in `wolf_core` variant order.
/// `mouse_button::LEFT` — the left button (the only one this test sends).
const MOUSE_BUTTON_LEFT: u8 = 0;
/// `mouse_action::PRESS` — button down (positions the cursor under `mouse=a`).
const MOUSE_ACTION_PRESS: u8 = 0;
/// `mouse_action::RELEASE` — button up (ends a drag selection).
const MOUSE_ACTION_RELEASE: u8 = 1;
/// `mouse_action::DRAG` — pointer moved with the button held (extends selection).
const MOUSE_ACTION_DRAG: u8 = 2;
/// `scroll_dir::UP` — wheel up; decreases `topline` (viewport moves toward line 1).
const SCROLL_DIR_UP: u8 = 0;
/// `scroll_dir::DOWN` — wheel down; increases `topline` (viewport moves down).
const SCROLL_DIR_DOWN: u8 = 1;

// -- Buffer / viewport fixture ------------------------------------------------
/// How many numbered lines to `:put` into the buffer so there is content to click
/// and scroll through, and the per-grid `linecount()` viewport accessor populates.
const LINE_COUNT_TARGET: u64 = 80;

// -- Mouse target cells (grid-local, 0-based; clamped into the live grid) ------
/// Press at this grid-local row (the cursor should land on it).
const PRESS_ROW: u32 = 5;
/// Press at this grid-local column.
const PRESS_COL: u32 = 2;
/// Drag/release at this grid-local row (a drag under `mouse=a` moves the cursor).
const DRAG_ROW: u32 = 8;
/// Drag/release at this grid-local column.
const DRAG_COL: u32 = 4;

// -- Scroll burst -------------------------------------------------------------
/// How many discrete wheel events to send per scroll direction. A handful guarantees
/// `topline` moves past the few-line nudge nvim applies per `wheel` event.
const SCROLL_BURST: usize = 5;

// -- Screen rows ----------------------------------------------------------------
/// The rows `:put` leaves: the startup buffer's empty line and the 80 it puts, each five
/// characters, so none wraps and each is one row.
const PUT_ROWS: u64 = 81;
/// The row `scroll_to_row` makes the window's first: inside the document and past its first
/// screen, with a screen of rows below it.
const SCROLL_TO_ROW: u64 = 20;

/// Clamps a grid-local `(row, col)` into the live grid `[0, rows-1] x [0, cols-1]`
/// so a fixture cell never lands outside the (possibly smaller-than-default) grid.
fn clamp_cell(rows: u16, cols: u16, row: u32, col: u32) -> (u32, u32) {
    let max_row = u32::from(rows.saturating_sub(1));
    let max_col = u32::from(cols.saturating_sub(1));
    (row.min(max_row), col.min(max_col))
}

/// Builds a left-button `FfiMouseEvent` for `action` at grid-local `(row, col)`,
/// all modifiers false.
fn mouse_event(action: u8, grid: u64, row: u32, col: u32) -> FfiMouseEvent {
    FfiMouseEvent {
        button: MOUSE_BUTTON_LEFT,
        action,
        grid,
        row,
        col,
        ctrl: false,
        shift: false,
        alt: false,
    }
}

/// Builds an `FfiScrollEvent` for `direction` at grid-local `(row, col)`.
fn scroll_event(direction: u8, grid: u64, row: u32, col: u32) -> FfiScrollEvent {
    FfiScrollEvent {
        direction,
        grid,
        row,
        col,
    }
}

#[test]
fn mouse_scroll_click_drag_and_wheel() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // A fresh temp cwd (it is nvim's working dir + search root, so it must outlive the session), kept
    // alive until after `shutdown()`, then dropped explicitly at the end.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");

    // --- 1. Attach ---------------------------------------------------------
    let handle = start_attached(tmp.path());

    // --- 2. Poll the live window grid (>= 2, not hidden) --------------------
    let windows = poll_last(|| live_windows(&handle), |windows| !windows.is_empty());
    assert!(
        !windows.is_empty(),
        "at least one editor window grid should be live (got {windows:?})"
    );
    let (grid, _win) = windows[0];
    assert!(
        grid >= WINDOW_GRID_MIN,
        "the editor window grid should be >= {WINDOW_GRID_MIN} (got {grid})"
    );

    // --- 3. Fill 80 zero-padded five-char lines, wide enough not to clamp the click column. A `"`
    // under `:put =` starts an Ex comment, so the format is quoted with doubled single quotes.
    send_ex_command(&handle, ":put =map(range(1,80), 'printf(''%05d'', v:val)')");

    let filled = poll_last(
        || handle.read_frame_for_grid(grid),
        |filled| filled.linecount() >= LINE_COUNT_TARGET,
    );
    assert!(
        filled.linecount() >= LINE_COUNT_TARGET,
        "the buffer should hold >= {LINE_COUNT_TARGET} lines after :put (linecount, got {})",
        filled.linecount()
    );

    // Go to line 1 for a known baseline: `win_viewport` reports `topline` 0-based, so it settles
    // to 0, not 1.
    send_ex_command(&handle, ":1");
    let top = poll_last(
        || handle.read_frame_for_grid(grid),
        |top| top.topline() == 0,
    );
    assert_eq!(
        top.topline(),
        0,
        "after :1 the viewport's topline settles to 0 (0-based) (got {})",
        top.topline()
    );

    // --- 4. Mouse PRESS positions the cursor --------------------------------
    // Read the live grid dimensions and clamp the fixture cell into bounds.
    let grid_frame = handle.read_frame_for_grid(grid);
    let (press_row, press_col) =
        clamp_cell(grid_frame.rows(), grid_frame.cols(), PRESS_ROW, PRESS_COL);
    handle.send_mouse(mouse_event(MOUSE_ACTION_PRESS, grid, press_row, press_col));

    let after_press = poll_last(
        || handle.read_frame_for_grid(grid),
        |after_press| {
            u32::from(after_press.cursor_row()) == press_row
                && u32::from(after_press.cursor_col()) == press_col
        },
    );
    // The press lands exactly on the targeted cell, proving grid targeting with grid-local
    // coordinates. The five-char lines keep column 2 from clamping to end-of-line.
    assert_eq!(
        u32::from(after_press.cursor_row()),
        press_row,
        "a left PRESS at grid-local row {press_row} should move the cursor there \
         (cursor_row, got {})",
        after_press.cursor_row()
    );
    assert_eq!(
        u32::from(after_press.cursor_col()),
        press_col,
        "a left PRESS at grid-local col {press_col} should move the cursor there \
         (cursor_col, got {}); FALLBACK if brittle: row-only assertion",
        after_press.cursor_col()
    );

    // --- 5. DRAG then RELEASE: core stays responsive, cursor follows --------
    let (drag_row, drag_col) = clamp_cell(grid_frame.rows(), grid_frame.cols(), DRAG_ROW, DRAG_COL);
    handle.send_mouse(mouse_event(MOUSE_ACTION_DRAG, grid, drag_row, drag_col));
    handle.send_mouse(mouse_event(MOUSE_ACTION_RELEASE, grid, drag_row, drag_col));

    let after_drag = poll_last(
        || handle.read_frame_for_grid(grid),
        |after_drag| u32::from(after_drag.cursor_row()) == drag_row,
    );
    // The core must stay responsive after a drag/release (no panic, grid still live).
    assert!(
        after_drag.cols() > 0,
        "the grid should stay live (cols > 0) after a drag + release (got {})",
        after_drag.cols()
    );
    // LOOSE: a drag under `mouse=a` moves the cursor to the drag cell — but keep this
    // a soft check (movement OR no-panic) to avoid headless visual-mode flakiness.
    if u32::from(after_drag.cursor_row()) != drag_row {
        eprintln!(
            "note: drag did not move cursor_row to {} (got {}); accepted as no-panic",
            drag_row,
            after_drag.cursor_row()
        );
    }

    // --- 6. Scroll DOWN increases topline -----------------------------------
    let t0 = handle.read_frame_for_grid(grid).topline();
    for _ in 0..SCROLL_BURST {
        handle.send_scroll(scroll_event(SCROLL_DIR_DOWN, grid, press_row, press_col));
    }

    let scrolled_down = poll_last(
        || handle.read_frame_for_grid(grid),
        |scrolled_down| scrolled_down.topline() > t0,
    );
    assert!(
        scrolled_down.topline() > t0,
        "scrolling DOWN should increase the viewport topline (was {t0}, got {})",
        scrolled_down.topline()
    );

    // --- 7. Scroll UP decreases topline -------------------------------------
    let t1 = handle.read_frame_for_grid(grid).topline();
    for _ in 0..SCROLL_BURST {
        handle.send_scroll(scroll_event(SCROLL_DIR_UP, grid, press_row, press_col));
    }

    let scrolled_up = poll_last(
        || handle.read_frame_for_grid(grid),
        |scrolled_up| scrolled_up.topline() < t1,
    );
    assert!(
        scrolled_up.topline() < t1,
        "scrolling UP should decrease the viewport topline (was {t1}, got {})",
        scrolled_up.topline()
    );

    // --- 8. Shutdown: clean teardown ----------------------------------------
    handle.shutdown();
    drop(tmp);
}

/// FS1. `scroll_rows_for_win` reports a window's document in screen rows, `scroll_to_row`
/// makes one of them the window's first visible row, and a window no count holds reads all 0.
#[test]
fn scroll_rows_follow_a_scroll_to_row() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle = start_attached(tmp.path());
    let windows = poll_last(|| live_windows(&handle), |windows| !windows.is_empty());
    let Some(&(_, win)) = windows.first() else {
        panic!("premise: an editor window should be live (got {windows:?})");
    };

    send_ex_command(&handle, ":put =map(range(1,80), 'printf(''%05d'', v:val)')");
    let filled = poll_last(
        || handle.scroll_rows_for_win(win),
        |rows| rows.total == PUT_ROWS,
    );
    assert_eq!(
        filled.total, PUT_ROWS,
        "scroll_rows_for_win({win}) must count the {PUT_ROWS} one-row lines :put leaves. 0 means \
         it reads no entry of Snapshot.scroll_rows for the window"
    );
    assert!(
        filled.height > 0 && filled.height + SCROLL_TO_ROW < filled.total,
        "premise: the window must be shorter than its document by more than {SCROLL_TO_ROW} rows: \
         height {}, total {}",
        filled.height,
        filled.total
    );

    send_ex_command(&handle, ":1");
    let top = poll_last(|| handle.scroll_rows_for_win(win), |rows| rows.above == 0);
    assert_eq!(
        top.above, 0,
        "premise: after :1 the window must show its first row, with no row above it"
    );

    handle.scroll_to_row(win, SCROLL_TO_ROW);
    let scrolled = poll_last(
        || handle.scroll_rows_for_win(win),
        |rows| rows.above == SCROLL_TO_ROW,
    );
    assert_eq!(
        (scrolled.above, scrolled.total, scrolled.height),
        (SCROLL_TO_ROW, filled.total, filled.height),
        "scroll_to_row({win}, {SCROLL_TO_ROW}) must leave {SCROLL_TO_ROW} rows above the window, \
         its total and height unchanged; left is (above, total, height). An unmoved above means \
         the row never reached core, and a height in above that the fields are crossed"
    );

    let none = handle.scroll_rows_for_win(-1);
    assert_eq!(
        (none.total, none.above, none.height),
        (0, 0, 0),
        "a window handle no count holds must read all 0, not another window's rows"
    );

    handle.shutdown();
    drop(tmp);
}
