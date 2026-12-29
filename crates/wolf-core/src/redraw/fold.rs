//! The fold: applies each decoded [`Event`] to the snapshot state, purely.
//!
//! [`RedrawFold::apply`] is a function of the event and the fold's state alone: it makes no RPC,
//! sends on no channel, reads no clock, takes no lock and does no I/O. What an event changes is
//! in the state; what else it causes, the publish, the wake and every effect on the rest of core,
//! is in the [`FoldOutcome`] it returns, which the handler's effects carry out.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::command::Command;
use crate::layout::{LayoutIntent, SplitOrientation};
use crate::nav_history::NavTarget;
use crate::redraw::decode::{
    Event, GridLineCell, HistoryEntry, RedrawEvent, WindowReport, WindowShows,
};
use crate::render::{
    reset_snapshot, Cell, Cmdline, DefaultColors, InPlaceInfo, Message, PendingConfirm, Pum, Rgb,
    SharedSnapshot, Snapshot, ToastChunk, ToastDismissal, WinInfo,
};
use crate::terminal::TerminalId;

/// What one event does beyond the fold's state, for the handler's effects to carry out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoldOutcome {
    /// The event carried `flush`: the fold advanced `seq`, and its redraw state is to publish.
    pub flushed: bool,
    /// The out-of-band facet the event changed, to publish.
    pub facet: Option<Facet>,
    /// What else the event causes, in the order it is to happen, after the publish.
    pub effects: Vec<Effect>,
    /// Whether the front-end is to wake once everything above is done.
    pub wake: bool,
}

/// An out-of-band facet of the [`Snapshot`]: a group of fields one notification sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facet {
    /// `current_file`, `current_filetype`, `current_is_preview` and `current_is_full_width`.
    CurrentFile,
    /// `buffers`, `win_buffers`, `full_width`, `previews`, `in_place` and `pagers`, which keeps
    /// only the windows `previews` holds; its publish also drops each `in_place_frames` entry
    /// whose window's `in_place` entry went or shows another buffer, the held bodies of each
    /// buffer no `in_place` entry shows, and the search matches of each buffer neither an
    /// `in_place` entry nor a `previews` entry shows.
    Windows,
    /// `active_win`.
    ActiveWin,
    /// `tab_cwd`.
    TabCwd,
    /// `open_files`.
    OpenFiles,
    /// `theme`.
    Theme,
    /// `markdown_ticks`.
    MarkdownTicks,
    /// `markdown_cursors`, and `in_place`, whose entries' cursors a cursor notification moves.
    MarkdownCursors,
    /// `scroll_rows`.
    ScrollRows,
    /// `search_matches`.
    SearchMatches,
    /// `pagers`.
    Pagers,
}

/// Something an event causes outside the fold's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Steps of the navigation history, in order.
    Nav(Vec<NavStep>),
    /// The editor's default colours, for the terminal sessions and the highlight cache.
    DefaultColours(DefaultColors),
    /// The theme's colours, for the terminal sessions.
    ThemeColours {
        /// The cursor's background.
        cursor: Option<Rgb>,
        /// The sixteen terminal colours.
        ansi: [Option<Rgb>; 16],
    },
    /// Drop the preview's code-block highlights.
    DropHighlights,
    /// The drawer shows this terminal session.
    NoteDrawer(TerminalId),
    /// Queue a layout intent for the front-end.
    PushIntent(LayoutIntent),
    /// Count one more applied `wolf_windows` report, changed or not, for the stamps of the layout
    /// intents after it.
    WindowsReported,
    /// Queue a command for the front-end.
    PushCommand(Command),
    /// Ask the session server to end the session, forced or not.
    RequestEnd {
        /// Whether the end is forced.
        force: bool,
    },
    /// Neovim's working directory.
    SetCwd(PathBuf),
    /// Record a directory the user changed into as recent.
    RecordDir(PathBuf),
    /// A buffer event changed the filesystem, for the file-search sessions.
    FsChanged {
        /// The canonical path, empty for a refocus edge.
        path: PathBuf,
        /// Whether a rescan is forced.
        force: bool,
    },
    /// Open a terminal session in window `win`.
    OpenTerminal {
        /// The window.
        win: i64,
    },
    /// Split the terminal pane showing session `id`.
    SplitTerminal {
        /// The pane's session.
        id: TerminalId,
        /// Which way to split.
        orientation: SplitOrientation,
    },
    /// End the waits `ids` with `status`.
    EndWaits {
        /// The waits.
        ids: Vec<u64>,
        /// The status each ends with.
        status: i32,
    },
}

/// One step of a window's navigation history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavStep {
    /// Window `win` shows `target`.
    Observe {
        /// The window.
        win: i64,
        /// What it shows.
        target: NavTarget,
    },
    /// Window `win`'s history goes: it closed, or it shows a terminal.
    Prune {
        /// The window.
        win: i64,
    },
}

/// The redraw handler's fold: the whole snapshot state, redraw fields and out-of-band facets
/// alike, into which each decoded [`Event`] is applied.
///
/// The fold is pure, so a session client's replica runs it over the same events. It
/// is the authority for every facet: a facet event changes the state only when the value it
/// carries differs, and only then names the facet to publish. Neovim may split one screen update
/// across several `redraw` notifications and only `flush` ends it, so nothing a notification
/// changes is published before its `flush`.
pub struct RedrawFold {
    /// The snapshot as the events so far left it.
    state: Snapshot,
    /// The width a [`reset`](Self::reset) starts the outer grid over at.
    cols: usize,
    /// See [`cols`](Self::cols).
    rows: usize,
}

