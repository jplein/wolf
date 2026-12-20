//! A file opened between two listings of a live file search changes the search's ranks and
//! nothing else: the re-list that follows lists the same files, so it keeps the entries in their
//! order and their tree index, and the picker's order puts the opened file first.
//!
//! Each case runs in process and through a session server
//! (`crates/wolf-core/tests/README.md`, Conventions). Through a server, a raw connection also
//! reads what the server sends: after the open it sends the ranks alone, with no change to the
//! list.
//!
//! The binary owns `WOLF_FS_WATCH`: every case sets it to `0` before its core or server starts,
//! and asks for the re-list with a `FocusGained` edge, so no watcher event can list the project
//! again on its own.

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{RawConnection, RawReader};
use wolf_core::session::protocol::{Call, ClientMessage, FileSearchUpdate, ServerMessage};
use wolf_core::{
    rank_matches_top_n, CoreApi, FileEntry, FileSearch, InputEvent, MruRanks, ServerOptions,
    TreeIndex, WolfCore,
};

/// The project's files. The query [`QUERY`] matches each of them.
const FILES: [&str; 3] = ["notes.md", "notebook.md", "x/annotated.md"];

/// A query that matches every file of [`FILES`], `x/annotated.md` the weakest.
const QUERY: &str = "note";

/// The raw connection's ID for its file search.
const RAW_SEARCH: u64 = 1;

/// Upper bound for the MRU poll and for the raw connection's updates: covers the rescan debounce
/// and a re-list of the small project, as `file_search_rescan.rs`'s `RESCAN_TIMEOUT` does.
const RESCAN_TIMEOUT: Duration = Duration::from_secs(10);

/// How long the MRU poll sleeps between reads.
const MRU_POLL: Duration = Duration::from_millis(50);

/// What a case read of its search once the first listing was complete.
struct Listed {
    /// The search.
    search: FileSearch,
    /// The search's wakes.
    wakes: common::FlushWaiter,
    /// The entries' displays, in the search's order.
    displays: Vec<String>,
    /// The tree index the search held.
    tree: Arc<TreeIndex>,
    /// The file the case opens: the weakest match of [`QUERY`] while nothing is ranked.
    opened: PathBuf,
}

/// Sets `WOLF_FS_WATCH=0` for the binary and writes [`FILES`] into a fresh canonical cwd.
fn project() -> (tempfile::TempDir, PathBuf) {
    std::env::set_var("WOLF_FS_WATCH", "0");
    let dir = tempfile::tempdir().expect("failed to create the project dir");
    let cwd = std::fs::canonicalize(dir.path()).expect("failed to canonicalize the project dir");
    for file in FILES {
        let path = cwd.join(file);
        std::fs::create_dir_all(path.parent().expect("a project file has a parent"))
            .expect("failed to create a project file's dir");
        std::fs::write(&path, format!("# {file}\n")).expect("failed to write a project file");
    }
    (dir, cwd)
}

/// The displays of `entries`, in order.
fn displays_of(entries: &[FileEntry]) -> Vec<String> {
    entries.iter().map(|e| e.display.clone()).collect()
}

/// The display of the first row `rank_matches_top_n` gives `query` over `entries` and `ranks`.
fn first_row(query: &str, entries: &[FileEntry], ranks: &MruRanks) -> Option<String> {
    rank_matches_top_n(query, entries, ranks, entries.len())
        .first()
        .map(|m| entries[m.index].display.clone())
}

/// Starts a file search on `core`, waits for its first listing to complete, and reads what
/// [`Listed`] holds.
fn list<C: CoreApi>(core: &C) -> Listed {
    let (wake, wakes) = common::wake_channel();
    let search = core.start_file_search(wake);
    common::poll_until(
        &wakes,
        "the file search to reach `complete`, as (complete, displays)",
        || {
            let view = search.read();
            (view.complete, displays_of(&view.entries))
        },
        |(complete, _)| *complete,
    );
    let (displays, tree, opened) = {
        let view = search.read();
        let mut sorted = displays_of(&view.entries);
        sorted.sort();
        let mut want: Vec<String> = FILES.iter().map(|f| (*f).to_owned()).collect();
        want.sort();
        assert_eq!(
            sorted, want,
            "premise: the complete listing's displays, sorted, must be the project's files; \
             another file is one the case or Neovim wrote under the project"
        );
        assert!(
            view.ranks.is_empty(),
            "premise: no file of the project is recent before the case opens one, so the \
             search's ranks must be empty; they are {:?}",
            view.ranks
        );
        let matches = rank_matches_top_n(QUERY, &view.entries, &MruRanks::default(), FILES.len());
        let opened = match matches.last() {
            Some(m) if matches.len() >= 2 => view.entries[m.index].path.clone(),
            _ => panic!(
                "premise: {QUERY:?} must match at least two files, so that its weakest match \
                 does not lead without a rank; it matches {:?}",
                matches
                    .iter()
                    .map(|m| view.entries[m.index].display.clone())
                    .collect::<Vec<_>>()
            ),
        };
        (displays_of(&view.entries), Arc::clone(&view.tree), opened)
    };
    Listed {
        search,
        wakes,
        displays,
        tree,
        opened,
    }
}

/// Opens `listed.opened` through `core`, waits for the MRU to list it, and sends a `FocusGained`
/// edge, which lists the project again.
fn open_and_refocus<C: CoreApi>(core: &C, listed: &Listed) {
    core.send_input(InputEvent::Open {
        path: listed.opened.clone(),
    });
    let deadline = Instant::now() + RESCAN_TIMEOUT;
    loop {
        let recent: Vec<PathBuf> = core.mru_recent().into_iter().map(|e| e.path).collect();
        if recent.contains(&listed.opened) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "premise: the MRU must list the opened {} within {RESCAN_TIMEOUT:?} of the open, as \
             mru_open_records.rs measures; mru_recent() lists {recent:?}",
            listed.opened.display()
        );
        std::thread::sleep(MRU_POLL);
    }
    core.set_ui_focus(false);
    core.set_ui_focus(true);
}

