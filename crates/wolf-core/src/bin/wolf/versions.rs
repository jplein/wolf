//! The per-version copy of a bundle's resources a server runs from on macOS
//! (`specs/sessions.md#the-per-version-copy`), so that replacing the bundle leaves the files a
//! running server reads in place.
//!
//! The copy is `versions/<fingerprint>` under the state directory, a `clonefile` of the bundle's
//! `Contents/Resources`, named for the metadata of every entry under it. Each server holds a shared
//! `flock` on `versions/<fingerprint>.lock`, from before the bundle's `wolf` executes the copy's
//! until the server ends; the server that ends last, and a start that finds a copy no server
//! holds, removes it. Lock files are never deleted: a process may hold a lock on a file a remover
//! just unlinked, and a later starter would then lock a different file.

use std::ffi::{CString, OsString};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd as _, RawFd};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use wolf_core::state_dir;

use crate::server::{Parsed, COMMAND, VERSION_LOCK_FLAG};

/// The directory of the copies under the state directory.
const VERSIONS_DIR: &str = "versions";
/// The suffix of a copy's lock file.
const LOCK_SUFFIX: &str = ".lock";
/// The suffix of a copy being made.
const TMP_SUFFIX: &str = ".tmp";
/// The mode of the copies' directory: its owner's alone.
const PRIVATE_DIR_MODE: u32 = 0o700;
/// The mode of a lock file.
const LOCK_FILE_MODE: u32 = 0o600;

/// FNV-1a 64's offset basis, from its published definition.
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
/// FNV-1a 64's prime, from its published definition.
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// The shared lock on the copy a server runs from, held until it is dropped.
pub struct VersionLock {
    /// The lock file, whose descriptor holds the lock.
    file: File,
}

impl VersionLock {
    /// The lock file's descriptor.
    pub fn fd(&self) -> RawFd {
        self.file.as_raw_fd()
    }
}

/// When `exe` is a bundle's `<X>.app/Contents/Resources/bin/wolf`, makes or finds the copy of
/// its resources and executes the copy's `wolf` with `args` and the lock's descriptor, never
/// returning. `Ok` outside a bundle, and when the copy cannot be made, which is logged: the server
/// then runs from the bundle.
///
/// # Errors
///
/// When the state directory cannot be resolved, or the copy's `wolf` cannot be executed.
pub fn exec_copy_of_bundle(exe: &Path, args: &[OsString]) -> Result<(), String> {
    let Some(resources) = bundle_resources(exe) else {
        return Ok(());
    };
    let state = state_dir().ok_or("no state directory: set WOLF_STATE_DIR or HOME")?;
    let versions = state.join(VERSIONS_DIR);
    let held = fingerprint(resources).and_then(|fp| {
        let lock = hold_copy(resources, &versions, &fp)?;
        Ok((fp, lock))
    });
    let (fp, lock) = match held {
        Ok(held) => held,
        Err(e) => {
            eprintln!("wolf {COMMAND}: no per-version copy, running from the bundle: {e}");
            return Ok(());
        }
    };
    sweep(&versions, &fp);
    // SAFETY: the descriptor is the lock file's; clearing FD_CLOEXEC keeps it across the exec.
    if unsafe { libc::fcntl(lock.as_raw_fd(), libc::F_SETFD, 0) } != 0 {
        return Err(format!(
            "cannot hand the copy its lock: {}",
            io::Error::last_os_error()
        ));
    }
    let wolf = versions.join(&fp).join("bin").join("wolf");
    let e = Command::new(&wolf)
        .arg(COMMAND)
        .args(args)
        .arg(VERSION_LOCK_FLAG)
        .arg(lock.as_raw_fd().to_string())
        .exec();
    Err(format!("cannot run the copy {}: {e}", wolf.display()))
}

/// The lock a bundle's `wolf` handed this process in `--version-lock`, closed on `exec` again so
/// no Neovim or shell inherits it; `None` when none was handed.
///
/// # Errors
///
/// When the descriptor is not open.
pub fn take_lock(parsed: &Parsed) -> Result<Option<VersionLock>, String> {
    let Some(fd) = parsed.version_lock else {
        return Ok(None);
    };
    // SAFETY: fcntl takes no pointer, and fails on a descriptor that is not open.
    if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
        return Err(format!(
            "{VERSION_LOCK_FLAG} {fd}: {}",
            io::Error::last_os_error()
        ));
    }
    // SAFETY: the descriptor is open, and the bundle's `wolf` handed it to this process alone.
    let file = unsafe { File::from_raw_fd(fd) };
    Ok(Some(VersionLock { file }))
}

/// Releases `lock` and, when `exe` runs from a copy no other server holds, removes the copy.
pub fn release(lock: Option<VersionLock>, exe: &Path) {
    drop(lock);
    let Some(copy) = copy_of(exe) else {
        return;
    };
    remove_unused(&copy);
}

/// The copy `exe` runs from, `versions/<fingerprint>` when `exe` is its `bin/wolf`.
fn copy_of(exe: &Path) -> Option<PathBuf> {
    let copy = exe.parent()?.parent()?;
    let versions = fs::canonicalize(state_dir()?.join(VERSIONS_DIR)).ok()?;
    (copy.parent()? == versions).then(|| copy.to_path_buf())
}

