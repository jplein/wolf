//! Effects: carries out a [`FoldOutcome`] once the fold returned it.
//!
//! The publish comes first, under one snapshot write lock; then every other effect in the
//! outcome's order, each taking its own lock only after the snapshot lock dropped; then the
//! wake. The snapshot lock is held across no effect, so no session, drawer or navigation lock
//! ever nests in it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::files::SearchRegistry;
use crate::highlight_cache::HighlightCache;
use crate::open_channel::WaitRegistry;
use crate::preview::PreviewRenderer;
use crate::recency::{RecencyWrite, RecencyWriter};
use crate::redraw::fold::{Effect, Facet, FoldOutcome, NavStep, RedrawFold};
use crate::render::{
    InPlaceFrame, InPlaceInfo, MarkdownCursor, Pager, PreviewInfo, ScrollRows, SearchMatches,
    SharedSnapshot, Snapshot, TabFiles, ThemeColors, ToastDismissal, WinBuffer,
};
use crate::session::protocol::{EditorRecord, RecordedEvent};
use crate::shared::{CommandQueue, EndRequest, IntentQueue, NavHistoryCell, TrackedCwd, WakeFn};
use crate::terminal::TerminalRegistry;

/// Publishes what `outcome` names from `fold`'s state into `shared`.
///
/// Takes no lock when the outcome names neither a flush nor a facet. Otherwise it takes one
/// write guard, so `generation` advances once. For a flush, the redraw-borne fields are cloned
/// before the lock, and under it a toast dismissal recorded since the batch began is applied to
/// the fold first: it came from input that followed the batch's events, so it applies after
/// them. Then the named facet's fields are copied.
pub async fn publish(shared: &SharedSnapshot, fold: &mut RedrawFold, outcome: &FoldOutcome) {
    publish_recorded(shared, fold, outcome, None).await;
}

/// [`publish`], which also hands `record` to the session server's tap: under the write guard
/// with the dismissal the publish took, or at once when nothing publishes.
async fn publish_recorded(
    shared: &SharedSnapshot,
    fold: &mut RedrawFold,
    outcome: &FoldOutcome,
    record: Option<PendingRecord>,
) {
    // Cloned before the lock is taken, so the lock is held only for the swap.
    let Some(fields) = PublishFields::of(fold.state(), outcome) else {
        tap_record(shared, record, None);
        return;
    };
    let mut snap = shared.write_async().await;
    // Under the guard, so no dismissal lands between this and the swap.
    let dismissal = if outcome.flushed {
        shared.take_toast_dismissal()
    } else {
        None
    };
    fields.write(&mut snap, fold, dismissal);
    tap_record(shared, record, dismissal);
}

/// Hands `record`, with `dismissal_at_publish`, to the tap while a client is attached.
fn tap_record(
    shared: &SharedSnapshot,
    record: Option<PendingRecord>,
    dismissal_at_publish: Option<ToastDismissal>,
) {
    let (Some(record), Some(tap)) = (record, shared.attached_tap()) else {
        return;
    };
    tap.record(EditorRecord {
        event: record.event,
        reset_before: record.reset_before,
        dismissal_before: record.dismissal_before,
        dismissal_at_publish,
    });
}

/// What the redraw handler records of one notification while a session client is attached: the
/// notification and what its catch-up took.
pub(crate) struct PendingRecord {
    /// The notification.
    pub(crate) event: RecordedEvent,
    /// Whether the catch-up reset the fold.
    pub(crate) reset_before: bool,
    /// The toast dismissal the catch-up applied.
    pub(crate) dismissal_before: Option<ToastDismissal>,
}

/// What one outcome publishes, cloned from the fold's state: the redraw-borne fields for a
/// flush, and the named facet's.
pub(crate) struct PublishFields {
    /// The redraw-borne fields, for a flush.
    redraw: Option<RedrawFields>,
    /// The named facet's fields.
    facet: Option<FacetFields>,
}

impl PublishFields {
    /// What `outcome` publishes from `state`, or `None` when it names neither a flush nor a
    /// facet.
    pub(crate) fn of(state: &Snapshot, outcome: &FoldOutcome) -> Option<Self> {
        if !outcome.flushed && outcome.facet.is_none() {
            return None;
        }
        Some(Self {
            redraw: outcome.flushed.then(|| RedrawFields::of(state)),
            facet: outcome.facet.map(|facet| FacetFields::of(state, facet)),
        })
    }

