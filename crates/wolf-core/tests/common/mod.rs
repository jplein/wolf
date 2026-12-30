//! Shared helpers for `wolf-core` integration tests.
//!
//! These tests drive a real, hermetic Neovim process (no mocks). The helpers the wolf-ffi and
//! wolf-gnome tests share live in the `wolf_test_support` crate and are re-exported here: the
//! nvim, `init.lua` and runfile resolution, the temp cwd and the hermetic `WOLF_STATE_DIR`,
//! [`config`] and [`config_in`], [`FlushWaiter`] and the wake channels, [`start_core_sized`],
//! [`start_served_sized`], the terminal-session helpers, and [`write_executable`], through which a
//! test writes each script or binary it runs. [`require_nvim_bin`] panics when no pinned Neovim
//! resolves, because these test bodies handle no skip.
//!
//! The helpers defined below are wolf-core's own: [`poll_until`] and [`poll_layout`],
//! [`short_tempdir`], the temp
//! `.md` files, the `start_core_with_*` starters and their `start_served_*` twins,
//! [`open_conflicted_note`], the input
//! constructors, [`ex_command`], [`insert_text`], [`self_sigkill`], [`probe_values`] and
//! [`shipped_en_spell_file`], the notification counter [`count_notifications`] and
//! [`notification_count`], the terminal extras built on the shared session helpers, the pane-model
//! steps from [`Panes`] to [`sync_settle`], the edit-in-place helpers from [`pane_edit_mode`]
//! to [`first_pane`], [`feed`], the unit-table hold [`HOLD`] and [`RELEASE`], the search-line
//! fixtures from [`HEADING`] to [`recorded_refits`], the saved-state
//! helpers from [`STORE_FLUSH`] to [`leaf_index`], [`thread_names`] and
//! [`child_labels`], the session helpers from [`Served`] to [`poll_replica_states_match`], among
//! them the tests' own applier of a file-search change [`apply_raw_change`] and the check of a
//! file search's tree index [`index_mismatch`], and the session server processes from
//! [`enter_server_base`] to [`write_marked_init_lua`].
//!
//! A helper that drives a core takes any [`CoreApi`], so one test body runs in process, on a
//! [`WolfCore`], and through a session server, on a [`SessionClient`]: a `start_served_*` starter
//! starts the second with [`SessionClient::start_in_process`] under the binary's throwaway
//! `WOLF_STATE_DIR`, and the server ends with its client.

#![allow(dead_code, unused_imports)] // Not every helper is used by every test binary.

use std::collections::BTreeSet;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use wolf_core::app_state::Tab;
use wolf_core::session::protocol::{
    Attach, ClientMessage, Hello, HelloReply, ServerMessage, PROTOCOL_VERSION,
};
use wolf_core::session::{end_session, identify, registry, wire};
use wolf_core::tree::TreeIndex;
use wolf_core::{
    AppStateStore, ClientOptions, CoreApi, CoreConfig, EditMode, FileEntry, InputEvent, Key,
    KeyEvent, PaneId, PaneLayout, PaneOp, ServerOptions, SessionClient, SessionId, SessionServer,
    Snapshot, SplitOrientation, TerminalCommand, TerminalFrame, TerminalId, TerminalTarget,
    WolfCore,
};

pub use wolf_test_support::{
    config, config_in, deescape, frame_of, frame_text, fresh_cwd, hermetic_state_dir,
    init_lua_path, open_session, pin_default_shell, poll_frame, recording_wake_channel,
    require_nvim_bin, resolve_test_runfile, rg_bin_or_skip, sh_script, start_core_sized,
    start_served_sized, unique_temp_dir, wait_for_text, wake_channel, write_executable,
    FlushWaiter, WakeLog, DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT, POLL_INTERVAL,
};

/// Re-runs `observe` every [`POLL_INTERVAL`] until `done` accepts what it returned, and returns
/// that value. Panics with `desc` and the last observed value after [`FLUSH_TIMEOUT`].
///
/// A test polls because one `wait_for_flush` can return on a frame that is not its input's:
/// Neovim's markdown ftplugin starts treesitter, and a parse that outlasts its budget finishes
/// through `vim.schedule` and redraws later with no input at all.
///
/// `observe` reads into owned values, so no snapshot read guard outlives it: read the snapshot
/// inside the closure (`|| f(&core.read_snapshot())`). A guard held across a blocking core call
/// such as `list_buffers()`, or across the drain and sleep, stalls the redraw handler's publish
/// and, while a toast shows, the input pump's dismissal and every input and turn behind it.
///
/// It drains `waiter` between tries, so a test that asserts a wake afterward with
/// [`FlushWaiter::wait_for_wake`] cannot use it; `nvim_liveness.rs` keeps a non-draining loop.
pub fn poll_until<T: std::fmt::Debug>(
    waiter: &FlushWaiter,
    desc: &str,
    mut observe: impl FnMut() -> T,
    done: impl Fn(&T) -> bool,
) -> T {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let seen = observe();
        if done(&seen) {
            return seen;
        }
        if Instant::now() >= deadline {
            panic!("timed out after {FLUSH_TIMEOUT:?} waiting for {desc}; last observed: {seen:?}");
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Polls core's pane model until `done` accepts the layout it publishes, and returns that layout.
/// Panics as [`poll_until`] does.
///
/// Each try calls [`CoreApi::sync_panes`] before [`CoreApi::pane_layout`], as a front-end's wake
/// does, so the model takes the layout intents: a test that polls with it never calls
/// `drain_intents`.
pub fn poll_layout<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    desc: &str,
    done: impl Fn(&PaneLayout) -> bool,
) -> Arc<PaneLayout> {
    poll_until(
        waiter,
        desc,
        || {
            core.sync_panes();
            core.pane_layout()
        },
        |layout| done(layout),
    )
}

/// Neovim's `BASENAMELEN` (`NAME_MAX - 5`): the byte length a `//`-style swap name is
/// cut to before `.swp` is appended, so a cut name is 254 bytes long.
///
/// The `//`-style name is the file's full path with every `/` turned into `%`, one
/// byte for one byte, so it passes this limit exactly when the full path does. Mirrors
/// `SWAP_NAME_MAX` in `runtime/nvim/init.lua`, which gives such a file no swap at all.
pub const SWAP_NAME_MAX: usize = 250;

/// The prefix of the dir [`short_tempdir`] creates under its root.
const SHORT_TEMP_PREFIX: &str = "wolf-";

/// The random characters `tempfile` appends to [`SHORT_TEMP_PREFIX`], set explicitly so
/// [`SHORT_TEMP_ROOT_MAX`]'s arithmetic does not rest on `tempfile`'s default.
const SHORT_TEMP_RAND_LEN: usize = 6;

/// Bytes reserved below a [`short_tempdir`] for `/<fixture name>`.
///
/// Every swap-bearing fixture its callers place directly in it fits: the longest is the
/// restarted startup buffer's `/Untitled 2.md` (14 bytes). A test that needs a longer name
/// there must raise this, which shortens [`SHORT_TEMP_ROOT_MAX`] by the same amount.
pub const SHORT_FIXTURE_NAME_MAX: usize = 16;

/// Longest canonical temp root, in bytes, that [`short_tempdir`] accepts.
///
/// A fixture there has the full path `<root>/wolf-XXXXXX/<name>`, which must stay within
/// [`SWAP_NAME_MAX`] (250) for the file to keep a real swap file. So the root gets what is
/// left after `/wolf-XXXXXX` (12 bytes) and [`SHORT_FIXTURE_NAME_MAX`] (16): 222 bytes. A
/// fixed small cap would refuse a deep but adequate root, such as Bazel's `TEST_TMPDIR`
/// under a sandboxed worker whose `/tmp` is not writable, leaving no usable candidate.
pub const SHORT_TEMP_ROOT_MAX: usize =
    SWAP_NAME_MAX - (1 + SHORT_TEMP_PREFIX.len() + SHORT_TEMP_RAND_LEN) - SHORT_FIXTURE_NAME_MAX;

/// An owned temp dir, canonicalized, under a root of at most
/// [`SHORT_TEMP_ROOT_MAX`] bytes. Returned with its guard.
///
/// Use it as the cwd of any test that needs a fixture to HAVE a swap file, and keep each
/// such fixture's `/<name>` within [`SHORT_FIXTURE_NAME_MAX`]. The OS temp dir is used
/// when its canonical form is short enough; otherwise `/tmp`. A deep `TMPDIR` (a nested
/// `nix develop`'s, a sandboxed worker's) would otherwise push every fixture past
/// [`SWAP_NAME_MAX`], where Wolf gives the buffer no swap file at all, and a swap-recovery
/// test would fail for a reason that has nothing to do with recovery.
///
/// Canonical because nvim names buffers and swaps by the resolved path (macOS
/// `/tmp` → `/private/tmp`). Panics, naming every candidate and why it was
/// refused, when neither root is usable: a skip would read as a pass.
pub fn short_tempdir() -> (tempfile::TempDir, PathBuf) {
    let candidates = [std::env::temp_dir(), PathBuf::from("/tmp")];
    let mut refusals: Vec<String> = Vec::new();
    for candidate in &candidates {
        let root = match std::fs::canonicalize(candidate) {
            Ok(root) => root,
            Err(e) => {
                refusals.push(format!("{}: cannot canonicalize: {e}", candidate.display()));
                continue;
            }
        };
        let len = root.as_os_str().len();
        if len > SHORT_TEMP_ROOT_MAX {
            refusals.push(format!(
                "{} (canonical {}): {len} bytes, over {SHORT_TEMP_ROOT_MAX}",
                candidate.display(),
                root.display()
            ));
            continue;
        }
        let made = tempfile::Builder::new()
            .prefix(SHORT_TEMP_PREFIX)
            .rand_bytes(SHORT_TEMP_RAND_LEN)
            .tempdir_in(&root);
        let dir = match made {
            Ok(dir) => dir,
            Err(e) => {
                refusals.push(format!("{}: cannot create a temp dir: {e}", root.display()));
                continue;
            }
        };
        let cwd = std::fs::canonicalize(dir.path()).expect("failed to canonicalize short temp dir");
        return (dir, cwd);
    }
    panic!(
        "no short temp root is usable, so a fixture's swap name would pass Neovim's \
         {SWAP_NAME_MAX}-byte limit and Wolf would give it no swap file. A root must be at most \
         {SHORT_TEMP_ROOT_MAX} bytes canonical and writable. Tried, in order: {refusals:?}. \
         Point TMPDIR at a shorter writable directory or make /tmp writable."
    );
}

/// Writes `content` to a fresh temp file with a `.md` extension and returns it.
/// The returned `NamedTempFile` keeps the file alive for the test's duration.
pub fn temp_md(content: &str) -> tempfile::NamedTempFile {
    let mut f = tempfile::Builder::new()
        .prefix("wolf-test-")
        .suffix(".md")
        .tempfile()
        .expect("failed to create temp .md file");
    f.write_all(content.as_bytes())
        .expect("failed to write temp .md content");
    f.flush().expect("failed to flush temp .md content");
    f
}

/// Allocates a path for a not-yet-existing `.md` file (for SaveAs). The file is
/// NOT created on disk; the directory guard keeps the parent alive.
pub fn temp_md_path() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let path = dir.path().join("wolf-saveas.md");
    (dir, path)
}

