//! Real-nvim coverage of the bridge's scalar accessors and its editor grid frame handle.
//!
//! The scalar accessors (`grid_size`, `default_fg`, `default_bg`, `cursor_grid` and
//! `grid_viewport`) must each answer what `read_frame_for_grid` or `read_frame` answers for the
//! same state, and `grid_frame`'s rows must agree, cell for cell, with `read_frame_for_grid`'s
//! cells. A row's version and the grid's stamp must move as core's published frame says: typing
//! one character advances the row it lands on and the stamp, and leaves every row that reads as
//! before; a resize advances every row. `snapshot_generation` must advance with a change to the
//! snapshot and read 0 once the core is shut down.
//!
//! Every comparison with an oracle reads one state: the accessor is read between two oracle reads
//! that agree, and a frame handle between two handles of equal stamp. The retry waits on the
//! oracle holding still, never on the answers matching.
//!
//! Premises about Neovim, each asserted where a test rests on it:
//!
//! - The pinned Neovim's default `Normal` sets a foreground and a background, and they differ.
//! - A wide character's second cell is a placeholder with empty text.
//! - The default `guicursor` draws insert mode as a vertical bar.
//! - Neovim sends no `grid_line` for a row whose cells it leaves unchanged.
//! - `resize_grid` on the only window is echoed back at the requested size.

mod common;

use std::fmt::Debug;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::{char_key, send_ex_command, start_attached, wait_for_current_file, WINDOW_GRID_MIN};
use wolf_ffi::{FfiCell, FfiColor, FfiFrame, FfiGridFrame, FfiGridRow, WolfCoreHandle};
use wolf_test_support::{FLUSH_TIMEOUT, POLL_INTERVAL};

/// The outer grid, which draws the command line.
const OUTER_GRID: u64 = 1;

/// A grid id no window draws into.
const ABSENT_GRID: u64 = 9_999;

/// Mirrors `src/discriminants.rs`'s `mod packed_color`: the is-set bit above a packed `0x00RRGGBB`.
const SET: u32 = 1 << 24;

/// The `0x00RRGGBB` part of a packed colour.
const RGB_MASK: u32 = 0x00FF_FFFF;

/// Bold bit, copied from `src/discriminants.rs`'s `mod flag`.
const BOLD: u8 = 1 << 0;

/// The vertical-bar cursor shape, copied from `src/discriminants.rs`'s `mod cursor_shape`.
const SHAPE_VERTICAL: u8 = 2;

/// How long insert mode is left to finish drawing before the baseline frame is taken, as core's
/// `redraw_grid.rs` waits.
const TYPE_SETTLE: Duration = Duration::from_secs(1);

/// The number of lines in T1's fixture, enough that the viewport scrolls well inside it.
const LINE_COUNT: usize = 200;

/// The size `resize_grid` asks for, which differs from the window's at start.
const RESIZE_COLS: u16 = 40;
/// The height `resize_grid` asks for.
const RESIZE_ROWS: u16 = 20;

/// The most mismatches a failure message lists.
const MISMATCHES_SHOWN: usize = 10;

/// Polls `read` until `done` holds of what it returns, and returns that; panics naming `what`
/// and the last value read after [`FLUSH_TIMEOUT`].
fn poll_for<T: Debug>(what: &str, read: impl Fn() -> T, done: impl Fn(&T) -> bool) -> T {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let value = read();
        if done(&value) {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {FLUSH_TIMEOUT:?} waiting for {what}; the last read was {value:?}"
        );
        sleep(POLL_INTERVAL);
    }
}

/// Reads `answer` between two reads of `oracle`, retrying until the two oracle reads agree, so
/// the answer and the oracle describe one state. Panics naming `what` if the oracle never holds
/// still for [`FLUSH_TIMEOUT`].
fn beside_oracle<O: PartialEq + Debug, A>(
    what: &str,
    oracle: impl Fn() -> O,
    answer: impl Fn() -> A,
) -> (O, A) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let first = oracle();
        let got = answer();
        let second = oracle();
        if first == second {
            return (first, got);
        }
        assert!(
            Instant::now() < deadline,
            "{what}: the oracle never read the same twice in {FLUSH_TIMEOUT:?}; it last read \
             {first:?} then {second:?}"
        );
        sleep(POLL_INTERVAL);
    }
}

