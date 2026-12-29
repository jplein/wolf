//! [`Replica`]: a session client's copy of its server's fold state and published snapshot, which
//! folds the editor records the server sends with the same pure fold and publishes with the same
//! code (`specs/sessions.md#editor-events`).

use std::path::PathBuf;

use crate::api::SnapshotReadGuard;
use crate::redraw::{redraw_events, Event, PublishFields, RedrawFold};
use crate::render::{reset_snapshot, SharedSnapshot, Snapshot, ToastDismissal};
use crate::session::protocol::{
    digest, Attach, EditorRecord, Published, RecordedEvent, ServerMessage,
};

/// A session client's replica of its server's fold and published snapshot.
///
/// It publishes into a [`SharedSnapshot`] of its own, which a front-end reads as it reads an
/// in-process core's. Its writes never park as a waiting writer, since a front-end may take a
/// second read guard on the thread that holds one.
pub struct Replica {
    /// The fold, as the records so far left it.
    fold: RedrawFold,
    /// The published snapshot.
    published: SharedSnapshot,
    /// The size a respawn reset starts the published snapshot over at.
    cols: usize,
    /// See [`cols`](Self::cols).
    rows: usize,
    /// Neovim's working directory, as the attach and the `Cwd` records give it.
    cwd: Option<PathBuf>,
}

impl Replica {
    /// A replica starting from `attach`.
    #[must_use]
    pub fn new(attach: Attach) -> Self {
        let published = SharedSnapshot::new(attach.cols, attach.rows);
        let mut replica = Self {
            fold: RedrawFold::from_state(Snapshot::default(), attach.cols, attach.rows),
            published,
            cols: attach.cols,
            rows: attach.rows,
            cwd: None,
        };
        replica.resync(attach);
        replica
    }

    /// Applies `message`: an editor record, a change to the published snapshot or a resync.
    /// Every other message is ignored. Returns whether a front-end is to wake.
    pub fn apply(&mut self, message: ServerMessage) -> bool {
        match message {
            ServerMessage::Editor(record) => self.record(record),
            ServerMessage::Published(change) => {
                self.published_change(change);
                true
            }
            ServerMessage::Resync(attach) => {
                self.resync(*attach);
                true
            }
            _ => false,
        }
    }

    /// The fold's state.
    #[must_use]
    pub fn fold_state(&self) -> &Snapshot {
        self.fold.state()
    }

    /// The published snapshot.
    #[must_use]
    pub fn published(&self) -> SnapshotReadGuard {
        SnapshotReadGuard::new(self.published.read_arc())
    }

    /// A handle to the published snapshot, which a resync keeps.
    pub(crate) fn shared(&self) -> SharedSnapshot {
        self.published.clone_handle()
    }

    /// Neovim's working directory, `None` before Neovim reported one.
    #[must_use]
    pub fn live_cwd(&self) -> Option<PathBuf> {
        self.cwd.clone()
    }

    /// The hash of the fold state and the published snapshot a `digest` carries
    /// (`specs/sessions.md#divergence`).
    pub(crate) fn digest(&self) -> u64 {
        digest(self.fold.state(), &self.published.read())
    }

    /// Makes the fold disagree with its server's until the next resync, a test's seam: rebuilds
    /// it from its state with `seq` one higher, which each flush advances from itself.
    pub(crate) fn diverge(&mut self) {
        let mut state = self.fold.state().clone();
        state.seq = state.seq.wrapping_add(1);
        self.fold = RedrawFold::from_state(state, self.cols, self.rows);
    }

    /// Starts over from `attach`, keeping the published snapshot's handle and its `generation`.
    fn resync(&mut self, attach: Attach) {
        self.cols = attach.cols;
        self.rows = attach.rows;
        self.cwd = attach.cwd;
        self.fold = RedrawFold::from_state(attach.fold, attach.cols, attach.rows);
        let mut snap = self.published.write_unparked();
        let generation = snap.generation;
        *snap = attach.published;
        snap.generation = generation;
    }

    /// Folds `record` as the server's handler folded it, and publishes what it publishes.
    fn record(&mut self, record: EditorRecord) -> bool {
        if record.reset_before {
            self.fold.reset();
        }
        self.fold.apply_toast_dismissal(record.dismissal_before);
        let event = match record.event {
            RecordedEvent::Redraw(args) => Event::Redraw(redraw_events(args)),
            RecordedEvent::Decoded(event) => event,
        };
        if let Event::Cwd { dir, .. } = &event {
            self.cwd = Some(dir.clone());
        }
        let outcome = self.fold.apply(event);
        if let Some(fields) = PublishFields::of(self.fold.state(), &outcome) {
            let mut snap = self.published.write_unparked();
            fields.write(&mut snap, &mut self.fold, record.dismissal_at_publish);
        }
        outcome.wake
    }

    /// Applies `change` to the published snapshot alone: the records carry what the server's
    /// fold took.
    fn published_change(&mut self, change: Published) {
        let mut snap = self.published.write_unparked();
        match change {
            Published::Dismissal(ToastDismissal::Cleared) => snap.clear_dismissable_toast(),
            Published::Dismissal(ToastDismissal::Hidden) => {
                snap.dismiss_toast();
            }
            Published::Reset => reset_snapshot(&mut snap, self.cols, self.rows),
            Published::PreviewBody {
                source_bufnr,
                body,
                kept,
            } => snap.push_body(source_bufnr, body, &kept),
            Published::UnitTable {
                source_bufnr,
                version,
            } => snap.take_unit_table(source_bufnr, version),
            Published::ScratchWritten {
                source_bufnr,
                written,
            } => {
                snap.set_scratch_written(source_bufnr, written);
            }
        }
    }
}