/// Starts a `WolfCore` at default grid size and opens a temp `.md` containing
/// `content`; [`start_core_with_temp_md_sized`] says what it waits for.
///
/// Returns the live core, its flush waiter, and the temp file (kept alive).
pub fn start_core_with_temp_md(content: &str) -> (WolfCore, FlushWaiter, tempfile::NamedTempFile) {
    start_core_with_temp_md_sized(content, DEFAULT_COLS, DEFAULT_ROWS)
}

/// Like [`start_core_with_temp_md`] but with an explicit grid size.
///
/// Returns once the snapshot's `current_file` is the opened file, a redraw frame has landed
/// after a post-startup `seq` baseline, and, when `content`'s first line has text, row 0 of the
/// active grid shows text, so the grid, cursor and viewport show the file. Panics naming the
/// path after [`FLUSH_TIMEOUT`].
///
/// `seq` alone is not enough: a frame from work nvim schedules later, such as treesitter's
/// asynchronous parse of the startup buffer, can land after the baseline and before the `:edit`.
/// `current_file` alone is not enough: it is notified during `:edit`, before the open's frame.
/// A blank first line gets no text check, because an empty file draws exactly like the empty
/// startup buffer, so nothing a test reads differs.
///
/// It fences off no frame that lands after it returns: a late redraw can satisfy any later single
/// `wait_for_flush`, so a test that waits for its own input must poll for the state it expects
/// with [`poll_until`].
pub fn start_core_with_temp_md_sized(
    content: &str,
    cols: u16,
    rows: u16,
) -> (WolfCore, FlushWaiter, tempfile::NamedTempFile) {
    let file = temp_md(content);
    let (wake, waiter) = wake_channel();
    let core = WolfCore::start(config(cols, rows), wake)
        .expect("WolfCore::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    open_temp_md(core, waiter, file, content)
}

/// [`start_core_with_temp_md`] through a session server: a [`SessionClient`] started with
/// [`SessionClient::start_in_process`], waiting for what [`start_core_with_temp_md_sized`] waits
/// for.
pub fn start_served_with_temp_md(
    content: &str,
) -> (SessionClient, FlushWaiter, tempfile::NamedTempFile) {
    start_served_with_temp_md_sized(content, DEFAULT_COLS, DEFAULT_ROWS)
}

/// [`start_core_with_temp_md_sized`] through a session server, as
/// [`start_served_with_temp_md`].
pub fn start_served_with_temp_md_sized(
    content: &str,
    cols: u16,
    rows: u16,
) -> (SessionClient, FlushWaiter, tempfile::NamedTempFile) {
    let file = temp_md(content);
    let (wake, waiter) = wake_channel();
    let client =
        SessionClient::start_in_process(config(cols, rows), wake, ClientOptions::default())
            .expect("SessionClient::start_in_process failed (is WOLF_NVIM_BIN a valid nvim?)");
    open_temp_md(client, waiter, file, content)
}

/// Waits for `core`'s first flush, opens `file`, which holds `content`, and waits for it as
/// [`start_core_with_temp_md_sized`] says.
fn open_temp_md<C: CoreApi>(
    core: C,
    waiter: FlushWaiter,
    file: tempfile::NamedTempFile,
    content: &str,
) -> (C, FlushWaiter, tempfile::NamedTempFile) {
    // The attach flush lands during the start, so this keys on the absolute seq >= 1; an
    // advance-based wait would baseline at 1 and block forever.
    waiter.wait_for_initial_flush(&core, FLUSH_TIMEOUT);

    // nvim flushes what it has drawn before answering a request, so the baseline fences off
    // those startup frames, but not a frame from work nvim schedules later.
    assert!(
        !core.list_buffers().is_empty(),
        "the startup barrier request (getbufinfo) failed: list_buffers() answered with an empty \
         list, where a live Neovim lists at least its startup buffer, so the baseline taken after \
         it would not fence off late startup frames"
    );
    let baseline = core.read_snapshot().seq;

    core.send_input(InputEvent::Open {
        path: file.path().to_path_buf(),
    });
    let expect_text = content.lines().next().is_some_and(|l| !l.trim().is_empty());
    waiter.wait_for_open(&core, file.path(), baseline, expect_text, FLUSH_TIMEOUT);

    (core, waiter, file)
}

// --- A modified buffer whose file changed on disk ---------------------------

/// What `note.txt` holds when [`open_conflicted_note`] opens it.
pub const CONFLICT_ORIGINAL: &str = "first draft line\n";

/// The word [`open_conflicted_note`] appends to line 1 in Neovim and never saves.
pub const CONFLICT_EDIT: &str = "EDITED";

/// What [`open_conflicted_note`] writes to `note.txt` behind Neovim's back.
///
/// Its byte length differs from [`CONFLICT_ORIGINAL`]'s, so Neovim's size check sees the change
/// whatever the filesystem's mtime granularity, and it shares no word with either that text or
/// [`CONFLICT_EDIT`], so a test can tell the three apart on the grid and on disk.
pub const CONFLICT_DISK: &str = "rewritten outside Wolf by the test\n";

/// How far ahead of now [`open_conflicted_note`] sets the rewritten file's mtime, so
/// Neovim sees it as changed without the test sleeping out a coarse mtime clock.
const CONFLICT_MTIME_AHEAD: Duration = Duration::from_secs(10);

/// A core whose current buffer, `note.txt`, holds an unsaved edit while its file changed on disk:
/// what [`start_core_with_disk_conflict`] returns, and [`start_served_with_disk_conflict`] with a
/// [`SessionClient`] for its core.
pub struct DiskConflict<C = WolfCore> {
    /// The live core, with `note.txt` current and modified.
    pub core: C,
    /// The core's flush waiter.
    pub waiter: FlushWaiter,
    /// Keeps the core's cwd alive. It holds `note.txt`, and tests may put probe files in it.
    pub dir: tempfile::TempDir,
    /// The canonical path of `note.txt`.
    pub file: PathBuf,
}

/// Starts a core in a fresh canonical temp dir and gives it the conflict
/// [`open_conflicted_note`] makes there.
///
/// It calls no blocking query of the core (`list_buffers` and the like),
/// because `nvim_liveness.rs` uses it in a case that asserts the input pump's own stall
/// handling, which one such call would clear behind its back.
pub fn start_core_with_disk_conflict() -> DiskConflict {
    let dir = tempfile::tempdir().expect("failed to create the conflict test's temp dir");
    let cwd = std::fs::canonicalize(dir.path()).expect("failed to canonicalize the temp dir");
    let (core, waiter) = start_core_at(cwd.clone());
    conflicted(core, waiter, dir, &cwd)
}

/// [`start_core_with_disk_conflict`] through a session server, its core started by
/// [`start_served_at`].
pub fn start_served_with_disk_conflict() -> DiskConflict<SessionClient> {
    let dir = tempfile::tempdir().expect("failed to create the conflict test's temp dir");
    let cwd = std::fs::canonicalize(dir.path()).expect("failed to canonicalize the temp dir");
    let (client, waiter) = start_served_at(cwd.clone());
    conflicted(client, waiter, dir, &cwd)
}

/// Gives `core`, started in `cwd`, the conflict [`open_conflicted_note`] makes there.
fn conflicted<C: CoreApi>(
    core: C,
    waiter: FlushWaiter,
    dir: tempfile::TempDir,
    cwd: &Path,
) -> DiskConflict<C> {
    let file = open_conflicted_note(&core, &waiter, cwd);
    DiskConflict {
        core,
        waiter,
        dir,
        file,
    }
}

/// Writes `note.txt` in `cwd`, the core's canonical cwd, opens it in Neovim's current window,
/// appends [`CONFLICT_EDIT`] to its line 1 without saving, then rewrites the file on disk with
/// [`CONFLICT_DISK`] and an mtime [`CONFLICT_MTIME_AHEAD`] in the future. Returns its path.
///
/// It returns once the snapshot shows the edit and Neovim back in normal mode, so a cursor read
/// next is the one the edit's Escape left, never the insert-mode cursor of an earlier frame.
///
/// Neovim has not looked at the file again when this returns, so the next thing that checks it
/// (`:write`, or the `FocusGained` check of `nvim_ui_set_focus`) finds both sides changed.
///
/// It raises `updatetime` first, so `CursorHold`'s `:checktime` from `WolfAutoRead` cannot find
/// the conflict on Neovim's main loop before the test's own trigger does.
///
/// It calls no blocking query of the core, for the reason [`start_core_with_disk_conflict`]
/// gives.
pub fn open_conflicted_note<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    cwd: &Path,
) -> PathBuf {
    let file = cwd.join("note.txt");
    std::fs::write(&file, CONFLICT_ORIGINAL).expect("failed to write note.txt");

    ex_command(core, "set updatetime=600000");

    core.send_input(InputEvent::Open { path: file.clone() });
    let original = CONFLICT_ORIGINAL.trim_end();
    poll_until(
        waiter,
        "row 0 to show note.txt's original text after the open",
        || core.read_snapshot().active_grid().row_text(0),
        |row0| row0.contains(original),
    );

    core.send_input(ch('A'));
    type_str(core, &format!(" {CONFLICT_EDIT}"));
    core.send_input(key(Key::Esc));
    let edited = format!("{original} {CONFLICT_EDIT}");
    poll_until(
        waiter,
        "row 0 to show the unsaved edit appended to line 1, with Neovim back in normal mode after \
         the edit's Escape",
        || {
            let snap = core.read_snapshot();
            let mode = snap
                .mode_infos
                .get(snap.cursor.mode_idx)
                .map(|m| m.name.clone());
            (snap.active_grid().row_text(0), mode)
        },
        |(row0, mode)| row0.contains(&edited) && mode.as_deref() == Some("normal"),
    );

    std::fs::write(&file, CONFLICT_DISK).expect("failed to rewrite note.txt behind Neovim");
    std::fs::File::options()
        .write(true)
        .open(&file)
        .and_then(|f| f.set_modified(std::time::SystemTime::now() + CONFLICT_MTIME_AHEAD))
        .expect("failed to move note.txt's mtime ahead");
    file
}

// --- Small input constructors to cut repetition ---------------------------

/// A plain (unmodified) key press.
pub fn key(k: Key) -> InputEvent {
    InputEvent::Key(KeyEvent {
        key: k,
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    })
}

/// A single plain character key press.
pub fn ch(c: char) -> InputEvent {
    key(Key::Char(c))
}

/// A Ctrl-modified key press.
pub fn ctrl(k: Key) -> InputEvent {
    InputEvent::Key(KeyEvent {
        key: k,
        ctrl: true,
        shift: false,
        alt: false,
        meta: false,
    })
}