    /// Writes the fields into `snap`, applying `dismissal` to `fold` first for a flush, whose
    /// toast and cursor are then read from the fold.
    pub(crate) fn write(
        self,
        snap: &mut Snapshot,
        fold: &mut RedrawFold,
        dismissal: Option<ToastDismissal>,
    ) {
        if let Some(redraw) = self.redraw {
            fold.apply_toast_dismissal(dismissal);
            redraw.write(snap, fold.state());
        }
        if let Some(facet) = self.facet {
            facet.write(snap);
        }
    }
}

/// Brings `fold` up to date with what changed the published snapshot from outside it: a respawn
/// reset, then a toast dismissal it has yet to apply. The handler calls it before every event.
/// Returns whether it reset the fold and the dismissal it applied.
pub(crate) fn catch_up(
    shared: &SharedSnapshot,
    fold: &mut RedrawFold,
) -> (bool, Option<ToastDismissal>) {
    let reset = shared.take_fold_reset();
    if reset {
        fold.reset();
    }
    let dismissal = shared.take_toast_dismissal();
    fold.apply_toast_dismissal(dismissal);
    (reset, dismissal)
}

/// The redraw-borne fields of a [`Snapshot`], but the toast and the cursor, which are read under
/// the lock, after a dismissal applies.
struct RedrawFields {
    grids: HashMap<u64, Arc<crate::render::GridFrame>>,
    windows: HashMap<u64, crate::render::WinInfo>,
    highlights: crate::render::HighlightTable,
    mode_infos: Vec<crate::render::ModeInfo>,
    cmdline: crate::render::Cmdline,
    pum: crate::render::Pum,
    in_place_frames: HashMap<i64, InPlaceFrame>,
}

impl RedrawFields {
    /// Clones `state`'s redraw-borne fields.
    fn of(state: &Snapshot) -> Self {
        Self {
            grids: state.grids.clone(),
            windows: state.windows.clone(),
            highlights: state.highlights.clone(),
            mode_infos: state.mode_infos.clone(),
            cmdline: state.cmdline.clone(),
            pum: state.pum.clone(),
            in_place_frames: state.in_place_frames.clone(),
        }
    }

    /// Writes the fields into `snap`, with `state`'s cursor, toast and `seq`.
    fn write(self, snap: &mut Snapshot, state: &Snapshot) {
        snap.grids = self.grids;
        snap.windows = self.windows;
        snap.highlights = self.highlights;
        snap.cursor = state.cursor;
        snap.mode_infos = self.mode_infos;
        snap.cmdline = self.cmdline;
        snap.pum = self.pum;
        snap.publish_frames(self.in_place_frames);
        snap.toast = state.toast.clone();
        snap.seq = state.seq;
    }
}

/// One facet's fields, cloned from the fold's state.
enum FacetFields {
    /// [`Facet::CurrentFile`].
    CurrentFile {
        file: Option<PathBuf>,
        filetype: String,
        is_preview: bool,
        is_full_width: bool,
    },
    /// [`Facet::Windows`].
    Windows {
        buffers: HashMap<i64, PathBuf>,
        win_buffers: HashMap<i64, WinBuffer>,
        full_width: HashMap<i64, bool>,
        previews: HashMap<i64, PreviewInfo>,
        in_place: HashMap<i64, InPlaceInfo>,
        pagers: HashMap<i64, Pager>,
    },
    /// [`Facet::ActiveWin`].
    ActiveWin(Option<i64>),
    /// [`Facet::TabCwd`].
    TabCwd(Option<PathBuf>),
    /// [`Facet::OpenFiles`].
    OpenFiles(Option<TabFiles>),
    /// [`Facet::Theme`].
    Theme(ThemeColors),
    /// [`Facet::MarkdownTicks`].
    MarkdownTicks(HashMap<i64, u64>),
    /// [`Facet::MarkdownCursors`].
    MarkdownCursors {
        markdown_cursors: HashMap<i64, MarkdownCursor>,
        in_place: HashMap<i64, InPlaceInfo>,
    },
    /// [`Facet::ScrollRows`].
    ScrollRows(HashMap<i64, ScrollRows>),
    /// [`Facet::SearchMatches`].
    SearchMatches(HashMap<i64, SearchMatches>),
    /// [`Facet::Pagers`].
    Pagers(HashMap<i64, Pager>),
}