impl RedrawFold {
    /// A fold starting from what `shared` publishes, resetting to `shared`'s size.
    #[must_use]
    pub fn new(shared: &SharedSnapshot) -> Self {
        let state = shared.read().clone();
        let (cols, rows) = shared.size();
        Self { state, cols, rows }
    }

    /// A fold starting from `state`, resetting to `cols` by `rows`, as a session client's
    /// replica starts from its server's.
    #[must_use]
    pub fn from_state(state: Snapshot, cols: usize, rows: usize) -> Self {
        Self { state, cols, rows }
    }

    /// The snapshot as the events so far left it.
    #[must_use]
    pub fn state(&self) -> &Snapshot {
        &self.state
    }

    /// Applies one event, returning what else it causes.
    ///
    /// A `win_close` cannot report the closed WINDOW handle (its payload is just the grid), so
    /// it is resolved from the state's `windows` BEFORE the entry is removed, and its history
    /// pruned through [`Effect::Nav`].
    pub fn apply(&mut self, event: Event) -> FoldOutcome {
        match event {
            Event::Redraw(events) => self.redraw(events),
            Event::CurrentFile(file) => {
                let state = &mut self.state;
                let changed = state.current_file != file.path
                    || state.current_filetype != file.filetype
                    || state.current_is_preview != file.is_preview
                    || state.current_is_full_width != file.is_full_width;
                if changed {
                    state.current_file = file.path;
                    state.current_filetype = file.filetype;
                    state.current_is_preview = file.is_preview;
                    state.current_is_full_width = file.is_full_width;
                }
                facet_outcome(changed, Facet::CurrentFile)
            }
            Event::Windows(report) => self.windows(report),
            Event::ActiveWin(win) => {
                let changed = self.state.active_win != Some(win);
                self.state.active_win = Some(win);
                facet_outcome(changed, Facet::ActiveWin)
            }
            Event::TabCwd(cwd) => {
                let changed = self.state.tab_cwd != cwd;
                self.state.tab_cwd = cwd;
                facet_outcome(changed, Facet::TabCwd)
            }
            Event::OpenFiles(files) => {
                let files = Some(files);
                let changed = self.state.open_files != files;
                self.state.open_files = files;
                facet_outcome(changed, Facet::OpenFiles)
            }
            Event::Theme { theme, ansi } => {
                let changed = self.state.theme != theme;
                self.state.theme = theme;
                let mut outcome = facet_outcome(changed, Facet::Theme);
                // Always: the terminal registry compares the colours on its own.
                outcome.effects = vec![
                    Effect::DropHighlights,
                    Effect::ThemeColours {
                        cursor: theme.cursor.bg,
                        ansi,
                    },
                ];
                outcome
            }
            Event::MarkdownDirty { bufnr, tick } => {
                let changed = self.state.markdown_ticks.insert(bufnr, tick) != Some(tick);
                facet_outcome(changed, Facet::MarkdownTicks)
            }
            Event::MarkdownCursor { bufnr, cursor, win } => {
                let mut changed = self.state.markdown_cursors.insert(bufnr, cursor) != Some(cursor);
                // Only the window the cursor was read from moves, since two panes on one buffer
                // each keep their own cursor.
                if let Some(entry) = win.and_then(|win| self.state.in_place.get_mut(&win)) {
                    if entry.source_bufnr == bufnr && entry.cursor != cursor {
                        entry.cursor = cursor;
                        changed = true;
                    }
                }
                facet_outcome(changed, Facet::MarkdownCursors)
            }
            Event::SearchMatches { bufnr, matches } => {
                let shown = self.state.matched_buffers().any(|shown| shown == bufnr);
                let changed = shown && self.state.search_matches.get(&bufnr) != Some(&matches);
                if changed {
                    self.state.search_matches.insert(bufnr, matches);
                }
                facet_outcome(changed, Facet::SearchMatches)
            }
            Event::Pager { win, pager } => {
                let changed = self.state.pagers.insert(win, pager) != Some(pager);
                facet_outcome(changed, Facet::Pagers)
            }
            // No publish: the frame goes out with the redraw state, at the flush that carries the
            // rows it describes.
            Event::Refit { win, frame } => {
                let shown = self.state.in_place.get(&win);
                if shown.is_some_and(|entry| entry.source_bufnr == frame.source_bufnr) {
                    self.state.in_place_frames.insert(win, frame);
                }
                FoldOutcome::default()
            }
            Event::Layout(intent) => FoldOutcome {
                effects: intent.map(Effect::PushIntent).into_iter().collect(),
                wake: true,
                ..FoldOutcome::default()
            },
            Event::Command(command) => FoldOutcome {
                effects: command.map(Effect::PushCommand).into_iter().collect(),
                wake: true,
                ..FoldOutcome::default()
            },
            Event::EndSession { force } => FoldOutcome {
                effects: vec![Effect::RequestEnd { force }],
                wake: true,
                ..FoldOutcome::default()
            },
            // No wake: the `:cd` that fired this flushes a redraw after it, and that flush's
            // wake shows the new `live_cwd` to the front-ends.
            Event::Cwd { dir, initial } => {
                let mut effects = vec![Effect::SetCwd(dir.clone())];
                // The launch cwd is not a directory the user opened, so it is never recorded.
                if !initial {
                    effects.push(Effect::RecordDir(dir));
                }
                effects_outcome(effects)
            }
            Event::FsChanged { path, force } => {
                effects_outcome(vec![Effect::FsChanged { path, force }])
            }
            Event::TerminalOpen { win } => effects_outcome(vec![Effect::OpenTerminal { win }]),
            Event::TerminalSplit { id, orientation } => {
                effects_outcome(vec![Effect::SplitTerminal { id, orientation }])
            }
            Event::WaitEnded { ids, status } => {
                effects_outcome(vec![Effect::EndWaits { ids, status }])
            }
            Event::ScrollRows(rows) => {
                let changed = self.state.scroll_rows != rows;
                self.state.scroll_rows = rows;
                facet_outcome(changed, Facet::ScrollRows)
            }
        }
    }