/// Sends each character in `s` as an individual key event, in order.
pub fn type_str<C: CoreApi + ?Sized>(core: &C, s: &str) {
    for c in s.chars() {
        core.send_input(ch(c));
    }
}

// --- Ex-command + file-probe observation channel ---------------------------

/// Types `:{cmd}<CR>` through the input pump: `:` enters command-line mode, `cmd` is typed
/// literally, Enter executes it. `cmd` must not include the leading `:`.
///
/// A command typed through it reaches `runtime/nvim/init.lua`'s command-line routing, as a
/// user's would. `init.lua` routes a typed line's quits, closes and splits, whatever their
/// spelling, and expands its `:bd`, `:bw`, `:terminal` and `:tab*` abbreviations. So `:q`, `:wq`,
/// `:qa!` and the rest of the quit families are Wolf's quits, not Vim's: they close a pane or
/// notify `wolf_command` `close_tab`, and Neovim keeps running. `:split`, `:vsplit`, `:close`,
/// `:terminal`, `:bd` and `:cq` are Wolf's too.
///
/// A command that must reach Vim's own, a real quit among them, is typed as
/// `lua vim.cmd('qa!')`: `init.lua` reads only the typed line, and `vim.cmd` runs its command
/// without one. See runtime/nvim/README.md#decisions
pub fn ex_command<C: CoreApi + ?Sized>(core: &C, cmd: &str) {
    core.send_input(ch(':'));
    type_str(core, cmd);
    core.send_input(key(Key::Enter));
}

/// Inserts `text` at the cursor, returns to normal mode and waits for the edit's flush.
pub fn insert_text<C: CoreApi + ?Sized>(core: &C, waiter: &FlushWaiter, text: &str) {
    waiter.wait_for_flush(core, FLUSH_TIMEOUT, || {
        core.send_input(ch('i'));
        type_str(core, text);
        core.send_input(key(Key::Esc));
    });
}

/// SIGKILLs the captive nvim's own pid through [`ex_command`]: a crash. nvim deletes none of
/// its swap files, and the supervisor marks the core `Dead`.
///
/// nvim dies inside its own `:lua` command, so what the snapshot's command line shows afterwards
/// is not pinned: a dying nvim's last frames may never land.
/// See notes/wolf-core/threading.md#threading-and-locking
pub fn self_sigkill<C: CoreApi + ?Sized>(core: &C) {
    ex_command(core, "lua (vim.uv or vim.loop).kill(vim.fn.getpid(), 9)");
}

/// Gap between polls of the probe file [`probe_values`] waits on.
const PROBE_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Evaluates `exprs` INSIDE the live nvim and returns their values as strings,
/// one per expression, in order.
///
/// The observation channel is a file probe: core exposes no eval RPC, so this
/// types `:call writefile([<exprs>], '<probe>')` through [`ex_command`] and
/// polls `probe` until it holds exactly one line per expression (50 ms cadence,
/// [`FLUSH_TIMEOUT`] budget). Because the writefile command is queued BEHIND any
/// keys the caller sent earlier, the values observe nvim's state AFTER those
/// keys were processed — no separate settle is needed.
///
/// Expressions are spliced into the command line verbatim, so they must be
/// cmdline-safe (each must evaluate to a string or number; keep quoting simple —
/// a double-quoted `luaeval("…")` may carry single quotes inside). `probe` is
/// single-quoted, so its path must not contain a single quote (temp paths do
/// not). A timeout means the command never wrote the file — usually because one
/// expression raised, or because Neovim dropped the typed keys, as it does after a `<C-c>`
/// closes a `/` line until a request such as `nvim_eval` reaches it — and the panic names the
/// exact command, and the active window and its `win_buffers` entry as the snapshot holds them
/// then.
pub fn probe_values<C: CoreApi + ?Sized>(core: &C, exprs: &[&str], probe: &Path) -> Vec<String> {
    // A stale probe from an earlier call at the same path would satisfy the poll
    // with old values; remove it first so only THIS command's write can.
    let _ = std::fs::remove_file(probe);
    let cmd = format!(
        "call writefile([{}], '{}')",
        exprs.join(", "),
        probe.display()
    );
    ex_command(core, &cmd);

    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        if let Ok(text) = std::fs::read_to_string(probe) {
            let lines: Vec<String> = text.lines().map(String::from).collect();
            // writefile writes one line per list item; fewer means mid-write.
            if lines.len() == exprs.len() {
                return lines;
            }
        }
        if Instant::now() >= deadline {
            let (active, buffer) = {
                let snap = core.read_snapshot();
                let active = snap.active_win;
                (
                    active,
                    active.and_then(|w| snap.win_buffers.get(&w).cloned()),
                )
            };
            panic!(
                "timed out after {FLUSH_TIMEOUT:?} waiting for nvim to write the probe file {} \
                 (command `:{cmd}`) — a timeout usually means one of the probed expressions \
                 raised, or that Neovim dropped the typed keys, as it does after a <C-c> closes a \
                 / line, so writefile never ran. At the timeout the active window was {active:?}, \
                 showing {buffer:?}",
                probe.display()
            );
        }
        std::thread::sleep(PROBE_POLL_INTERVAL);
    }
}

/// The `:lua` line [`count_notifications`] types. The first run wraps `vim.rpcnotify`, keeping the
/// original as `_G.wolf_test_send`; every run empties `_G.wolf_test_counts`.
const COUNT_NOTIFICATIONS_LUA: &str = "lua if not _G.wolf_test_send then \
     _G.wolf_test_send = vim.rpcnotify; \
     vim.rpcnotify = function(chan, name, ...) \
     _G.wolf_test_counts[name] = (_G.wolf_test_counts[name] or 0) + 1; \
     return _G.wolf_test_send(chan, name, ...) end end; \
     _G.wolf_test_counts = {}";

/// Starts counting, by name, every notification `init.lua` sends from here on, from zero.
///
/// It types a `:lua` line through [`ex_command`], so the count starts after every key sent
/// before it and before every key sent after it. A second call restarts the count. It counts
/// what Neovim sends, not what core applies, and it relies on every emitter looking
/// `vim.rpcnotify` up when it sends rather than holding its own copy. [`notification_count`]
/// reads a count.
pub fn count_notifications<C: CoreApi + ?Sized>(core: &C) {
    ex_command(core, COUNT_NOTIFICATIONS_LUA);
}

/// How many `name` notifications Neovim has sent since the last [`count_notifications`], read
/// through [`probe_values`] at `probe`, so after every key sent before it. Panics when
/// [`count_notifications`] never ran, since the count it would read is then missing.
pub fn notification_count<C: CoreApi + ?Sized>(core: &C, name: &str, probe: &Path) -> u64 {
    let expr = format!("luaeval(\"_G.wolf_test_counts['{name}'] or 0\")");
    let value = probe_values(core, &[&expr], probe)
        .pop()
        .expect("probe_values returns one value per expression");
    value.parse().unwrap_or_else(|e| {
        panic!(
            "the count of {name:?} read {value:?}, which is no count ({e}): was \
             count_notifications called first?"
        )
    })
}

/// The `en.utf-8.spl` the live nvim's `$VIMRUNTIME` ships, read through [`probe_values`].
///
/// It is the only `.spl` the pinned Neovim ships, so it is the fixture a test copies as another
/// language's spell file: measured on the pinned 0.12.6, Neovim loads a copy named
/// `de.utf-8.spl` for `'spelllang'` `de`. Panics naming the path when the file is missing.
pub fn shipped_en_spell_file<C: CoreApi + ?Sized>(core: &C) -> PathBuf {
    let probe_dir = tempfile::tempdir().expect("failed to create the $VIMRUNTIME probe dir");
    let vals = probe_values(
        core,
        &["$VIMRUNTIME"],
        &probe_dir.path().join("vimruntime.txt"),
    );
    let spl = Path::new(&vals[0]).join("spell").join("en.utf-8.spl");
    assert!(
        spl.is_file(),
        "premise: the pinned Neovim ships {}, the fixture copied as another language's spell \
         file; $VIMRUNTIME read {:?}",
        spl.display(),
        vals[0]
    );
    spl
}

// --- Terminal sessions --------------------------------------------------------

/// The marker a [`cat_command`] session prints once its tty is raw, before `cat` reads.
pub const CAT_READY: &str = "cat-ready";

/// Starts a `WolfCore` in `cwd` at the default grid size and waits for the first flush.
pub fn start_core_at(cwd: PathBuf) -> (WolfCore, FlushWaiter) {
    let (wake, waiter) = wake_channel();
    let core = WolfCore::start(config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS), wake)
        .expect("WolfCore::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    waiter.wait_for_initial_flush(&core, FLUSH_TIMEOUT);
    (core, waiter)
}

/// [`start_core_at`] through a session server: a [`SessionClient`] started with
/// [`SessionClient::start_in_process`] on a core in `cwd`, once its replica holds the first flush.
pub fn start_served_at(cwd: PathBuf) -> (SessionClient, FlushWaiter) {
    let (wake, waiter) = wake_channel();
    let client = SessionClient::start_in_process(
        config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS),
        wake,
        ClientOptions::default(),
    )
    .expect("SessionClient::start_in_process failed (is WOLF_NVIM_BIN a valid nvim?)");
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    (client, waiter)
}

/// [`start_core_at`] with a [`recording_wake_channel`].
pub fn start_core_recording(cwd: PathBuf) -> (WolfCore, FlushWaiter, WakeLog) {
    let (wake, waiter, log) = recording_wake_channel();
    let core = WolfCore::start(config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS), wake)
        .expect("WolfCore::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    waiter.wait_for_initial_flush(&core, FLUSH_TIMEOUT);
    (core, waiter, log)
}

/// An interactive `/bin/sh` with no arguments.
pub fn interactive_sh() -> TerminalCommand {
    TerminalCommand {
        program: PathBuf::from("/bin/sh"),
        args: Vec::new(),
    }
}

/// A byte-inspection session: `prelude` is printed first (a `printf` format, so `\033` is
/// ESC), then the tty goes raw without echo, [`CAT_READY`] is printed, and `cat -v` shows
/// every byte the session is sent, ESC as `^[`.
pub fn cat_command(prelude: &str) -> TerminalCommand {
    sh_script(&format!(
        "printf '{prelude}'; stty raw -echo; printf '{CAT_READY}\\r\\n'; exec cat -v"
    ))
}

/// What a [`cat_command`] session's `cat -v` printed: the rows after the [`CAT_READY`] row,
/// joined with nothing between them, trimmed. Empty until the marker shows.
pub fn cat_output(frame: &TerminalFrame) -> String {
    let rows: Vec<String> = (0..frame.rows).map(|row| frame.row_text(row)).collect();
    match rows.iter().position(|row| row.contains(CAT_READY)) {
        Some(marker) => rows[marker + 1..].concat().trim().to_owned(),
        None => String::new(),
    }
}

/// Opens a [`cat_command`] session in `target` and waits for its [`CAT_READY`] marker.
pub fn open_cat<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    target: TerminalTarget,
    prelude: &str,
) -> TerminalId {
    let id = open_session(core, target, cat_command(prelude));
    wait_for_text(core, waiter, id, CAT_READY);
    id
}