impl FacetFields {
    /// Clones `facet`'s fields from `state`.
    fn of(state: &Snapshot, facet: Facet) -> Self {
        match facet {
            Facet::CurrentFile => Self::CurrentFile {
                file: state.current_file.clone(),
                filetype: state.current_filetype.clone(),
                is_preview: state.current_is_preview,
                is_full_width: state.current_is_full_width,
            },
            Facet::Windows => Self::Windows {
                buffers: state.buffers.clone(),
                win_buffers: state.win_buffers.clone(),
                full_width: state.full_width.clone(),
                previews: state.previews.clone(),
                in_place: state.in_place.clone(),
                pagers: state.pagers.clone(),
            },
            Facet::ActiveWin => Self::ActiveWin(state.active_win),
            Facet::TabCwd => Self::TabCwd(state.tab_cwd.clone()),
            Facet::OpenFiles => Self::OpenFiles(state.open_files.clone()),
            Facet::Theme => Self::Theme(state.theme),
            Facet::MarkdownTicks => Self::MarkdownTicks(state.markdown_ticks.clone()),
            Facet::MarkdownCursors => Self::MarkdownCursors {
                markdown_cursors: state.markdown_cursors.clone(),
                in_place: state.in_place.clone(),
            },
            Facet::ScrollRows => Self::ScrollRows(state.scroll_rows.clone()),
            Facet::SearchMatches => Self::SearchMatches(state.search_matches.clone()),
            Facet::Pagers => Self::Pagers(state.pagers.clone()),
        }
    }

    /// Writes the fields into `snap`.
    fn write(self, snap: &mut Snapshot) {
        match self {
            Self::CurrentFile {
                file,
                filetype,
                is_preview,
                is_full_width,
            } => {
                snap.current_file = file;
                snap.current_filetype = filetype;
                snap.current_is_preview = is_preview;
                snap.current_is_full_width = is_full_width;
            }
            Self::Windows {
                buffers,
                win_buffers,
                full_width,
                previews,
                in_place,
                pagers,
            } => {
                snap.buffers = buffers;
                snap.win_buffers = win_buffers;
                snap.full_width = full_width;
                snap.previews = previews;
                snap.in_place = in_place;
                snap.pagers = pagers;
                snap.drop_stale_frames();
                // A body goes with its last page, rather than at the renderer's next publish.
                let shown = snap.page_sources();
                snap.preview_bodies.retain(|bufnr, _| shown.contains(bufnr));
                snap.scratch_writes.retain(|bufnr, _| shown.contains(bufnr));
            }
            Self::ActiveWin(win) => snap.active_win = win,
            Self::TabCwd(cwd) => snap.tab_cwd = cwd,
            Self::OpenFiles(files) => snap.open_files = files,
            Self::Theme(theme) => snap.theme = theme,
            Self::MarkdownTicks(ticks) => snap.markdown_ticks = ticks,
            Self::MarkdownCursors {
                markdown_cursors,
                in_place,
            } => {
                snap.markdown_cursors = markdown_cursors;
                snap.in_place = in_place;
            }
            Self::ScrollRows(rows) => snap.scroll_rows = rows,
            Self::SearchMatches(matches) => snap.search_matches = matches,
            Self::Pagers(pagers) => snap.pagers = pagers,
        }
    }
}

/// Everything outside the fold that a [`FoldOutcome`] reaches: the published snapshot, the
/// sibling cells and queues, the registries and the wake.
#[derive(Clone)]
pub(crate) struct Effects {
    /// The published snapshot.
    pub(crate) snapshot: SharedSnapshot,
    /// The layout intents a front-end or the pane model drains, and the reports counted for
    /// their stamps.
    pub(crate) intents: IntentQueue,
    /// The commands a front-end drains.
    pub(crate) commands: CommandQueue,
    /// The session end a session server's Neovim asked for.
    pub(crate) end_request: EndRequest,
    /// Neovim's working directory.
    pub(crate) cwd: TrackedCwd,
    /// The recency writer, which records each directory the user changes into.
    pub(crate) recency: RecencyWriter,
    /// Every pane's navigation history.
    pub(crate) nav_history: NavHistoryCell,
    /// The live file-search sessions, rescanned on a filesystem change.
    pub(crate) search_registry: Arc<SearchRegistry>,
    /// The terminal sessions, which take the editor's colours and the drawer's session.
    pub(crate) terminals: Arc<TerminalRegistry>,
    /// The `wolf --wait` commands waiting on buffers.
    pub(crate) waits: WaitRegistry,
    /// The front-end wake.
    pub(crate) wake: WakeFn,
    /// The preview's code-block highlights, which a colour change drops.
    pub(crate) highlight_cache: HighlightCache,
    /// The preview's body renderer, asked to render after a change that may make a source due.
    pub(crate) previews: PreviewRenderer,
}