    /// Starts the state over at the fold's size for a respawned Neovim, as
    /// [`SharedSnapshot::reset_for_respawn`] does the published snapshot.
    pub fn reset(&mut self) {
        reset_snapshot(&mut self.state, self.cols, self.rows);
    }

    /// Applies a toast dismissal made in the published snapshot: `Cleared` clears the toast
    /// unless it is a prompt, and `Hidden` dismisses it.
    pub(crate) fn apply_toast_dismissal(&mut self, dismissal: Option<ToastDismissal>) {
        match dismissal {
            Some(ToastDismissal::Cleared) => self.state.clear_dismissable_toast(),
            Some(ToastDismissal::Hidden) => {
                self.state.dismiss_toast();
            }
            None => {}
        }
    }

    /// Applies one `redraw` notification's events; a `flush` among them advances `seq`.
    fn redraw(&mut self, events: Vec<RedrawEvent>) -> FoldOutcome {
        let mut outcome = FoldOutcome::default();
        let mut closed_wins = Vec::new();
        let mut defaults_set = false;
        for event in events {
            defaults_set |= matches!(event, RedrawEvent::DefaultColorsSet(_));
            outcome.flushed |= apply_redraw_event(&mut self.state, event, &mut closed_wins);
        }
        if outcome.flushed {
            self.state.seq = next_seq(&self.state);
        }
        if !closed_wins.is_empty() {
            let prunes = closed_wins.into_iter().map(|win| NavStep::Prune { win });
            outcome.effects.push(Effect::Nav(prunes.collect()));
        }
        if defaults_set {
            outcome
                .effects
                .push(Effect::DefaultColours(self.state.highlights.defaults));
        }
        outcome.wake = outcome.flushed;
        outcome
    }

    /// Applies a `wolf_windows` report whole: the per-window maps are built from it and replace
    /// the state's together, so a window the report leaves out leaves them all.
    ///
    /// A window enters `in_place` when it is listed in place and shows a named Markdown buffer
    /// that is no terminal's placeholder (`specs/init-lua-contract.md`).
    fn windows(&mut self, report: Vec<WindowReport>) -> FoldOutcome {
        let mut buffers = HashMap::new();
        let mut win_buffers = HashMap::new();
        let mut full_width = HashMap::new();
        let mut previews = HashMap::new();
        let mut in_place = HashMap::new();
        for window in report {
            full_width.insert(window.win, window.full_width);
            match window.shows {
                WindowShows::Buffer(buffer) => {
                    if let Some(path) = &buffer.path {
                        buffers.insert(window.win, path.clone());
                    }
                    if let (Some(cursor), Some(path)) = (window.in_place, &buffer.path) {
                        if window.filetype == "markdown" && buffer.terminal.is_none() {
                            in_place.insert(
                                window.win,
                                InPlaceInfo {
                                    source_bufnr: buffer.bufnr,
                                    source_path: path.clone(),
                                    source_full_width: window.full_width,
                                    cursor,
                                },
                            );
                        }
                    }
                    win_buffers.insert(window.win, buffer);
                }
                // An empty source names no document, so its window enters neither map.
                WindowShows::Preview(preview) if preview.source_path.as_os_str().is_empty() => {}
                WindowShows::Preview(preview) => {
                    previews.insert(window.win, preview);
                }
            }
        }
        let drawer = win_buffers
            .values()
            .find(|buffer| buffer.is_drawer)
            .and_then(|buffer| buffer.terminal);
        let mut outcome = FoldOutcome::default();
        let state = &mut self.state;
        let shown_changed = state.buffers != buffers
            || state.win_buffers != win_buffers
            || state.full_width != full_width
            || state.previews != previews;
        let pagers_before = state.pagers.len();
        state.pagers.retain(|win, _| previews.contains_key(win));
        let pagers_changed = state.pagers.len() != pagers_before;
        if shown_changed || pagers_changed || state.in_place != in_place {
            state.buffers = buffers;
            state.win_buffers = win_buffers;
            state.full_width = full_width;
            state.previews = previews;
            state.in_place = in_place;
            state.drop_stale_frames();
            outcome.facet = Some(Facet::Windows);
            // A change to `in_place` alone moves no history target.
            if shown_changed {
                outcome.effects.push(Effect::Nav(nav_steps(state)));
            }
            outcome.wake = true;
        }
        if let Some(id) = drawer {
            outcome.effects.push(Effect::NoteDrawer(id));
        }
        outcome.effects.push(Effect::WindowsReported);
        outcome
    }
}

