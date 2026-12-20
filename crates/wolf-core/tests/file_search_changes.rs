//! A session server sends a file search's re-list as the change it makes to the list: the
//! positions of the files it removes and the files it adds, and the client applies each update so
//! that its list equals the server's, in path order (`specs/sessions.md#searches`). A change too
//! large for one `file_search` frame comes in several, which the client applies as one.
//!
//! Every case runs through a server only. C1 to C4 read the frames the server sends: a raw
//! connection starts a search of its own and applies each change it reads with
//! `common::apply_raw_change`, code of the tests' own, beside a `SessionClient`'s search. C5
//! reads the client's search alone, and checks that the tree index it publishes is the index of
//! its list and shares the directories a re-list leaves untouched with the version before.
//!
//! The binary owns `WOLF_FS_WATCH`: every case sets it to `0` before its server starts, and asks
//! for the re-list with a `FocusGained` edge, so no watcher event lists the project on its own
//! and the change arrives as one re-list's.
//!
//! | ID | Test |
//! | --- | --- |
//! | C1 | [`a_created_file_reaches_the_client_as_one_addition`] |
//! | C2 | [`a_deleted_file_reaches_the_client_as_one_removal`] |
//! | C3 | [`a_renamed_file_reaches_the_client_as_a_removal_and_an_addition`] |
//! | C4 | [`a_change_past_the_frame_limit_is_split_and_applied_once`] |
//! | C5 | [`a_relist_that_removes_and_adds_files_applies_its_change_to_the_clients_index`] |

mod common;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{RawConnection, Served};
use wolf_core::files::ListChange;
use wolf_core::session::protocol::{Call, ClientMessage, FileSearchUpdate, ServerMessage};
use wolf_core::session::wire;
use wolf_core::{CoreApi, FileEntry, FileSearch, ServerOptions};

/// The raw connection's ID for its file search.
const RAW_SEARCH: u64 = 1;

/// Upper bound for a listing or a re-list to reach the raw connection or the client: covers the
/// rescan debounce and a re-list of a small project, as `file_search_rescan.rs`'s
/// `RESCAN_TIMEOUT` does.
const RESCAN_TIMEOUT: Duration = Duration::from_secs(10);

/// How long the client poll waits for a wake before it reads the search again.
const WAKE_POLL: Duration = Duration::from_millis(20);

/// The files C1 to C3 start with, in byte order.
const SMALL_FILES: [&str; 4] = ["b.md", "d/e.md", "f.md", "h.md"];

/// C4's frame bound, in bytes. A removed position takes up to 9 bytes on the wire, so
/// [`GONE_FILES`] removals need at least three frames under it, and [`NEW_FILES`] additions,
/// each over a hundred bytes, many more: the server must cut the change, removals and additions
/// both, rather than send it whole.
const SPLIT_FRAME: usize = 1024;

/// How many files C4 deletes, under `gone/`.
const GONE_FILES: usize = 250;

/// How many files C4 creates, under `new/`.
const NEW_FILES: usize = 60;

/// The files C4 keeps.
const KEPT_FILES: [&str; 3] = ["a.md", "m/kept.md", "z.md"];

/// The files C5 starts with, in byte order.
const INDEX_BEFORE: [&str; 6] = [
    "gone/deep/only.md",
    "keep/a.md",
    "keep/b.md",
    "mid/x.md",
    "mid/y.md",
    "top.md",
];

/// The files C5 deletes, leaving their directories on disk.
const INDEX_GONE: [&str; 2] = ["gone/deep/only.md", "mid/x.md"];

/// The files C5 creates.
const INDEX_NEW: [&str; 2] = ["late/new.md", "mid/z.md"];

/// The files C5 ends with, in byte order.
const INDEX_AFTER: [&str; 6] = [
    "keep/a.md",
    "keep/b.md",
    "late/new.md",
    "mid/y.md",
    "mid/z.md",
    "top.md",
];

/// One `file_search` message of [`RAW_SEARCH`] the raw connection read.
#[derive(Debug)]
struct RawUpdate {
    /// The update.
    update: FileSearchUpdate,
    /// Its frame's body, the bytes after the length prefix, as `wire::write_frame` encodes it.
    body: usize,
}

