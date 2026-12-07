//! Writing the scripts and binaries a test runs.

use std::fs::{File, Permissions};
use std::io::Read;
use std::os::unix::fs::PermissionsExt as _;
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