/// The navigation steps `state`'s windows call for: a terminal pane's history is pruned, and
/// every other window's target is observed. A window in neither `win_buffers` nor `previews`
/// takes no step.
fn nav_steps(state: &Snapshot) -> Vec<NavStep> {
    let mut wins: Vec<i64> = state.win_buffers.keys().copied().collect();
    wins.extend(
        state
            .previews
            .keys()
            .copied()
            .filter(|win| !state.win_buffers.contains_key(win)),
    );
    let mut steps = Vec::new();
    for win in wins {
        let buffer = state.win_buffers.get(&win);
        // A window that became a terminal pane drops its stack, so Back cannot replace a
        // terminal's placeholder.
        if buffer.is_some_and(|buffer| buffer.terminal.is_some()) {
            steps.push(NavStep::Prune { win });
            continue;
        }
        let source = state
            .previews
            .get(&win)
            .map(|preview| preview.source_path.as_path());
        if let Some(target) = crate::nav_history::derive_target(buffer, source) {
            steps.push(NavStep::Observe { win, target });
        }
    }
    steps
}

/// The outcome of a facet event: the facet to publish and a wake when it `changed`, else
/// nothing.
fn facet_outcome(changed: bool, facet: Facet) -> FoldOutcome {
    if !changed {
        return FoldOutcome::default();
    }
    FoldOutcome {
        facet: Some(facet),
        wake: true,
        ..FoldOutcome::default()
    }
}

/// The outcome of an event that changes no state and wakes nothing: `effects` alone.
fn effects_outcome(effects: Vec<Effect>) -> FoldOutcome {
    FoldOutcome {
        effects,
        ..FoldOutcome::default()
    }
}

/// Applies one redraw UI event to `snap`. Returns `true` only for `flush`.
///
/// The `ext_cmdline` / `ext_popupmenu` / `ext_messages` protocols are folded into
/// [`Snapshot::cmdline`] / [`Snapshot::pum`] / [`Snapshot::toast`].
///
/// `closed_wins` collects the nvim WINDOW handles of every `win_close`d grid (the
/// handle is only recoverable BEFORE the `snap.windows` entry is removed), so the
/// caller can prune those panes' navigation histories.
pub(super) fn apply_redraw_event(
    snap: &mut Snapshot,
    event: RedrawEvent,
    closed_wins: &mut Vec<i64>,
) -> bool {
    match event {
        RedrawEvent::GridResize {
            grid,
            width,
            height,
        } => grid_resize(snap, grid, width, height),
        RedrawEvent::GridClear { grid } => grid_clear(snap, grid),
        RedrawEvent::GridLine {
            grid,
            row,
            col_start,
            cells,
        } => grid_line(snap, grid, row, col_start, cells),
        RedrawEvent::GridScroll {
            grid,
            top,
            bot,
            left,
            right,
            rows,
        } => grid_scroll(snap, grid, top, bot, left, right, rows),
        RedrawEvent::GridDestroy { grid } => {
            snap.grids.remove(&grid);
            snap.windows.remove(&grid);
        }
        RedrawEvent::HlAttrDefine { id, attr } => snap.highlights.define(id, attr),
        RedrawEvent::HlGroupSet { group, id } => snap.highlights.set_search_group(group, id),
        RedrawEvent::DefaultColorsSet(defaults) => default_colors_set(snap, defaults),
        RedrawEvent::ModeInfoSet(infos) => snap.mode_infos = infos,
        RedrawEvent::ModeChange { mode_idx } => snap.cursor.mode_idx = mode_idx,
        RedrawEvent::GridCursorGoto { grid, row, col } => {
            snap.cursor.grid = grid;
            snap.cursor.row = row;
            snap.cursor.col = col;
        }
        RedrawEvent::WinPos {
            grid,
            win,
            start_row,
            start_col,
            width,
            height,
        } => {
            let entry = snap.windows.entry(grid).or_insert_with(|| WinInfo {
                grid,
                ..WinInfo::default()
            });
            entry.grid = grid;
            entry.win = win;
            entry.start_row = start_row;
            entry.start_col = start_col;
            entry.width = width;
            entry.height = height;
            entry.hidden = false;
        }
        RedrawEvent::WinViewport {
            grid,
            win,
            viewport,
        } => {
            let entry = snap.windows.entry(grid).or_insert_with(|| WinInfo {
                grid,
                win,
                ..WinInfo::default()
            });
            if entry.win == 0 {
                entry.win = win;
            }
            entry.viewport = viewport;
        }
        RedrawEvent::WinHide { grid } => {
            // Sent for each window of a tabpage being left. Drop the window so `windows` holds
            // only the current tabpage's; keep the grid, which nvim re-shows without a resize.
            snap.windows.remove(&grid);
        }
        RedrawEvent::WinClose { grid } => win_close(snap, grid, closed_wins),
        RedrawEvent::CmdlineShow(cmdline) => cmdline_show(snap, cmdline),
        RedrawEvent::CmdlinePos { pos, level } => {
            if let Some(pos) = pos {
                snap.cmdline.pos = pos;
            }
            if let Some(level) = level {
                snap.cmdline.level = level;
            }
        }
        RedrawEvent::CmdlineHide => cmdline_hide(snap),
        RedrawEvent::PopupmenuShow(pum) => snap.pum = pum,
        RedrawEvent::PopupmenuSelect { selected } => snap.pum.selected = selected,
        RedrawEvent::PopupmenuHide => snap.pum = Pum::default(),
        RedrawEvent::MsgShow {
            kind,
            chunks,
            replace_last,
            append,
            id,
        } => msg_show(snap, kind, chunks, replace_last, append, id),
        RedrawEvent::MsgClear => snap.clear_toast(),
        RedrawEvent::MsgHistoryShow(entries) => msg_history_show(snap, entries),
        RedrawEvent::Flush => return true,
    }
    false
}