/// Sets `WOLF_FS_WATCH=0` for the binary and writes `files` into a fresh canonical cwd.
fn project(files: &[String]) -> (tempfile::TempDir, PathBuf) {
    std::env::set_var("WOLF_FS_WATCH", "0");
    let dir = tempfile::tempdir().expect("failed to create the project dir");
    let cwd = std::fs::canonicalize(dir.path()).expect("failed to canonicalize the project dir");
    for file in files {
        write_file(&cwd, file);
    }
    (dir, cwd)
}

/// Writes `display` under `cwd`, creating its parent directories.
fn write_file(cwd: &Path, display: &str) {
    let path = cwd.join(display);
    std::fs::create_dir_all(path.parent().expect("a project file has a parent"))
        .expect("failed to create a project file's dir");
    std::fs::write(&path, format!("# {display}\n")).expect("failed to write a project file");
}

/// `names` as owned strings.
fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// The entry of `display` under `cwd`.
fn entry(cwd: &Path, display: &str) -> FileEntry {
    FileEntry {
        path: cwd.join(display),
        display: display.to_owned(),
    }
}

/// The list a search of `cwd` holding `displays` must equal: their entries in byte order of
/// `display`.
fn listing(cwd: &Path, displays: &[String]) -> Vec<FileEntry> {
    let mut sorted = displays.to_vec();
    sorted.sort();
    sorted.iter().map(|display| entry(cwd, display)).collect()
}

/// The displays of `entries`, in order.
fn displays_of(entries: &[FileEntry]) -> Vec<String> {
    entries.iter().map(|e| e.display.clone()).collect()
}

/// A served project with a search on a raw connection and one on the client.
struct Searches {
    /// The server and its client.
    served: Served,
    /// The raw connection's `file_search` messages of [`RAW_SEARCH`], or what failed to decode.
    rx: Receiver<Result<RawUpdate, String>>,
    /// The client's search.
    search: FileSearch,
    /// The client's search's wakes.
    wakes: common::FlushWaiter,
}

impl Searches {
    /// Ends the client's search, then the session.
    fn end(self) {
        drop(self.search);
        self.served.end();
    }
}

/// Serves `cwd` with `opts`, and starts search [`RAW_SEARCH`] on a raw connection and a search on
/// the client.
fn serve_searches(cwd: PathBuf, opts: ServerOptions) -> Searches {
    let served = common::serve(
        common::config_in(cwd, common::DEFAULT_COLS, common::DEFAULT_ROWS),
        opts,
    );
    let (mut raw, _hello, _attach) = RawConnection::attach(&served.server, "raw");
    raw.send(&ClientMessage::Op(Call::StartFileSearch {
        search: RAW_SEARCH,
    }));
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || read_raw_frames(raw, &tx));
    let (wake, wakes) = common::wake_channel();
    let search = served.client.start_file_search(wake);
    Searches {
        served,
        rx,
        search,
        wakes,
    }
}

/// Reads `raw`'s frames until its connection ends or `tx`'s receiver is gone, and sends each
/// `file_search` message of [`RAW_SEARCH`] with its frame's body size, or what failed to decode.
fn read_raw_frames(mut raw: RawConnection, tx: &Sender<Result<RawUpdate, String>>) {
    loop {
        let value = match raw.read_frame() {
            Ok(value) => value,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => continue,
            Err(_) => return,
        };
        let mut framed = Vec::new();
        let read = match wire::write_frame(&mut framed, &value) {
            Ok(()) => ServerMessage::decode(value)
                .map_err(|e| format!("a frame from the server did not decode: {e:?}")),
            Err(e) => Err(format!("a frame from the server did not encode again: {e}")),
        };
        let read = match read {
            Ok(ServerMessage::FileSearch(update)) if update.search == RAW_SEARCH => Ok(RawUpdate {
                update,
                body: framed.len().saturating_sub(4),
            }),
            Ok(_) => continue,
            Err(e) => Err(e),
        };
        if tx.send(read).is_err() {
            return;
        }
    }
}