/// Waits for a session's shell to print `PID=<n>` and returns `n`.
pub fn wait_for_pid<C: CoreApi + ?Sized>(core: &C, waiter: &FlushWaiter, id: TerminalId) -> u32 {
    let frame = poll_frame(core, waiter, id, "the shell to print PID=<n>", |frame| {
        parse_pid(&frame_text(frame)).is_some()
    });
    parse_pid(&frame_text(&frame)).expect("poll_frame returned only once a PID was printed")
}

/// The number after the first `PID=` in `text` that is followed by at least one digit.
fn parse_pid(text: &str) -> Option<u32> {
    let rest = &text[text.find("PID=")? + "PID=".len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Whether `pid` names a process, a zombie included: `kill -0` succeeds on a zombie and fails
/// only once its parent has reaped it.
pub fn pid_alive(pid: u32) -> bool {
    std::process::Command::new("/bin/sh")
        .args(["-c", &format!("kill -0 {pid} 2>/dev/null")])
        .status()
        .expect("failed to run /bin/sh for kill -0")
        .success()
}

/// Polls until `pid` is gone (reaped), failing with `desc` after [`FLUSH_TIMEOUT`].
pub fn wait_for_pid_gone(pid: u32, desc: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while pid_alive(pid) {
        if Instant::now() >= deadline {
            panic!(
                "timed out after {FLUSH_TIMEOUT:?} waiting for pid {pid} to be gone: {desc}. \
                 Still there means the shell was never signalled, or it was killed and never \
                 reaped (a zombie still answers kill -0)."
            );
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Drains `waiter` for `dur`, so late notifications land before a negative assertion.
pub fn settle_for(waiter: &FlushWaiter, dur: Duration) {
    let deadline = Instant::now() + dur;
    while Instant::now() < deadline {
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The session bound to window `win` in the snapshot's `win_buffers`, if any.
pub fn win_terminal<C: CoreApi + ?Sized>(core: &C, win: i64) -> Option<TerminalId> {
    core.read_snapshot()
        .win_buffers
        .get(&win)
        .and_then(|buffer| buffer.terminal)
}

/// Every window whose `win_buffers` entry carries a session, with its session.
pub fn terminal_windows<C: CoreApi + ?Sized>(core: &C) -> Vec<(i64, TerminalId)> {
    let snap = core.read_snapshot();
    let mut found: Vec<(i64, TerminalId)> = snap
        .win_buffers
        .iter()
        .filter_map(|(win, buffer)| buffer.terminal.map(|id| (*win, id)))
        .collect();
    found.sort();
    found
}

/// Polls until the snapshot names an active window and returns it.
pub fn active_window<C: CoreApi + ?Sized>(core: &C, waiter: &FlushWaiter) -> i64 {
    poll_until(
        waiter,
        "the snapshot to name an active window",
        || core.read_snapshot().active_win,
        Option::is_some,
    )
    .expect("poll_until returned only once active_win was set")
}

/// The grid that shows window `win`, if the snapshot has one.
pub fn grid_of_win<C: CoreApi + ?Sized>(core: &C, win: i64) -> Option<u64> {
    core.read_snapshot()
        .windows
        .values()
        .find(|info| info.win == win && !info.hidden)
        .map(|info| info.grid)
}

/// A key press for the session API with no modifier.
pub fn term_key(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    }
}

/// A Ctrl-modified key press for the session API.
pub fn term_ctrl(key: Key) -> KeyEvent {
    KeyEvent {
        ctrl: true,
        ..term_key(key)
    }
}

/// Types `line` into a session as text, then presses Enter through `terminal_key`.
pub fn run_line<C: CoreApi + ?Sized>(core: &C, id: TerminalId, line: &str) {
    core.terminal_text(id, line);
    core.terminal_key(id, term_key(Key::Enter));
}

/// Polls until `core`'s terminal list reports whether a program runs in `id` as `running`.
pub fn wait_running<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    id: TerminalId,
    running: bool,
) {
    poll_until(
        waiter,
        &format!("terminal_list to report a program running in {id:?}: {running}"),
        || {
            core.terminal_list()
                .into_iter()
                .find(|info| info.id == id)
                .map(|info| info.running)
        },
        |seen| *seen == Some(running),
    );
}

/// A terminal in `target` whose interactive `/bin/sh` runs `sleep` in the foreground, once
/// `core`'s terminal list reports it running.
pub fn busy_terminal<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    target: TerminalTarget,
) -> TerminalId {
    let id = open_session(core, target, interactive_sh());
    run_line(core, id, "sleep 30");
    wait_running(core, waiter, id, true);
    id
}

// --- Core's pane model --------------------------------------------------------

/// A core, its waiter, its cwd and its first pane's layout, as [`start_panes`] and
/// [`start_served_panes`] return them.
pub type Panes<C> = (C, FlushWaiter, PathBuf, Arc<PaneLayout>);

/// Starts a core in a fresh canonical cwd and waits for its first pane, as [`wait_first_pane`].
/// Returns the core, its waiter, the cwd and that layout.
pub fn start_panes() -> Panes<WolfCore> {
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd.clone());
    let layout = wait_first_pane(&core, &waiter);
    (core, waiter, cwd, layout)
}

/// [`start_panes`] through a session server, its core started by [`start_served_at`].
pub fn start_served_panes() -> Panes<SessionClient> {
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    let (client, waiter) = start_served_at(cwd.clone());
    let layout = wait_first_pane(&client, &waiter);
    (client, waiter, cwd, layout)
}

/// Polls until the pane model's first pane is active and bound to a window with a grid.
pub fn wait_first_pane<C: CoreApi + ?Sized>(core: &C, waiter: &FlushWaiter) -> Arc<PaneLayout> {
    poll_layout(
        core,
        waiter,
        "the first pane to bind to Neovim's window and its grid, and to be active",
        |l| {
            l.root.is_some()
                && l.active
                    .and_then(|a| l.pane(a))
                    .is_some_and(|p| p.grid.is_some())
        },
    )
}

/// The window `pane` is bound to in `layout`. Panics naming the layout when it binds no such
/// pane.
pub fn pane_window(layout: &PaneLayout, pane: PaneId) -> i64 {
    layout
        .pane(pane)
        .unwrap_or_else(|| panic!("pane {pane} is bound to no window in {layout:?}"))
        .win
}

/// Applies `PaneOp::Split(orientation)` and polls until a pane the layout did not hold is
/// active and bound to a window with a grid. Returns that pane and the layout.
pub fn split_by_op<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    orientation: SplitOrientation,
) -> (PaneId, Arc<PaneLayout>) {
    let before = core.pane_layout().leaves();
    core.pane_op(PaneOp::Split(orientation));
    let layout = poll_layout(
        core,
        waiter,
        &format!("a new {orientation:?} pane beside {before:?}, active and bound to a grid"),
        |l| {
            l.active.is_some_and(|a| {
                !before.contains(&a)
                    && l.leaves().contains(&a)
                    && l.pane(a).is_some_and(|p| p.grid.is_some())
            })
        },
    );
    let new = layout
        .active
        .expect("poll_layout returned only once a new pane was active");
    (new, layout)
}

/// Applies `PaneOp::Focus(pane)` and polls until the pane is active and Neovim's current window
/// is the one it is bound to. Returns the layout.
pub fn focus_pane_now<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    pane: PaneId,
) -> Arc<PaneLayout> {
    core.pane_op(PaneOp::Focus(pane));
    let (layout, _) = poll_until(
        waiter,
        &format!("pane {pane} to be active with Neovim's current window its own"),
        || {
            core.sync_panes();
            let layout = core.pane_layout();
            let active_win = core.read_snapshot().active_win;
            (layout, active_win)
        },
        |(l, active_win)| {
            l.active == Some(pane) && l.pane(pane).is_some_and(|p| Some(p.win) == *active_win)
        },
    );
    layout
}

/// The file name of the buffer window `win` shows, by the snapshot's `win_buffers`.
pub fn window_file<C: CoreApi + ?Sized>(core: &C, win: i64) -> Option<String> {
    core.read_snapshot()
        .win_buffers
        .get(&win)
        .and_then(|buffer| buffer.path.as_ref())
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
}

/// The number of the buffer window `win` shows, by the snapshot's `win_buffers`.
pub fn window_bufnr<C: CoreApi + ?Sized>(core: &C, win: i64) -> Option<i64> {
    core.read_snapshot()
        .win_buffers
        .get(&win)
        .map(|buffer| buffer.bufnr)
}

/// Edits `name` in Neovim's current window, which must be `win`, and polls until `win` shows a
/// file of that name.
///
/// With the pane in place, `win` shows the startup buffer, buffer 1, in place before the edit,
/// with a unit table of one unit and a frame, so a check over the snapshots published around the
/// edit filters by buffer.
pub fn edit_in<C: CoreApi + ?Sized>(core: &C, waiter: &FlushWaiter, win: i64, name: &str) {
    ex_command(core, &format!("e {name}"));
    poll_until(
        waiter,
        &format!("premise: window {win} to show {name}"),
        || window_file(core, win),
        |file| file.as_deref() == Some(name),
    );
}

/// Advances the pane model for `dur`, as a front-end's wakes would, so a change that must not
/// happen has its chance to. Returns the last layout.
///
/// A [`SessionClient`]'s `sync_panes` only reads its replica, and its server runs `sync_panes`
/// on its core's wakes alone, so a case that needs one there after a request makes Neovim report.
pub fn sync_settle<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    dur: Duration,
) -> Arc<PaneLayout> {
    let deadline = Instant::now() + dur;
    while Instant::now() < deadline {
        core.sync_panes();
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
    core.sync_panes();
    core.pane_layout()
}

// --- Edit in place -------------------------------------------------------------

/// The edit mode of `pane` in `layout`; `None` when it has none or is not bound.
pub fn pane_edit_mode(layout: &PaneLayout, pane: PaneId) -> Option<EditMode> {
    layout.pane(pane).and_then(|p| p.edit_mode)
}

/// Polls until `pane` has an edit mode and returns it with that layout, so a wrong mode fails at
/// once.
pub fn wait_edit_mode<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    pane: PaneId,
    what: &str,
) -> (EditMode, Arc<PaneLayout>) {
    let layout = poll_layout(
        core,
        waiter,
        &format!("pane {pane} ({what}) to have a mode"),
        |l| pane_edit_mode(l, pane).is_some(),
    );
    let mode =
        pane_edit_mode(&layout, pane).expect("poll_layout returned only once the pane had a mode");
    (mode, layout)
}

/// Whether the snapshot lists window `win` as showing a preview.
pub fn in_previews<C: CoreApi + ?Sized>(core: &C, win: i64) -> bool {
    core.read_snapshot().previews.contains_key(&win)
}