/// The `seq` the next publish gives the state, which a change in this batch is
/// stamped with: the state's `seq` is the last published one.
fn next_seq(snap: &Snapshot) -> u64 {
    snap.seq.wrapping_add(1)
}

fn grid_resize(snap: &mut Snapshot, grid: u64, width: usize, height: usize) {
    let version = next_seq(snap);
    let frame = snap.frame_mut(grid);
    frame.grid.resize(width, height);
    frame.touch(0..height, version);
}

fn grid_clear(snap: &mut Snapshot, grid: u64) {
    let version = next_seq(snap);
    // Drop quietly for an unknown grid (avoid materializing a phantom grid).
    if let Some(g) = snap.grids.get_mut(&grid).map(Arc::make_mut) {
        g.grid.clear();
        g.touch(0..g.grid.rows, version);
    }
}

fn grid_scroll(
    snap: &mut Snapshot,
    grid: u64,
    top: usize,
    bot: usize,
    left: usize,
    right: usize,
    rows: i64,
) {
    // A zero scroll changes nothing, so it must not copy a published frame or stamp a row.
    if rows == 0 {
        return;
    }
    let version = next_seq(snap);
    // Drop quietly for an unknown grid (avoid materializing a phantom grid).
    let Some(g) = snap.grids.get_mut(&grid).map(Arc::make_mut) else {
        return;
    };
    g.grid.scroll(top, bot, left, right, rows);
    // The whole region, the rows Neovim repaints after the scroll included.
    g.touch(top..bot, version);
}

fn grid_line(
    snap: &mut Snapshot,
    grid: u64,
    row: usize,
    col_start: usize,
    cells: Vec<GridLineCell>,
) {
    let version = next_seq(snap);
    // Drop quietly for an unknown grid (avoid materializing a phantom grid).
    let Some(g) = snap.grids.get_mut(&grid).map(Arc::make_mut) else {
        return;
    };

    let mut col = col_start;
    // Highlight id carries forward when a cell tuple omits it.
    let mut current_hl: u64 = 0;

    for cell in cells {
        if let Some(hl) = cell.hl_id {
            current_hl = hl;
        }
        // nvim already emits a wide glyph's trailing half as an empty cell; synthesizing another
        // would shift the following cells right.
        for _ in 0..cell.repeat {
            g.grid.set_cell(
                row,
                col,
                Cell {
                    text: cell.text.clone(),
                    hl_id: current_hl,
                },
            );
            col += 1;
        }
    }
    g.touch(row..row + 1, version);
}

fn default_colors_set(snap: &mut Snapshot, defaults: DefaultColors) {
    snap.highlights.set_defaults(defaults);
    // Neovim leaves the repaint after new default colors to the UI, so every row changed.
    let version = next_seq(snap);
    for frame in snap.grids.values_mut().map(Arc::make_mut) {
        frame.touch(0..frame.grid.rows, version);
    }
}

fn win_close(snap: &mut Snapshot, grid: u64, closed_wins: &mut Vec<i64>) {
    // Also remove the grid, so this and `grid_destroy` agree in either order.
    // See notes/crates/wolf-core/src/redraw/fold.rs.md#orphaned-nav-history
    if let Some(win) = snap.windows.get(&grid).map(|w| w.win) {
        if win != 0 {
            closed_wins.push(win);
        }
    }
    snap.windows.remove(&grid);
    snap.grids.remove(&grid);
}

/// Splits parsed `(text, attr_id)` chunks into visual lines, breaking each
/// chunk's text on `"\n"` (a message may embed newlines, e.g. multi-line
/// `nvim_echo`). Returns one `Vec<ToastChunk>` per line. An empty chunk list
/// yields no lines.
fn split_content_into_lines(chunks: Vec<(String, u64)>) -> Vec<Vec<ToastChunk>> {
    if chunks.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<Vec<ToastChunk>> = vec![Vec::new()];
    for (text, attr_id) in chunks {
        for (i, seg) in text.split('\n').enumerate() {
            if i > 0 {
                lines.push(Vec::new());
            }
            if !seg.is_empty() {
                if let Some(last) = lines.last_mut() {
                    last.push(ToastChunk {
                        text: seg.to_string(),
                        attr_id,
                    });
                }
            }
        }
    }
    lines
}

