//! Integration test of the database connection a core's recency stores share: a started core
//! holds one connection to `wolf.sqlite` for its `MruStore`, `RecentDirs` and `CommandMru`, and
//! each of them still records and reads back through it.
//!
//! Drives a real, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`).
//!
//! ## Why this lives in its own binary
//!
//! The test counts the process's descriptors on the binary's hermetic `WOLF_STATE_DIR`'s
//! `wolf.sqlite`, which every core of the process opens. libtest runs a binary's tests on
//! parallel threads of one process, so a neighbour's core would add its own.
//!
//! ## Premises about the components
//!
//! - SQLite's unix VFS holds one descriptor on the main database file per open connection, so
//!   the count of descriptors on `wolf.sqlite` is the count of connections. Measured on Linux
//!   through the bundled `rusqlite`: opening `MruStore`, `RecentDirs` and `CommandMru` each with
//!   its own `open` on one directory left 1, 2 and then 3 descriptors on the file.
//! - The VFS keeps a closed connection's descriptor open while another connection holds a lock
//!   on the file (the same probe still counted 3 after dropping one store), so the count never
//!   undercounts the connections a core opened.
//! - The `-wal` and `-shm` files have names of their own and are not counted.
//! - Linux names each descriptor's file in `/proc/self/fd`; macOS lists a process's descriptors
//!   in `/dev/fd` and gives each one's path through `fcntl(F_GETPATH)`. Both give the resolved
//!   path, so the file's path is canonicalized before the comparison.

mod common;

use std::path::{Path, PathBuf};

use common::poll_until;

/// The document the core opens, which records it into the file MRU.
const DOC: &str = "# Store connection\n\nstoreconnectionbody\n";

/// The palette key the test records, which nothing else in Wolf records.
const COMMAND_KEY: &str = "store-connection-check";

/// The database file of the hermetic state dir, canonical.
fn state_db() -> PathBuf {
    let path = common::hermetic_state_dir().join("wolf.sqlite");
    std::fs::canonicalize(&path)
        .unwrap_or_else(|e| panic!("{} must exist once a core started: {e}", path.display()))
}

/// The path of the file each open descriptor of this process names, read from `/proc/self/fd`.
#[cfg(target_os = "linux")]
fn descriptor_paths() -> Vec<PathBuf> {
    std::fs::read_dir("/proc/self/fd")
        .expect("failed to list /proc/self/fd")
        .filter_map(|entry| std::fs::read_link(entry.ok()?.path()).ok())
        .collect()
}

/// The path of the file each open descriptor of this process names, through `F_GETPATH`.
#[cfg(target_os = "macos")]
fn descriptor_paths() -> Vec<PathBuf> {
    use std::ffi::CStr;
    use std::os::unix::ffi::OsStrExt;

    let path_max = usize::try_from(libc::PATH_MAX).expect("PATH_MAX is positive");
    let fds: Vec<libc::c_int> = std::fs::read_dir("/dev/fd")
        .expect("failed to list /dev/fd")
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .collect();
    fds.into_iter()
        .filter_map(|fd| {
            let mut buf = vec![0u8; path_max];
            // SAFETY: `buf` holds `PATH_MAX` bytes, the room `F_GETPATH` requires.
            let rc = unsafe { libc::fcntl(fd, libc::F_GETPATH, buf.as_mut_ptr()) };
            // A descriptor that closed since the listing, or names no file, is skipped.
            if rc == -1 {
                return None;
            }
            let path = CStr::from_bytes_until_nul(&buf).ok()?;
            Some(PathBuf::from(std::ffi::OsStr::from_bytes(path.to_bytes())))
        })
        .collect()
}

/// The canonical form of `path`, or `path` as given when it cannot be resolved.
fn canonical_or_given(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A core's `MruStore`, `RecentDirs` and `CommandMru` each record and read back, and the core
/// holds one descriptor, so one connection, on `wolf.sqlite`.
#[test]
fn a_core_keeps_its_stores_on_one_connection() {
    let (core, waiter, file) = common::start_core_with_temp_md(DOC);
    let opened = std::fs::canonicalize(file.path()).expect("failed to canonicalize the document");

    poll_until(
        &waiter,
        "mru_recent() to hold the opened document; never means the file MRU does not record \
         or read back through the core's connection",
        || {
            core.mru_recent()
                .into_iter()
                .map(|entry| canonical_or_given(&entry.path))
                .collect::<Vec<_>>()
        },
        |recent| recent.contains(&opened),
    );

    let dir = tempfile::tempdir().expect("failed to create the recorded dir");
    let dir_path = std::fs::canonicalize(dir.path()).expect("failed to canonicalize the dir");
    core.record_recent_dir(&dir_path);
    let recent_dirs = core.recent_dirs();
    assert_eq!(
        recent_dirs.first(),
        Some(&dir_path),
        "recent_dirs() must start with the directory just recorded; got {recent_dirs:?}, so \
         RecentDirs does not record or read back through the core's connection"
    );

    let commands = core.command_mru();
    commands.record(COMMAND_KEY);
    let recent_commands = commands.recent();
    assert_eq!(
        recent_commands.first().map(String::as_str),
        Some(COMMAND_KEY),
        "command_mru().recent() must start with the key just recorded; got \
         {recent_commands:?}, so CommandMru does not record or read back through the core's \
         connection, as when its table was never created on it"
    );

    let db = state_db();
    let paths = descriptor_paths();
    let on_db = paths.iter().filter(|path| **path == db).count();
    let db_files: Vec<&PathBuf> = paths
        .iter()
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("wolf.sqlite"))
        })
        .collect();

    core.shutdown().expect("shutdown should be Ok");

    assert_eq!(
        on_db,
        1,
        "a started core must hold exactly one descriptor on {}, the one connection its stores \
         share. More means stores open connections of their own, one each when none is shared; \
         none means the listed paths are not compared in the form the database's path takes. \
         Descriptors on wolf.sqlite and its sidecars: {db_files:?}",
        db.display()
    );
}
