//! Shared helpers for `wolf-core` integration tests.
//!
//! These tests drive a real, hermetic Neovim process (no mocks). The helpers the wolf-ffi and
//! wolf-gnome tests share live in the `wolf_test_support` crate and are re-exported here: the
//! nvim, `init.lua` and runfile resolution, the temp cwd and the hermetic `WOLF_STATE_DIR`,
//! [`config`] and [`config_in`], [`FlushWaiter`] and the wake channels, [`start_core_sized`],
//! the terminal-session helpers, and [`write_executable`], through which a test writes each script
//! or binary it runs. [`require_nvim_bin`] panics when no pinned Neovim resolves, because these
//! test bodies handle no skip.
//!
//! The helpers defined below are wolf-core's own: [`poll_until`], [`short_tempdir`], the temp
//! `.md` files and the `start_core_with_*` starters, the input constructors, [`ex_command`],
//! [`insert_text`], [`self_sigkill`], [`probe_values`] and [`shipped_en_spell_file`], the
//! notification counter [`count_notifications`] and [`notification_count`], the terminal extras
//! built on the shared session helpers, [`thread_names`] and [`child_labels`], and the browser
//! preview's loopback HTTP client:
//! [`HttpResponse`], [`own_host`], [`loopback_connect`], [`http_request`], [`http_get`], the URL
//! splitters [`port_from_url`], [`path_from_url`] and [`prefix_from_url`], and
//! [`wait_for_markdown_active`].

#![allow(dead_code, unused_imports)] // Not every helper is used by every test binary.

use std::io::{ErrorKind, Read as _};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use std::io::Write as _;

use wolf_core::{
    InputEvent, Key, KeyEvent, TerminalCommand, TerminalFrame, TerminalId, TerminalTarget, WolfCore,
};