/// Appends `lines` to the LAST message in `messages`, fusing the first appended
/// line onto the message's last line (`:echon` semantics). Returns `false` when
/// there is no message to append to (the caller then pushes a fresh message).
fn append_lines_to_last(messages: &mut [Message], lines: Vec<Vec<ToastChunk>>) -> bool {
    let Some(last) = messages.last_mut() else {
        return false;
    };
    let mut it = lines.into_iter();
    if let Some(first) = it.next() {
        if let Some(last_line) = last.lines.last_mut() {
            last_line.extend(first);
        } else {
            last.lines.push(first);
        }
    }
    for line in it {
        last.lines.push(line);
    }
    true
}

fn cmdline_show(snap: &mut Snapshot, cmdline: Cmdline) {
    snap.cmdline = cmdline;

    // A prompt-style cmdline matching the stashed options line is the confirm re-prompting.
    // See notes/crates/wolf-core/src/redraw/fold.rs.md#confirm-dialog-stash
    if let Some(pending) = snap.pending_confirm.take() {
        let is_reprompt = snap.cmdline.firstc.is_empty()
            && !snap.cmdline.prompt.is_empty()
            && snap.cmdline.prompt == pending.prompt;
        if is_reprompt {
            snap.toast.messages = pending.messages;
            snap.toast.visible = true;
        }
        // else: `pending` drops here — stash discarded, toast stays cleared.
    }
}

fn cmdline_hide(snap: &mut Snapshot) {
    // Any nesting level clears the one surface. A confirm toast is stashed, not cleared.
    // See notes/crates/wolf-core/src/redraw/fold.rs.md#confirm-dialog-stash
    let prompt = snap.cmdline.prompt.clone();
    snap.cmdline = Cmdline::default();
    if snap.toast.is_prompt() {
        let messages = std::mem::take(&mut snap.toast.messages);
        snap.toast.visible = false;
        snap.pending_confirm = Some(PendingConfirm { messages, prompt });
    }
}

fn msg_show(
    snap: &mut Snapshot,
    kind: String,
    chunks: Vec<(String, u64)>,
    replace_last: bool,
    append: bool,
    id: i64,
) {
    // A new message supersedes a stashed confirm, which a later `cmdline_show` must not
    // resurrect underneath it.
    snap.pending_confirm = None;

    // 1. `search_count` (`[1/3]`) is suppressed entirely.
    if kind == "search_count" {
        return;
    }

    let text_empty = chunks.iter().all(|(t, _)| t.is_empty());

    // 2. an `empty` message with no content clears the toast.
    if kind == "empty" && text_empty {
        snap.clear_toast();
        return;
    }

    let lines = split_content_into_lines(chunks);

    // 3/4. append onto the current message (`:echon`).
    if append && append_lines_to_last(&mut snap.toast.messages, lines.clone()) {
        snap.toast.visible = true;
        return;
    }

    // 5. replace the last message in place.
    if replace_last {
        if let Some(last) = snap.toast.messages.last_mut() {
            *last = Message { kind, id, lines };
            snap.toast.visible = true;
            return;
        }
    }

    // 6. replace an existing message sharing this (non-zero) id.
    if id != 0 {
        if let Some(existing) = snap.toast.messages.iter_mut().find(|m| m.id == id) {
            *existing = Message { kind, id, lines };
            snap.toast.visible = true;
            return;
        }
    }

    // 7. push a fresh message.
    snap.toast.messages.push(Message { kind, id, lines });
    snap.toast.visible = true;
}

fn msg_history_show(snap: &mut Snapshot, entries: Option<Vec<HistoryEntry>>) {
    // A history render supersedes a stashed confirm, which a later `cmdline_show` must not
    // resurrect underneath it.
    snap.pending_confirm = None;
    let Some(entries) = entries else {
        return;
    };

    let mut messages: Vec<Message> = Vec::with_capacity(entries.len());
    for entry in entries {
        let lines = split_content_into_lines(entry.chunks);
        if entry.append && append_lines_to_last(&mut messages, lines.clone()) {
            continue;
        }
        messages.push(Message {
            kind: entry.kind,
            id: 0,
            lines,
        });
    }

    snap.toast.messages = messages;
    snap.toast.visible = true;
}

#[cfg(test)]
mod tests {
    //! Direct unit tests for the `msg_show` fold's less-observable branches
    //! (steps 4–6 of the fold in [`msg_show`]): `append`, `replace_last`, and
    //! id-match replacement. These cannot be uniquely triggered by real-nvim
    //! keystrokes (a single keystroke that produces a same-frame `replace_last`
    //! / `append` / id-match is not drivable headlessly), so they are exercised
    //! deterministically by feeding synthetic `msg_show`-shaped params through
    //! [`redraw_events`] and the fold. The real-nvim `tests/messages.rs` covers the observable
    //! push + clear-on-input paths.

    use rmpv::Value;

    use super::*;
    use crate::redraw::decode::redraw_events;

    /// A message id used to pin id-match replacement (a named constant per the
    /// `mnd` lint's "no magic number >= 5" rule).
    const ID_TARGET: i64 = 42;
    /// A second, distinct message id that must be left untouched by an id-match
    /// replacement of [`ID_TARGET`].
    const ID_OTHER: i64 = 7;

