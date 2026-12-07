//! The recency writer: the queue on which a core's redraw handler and input pump hand their
//! recency records to the runtime's blocking pool, so a busy `wolf.sqlite` stalls neither.

use std::path::PathBuf;

use tokio::runtime::Handle;
use tokio::sync::mpsc::{self, UnboundedSender};

use crate::mru::MruStore;
use crate::recent_dirs::RecentDirs;

/// One record a core's redraw handler or input pump hands to its [`RecencyWriter`].
pub(crate) enum RecencyWrite {
    /// A directory Neovim changed into, for [`RecentDirs::record`].
    Dir(PathBuf),
    /// A file opened under a project directory, for [`MruStore::record`].
    File {
        /// The directory the open is recorded under.
        directory: PathBuf,
        /// The opened file.
        file: PathBuf,
    },
}

/// A core's recency writer. Clones share its queue.
#[derive(Clone)]
pub(crate) struct RecencyWriter {
    tx: UnboundedSender<RecencyWrite>,
    mru: MruStore,
    recent_dirs: RecentDirs,
}

impl RecencyWriter {
    /// A writer recording into `mru` and `recent_dirs`, whose drain it spawns on `runtime`. The
    /// drain makes the records one at a time, in the order they were sent, and runs until the
    /// runtime shuts down, which drops any record still queued.
    pub(crate) fn spawn(runtime: &Handle, mru: MruStore, recent_dirs: RecentDirs) -> RecencyWriter {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let writer = RecencyWriter {
            tx,
            mru,
            recent_dirs,
        };
        let drain = writer.clone();
        runtime.spawn(async move {
            while let Some(write) = rx.recv().await {
                let writer = drain.clone();
                // Awaited before the next is taken, so records land in the order they were sent.
                let _ = tokio::task::spawn_blocking(move || writer.apply(write)).await;
            }
        });
        writer
    }

    /// Queues `write` behind every record sent before it. Never blocks.
    pub(crate) fn send(&self, write: RecencyWrite) {
        let _ = self.tx.send(write);
    }

    /// Makes `write` on the calling thread, which waits as long as its store does.
    pub(crate) fn apply(&self, write: RecencyWrite) {
        match write {
            RecencyWrite::Dir(dir) => self.recent_dirs.record(&dir),
            RecencyWrite::File { directory, file } => self.mru.record(&directory, &file),
        }
    }
}
