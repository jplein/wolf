//! The git rule of `specs/project-files.md#1-the-git-rule`: the files a root in a git working
//! tree lists, read with `gix`, which runs no `git`.
//!
//! [`discover`] finds the repository a root lies in, and [`list`] hands each candidate path of
//! the root to its caller: every index entry under the root, then every untracked file no ignore
//! rule matches, then the same for each submodule and untracked nested repository below the root.
//! A candidate is not yet a listed file: `files.rs` drops what the excluded names,
//! `is_listable_file` and its dedup set drop, as it does for the walk.
//!
//! [`list`] also returns the stamps of the files whose change can change the list, which the
//! file-search watcher polls ([`FileStamp`]).

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use gix::bstr::{BStr, BString, ByteSlice};
use gix::dir::walk::{Action, Delegate, EmissionMode};
use gix::dir::{entry, EntryRef};

/// What one file looked like on disk when it was stamped: its inode, size and modification
/// time. Two stamps of a file differ when it was rewritten, which is how git updates its index,
/// `HEAD` and the ignore files, so a differing stamp is a change to what the git rule lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct FileStamp {
    /// The file's inode number.
    inode: u64,
    /// The file's size in bytes.
    size: u64,
    /// The file's modification time, seconds and nanoseconds since the epoch.
    modified: (i64, i64),
}

impl FileStamp {
    /// The stamp of the file at `path`, following a symlink, or `None` when it cannot be read,
    /// as for a missing file.
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Self {
            inode: meta.ino(),
            size: meta.size(),
            modified: (meta.mtime(), meta.mtime_nsec()),
        })
    }
}

/// A root that lies in a git working tree: the repository, the root's path relative to the top
/// of its working tree, and the top in the root's own form.
pub(crate) struct GitRoot {
    /// The repository whose working tree holds the root.
    repo: gix::Repository,
    /// The root relative to `top`, empty when the root is the top.
    prefix: PathBuf,
    /// The top of the working tree, as an ancestor of the root.
    top: PathBuf,
}

/// Why a git listing stopped.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ListError {
    /// `gix` could not read a repository.
    #[error("{0}")]
    Gix(gix::Error),
    /// The search was cancelled.
    #[error("cancelled")]
    Cancelled,
}

impl From<gix::Error> for ListError {
    fn from(err: gix::Error) -> Self {
        Self::Gix(err)
    }
}

/// The repository whose working tree holds `root`, found as git finds it, in `root` and each
/// directory above it. `None` when there is none, when it is bare, or when `root` does not lie
/// under its working tree, all of which leave `root` to the walk.
pub(crate) fn discover(root: &Path) -> Option<GitRoot> {
    let repo = gix::discover(root).ok()?;
    let workdir = repo.workdir()?;
    let prefix = match root.strip_prefix(workdir) {
        Ok(prefix) => prefix.to_path_buf(),
        Err(_) => {
            let workdir = std::fs::canonicalize(workdir).ok()?;
            let root = std::fs::canonicalize(root).ok()?;
            root.strip_prefix(workdir).ok()?.to_path_buf()
        }
    };
    let top = root
        .ancestors()
        .nth(prefix.components().count())?
        .to_path_buf();
    Some(GitRoot { repo, prefix, top })
}

/// Lists `git`'s root, `root`, by the git rule, handing each candidate to `emit` as an absolute
/// path under `root`. Returns the stamps of the files a re-listing watches, each taken before the
/// repository it belongs to was read: each repository's index, `HEAD` and `info/exclude`, and the
/// `.gitignore` of each directory from the top of the working tree down to `root`'s parent.
///
/// `cancel` stops the listing between candidates and interrupts a directory walk, which then
/// returns [`ListError::Cancelled`]. A repository below `root` that cannot be opened fails the
/// whole listing.
pub(crate) fn list(
    git: GitRoot,
    root: &Path,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(PathBuf),
) -> Result<Vec<(PathBuf, Option<FileStamp>)>, ListError> {
    let GitRoot { repo, prefix, top } = git;
    let mut stamps = Vec::new();
    for dir in root.ancestors().skip(1).take(prefix.components().count()) {
        stamp(&mut stamps, dir.join(".gitignore"));
    }

    let mut repos = VecDeque::new();
    list_repository(repo, &top, &prefix, cancel, &mut stamps, &mut repos, emit)?;
    while let Some(dir) = repos.pop_front() {
        if cancel.load(Ordering::SeqCst) {
            return Err(ListError::Cancelled);
        }
        if dir.join(".git").exists() {
            let nested = gix::open(&dir)?;
            list_repository(
                nested,
                &dir,
                Path::new(""),
                cancel,
                &mut stamps,
                &mut repos,
                emit,
            )?;
        }
    }
    Ok(stamps)
}

/// Records `path`'s current stamp in `stamps`.
fn stamp(stamps: &mut Vec<(PathBuf, Option<FileStamp>)>, path: PathBuf) {
    let now = FileStamp::of(&path);
    stamps.push((path, now));
}