/// Re-runs `observe` as [`poll_until`] does, calling `sync_panes` before each try.
pub fn poll_synced<C: CoreApi + ?Sized, T: std::fmt::Debug>(
    core: &C,
    waiter: &FlushWaiter,
    desc: &str,
    observe: impl Fn(&C) -> T,
    done: impl Fn(&T) -> bool,
) -> T {
    poll_until(
        waiter,
        desc,
        || {
            core.sync_panes();
            observe(core)
        },
        done,
    )
}

/// Runs Edit in Place over `pane`, the active pane, once it has bound a mode and Neovim's current
/// buffer is Markdown, and polls until the pane edits in place. Returns that layout.
///
/// Panics, as a premise, when the pane was not plain or Edit in Place answered `false`, so a case
/// that rests on a pane in place never runs over a plain one. `what` names the pane in the panic.
pub fn turn_in_place<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    pane: PaneId,
    what: &str,
) -> Arc<PaneLayout> {
    let (layout, _) = poll_until(
        waiter,
        &format!("premise: pane {pane} ({what}) to have a mode over a Markdown buffer"),
        || {
            core.sync_panes();
            (core.pane_layout(), core.is_markdown_active())
        },
        |(l, markdown)| *markdown && pane_edit_mode(l, pane).is_some(),
    );
    assert_eq!(
        pane_edit_mode(&layout, pane),
        Some(EditMode::Plain),
        "premise: pane {pane} ({what}) is plain before Edit in Place; layout {layout:?}"
    );
    let changed = core.edit_in_place();
    assert!(
        changed,
        "premise: Edit in Place turns the plain Markdown pane {pane} ({what}) in place, but it \
         answered false"
    );
    poll_layout(
        core,
        waiter,
        &format!("pane {pane} ({what}) to edit in place after Edit in Place"),
        |l| pane_edit_mode(l, pane) == Some(EditMode::InPlace),
    )
}

/// Polls until the active pane is bound to window `win`, then runs [`turn_in_place`] over it, as a
/// case does over the pane a Neovim restart binds, which is plain. Returns that pane and layout.
pub fn turn_in_place_at<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    win: i64,
    what: &str,
) -> (PaneId, Arc<PaneLayout>) {
    let layout = poll_layout(
        core,
        waiter,
        &format!("premise: the active pane ({what}) to be bound to window {win}"),
        |l| {
            l.active
                .and_then(|a| l.pane(a))
                .is_some_and(|p| p.win == win)
        },
    );
    let pane = layout
        .active
        .expect("poll_layout returned only once a pane was active");
    (pane, turn_in_place(core, waiter, pane, what))
}

/// Runs Edit over `pane`, the active pane, which edits in place, and polls until it is plain.
///
/// Panics, as a premise, when Edit answered `0`, which it answers from no pane in place.
pub fn turn_plain<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    pane: PaneId,
    what: &str,
) -> Arc<PaneLayout> {
    let bufnr = core.edit_source();
    assert!(
        bufnr > 0,
        "premise: Edit makes pane {pane} ({what}), which edits in place, plain and answers the \
         buffer it shows, but it answered {bufnr}"
    );
    poll_layout(
        core,
        waiter,
        &format!("pane {pane} ({what}) to be plain after Edit"),
        |l| pane_edit_mode(l, pane) == Some(EditMode::Plain),
    )
}

/// Previews `bufnr`, which window `win` shows in place, in another pane, and waits until a
/// preview of it shows while `win`'s entry stands. Returns the preview's window.
pub fn preview_in_another_pane<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    win: i64,
    bufnr: i64,
) -> i64 {
    let previewed = core.preview_in_other(0);
    assert!(
        previewed > 0,
        "premise: preview_in_other(0) previews the active pane's buffer, but it answered \
         {previewed}"
    );
    poll_synced(
        core,
        waiter,
        &format!("premise: a preview of buffer {bufnr} beside window {win}, whose entry stands"),
        |c| {
            let snap = c.read_snapshot();
            let preview = snap
                .previews
                .iter()
                .find(|(_, p)| p.source_bufnr == bufnr)
                .map(|(w, _)| *w);
            (preview, snap.in_place.contains_key(&win))
        },
        |(preview, stands)| preview.is_some() && *stands,
    )
    .0
    .expect("poll_until returned only once a preview showed the buffer")
}

/// The active pane of `layout`, which a starter returned only once it was set.
pub fn first_pane(layout: &PaneLayout) -> PaneId {
    layout
        .active
        .expect("the starter returned only with an active first pane")
}

/// Sends `keys` as typed, reading `<CR>` and `<Esc>` in them as Enter and Escape.
pub fn feed<C: CoreApi + ?Sized>(core: &C, keys: &str) {
    let mut rest = keys;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("<CR>") {
            core.send_input(key(Key::Enter));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("<Esc>") {
            core.send_input(key(Key::Esc));
            rest = after;
        } else {
            core.send_input(ch(c));
            rest = &rest[c.len_utf8()..];
        }
    }
}

/// The `:lua` line that holds every table core offers from here on: it keeps `init.lua`'s helper
/// as `_G.wolf_test_take`, and a wrapper in its place keeps the last offer's arguments in
/// `_G.wolf_test_held` and answers that it took it. Core looks the helper up by its global name
/// at each offer.
pub const HOLD: &str = "lua _G.wolf_test_take = _G.wolf_test_take or wolf_set_unit_table; \
     _G.wolf_test_held = nil; \
     wolf_set_unit_table = function(...) _G.wolf_test_held = { ... }; return true end";

/// The `:lua` line that puts `init.lua`'s helper back after [`HOLD`] and replays the last offer
/// it held.
pub const RELEASE: &str = "lua wolf_set_unit_table = _G.wolf_test_take; \
     if _G.wolf_test_held then \
     wolf_set_unit_table((table.unpack or unpack)(_G.wolf_test_held)) end";

// --- Search lines ----------------------------------------------------------------

/// The text of the heading the search-line cases' documents open with, [`zeta_text`]'s among
/// them, which a body rendered from one holds.
pub const HEADING: &str = "Search";

/// How many paragraphs [`zeta_text`] writes.
pub const ZETA_PARAGRAPHS: u32 = 30;

/// The paragraph of [`zeta_text`] that holds the only `zeta`.
pub const ZETA_PARAGRAPH: u32 = 25;

/// The line of [`zeta_text`] that holds the only `zeta`, far below the default window's rows.
pub const ZETA_LINE: u32 = 2 * ZETA_PARAGRAPH + 1;

/// The unit of [`ZETA_LINE`] in [`zeta_text`].
pub const ZETA_UNIT: (u32, u32) = (ZETA_LINE, ZETA_LINE + 1);

/// The line most [`zeta_text`] cases put the cursor on before a line opens: `para 2`.
pub const OPEN_LINE: u32 = 5;

/// The unit of [`OPEN_LINE`] in [`zeta_text`].
pub const OPEN_UNIT: (u32, u32) = (OPEN_LINE, OPEN_LINE + 1);

/// The text of [`OPEN_LINE`].
pub const OPEN_TEXT: &str = "para 2";

/// What the cases type after `/` or `?` to reach the only match of [`zeta_text`].
pub const ZETA: &str = "zeta";

/// [`HEADING`], then [`ZETA_PARAGRAPHS`] one-line paragraphs, `para 1` on, each but the last with
/// a blank line after it, so paragraph `k` is line `2k + 1` and its unit `(2k + 1)-(2k + 2)`;
/// paragraph [`ZETA_PARAGRAPH`] alone holds [`ZETA`].
pub fn zeta_text() -> String {
    let paragraphs: Vec<String> = (1..=ZETA_PARAGRAPHS)
        .map(|k| {
            if k == ZETA_PARAGRAPH {
                format!("para {k} {ZETA}")
            } else {
                format!("para {k}")
            }
        })
        .collect();
    format!("# {HEADING}\n\n{}\n", paragraphs.join("\n\n"))
}

/// The `:lua` line [`record_refits`] types. The first run wraps `vim.rpcnotify`, keeping the
/// original as `_G.wolf_test_refit_send`; every run empties `_G.wolf_test_refits`.
pub const RECORD_REFITS_LUA: &str = "lua if not _G.wolf_test_refit_send then \
     _G.wolf_test_refit_send = vim.rpcnotify; \
     vim.rpcnotify = function(chan, name, ...) \
     if name == 'wolf_refit' then local f = { ... }; \
     table.insert(_G.wolf_test_refits, f[4] .. '-' .. f[5] .. ' ' .. tostring(f[20]) .. ' ' .. \
     f[21] .. ' ' .. f[22] .. ' ' .. tostring(f[23])) end; \
     return _G.wolf_test_refit_send(chan, name, ...) end end; \
     _G.wolf_test_refits = {}";

/// Starts recording, in order, every `wolf_refit` Neovim sends from here on, each as
/// `"<table_first>-<table_last> <whole> <land.seq> <land.row> <search>"` with `-1` for no
/// `land.row`.
///
/// It types a `:lua` line through [`ex_command`], so the record starts after every key sent
/// before it, as [`count_notifications`]'s count does and on the same reliance on every emitter
/// looking `vim.rpcnotify` up when it sends. A second call empties the record.
/// [`recorded_refits`] reads it, and a Neovim autocommand can read `_G.wolf_test_refits` itself.
pub fn record_refits(core: &impl CoreApi) {
    ex_command(core, RECORD_REFITS_LUA);
}

/// The `wolf_refit` records since the last [`record_refits`], oldest first, read through a probe
/// file in `cwd`, so after every key sent before it.
pub fn recorded_refits(core: &impl CoreApi, cwd: &Path) -> Vec<String> {
    let read = probe_values(
        core,
        &["luaeval(\"table.concat(_G.wolf_test_refits, ';')\")"],
        &cwd.join("refits.txt"),
    );
    read[0]
        .split(';')
        .filter(|record| !record.is_empty())
        .map(String::from)
        .collect()
}

// --- The saved state -------------------------------------------------------------

/// How long a case waits for a store's writer.
pub const STORE_FLUSH: Duration = Duration::from_secs(10);

/// The tab `store` wrote for its one window, after a flush; `None` when no window was written.
pub fn first_written_tab(store: &AppStateStore) -> Option<Tab> {
    assert!(
        store.flush(STORE_FLUSH),
        "flush must return true within {STORE_FLUSH:?}: the writer never attempted the write"
    );
    store
        .window_state()
        .and_then(|state| state.windows.into_iter().next())
        .and_then(|window| window.tabs.into_iter().next())
}

/// The tab `store` wrote for `core`'s one window, after a sync and a flush; `None` when no
/// window was written.
pub fn written<C: CoreApi + ?Sized>(core: &C, store: &AppStateStore) -> Option<Tab> {
    core.sync_panes();
    first_written_tab(store)
}

/// The position of `pane` among `layout`'s leaves, depth-first: the index a saved tab names it
/// by.
pub fn leaf_index(layout: &PaneLayout, pane: PaneId) -> usize {
    layout
        .leaves()
        .iter()
        .position(|&p| p == pane)
        .unwrap_or_else(|| panic!("pane {pane} is no leaf of {layout:?}"))
}