/// Reads the raw connection's updates until `done` accepts those read, applying each update's
/// changes to `entries` in order, and returns them. Panics after [`RESCAN_TIMEOUT`] with `desc`.
fn read_raw_updates(
    rx: &Receiver<Result<RawUpdate, String>>,
    entries: &mut Vec<FileEntry>,
    desc: &str,
    done: impl Fn(&[RawUpdate]) -> bool,
) -> Vec<RawUpdate> {
    let deadline = Instant::now() + RESCAN_TIMEOUT;
    let mut read: Vec<RawUpdate> = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let raw = match rx.recv_timeout(left) {
            Ok(Ok(raw)) => raw,
            Ok(Err(e)) => panic!("{e}; search {RAW_SEARCH}'s updates read before it: {read:?}"),
            Err(e) => panic!(
                "no update of search {RAW_SEARCH} came within {RESCAN_TIMEOUT:?} while waiting \
                 for {desc} ({e}); its updates read were {read:?}"
            ),
        };
        for change in &raw.update.changes {
            common::apply_raw_change(entries, &change.removed, &change.added);
        }
        read.push(raw);
        if done(&read) {
            return read;
        }
    }
}

/// Whether `read` ends an update, with no part to follow, and `complete`.
fn listed_whole(read: &[RawUpdate]) -> bool {
    read.last()
        .is_some_and(|raw| !raw.update.more && raw.update.complete)
}

/// Whether `read` ends an update, with no part to follow, after at least one non-empty change.
fn changed_whole(read: &[RawUpdate]) -> bool {
    let changed = read
        .iter()
        .any(|raw| raw.update.changes.iter().any(|change| !change.is_empty()));
    changed && read.last().is_some_and(|raw| !raw.update.more)
}

/// Polls `search` until its entries equal `want` and it is `complete`, for up to
/// [`RESCAN_TIMEOUT`], and returns its `version` then. Panics with `desc` on a timeout.
fn poll_client(
    search: &FileSearch,
    wakes: &common::FlushWaiter,
    want: &[FileEntry],
    desc: &str,
) -> u64 {
    let deadline = Instant::now() + RESCAN_TIMEOUT;
    loop {
        let (entries, complete, version) = {
            let view = search.read();
            (view.entries.clone(), view.complete, view.version)
        };
        if complete && entries == want {
            return version;
        }
        assert!(
            Instant::now() < deadline,
            "the client's search did not reach {desc} within {RESCAN_TIMEOUT:?}: it holds \
             {:?} (complete={complete}) against {:?} expected",
            displays_of(&entries),
            displays_of(want)
        );
        let _ = wakes.wait_for_wake(WAKE_POLL);
    }
}

/// Sends the `FocusGained` edge that lists the project again.
fn relist(served: &Served) {
    served.client.set_ui_focus(false);
    served.client.set_ui_focus(true);
}

/// C1 to C3's body: serves [`SMALL_FILES`], applies `edit` to the cwd and asks for a re-list,
/// then checks that the server sent the change `change` gives alone and that both lists become
/// `after`.
fn small_change_case(
    edit: impl FnOnce(&Path),
    change: impl FnOnce(&Path) -> ListChange,
    after: &[&str],
) {
    let (_dir, cwd) = project(&owned(&SMALL_FILES));
    let s = serve_searches(cwd.clone(), ServerOptions::default());

    let before = listing(&cwd, &owned(&SMALL_FILES));
    let mut raw_list = Vec::new();
    read_raw_updates(
        &s.rx,
        &mut raw_list,
        "the first listing to end complete",
        listed_whole,
    );
    assert_eq!(
        raw_list, before,
        "premise: the raw connection's list after the first listing (left) must be the \
         project's files in byte order (right)"
    );
    poll_client(&s.search, &s.wakes, &before, "the first listing");

    edit(&cwd);
    relist(&s.served);
    let read = read_raw_updates(
        &s.rx,
        &mut raw_list,
        "an update that ends after a non-empty change",
        changed_whole,
    );
    let changes: Vec<ListChange> = read
        .iter()
        .flat_map(|raw| raw.update.changes.iter().cloned())
        .collect();
    assert_eq!(
        changes,
        vec![change(&cwd)],
        "the changes the server sent after the re-list (left) must be the one change the edit \
         makes (right). Every file removed and added again is a re-list sent whole; a removed \
         position off by one names the wrong file"
    );

    let after = listing(&cwd, &owned(after));
    assert_eq!(
        raw_list, after,
        "the raw connection's list after applying the change (left) must be the project's files \
         in byte order (right)"
    );
    poll_client(&s.search, &s.wakes, &after, "the list after the change");
    s.end();
}

