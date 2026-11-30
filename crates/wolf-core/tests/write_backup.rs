//! Real-Neovim tests of the backup a save takes: a write that fails partway leaves the file as
//! it was, with its inode, and its copy in the durable backup dir; a write that succeeds leaves
//! no copy and keeps the inode.
//!
//! Drives a REAL, hermetic Neovim, no mocks. Its own binary: it points the process-global
//! `WOLF_NVIM_BIN` at a wrapper script that limits the size of every file Neovim writes, and
//! ignores the `SIGXFSZ` that would kill it, so a large write fails partway.
//!
//! ## Premises about Neovim (measured against the pinned 0.12.6, not assumed)
//!
//! - Under `ulimit -f 64` with `SIGXFSZ` ignored, a write of about 268 KB over a small file fails
//!   `E514: Write error (file system full?)` on both platforms, whose shells count 64 blocks of
//!   512 or of 1024 bytes. With `'writebackup'` off it truncates the file, and with it on and
//!   `'backupcopy'` `yes` the file keeps its old text and inode.
//! - With `'backupdir'` ending `//`, a backup is named by the file's full path, `/` turned to
//!   `%`, and ends `%<file name>~`.
//! - The default `'backupskip'` skips files under `$TMPDIR`, where each test's file is.
//! - With the buffer's swap on, the limit trips first in the swap file and the write never
//!   starts, so the failing case turns the buffer's swap off.
//! - The limit and the ignored signal reach Neovim through the wrapper's `exec`.

mod common;

use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use common::{ch, ex_command, key, poll_until, type_str, FlushWaiter};
use wolf_core::{InputEvent, Key, WolfCore};

/// The size-limited wrapper, written once per binary.
static LIMITED_NVIM: OnceLock<PathBuf> = OnceLock::new();

/// Points `WOLF_NVIM_BIN` at a wrapper that runs the pinned Neovim under `ulimit -f 64`.
///
/// The variable is set inside the `get_or_init`, after `require_nvim_bin` published the pinned
/// binary there, so no test thread reads it mid-write and no later call resets it.
fn use_limited_nvim() {
    LIMITED_NVIM.get_or_init(|| {
        let real = common::require_nvim_bin();
        let real = real.to_str().expect("the pinned nvim's path must be UTF-8");
        assert!(
            !real.contains('\''),
            "the pinned nvim's path {real:?} holds a single quote, which the wrapper cannot quote"
        );
        let dir = tempfile::Builder::new()
            .prefix("wolf-limited-nvim")
            .tempdir()
            .expect("failed to create the wrapper's dir")
            .keep();
        let wrapper = dir.join("nvim");
        std::fs::write(
            &wrapper,
            format!("#!/bin/sh\nulimit -f 64\ntrap '' XFSZ\nexec '{real}' \"$@\"\n"),
        )
        .expect("failed to write the size-limited nvim wrapper");
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755))
            .expect("failed to make the wrapper executable");
        std::env::set_var("WOLF_NVIM_BIN", &wrapper);
        wrapper
    });
}

/// What the failing write puts in the buffer: 4400 lines of 60 `x`, over 64 blocks of either
/// size.
fn oversized_text() -> String {
    format!("{}\n", "x".repeat(60)).repeat(4400)
}

/// The text a file starts with.
const ORIGINAL: &str = "original\n";

/// The durable backup dir, `<state_dir>/backup`.
fn durable_backup_dir() -> PathBuf {
    common::hermetic_state_dir().join("backup")
}

/// The backup dir's entries whose names end `%<leaf>~`. A missing dir has none.
fn backups_of(leaf: &str) -> Vec<PathBuf> {
    let suffix = format!("%{leaf}~");
    std::fs::read_dir(durable_backup_dir())
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().ends_with(&suffix))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The file's inode.
fn inode(path: &Path) -> u64 {
    std::fs::metadata(path)
        .unwrap_or_else(|e| panic!("failed to stat {}: {e}", path.display()))
        .ino()
}