// --- The process's own threads ---------------------------------------------------

/// The name of every thread of this process, read from `/proc/self/task`.
#[cfg(target_os = "linux")]
pub fn thread_names() -> Vec<String> {
    std::fs::read_dir("/proc/self/task")
        .expect("failed to list /proc/self/task")
        .filter_map(|entry| std::fs::read_to_string(entry.ok()?.path().join("comm")).ok())
        .map(|comm| comm.trim_end_matches('\n').to_owned())
        .collect()
}

/// The name of every thread of this process, read through `proc_pidinfo`.
#[cfg(target_os = "macos")]
pub fn thread_names() -> Vec<String> {
    use std::ffi::{c_int, CStr};

    /// `sys/proc_info.h`'s flavor that lists a process's thread handles, which the pinned
    /// `libc` lacks.
    const PROC_PIDLISTTHREADS: c_int = 6;
    /// Room for more threads than a test process runs.
    const HANDLES_MAX: usize = 4096;

    let pid = std::process::id()
        .try_into()
        .expect("the process id fits a c_int");
    let mut handles = vec![0u64; HANDLES_MAX];
    let capacity = c_int::try_from(std::mem::size_of_val(handles.as_slice()))
        .expect("the handle buffer's size fits a c_int");
    // SAFETY: `handles` is valid for `capacity` bytes, which the call writes at most.
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            PROC_PIDLISTTHREADS,
            0,
            handles.as_mut_ptr().cast(),
            capacity,
        )
    };
    let written = usize::try_from(written).unwrap_or(0);
    assert!(
        written > 0,
        "proc_pidinfo(PROC_PIDLISTTHREADS) listed no thread of this process: {}",
        std::io::Error::last_os_error()
    );
    handles.truncate(written / std::mem::size_of::<u64>());

    let info_size = c_int::try_from(std::mem::size_of::<libc::proc_threadinfo>())
        .expect("proc_threadinfo's size fits a c_int");
    handles
        .iter()
        .filter_map(|&handle| {
            // SAFETY: `proc_threadinfo` is plain data, for which all zero bytes are valid.
            let mut info: libc::proc_threadinfo = unsafe { std::mem::zeroed() };
            // SAFETY: `info` is valid for `info_size` bytes, which the call writes at most.
            let got = unsafe {
                libc::proc_pidinfo(
                    pid,
                    libc::PROC_PIDTHREADINFO,
                    handle,
                    std::ptr::addr_of_mut!(info).cast(),
                    info_size,
                )
            };
            // A thread that ended since the listing is skipped.
            if got != info_size {
                return None;
            }
            // SAFETY: `pth_name` is NUL-terminated within its bounds: the kernel cuts a name to
            // leave room for the NUL, and the zeroed buffer ends in zeros.
            let name = unsafe { CStr::from_ptr(info.pth_name.as_ptr()) };
            Some(name.to_string_lossy().into_owned())
        })
        .collect()
}

// --- The process's own children ------------------------------------------------

/// Room in the macOS child buffer, far above the children any test here starts. A reading that
/// fills it may have missed some, which the reader asserts against.
#[cfg(target_os = "macos")]
const CHILDREN_MAX: usize = 1024;

/// A label, `<pid> <comm> <state>`, for each child of this process, zombies included, from a scan
/// of every `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
pub fn child_labels() -> Vec<String> {
    let me = std::process::id().to_string();
    std::fs::read_dir("/proc")
        .expect("failed to list /proc")
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            if !name.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            // A process that ended since the listing is skipped.
            let stat = std::fs::read_to_string(Path::new("/proc").join(&name).join("stat")).ok()?;
            let open = stat.find('(')?;
            let close = stat.rfind(')')?;
            let mut fields = stat[close + 1..].split_whitespace();
            let state = fields.next()?;
            let parent = fields.next()?;
            (parent == me).then(|| format!("{name} {} {state}", &stat[open + 1..close]))
        })
        .collect()
}

/// A label, `<pid> <name>`, for each child of this process, zombies included, through
/// `proc_listchildpids`. `proc_name` names no zombie, so a zombie's label reads `<no name>`.
#[cfg(target_os = "macos")]
pub fn child_labels() -> Vec<String> {
    use std::ffi::c_int;

    let pid = std::process::id()
        .try_into()
        .expect("the process id fits a pid_t");
    let mut pids: Vec<libc::pid_t> = vec![0; CHILDREN_MAX];
    let capacity = c_int::try_from(std::mem::size_of_val(pids.as_slice()))
        .expect("the child buffer's size fits a c_int");
    // SAFETY: `pids` is valid for `capacity` bytes, which the call writes at most.
    let listed = unsafe { libc::proc_listchildpids(pid, pids.as_mut_ptr().cast(), capacity) };
    let count = usize::try_from(listed).unwrap_or_else(|_| {
        panic!(
            "proc_listchildpids failed: {}",
            std::io::Error::last_os_error()
        )
    });
    assert!(
        count < CHILDREN_MAX,
        "proc_listchildpids filled all {CHILDREN_MAX} slots, so the reading may have missed \
         children and no count from it means anything"
    );
    pids.truncate(count);

    pids.iter()
        .map(|&child| {
            let mut name = [0u8; 256];
            let room = u32::try_from(name.len()).expect("the name buffer's size fits a u32");
            // SAFETY: `name` is valid for `room` bytes, which the call writes at most.
            let len = unsafe { libc::proc_name(child, name.as_mut_ptr().cast(), room) };
            let len = usize::try_from(len).unwrap_or(0).min(name.len());
            if len == 0 {
                return format!("{child} <no name>");
            }
            format!("{child} {}", String::from_utf8_lossy(&name[..len]))
        })
        .collect()
}

// --- Session servers and raw connections ----------------------------------------

/// A [`SessionServer`] and a [`SessionClient`] connected to it, as [`serve`] returns them.
///
/// The fields drop in order, so a test that ends without [`Served::end`] drops the client's
/// connection before the server ends the session.
pub struct Served {
    /// The client on the server's first connection.
    pub client: SessionClient,
    /// The client's flush waiter.
    pub waiter: FlushWaiter,
    /// The server, which owns the core.
    pub server: SessionServer,
}

impl Served {
    /// Ends the session through the client's `shutdown`, and waits [`FLUSH_TIMEOUT`] for the
    /// server to join.
    pub fn end(self) {
        let Served {
            client,
            waiter,
            server,
        } = self;
        client
            .shutdown()
            .expect("the client's shutdown, which ends the session with a forced end, failed");
        assert!(
            join_within(server, FLUSH_TIMEOUT),
            "the server did not join within {FLUSH_TIMEOUT:?} of its client's shutdown, so the \
             forced end the shutdown sends did not end the session"
        );
        drop(waiter);
    }
}

/// Starts a [`SessionServer`] with `cfg` and `opts`, connects a [`SessionClient`] to it with
/// [`ClientOptions::default`], and waits for the client's replica to hold the first flush.
pub fn serve(cfg: CoreConfig, opts: ServerOptions) -> Served {
    let server = SessionServer::start(cfg, opts)
        .expect("SessionServer::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    let (wake, waiter) = wake_channel();
    let stream = server.connect().expect("SessionServer::connect failed");
    let client = SessionClient::connect(stream, wake, ClientOptions::default())
        .expect("SessionClient::connect to an in-process server failed");
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    Served {
        client,
        waiter,
        server,
    }
}

/// Waits up to `timeout` for `server.join()` to return, on a thread of its own, and returns
/// whether it did. A server that never joins is left on its thread.
pub fn join_within(server: SessionServer, timeout: Duration) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = server.join();
        let _ = tx.send(());
    });
    rx.recv_timeout(timeout).is_ok()
}

/// One end of a connection to a [`SessionServer`] that a test drives message by message, as no
/// [`SessionClient`] would.
pub struct RawConnection {
    stream: UnixStream,
}

impl RawConnection {
    /// A fresh connection to `server`, on which nothing is sent yet. Each read waits at most
    /// [`FLUSH_TIMEOUT`].
    pub fn connect(server: &SessionServer) -> RawConnection {
        RawConnection::over(server.connect().expect("SessionServer::connect failed"))
    }

    /// `stream`, a fresh connection to a session server, on which nothing is sent yet. Each read
    /// waits at most [`FLUSH_TIMEOUT`].
    pub fn over(stream: UnixStream) -> RawConnection {
        stream
            .set_read_timeout(Some(FLUSH_TIMEOUT))
            .expect("failed to set the raw connection's read timeout");
        RawConnection { stream }
    }

    /// A connection to `server` that has sent a hello of [`PROTOCOL_VERSION`] from `machine`
    /// with no tab, and read the server's answer and its `attach`, which it returns.
    pub fn attach(server: &SessionServer, machine: &str) -> (RawConnection, HelloReply, Attach) {
        let mut raw = RawConnection::connect(server);
        raw.send(&ClientMessage::Hello(Hello {
            machine: machine.to_owned(),
            protocol: PROTOCOL_VERSION,
            tab: None,
        }));
        let reply = match raw.read() {
            ServerMessage::Hello(reply) => reply,
            other => {
                panic!("a session server must answer a hello first, with its own; got {other:?}")
            }
        };
        let attach = match raw.read() {
            ServerMessage::Attach(attach) => *attach,
            other => panic!(
                "a session server must follow its answer to a matching hello with `attach`; got \
                 {other:?}"
            ),
        };
        (raw, reply, attach)
    }

    /// Encodes `message` and writes it as one frame.
    pub fn send(&mut self, message: &ClientMessage) {
        let value = message
            .encode()
            .unwrap_or_else(|e| panic!("{message:?} did not encode: {e:?}"));
        wire::write_frame(&mut self.stream, &value)
            .unwrap_or_else(|e| panic!("writing {message:?} to the server failed: {e}"));
    }

    /// The next frame, as [`wire::read_frame`] reads it.
    pub fn read_frame(&mut self) -> std::io::Result<rmpv::Value> {
        wire::read_frame(&mut self.stream)
    }

    /// Reads and decodes the next message. Panics when none comes within [`FLUSH_TIMEOUT`], the
    /// connection ends, or the frame does not decode.
    pub fn read(&mut self) -> ServerMessage {
        let value = self.read_frame().unwrap_or_else(|e| {
            panic!(
                "reading the server's next message failed: {e} ({:?}); a timeout means the server \
                 sent nothing within {FLUSH_TIMEOUT:?}, an end of file that it closed the \
                 connection",
                e.kind()
            )
        });
        ServerMessage::decode(value)
            .unwrap_or_else(|e| panic!("a frame from the server did not decode: {e:?}"))
    }

    /// Hands the connection's reads to a thread of their own, which decodes every message as it
    /// arrives, and returns their receiver.
    pub fn into_reader(self) -> RawReader {
        let mut stream = self
            .stream
            .try_clone()
            .expect("failed to clone the raw connection's stream");
        stream
            .set_read_timeout(None)
            .expect("failed to clear the raw connection's read timeout");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(value) = wire::read_frame(&mut stream) {
                let message = ServerMessage::decode(value)
                    .unwrap_or_else(|e| panic!("a frame from the server did not decode: {e:?}"));
                if tx.send(message).is_err() {
                    break;
                }
            }
        });
        RawReader {
            rx,
            _stream: self.stream,
        }
    }
}