/// Grid `grid`'s frame handle and its `read_frame_for_grid` packing, taken while the handle's
/// stamp held still, so both describe one published frame.
fn frame_beside_packing(handle: &WolfCoreHandle, grid: u64) -> (FfiGridFrame, FfiFrame) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let first = handle.grid_frame(grid);
        let packed = handle.read_frame_for_grid(grid);
        let second = handle.grid_frame(grid);
        if first.stamp() == second.stamp() {
            return (first, packed);
        }
        assert!(
            Instant::now() < deadline,
            "grid {grid}'s stamp never held still across a read_frame_for_grid in \
             {FLUSH_TIMEOUT:?}; it last read {} then {}",
            first.stamp(),
            second.stamp()
        );
        sleep(POLL_INTERVAL);
    }
}

/// The grid of the active window, once Neovim has reported a window grid for it.
fn active_window_grid(handle: &WolfCoreHandle) -> u64 {
    poll_for(
        "grid_for_win(active_win()) to name a window grid",
        || handle.grid_for_win(handle.active_win()),
        |grid| *grid >= WINDOW_GRID_MIN,
    )
}

/// Writes `contents` to `name` under `dir`, opens it in the active window, and waits until it is
/// the current file.
fn open_fixture(handle: &WolfCoreHandle, dir: &Path, name: &str, contents: &str) {
    let path = dir.join(name);
    std::fs::write(&path, contents).expect("failed to write the fixture file");
    handle.open(path.to_string_lossy().into_owned());
    wait_for_current_file(handle, name);
}

/// A packed colour as `(set, rgb)`.
fn unpack(packed: u32) -> (bool, u32) {
    (packed & SET != 0, packed & RGB_MASK)
}

/// An `FfiColor` as `(set, rgb)`.
fn color_pair(color: &FfiColor) -> (bool, u32) {
    (color.set, color.rgb)
}

/// A `u32` byte offset as an index.
fn to_index(offset: u32) -> usize {
    usize::try_from(offset).expect("a byte offset fits in usize")
}

/// Every way row `r` of grid `grid`'s frame handle differs from `cells`, the same row as
/// `read_frame_for_grid` packs it; empty when they agree cell for cell.
fn row_mismatches(grid: u64, r: u16, row: &FfiGridRow, cells: &[FfiCell]) -> Vec<String> {
    let text = row.text();
    let ends = row.text_ends();
    let (fg, bg, special, flags) = (row.fg(), row.bg(), row.special(), row.flags());
    let lengths = [ends.len(), fg.len(), bg.len(), special.len(), flags.len()];
    if lengths.iter().any(|&n| n != cells.len()) {
        return vec![format!(
            "grid {grid} row {r}: (text_ends, fg, bg, special, flags) hold {lengths:?} entries, \
             and the row has {} cells",
            cells.len()
        )];
    }
    let mut out = Vec::new();
    for (c, cell) in cells.iter().enumerate() {
        let at = format!("grid {grid} row {r} col {c}");
        let start = if c == 0 { 0 } else { to_index(ends[c - 1]) };
        let got_text = text.get(start..to_index(ends[c]));
        if got_text != Some(cell.text.as_str()) {
            out.push(format!(
                "{at}: text {got_text:?} from the handle (bytes {start}..{} of {text:?}), {:?} \
                 from read_frame_for_grid",
                ends[c], cell.text
            ));
        }
        let colours = [
            ("fg", fg[c], cell.fg()),
            ("bg", bg[c], cell.bg()),
            ("special", special[c], cell.special()),
        ];
        for (name, packed, want) in colours {
            if unpack(packed) != color_pair(&want) {
                out.push(format!(
                    "{at}: {name} (set, rgb) {:?} from the handle (packed {packed:#010x}), {:?} \
                     from read_frame_for_grid",
                    unpack(packed),
                    color_pair(&want)
                ));
            }
        }
        if flags[c] != cell.flags() {
            out.push(format!(
                "{at}: flags {:#07b} from the handle, {:#07b} from read_frame_for_grid",
                flags[c],
                cell.flags()
            ));
        }
    }
    out
}

/// A row's six arrays, which tell a row that changed apart from one that reads as before.
type RowArrays = (String, Vec<u32>, Vec<u32>, Vec<u32>, Vec<u32>, Vec<u8>);