pub use wolf_test_support::{
    config, config_in, deescape, frame_of, frame_text, fresh_cwd, hermetic_state_dir,
    init_lua_path, open_session, pin_default_shell, poll_frame, recording_wake_channel,
    require_nvim_bin, resolve_test_runfile, rg_bin_or_skip, sh_script, start_core_sized,
    wait_for_text, wake_channel, write_executable, FlushWaiter, WakeLog, DEFAULT_COLS,
    DEFAULT_ROWS, FLUSH_TIMEOUT, POLL_INTERVAL,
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

    // The attach flush lands during WolfCore::start, so this keys on the absolute seq >= 1; an
    // advance-based wait would baseline at 1 and block forever.
    waiter.wait_for_initial_flush(&core, FLUSH_TIMEOUT);

    // nvim flushes what it has drawn before answering a request, so the baseline fences off
    // those startup frames, but not a frame from work nvim schedules later.
    assert_ne!(
        core.current_tabpage(),
        0,
        "the startup barrier RPC (nvim_get_current_tabpage) failed, so the baseline taken after \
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

/// What `note.txt` holds when [`start_core_with_disk_conflict`] opens it.
pub const CONFLICT_ORIGINAL: &str = "first draft line\n";

/// The word [`start_core_with_disk_conflict`] appends to line 1 in Neovim and never saves.
pub const CONFLICT_EDIT: &str = "EDITED";

/// What [`start_core_with_disk_conflict`] writes to `note.txt` behind Neovim's back.
///
/// Its byte length differs from [`CONFLICT_ORIGINAL`]'s, so Neovim's size check sees the change
/// whatever the filesystem's mtime granularity, and it shares no word with either that text or
/// [`CONFLICT_EDIT`], so a test can tell the three apart on the grid and on disk.
pub const CONFLICT_DISK: &str = "rewritten outside Wolf by the test\n";

/// How far ahead of now [`start_core_with_disk_conflict`] sets the rewritten file's mtime, so
/// Neovim sees it as changed without the test sleeping out a coarse mtime clock.
const CONFLICT_MTIME_AHEAD: Duration = Duration::from_secs(10);

/// A core whose current buffer, `note.txt`, holds an unsaved edit while its file changed on disk:
/// what [`start_core_with_disk_conflict`] returns.
pub struct DiskConflict {
    /// The live core, with `note.txt` current and modified.
    pub core: WolfCore,
    /// The core's flush waiter.
    pub waiter: FlushWaiter,
    /// Keeps the core's cwd alive. It holds `note.txt`, and tests may put probe files in it.
    pub dir: tempfile::TempDir,
    /// The canonical path of `note.txt`.
    pub file: PathBuf,
}

/// Starts a core in a fresh canonical temp dir, opens `note.txt` there, appends
/// [`CONFLICT_EDIT`] to its line 1 without saving, then rewrites the file on disk with
/// [`CONFLICT_DISK`] and an mtime [`CONFLICT_MTIME_AHEAD`] in the future.
///
/// Neovim has not looked at the file again when this returns, so the next thing that checks it
/// (`:write`, or the `FocusGained` check of `nvim_ui_set_focus`) finds both sides changed.
///
/// It raises `updatetime` first, so `CursorHold`'s `:checktime` from `WolfAutoRead` cannot find
/// the conflict on Neovim's main loop before the test's own trigger does.
///
/// It calls no blocking query of the core (`current_tabpage`, `list_buffers` and the like),
/// because `nvim_liveness.rs` uses it in a case that asserts the input pump's own stall
/// handling, which one such call would clear behind its back.
pub fn start_core_with_disk_conflict() -> DiskConflict {
    let dir = tempfile::tempdir().expect("failed to create the conflict test's temp dir");
    let cwd = std::fs::canonicalize(dir.path()).expect("failed to canonicalize the temp dir");
    let file = cwd.join("note.txt");
    std::fs::write(&file, CONFLICT_ORIGINAL).expect("failed to write note.txt");

    let (wake, waiter) = wake_channel();
    let core = WolfCore::start(config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS), wake)
        .expect("WolfCore::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    waiter.wait_for_initial_flush(&core, FLUSH_TIMEOUT);

    ex_command(&core, "set updatetime=600000");

    core.send_input(InputEvent::Open { path: file.clone() });
    let original = CONFLICT_ORIGINAL.trim_end();
    poll_until(
        &waiter,
        "row 0 to show note.txt's original text after the open",
        || core.read_snapshot().active_grid().row_text(0),
        |row0| row0.contains(original),
    );

    core.send_input(ch('A'));
    type_str(&core, &format!(" {CONFLICT_EDIT}"));
    core.send_input(key(Key::Esc));
    let edited = format!("{original} {CONFLICT_EDIT}");
    poll_until(
        &waiter,
        "row 0 to show the unsaved edit appended to line 1",
        || core.read_snapshot().active_grid().row_text(0),
        |row0| row0.contains(&edited),
    );

    std::fs::write(&file, CONFLICT_DISK).expect("failed to rewrite note.txt behind Neovim");
    std::fs::File::options()
        .write(true)
        .open(&file)
        .and_then(|f| f.set_modified(std::time::SystemTime::now() + CONFLICT_MTIME_AHEAD))
        .expect("failed to move note.txt's mtime ahead");

    DiskConflict {
        core,
        waiter,
        dir,
        file,
    }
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
pub fn type_str(core: &WolfCore, s: &str) {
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
pub fn ex_command(core: &WolfCore, cmd: &str) {
    core.send_input(ch(':'));
    type_str(core, cmd);
    core.send_input(key(Key::Enter));
}

/// Inserts `text` at the cursor, returns to normal mode and waits for the edit's flush.
pub fn insert_text(core: &WolfCore, waiter: &FlushWaiter, text: &str) {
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
pub fn self_sigkill(core: &WolfCore) {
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
/// expression raised — and the panic names the exact command, and the active window and
/// its `win_buffers` entry as the snapshot holds them then.
pub fn probe_values(core: &WolfCore, exprs: &[&str], probe: &Path) -> Vec<String> {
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
                 raised, so writefile never ran. At the timeout the active window was {active:?}, \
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
pub fn count_notifications(core: &WolfCore) {
    ex_command(core, COUNT_NOTIFICATIONS_LUA);
}

/// How many `name` notifications Neovim has sent since the last [`count_notifications`], read
/// through [`probe_values`] at `probe`, so after every key sent before it. Panics when
/// [`count_notifications`] never ran, since the count it would read is then missing.
pub fn notification_count(core: &WolfCore, name: &str, probe: &Path) -> u64 {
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
pub fn shipped_en_spell_file(core: &WolfCore) -> PathBuf {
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
pub fn open_cat(
    core: &WolfCore,
    waiter: &FlushWaiter,
    target: TerminalTarget,
    prelude: &str,
) -> TerminalId {
    let id = open_session(core, target, cat_command(prelude));
    wait_for_text(core, waiter, id, CAT_READY);
    id
}

/// Waits for a session's shell to print `PID=<n>` and returns `n`.
pub fn wait_for_pid(core: &WolfCore, waiter: &FlushWaiter, id: TerminalId) -> u32 {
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
pub fn win_terminal(core: &WolfCore, win: i64) -> Option<TerminalId> {
    core.read_snapshot()
        .win_buffers
        .get(&win)
        .and_then(|buffer| buffer.terminal)
}

/// Every window whose `win_buffers` entry carries a session, with its session.
pub fn terminal_windows(core: &WolfCore) -> Vec<(i64, TerminalId)> {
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
pub fn active_window(core: &WolfCore, waiter: &FlushWaiter) -> i64 {
    poll_until(
        waiter,
        "the snapshot to name an active window",
        || core.read_snapshot().active_win,
        Option::is_some,
    )
    .expect("poll_until returned only once active_win was set")
}

/// The grid that shows window `win`, if the snapshot has one.
pub fn grid_of_win(core: &WolfCore, win: i64) -> Option<u64> {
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
pub fn run_line(core: &WolfCore, id: TerminalId, line: &str) {
    core.terminal_text(id, line);
    core.terminal_key(id, term_key(Key::Enter));
}

// --- The browser preview's loopback HTTP client ---------------------------------

/// What every URL `open_in_browser` returns starts with; the port follows it.
pub const LOOPBACK_URL_PREFIX: &str = "http://127.0.0.1:";

/// The HTTP head/body separator, matched byte-wise in a raw response.
const HTTP_HEAD_END: &[u8] = b"\r\n\r\n";

/// The most body characters [`HttpResponse::summary`] quotes. A rendered page's head inlines
/// about 1 MB of fonts, which a whole-body failure message would put past any log cap.
const BODY_EXCERPT_CHARS: usize = 160;

/// One HTTP response, read to EOF: its status code, its head as text (status line and
/// headers, without the blank line), and its body's raw bytes, never transcoded.
///
/// It has no `Debug`, so that no failure message prints a whole page by accident: use
/// [`HttpResponse::summary`].
pub struct HttpResponse {
    /// The code of the status line, e.g. `200`.
    pub status: u16,
    /// The status line and the header lines, joined by `\r\n`.
    pub head: String,
    /// The body's bytes.
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// The body, lossily decoded as UTF-8.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The trimmed value of the first header named `name`, in any case, or `None`.
    pub fn header(&self, name: &str) -> Option<String> {
        self.head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().to_owned())
        })
    }

    /// Whether one header line of the head is exactly `line`.
    pub fn has_header_line(&self, line: &str) -> bool {
        self.head.lines().skip(1).any(|candidate| candidate == line)
    }

    /// The status, the body's length and at most [`BODY_EXCERPT_CHARS`] of its text, for a
    /// failure message.
    pub fn summary(&self) -> String {
        let text = self.text();
        let excerpt: String = text.chars().take(BODY_EXCERPT_CHARS).collect();
        format!(
            "status {}, {} body bytes, starting {excerpt:?}",
            self.status,
            self.body.len()
        )
    }
}

/// The `Host` value the preview server answers: its own address and port.
pub fn own_host(port: u16) -> String {
    format!("127.0.0.1:{port}")
}

/// Connects to `127.0.0.1:<port>`, with every socket operation bounded by [`FLUSH_TIMEOUT`].
///
/// `None` means the port refused the connection, so nothing listens there any more. Any
/// other connect error panics, since it says nothing about whether the server runs. A
/// connection the kernel accepts is accepted by the server too, which counts as activity.
pub fn loopback_connect(port: u16) -> Option<TcpStream> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let stream = match TcpStream::connect_timeout(&addr, FLUSH_TIMEOUT) {
        Ok(stream) => stream,
        Err(e) if e.kind() == ErrorKind::ConnectionRefused => return None,
        Err(e) => panic!(
            "connecting to 127.0.0.1:{port} failed with neither an accept nor a refusal, so \
             it cannot tell whether the preview server runs: {e}"
        ),
    };
    stream
        .set_read_timeout(Some(FLUSH_TIMEOUT))
        .expect("failed to set read timeout");
    stream
        .set_write_timeout(Some(FLUSH_TIMEOUT))
        .expect("failed to set write timeout");
    Some(stream)
}

/// Sends `GET <path> HTTP/1.1` with `Connection: close` and, when `host` is `Some`, that
/// `Host` header, then reads the response to EOF. `None` when the port refused the connection.
///
/// Hand-rolled on `std::net`: an HTTP-client crate is denylisted from the Bazel test deps.
/// `path` is sent verbatim, so a `..` or `%2e%2e` in it reaches the server as written.
pub fn http_request(port: u16, path: &str, host: Option<&str>) -> Option<HttpResponse> {
    let mut stream = loopback_connect(port)?;
    let host_line = host.map_or_else(String::new, |host| format!("Host: {host}\r\n"));
    let request = format!("GET {path} HTTP/1.1\r\n{host_line}Connection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .unwrap_or_else(|e| panic!("failed to write GET {path}: {e}"));
    stream
        .flush()
        .unwrap_or_else(|e| panic!("failed to flush GET {path}: {e}"));

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .unwrap_or_else(|e| panic!("failed to read the response to GET {path}: {e}"));

    let sep = raw
        .windows(HTTP_HEAD_END.len())
        .position(|w| w == HTTP_HEAD_END)
        .unwrap_or_else(|| {
            panic!(
                "the response to GET {path} has no head/body separator ({} bytes)",
                raw.len()
            )
        });
    let head = String::from_utf8_lossy(&raw[..sep]).into_owned();
    let body = raw[sep + HTTP_HEAD_END.len()..].to_vec();
    let status_line = head.lines().next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("no status code in {status_line:?} for GET {path}"));
    Some(HttpResponse { status, head, body })
}

/// [`http_request`] with the server's [`own_host`], panicking when the port refuses.
pub fn http_get(port: u16, path: &str) -> HttpResponse {
    http_request(port, path, Some(&own_host(port))).unwrap_or_else(|| {
        panic!(
            "127.0.0.1:{port} refused the connection for GET {path}: the preview server is \
             not listening"
        )
    })
}

/// The part of a loopback URL after [`LOOPBACK_URL_PREFIX`], panicking on another shape.
fn after_loopback_prefix(url: &str) -> &str {
    url.strip_prefix(LOOPBACK_URL_PREFIX)
        .unwrap_or_else(|| panic!("url {url:?} must start with {LOOPBACK_URL_PREFIX:?}"))
}

/// The port of an `http://127.0.0.1:<port>/…` URL.
pub fn port_from_url(url: &str) -> u16 {
    let rest = after_loopback_prefix(url);
    let port = rest.split('/').next().unwrap_or_default();
    port.parse::<u16>()
        .unwrap_or_else(|e| panic!("port {port:?} in url {url:?} is not a u16: {e}"))
}

/// The path of an `http://127.0.0.1:<port>/…` URL, from the `/` after the port.
pub fn path_from_url(url: &str) -> String {
    let rest = after_loopback_prefix(url);
    let slash = rest
        .find('/')
        .unwrap_or_else(|| panic!("url {url:?} has no path after the port"));
    rest[slash..].to_owned()
}

/// `/<segment>`, the first segment of the URL's path: the preview server's path prefix.
/// Panics when the path has no non-empty first segment.
pub fn prefix_from_url(url: &str) -> String {
    let path = path_from_url(url);
    let segment = path[1..].split('/').next().unwrap_or_default();
    assert!(
        !segment.is_empty(),
        "url {url:?} has no first path segment, so it carries no path prefix"
    );
    format!("/{segment}")
}

/// Polls until `core.is_markdown_active()` is true. The markdown gate is fed by the
/// out-of-band `wolf_current_file` notification, so it may lag the open's flush.
pub fn wait_for_markdown_active(core: &WolfCore, waiter: &FlushWaiter) {
    poll_until(
        waiter,
        "is_markdown_active() to become true after opening a .md buffer",
        || core.is_markdown_active(),
        |&active| active,
    );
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
