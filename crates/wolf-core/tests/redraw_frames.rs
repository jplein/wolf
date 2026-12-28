//! Headless coverage for `RedrawFold`: Neovim's `redraw` notifications are folded into a working
//! copy and published into the shared snapshot only at `flush`, each grid as a frame whose row
//! versions and stamp say at which flush its rows last changed, and an in-place window's frame
//! with them. Each publish advances the snapshot's `generation` once. The fold takes a buffer's
//! search matches only while an in-place window shows it and drops them with its last such
//! window, and `search_paint` answers a page's string only against the body its window's frame
//! names, as the one set of the buffer's matches with the point of each that covers no rendered
//! text.
//!
//! No Neovim runs: each case feeds hand-built batches in the wire shape Neovim sends, one
//! `[name, args...]` array per event, and reads what a front-end would read from
//! [`SharedSnapshot::read`]. A grid frame is cloned out of the read guard before it is
//! inspected, as a painter would.

use std::path::PathBuf;
use std::sync::Arc;

use rmpv::Value;
use wolf_core::markdown::projection::{search_paint, SourceRange, SEARCH_SET};
use wolf_core::markdown::render_body_with_projection;
use wolf_core::redraw::{
    publish, redraw_events, Event, Facet, FoldOutcome, RedrawFold, WindowReport, WindowShows,
};
use wolf_core::session::wire;
use wolf_core::{
    GridFrame, InPlaceBodies, InPlaceFrame, InPlaceInfo, MarkdownCursor, PageLand, PreviewBody,
    Rgb, SearchMatches, SharedSnapshot, Snapshot, ThemeColors, ThemeGroup, WinBuffer,
};

/// The outer grid's width, which [`SharedSnapshot::new`] creates grid 1 at.
const COLS: usize = 20;
/// The outer grid's height.
const ROWS: usize = 6;
/// The outer grid's id.
const OUTER_GRID: u64 = 1;
/// A window grid's id.
const GRID_A: u64 = 2;
/// A second window grid's id.
const GRID_B: u64 = 3;
/// The width every window grid is created at.
const GRID_COLS: u64 = 10;
/// The height every window grid is created at, unless a case needs more rows.
const GRID_ROWS: u64 = 4;
/// The window handle `win_pos` binds to [`GRID_A`].
const WIN_A: i64 = 1000;
/// The window handle `win_pos` binds to [`GRID_B`].
const WIN_B: i64 = 1001;
/// A source buffer number the Markdown tick facet is set for.
const TICK_BUFNR: i64 = 7;
/// The `changedtick` the Markdown tick facet holds for [`TICK_BUFNR`].
const TICK: u64 = 9;

/// A fold over a shared snapshot, with the runtime that drives it.
struct Fold {
    /// Drives the `async` publish on the test thread.
    rt: tokio::runtime::Runtime,
    /// The published snapshot, as a front-end holds it.
    shared: SharedSnapshot,
    /// The fold under test, publishing into `shared`.
    fold: RedrawFold,
}

impl Fold {
    /// A fold over a fresh `COLS * ROWS` snapshot.
    fn new() -> Self {
        let shared = SharedSnapshot::new(COLS, ROWS);
        Self::over(shared)
    }

    /// A fold publishing into `shared`.
    fn over(shared: SharedSnapshot) -> Self {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("current-thread runtime");
        let fold = RedrawFold::new(&shared);
        Self { rt, shared, fold }
    }

    /// Applies one `redraw` notification's batch and publishes what it returned.
    fn apply(&mut self, batch: Vec<Value>) -> FoldOutcome {
        let outcome = self.fold.apply(Event::Redraw(redraw_events(batch)));
        self.rt
            .block_on(publish(&self.shared, &mut self.fold, &outcome));
        outcome
    }

    /// Applies one decoded notification and publishes what it returned.
    fn event(&mut self, event: Event) -> FoldOutcome {
        let outcome = self.fold.apply(event);
        self.rt
            .block_on(publish(&self.shared, &mut self.fold, &outcome));
        outcome
    }

    /// Applies `events` followed by a `flush`, and asserts the flush published.
    fn flush(&mut self, mut events: Vec<Value>) {
        events.push(flush());
        let outcome = self.apply(events);
        assert!(
            outcome.flushed,
            "a batch ending in `flush` must report itself flushed; got {outcome:?}"
        );
    }

    /// The published frame of grid `id`, cloned out so no lock is held while it is read.
    fn frame(&self, id: u64) -> Arc<GridFrame> {
        let snap = self.shared.read();
        let frame = snap.grids.get(&id).map(Arc::clone);
        let ids: Vec<u64> = snap.grids.keys().copied().collect();
        drop(snap);
        frame.unwrap_or_else(|| {
            panic!("grid {id} must be published; the published grids are {ids:?}")
        })
    }

    /// The published `seq`.
    fn seq(&self) -> u64 {
        self.shared.read().seq
    }
}

/// One event of `name` with a single argument tuple.
fn event(name: &str, args: Vec<Value>) -> Value {
    Value::Array(vec![Value::from(name), Value::Array(args)])
}

/// The `flush` that ends a screen update.
fn flush() -> Value {
    event("flush", Vec::new())
}

/// `grid_resize [grid, width, height]`.
fn grid_resize(grid: u64, width: u64, height: u64) -> Value {
    event(
        "grid_resize",
        vec![Value::from(grid), Value::from(width), Value::from(height)],
    )
}

/// `grid_line [grid, row, col_start, cells]`, one cell per character of `text`.
fn grid_line(grid: u64, row: u64, col: u64, text: &str) -> Value {
    let cells = text
        .chars()
        .map(|c| Value::Array(vec![Value::from(c.to_string())]))
        .collect();
    event(
        "grid_line",
        vec![
            Value::from(grid),
            Value::from(row),
            Value::from(col),
            Value::Array(cells),
        ],
    )
}