/// Lists one repository whose working tree's top is `top`, below `prefix`: its index entries,
/// then its untracked files no ignore rule matches. Submodules and untracked repositories are
/// pushed onto `repos` for the caller to list.
fn list_repository(
    mut repo: gix::Repository,
    top: &Path,
    prefix: &Path,
    cancel: &AtomicBool,
    stamps: &mut Vec<(PathBuf, Option<FileStamp>)>,
    repos: &mut VecDeque<PathBuf>,
    emit: &mut dyn FnMut(PathBuf),
) -> Result<(), ListError> {
    stamp(stamps, repo.index_path());
    stamp(stamps, repo.git_dir().join("HEAD"));
    stamp(stamps, repo.common_dir().join("info").join("exclude"));
    skip_unreadable_excludes_file(&mut repo)?;

    let prefix_bytes: BString = prefix.as_os_str().as_bytes().into();
    let index = repo.index_or_empty()?;
    for entry in index.entries() {
        if cancel.load(Ordering::SeqCst) {
            return Err(ListError::Cancelled);
        }
        let path = entry.path(&index);
        if !under_prefix(path, prefix_bytes.as_ref()) {
            continue;
        }
        let abs = top.join(OsStr::from_bytes(path));
        if entry.mode.is_submodule() {
            repos.push_back(abs);
        } else if !entry.mode.is_sparse() {
            emit(abs);
        }
    }

    let options = repo
        .dirwalk_options()?
        .emit_untracked(EmissionMode::Matching)
        .emit_ignored(None)
        .emit_tracked(false)
        .recurse_repositories(false)
        .emit_empty_directories(false);
    let mut patterns = Vec::new();
    if !prefix_bytes.is_empty() {
        let mut pattern = BString::from(":(top,literal)");
        pattern.extend_from_slice(&prefix_bytes);
        patterns.push(pattern);
    }
    let mut delegate = Untracked {
        top,
        cancel,
        repos,
        emit,
    };
    repo.dirwalk(&index, patterns, cancel, options, &mut delegate)
        .map_err(|err| {
            if cancel.load(Ordering::SeqCst) {
                ListError::Cancelled
            } else {
                ListError::Gix(err)
            }
        })?;
    if cancel.load(Ordering::SeqCst) {
        return Err(ListError::Cancelled);
    }
    Ok(())
}

/// Makes `repo` read no global excludes file when the one git would read exists but cannot be
/// read, as git does, which warns and lists on; `gix` would fail the whole listing instead.
/// The file is `core.excludesFile`, else `git/ignore` under `$XDG_CONFIG_HOME` or `~/.config`.
fn skip_unreadable_excludes_file(repo: &mut gix::Repository) -> Result<(), ListError> {
    let configured = repo.config_snapshot().trusted_path("core.excludesFile")?;
    let file = configured.or_else(|| {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| gix::path::env::home_dir().map(|home| home.join(".config")))
            .map(|base| base.join("git").join("ignore"))
    });
    let Some(file) = file else {
        return Ok(());
    };
    match std::fs::File::open(&file) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            tracing::debug!(file = %file.display(), %err, "excludes file unreadable; skipping it");
            let mut config = repo.config_snapshot_mut();
            config.set_value(&gix::config::tree::Core::EXCLUDES_FILE, "/dev/null")?;
            config.commit()?;
        }
        _ => {}
    }
    Ok(())
}

/// `true` when the repository-relative `path` lies under `prefix`, which is empty for the top.
fn under_prefix(path: &BStr, prefix: &BStr) -> bool {
    prefix.is_empty()
        || (path.starts_with(prefix) && path.get(prefix.len()).is_none_or(|&b| b == b'/'))
}

/// The directory walk's delegate: an untracked file or symlink is a candidate, and an untracked
/// repository or directory is queued for [`list`] to open.
struct Untracked<'a> {
    /// The top of the walked repository's working tree.
    top: &'a Path,
    /// The search's cancel flag.
    cancel: &'a AtomicBool,
    /// The queue of repositories to list.
    repos: &'a mut VecDeque<PathBuf>,
    /// The listing's candidate sink.
    emit: &'a mut dyn FnMut(PathBuf),
}

impl Delegate for Untracked<'_> {
    fn emit(&mut self, entry: EntryRef<'_>, _collapsed: Option<entry::Status>) -> Action {
        if self.cancel.load(Ordering::SeqCst) {
            return Action::Break(());
        }
        let path = self.top.join(OsStr::from_bytes(entry.rela_path.as_bytes()));
        match entry.disk_kind {
            Some(entry::Kind::File | entry::Kind::Symlink) => (self.emit)(path),
            Some(entry::Kind::Repository | entry::Kind::Directory) => self.repos.push_back(path),
            Some(entry::Kind::Untrackable) | None => {}
        }
        Action::Continue(())
    }
}
