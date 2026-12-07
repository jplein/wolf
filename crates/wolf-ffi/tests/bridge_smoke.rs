//! Integration smoke test for the `wolf-ffi` Rust bridge surface.
//!
//! This drives the RUST half of the swift-bridge surface against a REAL, hermetic
//! Neovim — NO mocks, per the project testing policy. It does NOT involve Swift,
//! AppKit, or any window: it constructs `FfiKeyEvent`s by hand and calls
//! `wolf_ffi_start` / `read_frame` / `send_key` / `resize` / `shutdown` directly,
//! exactly as the generated Swift glue does.
//!
//! ## Wake
//!
//! The test never registers a wake (`wolf_ffi_set_wake`), so the wake is a no-op
//! and the crate links with no Swift runtime present; the test polls `read_frame`
//! instead.

mod common;

use std::thread::sleep;
use std::time::{Duration, Instant};

use common::char_key;
use wolf_ffi::{wolf_ffi_start, FfiFrame, FfiKeyEvent};

/// Generous overall timeout for nvim `--embed` startup + redraw processing,
/// matching the wolf-core suite's `FLUSH_TIMEOUT`.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// Poll cadence while waiting for nvim to reflect input/resize. The bridge's
/// `FfiFrame` surface does NOT expose the snapshot `seq`, so — unlike wolf-core's
/// seq-based `FlushWaiter` — this test cannot key on `seq` advancing. It instead
/// POLLS `read_frame()` until the observable grid changes (or a timeout), which
/// is the same pattern the wolf-core `current_file.rs` / multigrid tests use for
/// out-of-band, non-seq-bumping updates. This is the robust choice given the
/// surface.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Resize target (clearly different from the 80x24 start so the change is
/// unambiguous).
const RESIZE_COLS: u16 = 100;
const RESIZE_ROWS: u16 = 40;

/// `FfiKeyEvent.kind` of the Insert key; mirrors `INSERT` in `wolf-ffi/src/discriminants.rs`
/// `mod kind`.
const KIND_INSERT: u8 = 15;

/// Flattens the current frame's cell texts (row-major) into one string, for a
/// robust "did anything change / did 'x' appear" comparison that does not pin
/// exact coordinates.
fn frame_text(frame: &FfiFrame) -> String {
    frame.cells().into_iter().map(|cell| cell.text).collect()
}

#[test]
fn bridge_smoke() {
    // wolf-core locates nvim only via `WOLF_NVIM_BIN`, which may name an explicit binary or the
    // Bazel-staged tree.
    let Some(nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };
    std::env::set_var("WOLF_NVIM_BIN", &nvim_bin);

    let init_lua = common::init_lua_path();
    let cwd = common::fresh_cwd();

    // `init_lua` is the path to init.lua, not its Lua source, as in the wolf-core tests.
    let handle = wolf_ffi_start(
        init_lua.to_string_lossy().into_owned(),
        cwd.to_string_lossy().into_owned(),
        common::DEFAULT_COLS,
        common::DEFAULT_ROWS,
    )
    .expect("wolf_ffi_start should return a handle (is WOLF_NVIM_BIN a valid nvim?)");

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
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut after = before.clone();
    while Instant::now() < deadline {
        after = frame_text(&handle.read_frame());
        if after != before && after.contains('x') {
            break;
        }
        sleep(POLL_INTERVAL);
    }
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

    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut resized = handle.read_frame();
    while Instant::now() < deadline {
        resized = handle.read_frame();
        if resized.cols() == RESIZE_COLS && resized.rows() >= MIN_RESIZE_ROWS {
            break;
        }
        sleep(POLL_INTERVAL);
    }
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
    let Some(nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };
    std::env::set_var("WOLF_NVIM_BIN", &nvim_bin);

    let init_lua = common::init_lua_path();
    let cwd = common::fresh_cwd();
    let handle = wolf_ffi_start(
        init_lua.to_string_lossy().into_owned(),
        cwd.to_string_lossy().into_owned(),
        common::DEFAULT_COLS,
        common::DEFAULT_ROWS,
    )
    .expect("wolf_ffi_start should return a handle (is WOLF_NVIM_BIN a valid nvim?)");

    handle.send_key(FfiKeyEvent {
        kind: KIND_INSERT,
        ch: 0,
        fnum: 0,
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    });
    handle.send_key(char_key('é'));

    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut after = frame_text(&handle.read_frame());
    while Instant::now() < deadline && !after.contains('é') {
        sleep(POLL_INTERVAL);
        after = frame_text(&handle.read_frame());
    }
    assert!(
        after.contains('é'),
        "the 'é' sent after a kind {KIND_INSERT} key should be typed into the buffer; its \
         absence means the kind did not decode to Key::Insert, or Insert did not enter insert \
         mode (after={after:?})"
    );

    handle.shutdown();
}