/// C1. A file created between two listings reaches the client as one change that adds it.
#[test]
fn a_created_file_reaches_the_client_as_one_addition() {
    small_change_case(
        |cwd| write_file(cwd, "c.md"),
        |cwd| ListChange {
            removed: vec![],
            added: vec![entry(cwd, "c.md")],
        },
        &["b.md", "c.md", "d/e.md", "f.md", "h.md"],
    );
}

/// C2. A file deleted between two listings reaches the client as one change that removes its
/// position.
#[test]
fn a_deleted_file_reaches_the_client_as_one_removal() {
    small_change_case(
        |cwd| std::fs::remove_file(cwd.join("d/e.md")).expect("failed to delete d/e.md"),
        |_| ListChange {
            removed: vec![1],
            added: vec![],
        },
        &["b.md", "f.md", "h.md"],
    );
}

/// C3. A file renamed between two listings reaches the client as one change that removes its old
/// position and adds its new name.
#[test]
fn a_renamed_file_reaches_the_client_as_a_removal_and_an_addition() {
    small_change_case(
        |cwd| std::fs::rename(cwd.join("f.md"), cwd.join("a.md")).expect("failed to rename f.md"),
        |cwd| ListChange {
            removed: vec![2],
            added: vec![entry(cwd, "a.md")],
        },
        &["a.md", "b.md", "d/e.md", "h.md"],
    );
}

/// C4. A change too large for one frame under [`SPLIT_FRAME`] comes in several `file_search`
/// frames, each within the bound and each but the last marked `more`, which applied in order make
/// the whole change; the client applies them as one update, bumping its `version` once.
#[test]
fn a_change_past_the_frame_limit_is_split_and_applied_once() {
    let gone: Vec<String> = (0..GONE_FILES)
        .map(|i| format!("gone/g{i:03}.md"))
        .collect();
    let new: Vec<String> = (0..NEW_FILES)
        .map(|i| format!("new/an-added-file-with-a-long-enough-name-{i:02}.md"))
        .collect();
    let mut files = owned(&KEPT_FILES);
    files.extend(gone.iter().cloned());
    let (_dir, cwd) = project(&files);
    let opts = ServerOptions {
        search_frame: SPLIT_FRAME,
        ..ServerOptions::default()
    };
    let s = serve_searches(cwd.clone(), opts);

    let before = listing(&cwd, &files);
    let mut raw_list = Vec::new();
    read_raw_updates(
        &s.rx,
        &mut raw_list,
        "the first listing to end complete",
        listed_whole,
    );
    assert_eq!(
        raw_list, before,
        "premise: the raw connection's list after the first listing (left) must be the project's \
         files in byte order (right)"
    );
    let v0 = poll_client(&s.search, &s.wakes, &before, "the first listing");

    for display in &gone {
        std::fs::remove_file(cwd.join(display))
            .unwrap_or_else(|e| panic!("failed to delete {display}: {e}"));
    }
    for display in &new {
        write_file(&cwd, display);
    }
    relist(&s.served);
    let read = read_raw_updates(
        &s.rx,
        &mut raw_list,
        "an update that ends after a non-empty change",
        changed_whole,
    );

    let frames: Vec<(bool, usize)> = read.iter().map(|raw| (raw.update.more, raw.body)).collect();
    let marked = frames.iter().filter(|(more, _)| *more).count();
    assert!(
        frames.len() >= 2 && marked == frames.len() - 1,
        "the change of {GONE_FILES} removals and {NEW_FILES} additions must come in at least 2 \
         `file_search` frames under a {SPLIT_FRAME}-byte bound, every one but the last marked \
         `more`; the frames read, as (more, body bytes), are {frames:?}"
    );
    let over: Vec<&(bool, usize)> = frames
        .iter()
        .filter(|(_, body)| *body > SPLIT_FRAME)
        .collect();
    assert!(
        over.is_empty(),
        "every `file_search` frame of the change must hold at most {SPLIT_FRAME} body bytes; \
         these, as (more, body bytes), hold more: {over:?}"
    );

    let mut kept_and_new = owned(&KEPT_FILES);
    kept_and_new.extend(new.iter().cloned());
    let after = listing(&cwd, &kept_and_new);
    assert_eq!(
        raw_list, after,
        "the raw connection's list after applying every frame's changes in order (left) must be \
         the kept and new files in byte order (right)"
    );
    let version = poll_client(&s.search, &s.wakes, &after, "the list after the change");
    assert_eq!(
        version,
        v0 + 1,
        "the client's version once it holds the changed list (left) must be one past its version \
         {v0} at the first listing (right): the frames are one update. Past it by the count of \
         frames read, {}, is a client that applied each frame as an update of its own",
        frames.len()
    );
    s.end();
}