/// Row `row`'s six arrays.
fn row_arrays(row: &FfiGridRow) -> RowArrays {
    (
        row.text(),
        row.text_ends(),
        row.fg(),
        row.bg(),
        row.special(),
        row.flags(),
    )
}

/// Each scalar accessor answers what the packed frames answer for the same state.
///
/// The fixture scrolls a long file so the viewport's four fields all differ, the window grid is
/// not square, and the default colours are set and distinct, so an accessor that answers one
/// field for another is told apart from a working one.
#[test]
fn scalar_accessors_agree_with_the_packed_frames() {
    let Some(_nvim) = common::nvim_bin_or_skip() else {
        return;
    };
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle = start_attached(&tmp);

    let contents: String = (1..=LINE_COUNT).map(|n| format!("line {n:03}\n")).collect();
    open_fixture(&handle, tmp.path(), "lines.md", &contents);
    send_ex_command(&handle, ":120");
    handle.send_key(char_key('z'));
    handle.send_key(char_key('z'));
    let g = active_window_grid(&handle);
    poll_for(
        &format!("grid {g}'s viewport (topline, curline, botline) to centre line 120"),
        || {
            let f = handle.read_frame_for_grid(g);
            (f.topline(), f.curline(), f.botline())
        },
        |&(top, cur, bot)| 0 < top && top < cur && cur < bot,
    );

    // (a) A grid's size, for the outer grid and the window grid.
    for grid in [OUTER_GRID, g] {
        let (want, got) = beside_oracle(
            &format!("grid_size({grid})"),
            || {
                let f = handle.read_frame_for_grid(grid);
                (f.cols(), f.rows())
            },
            || handle.grid_size(grid),
        );
        assert_ne!(
            want.0, want.1,
            "premise: grid {grid} must not be square, or a size that answers cols for rows passes; \
             read_frame_for_grid reads (cols, rows) {want:?}"
        );
        assert_eq!(
            (got.cols, got.rows),
            want,
            "grid_size({grid}) must answer read_frame_for_grid({grid})'s (cols, rows); left is the \
             accessor's, right the packed frame's"
        );
    }

    // (b) The default colours.
    let ((fg_want, bg_want), (fg_got, bg_got)) = beside_oracle(
        "default_fg() and default_bg()",
        || {
            let f = handle.read_frame_for_grid(OUTER_GRID);
            (color_pair(&f.default_fg()), color_pair(&f.default_bg()))
        },
        || {
            (
                color_pair(&handle.default_fg()),
                color_pair(&handle.default_bg()),
            )
        },
    );
    assert!(
        fg_want.0 && bg_want.0 && fg_want.1 != bg_want.1,
        "premise: Neovim's default fg and bg must both be set and differ, or an accessor that \
         answers one for the other passes; read_frame_for_grid(1) reads (set, rgb) fg \
         {fg_want:?} and bg {bg_want:?}"
    );
    assert_eq!(
        fg_got, fg_want,
        "default_fg() must answer read_frame_for_grid(1).default_fg(); left is the accessor's \
         (set, rgb), right the packed frame's, and the default bg is {bg_want:?}"
    );
    assert_eq!(
        bg_got, bg_want,
        "default_bg() must answer read_frame_for_grid(1).default_bg(); left is the accessor's \
         (set, rgb), right the packed frame's, and the default fg is {fg_want:?}"
    );

    // (c) The cursor's grid.
    let (want, got) = beside_oracle(
        "cursor_grid()",
        || handle.read_frame().cursor_grid(),
        || handle.cursor_grid(),
    );
    assert!(
        want >= WINDOW_GRID_MIN,
        "premise: the cursor must be on a window grid, or an accessor stuck on the outer grid \
         passes; read_frame().cursor_grid() reads {want}"
    );
    assert_eq!(
        (got, want),
        (g, g),
        "cursor_grid() and read_frame().cursor_grid() must both name the active window's grid \
         {g}; left is (accessor, packed frame)"
    );

    // (d) The window grid's viewport.
    let (want, got) = beside_oracle(
        &format!("grid_viewport({g})"),
        || {
            let f = handle.read_frame_for_grid(g);
            (f.topline(), f.botline(), f.curline(), f.linecount())
        },
        || handle.grid_viewport(g),
    );
    assert_eq!(
        (got.topline, got.botline, got.curline, got.linecount),
        want,
        "grid_viewport({g}) must answer read_frame_for_grid({g})'s (topline, botline, curline, \
         linecount); left is the accessor's, right the packed frame's"
    );

    handle.shutdown();
}