/// Every toast line's text, joined by newlines.
fn joined_toast(core: &WolfCore) -> String {
    core.read_snapshot()
        .toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Writes [`ORIGINAL`] to `<fresh cwd>/<leaf>`, starts a size-limited core there and opens it.
fn open_original(leaf: &str) -> (WolfCore, FlushWaiter, PathBuf) {
    use_limited_nvim();
    let cwd = common::fresh_cwd();
    let file = cwd.join(leaf);
    std::fs::write(&file, ORIGINAL)
        .unwrap_or_else(|e| panic!("failed to write {}: {e}", file.display()));
    let (core, waiter) = common::start_core_at(cwd);
    core.send_input(InputEvent::Open { path: file.clone() });
    (core, waiter, file)
}

/// A save that fails partway leaves the file's text and inode, and its copy in the backup dir.
#[test]
fn a_write_that_fails_partway_keeps_the_file_and_its_backup() {
    let leaf = "wolf-backup-failed.md";
    let (core, waiter, file) = open_original(leaf);
    let before = inode(&file);

    ex_command(&core, "setlocal noswapfile");
    core.send_input(InputEvent::Paste {
        text: oversized_text(),
    });
    core.send_input(InputEvent::Save);
    poll_until(
        &waiter,
        "the toast to show E514 after saving a write over the file-size limit. Another error \
         means the write failed elsewhere, such as E297 in a swap file; none means the write \
         succeeded, so the wrapper's limit never reached Neovim",
        || joined_toast(&core),
        |text| text.contains("E514"),
    );

    let text = std::fs::read_to_string(&file).unwrap_or_else(|e| format!("<unreadable: {e}>"));
    assert!(
        text == ORIGINAL,
        "a write that failed partway must leave the file as it was, {ORIGINAL:?}. It reads {} \
         bytes starting {:?}: Neovim wrote over the file with no backup to restore it from, as \
         with 'writebackup' off or the file matched by 'backupskip'",
        text.len(),
        text.chars().take(20).collect::<String>()
    );
    assert_eq!(
        inode(&file),
        before,
        "a write that failed partway must leave the file's inode, since the backup is a copy \
         and the file is written in place; a new inode means the file was renamed away"
    );

    let backups = backups_of(leaf);
    assert_eq!(
        backups.len(),
        1,
        "the backup dir {} must hold one copy ending %{leaf}~ after the failed write; it holds \
         {backups:?}. None means 'backupdir' does not point there, or no backup was taken",
        durable_backup_dir().display()
    );
    assert_eq!(
        std::fs::read_to_string(&backups[0]).ok().as_deref(),
        Some(ORIGINAL),
        "the backup {} must hold the file's text from before the write",
        backups[0].display()
    );
    let beside = file.with_file_name(format!("{leaf}~"));
    assert!(
        !beside.exists(),
        "no backup may land beside the file in the project, yet {} exists, so 'backupdir' \
         includes the file's own directory",
        beside.display()
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A save that succeeds leaves no backup and keeps the file's inode.
#[test]
fn a_successful_save_leaves_no_backup_and_keeps_the_inode() {
    let leaf = "wolf-backup-saved.md";
    let (core, waiter, file) = open_original(leaf);
    let before = inode(&file);

    core.send_input(ch('O'));
    type_str(&core, "edited");
    core.send_input(key(Key::Esc));
    core.send_input(InputEvent::Save);
    poll_until(
        &waiter,
        &format!(
            "{} to hold `edited` after Save; a timeout means the save never landed",
            file.display()
        ),
        || std::fs::read_to_string(&file).unwrap_or_else(|e| format!("<unreadable: {e}>")),
        |text| text.contains("edited"),
    );

    // The file holds the new text before Neovim deletes its copy, so read the backup dir only
    // after a probe, which runs once the :write has returned.
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let modified = common::probe_values(&core, &["&modified"], &probe_dir.path().join("probe.txt"));
    assert_eq!(
        modified[0], "0",
        "after Save the buffer must be unmodified; 1 means the :write failed"
    );

    let backups = backups_of(leaf);
    assert!(
        backups.is_empty(),
        "a save that succeeded must leave no backup, yet the backup dir holds {backups:?}, so \
         'backup' keeps each copy"
    );
    assert!(
        !file.with_file_name(format!("{leaf}~")).exists(),
        "a save that succeeded must leave no backup beside the file in the project"
    );
    assert_eq!(
        inode(&file),
        before,
        "a save must keep the file's inode, for its hard links, extended attributes and the \
         file watcher; a new inode means the backup renamed the file away and wrote a new one, \
         as 'backupcopy' auto does"
    );

    core.shutdown().expect("shutdown should be Ok");
}