    /// Decodes one `name` tuple of `params` as a `redraw` notification carries it, and applies
    /// the event to `snap`.
    fn apply_wire(snap: &mut Snapshot, name: &str, params: Vec<Value>) {
        let batch = vec![Value::Array(vec![Value::from(name), Value::Array(params)])];
        for event in redraw_events(batch) {
            apply_redraw_event(snap, event, &mut Vec::new());
        }
    }

    /// Applies a `msg_show` of `params` to `snap`, through decoding.
    fn msg_show(snap: &mut Snapshot, params: Vec<Value>) {
        apply_wire(snap, "msg_show", params);
    }

    /// Applies a `cmdline_show` of `params` to `snap`, through decoding.
    fn cmdline_show(snap: &mut Snapshot, params: &[Value]) {
        apply_wire(snap, "cmdline_show", params.to_vec());
    }

    /// Applies a `cmdline_hide` to `snap`, through decoding.
    fn cmdline_hide(snap: &mut Snapshot) {
        apply_wire(
            snap,
            "cmdline_hide",
            vec![Value::from(1u64), Value::from(false)],
        );
    }

    /// Builds a `msg_show` `content` value: one styled chunk `[attr_id, text,
    /// hl_id]` (the exact tuple order the decoder parses).
    fn content_one(text: &str) -> Value {
        Value::Array(vec![Value::Array(vec![
            Value::from(0u64),
            Value::from(text),
            Value::from(0u64),
        ])])
    }

    /// Builds `msg_show` params in nvim's exact tuple order:
    /// `[kind, content, replace_last, history, append, id, trigger]`.
    fn msg_show_params(
        kind: &str,
        text: &str,
        replace_last: bool,
        append: bool,
        id: i64,
    ) -> Vec<Value> {
        vec![
            Value::from(kind),
            content_one(text),
            Value::from(replace_last),
            Value::from(false), // history (ignored by the fold)
            Value::from(append),
            Value::from(id),
            Value::from(false), // trigger (unused)
        ]
    }

    /// Builds prompt-style `cmdline_show` params (empty content, empty `firstc`,
    /// the given `prompt`) — the shape a confirm()/input() prompt cmdline arrives
    /// in. Tuple order: `[content, pos, firstc, prompt, indent, level]`.
    fn cmdline_show_params(prompt: &str) -> Vec<Value> {
        vec![
            Value::Array(vec![]), // content: no chunks
            Value::from(0u64),    // pos
            Value::from(""),      // firstc: empty => prompt-style
            Value::from(prompt),  // prompt
            Value::from(0u64),    // indent
            Value::from(1u64),    // level
        ]
    }

    /// Flattens a message's lines into one newline-joined string of its chunk
    /// texts, for content assertions.
    fn message_text(msg: &Message) -> String {
        msg.lines
            .iter()
            .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Fold step 4: `append == true` fuses the new content onto the LAST line of
    /// the last message rather than starting a new message (`:echon` semantics).
    #[test]
    fn msg_show_append_fuses_onto_last_line() {
        let mut snap = Snapshot::default();
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "hello", false, false, 0),
        );
        msg_show(
            &mut snap,
            msg_show_params("echomsg", " world", false, true, 0),
        );

