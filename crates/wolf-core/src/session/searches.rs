//! Both halves of a search a session client starts and its server runs
//! (`specs/sessions.md#searches`): the server's [`ServedSearch`], which sends what its core's
//! search publishes past what it last sent, and the client's [`Mirrors`], which apply each update
//! in order to the state the client handed out.
//!
//! A served search's sender lock is the only producer of its updates, so they reach the client in
//! the order they were built. The lock order is the sender's lock, then the search state's read
//! lock, then the connection's outbox.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use parking_lot::{Mutex, RwLock};

use crate::api::WolfCore;
use crate::files::{FileSearch, FileSearchState};
use crate::rank::MruRanks;
use crate::search::{SearchOptions, SearchSession, SearchState};
use crate::session::protocol::{FileSearchUpdate, SearchUpdate, ServerMessage};
use crate::session::wire;
use crate::shared::WakeFn;
use crate::tree::TreeIndexBuilder;

/// Queues an encoded update on the connection of the client that started the search.
pub(crate) type Push = Box<dyn Fn(Vec<u8>) + Send + Sync>;

/// The core's search a [`ServedSearch`] runs.
enum Running {
    /// A file search.
    File(FileSearch),
    /// A content search.
    Content(SearchSession),
}

/// What a [`ServedSearch`] last sent.
#[derive(Default)]
struct Sent {
    /// The file search's listing count.
    listing: u64,
    /// The entries or matches sent.
    count: usize,
    /// `complete` as sent.
    complete: bool,
    /// `truncated` as sent.
    truncated: bool,
    /// The file search's ranks as sent.
    ranks: MruRanks,
    /// The content search's `error` as sent.
    error: Option<String>,
}

/// A search a server runs on its core for one client, under the client's ID for it. Dropping it
/// ends the core's search.
pub(crate) struct ServedSearch {
    /// The client's ID for the search.
    id: u64,
    /// The core's search.
    running: Running,
    /// What was last sent, under the lock every send takes.
    sent: Mutex<Sent>,
    /// Queues an update for the client.
    push: Push,
    /// The server's count of live served searches, lowered on the drop.
    live: Arc<AtomicUsize>,
}

impl ServedSearch {
    /// Starts `core`'s file search for the client's search `id`.
    pub(crate) fn file(core: &WolfCore, id: u64, push: Push, live: Arc<AtomicUsize>) -> Arc<Self> {
        Self::start(id, push, live, |wake| {
            Running::File(core.start_file_search(wake))
        })
    }

    /// Starts `core`'s content search of `opts` for the client's search `id`.
    pub(crate) fn content(
        core: &WolfCore,
        id: u64,
        opts: SearchOptions,
        push: Push,
        live: Arc<AtomicUsize>,
    ) -> Arc<Self> {
        Self::start(id, push, live, |wake| {
            Running::Content(core.start_search(opts, wake))
        })
    }

    /// Counts the search live, and starts it with a wake that sends its updates. The wake holds
    /// a `Weak`: a strong one would keep the search alive through the core's search registry.
    fn start(
        id: u64,
        push: Push,
        live: Arc<AtomicUsize>,
        run: impl FnOnce(WakeFn) -> Running,
    ) -> Arc<Self> {
        live.fetch_add(1, Ordering::SeqCst);
        Arc::new_cyclic(|me: &Weak<Self>| {
            let me = me.clone();
            let wake: WakeFn = Arc::new(move || {
                if let Some(me) = me.upgrade() {
                    me.send();
                }
            });
            Self {
                id,
                running: run(wake),
                sent: Mutex::new(Sent::default()),
                push,
                live,
            }
        })
    }

    /// Sends the client what the search holds past what was last sent, when that is anything.
    pub(crate) fn send(&self) {
        let mut sent = self.sent.lock();
        let message = match &self.running {
            Running::File(search) => {
                file_update(self.id, &search.read(), &mut sent).map(ServerMessage::FileSearch)
            }
            Running::Content(search) => {
                content_update(self.id, &search.read(), &mut sent).map(ServerMessage::Search)
            }
        };
        let Some(message) = message else {
            return;
        };
        match message
            .encode()
            .and_then(|value| Ok(wire::frame_bytes(&value)?))
        {
            Ok(bytes) => (self.push)(bytes),
            Err(e) => tracing::warn!("a search update did not encode: {e}"),
        }
    }
}