/// A grid no window draws into reads empty from every accessor, as `read_frame_for_grid` reads
/// it, while the active grid reads non-empty, so an accessor that falls back to it is caught.
#[test]
fn absent_grids_read_empty() {
    let Some(_nvim) = common::nvim_bin_or_skip() else {
        return;
    };
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle = start_attached(&tmp);
    let g = active_window_grid(&handle);

    // (a) An absent grid's size.
    let active = handle.grid_size(g);
    assert!(
        active.cols > 0 && active.rows > 0,
        "premise: the active window grid {g} must have a size, or a size that falls back to it \
         reads 0x0 too; grid_size({g}) reads {}x{}",
        active.cols,
        active.rows
    );
    let size = handle.grid_size(ABSENT_GRID);
    let packed = handle.read_frame_for_grid(ABSENT_GRID);
    assert_eq!(
        (size.cols, size.rows),
        (0, 0),
        "grid_size({ABSENT_GRID}), a grid no window draws into, must read 0x0; left is its (cols, \
         rows), and the active grid reads {}x{}",
        active.cols,
        active.rows
    );
    assert_eq!(
        (packed.cols(), packed.rows()),
        (0, 0),
        "read_frame_for_grid({ABSENT_GRID}) must read 0x0 as grid_size does; left is its (cols, \
         rows)"
    );

    // (b) The outer grid's viewport: no window draws into it.
    let linecount = poll_for(
        "read_frame().linecount() to count the active buffer's lines",
        || handle.read_frame().linecount(),
        |&n| n >= 1,
    );
    let viewport = handle.grid_viewport(OUTER_GRID);
    let got = (
        viewport.topline,
        viewport.botline,
        viewport.curline,
        viewport.linecount,
    );
    let packed = handle.read_frame_for_grid(OUTER_GRID);
    let want = (
        packed.topline(),
        packed.botline(),
        packed.curline(),
        packed.linecount(),
    );
    assert_eq!(
        (got, want),
        ((0, 0, 0, 0), (0, 0, 0, 0)),
        "grid_viewport(1) and read_frame_for_grid(1) must both read an all-0 (topline, botline, \
         curline, linecount), since no window draws into the outer grid; left is (accessor, \
         packed frame), while the active viewport counts {linecount} lines"
    );

    // (c) An absent grid's frame handle.
    let frame = handle.grid_frame(ABSENT_GRID);
    assert_eq!(
        (
            frame.stamp(),
            frame.cols(),
            frame.rows(),
            frame.row_version(0)
        ),
        (0, 0, 0, 0),
        "grid_frame({ABSENT_GRID}) must be the empty frame; left is its (stamp, cols, rows, \
         row_version(0)), and a non-zero one means it read another grid's frame"
    );
    let row = row_arrays(&frame.row(0));
    assert!(
        row.0.is_empty()
            && row.1.is_empty()
            && row.2.is_empty()
            && row.3.is_empty()
            && row.4.is_empty()
            && row.5.is_empty(),
        "row 0 of grid_frame({ABSENT_GRID}) must be empty in its text and every array; (text, \
         text_ends, fg, bg, special, flags) read {row:?}"
    );

    handle.shutdown();
}