        assert_eq!(
            snap.toast.messages.len(),
            1,
            "append must fuse onto the existing message, not start a new one"
        );
        let msg = &snap.toast.messages[0];
        assert_eq!(
            msg.lines.len(),
            1,
            "the appended chunk fuses onto the last line (no new line)"
        );
        assert_eq!(message_text(msg), "hello world");
        assert!(snap.toast.visible, "an append keeps the toast visible");
    }

    /// Fold step 5: `replace_last == true` replaces the last message in place —
    /// the message count is unchanged and the content is the new text.
    #[test]
    fn msg_show_replace_last_updates_in_place() {
        let mut snap = Snapshot::default();
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "first", false, false, 0),
        );
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "second", true, false, 0),
        );

        assert_eq!(
            snap.toast.messages.len(),
            1,
            "replace_last must replace in place, not append"
        );
        assert_eq!(message_text(&snap.toast.messages[0]), "second");
        assert!(snap.toast.visible, "a replace keeps the toast visible");
    }

    /// Fold step 6: a new message whose integer `id` matches a visible message
    /// replaces THAT message (and leaves the others untouched).
    #[test]
    fn msg_show_matching_id_replaces_that_message() {
        let mut snap = Snapshot::default();
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "orig", false, false, ID_TARGET),
        );
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "other", false, false, ID_OTHER),
        );
        // A fresh message re-using ID_TARGET replaces the first message in place.
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "updated", false, false, ID_TARGET),
        );

        assert_eq!(
            snap.toast.messages.len(),
            2,
            "an id-match must replace the matching message, not append"
        );
        let text_for = |id: i64| {
            snap.toast
                .messages
                .iter()
                .find(|m| m.id == id)
                .map(message_text)
        };
        assert_eq!(
            text_for(ID_TARGET).as_deref(),
            Some("updated"),
            "the message sharing the id is replaced"
        );
        assert_eq!(
            text_for(ID_OTHER).as_deref(),
            Some("other"),
            "the non-matching message is left untouched"
        );
        assert!(snap.toast.visible, "an id-match keeps the toast visible");
    }

    /// `cmdline_hide` clears a lingering confirm PROMPT toast. A `confirm()`
    /// dialog's prompt arrives as a `msg_show` kind `"confirm"` (into `toast`),
    /// while its options line rides `cmdline`; when the dialog resolves Neovim
    /// emits ONLY `cmdline_hide` (never `msg_clear`), so the fold must clear the
    /// prompt toast here or it lingers forever.
    #[test]
    fn cmdline_hide_clears_a_confirm_prompt_toast() {
        let mut snap = Snapshot::default();
        msg_show(
            &mut snap,
            msg_show_params("confirm", "Choose", false, false, 0),
        );
        assert!(
            snap.toast.is_prompt(),
            "a `confirm` kind message is a prompt toast"
        );
        assert!(snap.toast.visible, "the prompt toast should be visible");

        cmdline_hide(&mut snap);

        assert!(
            !snap.toast.visible,
            "cmdline_hide must clear the resolved confirm prompt toast"
        );
        assert!(
            !snap.toast.is_prompt(),
            "no lingering confirm prompt should remain after the hide"
        );
        assert!(
            snap.toast.messages.is_empty(),
            "the cleared prompt toast should hold no messages"
        );
    }

    /// `cmdline_hide` leaves a NON-prompt toast intact — the load-bearing guard
    /// against over-clearing. An `echomsg` toast (kind not `"confirm"`) must
    /// survive an unrelated `cmdline_hide` unchanged.
    #[test]
    fn cmdline_hide_leaves_a_non_prompt_toast_intact() {
        let mut snap = Snapshot::default();
        msg_show(
            &mut snap,
            msg_show_params("echomsg", "hello", false, false, 0),
        );
        assert!(snap.toast.visible, "the echomsg toast should be visible");
        let before_len = snap.toast.messages.len();

        cmdline_hide(&mut snap);

        assert!(
            snap.toast.visible,
            "a non-prompt toast must survive an unrelated cmdline_hide"
        );
        assert_eq!(
            snap.toast.messages.len(),
            before_len,
            "the surviving toast's message count is unchanged"
        );
        assert_eq!(
            message_text(&snap.toast.messages[0]),
            "hello",
            "the surviving toast's content is unchanged"
        );
    }

    /// Stash-then-restore: a confirm prompt hidden on `cmdline_hide` (stashed
    /// into `pending_confirm`) is RESTORED when the dialog re-prompts with the
    /// SAME options-line prompt (the invalid-key path — Neovim re-prompts in a
    /// later flush after a non-answering key).
    #[test]
    fn cmdline_show_matching_reprompt_restores_stashed_confirm() {
        const OPTIONS_PROMPT: &str = "[y]es, (n)o: ";

        let mut snap = Snapshot::default();
        // The options line arrives as a prompt-style cmdline; the prompt text as
        // a `confirm` toast.
        cmdline_show(&mut snap, &cmdline_show_params(OPTIONS_PROMPT));
        msg_show(
            &mut snap,
            msg_show_params("confirm", "Choose", false, false, 0),
        );

        // The dialog "resolves" (from the fold's view) on cmdline_hide: the toast
        // is hidden and its messages are stashed pending a possible re-prompt.
        cmdline_hide(&mut snap);
        assert!(
            !snap.toast.visible,
            "cmdline_hide hides the confirm toast immediately"
        );
        assert!(
            snap.pending_confirm.is_some(),
            "the hidden confirm messages are stashed pending a re-prompt"
        );

        // The SAME options prompt re-appears (invalid key => nvim re-prompts).
        cmdline_show(&mut snap, &cmdline_show_params(OPTIONS_PROMPT));

        assert!(
            snap.toast.visible,
            "a matching re-prompt restores the stashed confirm toast"
        );
        assert!(
            snap.toast.is_prompt(),
            "the restored toast is again a confirm prompt"
        );
        assert!(
            snap.pending_confirm.is_none(),
            "a consumed stash is cleared after restore"
        );
        assert_eq!(
            message_text(&snap.toast.messages[0]),
            "Choose",
            "the restored toast carries the original prompt text"
        );
    }

    /// Staleness guard: a stashed confirm is DROPPED (not restored) when the next
    /// prompt-style `cmdline_show` carries a DIFFERENT prompt — e.g. the confirm
    /// resolved and an unrelated `input("Name: ")` prompt followed.
    #[test]
    fn cmdline_show_nonmatching_prompt_drops_stashed_confirm() {
        let mut snap = Snapshot::default();
        cmdline_show(&mut snap, &cmdline_show_params("[y]es, (n)o: "));
        msg_show(
            &mut snap,
            msg_show_params("confirm", "Choose", false, false, 0),
        );
        cmdline_hide(&mut snap);
        assert!(
            snap.pending_confirm.is_some(),
            "the confirm messages are stashed on hide"
        );

        // A DIFFERENT prompt appears: the stash is stale and must be discarded.
        cmdline_show(&mut snap, &cmdline_show_params("Name: "));

        assert!(
            !snap.toast.visible,
            "a non-matching prompt must not restore the stale confirm toast"
        );
        assert!(
            !snap.toast.is_prompt(),
            "no confirm prompt should remain after a non-matching cmdline_show"
        );
        assert!(
            snap.pending_confirm.is_none(),
            "the stale stash is dropped on a non-matching prompt"
        );
        assert!(
            snap.toast.messages.is_empty(),
            "the dropped confirm leaves no toast messages"
        );
    }
}
