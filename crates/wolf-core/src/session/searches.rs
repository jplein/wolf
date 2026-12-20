//! Both halves of a search a session client starts and its server runs
//! (`specs/sessions.md#searches`): the server's [`ServedSearch`], which sends the changes its core's
//! file search logs, or the matches a content search holds past those it last sent, and the
//! client's [`Mirrors`], which apply each update in order to the state the client handed out.
//!
//! A served search's sender lock is the only producer of its updates, so they reach the client in
//! the order they were built. The lock order is the sender's lock, then the search state's lock (a
//! write lock for a file search, whose log the sender drains), then the connection's outbox.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};

use crate::api::WolfCore;
use crate::files::{FileEntry, FileSearch, FileSearchState, ListChange, TakenChanges};
use crate::rank::MruRanks;
use crate::search::{SearchOptions, SearchSession, SearchState};
use crate::session::protocol::{FileSearchUpdate, SearchUpdate, ServerMessage};
use crate::session::{wire, SessionError};
use crate::shared::WakeFn;
use crate::tree::TreeIndex;

/// The most msgpack bytes an entry of a change takes past its path's and its display's: its map
/// header (1), the keys `path` (5) and `display` (8), and two string headers (5 each).
const ENTRY_OVERHEAD: usize = 24;

/// The most msgpack bytes a removed position takes: an unsigned integer.
const REMOVED_BYTES: usize = 9;

/// The most msgpack bytes a change takes past its positions and entries: its map header (1), the
/// keys `removed` (8) and `added` (6), and two array headers (5 each).
const CHANGE_OVERHEAD: usize = 25;

/// The most msgpack bytes a `file_search` message takes past its changes and its ranks: the
/// `[name, body]` array (1), `"file_search"` (12), the body's map header (1), and each key with
/// its value's bound, `search` (7 + 9), `changes` (8 + 5), `more` (5 + 1), `complete` (9 + 1),
/// `truncated` (10 + 1) and the key `ranks` (6).
const UPDATE_OVERHEAD: usize = 76;

/// Queues an encoded update on the connection of the client that started the search.
pub(crate) type Push = Box<dyn Fn(Vec<u8>) + Send + Sync>;

/// The core's search a [`ServedSearch`] runs.
enum Running {
    /// A file search, and the most bytes one of its frames' bodies holds.
    File {
        /// The search.
        search: FileSearch,
        /// The bound of a `file_search` frame's body, past which an update is split.
        frame: usize,
    },
    /// A content search.
    Content(SearchSession),
}