impl Drop for ServedSearch {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The update of file search `id` past `sent`, which it records: every entry, marked `reset`,
/// when a rescan replaced the listing, else the entries past those sent, and the ranks when they
/// differ from those sent. `None` when nothing changed.
fn file_update(id: u64, state: &FileSearchState, sent: &mut Sent) -> Option<FileSearchUpdate> {
    let reset = state.listing != sent.listing;
    let entries = if reset {
        state.entries.clone()
    } else {
        state.entries.get(sent.count..).unwrap_or_default().to_vec()
    };
    let ranks = (state.ranks != sent.ranks).then(|| state.ranks.clone());
    if !reset
        && entries.is_empty()
        && ranks.is_none()
        && state.complete == sent.complete
        && state.truncated == sent.truncated
    {
        return None;
    }
    sent.listing = state.listing;
    sent.count = state.entries.len();
    sent.complete = state.complete;
    sent.truncated = state.truncated;
    if let Some(ranks) = &ranks {
        sent.ranks.clone_from(ranks);
    }
    Some(FileSearchUpdate {
        search: id,
        reset,
        entries,
        complete: state.complete,
        truncated: state.truncated,
        ranks,
    })
}

/// The update of content search `id` past `sent`, which it records. `None` when nothing changed.
fn content_update(id: u64, state: &SearchState, sent: &mut Sent) -> Option<SearchUpdate> {
    let matches = state.matches.get(sent.count..).unwrap_or_default().to_vec();
    if matches.is_empty()
        && state.complete == sent.complete
        && state.truncated == sent.truncated
        && state.error == sent.error
    {
        return None;
    }
    sent.count = state.matches.len();
    sent.complete = state.complete;
    sent.truncated = state.truncated;
    sent.error.clone_from(&state.error);
    Some(SearchUpdate {
        search: id,
        matches,
        complete: state.complete,
        truncated: state.truncated,
        error: state.error.clone(),
    })
}

/// A client's copy of a file search its server runs.
struct FileMirror {
    /// The state the client's [`FileSearch`] reads.
    state: Arc<RwLock<FileSearchState>>,
    /// The tree index of the entries applied.
    tree: TreeIndexBuilder,
    /// The wake the search was started with.
    wake: WakeFn,
}

/// A client's copy of a content search its server runs.
struct SearchMirror {
    /// The state the client's [`SearchSession`] reads.
    state: Arc<RwLock<SearchState>>,
    /// The wake the search was started with.
    wake: WakeFn,
}

/// A client's copies of the searches its server runs for it, by the client's ID for each.
#[derive(Default)]
pub(crate) struct Mirrors {
    /// The file searches.
    files: HashMap<u64, FileMirror>,
    /// The content searches.
    contents: HashMap<u64, SearchMirror>,
}

impl Mirrors {
    /// Mirrors file search `id` into `state`, firing `wake` after each update.
    pub(crate) fn add_file(&mut self, id: u64, state: Arc<RwLock<FileSearchState>>, wake: WakeFn) {
        let tree = TreeIndexBuilder::default();
        self.files.insert(id, FileMirror { state, tree, wake });
    }

    /// Mirrors content search `id` into `state`, firing `wake` after each update.
    pub(crate) fn add_content(&mut self, id: u64, state: Arc<RwLock<SearchState>>, wake: WakeFn) {
        self.contents.insert(id, SearchMirror { state, wake });
    }

    /// Forgets search `id`.
    pub(crate) fn remove(&mut self, id: u64) {
        self.files.remove(&id);
        self.contents.remove(&id);
    }

    /// Applies `update` to its file search, and returns the search's wake for the caller to fire
    /// once it holds no lock. `None` for a search not mirrored. An update with no entries and no
    /// reset keeps the tree index, so one that carries only ranks clones no tree.
    pub(crate) fn apply_file(&mut self, update: FileSearchUpdate) -> Option<WakeFn> {
        let mirror = self.files.get_mut(&update.search)?;
        let rebuild = update.reset || !update.entries.is_empty();
        let tree = rebuild.then(|| {
            if update.reset {
                mirror.tree = TreeIndexBuilder::default();
            }
            mirror.tree.extend(&update.entries);
            Arc::new(mirror.tree.index().clone())
        });
        let mut state = mirror.state.write();
        if update.reset {
            state.entries = update.entries;
        } else {
            state.entries.extend(update.entries);
        }
        if let Some(tree) = tree {
            state.tree = tree;
        }
        if let Some(ranks) = update.ranks {
            state.ranks = ranks;
        }
        state.complete = update.complete;
        state.truncated = update.truncated;
        state.version += 1;
        drop(state);
        Some(mirror.wake.clone())
    }

    /// Applies `update` to its content search, and returns the search's wake for the caller to
    /// fire once it holds no lock. `None` for a search not mirrored.
    pub(crate) fn apply_content(&mut self, update: SearchUpdate) -> Option<WakeFn> {
        let mirror = self.contents.get(&update.search)?;
        let mut state = mirror.state.write();
        state.matches.extend(update.matches);
        state.complete = update.complete;
        state.truncated = update.truncated;
        state.error = update.error;
        state.version += 1;
        drop(state);
        Some(mirror.wake.clone())
    }
}