impl Effects {
    /// Carries out `outcome`: the [`publish`], handing `record` to the session server's tap, then
    /// for a windows report the renderer's [`PreviewRenderer::windows_reported`], then each effect
    /// in order, then the wake, and asks the preview renderer to render after a change to the
    /// previews, a source's tick or the colours.
    pub(crate) async fn perform(
        &self,
        fold: &mut RedrawFold,
        outcome: FoldOutcome,
        record: Option<PendingRecord>,
    ) {
        publish_recorded(&self.snapshot, fold, &outcome, record).await;
        if matches!(outcome.facet, Some(Facet::Windows)) {
            let state = fold.state();
            self.previews
                .windows_reported(&state.in_place, &state.previews);
        }
        let previews_may_be_due =
            matches!(outcome.facet, Some(Facet::Windows | Facet::MarkdownTicks))
                || outcome
                    .effects
                    .iter()
                    .any(|e| matches!(e, Effect::DropHighlights | Effect::DefaultColours(_)));
        for effect in outcome.effects {
            self.run(effect);
        }
        if outcome.wake {
            (self.wake)();
        }
        if previews_may_be_due {
            self.previews.request();
        }
    }

    /// Carries out one effect, with no snapshot lock held.
    fn run(&self, effect: Effect) {
        match effect {
            Effect::Nav(steps) => {
                let mut history = self.nav_history.lock();
                for step in steps {
                    match step {
                        NavStep::Observe { win, target } => history.observe(win, target),
                        NavStep::Prune { win } => history.prune(win),
                    }
                }
            }
            Effect::DefaultColours(defaults) => {
                self.terminals.set_default_colours(defaults.fg, defaults.bg);
                self.highlight_cache.set_default_colours(defaults);
            }
            Effect::ThemeColours { cursor, ansi } => {
                self.terminals.set_theme_colours(cursor, ansi);
            }
            Effect::DropHighlights => self.highlight_cache.invalidate(),
            // The toggle reads the snapshot while it holds the drawer lock.
            Effect::NoteDrawer(id) => self.terminals.note_drawer(id),
            Effect::PushIntent(intent) => self.intents.lock().push(intent),
            // After the publish, so a counted report is in the snapshot.
            Effect::WindowsReported => self.intents.lock().note_report(),
            Effect::PushCommand(command) => self.commands.lock().push_back(command),
            Effect::RequestEnd { force } => {
                let mut request = self.end_request.lock();
                *request = Some(request.unwrap_or(false) || force);
            }
            Effect::SetCwd(dir) => *self.cwd.write() = Some(dir),
            // The writer records off this handler, so a busy database holds back no notification.
            Effect::RecordDir(dir) => self.recency.send(RecencyWrite::Dir(dir)),
            Effect::FsChanged { path, force } => {
                self.search_registry.notify_fs_changed(path, force);
            }
            Effect::OpenTerminal { win } => self.terminals.open_in_window(win),
            Effect::SplitTerminal { id, orientation } => {
                self.terminals.split_session(id, orientation);
            }
            Effect::EndWaits { ids, status } => {
                for id in ids {
                    self.waits.end(id, status);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! The publish orders a toast dismissal and a respawn reset against the fold's events,
    //! which no real Neovim can order deterministically.

    use rmpv::Value;

    use super::*;
    use crate::redraw::decode::{redraw_events, Event};
    use crate::redraw::fold::apply_redraw_event;
    use crate::render::{Message, WinInfo};

    /// The options line a `confirm()` prompt shows on the command line.
    const CONFIRM_OPTIONS: &str = "[O]K, (L)oad File: ";
    /// The width of the [`fold_fixture`]'s snapshot.
    const FIXTURE_COLS: usize = 80;
    /// The height of the [`fold_fixture`]'s snapshot.
    const FIXTURE_ROWS: usize = 24;
    /// The window the dead Neovim and the fresh one both report active.
    const ACTIVE_WIN: i64 = 1000;
    /// The grid of the window the dead Neovim leaves in the published snapshot.
    const DEAD_GRID: u64 = 2;

    /// A current-thread runtime, a published snapshot and a fold over it.
    fn fold_fixture() -> (tokio::runtime::Runtime, SharedSnapshot, RedrawFold) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("current-thread runtime");
        let shared = SharedSnapshot::new(FIXTURE_COLS, FIXTURE_ROWS);
        let fold = RedrawFold::new(&shared);
        (rt, shared, fold)
    }

    /// A `redraw` UI event `name` with one argument tuple, `params`.
    fn tuple(name: &str, params: Vec<Value>) -> Value {
        Value::Array(vec![Value::from(name), Value::Array(params)])
    }

    /// A `flush`.
    fn flush() -> Value {
        tuple("flush", vec![])
    }

    /// A `redraw` notification of `batch`, decoded.
    fn redraw(batch: Vec<Value>) -> Event {
        Event::Redraw(redraw_events(batch))
    }

    /// Builds `msg_show` params of `kind` and one chunk of `text`, in nvim's tuple order
    /// `[kind, content, replace_last, history, append, id, trigger]`.
    fn msg_show_params(kind: &str, text: &str) -> Vec<Value> {
        let content = Value::Array(vec![Value::Array(vec![
            Value::from(0u64),
            Value::from(text),
            Value::from(0u64),
        ])]);
        vec![
            Value::from(kind),
            content,
            Value::from(false),
            Value::from(false),
            Value::from(false),
            Value::from(0i64),
            Value::from(false),
        ]
    }

    /// Builds prompt-style `cmdline_show` params showing `prompt`.
    fn cmdline_show_params(prompt: &str) -> Vec<Value> {
        vec![
            Value::Array(vec![]),
            Value::from(0u64),
            Value::from(""),
            Value::from(prompt),
            Value::from(0u64),
            Value::from(1u64),
        ]
    }

    /// Applies a `msg_show` of `kind` and `text` straight to `snap`, as a published toast.
    fn msg_show(snap: &mut Snapshot, kind: &str, text: &str) {
        for event in redraw_events(vec![tuple("msg_show", msg_show_params(kind, text))]) {
            apply_redraw_event(snap, event, &mut Vec::new());
        }
    }

    /// Flattens a message's lines into one newline-joined string of its chunk texts.
    fn message_text(msg: &Message) -> String {
        msg.lines
            .iter()
            .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Applies a `flush` to `fold` and publishes it into `shared`.
    fn publish_flush(rt: &tokio::runtime::Runtime, shared: &SharedSnapshot, fold: &mut RedrawFold) {
        let outcome = fold.apply(redraw(vec![flush()]));
        rt.block_on(publish(shared, fold, &outcome));
    }

    /// A clear recorded after a batch's catch-up and before its publish, while a toast shows,
    /// follows the batch's events, so it spares the `confirm` prompt they bring, as a clear after
    /// the batch does.
    #[test]
    fn a_clear_during_a_batch_spares_a_confirm_prompt_the_batch_brings() {
        let (rt, shared, mut fold) = fold_fixture();
        catch_up(&shared, &mut fold);
        fold.apply(redraw(vec![
            tuple("msg_show", msg_show_params("confirm", "W12: changed")),
            tuple("cmdline_show", cmdline_show_params(CONFIRM_OPTIONS)),
        ]));
        msg_show(&mut shared.write(), "echo", "shown");
        assert!(
            shared.dismissable_toast_showing(),
            "premise: a dismissable toast shows when the clear is made"
        );
        rt.block_on(shared.clear_dismissable_toast());
        publish_flush(&rt, &shared, &mut fold);

        let snap = shared.read();
        assert!(
            snap.toast.is_prompt(),
            "a clear during the batch must spare the batch's confirm prompt; the published \
             toast is {:?}",
            snap.toast
        );
        assert!(snap.toast.visible, "the confirm prompt must stay visible");
        assert_eq!(
            message_text(&snap.toast.messages[0]),
            "W12: changed",
            "the published prompt carries the batch's text"
        );
        assert_eq!(
            snap.cmdline.prompt, CONFIRM_OPTIONS,
            "the batch's options line publishes with its prompt"
        );
    }

    /// A clear recorded after a batch's catch-up and before its publish, while a toast shows,
    /// clears a non-prompt message the batch brings, so no later flush shows what the clear
    /// dismissed.
    #[test]
    fn a_clear_during_a_batch_clears_a_message_the_batch_brings() {
        let (rt, shared, mut fold) = fold_fixture();
        catch_up(&shared, &mut fold);
        fold.apply(redraw(vec![tuple(
            "msg_show",
            msg_show_params("echomsg", "stale"),
        )]));
        msg_show(&mut shared.write(), "echo", "shown");
        assert!(
            shared.dismissable_toast_showing(),
            "premise: a dismissable toast shows when the clear is made"
        );
        rt.block_on(shared.clear_dismissable_toast());
        publish_flush(&rt, &shared, &mut fold);

        let snap = shared.read();
        assert!(
            !snap.toast.visible,
            "a clear during the batch must hide the batch's message; the published toast is {:?}",
            snap.toast
        );
        assert!(
            snap.toast.messages.is_empty(),
            "the cleared toast must hold no messages; it holds {:?}",
            snap.toast.messages
        );
    }

    /// A clear recorded before a batch, while a toast shows, precedes the batch's events, so a
    /// message the dismissing input brings survives it.
    #[test]
    fn a_clear_before_a_batch_spares_a_message_the_batch_brings() {
        let (rt, shared, mut fold) = fold_fixture();
        msg_show(&mut shared.write(), "echo", "shown");
        assert!(
            shared.dismissable_toast_showing(),
            "premise: a dismissable toast shows when the clear is made"
        );
        rt.block_on(shared.clear_dismissable_toast());
        catch_up(&shared, &mut fold);
        let outcome = fold.apply(redraw(vec![
            tuple("msg_show", msg_show_params("echomsg", "fresh")),
            flush(),
        ]));
        rt.block_on(publish(&shared, &mut fold, &outcome));
        assert!(
            outcome.flushed,
            "the batch carries `flush`, so it publishes"
        );

        let snap = shared.read();
        assert!(
            snap.toast.visible,
            "a clear before the batch must spare the batch's message; the published toast is \
             {:?}",
            snap.toast
        );
        assert_eq!(
            snap.toast
                .messages
                .iter()
                .map(message_text)
                .collect::<Vec<_>>(),
            ["fresh"],
            "the published toast carries the batch's message"
        );
    }

    /// With a respawn reset left pending, a fresh Neovim's facet equal to the dead one's is still
    /// published: the reset reaches the fold first, so the facet is a change, and the publish's
    /// write applies the pending reset before it writes the facet.
    #[test]
    fn a_facet_equal_to_the_dead_nvims_is_published_through_a_pending_reset() {
        let (rt, shared, mut fold) = fold_fixture();
        shared.write().windows.insert(
            DEAD_GRID,
            WinInfo {
                grid: DEAD_GRID,
                win: ACTIVE_WIN,
                ..WinInfo::default()
            },
        );
        let outcome = fold.apply(Event::ActiveWin(ACTIVE_WIN));
        rt.block_on(publish(&shared, &mut fold, &outcome));
        assert_eq!(
            shared.read().active_win,
            Some(ACTIVE_WIN),
            "premise: the dead Neovim's active window is published"
        );
        {
            let _reader = shared.read();
            shared.reset_for_respawn();
        }
        assert!(
            shared.reset_is_pending(),
            "premise: a reset made under a reader must be left pending"
        );

        catch_up(&shared, &mut fold);
        let outcome = fold.apply(Event::ActiveWin(ACTIVE_WIN));
        rt.block_on(publish(&shared, &mut fold, &outcome));
        drop(shared.write());

        let snap = shared.read();
        assert!(
            snap.windows.is_empty(),
            "premise: the pending reset must have been applied; windows hold {:?}",
            snap.windows.keys().collect::<Vec<_>>()
        );
        assert_eq!(
            snap.active_win,
            Some(ACTIVE_WIN),
            "the fresh Neovim's active window must survive the pending reset and the next write"
        );
    }
}