/// `grid_clear [grid]`.
fn grid_clear(grid: u64) -> Value {
    event("grid_clear", vec![Value::from(grid)])
}

/// `grid_scroll [grid, top, bot, left, right, rows, cols]`.
fn grid_scroll(grid: u64, top: u64, bot: u64, left: u64, right: u64, rows: i64) -> Value {
    event(
        "grid_scroll",
        vec![
            Value::from(grid),
            Value::from(top),
            Value::from(bot),
            Value::from(left),
            Value::from(right),
            Value::from(rows),
            Value::from(0),
        ],
    )
}

/// `win_pos [grid, win, start_row, start_col, width, height]`.
fn win_pos(grid: u64, win: i64, width: u64, height: u64) -> Value {
    event(
        "win_pos",
        vec![
            Value::from(grid),
            Value::from(win),
            Value::from(0),
            Value::from(0),
            Value::from(width),
            Value::from(height),
        ],
    )
}

/// `grid_cursor_goto [grid, row, col]`.
fn grid_cursor_goto(grid: u64, row: u64, col: u64) -> Value {
    event(
        "grid_cursor_goto",
        vec![Value::from(grid), Value::from(row), Value::from(col)],
    )
}

/// `cmdline_show [content, pos, firstc, prompt, indent, level]` for an Ex line reading `text`.
fn cmdline_show(text: &str) -> Value {
    let content = Value::Array(vec![Value::Array(vec![Value::from(0), Value::from(text)])]);
    event(
        "cmdline_show",
        vec![
            content,
            Value::from(text.len() as u64),
            Value::from(":"),
            Value::from(""),
            Value::from(0),
            Value::from(1),
        ],
    )
}

/// `msg_show [kind, content, replace_last, history, append, id, trigger]` of one chunk.
fn msg_show(kind: &str, text: &str) -> Value {
    let content = Value::Array(vec![Value::Array(vec![
        Value::from(0),
        Value::from(text),
        Value::from(0),
    ])]);
    event(
        "msg_show",
        vec![
            Value::from(kind),
            content,
            Value::from(false),
            Value::from(true),
            Value::from(false),
            Value::from(0),
            Value::from(""),
        ],
    )
}

/// `default_colors_set [rgb_fg, rgb_bg, rgb_sp, cterm_fg, cterm_bg]`.
fn default_colors_set() -> Value {
    event(
        "default_colors_set",
        vec![
            Value::from(0x00ff_ffff_u64),
            Value::from(0x0000_0000_u64),
            Value::from(0x00ff_0000_u64),
            Value::from(0),
            Value::from(0),
        ],
    )
}