/// C5. After a re-list that deletes files and creates others, the client's search publishes a
/// tree index that is the index of its list, a directory whose last file went among them, and
/// that shares the children of a directory the re-list left untouched with the version before,
/// rather than copying them.
#[test]
fn a_relist_that_removes_and_adds_files_applies_its_change_to_the_clients_index() {
    let (_dir, cwd) = project(&owned(&INDEX_BEFORE));
    let served = common::serve(
        common::config_in(cwd.clone(), common::DEFAULT_COLS, common::DEFAULT_ROWS),
        ServerOptions::default(),
    );
    let (wake, wakes) = common::wake_channel();
    let search = served.client.start_file_search(wake);
    let before = listing(&cwd, &owned(&INDEX_BEFORE));
    poll_client(&search, &wakes, &before, "the first listing");

    let (entries, old) = {
        let view = search.read();
        (view.entries.clone(), Arc::clone(&view.tree))
    };
    assert_eq!(
        displays_of(&entries),
        owned(&INDEX_BEFORE),
        "premise: the client's first listing (left) holds the files written (right)"
    );
    let mismatch = common::index_mismatch(&old, &entries);
    assert!(
        mismatch.is_none(),
        "premise: the client's tree index at its first listing is the index of its list: {}",
        mismatch.unwrap_or_default()
    );
    assert_eq!(
        old.children_of("keep").len(),
        2,
        "premise: keep/ has two children in the client's index before the re-list, so the \
         sharing check below compares two allocations rather than two empty slices; it has {:?}",
        old.children_of("keep")
    );

    for display in INDEX_GONE {
        std::fs::remove_file(cwd.join(display))
            .unwrap_or_else(|e| panic!("failed to delete {display}: {e}"));
    }
    for display in INDEX_NEW {
        write_file(&cwd, display);
    }
    relist(&served);
    let after = listing(&cwd, &owned(&INDEX_AFTER));
    poll_client(&search, &wakes, &after, "the list after the change");

    let (version, entries, tree) = {
        let view = search.read();
        (view.version, view.entries.clone(), Arc::clone(&view.tree))
    };
    let mismatch = common::index_mismatch(&tree, &entries);
    assert!(
        mismatch.is_none(),
        "after a re-list that removed {INDEX_GONE:?} and added {INDEX_NEW:?}, the client's \
         version {version} ({} entries) carries a tree index other than the index of its list: \
         {}",
        entries.len(),
        mismatch.unwrap_or_default()
    );
    let (before_keep, after_keep) = (old.children_of("keep"), tree.children_of("keep"));
    assert!(
        std::ptr::eq(before_keep, after_keep),
        "the re-list left keep/ untouched, so the client's version {version} must share keep/'s \
         children with its version before; they are at {:p} after and {:p} before \
         ({after_keep:?} against {before_keep:?}). Another address is a copy, as an index built \
         or cloned whole makes",
        after_keep.as_ptr(),
        before_keep.as_ptr()
    );

    drop(search);
    served.end();
}