/// The messages a [`RawConnection`]'s reader thread decoded, in arrival order.
pub struct RawReader {
    rx: std::sync::mpsc::Receiver<ServerMessage>,
    /// Keeps the connection open while the reader is held.
    _stream: UnixStream,
}

impl RawReader {
    /// The next message, or `None` when none arrives within `timeout` or the connection ended.
    pub fn recv(&self, timeout: Duration) -> Option<ServerMessage> {
        self.rx.recv_timeout(timeout).ok()
    }

    /// Every message that has arrived and is not taken yet.
    pub fn drain(&self) -> Vec<ServerMessage> {
        self.rx.try_iter().collect()
    }
}

/// Applies one file-search change to `entries`, a client's list in byte order of `display`, as
/// `specs/sessions.md#searches` says a client applies it, by code of the tests' own rather than
/// core's: it removes the entries at `removed`, positions in the list before the change, then
/// inserts each of `added` at its place in byte order of `display`.
///
/// Panics, naming the list's length, at a removed position that does not ascend strictly or lies
/// past the end, and at an added display the list already holds. It takes slices rather than a
/// `ListChange`, so a test can hand it a change's fields or ones it built.
pub fn apply_raw_change(entries: &mut Vec<FileEntry>, removed: &[usize], added: &[FileEntry]) {
    let len = entries.len();
    let mut previous: Option<usize> = None;
    for &position in removed {
        assert!(
            previous.is_none_or(|p| p < position) && position < len,
            "a change removes position {position} (after {previous:?}) from a list of {len} \
             entries: its removed positions must ascend strictly and lie below the list's length; \
             they are {removed:?}"
        );
        previous = Some(position);
    }
    let mut position = 0;
    let mut doomed = removed.iter().peekable();
    entries.retain(|_| {
        let remove = doomed.next_if_eq(&&position).is_some();
        position += 1;
        !remove
    });
    for entry in added {
        match entries.binary_search_by(|e| e.display.as_bytes().cmp(entry.display.as_bytes())) {
            Ok(at) => panic!(
                "a change adds {:?}, whose display the list of {} entries already holds at {at}: \
                 an addition must name a file the list does not hold",
                entry.display,
                entries.len()
            ),
            Err(at) => entries.insert(at, entry.clone()),
        }
    }
}

/// `None` when `tree` is the index `TreeIndex::build` makes of `entries`; otherwise a summary of
/// the first listed directory whose children differ, rather than either whole index.
pub fn index_mismatch(tree: &TreeIndex, entries: &[FileEntry]) -> Option<String> {
    let expected = TreeIndex::build(entries);
    if *tree == expected {
        return None;
    }
    let mut dirs: BTreeSet<&str> = BTreeSet::from([""]);
    for entry in entries {
        let mut path = entry.display.as_str();
        while let Some((parent, _)) = path.rsplit_once('/') {
            dirs.insert(parent);
            path = parent;
        }
    }
    for dir in dirs {
        let published = tree.children_of(dir);
        let built = expected.children_of(dir);
        if published != built {
            return Some(format!(
                "directory {dir:?} has {} published children against {} built from the \
                 entries; first published {:?}, first built {:?}",
                published.len(),
                built.len(),
                published.first(),
                built.first()
            ));
        }
    }
    Some(
        "every listed directory has the built children, so the published index also holds a \
         directory no listed entry implies"
            .to_string(),
    )
}

/// `states`, a fold state and a published snapshot, with the published snapshot's `generation`
/// set to `0`.
///
/// `generation` counts the writes to one `SharedSnapshot`, and a replica publishes into its own,
/// through writes of its own, so the server's and a replica's never agree; every other field of
/// either snapshot must.
pub fn comparable(states: (Snapshot, Snapshot)) -> (Snapshot, Snapshot) {
    let (fold, mut published) = states;
    published.generation = 0;
    (fold, published)
}

/// The name of each field in which `a` and `b` differ.
pub fn snapshot_differences(a: &Snapshot, b: &Snapshot) -> Vec<&'static str> {
    let mut differ = Vec::new();
    let mut check = |name: &'static str, same: bool| {
        if !same {
            differ.push(name);
        }
    };
    check("grids", a.grids == b.grids);
    check("windows", a.windows == b.windows);
    check("highlights", a.highlights == b.highlights);
    check("cursor", a.cursor == b.cursor);
    check("mode_infos", a.mode_infos == b.mode_infos);
    check("active_win", a.active_win == b.active_win);
    check("current_file", a.current_file == b.current_file);
    check("buffers", a.buffers == b.buffers);
    check("win_buffers", a.win_buffers == b.win_buffers);
    check("theme", a.theme == b.theme);
    check("current_filetype", a.current_filetype == b.current_filetype);
    check(
        "current_is_preview",
        a.current_is_preview == b.current_is_preview,
    );
    check(
        "current_is_full_width",
        a.current_is_full_width == b.current_is_full_width,
    );
    check("full_width", a.full_width == b.full_width);
    check("previews", a.previews == b.previews);
    check("in_place", a.in_place == b.in_place);
    check("in_place_frames", a.in_place_frames == b.in_place_frames);
    check("in_place_bodies", a.in_place_bodies == b.in_place_bodies);
    check("markdown_ticks", a.markdown_ticks == b.markdown_ticks);
    check("markdown_cursors", a.markdown_cursors == b.markdown_cursors);
    check("search_matches", a.search_matches == b.search_matches);
    check("pagers", a.pagers == b.pagers);
    check("preview_bodies", a.preview_bodies == b.preview_bodies);
    check("scratch_writes", a.scratch_writes == b.scratch_writes);
    check("tab_cwd", a.tab_cwd == b.tab_cwd);
    check("open_files", a.open_files == b.open_files);
    check("scroll_rows", a.scroll_rows == b.scroll_rows);
    check("cmdline", a.cmdline == b.cmdline);
    check("pum", a.pum == b.pum);
    check("toast", a.toast == b.toast);
    check("pending_confirm", a.pending_confirm == b.pending_confirm);
    check("seq", a.seq == b.seq);
    check("generation", a.generation == b.generation);
    differ
}

/// Polls until `client`'s replica, its fold state and published snapshot, equals
/// `server.states()` as [`poll_replica_states_match`] does, and returns the replica's states.
/// Panics too as soon as `client` counts a divergence ([`SessionClient::divergences`]): a resync
/// heals a replica that folded a record another way than the server, which would then match.
pub fn poll_states_match(
    waiter: &FlushWaiter,
    server: &SessionServer,
    client: &SessionClient,
    desc: &str,
    done: impl Fn(&Snapshot) -> bool,
) -> (Snapshot, Snapshot) {
    let replica = || {
        let divergences = client.divergences();
        assert_eq!(
            divergences, 0,
            "while waiting for {desc}, the client counted {divergences} divergence(s): a digest \
             disagreed with its replica, which a resync then healed, so it folded or published \
             another stream than the server's. A case that makes its client diverge waits with \
             poll_resynced_states_match"
        );
        client.replica_states()
    };
    poll_replica_states_match(waiter, server, desc, replica, done)
}

/// [`poll_states_match`] for a client the case makes diverge ([`SessionClient::diverge`]), whose
/// divergences it does not judge.
pub fn poll_resynced_states_match(
    waiter: &FlushWaiter,
    server: &SessionServer,
    client: &SessionClient,
    desc: &str,
    done: impl Fn(&Snapshot) -> bool,
) -> (Snapshot, Snapshot) {
    poll_replica_states_match(waiter, server, desc, || client.replica_states(), done)
}

/// Polls until `replica()`, a fold state and a published snapshot, equals `server.states()`, both
/// [`comparable`], and `done` accepts the replica's published snapshot; returns the replica's
/// states. Panics after [`FLUSH_TIMEOUT`] with `desc`, the fields that still differ, and whether
/// `done` accepted. A case calls it with a `Replica` it folds itself from a [`RawConnection`],
/// which counts no divergence; a client's replica goes through [`poll_states_match`].
///
/// Both sides are read anew on each try, since the server's state moves on while the replica
/// catches up.
pub fn poll_replica_states_match(
    waiter: &FlushWaiter,
    server: &SessionServer,
    desc: &str,
    mut replica: impl FnMut() -> (Snapshot, Snapshot),
    done: impl Fn(&Snapshot) -> bool,
) -> (Snapshot, Snapshot) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let theirs = comparable(server.states());
        let ours = comparable(replica());
        let accepted = done(&ours.1);
        if accepted && ours == theirs {
            return ours;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {FLUSH_TIMEOUT:?} waiting for {desc}: the replica's fold state \
                 differs from the server's in {:?} and its published snapshot in {:?}, and the \
                 step's own check on the replica's published snapshot read {accepted}. Fields \
                 that differ mean the replica folded or published another stream than the \
                 server's; no field and a false check mean the step never took effect",
                snapshot_differences(&ours.0, &theirs.0),
                snapshot_differences(&ours.1, &theirs.1)
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

// --- Session server processes ------------------------------------------------------

/// How long a `wolf internal-server` may take to print its ID line, or to exit when it does not
/// start: past a Neovim start, as `wolf_core::session::REQUEST_TIMEOUT_DEFAULT` is.
pub const SERVER_START_WAIT: Duration = Duration::from_secs(30);

/// The variables from which the `wolf` binary takes its runtime before it looks beside itself,
/// the table of `specs/sessions.md#finding-the-runtime`, and the launch record it appends to.
pub const RUNTIME_VARS: [&str; 7] = [
    "WOLF_NVIM_BIN",
    "WOLF_RG_BIN",
    "WOLF_INIT_LUA",
    "WOLF_TERMINFO_DIR",
    "WOLF_NVIM_TREESITTER_DIR",
    "WOLF_PARSERS_DIR",
    "WOLF_LAUNCH_ENV",
];

/// The variable Bazel names the `wolf` runfile in.
const WOLF_BIN_ENV: &str = "WOLF_TEST_WOLF_BIN";

/// Makes a canonical temp dir and enters it, once per binary, and returns it, so that a session
/// server's state dir is relative and its socket path short, for the reason
/// `notes/crates-wolf-core-tests-decisions.md#relative-socket-paths` gives.
///
/// A binary that calls it calls it in every case before any other step, so that none runs while
/// the working directory changes. Each `wolf` a case starts inherits the directory. The pinned
/// Neovim, [`wolf_bin`] and [`server_init_lua`] resolve first, since a runfiles path can be
/// relative to the directory left.
pub fn enter_server_base() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        require_nvim_bin();
        wolf_bin();
        server_init_lua();
        let kept = tempfile::Builder::new()
            .prefix("wolf-srv")
            .tempdir()
            .expect("failed to create the server base dir")
            .keep();
        let base = std::fs::canonicalize(&kept).expect("failed to canonicalize the base dir");
        std::env::set_current_dir(&base).expect("failed to enter the server base dir");
        base
    })
}

