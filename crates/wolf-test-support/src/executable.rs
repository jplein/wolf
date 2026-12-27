//! Writing the scripts and binaries a test runs.

use std::fs::{File, OpenOptions, Permissions};
use std::io::{ErrorKind, Read};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::Path;
use std::process::Command;

use crate::unique_temp_dir;

/// Writes `contents` to `path` with mode `0o755`, so that a test, or the code under test, can
/// run it at once. Panics naming the step that failed.
///
/// A test writes every script or binary it runs this way, never with `std::fs::write` or
/// `std::fs::copy`. On Linux, `execve` fails with `ETXTBSY` while any process holds the file
/// open for writing, and a fork on another test thread holds a copy of every descriptor this
/// process has open until the child execs. So `contents` go to a scratch file first, and `cp`,
/// a child process, writes `path`: this process never opens `path` for writing, and `cp` has
/// exited when this returns.
pub fn write_executable(path: &Path, mut contents: impl Read) {
    let scratch = unique_temp_dir("wolf-executable");
    let staged = scratch.join("contents");
    let mut file = File::create(&staged)
        .unwrap_or_else(|e| panic!("failed to create {}: {e}", staged.display()));
    std::io::copy(&mut contents, &mut file)
        .unwrap_or_else(|e| panic!("failed to stage the contents of {}: {e}", path.display()));
    drop(file);
    let status = Command::new("cp")
        .arg(&staged)
        .arg(path)
        .status()
        .unwrap_or_else(|e| panic!("failed to start cp for {}: {e}", path.display()));
    assert!(
        status.success(),
        "cp {} {} exited {status}",
        staged.display(),
        path.display()
    );
    std::fs::set_permissions(path, Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("failed to make {} executable: {e}", path.display()));
    std::fs::remove_dir_all(&scratch)
        .unwrap_or_else(|e| panic!("failed to remove {}: {e}", scratch.display()));
}

/// The directory under [`std::env::temp_dir`] that holds the copies [`link_executable`] shares.
const SHARED_DIR: &str = "wolf-shared-executables";

/// Puts at `path` a hard link to the one copy of the executable `built` that every process
/// sharing [`std::env::temp_dir`] links, creating `path`'s directory. Panics naming the step
/// that failed.
///
/// A test that runs a built binary from a path of its own links it this way, so that the
/// binary's bytes are written once per temp dir and build, not once per test process:
/// cargo-nextest runs each test in a process of its own.
///
/// - The copy is named by `built`'s file name, device, inode, length and modification time, so
///   a rebuilt `built` gets a copy of its own.
/// - One process writes the copy, through [`write_executable`], while it holds a lock file, and
///   then renames it into place, so its name never shows a part of it.
/// - [`std::env::current_exe`] reports the path a program was started by, so a program started
///   by `path` sees what is beside `path`, as it would beside a copy of its own.
/// - The copy is shared, so never write through `path`: remove it and put another file there.
/// - Its metadata is shared too: each link any process makes or removes moves the change time
///   every link reports. A test whose subject is that metadata clones the binary through
///   `clone_executable` instead.
/// - Where `path` is on another filesystem than the temp dir, it writes a copy of its own there.
pub fn link_executable(path: &Path, built: &Path) {
    let dir = std::env::temp_dir().join(SHARED_DIR);
    std::fs::create_dir_all(&dir)
        .unwrap_or_else(|e| panic!("failed to create {}: {e}", dir.display()));
    let key = shared_name(built);
    if !dir.join(&key).exists() {
        write_shared_copy(&dir, &key, built);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", parent.display()));
    }
    match std::fs::hard_link(dir.join(&key), path) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::CrossesDevices => write_executable(path, open(built)),
        Err(e) => panic!(
            "failed to link {} to {key} in {}: {e}",
            path.display(),
            dir.display()
        ),
    }
}

/// Puts at `path` a copy-on-write clone of the executable `built`, a file with an inode of its
/// own, creating `path`'s directory. Panics naming the step that failed.
///
/// A test whose subject is the metadata of a binary it runs from a path of its own puts it there
/// this way, never through [`link_executable`], whose links share the metadata of one inode: the
/// change time of each moves whenever any process sharing the temp dir links or unlinks the
/// shared copy. The bundle whose metadata names wolf-core's per-version copy
/// (`specs/sessions.md#the-per-version-copy`) is such a subject.
///
/// `cp -c` makes the clone, so this process never opens `path` for writing, as for
/// [`write_executable`]. Where the filesystem cannot clone, `cp` writes a whole copy.
#[cfg(target_os = "macos")]
pub fn clone_executable(path: &Path, built: &Path) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", parent.display()));
    }
    let status = Command::new("cp")
        .arg("-c")
        .arg(built)
        .arg(path)
        .status()
        .unwrap_or_else(|e| panic!("failed to start cp -c for {}: {e}", path.display()));
    assert!(
        status.success(),
        "cp -c {} {} exited {status}",
        built.display(),
        path.display()
    );
}

/// The name of `built`'s shared copy, from its file name, device, inode, length and
/// modification time.
fn shared_name(built: &Path) -> String {
    let meta = std::fs::metadata(built)
        .unwrap_or_else(|e| panic!("failed to stat {}: {e}", built.display()));
    let name = built
        .file_name()
        .unwrap_or_else(|| panic!("{} names no file", built.display()))
        .to_string_lossy();
    format!(
        "{name}-{}-{}-{}-{}-{}",
        meta.dev(),
        meta.ino(),
        meta.len(),
        meta.mtime(),
        meta.mtime_nsec()
    )
}

/// Writes `dir/key`, a copy of `built`, unless another process has, holding `dir/key.lock`
/// meanwhile so that no other process writes it at the same time.
fn write_shared_copy(dir: &Path, key: &str, built: &Path) {
    let lock_path = dir.join(format!("{key}.lock"));
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .unwrap_or_else(|e| panic!("failed to open {}: {e}", lock_path.display()));
    lock.lock()
        .unwrap_or_else(|e| panic!("failed to lock {}: {e}", lock_path.display()));
    let shared = dir.join(key);
    if shared.exists() {
        return;
    }
    let partial = dir.join(format!("{key}.partial"));
    write_executable(&partial, open(built));
    std::fs::rename(&partial, &shared).unwrap_or_else(|e| {
        panic!(
            "failed to rename {} to {}: {e}",
            partial.display(),
            shared.display()
        )
    });
}

/// `path`, opened for reading. Panics naming it when it cannot be.
fn open(path: &Path) -> File {
    File::open(path).unwrap_or_else(|e| panic!("failed to open {}: {e}", path.display()))
}