/// Removes `copy` when no server holds its lock.
fn remove_unused(copy: &Path) {
    let Some(name) = copy.file_name() else {
        return;
    };
    let mut lock_name = name.to_os_string();
    lock_name.push(LOCK_SUFFIX);
    let Ok(lock) = open_lock(&copy.with_file_name(lock_name)) else {
        return;
    };
    if lock_exclusive_now(&lock) {
        remove_tree(copy);
    }
}

/// `exe`'s bundle's `Contents/Resources`, when `exe` is `<X>.app/Contents/Resources/bin/wolf`.
fn bundle_resources(exe: &Path) -> Option<&Path> {
    let bin = exe.parent()?;
    let resources = bin.parent()?;
    let contents = resources.parent()?;
    let app = contents.parent()?;
    let bundled = exe.file_name()? == "wolf"
        && bin.file_name()? == "bin"
        && resources.file_name()? == "Resources"
        && contents.file_name()? == "Contents"
        && app.extension()? == "app";
    bundled.then_some(resources)
}

/// FNV-1a 64, as 16 hex digits, over the sorted walk of `root`, symlinks not followed: each
/// entry's relative path, kind, size, inode, and modification and change times.
fn fingerprint(root: &Path) -> io::Result<String> {
    let mut hash = FNV_OFFSET_BASIS;
    walk(root, Path::new(""), &mut hash)?;
    Ok(format!("{hash:016x}"))
}

/// Feeds every entry under `root/relative` to `hash`, in name order, depth first.
fn walk(root: &Path, relative: &Path, hash: &mut u64) -> io::Result<()> {
    let mut names = fs::read_dir(root.join(relative))?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort();
    for name in names {
        let path = relative.join(name);
        let meta = fs::symlink_metadata(root.join(&path))?;
        let kind = if meta.file_type().is_symlink() {
            b'l'
        } else if meta.is_dir() {
            b'd'
        } else {
            b'f'
        };
        feed(hash, path.as_os_str().as_bytes());
        feed(hash, &[0, kind]);
        feed(hash, &meta.size().to_le_bytes());
        feed(hash, &meta.ino().to_le_bytes());
        for time in [
            meta.mtime(),
            meta.mtime_nsec(),
            meta.ctime(),
            meta.ctime_nsec(),
        ] {
            feed(hash, &time.to_le_bytes());
        }
        if kind == b'd' {
            walk(root, &path, hash)?;
        }
    }
    Ok(())
}

/// Feeds `bytes` to the FNV-1a hash `hash`.
fn feed(hash: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
}

/// Takes a shared lock on copy `fp` of `resources` in `versions`, making the copy first when it
/// is missing, and returns the lock file once it holds the lock with the copy present.
fn hold_copy(resources: &Path, versions: &Path, fp: &str) -> io::Result<File> {
    DirBuilder::new()
        .recursive(true)
        .mode(PRIVATE_DIR_MODE)
        .create(versions)?;
    let lock = open_lock(&versions.join(format!("{fp}{LOCK_SUFFIX}")))?;
    let copy = versions.join(fp);
    loop {
        flock(&lock, libc::LOCK_SH)?;
        if copy.is_dir() {
            return Ok(lock);
        }
        flock(&lock, libc::LOCK_EX)?;
        if !copy.is_dir() {
            let tmp = versions.join(format!("{fp}{TMP_SUFFIX}"));
            remove_tree(&tmp);
            clone(resources, &tmp)?;
            fs::rename(&tmp, &copy)?;
        }
    }
}

/// Clones the tree `from` to `to` copy-on-write.
fn clone(from: &Path, to: &Path) -> io::Result<()> {
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both paths are NUL-terminated and outlive the call.
    if unsafe { libc::clonefile(from.as_ptr(), to.as_ptr(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Removes every copy in `versions` but `keep` whose lock no server holds, and its leftover.
fn sweep(versions: &Path, keep: &str) {
    let Ok(entries) = fs::read_dir(versions) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(fp) = name.to_str().and_then(|n| n.strip_suffix(LOCK_SUFFIX)) else {
            continue;
        };
        if fp == keep {
            continue;
        }
        let Ok(lock) = open_lock(&entry.path()) else {
            continue;
        };
        if lock_exclusive_now(&lock) {
            remove_tree(&versions.join(fp));
            remove_tree(&versions.join(format!("{fp}{TMP_SUFFIX}")));
        }
    }
}

/// Opens the lock file `path`, creating it.
fn open_lock(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(LOCK_FILE_MODE)
        .open(path)
}

/// Takes `operation`, a `flock` lock, on `file`, waiting for it.
fn flock(file: &File, operation: libc::c_int) -> io::Result<()> {
    loop {
        // SAFETY: the descriptor is the open file's.
        if unsafe { libc::flock(file.as_raw_fd(), operation) } == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

/// Whether an exclusive lock on `file` could be taken at once; it is then held until `file` is
/// dropped.
fn lock_exclusive_now(file: &File) -> bool {
    flock(file, libc::LOCK_EX | libc::LOCK_NB).is_ok()
}

/// Removes the tree `path`, logging any failure but its absence.
fn remove_tree(path: &Path) {
    if let Err(e) = fs::remove_dir_all(path) {
        if e.kind() != io::ErrorKind::NotFound {
            eprintln!("wolf {COMMAND}: cannot remove {}: {e}", path.display());
        }
    }
}