/// Waits for the search to rank the opened file 0, then checks that the entries and their tree
/// are those of the first listing and that the picker's order puts the opened file first.
fn assert_reranked_without_a_swap(listed: &Listed) {
    let opened = &listed.opened;
    common::poll_until(
        &listed.wakes,
        "the opened file's rank in the search's ranks to be Some(0) after the re-list, as \
         (its index in the entries, its rank)",
        || {
            let view = listed.search.read();
            let index = view.entries.iter().position(|e| &e.path == opened);
            (index, index.and_then(|i| view.ranks.get(i)))
        },
        |(_, rank)| *rank == Some(0),
    );

    let view = listed.search.read();
    assert!(
        Arc::ptr_eq(&listed.tree, &view.tree),
        "the search's tree index after the re-list must be the one the first listing built: \
         the re-list listed the same files. A new tree is one built again for them"
    );
    assert_eq!(
        displays_of(&view.entries),
        listed.displays,
        "the search's displays after the re-list (left) must be those of the first listing, in \
         its order (right)"
    );
    let opened_display = view
        .entries
        .iter()
        .find(|e| &e.path == opened)
        .map(|e| e.display.clone());
    for query in ["", QUERY] {
        let first = first_row(query, &view.entries, &view.ranks);
        assert_eq!(
            first, opened_display,
            "the picker's first row for {query:?} with the search's ranks {:?} must be the \
             opened file (right); left is the first row it gives",
            view.ranks
        );
    }
}

/// Reads search [`RAW_SEARCH`]'s updates from `reader`, applying each to `entries`, until `done`
/// accepts one, and returns the updates read. Panics after [`RESCAN_TIMEOUT`] with `desc`.
fn read_raw_updates(
    reader: &RawReader,
    entries: &mut Vec<FileEntry>,
    desc: &str,
    done: impl Fn(&FileSearchUpdate) -> bool,
) -> Vec<FileSearchUpdate> {
    let deadline = Instant::now() + RESCAN_TIMEOUT;
    let mut updates = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let Some(message) = reader.recv(left) else {
            panic!(
                "timed out after {RESCAN_TIMEOUT:?} waiting for {desc}; search {RAW_SEARCH}'s \
                 updates read were {updates:?}"
            );
        };
        let ServerMessage::FileSearch(update) = message else {
            continue;
        };
        if update.search != RAW_SEARCH {
            continue;
        }
        for change in &update.changes {
            common::apply_raw_change(entries, &change.removed, &change.added);
        }
        let accepted = done(&update);
        updates.push(update);
        if accepted {
            return updates;
        }
    }
}

/// A file opened between two listings ranks first, and the re-list keeps the entries and their
/// tree index.
#[test]
fn an_open_between_listings_reranks_without_a_swap() {
    let _ = common::require_nvim_bin();
    let (_dir, cwd) = project();
    let (wake, waiter) = common::wake_channel();
    let core = WolfCore::start(
        common::config_in(cwd, common::DEFAULT_COLS, common::DEFAULT_ROWS),
        wake,
    )
    .expect("WolfCore::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    waiter.wait_for_initial_flush(&core, common::FLUSH_TIMEOUT);

    let listed = list(&core);
    open_and_refocus(&core, &listed);
    assert_reranked_without_a_swap(&listed);

    drop(listed);
    core.shutdown().expect("shutdown should be Ok");
}

/// Through a session server, a file opened between two listings ranks first in the client's
/// search, which keeps its entries and their tree index, and the server sends the new ranks
/// alone: no update after the open carries a non-empty change.
#[test]
fn an_open_between_listings_reranks_without_a_swap_through_server() {
    let (_dir, cwd) = project();
    let served = common::serve(
        common::config_in(cwd, common::DEFAULT_COLS, common::DEFAULT_ROWS),
        ServerOptions::default(),
    );
    let (mut raw, _hello, _attach) = RawConnection::attach(&served.server, "raw");
    raw.send(&ClientMessage::Op(Call::StartFileSearch {
        search: RAW_SEARCH,
    }));
    let reader = raw.into_reader();
    let mut raw_entries = Vec::new();
    read_raw_updates(
        &reader,
        &mut raw_entries,
        "the raw connection's search to reach `complete`",
        |update| update.complete,
    );

    let listed = list(&served.client);
    open_and_refocus(&served.client, &listed);
    assert_reranked_without_a_swap(&listed);

    let updates = read_raw_updates(
        &reader,
        &mut raw_entries,
        "an update of the raw connection's search that carries ranks, after the open",
        |update| update.ranks.is_some(),
    );
    let changed: Vec<&FileSearchUpdate> = updates
        .iter()
        .filter(|update| update.changes.iter().any(|change| !change.is_empty()))
        .collect();
    assert!(
        changed.is_empty(),
        "no update of the raw connection's search after the open may carry a non-empty change, \
         since the re-list listed the same files; these did: {changed:?}"
    );
    let index = raw_entries.iter().position(|e| e.path == listed.opened);
    let rank = updates
        .last()
        .and_then(|update| update.ranks.as_ref())
        .zip(index)
        .and_then(|(ranks, index)| ranks.get(index));
    assert_eq!(
        rank,
        Some(0),
        "the ranks the raw connection's search was sent must rank the opened file, at index \
         {index:?} of its entries, 0; the update read last is {:?}",
        updates.last()
    );

    drop(listed);
    drop(reader);
    served.end();
}