/// What a [`ServedSearch`] last sent.
#[derive(Default)]
struct Sent {
    /// The matches sent.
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
    /// Starts `core`'s file search for the client's search `id`, logging its changes, and splits
    /// an update whose `file_search` body would pass `frame` bytes.
    pub(crate) fn file(
        core: &WolfCore,
        id: u64,
        push: Push,
        live: Arc<AtomicUsize>,
        frame: usize,
    ) -> Arc<Self> {
        Self::start(id, push, live, |wake| {
            let search = core.start_file_search(wake);
            search.log_changes();
            Running::File { search, frame }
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

    /// Sends the client what the search changed since it last sent, when that is anything.
    ///
    /// A file search's update logs `file search update sent` at `debug`, with the `frames` and
    /// `bytes` it pushed and the positions `removed` and entries `added` they carry;
    /// `crates/wolf-core/examples/file_list_session_probe.rs` reads it.
    pub(crate) fn send(&self) {
        let mut sent = self.sent.lock();
        match &self.running {
            Running::File { search, frame } => {
                let updates = file_updates(self.id, search.take_changes(), &mut sent, *frame);
                self.push_file(updates);
            }
            Running::Content(search) => {
                let Some(update) = content_update(self.id, &search.read(), &mut sent) else {
                    return;
                };
                match frame_of(&ServerMessage::Search(update)) {
                    Ok(bytes) => (self.push)(bytes),
                    Err(e) => tracing::warn!("a search update did not encode: {e}"),
                }
            }
        }
    }

    /// Encodes every part of a file search's update, then pushes them in order; when one does
    /// not encode, it pushes none.
    fn push_file(&self, updates: Vec<FileSearchUpdate>) {
        if updates.is_empty() {
            return;
        }
        let (mut removed, mut added) = (0, 0);
        for change in updates.iter().flat_map(|update| &update.changes) {
            removed += change.removed.len();
            added += change.added.len();
        }
        let frames: Result<Vec<Vec<u8>>, SessionError> = updates
            .into_iter()
            .map(|update| frame_of(&ServerMessage::FileSearch(update)))
            .collect();
        let frames = match frames {
            Ok(frames) => frames,
            Err(e) => {
                tracing::warn!("a search update did not encode: {e}");
                return;
            }
        };
        let (count, bytes) = (frames.len(), frames.iter().map(Vec::len).sum::<usize>());
        for frame in frames {
            (self.push)(frame);
        }
        tracing::debug!(
            search = self.id,
            frames = count,
            bytes,
            added,
            removed,
            "file search update sent"
        );
    }
}

/// `message` as the bytes of one frame.
fn frame_of(message: &ServerMessage) -> Result<Vec<u8>, SessionError> {
    let value = message.encode()?;
    Ok(wire::frame_bytes(&value)?)
}

impl Drop for ServedSearch {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The update of file search `id` that `taken` makes past `sent`, which it records: the changes
/// taken, and the ranks when they differ from those sent, in parts whose `file_search` bodies
/// hold at most `frame` bytes, each but the last marked `more`. Only the last carries the ranks.
/// None when nothing changed.
fn file_updates(
    id: u64,
    taken: TakenChanges,
    sent: &mut Sent,
    frame: usize,
) -> Vec<FileSearchUpdate> {
    let TakenChanges {
        changes,
        complete,
        truncated,
        ranks,
    } = taken;
    let changes: Vec<ListChange> = changes.into_iter().filter(|c| !c.is_empty()).collect();
    let mut ranks = (ranks != sent.ranks).then_some(ranks);
    if changes.is_empty()
        && ranks.is_none()
        && complete == sent.complete
        && truncated == sent.truncated
    {
        return Vec::new();
    }
    sent.complete = complete;
    sent.truncated = truncated;
    if let Some(ranks) = &ranks {
        sent.ranks.clone_from(ranks);
    }
    let budget = frame.saturating_sub(UPDATE_OVERHEAD + ranks_bytes(ranks.as_ref()));
    let parts = split(changes, budget);
    let last = parts.len() - 1;
    parts
        .into_iter()
        .enumerate()
        .map(|(index, changes)| FileSearchUpdate {
            search: id,
            changes,
            more: index < last,
            complete,
            truncated,
            ranks: if index == last { ranks.take() } else { None },
        })
        .collect()
}

/// The most msgpack bytes the `ranks` of a `file_search` message take: nil, or an array header
/// (5) and per pair an array header (1), an index (9) and a rank (5).
fn ranks_bytes(ranks: Option<&MruRanks>) -> usize {
    ranks.map_or(1, |ranks| 5 + 15 * ranks.len())
}

/// The most msgpack bytes `entry` takes in a change.
fn entry_bytes(entry: &FileEntry) -> usize {
    ENTRY_OVERHEAD + entry.path.as_os_str().len() + entry.display.len()
}

/// The most msgpack bytes `change` takes.
fn change_bytes(change: &ListChange) -> usize {
    CHANGE_OVERHEAD
        + REMOVED_BYTES * change.removed.len()
        + change.added.iter().map(entry_bytes).sum::<usize>()
}

/// The changes of the parts of an update being split, each part one `file_search` message.
struct Parts {
    /// The most bytes of changes a part holds, past which it holds one position or entry.
    budget: usize,
    /// The parts so far, the last being filled; never empty.
    parts: Vec<Vec<ListChange>>,
    /// The bytes of the last part's changes.
    used: usize,
}

impl Parts {
    /// The bytes the last part has room for.
    fn room(&self) -> usize {
        self.budget.saturating_sub(self.used)
    }

    /// Starts a part, unless the last holds no change.
    fn next(&mut self) {
        if self.parts.last().is_some_and(|part| !part.is_empty()) {
            self.parts.push(Vec::new());
            self.used = 0;
        }
    }

    /// Adds `change`, of `bytes`, to the last part.
    fn push(&mut self, change: ListChange, bytes: usize) {
        if let Some(part) = self.parts.last_mut() {
            part.push(change);
        }
        self.used += bytes;
    }
}

/// `changes` in parts of at most `budget` bytes each, in order. A part takes whole changes while
/// they fit, and a change larger than `budget` is cut into consecutive changes, its removals
/// first, that applied in order make the list the whole change makes. A part holds at least one
/// position or entry, and there is always one part.
fn split(changes: Vec<ListChange>, budget: usize) -> Vec<Vec<ListChange>> {
    let mut parts = Parts {
        budget,
        parts: vec![Vec::new()],
        used: 0,
    };
    for change in changes {
        let bytes = change_bytes(&change);
        if bytes > parts.room() && bytes <= budget {
            parts.next();
        }
        if bytes <= parts.room() {
            parts.push(change, bytes);
            continue;
        }
        let ListChange { removed, added } = change;
        // Each run of removals is applied after the runs before it, which removed positions below.
        let mut offset = 0;
        cut(
            &mut parts,
            removed,
            |_| REMOVED_BYTES,
            |run| {
                let len = run.len();
                let removed = run.into_iter().map(|position| position - offset).collect();
                offset += len;
                ListChange {
                    removed,
                    added: Vec::new(),
                }
            },
        );
        cut(&mut parts, added, entry_bytes, |run| ListChange {
            removed: Vec::new(),
            added: run,
        });
    }
    parts.parts
}

/// Adds `items` to `parts` in runs that fill the room left, each run made a change by `make`.
fn cut<T>(
    parts: &mut Parts,
    items: Vec<T>,
    bytes_of: impl Fn(&T) -> usize,
    mut make: impl FnMut(Vec<T>) -> ListChange,
) {
    let mut run = Vec::new();
    let mut run_bytes = CHANGE_OVERHEAD;
    for item in items {
        let bytes = bytes_of(&item);
        if run_bytes + bytes > parts.room() {
            if !run.is_empty() {
                parts.push(make(std::mem::take(&mut run)), run_bytes);
                run_bytes = CHANGE_OVERHEAD;
            }
            parts.next();
        }
        run_bytes += bytes;
        run.push(item);
    }
    if !run.is_empty() {
        parts.push(make(run), run_bytes);
    }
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
    /// The tree index of the entries applied, which each version's [`FileSearchState::tree`]
    /// shares.
    tree: TreeIndex,
    /// The changes of the parts of an update marked `more`, applied with its last part's.
    pending: Vec<ListChange>,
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
        let mirror = FileMirror {
            state,
            tree: TreeIndex::default(),
            pending: Vec::new(),
            wake,
        };
        self.files.insert(id, mirror);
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
    /// once it holds no lock. `None` for a search not mirrored, and for an update marked `more`,
    /// whose changes it holds until the update's last part. An update with no change keeps the
    /// tree index and its `Arc`; one that changes the list applies its changes to the index, whose
    /// version shares every directory they leave untouched.
    ///
    /// An update that changes the list logs `file search update applied` at `debug`, with the
    /// positions `removed` and entries `added` it carries, `tree_us`, the microseconds its tree
    /// index took, and `apply_us`, those of the whole apply to the write lock's drop;
    /// `crates/wolf-core/examples/file_list_session_probe.rs` reads it.
    pub(crate) fn apply_file(&mut self, update: FileSearchUpdate) -> Option<WakeFn> {
        let started = Instant::now();
        let mirror = self.files.get_mut(&update.search)?;
        mirror.pending.extend(update.changes);
        if update.more {
            return None;
        }
        let changes = std::mem::take(&mut mirror.pending);
        let changed = changes.iter().any(|change| !change.is_empty());
        let (mut removed, mut added) = (0, 0);
        let mut tree_time = Duration::ZERO;
        if changed {
            let tree_started = Instant::now();
            for change in &changes {
                mirror.tree.add(&change.added);
            }
            tree_time += tree_started.elapsed();
        }
        let mut state = mirror.state.write();
        if changed {
            // A change's positions name entries in the list the changes before it leave.
            let mut gone = Vec::new();
            let mut all_applied = true;
            for change in changes {
                let (removes, adds) = (change.removed.len(), change.added.len());
                removed += removes;
                added += adds;
                let entries: Vec<FileEntry> = change
                    .removed
                    .iter()
                    .filter_map(|&i| state.entries.get(i).cloned())
                    .collect();
                if change.apply(&mut state.entries) {
                    gone.extend(entries);
                } else {
                    all_applied = false;
                    tracing::warn!(
                        search = update.search,
                        removed = removes,
                        added = adds,
                        "a file search change did not apply"
                    );
                }
            }
            let tree_started = Instant::now();
            if all_applied {
                mirror.tree.remove(&state.entries, &gone);
            } else {
                mirror.tree = TreeIndex::build(&state.entries);
            }
            state.tree = Arc::new(mirror.tree.clone());
            tree_time += tree_started.elapsed();
        }
        if let Some(ranks) = update.ranks {
            state.ranks = ranks;
        }
        state.complete = update.complete;
        state.truncated = update.truncated;
        state.version += 1;
        drop(state);
        let apply_time = started.elapsed();
        if changed {
            tracing::debug!(
                search = update.search,
                removed,
                added,
                tree_us = micros(tree_time),
                apply_us = micros(apply_time),
                "file search update applied"
            );
        }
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

/// `elapsed` in whole microseconds.
fn micros(elapsed: Duration) -> u64 {
    u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::mru::MRU_LIMIT;

    /// A string of `len` bytes, two-byte characters among them.
    fn text(len: usize) -> String {
        let mut text = "é".repeat(len / 2);
        if len % 2 == 1 {
            text.push('a');
        }
        text
    }

    #[test]
    fn the_bound_holds_the_encoded_update() {
        let lengths = [0, 31, 32, 255, 256, 65_535, 65_536];
        let added: Vec<FileEntry> = lengths
            .iter()
            .map(|&len| FileEntry {
                path: PathBuf::from(text(len)),
                display: text(len),
            })
            .collect();
        let change = ListChange {
            removed: vec![
                0,
                127,
                128,
                65_535,
                65_536,
                u32::MAX as usize + 1,
                usize::MAX,
            ],
            added,
        };
        let ranks = MruRanks::new((0..MRU_LIMIT).map(|i| {
            let rank = u32::MAX - u32::try_from(i).unwrap_or(0);
            (usize::MAX - i, rank)
        }));
        let bound = UPDATE_OVERHEAD + ranks_bytes(Some(&ranks)) + change_bytes(&change);
        let update = FileSearchUpdate {
            search: u64::MAX,
            changes: vec![change],
            more: true,
            complete: true,
            truncated: true,
            ranks: Some(ranks),
        };
        let bytes = frame_of(&ServerMessage::FileSearch(update)).expect("the update encodes");
        let body = bytes.len() - 4;
        assert!(
            body <= bound,
            "the encoded body is {body} bytes, past the bound of {bound}"
        );
    }
}