/// Every row of a frame handle agrees, cell for cell, with `read_frame_for_grid` for the same
/// grid: text, the three colours and the flags.
///
/// The fixture line holds a multi-byte character with cells after it, a wide character with its
/// empty placeholder, and a cell styled with bold, italic, underline, a foreground and a distinct
/// special colour, so a byte offset counted in characters, a colour answered for another, an
/// unset bit and a dropped flag each show as a mismatch.
#[test]
fn grid_frame_rows_agree_cell_for_cell_with_read_frame_for_grid() {
    let Some(_nvim) = common::nvim_bin_or_skip() else {
        return;
    };
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle = start_attached(&tmp);

    open_fixture(&handle, tmp.path(), "cells.md", "abc é def 漢 X\n");
    let g = active_window_grid(&handle);
    send_ex_command(
        &handle,
        ":lua vim.api.nvim_set_hl(0,'GridFrameAttr',{bold=true,italic=true,underline=true,\
         special='#00ff00',fg='#ffffff'}); vim.fn.matchadd('GridFrameAttr','X')",
    );
    poll_for(
        &format!("the X cell of grid {g} to carry the bold bit"),
        || {
            handle
                .read_frame_for_grid(g)
                .cells()
                .into_iter()
                .find(|cell| cell.text == "X")
                .map(|cell| cell.flags())
        },
        |flags| flags.is_some_and(|f| f & BOLD != 0),
    );

    for grid in [g, OUTER_GRID] {
        let (frame, packed) = frame_beside_packing(&handle, grid);
        assert_eq!(
            (frame.cols(), frame.rows()),
            (packed.cols(), packed.rows()),
            "grid_frame({grid}) must have read_frame_for_grid({grid})'s (cols, rows); left is the \
             handle's, right the packed frame's"
        );
        let cols = usize::from(packed.cols());
        let cells = packed.cells();

        if grid == g {
            let pos = cells
                .iter()
                .position(|cell| cell.text == "漢")
                .expect("premise: the wide character must be on grid g");
            let after_wide = cells.get(pos + 1).map(|cell| cell.text.clone());
            let multi_byte = cells.iter().enumerate().any(|(i, cell)| {
                cell.text.len() > 1 && (i + 1) % cols != 0 && !cells[i + 1].text.is_empty()
            });
            let two_colours = cells.iter().any(|cell| {
                let (fg, bg) = (cell.fg(), cell.bg());
                fg.set && bg.set && fg.rgb != bg.rgb
            });
            let special = cells.iter().any(|cell| {
                let (fg, sp) = (cell.fg(), cell.special());
                sp.set && color_pair(&sp) != color_pair(&fg)
            });
            let flagged = cells.iter().any(|cell| cell.flags() != 0);
            assert_eq!(
                (after_wide.as_deref(), multi_byte, two_colours, special, flagged),
                (Some(""), true, true, true, true),
                "premise: grid {g} must hold (the wide character's empty placeholder, a multi-byte \
                 cell with a non-empty cell after it, a cell with set and distinct fg and bg, a \
                 set special unlike its fg, a non-zero flag); a false or another placeholder \
                 means the fixture no longer covers what the comparison below checks"
            );
        }

        let mut mismatches = Vec::new();
        for r in 0..packed.rows() {
            let start = usize::from(r) * cols;
            mismatches.extend(row_mismatches(
                grid,
                r,
                &frame.row(r),
                &cells[start..start + cols],
            ));
        }
        assert!(
            mismatches.is_empty(),
            "grid_frame({grid})'s rows must agree cell for cell with read_frame_for_grid({grid}), \
             taken at the same stamp {}; {} mismatches, the first {MISMATCHES_SHOWN}: {:#?}",
            frame.stamp(),
            mismatches.len(),
            &mismatches[..mismatches.len().min(MISMATCHES_SHOWN)]
        );
    }

    handle.shutdown();
}