/// The text the toast shows, its lines joined with `\n`.
fn toast_text(fold: &Fold) -> String {
    fold.shared
        .read()
        .toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The command line's text in a batch that never flushes.
const PENDING_CMDLINE: &str = "set wrap";
/// The message in a batch that never flushes.
const PENDING_MESSAGE: &str = "pending message kilo";

/// A batch that changes every redraw-borne field a front-end paints, and carries no `flush`.
fn unflushed_batch() -> Vec<Value> {
    vec![
        grid_resize(GRID_A, GRID_COLS, GRID_ROWS),
        grid_line(GRID_A, 0, 0, "a"),
        win_pos(GRID_A, WIN_A, GRID_COLS, GRID_ROWS),
        grid_cursor_goto(GRID_A, 0, 1),
        cmdline_show(PENDING_CMDLINE),
        msg_show("echomsg", PENDING_MESSAGE),
    ]
}

#[test]
fn a_batch_without_flush_publishes_nothing() {
    let mut fold = Fold::new();

    let outcome = fold.apply(unflushed_batch());

    assert!(
        !outcome.flushed,
        "a batch with no `flush` must not report itself flushed; got {outcome:?}"
    );
    let snap = fold.shared.read();
    assert_eq!(
        snap.seq, 0,
        "a batch with no `flush` must leave the published seq at its initial 0; it reads {}",
        snap.seq
    );
    let ids: Vec<u64> = snap.grids.keys().copied().collect();
    assert!(
        !snap.grids.contains_key(&GRID_A),
        "grid {GRID_A}, resized and drawn by a batch with no `flush`, must not be published; the \
         published grids are {ids:?}"
    );
    assert!(
        snap.windows.is_empty(),
        "the batch's `win_pos` must not be published before its `flush`; windows hold {:?}",
        snap.windows
    );
    assert_eq!(
        snap.cursor.grid, OUTER_GRID,
        "the batch's `grid_cursor_goto` must not be published before its `flush`; the cursor is \
         {:?}",
        snap.cursor
    );
    assert!(
        !snap.cmdline.active,
        "the batch's `cmdline_show` must not be published before its `flush`; the command line \
         reads {:?}",
        snap.cmdline.text()
    );
    assert!(
        !snap.toast.visible && snap.toast.messages.is_empty(),
        "the batch's `msg_show` must not be published before its `flush`; the toast is visible: \
         {}, with {} message(s)",
        snap.toast.visible,
        snap.toast.messages.len()
    );
}

#[test]
fn a_flush_publishes_the_batches_before_it() {
    let mut fold = Fold::new();
    fold.apply(unflushed_batch());

    let outcome = fold.apply(vec![grid_line(GRID_A, 1, 0, "b"), flush()]);

    assert!(
        outcome.flushed,
        "a batch ending in `flush` must report itself flushed; got {outcome:?}"
    );
    assert_eq!(
        fold.seq(),
        1,
        "one `flush` must advance the published seq from 0 to 1"
    );
    let frame = fold.frame(GRID_A);
    let cell = |row: usize| frame.cell(row, 0).map(|c| c.text.clone());
    assert_eq!(
        (cell(0), cell(1)),
        (Some("a".to_string()), Some("b".to_string())),
        "grid {GRID_A} must show the earlier batch's \"a\" on row 0 and the flushing batch's \"b\" \
         on row 1"
    );
    let snap = fold.shared.read();
    assert_eq!(
        snap.windows.get(&GRID_A).map(|w| w.win),
        Some(WIN_A),
        "the earlier batch's `win_pos` must be published at the `flush`; windows hold {:?}",
        snap.windows
    );
    assert_eq!(
        (snap.cursor.grid, snap.cursor.row, snap.cursor.col),
        (GRID_A, 0, 1),
        "the earlier batch's `grid_cursor_goto` must be published at the `flush`"
    );
    assert!(
        snap.cmdline.active && snap.cmdline.text() == PENDING_CMDLINE,
        "the earlier batch's `cmdline_show` must be published at the `flush`; the command line \
         is active: {}, reading {:?}",
        snap.cmdline.active,
        snap.cmdline.text()
    );
    drop(snap);
    let text = toast_text(&fold);
    assert!(
        fold.shared.read().toast.visible && text.contains(PENDING_MESSAGE),
        "the earlier batch's `msg_show` must be published at the `flush`; the toast reads {text:?}"
    );
}

#[test]
fn a_flush_that_changes_one_row_advances_only_that_row_and_its_grid() {
    let mut fold = Fold::new();
    fold.flush(vec![
        grid_resize(GRID_A, GRID_COLS, GRID_ROWS),
        grid_resize(GRID_B, GRID_COLS, GRID_ROWS),
    ]);
    let b_published = fold.frame(GRID_B);

    fold.flush(vec![grid_line(GRID_A, 2, 0, "x")]);

    assert_eq!(
        fold.seq(),
        2,
        "two flushes must leave the published seq at 2"
    );
    let a = fold.frame(GRID_A);
    assert_eq!(
        a.row_versions,
        vec![1, 1, 2, 1],
        "grid {GRID_A}'s rows, created at seq 1, must keep version 1 but row 2, which the seq-2 \
         flush drew and which must read 2"
    );
    assert_eq!(
        a.stamp, 2,
        "grid {GRID_A}, changed by the seq-2 flush, must carry stamp 2"
    );
    let b = fold.frame(GRID_B);
    assert_eq!(
        (b.row_versions.clone(), b.stamp),
        (vec![1, 1, 1, 1], 1),
        "grid {GRID_B}, untouched since the seq-1 flush, must keep every row and its stamp at 1"
    );
    assert_eq!(
        fold.frame(OUTER_GRID).stamp,
        0,
        "the outer grid, untouched since the snapshot was created, must keep stamp 0"
    );
    assert!(
        Arc::ptr_eq(&b_published, &b),
        "grid {GRID_B}, untouched by the seq-2 flush, must keep the frame the seq-1 flush \
         published: the seq-2 frame is a different allocation ({:p}) from the seq-1 frame ({:p})",
        Arc::as_ptr(&b),
        Arc::as_ptr(&b_published)
    );
}

/// A fold whose grid [`GRID_A`] has row 1 at version 2 and its other rows at 1.
fn grid_with_one_row_ahead() -> Fold {
    let mut fold = Fold::new();
    fold.flush(vec![grid_resize(GRID_A, GRID_COLS, GRID_ROWS)]);
    fold.flush(vec![grid_line(GRID_A, 1, 0, "y")]);
    assert_eq!(
        fold.frame(GRID_A).row_versions,
        vec![1, 2, 1, 1],
        "premise: a row drawn by the seq-2 flush reads 2 and the rest read 1"
    );
    fold
}

#[test]
fn a_resize_sets_every_row() {
    let mut fold = grid_with_one_row_ahead();

    fold.flush(vec![grid_resize(GRID_A, GRID_COLS + 2, GRID_ROWS + 1)]);

    let frame = fold.frame(GRID_A);
    assert_eq!(
        frame.rows,
        GRID_ROWS as usize + 1,
        "the resize must reach the published grid"
    );
    assert_eq!(
        (frame.row_versions.clone(), frame.stamp),
        (vec![3; GRID_ROWS as usize + 1], 3),
        "a resize published at seq 3 must set every row, the added one included, and the stamp \
         to 3"
    );
}

#[test]
fn a_clear_sets_every_row() {
    let mut fold = grid_with_one_row_ahead();

    fold.flush(vec![grid_clear(GRID_A)]);

    let frame = fold.frame(GRID_A);
    assert_eq!(
        (frame.row_versions.clone(), frame.stamp),
        (vec![3; GRID_ROWS as usize], 3),
        "a clear published at seq 3 must set every row and the stamp to 3"
    );
}

#[test]
fn a_scroll_sets_the_rows_of_its_region() {
    const SCROLL_GRID_ROWS: u64 = 6;
    let mut fold = Fold::new();
    fold.flush(vec![grid_resize(GRID_A, GRID_COLS, SCROLL_GRID_ROWS)]);

    fold.flush(vec![grid_scroll(GRID_A, 1, 4, 0, GRID_COLS, 1)]);

    let frame = fold.frame(GRID_A);
    assert_eq!(
        frame.row_versions,
        vec![1, 2, 2, 2, 1, 1],
        "a scroll of rows 1 to 3 published at seq 2 must set those rows to 2 and leave rows 0, 4 \
         and 5 at 1"
    );
    assert_eq!(
        frame.stamp, 2,
        "grid {GRID_A}, scrolled by the seq-2 flush, must carry stamp 2"
    );
}

#[test]
fn new_default_colors_set_every_row_of_every_grid() {
    let mut fold = Fold::new();
    fold.flush(vec![
        grid_resize(GRID_A, GRID_COLS, GRID_ROWS),
        grid_resize(GRID_B, GRID_COLS, GRID_ROWS),
    ]);

    fold.flush(vec![default_colors_set()]);

    for (id, rows) in [
        (OUTER_GRID, ROWS),
        (GRID_A, GRID_ROWS as usize),
        (GRID_B, GRID_ROWS as usize),
    ] {
        let frame = fold.frame(id);
        assert_eq!(
            (frame.row_versions.clone(), frame.stamp),
            (vec![2; rows], 2),
            "new default colors published at seq 2 must set every row of grid {id} and its stamp \
             to 2"
        );
    }
}

#[test]
fn a_flush_advances_generation_once_and_an_unflushed_batch_not_at_all() {
    let mut fold = Fold::new();
    let g0 = fold.shared.read().generation;

    fold.apply(unflushed_batch());
    let unflushed = fold.shared.read().generation;
    assert_eq!(
        unflushed, g0,
        "a batch with no `flush` publishes nothing, so it must leave generation at {g0}; left \
         is generation after it"
    );

    fold.flush(vec![grid_line(OUTER_GRID, 0, 0, "z")]);
    let flushed = fold.shared.read().generation;
    assert_eq!(
        flushed,
        g0 + 1,
        "one `flush` publishes once, so it must advance generation from {g0} by exactly 1; left \
         is generation after it, at seq {}",
        fold.seq()
    );
}

#[test]
fn a_flush_keeps_the_out_of_band_facets() {
    let shared = SharedSnapshot::new(COLS, ROWS);
    let mut fold = Fold::over(shared.clone());
    let path = PathBuf::from("/w/facet.md");
    let theme = ThemeColors {
        cursor: ThemeGroup {
            fg: Some(Rgb { r: 1, g: 2, b: 3 }),
            bg: None,
        },
        ..ThemeColors::default()
    };
    {
        let mut snap = shared.write();
        snap.active_win = Some(WIN_A);
        snap.current_file = Some(path.clone());
        snap.buffers.insert(WIN_A, path.clone());
        snap.theme = theme;
        snap.markdown_ticks.insert(TICK_BUFNR, TICK);
    }

    fold.flush(vec![grid_line(OUTER_GRID, 0, 0, "z")]);

    let snap = shared.read();
    let drawn = snap
        .grid(OUTER_GRID)
        .and_then(|g| g.cell(0, 0))
        .map(|c| c.text.clone());
    assert_eq!(
        (snap.seq, drawn.as_deref()),
        (1, Some("z")),
        "premise: the flush must publish, at seq 1 with \"z\" at the outer grid's origin"
    );
    assert_eq!(
        snap.active_win,
        Some(WIN_A),
        "a flush must keep the published active_win"
    );
    assert_eq!(
        snap.current_file.as_ref(),
        Some(&path),
        "a flush must keep the published current_file"
    );
    assert_eq!(
        snap.buffers.get(&WIN_A),
        Some(&path),
        "a flush must keep the published buffers; they hold {:?}",
        snap.buffers
    );
    assert_eq!(snap.theme, theme, "a flush must keep the published theme");
    assert_eq!(
        snap.markdown_ticks.get(&TICK_BUFNR),
        Some(&TICK),
        "a flush must keep the published markdown_ticks; they hold {:?}",
        snap.markdown_ticks
    );
}

/// The Markdown buffer [`WIN_A`] shows in place.
const IN_PLACE_BUFNR: i64 = 8;

/// A `wolf_windows` report's entry listing `win` in place on [`IN_PLACE_BUFNR`], a named
/// Markdown buffer.
fn in_place_entry(win: i64) -> WindowReport {
    WindowReport {
        win,
        full_width: false,
        shows: WindowShows::Buffer(WinBuffer {
            bufnr: IN_PLACE_BUFNR,
            path: Some(PathBuf::from("/w/frame.md")),
            is_drawer: false,
            terminal: None,
        }),
        filetype: "markdown".to_owned(),
        in_place: Some(MarkdownCursor { line: 1, col: 0 }),
    }
}

/// A `wolf_windows` report of [`WIN_A`] listed in place on [`IN_PLACE_BUFNR`].
fn in_place_report() -> Event {
    Event::Windows(vec![in_place_entry(WIN_A)])
}

/// The frame P1 sends for [`WIN_A`].
fn a_frame() -> InPlaceFrame {
    InPlaceFrame {
        source_bufnr: IN_PLACE_BUFNR,
        tick: 5,
        table_first: 1,
        table_last: 2,
        first_line: 1,
        last_line: 2,
        rows: 2,
        anchor: 0,
        top_line: 1,
        skipcol: 0,
        cut: false,
        act: 0,
        body_version: 0,
        scroll: Default::default(),
        click: Default::default(),
        whole: false,
        land: PageLand::default(),
        search: false,
        search_row: None,
    }
}

/// The version of the body [`seeded_body`] builds.
const SEEDED_VERSION: u64 = 11;

/// A body of [`IN_PLACE_BUFNR`] at [`a_frame`]'s tick, version [`SEEDED_VERSION`], whose table
/// holds that frame's unit, built through `wire::from_value` because its highlight epoch is
/// core's own.
fn seeded_body() -> PreviewBody {
    let unit = Value::Map(vec![
        (Value::from("first_line"), Value::from(1)),
        (Value::from("last_line"), Value::from(2)),
    ]);
    let fields = Value::Map(vec![
        (Value::from("version"), Value::from(SEEDED_VERSION)),
        (Value::from("tick"), Value::from(a_frame().tick)),
        (Value::from("body"), Value::from("<p>seeded</p>")),
        (Value::from("epoch"), Value::from(0)),
        (Value::from("units"), Value::Array(vec![unit])),
    ]);
    let body: PreviewBody = wire::from_value(fields)
        .unwrap_or_else(|e| panic!("the seeded body's field map did not convert: {e:?}"));
    assert!(
        body.version == SEEDED_VERSION && body.tick == a_frame().tick && body.units.len() == 1,
        "premise: wire::from_value builds the body its field map names, its unit included; got \
         {body:?}"
    );
    body
}

/// [`a_frame`] as published beside [`seeded_body`], naming it.
fn named_frame() -> InPlaceFrame {
    InPlaceFrame {
        body_version: SEEDED_VERSION,
        ..a_frame()
    }
}

/// [`WIN_A`]'s published frame, cloned out of the read guard.
fn published_frame(fold: &Fold) -> Option<InPlaceFrame> {
    fold.shared.read().in_place_frames.get(&WIN_A).copied()
}

/// P1's steps up to its flush: [`WIN_A`] bound to [`GRID_A`] and reported in place, the buffer's
/// [`seeded_body`] published, then the refit, then a batch drawing [`GRID_A`]'s row 0 as
/// `framed` and flushing. Returns the published frame after the refit, before the flush.
fn refit_then_flush(fold: &mut Fold) -> Option<InPlaceFrame> {
    fold.flush(vec![
        grid_resize(GRID_A, GRID_COLS, GRID_ROWS),
        win_pos(GRID_A, WIN_A, GRID_COLS, GRID_ROWS),
    ]);
    fold.event(in_place_report());
    assert!(
        fold.shared.read().in_place.contains_key(&WIN_A),
        "premise: the report publishes {WIN_A}'s in-place entry"
    );
    fold.shared
        .write()
        .preview_bodies
        .insert(IN_PLACE_BUFNR, seeded_body());
    fold.event(Event::Refit {
        win: WIN_A,
        frame: a_frame(),
    });
    let before = published_frame(fold);
    fold.flush(vec![grid_line(GRID_A, 0, 0, "framed")]);
    before
}

/// P1: a refit is published at the next flush, with the rows that flush carries and naming the
/// body at its tick, and not before.
#[test]
fn a_refit_is_published_at_the_next_flush() {
    let mut fold = Fold::new();

    let before = refit_then_flush(&mut fold);

    assert_eq!(
        before, None,
        "a refit must not publish its frame before the flush that carries its rows; left is \
         {WIN_A}'s published frame after the refit"
    );
    let snap = fold.shared.read();
    let row = snap.grid(GRID_A).map(|g| g.row_text(0));
    let frame = snap.in_place_frames.get(&WIN_A).copied();
    drop(snap);
    assert_eq!(
        (frame, row.as_deref().map(str::trim_end)),
        (Some(named_frame()), Some("framed")),
        "the flush after the refit must publish {WIN_A}'s frame, naming the body {SEEDED_VERSION} \
         at its tick, and grid {GRID_A}'s row 0 together; left is the published frame and row"
    );
}

/// P2: a windows report that leaves a window out drops its published frame in its own publish,
/// with no flush between.
#[test]
fn a_windows_report_drops_a_published_frame_at_once() {
    let mut fold = Fold::new();
    refit_then_flush(&mut fold);
    assert_eq!(
        published_frame(&fold),
        Some(named_frame()),
        "premise: P1's flush publishes {WIN_A}'s frame"
    );
    let seq = fold.seq();

    fold.event(Event::Windows(Vec::new()));

    let snap = fold.shared.read();
    let seen = (
        snap.in_place.contains_key(&WIN_A),
        snap.in_place_frames.get(&WIN_A).copied(),
        snap.seq,
    );
    drop(snap);
    assert_eq!(
        seen,
        (false, None, seq),
        "a report without {WIN_A} must drop its in-place entry and its published frame in the \
         report's own publish, with no flush between; left is whether the entry stands, the \
         published frame and seq, right seq before the report"
    );
}

/// [`a_frame`] at a tick no published body has.
fn bodiless_frame() -> InPlaceFrame {
    InPlaceFrame {
        tick: a_frame().tick + 1,
        ..a_frame()
    }
}

/// P3: a refit at a tick no body has is not published: the window keeps the frame published
/// before it, and a window with none before has none.
#[test]
fn a_refit_naming_no_held_body_keeps_the_frame_before_it() {
    let mut fold = Fold::new();
    refit_then_flush(&mut fold);
    assert_eq!(
        published_frame(&fold),
        Some(named_frame()),
        "premise: P1's flush publishes {WIN_A}'s frame naming the seeded body"
    );

    fold.event(Event::Refit {
        win: WIN_A,
        frame: bodiless_frame(),
    });
    fold.flush(vec![grid_line(GRID_A, 1, 0, "later")]);
    assert_eq!(
        published_frame(&fold),
        Some(named_frame()),
        "a refit of {WIN_A} at tick {}, which no body has, must leave the frame published before \
         it, naming the body {SEEDED_VERSION} at tick {}; left is {WIN_A}'s published frame",
        bodiless_frame().tick,
        a_frame().tick
    );

    fold.flush(vec![
        grid_resize(GRID_B, GRID_COLS, GRID_ROWS),
        win_pos(GRID_B, WIN_B, GRID_COLS, GRID_ROWS),
    ]);
    fold.event(Event::Windows(vec![
        in_place_entry(WIN_A),
        in_place_entry(WIN_B),
    ]));
    assert!(
        fold.shared.read().in_place.contains_key(&WIN_B),
        "premise: the report publishes {WIN_B}'s in-place entry"
    );
    fold.event(Event::Refit {
        win: WIN_B,
        frame: bodiless_frame(),
    });
    fold.flush(vec![grid_line(GRID_B, 0, 0, "framed")]);
    let frame = fold.shared.read().in_place_frames.get(&WIN_B).copied();
    assert_eq!(
        frame,
        None,
        "a refit of {WIN_B}, which had no frame, at tick {}, which no body has, must publish no \
         frame for it; left is its published frame",
        bodiless_frame().tick
    );
}

/// The version of SM5's body that its frame names, at [`SM5_FRAME_TICK`].
const SM5_FRAMED: u64 = 1;
/// The tick of the body [`SM5_FRAMED`].
const SM5_FRAME_TICK: u64 = 4;
/// The version of SM5's newest body, at [`SM5_NEWEST_TICK`].
const SM5_NEWEST: u64 = 2;
/// The tick of the body [`SM5_NEWEST`].
const SM5_NEWEST_TICK: u64 = 5;

/// A body of [`IN_PLACE_BUFNR`] of `version` at `tick`, with one unit, lines 1 to 2, built
/// through `wire::from_value` as [`seeded_body`] is.
fn body_at(version: u64, tick: u64) -> PreviewBody {
    let unit = Value::Map(vec![
        (Value::from("first_line"), Value::from(1)),
        (Value::from("last_line"), Value::from(2)),
    ]);
    let fields = Value::Map(vec![
        (Value::from("version"), Value::from(version)),
        (Value::from("tick"), Value::from(tick)),
        (Value::from("body"), Value::from("<p>searched</p>")),
        (Value::from("epoch"), Value::from(0)),
        (Value::from("units"), Value::Array(vec![unit])),
    ]);
    wire::from_value(fields)
        .unwrap_or_else(|e| panic!("the body's field map did not convert: {e:?}"))
}

/// A snapshot in which [`WIN_A`] shows [`IN_PLACE_BUFNR`] in place, with a frame naming the held
/// body [`SM5_FRAMED`] while the buffer's newest is [`SM5_NEWEST`].
fn framed_snapshot() -> Snapshot {
    let mut snap = Snapshot::new(COLS, ROWS);
    snap.in_place.insert(
        WIN_A,
        InPlaceInfo {
            source_bufnr: IN_PLACE_BUFNR,
            source_path: PathBuf::from("/w/frame.md"),
            source_full_width: false,
            cursor: MarkdownCursor { line: 1, col: 0 },
        },
    );
    snap.in_place_frames.insert(
        WIN_A,
        InPlaceFrame {
            tick: SM5_FRAME_TICK,
            body_version: SM5_FRAMED,
            ..a_frame()
        },
    );
    snap.in_place_bodies.insert(
        IN_PLACE_BUFNR,
        InPlaceBodies {
            marks: SM5_FRAMED,
            bodies: vec![body_at(SM5_FRAMED, SM5_FRAME_TICK)],
        },
    );
    snap.preview_bodies
        .insert(IN_PLACE_BUFNR, body_at(SM5_NEWEST, SM5_NEWEST_TICK));
    let framed = snap
        .in_place_frame(WIN_A)
        .map(|(f, b)| (f.body_version, b.tick));
    assert_eq!(
        framed,
        Some((SM5_FRAMED, SM5_FRAME_TICK)),
        "premise: the snapshot reads {WIN_A}'s frame beside the held body it names; left is the \
         body's (version, tick)"
    );
    snap
}

/// Matches at `tick`: one `(line, start, end)` per triple of `ranges`.
fn matches_at(tick: u64, ranges: &[(u32, u32, u32)]) -> SearchMatches {
    SearchMatches {
        tick,
        ranges: Arc::new(
            ranges
                .iter()
                .map(|&(line, start, end)| SourceRange { line, start, end })
                .collect(),
        ),
    }
}

/// The body version a string `search_paint` answered names, `None` for no string; panics when
/// the string names none.
fn painted_version(paint: Option<&str>) -> Option<u64> {
    paint.map(|paint| {
        serde_json::from_str::<serde_json::Value>(paint)
            .ok()
            .and_then(|value| value["version"].as_u64())
            .unwrap_or_else(|| panic!("search_paint's string {paint:?} names no version"))
    })
}

/// SM5: `search_paint` answers for [`WIN_A`] only against the body its frame names, and only at
/// that body's tick for a list that holds a match: none for a list at the newest body's tick, the
/// framed body for a list at its own tick and for an empty list at any tick, and none for a
/// window with no frame.
#[test]
fn the_pages_string_pairs_matches_only_with_the_framed_body_at_their_tick() {
    let mut snap = framed_snapshot();
    let mut answer = |matches: SearchMatches| {
        snap.search_matches.insert(IN_PLACE_BUFNR, matches);
        painted_version(search_paint(&snap, WIN_A).as_deref())
    };
    let answers = [
        answer(matches_at(SM5_NEWEST_TICK, &[(1, 0, 5)])),
        answer(matches_at(SM5_FRAME_TICK, &[(1, 0, 5)])),
        answer(matches_at(SM5_NEWEST_TICK, &[])),
    ];
    assert_eq!(
        answers,
        [None, Some(SM5_FRAMED), Some(SM5_FRAMED)],
        "with {WIN_A}'s frame naming body {SM5_FRAMED} at tick {SM5_FRAME_TICK} and the newest \
         body {SM5_NEWEST} at tick {SM5_NEWEST_TICK}, search_paint must answer, as the version \
         its string names: none for a match at tick {SM5_NEWEST_TICK}, {SM5_FRAMED} for a match \
         at tick {SM5_FRAME_TICK}, and {SM5_FRAMED} for no match at tick {SM5_NEWEST_TICK}; \
         left is what it answered, None for no string"
    );
    let unframed = search_paint(&snap, WIN_B);
    assert_eq!(
        unframed, None,
        "{WIN_B} has no frame, so search_paint must answer no string for it; left is its answer"
    );
}

/// Another Markdown buffer, which no window shows in place.
const OTHER_BUFNR: i64 = 9;

/// A buffer's matches as `(tick, (line, start, end) triples)`, `None` for none.
type HeldMatches = Option<(u64, Vec<(u32, u32, u32)>)>;

/// The fold's state and the published snapshot's matches of `bufnr`, as `(tick, triples)`.
fn held_matches(fold: &Fold, bufnr: i64) -> [HeldMatches; 2] {
    let read = |snap: &Snapshot| -> HeldMatches {
        snap.search_matches.get(&bufnr).map(|m| {
            (
                m.tick,
                m.ranges.iter().map(|r| (r.line, r.start, r.end)).collect(),
            )
        })
    };
    [read(fold.fold.state()), read(&fold.shared.read())]
}

/// A fold whose [`WIN_A`] is reported in place on [`IN_PLACE_BUFNR`].
fn fold_in_place() -> Fold {
    let mut fold = Fold::new();
    fold.flush(vec![
        grid_resize(GRID_A, GRID_COLS, GRID_ROWS),
        win_pos(GRID_A, WIN_A, GRID_COLS, GRID_ROWS),
    ]);
    fold.event(in_place_report());
    assert!(
        fold.shared.read().in_place.contains_key(&WIN_A),
        "premise: the report publishes {WIN_A}'s in-place entry"
    );
    fold
}

/// SM9: a buffer no `in_place` entry shows takes no matches, with no facet and no wake, and the
/// buffer [`WIN_A`] shows in place takes them, in the fold's state and the published snapshot,
/// with the `SearchMatches` facet.
#[test]
fn only_a_buffer_shown_in_place_takes_its_matches() {
    let mut fold = fold_in_place();
    let triples = [(1, 0, 5)];

    let outcome = fold.event(Event::SearchMatches {
        bufnr: OTHER_BUFNR,
        matches: matches_at(3, &triples),
    });
    assert_eq!(
        (
            (outcome.facet, outcome.wake),
            held_matches(&fold, OTHER_BUFNR)
        ),
        ((None, false), [None, None]),
        "matches of buffer {OTHER_BUFNR}, which no in_place entry shows, must not be taken: no \
         facet, no wake, and no entry in the fold's state or the published snapshot; left is the \
         outcome's (facet, wake) and the entry each holds as (tick, triples)"
    );

    let outcome = fold.event(Event::SearchMatches {
        bufnr: IN_PLACE_BUFNR,
        matches: matches_at(3, &triples),
    });
    let taken = Some((3, triples.to_vec()));
    assert_eq!(
        (
            (outcome.facet, outcome.wake),
            held_matches(&fold, IN_PLACE_BUFNR)
        ),
        ((Some(Facet::SearchMatches), true), [taken.clone(), taken]),
        "matches of buffer {IN_PLACE_BUFNR}, which {WIN_A} shows in place, must be taken into the \
         fold's state and the published snapshot with the SearchMatches facet and a wake; left \
         is the outcome's (facet, wake) and the entry each holds as (tick, triples)"
    );
}

/// SM10: a windows report that drops the last `in_place` entry showing a buffer drops its matches
/// from the fold's state and from the published snapshot.
#[test]
fn a_windows_report_drops_the_matches_of_a_buffer_no_longer_shown_in_place() {
    let mut fold = fold_in_place();
    fold.event(Event::SearchMatches {
        bufnr: IN_PLACE_BUFNR,
        matches: matches_at(3, &[(1, 0, 5)]),
    });
    let before = held_matches(&fold, IN_PLACE_BUFNR);
    assert!(
        before.iter().all(Option::is_some),
        "premise: the matches of {IN_PLACE_BUFNR} stand in the fold's state and the published \
         snapshot; they are {before:?}"
    );

    fold.event(Event::Windows(Vec::new()));
    assert_eq!(
        held_matches(&fold, IN_PLACE_BUFNR),
        [None, None],
        "a report without {WIN_A}, the last window showing {IN_PLACE_BUFNR} in place, must drop \
         its matches from the fold's state and from the published snapshot; left is what each \
         holds as (tick, triples)"
    );
}

// --- SM13: the page's one set --------------------------------------------------------------------

/// The text SM13's body renders: two one-line paragraphs, whose units are `1-2` and `3-3`, each
/// holding an `alpha`.
const SM13_SOURCE: &str = "alpha one\n\nbeta alpha\n";
/// The version of SM13's body.
const SM13_VERSION: u64 = 3;
/// The tick of that body.
const SM13_TICK: u64 = 6;
/// The `alpha`s of [`SM13_SOURCE`], as `(line, start, end)`.
const SM13_ALPHAS: [(u32, u32, u32); 2] = [(1, 0, 5), (3, 5, 10)];
/// The page ranges of [`SM13_ALPHAS`], as `[first, last, start, end]`: each paragraph renders as
/// its own text.
const SM13_PAGES: [[u32; 4]; 2] = [[1, 2, 0, 5], [3, 3, 5, 10]];

/// A body of [`IN_PLACE_BUFNR`] at [`SM13_VERSION`] and [`SM13_TICK`] rendered from `source`,
/// with its units and projection, so ranges map onto it.
fn body_of(source: &str) -> PreviewBody {
    let rendered = render_body_with_projection(source, &[]);
    let mut body = body_at(SM13_VERSION, SM13_TICK);
    body.body = Arc::from(rendered.body.as_str());
    body.units = Arc::new(rendered.units);
    body.projection = Arc::new(rendered.projection);
    body
}

/// [`body_of`] [`SM13_SOURCE`].
fn projected_body() -> PreviewBody {
    let body = body_of(SM13_SOURCE);
    let pages: Vec<[u32; 4]> = body
        .projection
        .to_page(
            &body.units,
            &SM13_ALPHAS.map(|(line, start, end)| SourceRange { line, start, end }),
        )
        .iter()
        .map(|p| [p.first, p.last, p.start, p.end])
        .collect();
    assert_eq!(
        pages, SM13_PAGES,
        "premise: the projection maps each alpha of {SM13_SOURCE:?} onto its paragraph's text; \
         left is each page range as [first, last, start, end]"
    );
    body
}

/// A snapshot in which [`WIN_A`] and [`WIN_B`] both show [`IN_PLACE_BUFNR`] in place, each with a
/// frame naming [`projected_body`].
fn two_framed_snapshot() -> Snapshot {
    let mut snap = Snapshot::new(COLS, ROWS);
    for win in [WIN_A, WIN_B] {
        snap.in_place.insert(
            win,
            InPlaceInfo {
                source_bufnr: IN_PLACE_BUFNR,
                source_path: PathBuf::from("/w/frame.md"),
                source_full_width: false,
                cursor: MarkdownCursor { line: 1, col: 0 },
            },
        );
        snap.in_place_frames.insert(
            win,
            InPlaceFrame {
                tick: SM13_TICK,
                body_version: SM13_VERSION,
                ..a_frame()
            },
        );
    }
    let body = projected_body();
    snap.in_place_bodies.insert(
        IN_PLACE_BUFNR,
        InPlaceBodies {
            marks: SM13_VERSION,
            bodies: vec![body.clone()],
        },
    );
    snap.preview_bodies.insert(IN_PLACE_BUFNR, body);
    snap
}

/// `search_paint`'s string for `win` in `snap`, parsed, `None` for no string.
fn paint_value(snap: &Snapshot, win: i64) -> Option<serde_json::Value> {
    search_paint(snap, win).map(|paint| {
        serde_json::from_str(&paint)
            .unwrap_or_else(|e| panic!("search_paint's string {paint:?} does not parse: {e}"))
    })
}

/// SM13: with [`WIN_A`] and [`WIN_B`] framed on one buffer, each window's string is the one set
/// [`SEARCH_SET`] and no member after it, holding its ranges and no point, since every match
/// covers rendered text: the page ranges of its matches for a list at the body's tick, and no
/// range for an empty list.
#[test]
fn the_pages_string_holds_the_search_set_alone() {
    let mut snap = two_framed_snapshot();
    let mut strings = |ranges: &[(u32, u32, u32)]| {
        snap.search_matches
            .insert(IN_PLACE_BUFNR, matches_at(SM13_TICK, ranges));
        [paint_value(&snap, WIN_A), paint_value(&snap, WIN_B)]
    };
    let found = [strings(&SM13_ALPHAS), strings(&[])];
    let set = |ranges: serde_json::Value| {
        Some(serde_json::json!({
            "version": SM13_VERSION,
            "sets": [{ "name": SEARCH_SET, "ranges": ranges, "points": [] }],
        }))
    };
    let matched = set(serde_json::json!(SM13_PAGES));
    let empty = set(serde_json::json!([]));
    assert_eq!(
        found,
        [[matched.clone(), matched], [empty.clone(), empty]],
        "with {WIN_A} and {WIN_B} framed on buffer {IN_PLACE_BUFNR}, each window's string must \
         hold the one set {SEARCH_SET} and nothing after it, with no point: both alphas' page \
         ranges for a list of them at the body's tick, and no range for an empty list; left is \
         each window's string, parsed, None for no string, for the list and then for the empty \
         one. A set without `points` is one the page marks nothing from"
    );
}

// --- SM14: a match with no rendered text ---------------------------------------------------------

/// The text SM14's body renders: two one-line paragraphs, units `1-2` and `3-3`, the second
/// holding its `alpha` only in a link's address, which renders no text.
const SM14_SOURCE: &str = "alpha one\n\nbeta [x](alpha)\n";
/// The `alpha`s of [`SM14_SOURCE`], as `(line, start, end)`.
const SM14_ALPHAS: [(u32, u32, u32); 2] = [(1, 0, 5), (3, 9, 14)];

/// SM14: the string of a window whose buffer's matches include one with no rendered text carries
/// that match's point beside the other's page range, in the one set [`SEARCH_SET`]: unit `3-3`
/// after `beta x`, held by `3-3`, so the page can mark where the address stands.
#[test]
fn the_pages_string_carries_the_point_of_a_match_with_no_rendered_text() {
    let mut snap = two_framed_snapshot();
    let body = body_of(SM14_SOURCE);
    let units: Vec<(u32, u32)> = body
        .units
        .iter()
        .map(|u| (u.first_line, u.last_line))
        .collect();
    assert_eq!(
        units,
        [(1, 2), (3, 3)],
        "premise: {SM14_SOURCE:?} renders two units; left is each as (first, last)"
    );
    snap.in_place_bodies.insert(
        IN_PLACE_BUFNR,
        InPlaceBodies {
            marks: SM13_VERSION,
            bodies: vec![body.clone()],
        },
    );
    snap.preview_bodies.insert(IN_PLACE_BUFNR, body);
    snap.search_matches
        .insert(IN_PLACE_BUFNR, matches_at(SM13_TICK, &SM14_ALPHAS));
    let found = paint_value(&snap, WIN_A);
    let want = serde_json::json!({
        "version": SM13_VERSION,
        "sets": [{ "name": SEARCH_SET, "ranges": [[1, 2, 0, 5]], "points": [[3, 3, 6, 3, 3]] }],
    });
    assert_eq!(
        found,
        Some(want),
        "with {WIN_A} framed on {SM14_SOURCE:?} and the matches {SM14_ALPHAS:?} at the body's tick, \
         its string must hold the first alpha's page range and, for the second, which lies in a \
         link's address, the point [first, last, offset, source_first, source_last] after `beta \
         x`; left is the string, parsed, None for no string. No point means the page marks \
         nothing for that match; a range for it means the address was taken to render text"
    );
}
