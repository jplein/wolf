//! Integration smoke test for the `wolf-ffi` Rust bridge surface.
//!
//! This drives the RUST half of the swift-bridge surface against a REAL, hermetic
//! Neovim — NO mocks, per the project testing policy. It does NOT involve Swift,
//! AppKit, or any window: it builds `FfiKeyEvent`s and calls
//! `wolf_ffi_start` / `read_frame` / `send_key` / `resize` / `shutdown` directly,
//! exactly as the generated Swift glue does.
//!
//! ## Wake
//!
//! The test never registers a wake (`wolf_ffi_set_wake`), so the wake is a no-op
//! and the crate links with no Swift runtime present; the test polls `read_frame`
//! instead.

mod common;

use common::{
    char_key, frame_text, init_lua_path, named_key, poll_last, start_core, wait_for_frame_text,
};

/// Resize target (clearly different from the 80x24 start so the change is
/// unambiguous).
const RESIZE_COLS: u16 = 100;
const RESIZE_ROWS: u16 = 40;

/// `FfiKeyEvent.kind` of the Insert key; mirrors `INSERT` in `wolf-ffi/src/discriminants.rs`
/// `mod kind`.
const KIND_INSERT: u8 = 15;

#[test]
fn bridge_smoke() {
    // wolf-core locates nvim only via `WOLF_NVIM_BIN`, which may name an explicit binary or the
    // Bazel-staged tree.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let cwd = common::fresh_cwd();
    let handle = start_core(&init_lua_path(), &cwd);

    // --- Initial frame: dims sane, cells count == cols * rows ---------------
    let frame = handle.read_frame();
    let cols = frame.cols();
    let rows = frame.rows();
    assert!(cols > 0, "frame cols should be > 0 (got {cols})");
    assert!(rows > 0, "frame rows should be > 0 (got {rows})");

    // The flat cells Vec is row-major and dense: exactly cols * rows entries.
    let expected_cells = cols as usize * rows as usize;
    assert_eq!(
        frame.cells().len(),
        expected_cells,
        "cells() should be a dense row-major grid of cols*rows ({cols}*{rows}={expected_cells})"
    );

    // Cursor reads back within the grid bounds (loose sanity, not exact coords).
    assert!(
        frame.cursor_row() < rows,
        "cursor_row ({}) should be within the grid height ({rows})",
        frame.cursor_row()
    );
    assert!(
        frame.cursor_col() < cols,
        "cursor_col ({}) should be within the grid width ({cols})",
        frame.cursor_col()
    );
    // cursor_visible is a bool either way; just exercise the accessor.
    let _ = frame.cursor_visible();

    let before = frame_text(&handle.read_frame());

    // --- Send input: insert mode first, since a bare 'x' on an empty buffer is a no-op.
    handle.send_key(char_key('i'));
    handle.send_key(char_key('x'));

    // Poll until the grid moved and the typed 'x' shows up somewhere; no exact coordinates.
    let after = poll_last(
        || frame_text(&handle.read_frame()),
        |after| *after != before && after.contains('x'),
    );
    assert_ne!(
        after, before,
        "the grid text should change after typing 'i' then 'x' \
         (before={before:?}, after={after:?})"
    );
    assert!(
        after.contains('x'),
        "the typed 'x' should appear somewhere in the grid after insert \
         (after={after:?})"
    );

    // `resize` sets the global UI size; the active window grid matches its width exactly but its
    // height minus the cmdline row(s), so the height check has a tolerance.
    const MIN_RESIZE_ROWS: u16 = RESIZE_ROWS - 2;
    handle.resize(RESIZE_COLS, RESIZE_ROWS);

    let resized = poll_last(
        || handle.read_frame(),
        |resized| resized.cols() == RESIZE_COLS && resized.rows() >= MIN_RESIZE_ROWS,
    );
    let rcols = resized.cols();
    let rrows = resized.rows();
    assert_eq!(
        rcols, RESIZE_COLS,
        "active-window grid width should match the requested UI width (got {rcols})"
    );
    assert!(
        (MIN_RESIZE_ROWS..=RESIZE_ROWS).contains(&rrows),
        "active-window grid height ({rrows}) should be the requested UI height \
         ({RESIZE_ROWS}) minus the cmdline row(s)"
    );
    // The cells Vec must stay consistent with the ACTUAL (post-chrome) dims.
    assert_eq!(
        resized.cells().len(),
        rcols as usize * rrows as usize,
        "cells() should track the resized grid dimensions ({rcols}x{rrows})"
    );

    // --- Shutdown: clean teardown -------------------------------------------
    handle.shutdown();
}

/// An `FfiKeyEvent` of kind [`KIND_INSERT`] reaches Neovim as `<Insert>`: it enters insert mode,
/// so the `é` sent after it is typed. In normal mode `é` is no command and changes nothing.
#[test]
fn insert_kind_reaches_nvim_as_insert() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let cwd = common::fresh_cwd();
    let handle = start_core(&init_lua_path(), &cwd);

    handle.send_key(named_key(KIND_INSERT));
    handle.send_key(char_key('é'));

    // A timeout means the kind did not decode to Key::Insert, or Insert did not enter insert mode.
    wait_for_frame_text(&handle, "é");

    handle.shutdown();
}
