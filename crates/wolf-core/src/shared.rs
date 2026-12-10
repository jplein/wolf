//! The cells and queues core shares between the redraw handler, the input pump, the
//! terminal registry and [`crate::api::WolfCore`]: siblings of the render snapshot, never
//! part of it, so changing one bumps no snapshot `seq`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use parking_lot::Mutex;

use crate::command::Command;
use crate::layout::LayoutIntent;

/// The layout intents a front-end or core's pane model drains, each stamped with the count of
/// `wolf_windows` reports applied before it, and that count.
///
/// The redraw handler's effects push the intents and count the reports, each report after its
/// publish, so a count read under this lock, before the snapshot is, never names a report the
/// snapshot lacks. The pane model closes a pane on a report applied after its stamp that lacks
/// its window (specs/pane-model.md#panes-and-their-windows).
#[derive(Debug, Default)]
pub struct IntentLog {
    queue: VecDeque<(u64, LayoutIntent)>,
    reports: u64,
}

impl IntentLog {
    /// Queues `intent`, stamped with the reports applied so far.
    pub(crate) fn push(&mut self, intent: LayoutIntent) {
        self.queue.push_back((self.reports, intent));
    }

    /// Counts one more applied `wolf_windows` report.
    pub(crate) fn note_report(&mut self) {
        self.reports += 1;
    }

    /// The `wolf_windows` reports applied.
    pub(crate) fn reports(&self) -> u64 {
        self.reports
    }

    /// Takes every queued intent, in arrival order.
    pub(crate) fn drain(&mut self) -> Vec<LayoutIntent> {
        self.queue.drain(..).map(|(_, intent)| intent).collect()
    }

    /// Takes every queued intent with its stamp, in arrival order.
    pub(crate) fn drain_stamped(&mut self) -> Vec<(u64, LayoutIntent)> {
        self.queue.drain(..).collect()
    }

    /// Whether no intent is queued.
    pub(crate) fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// Drops every queued intent and keeps the count.
    pub(crate) fn clear(&mut self) {
        self.queue.clear();
    }
}

/// The shared [`IntentLog`].
///
/// Owned by [`crate::api::WolfCore`] (drained via `drain_intents` or `sync_panes`) and cloned
/// into the [`RedrawHandler`](crate::redraw::RedrawHandler) and the terminal registry, which push
/// onto it. It is a sibling of the render snapshot (NOT part of it): intents are out-of-band
/// events, not redraw frames, so pushing one does not bump the snapshot `seq`.
pub type IntentQueue = Arc<Mutex<IntentLog>>;

/// The tickets of the `FocusWin`s core queued, and Neovim's answers, in the order the input pump
/// applies them.
///
/// Core issues a ticket to every `FocusWin` under this lock as it queues it, and the pump answers
/// the next one after each batch holding a `FocusWin`, so the Nth issued is the Nth answered. One
/// ticket at a time is watched: the pane model's focus request's, whose refusal it reads here.
#[derive(Debug, Default)]
pub(crate) struct FocusLedger {
    issued: u64,
    answered: u64,
    watched: Option<u64>,
    refused: Option<u64>,
}

impl FocusLedger {
    /// Issues the next ticket, watched when `watch`.
    pub(crate) fn issue(&mut self, watch: bool) -> u64 {
        self.issued += 1;
        if watch {
            self.watched = Some(self.issued);
        }
        self.issued
    }

    /// Answers the next ticket: whether Neovim accepted its `FocusWin`. Returns whether that was
    /// the watched ticket and Neovim refused it.
    pub(crate) fn answer(&mut self, accepted: bool) -> bool {
        self.answered += 1;
        let refused = !accepted && self.watched == Some(self.answered);
        if refused {
            self.refused = Some(self.answered);
        }
        refused
    }

    /// The watched ticket Neovim refused last, if any.
    pub(crate) fn refused(&self) -> Option<u64> {
        self.refused
    }
}

/// The shared [`FocusLedger`], held by [`crate::api::WolfCore`] and the input pump.
pub(crate) type SharedFocusLedger = Arc<Mutex<FocusLedger>>;

/// A shared, drainable queue of [`Command`]s.
///
/// Owned by [`crate::api::WolfCore`] (drained via `drain_commands`) and cloned
/// into the [`RedrawHandler`](crate::redraw::RedrawHandler), whose effects push onto it when a
/// `wolf_command` notification arrives. Like [`IntentQueue`] it is a sibling of the render
/// snapshot (NOT part of it): commands are out-of-band, user-triggered events, so
/// pushing one does not bump the snapshot `seq`.
pub type CommandQueue = Arc<Mutex<VecDeque<Command>>>;

/// A shared cell holding a session end a `wolf_end_session` notification asked for, with whether
/// it was forced, until a session server takes it with
/// [`WolfCore::take_end_request`](crate::api::WolfCore::take_end_request).
///
/// Built as [`CommandQueue`] is: the redraw handler's effects set it, and it is no part of the
/// render snapshot.
pub(crate) type EndRequest = Arc<Mutex<Option<bool>>>;

/// A shared cell holding the captive Neovim's current working directory.
///
/// Owned by [`crate::api::WolfCore`] and cloned into the
/// [`RedrawHandler`](crate::redraw::RedrawHandler), whose effects write it on each `wolf_cwd`
/// notification (the `WolfDir` `DirChanged` autocmd in `runtime/nvim/init.lua`). It is a sibling
/// of the render snapshot (NOT part of it): nvim's cwd is not render state, so updating it does
/// not bump the snapshot `seq`. The input pump reads it synchronously to scope the global MRU
/// store by nvim's live cwd when recording opened files; `None` means "not yet
/// reported".
pub type TrackedCwd = Arc<parking_lot::RwLock<Option<PathBuf>>>;

/// A shared cell holding every pane's navigation history (back/forward).
///
/// Owned by [`crate::api::WolfCore`] (read by its `history_*` queries, and moved by its input
/// pump at a queued move's turn) and cloned into the [`RedrawHandler`](crate::redraw::RedrawHandler), whose effects OBSERVE a
/// derived per-window [`NavTarget`](crate::nav_history::NavTarget) in it after every
/// `wolf_windows` that changes the windows and PRUNE a closed window's stack on `win_close`.
/// Like [`IntentQueue`] / [`TrackedCwd`] it is a sibling of the render snapshot (NOT
/// part of it): history is out-of-band app state, moved around the pump's RPCs, so it must not
/// ride on the `Clone`-per-frame
/// [`Snapshot`](crate::render::Snapshot). Updating it does not bump the snapshot `seq`.
///
/// LOCK ORDER: the redraw handler's effects take this mutex alone, after the snapshot write lock
/// drops, as `WolfCore`'s history reads and the pump's moves do, so it is never held with the
/// snapshot lock. No side holds it across an RPC.
///
/// A restart clones the SAME handler but empties this history first, because a
/// fresh nvim numbers its windows from 1000 again: a kept stack would become the
/// history of the fresh window that reuses its handle.
pub type NavHistoryCell = Arc<Mutex<crate::nav_history::NavHistory>>;

/// The front-end wake callback, invoked after each redraw `flush` and after each out-of-band
/// change a front-end reads, always with no lock held.
///
/// Runs on whichever thread made the change: a tokio worker, a terminal session's reader,
/// or the caller's own inside a `WolfCore` call. Hence `Send + Sync`, and the front-end
/// defers its pass onto its UI thread rather than running it inline.
pub type WakeFn = Arc<dyn Fn() + Send + Sync>;