/// The harness's `init.lua`, canonical, resolved once per binary.
pub fn server_init_lua() -> PathBuf {
    static INIT_LUA: OnceLock<PathBuf> = OnceLock::new();
    INIT_LUA
        .get_or_init(|| {
            let path = init_lua_path();
            std::fs::canonicalize(&path)
                .unwrap_or_else(|e| panic!("init.lua {} does not resolve: {e}", path.display()))
        })
        .clone()
}

/// A fresh state dir for a session server, relative to [`enter_server_base`]'s dir, which it
/// enters first, and not created yet.
pub fn server_state_dir() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    enter_server_base();
    PathBuf::from(format!("s{}", COUNTER.fetch_add(1, Ordering::Relaxed)))
}

/// A fresh canonical directory, for a server's `--dir` or a case's own files.
pub fn server_cwd() -> PathBuf {
    std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd")
}

/// The built `wolf` binary: Cargo's `CARGO_BIN_EXE_wolf`, or under Bazel the `:wolf` runfile
/// named by `WOLF_TEST_WOLF_BIN`, canonical. Panics naming both when neither resolves.
pub fn wolf_bin() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let bin = option_env!("CARGO_BIN_EXE_wolf")
            .map(PathBuf::from)
            .or_else(|| resolve_test_runfile(WOLF_BIN_ENV))
            .unwrap_or_else(|| {
                panic!(
                    "no wolf binary: Cargo sets CARGO_BIN_EXE_wolf for src/bin/wolf/main.rs, \
                     and Bazel names the :wolf runfile in {WOLF_BIN_ENV}. Neither means the \
                     binary or the target's data and env wiring is missing."
                )
            });
        std::fs::canonicalize(&bin)
            .unwrap_or_else(|e| panic!("the wolf binary {} does not resolve: {e}", bin.display()))
    })
    .clone()
}

/// `wolf internal-server --foreground --dir <dir> [--session <session>]`, run from `wolf`, with
/// `WOLF_STATE_DIR` set to `state` and `WOLF_NVIM_BIN` and `WOLF_INIT_LUA` to the harness's
/// pinned Neovim and `init.lua`. A case changes its environment before [`ServerChild::start`].
pub fn internal_server(
    wolf: &Path,
    state: &Path,
    dir: &Path,
    session: Option<SessionId>,
) -> Command {
    let nvim = require_nvim_bin();
    let init_lua = server_init_lua();
    let mut cmd = Command::new(wolf);
    cmd.arg("internal-server")
        .arg("--foreground")
        .arg("--dir")
        .arg(dir);
    if let Some(session) = session {
        cmd.arg("--session").arg(session.to_string());
    }
    cmd.env("WOLF_STATE_DIR", state)
        .env("WOLF_NVIM_BIN", nvim)
        .env("WOLF_INIT_LUA", init_lua);
    cmd
}

/// A `wolf internal-server --foreground` child of the test, which a drop kills.
pub struct ServerChild {
    child: Child,
    /// The first line of its stdout, `None` at an end of file before one.
    id_line: Receiver<Option<String>>,
    /// The file its stderr goes to.
    stderr: PathBuf,
    /// Its state dir, as the test names it.
    state: PathBuf,
    /// Its ID, once its ID line is read.
    session: Option<SessionId>,
}

impl ServerChild {
    /// Spawns `cmd`, which [`internal_server`] made for `state`, with no stdin, its stdout read
    /// on a thread of its own and its stderr to a file.
    fn spawn(mut cmd: Command, state: &Path) -> ServerChild {
        let stderr = unique_temp_dir("wolf-server-stderr").join("stderr");
        let file = std::fs::File::create(&stderr)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", stderr.display()));
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(file);
        let mut child = cmd
            .spawn()
            .unwrap_or_else(|e| panic!("failed to spawn {cmd:?}: {e}"));
        let stdout = child.stdout.take().expect("the server's stdout is piped");
        let (tx, id_line) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            let first = match reader.read_line(&mut line) {
                Ok(n) if n > 0 => Some(line),
                _ => None,
            };
            let _ = tx.send(first);
            let _ = std::io::copy(&mut reader, &mut std::io::sink());
        });
        ServerChild {
            child,
            id_line,
            stderr,
            state: state.to_path_buf(),
            session: None,
        }
    }

    /// Spawns `cmd`, made for `state`, and waits [`SERVER_START_WAIT`] for its ID line. Panics,
    /// with the line, the exit status and the stderr, when no ID line naming a session comes.
    pub fn start(cmd: Command, state: &Path) -> ServerChild {
        let mut server = ServerChild::spawn(cmd, state);
        let line = match server.id_line.recv_timeout(SERVER_START_WAIT) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => {
                panic!(
                    "the server printed no line within {SERVER_START_WAIT:?}; its stderr \
                     reads:\n{}",
                    server.stderr_text()
                )
            }
            Err(RecvTimeoutError::Disconnected) => None,
        };
        let session = line.as_deref().and_then(|l| SessionId::parse(l.trim()));
        let Some(session) = session else {
            let status = server.wait_exit(FLUSH_TIMEOUT);
            panic!(
                "the server's ID line must name a session ID; it read {line:?} (None is an end \
                 of file), the server's exit status is {status:?} (None is still running), and \
                 its stderr reads:\n{}",
                server.stderr_text()
            );
        };
        server.session = Some(session);
        server
    }

    /// Spawns `cmd`, made for `state`, which must not start, and waits [`SERVER_START_WAIT`]
    /// for it to exit. Returns its exit code and its stderr. Panics when it prints an ID line
    /// or is still running.
    pub fn refusal(cmd: Command, state: &Path) -> (Option<i32>, String) {
        let mut server = ServerChild::spawn(cmd, state);
        let status = server.wait_exit(SERVER_START_WAIT);
        let line = server.id_line.recv_timeout(POLL_INTERVAL).ok().flatten();
        assert!(
            status.is_some() && line.is_none(),
            "a server that must not start printed {line:?} as its ID line and has the exit \
             status {status:?} after {SERVER_START_WAIT:?} (None is still running); its stderr \
             reads:\n{}",
            server.stderr_text()
        );
        let code = status.and_then(|s| s.code());
        (code, server.stderr_text())
    }

    /// Its session's ID, from its ID line.
    pub fn session(&self) -> SessionId {
        self.session.expect("a started server has read its ID line")
    }

    /// Its socket, by `registry::socket_path`.
    pub fn socket(&self) -> PathBuf {
        registry::socket_path(&self.state, self.session())
            .unwrap_or_else(|e| panic!("registry::socket_path failed: {e:?}"))
    }

    /// A fresh connection to its socket through `registry::connect`, whose reads wait at most
    /// [`SERVER_START_WAIT`].
    pub fn connect(&self) -> UnixStream {
        let stream = registry::connect(&self.state, self.session()).unwrap_or_else(|e| {
            panic!(
                "registry::connect to session {} failed: {e:?}; the server's stderr reads:\n{}",
                self.session(),
                self.stderr_text()
            )
        });
        stream
            .set_read_timeout(Some(SERVER_START_WAIT))
            .expect("failed to set the connection's read timeout");
        stream
    }

    /// `session::identify` on a fresh connection.
    pub fn identify(&self) -> HelloReply {
        identify(self.connect()).unwrap_or_else(|e| {
            panic!(
                "session::identify of session {} failed: {e:?}",
                self.session()
            )
        })
    }

    /// A [`SessionClient`] on a fresh connection, once its replica holds the first flush. It
    /// points the test's `WOLF_STATE_DIR` at the throwaway dir first, since a client opens the
    /// recency stores.
    pub fn client(&self) -> (SessionClient, FlushWaiter) {
        hermetic_state_dir();
        let (wake, waiter) = wake_channel();
        let client = SessionClient::connect(self.connect(), wake, ClientOptions::default())
            .unwrap_or_else(|e| panic!("SessionClient::connect to the server failed: {e:?}"));
        waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
        (client, waiter)
    }

    /// Ends the session with a forced `end` and waits [`FLUSH_TIMEOUT`] for the process to
    /// exit 0.
    pub fn end(mut self) {
        let session = self.session();
        let reply = end_session(self.connect(), true)
            .unwrap_or_else(|e| panic!("a forced end of session {session} failed: {e:?}"));
        assert!(
            reply.ended,
            "a forced end must end session {session}; it answered {reply:?}"
        );
        let status = self.wait_exit(FLUSH_TIMEOUT);
        assert!(
            status.is_some_and(|s| s.success()),
            "the server of session {session} must exit 0 within {FLUSH_TIMEOUT:?} of a forced \
             end it answered; its exit status is {status:?} (None is still running), and its \
             stderr reads:\n{}",
            self.stderr_text()
        );
    }

    /// Kills the process with SIGKILL and reaps it.
    pub fn kill(mut self) {
        let _ = self.child.kill();
        self.child.wait().expect("failed to reap the killed server");
    }

    /// Waits up to `timeout` for the process to exit, and returns its status, `None` when it is
    /// still running.
    pub fn wait_exit(&mut self, timeout: Duration) -> Option<ExitStatus> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = self
                .child
                .try_wait()
                .expect("try_wait on the server failed")
            {
                return Some(status);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    /// What it has written to stderr.
    pub fn stderr_text(&self) -> String {
        std::fs::read_to_string(&self.stderr).unwrap_or_else(|e| format!("<unreadable: {e}>"))
    }
}

impl Drop for ServerChild {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// Puts at `path` a link to the temp dir's one copy of [`wolf_bin`], creating its directory,
/// through `wolf_test_support::link_executable`.
pub fn link_wolf_copy(path: &Path) {
    wolf_test_support::link_executable(path, &wolf_bin());
}

/// Writes at `path`, creating its directory, a script that creates `marker`, when given, and
/// then `exec`s the harness's pinned Neovim with its arguments.
pub fn write_nvim_script(path: &Path, marker: Option<&Path>) {
    create_parent(path);
    let touch = marker.map_or(String::new(), |m| format!(": > '{}'\n", m.display()));
    let script = format!(
        "#!/bin/sh\n{touch}exec '{}' \"$@\"\n",
        require_nvim_bin().display()
    );
    write_executable(path, script.as_bytes());
}

/// Writes at `path`, creating its directory, a copy of the harness's `init.lua` whose first line
/// creates `marker`.
pub fn write_marked_init_lua(path: &Path, marker: &Path) {
    create_parent(path);
    let source = server_init_lua();
    let body = std::fs::read_to_string(&source)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", source.display()));
    let marked = format!("vim.fn.writefile({{}}, '{}')\n{body}", marker.display());
    write_executable(path, marked.as_bytes());
}

/// Creates `path`'s directory.
fn create_parent(path: &Path) {
    let parent = path.parent().expect("a layout file has a directory");
    std::fs::create_dir_all(parent)
        .unwrap_or_else(|e| panic!("failed to create {}: {e}", parent.display()));
}