/// Typing one character advances the version of the row it lands on and the grid's stamp, and
/// leaves the version of every row whose arrays read as before.
///
/// Rests on Neovim sending no `grid_line` for a row whose cells it leaves unchanged, as core's
/// test of the same name in `crates/wolf-core/tests/redraw_grid.rs` does.
#[test]
fn typing_one_character_advances_only_the_rows_it_changed() {
    let Some(_nvim) = common::nvim_bin_or_skip() else {
        return;
    };
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle = start_attached(&tmp);

    open_fixture(&handle, tmp.path(), "typing.md", "alpha\n\nbeta\n\ngamma\n");
    let g = active_window_grid(&handle);
    handle.send_key(char_key('i'));
    poll_for(
        "read_frame().cursor_shape() to read the vertical bar of insert mode",
        || handle.read_frame().cursor_shape(),
        |&shape| shape == SHAPE_VERTICAL,
    );
    sleep(TYPE_SETTLE);
    let before = handle.grid_frame(g);
    let first = before.row(0).text();
    assert!(
        first.trim_start().starts_with("alpha"),
        "premise: row 0 of grid {g} must show the file's first line before typing; it reads \
         {first:?}"
    );

    handle.send_key(char_key('x'));
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let after = loop {
        let frame = handle.grid_frame(g);
        let text = frame.row(0).text();
        if text.trim_start().starts_with("xalpha") {
            break frame;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {FLUSH_TIMEOUT:?} waiting for row 0 of grid {g} to start with \
             \"xalpha\" after typing 'x'; it last read {text:?}"
        );
        sleep(POLL_INTERVAL);
    };

    assert_eq!(
        after.rows(),
        before.rows(),
        "premise: typing one character must not resize grid {g}; left is its rows after, right \
         before"
    );
    assert!(
        after.row_version(0) > before.row_version(0),
        "row 0, which the typed 'x' changed, must carry a later version; it was {} before and is \
         {} after",
        before.row_version(0),
        after.row_version(0)
    );
    assert!(
        after.stamp() > before.stamp(),
        "grid {g}, which the typed 'x' changed, must carry a later stamp; it was {} before and is \
         {} after",
        before.stamp(),
        after.stamp()
    );
    let mut unchanged_with_text = 0;
    for r in 0..after.rows() {
        let arrays = row_arrays(&after.row(r));
        if row_arrays(&before.row(r)) != arrays {
            continue;
        }
        if !arrays.0.trim().is_empty() {
            unchanged_with_text += 1;
        }
        assert_eq!(
            after.row_version(r),
            before.row_version(r),
            "row {r} reads the same before and after typing ({:?}), so its version must stay; left \
             is after, right before (stamps {} before, {} after)",
            arrays.0,
            before.stamp(),
            after.stamp()
        );
    }
    assert!(
        unchanged_with_text > 0,
        "premise: at least one row with text must read the same after typing, or the check above \
         compared only blank rows; rows after typing: {:?}",
        (0..after.rows())
            .map(|r| after.row(r).text())
            .collect::<Vec<_>>()
    );

    handle.shutdown();
}

/// A resize advances every row of the grid past the stamp it had before.
///
/// Rests on Neovim echoing `resize_grid`'s size for the only window, as `panes.rs` measures for
/// the width.
#[test]
fn resizing_a_grid_advances_every_row() {
    let Some(_nvim) = common::nvim_bin_or_skip() else {
        return;
    };
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle = start_attached(&tmp);
    let g = active_window_grid(&handle);

    let before = handle.grid_frame(g);
    assert!(
        before.stamp() > 0 && (before.cols(), before.rows()) != (RESIZE_COLS, RESIZE_ROWS),
        "premise: grid {g} must be published (stamp > 0) at another size than \
         {RESIZE_COLS}x{RESIZE_ROWS}, or the resize changes nothing; it reads stamp {} at {}x{}",
        before.stamp(),
        before.cols(),
        before.rows()
    );

    handle.resize_grid(g, RESIZE_COLS, RESIZE_ROWS);
    poll_for(
        &format!("grid_size({g}) to read {RESIZE_COLS}x{RESIZE_ROWS} after resize_grid"),
        || {
            let size = handle.grid_size(g);
            (size.cols, size.rows)
        },
        |&size| size == (RESIZE_COLS, RESIZE_ROWS),
    );

    let frame = handle.grid_frame(g);
    assert_eq!(
        frame.rows(),
        RESIZE_ROWS,
        "grid_frame({g}) must have the {RESIZE_ROWS} rows grid_size reads after the resize; left \
         is the rows it reads"
    );
    let versions: Vec<u64> = (0..RESIZE_ROWS).map(|r| frame.row_version(r)).collect();
    assert!(
        versions.iter().all(|&v| v > before.stamp()),
        "every row of grid {g} must carry a version later than the stamp {} it had before the \
         resize; row versions after: {versions:?}",
        before.stamp()
    );

    handle.shutdown();
}

/// `snapshot_generation` advances once the snapshot changes, and reads 0 once the core is shut
/// down.
#[test]
fn snapshot_generation_advances_with_a_change_and_reads_zero_once_shut_down() {
    let Some(_nvim) = common::nvim_bin_or_skip() else {
        return;
    };
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle = start_attached(&tmp);

    let g0 = handle.snapshot_generation();
    handle.send_key(char_key('i'));
    handle.send_key(char_key('x'));
    let advanced = poll_for(
        &format!("snapshot_generation() to advance past {g0} after typing 'x' in insert mode"),
        || handle.snapshot_generation(),
        |&g| g > g0,
    );

    handle.shutdown();
    assert_eq!(
        handle.snapshot_generation(),
        0,
        "snapshot_generation() must read 0 once the core is shut down; left is what it reads, \
         and it read {advanced} before the shutdown"
    );
}
