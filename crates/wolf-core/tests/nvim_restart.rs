//! Integration test for RESTART + Tier-1 RESTORE: when the captive Neovim dies,
//! `WolfCore::restart_nvim()` respawns it in place, in the working directory the dead
//! Neovim had moved to, and reopens the file-backed buffers that were open (the
//! Tier-1 open-file mirror, read BEFORE the restart wiped it), the active one last.
//!
//! Tier-1 now also includes named-but-unsaved `Untitled.md` buffers (the
//! anonymous-buffer feature names the startup buffer `Untitled.md`). Reopening such a
//! buffer via `:e` is exactly what drives Neovim's swap-based recovery of unsaved
//! edits, so it legitimately joins the crash-reopen set; excluding it would
//! permanently lose those edits.
//!
//! Drives a REAL, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by
//! `common::require_nvim_bin`) — no mocks.
//!
//! ## Surface under test
//!
//!   * `WolfCore::liveness(&self) -> wolf_core::Liveness`.
//!   * `WolfCore::restart_nvim(&self) -> Result<(), _>` — kill-if-needed, respawn
//!     in the same cwd, re-run the setup chain, then change to the directory the
//!     dead nvim was in and reopen its open files; post-`Ok` contract: `liveness()`
//!     is `Alive`, and `list_buffers()` holds the reopened files once their opens
//!     apply.
//!   * `WolfCore::open_files(&self) -> Option<TabFiles>` where
//!     `TabFiles { active: Option<PathBuf>, files: Vec<PathBuf> }` — the
//!     out-of-band Tier-1 mirror (buflisted file set + the current window's path),
//!     which the restart reads.
//!   * The restart's reset: after `Ok(true)` the snapshot holds none of the dead
//!     nvim's windows or command line, `seq` never goes back, and no layout intent
//!     or navigation history of the dead nvim's windows is left. A fresh nvim
//!     numbers its windows from 1000 again, so anything kept would be read as the
//!     fresh nvim's.
//!   * `WolfCore::may_auto_restart(&self) -> bool` — whether core restarts its dead nvim
//!     by itself: one answer per death, and `false` once `wolf_core::AUTO_RESTART_LIMIT`
//!     restarts began within `wolf_core::AUTO_RESTART_WINDOW`. `restart_nvim` never asks it.
//!   * Evidence tests, green on the base code: every death mode (SIGKILL with a
//!     surviving child, SIGTERM, a scripted `qa!`, `:cq`) is seen and restarted on
//!     one core; a death releases a call waiting on nvim; a restart leaves a
//!     sibling core alone.
//!
//! ## Conventions (mirroring `tabpages.rs`)
//!
//! The mirror + buffer list arrive across flushes / out-of-band notifications, so
//! we POLL with a generous timeout, draining wakes. macOS `/tmp`/`/var` are
//! symlinks, so every path comparison is canonicalized.

mod common;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::{
    ch, ex_command, key, poll_until, probe_values, self_sigkill, temp_md, type_str, FlushWaiter,
    FLUSH_TIMEOUT, POLL_INTERVAL,
};
use wolf_core::{
    InputEvent, Key, LayoutIntent, Liveness, Snapshot, WinBuffer, WolfCore, AUTO_RESTART_LIMIT,
};

/// Distinctive fixture bodies so a wrong buffer cannot fake a pass.
const DOC_A: &str = "# Alpha fixture\n";
/// The second fixture's body.
const DOC_B: &str = "# Bravo fixture\n";
/// The third fixture's body.
const DOC_C: &str = "# Charlie fixture\n";

/// The scheme every Neovim terminal buffer's name begins with
/// (`term://<cwd>//<pid>:<command>`).
///
/// Re-typed here as a literal rather than read from core, so a change to the
/// production constant fails this test instead of moving with it.
const TERMINAL_SCHEME: &str = "term://";

/// How long to let late `wolf_open_files` emits land before the mirror is read.
///
/// Generous, and deliberately a settle rather than another poll — see
/// [`open_files_omits_special_buffers`] for why no level-triggered predicate can
/// do this job. Mirrors `nav_history_live.rs`'s `HISTORY_SETTLE`.
const MIRROR_SETTLE: Duration = Duration::from_secs(2);

/// How long to wait after the sacrificial key so the pump has taken it as a batch of its own
/// and is waiting on the held guard to dismiss the toast. Far above `INPUT_COALESCE_DELAY`
/// (8 ms), so the events sent after it cannot join that batch.
const PUMP_STALL_SETTLE: Duration = Duration::from_millis(500);

/// The error the restart-typing case shows in the toast before nvim is killed, so that the
/// sacrificial key finds a toast to dismiss.
const STALL_TOAST_MARKER: &str = "stalltoastpapa";

/// How long to let the queued events land on the fresh nvim, and their redraws on the
/// snapshot, before the command line is read.
const STALE_INPUT_SETTLE: Duration = Duration::from_secs(1);

/// Text pasted while the pump is stalled across the restart. Distinct from every other marker
/// and from anything a fresh nvim's buffer could hold.
const STALE_PASTE_MARKER: &str = "stalepastekilo";

/// Text typed in insert mode while the pump is stalled across the restart.
const STALE_KEY_MARKER: &str = "stalekeyslima";

/// An Ex command typed after `:` while the pump is stalled, never followed by Enter.
const STALE_HALF_TYPED_CMD: &str = "echo 4711";

/// Text typed after the restart, the positive control that post-swap typing is delivered.
const CONTROL_MARKER: &str = "freshkeysmike";

/// Text typed after `:` and left open, never followed by Enter, while nvim is killed from
/// outside. Holds no whitespace, so no `init.lua` abbreviation can expand it.
const OPEN_CMDLINE_MARKER: &str = "opencmdlineoscar";

/// The grid size requested while the pump is stalled. Distinct from the defaults the core
/// starts and respawns at, so `&columns` tells "applied" from "dropped".
const STALE_COLS: u16 = common::DEFAULT_COLS + 20;
/// See [`STALE_COLS`].
const STALE_ROWS: u16 = common::DEFAULT_ROWS + 6;

/// How long a freshly started core is left alone before its `seq` is read as the number of
/// flushes a fresh nvim makes by itself.
const STARTUP_SETTLE: Duration = Duration::from_secs(1);

/// How many times a fresh nvim's own startup flushes the flushes driven before the kill must
/// cover; see [`restart_drops_the_dead_nvims_windows_and_command_line`].
const SEQ_MARGIN_FACTOR: u64 = 4;

/// Flushes driven before the kill on top of [`SEQ_MARGIN_FACTOR`], so a startup measured at
/// one or two flushes still leaves a clear gap.
const MIN_FLUSHES_BEFORE_KILL: u64 = 20;

/// How long to let the fresh nvim's late setup emits land after the restart before the
/// snapshot, the intents or the history are read.
const RESTART_SETTLE: Duration = Duration::from_secs(1);

/// The four ways the captive nvim can end that the liveness check must see, each as the Ex
/// commands that end it, typed in order. Round 1's job is a child process that outlives the
/// SIGKILL, so the round also shows that a surviving child cannot hold nvim's stdout open.
///
/// A typed `:qa!` is not a round: `init.lua`'s command-line routing hands it to `do_quit`, a
/// tab close by design, which `commands.rs`'s `ex_qa_bang_forces_close_tab_when_modified` pins.
/// Round 3 therefore runs `qa!` through `vim.cmd`, as a script or plugin would: `init.lua`
/// reads only the typed line, a `lua` one here, and `vim.cmd` runs its command without one.
const DEATH_MODES: [(&str, &[&str]); 4] = [
    (
        "SIGKILL with a surviving child job",
        &[
            "lua vim.fn.jobstart({'sleep', '30'})",
            "lua (vim.uv or vim.loop).kill(vim.fn.getpid(), 9)",
        ],
    ),
    (
        "SIGTERM",
        &["lua (vim.uv or vim.loop).kill(vim.fn.getpid(), 15)"],
    ),
    ("a scripted qa!", &["lua vim.cmd('qa!')"]),
    (":cq", &["cq"]),
];

/// How long nvim is wedged in [`a_death_while_requests_wait_on_nvim_releases_them`], far past
/// the kill, so only the death can end the wait.
const WEDGE_SLEEP_MS: u64 = 20_000;

/// How long after the wedge starts a child shell SIGKILLs nvim, in seconds. Long enough that
/// the timed call is surely issued while nvim is alive, short against
/// [`WAITER_RELEASE_BUDGET`].
const WEDGE_KILL_DELAY_S: f64 = 1.5;

/// How long after the wedge command the sacrificial key is sent, so that nvim has started
/// its sleep and the pump's call for the key waits on it.
const WEDGE_SETTLE: Duration = Duration::from_millis(100);

/// The bound on a call made while nvim is wedged and about to be killed. Under the default
/// 5 s RPC budget, so a call that returns only at its own timeout was not released by the
/// death; above [`WEDGE_KILL_DELAY_S`] with a margin for a loaded host.
const WAITER_RELEASE_BUDGET: Duration = Duration::from_secs(4);

/// Burns `dur` draining wakes, so late out-of-band notifications land BEFORE the
/// assertion that reads what they carry. Mirrors `nav_history_live.rs::settle`.
fn settle(waiter: &FlushWaiter, dur: Duration) {
    let deadline = Instant::now() + dur;
    while Instant::now() < deadline {
        waiter.drain();
        sleep(POLL_INTERVAL);
    }
}

/// Whether `b` is a window showing a scripted Neovim terminal that already carries its
/// `term://<cwd>//<pid>:<cmd>` name, and is neither the drawer nor a core session's pane.
///
/// The name is what `init.lua`'s `listed_files()` would report without its `buftype` filter:
/// an unnamed buffer is dropped from the mirror by a rule that has nothing to do with it.
fn is_named_scripted_terminal(b: &WinBuffer) -> bool {
    !b.is_drawer
        && b.terminal.is_none()
        && b.path
            .as_deref()
            .and_then(|p| p.to_str())
            .is_some_and(|s| s.starts_with(TERMINAL_SCHEME))
}

/// The live captive nvim's pid, read through a file probe at `probe`.
fn nvim_pid(core: &WolfCore, probe: &Path) -> u32 {
    let pid_text = probe_values(core, &["getpid()"], probe).remove(0);
    pid_text.parse().unwrap_or_else(|e| {
        panic!("nvim's getpid() must read back as a u32 pid, got {pid_text:?}: {e}")
    })
}

/// SIGKILLs `pid`, the captive nvim, from the test process rather than through nvim's input.
fn kill_from_outside(pid: u32) {
    let status = std::process::Command::new("sh")
        .args(["-c", &format!("kill -9 {pid}")])
        .status()
        .expect("failed to run sh for the kill");
    assert!(
        status.success(),
        "`kill -9 {pid}` must succeed on the live captive nvim, got {status}: a failure means \
         the pid read through getpid() is not a process this test may signal, or it is gone"
    );
}

/// Whether the published toast shows `marker` and is not a prompt.
fn toast_shows(snap: &Snapshot, marker: &str) -> bool {
    let text: String = snap
        .toast
        .lines()
        .iter()
        .flatten()
        .map(|chunk| chunk.text.as_str())
        .collect();
    snap.toast.visible && !snap.toast.is_prompt() && text.contains(marker)
}

/// Canonicalizes `p`, falling back to the raw path when it cannot be resolved
/// (the mirror uses the same raw fallback), for symlink-robust comparison.
fn norm(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Waits for the initial editor window after attach.
fn wait_for_initial_window(core: &WolfCore, waiter: &FlushWaiter) {
    poll_until(
        waiter,
        "the initial editor window to appear after attach",
        || !core.read_snapshot().windows.is_empty(),
        |&ok| ok,
    );
}

/// Whether `list_buffers()` currently contains a buffer whose (canonicalized) name
/// equals `want`.
fn listed_has(core: &WolfCore, want: &Path) -> bool {
    core.list_buffers()
        .iter()
        .any(|b| !b.name.is_empty() && norm(Path::new(&b.name)) == want)
}

/// The window handles of every entry in the snapshot's `windows`, sorted.
fn window_handles(core: &WolfCore) -> Vec<i64> {
    let mut wins: Vec<i64> = core
        .read_snapshot()
        .windows
        .values()
        .map(|w| w.win)
        .collect();
    wins.sort_unstable();
    wins
}

/// Waits for the attach to report an active window that `windows` also holds, and returns
/// its handle.
fn attach_and_first_window(core: &WolfCore, waiter: &FlushWaiter) -> i64 {
    poll_until(
        waiter,
        "the attach to report an active window that the snapshot's windows also hold",
        || {
            let snap = core.read_snapshot();
            snap.active_win
                .filter(|a| snap.windows.values().any(|w| w.win == *a))
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the active window was Some")
}

/// Drives at least `n` redraw flushes by typing and erasing one character in insert mode,
/// then leaves insert mode.
fn drive_flushes(core: &WolfCore, waiter: &FlushWaiter, n: u64) {
    core.send_input(ch('i'));
    for i in 0..n {
        let event = if i % 2 == 0 {
            ch('x')
        } else {
            key(Key::Backspace)
        };
        waiter.wait_for_flush(core, FLUSH_TIMEOUT, || core.send_input(event));
    }
    core.send_input(key(Key::Esc));
}

/// Types `marker` at the start of the current buffer in insert mode, then leaves it.
fn type_marker(core: &WolfCore, marker: &str) {
    core.send_input(ch('i'));
    type_str(core, marker);
    core.send_input(key(Key::Esc));
}

/// Line 1 of the live nvim's current buffer, read through a file probe.
fn first_line(core: &WolfCore, probe: &Path) -> String {
    probe_values(core, &["getline(1)"], probe).remove(0)
}

/// Polls until `core` reports `Dead`, naming `what` killed it in the timeout panic.
fn wait_for_dead(core: &WolfCore, waiter: &FlushWaiter, what: &str) {
    poll_until(
        waiter,
        &format!("liveness() to become Dead after {what}"),
        || core.liveness(),
        |l| *l == Liveness::Dead,
    );
}

/// The display of each row of window `win`'s history menu.
fn history_rows(core: &WolfCore, win: i64) -> Vec<String> {
    core.history_entries(win)
        .into_iter()
        .map(|row| row.display)
        .collect()
}

/// Calls `restart_nvim()` on a dead core and asserts it respawned to `Alive`.
fn restart_from_dead(core: &WolfCore, what: &str) {
    let restarted = core
        .restart_nvim()
        .unwrap_or_else(|e| panic!("restart_nvim after {what} must be Ok, got {e:?}"));
    assert!(
        restarted,
        "restart_nvim() after {what} must report an actual respawn (Ok(true)); Ok(false) means \
         it saw an Alive core or a restart already in flight and left the dead nvim in place"
    );
    assert_eq!(
        core.liveness(),
        Liveness::Alive,
        "after the restart that followed {what} the captive nvim must be Alive again"
    );
}

/// SV19: a crashed nvim restarts in place and core reopens the Tier-1 open-file set it read
/// before the restart, with no `Open` from the test, the active file last, so it is current.
#[test]
fn restart_reopens_the_open_files_active_last() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    wait_for_initial_window(&core, &waiter);

    // Open two file-backed buffers. `b` opens LAST, so it is
    // the active buffer.
    let file_a = temp_md(DOC_A);
    let file_b = temp_md(DOC_B);
    let canon_a = norm(file_a.path());
    let canon_b = norm(file_b.path());

    waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || {
        core.send_input(InputEvent::Open {
            path: file_a.path().to_path_buf(),
        });
    });
    waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || {
        core.send_input(InputEvent::Open {
            path: file_b.path().to_path_buf(),
        });
    });

    // The mirror reflects BOTH file paths AND the active path (b).
    poll_until(
        &waiter,
        "open_files to mirror both files with active = b",
        || match core.open_files() {
            Some(tf) => {
                let files: HashSet<PathBuf> = tf.files.iter().map(|p| norm(p)).collect();
                let active_is_b = tf.active.as_deref().map(norm) == Some(canon_b.clone());
                files.contains(&canon_a) && files.contains(&canon_b) && active_is_b
            }
            None => false,
        },
        |&ok| ok,
    );
    let mirror = core
        .open_files()
        .expect("mirror must be present before the restart");
    // The two fixtures plus the never-saved `Untitled.md`, which must stay in the Tier-1 set.
    assert_eq!(
        mirror.files.len(),
        3,
        "the Tier-1 mirror must contain the two open files PLUS the startup \
         named-but-unsaved Untitled.md, got {:?}",
        mirror.files
    );
    // Positive proof that the startup Untitled.md is in the mirror (matched by
    // basename — its path is `<cwd>/Untitled.md`, which is never written to disk).
    assert!(
        mirror
            .files
            .iter()
            .any(|p| p.file_name().and_then(|s| s.to_str()) == Some("Untitled.md")),
        "the Tier-1 mirror must include the named-but-unsaved startup Untitled.md, got {:?}",
        mirror.files
    );

    // Crash nvim and wait for the Dead transition.
    self_sigkill(&core);
    wait_for_dead(&core, &waiter, "the SIGKILL");
    restart_from_dead(&core, "the SIGKILL");

    poll_until(
        &waiter,
        "both fixtures to be listed again after the restart, with no Open sent by the test; a \
         timeout means the restart reopened nothing",
        || listed_has(&core, &canon_a) && listed_has(&core, &canon_b),
        |&ok| ok,
    );
    // Every reopen was queued at once by the restart, so a later one may still be applying.
    settle(&waiter, RESTART_SETTLE);
    let current = core.read_snapshot().current_file.clone();
    assert_eq!(
        current.as_deref().map(norm),
        Some(canon_b.clone()),
        "the active file before the crash, b, must be current once every reopened file has \
         been opened, since it is reopened last; another file means the active one was not \
         opened last"
    );

    core.shutdown().expect("shutdown should be Ok");
    drop((file_a, file_b));
}

/// SV20: a restart puts back the working directory the dead nvim had moved to.
#[test]
fn restart_puts_back_a_moved_working_directory() {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let moved = cwd.join("moved");
    std::fs::create_dir(&moved).expect("failed to create the subdirectory");
    let probes = tempfile::tempdir().expect("failed to create the probe dir");
    let probe = probes.path().join("cwd.txt");
    let (core, waiter) = common::start_core_at(cwd.clone());
    wait_for_initial_window(&core, &waiter);

    core.send_input(InputEvent::Chdir {
        path: moved.clone(),
    });
    poll_until(
        &waiter,
        "premise: live_cwd() to follow the Chdir into the subdirectory",
        || core.live_cwd(),
        |live| live.as_deref() == Some(moved.as_path()),
    );

    self_sigkill(&core);
    wait_for_dead(&core, &waiter, "the SIGKILL");
    restart_from_dead(&core, "the SIGKILL");

    // Read from the fresh nvim itself: core's tracked cwd could still hold the dead nvim's.
    let fresh = norm(Path::new(
        &probe_values(&core, &["getcwd()"], &probe).remove(0),
    ));
    assert_eq!(
        fresh,
        moved,
        "the restarted nvim must be back in {}, where the dead one had moved to; {} means the \
         restart left it in the directory it was launched in",
        moved.display(),
        cwd.display()
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The Tier-1 crash mirror carries no special buffer: with a scripted Neovim terminal
/// focused, `open_files` reports no `term://` entry and no active path, so
/// core's `reopen_order` cannot replay one.
///
/// ## Why this matters — MEASURED, not assumed
///
/// The replay of a terminal buffer does not fail harmlessly. A front-end replays the mirror
/// through `InputEvent::Open`, whose `:edit` runs through `init.lua`'s `wolf_path_cmd`, and
/// that helper gives the relative `term://…` name a `./` prefix. Measured with the helper's
/// call against the pinned nvim 0.12.6, the replay opens an empty ordinary buffer named
/// `<cwd>/./term://…`, starts no job and reports no error. The restored window then shows a
/// blank buffer named after the shell instead of the terminal.
///
/// Wolf's own terminals are unnamed `nofile` placeholders and never reach the mirror by
/// name. A script can still make a Neovim terminal (`jobstart({term=true})`), so the
/// mirror filters on `buftype ~= ""`, which this test drives with one.
///
/// ## Why focus leaves the terminal and comes back
///
/// `botright new` fires `BufEnter` on a buffer that is still unnamed, and `jobstart` names
/// it afterwards. Whether a LATER emit re-reports the buffer once it is named rests on
/// `BufFilePost` firing at the rename, and no level-triggered predicate could tell "the
/// terminal was filtered out" from "the emit has not seen the name yet". Two `wincmd p`
/// re-enter the named buffer, which fires `WinEnter` and `BufEnter`, both in
/// `wolf_setup_open_files`' autocmd list, so the emit that follows sees the terminal as
/// listed and as the active buffer. Only the filter can then keep it out.
#[test]
fn open_files_omits_special_buffers() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    wait_for_initial_window(&core, &waiter);

    // One real file, so the mirror has something in it that is NOT the terminal and
    // an empty answer cannot pass for a filtered one.
    let fixture = temp_md(DOC_A);
    let canon_fixture = norm(fixture.path());
    waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || {
        core.send_input(InputEvent::Open {
            path: fixture.path().to_path_buf(),
        });
    });

    // Baseline: the mirror is live and reports the fixture as the ACTIVE file.
    poll_until(
        &waiter,
        "the open-file mirror to report the fixture as the active file",
        || {
            core.open_files().is_some_and(|tf| {
                tf.active.as_deref().map(norm) == Some(canon_fixture.clone())
                    && tf.files.iter().any(|p| norm(p) == canon_fixture)
            })
        },
        |&ok| ok,
    );

    // A scripted terminal, as a plugin would make one. `botright new` opens an empty buffer for
    // the terminal, as Neovim's own `:new` does.
    ex_command(
        &core,
        "botright new | call jobstart(['/bin/sh'], {'term': v:true})",
    );
    poll_until(
        &waiter,
        "win_buffers to report the scripted terminal carrying its term:// name",
        || {
            core.read_snapshot()
                .win_buffers
                .values()
                .any(is_named_scripted_terminal)
        },
        |&ok| ok,
    );

    // Leave and re-enter the named terminal, so an emit runs with it listed and active.
    ex_command(&core, "wincmd p");
    ex_command(&core, "wincmd p");

    // Read the terminal's live name from a different snapshot map, so the assertion compares
    // two independently reported values rather than a literal typed here.
    let terminal_name: PathBuf = {
        let snap = core.read_snapshot();
        snap.win_buffers
            .values()
            .find(|b| is_named_scripted_terminal(b))
            .and_then(|b| b.path.clone())
            .expect("the poll above already matched a NAMED scripted terminal")
    };

    settle(&waiter, MIRROR_SETTLE);
    let focused_terminal = {
        let snap = core.read_snapshot();
        snap.active_win
            .and_then(|win| snap.win_buffers.get(&win))
            .is_some_and(is_named_scripted_terminal)
    };
    assert!(
        focused_terminal,
        "the two `wincmd p` must leave the scripted terminal focused, or the active-path \
         assertion below proves nothing"
    );

    let mirror = core
        .open_files()
        .expect("the open-file mirror must still be present with the terminal open");

    assert_eq!(
        mirror.active, None,
        "with the scripted terminal focused the active buffer IS a terminal, \
         which is not a file to reopen, so the mirror must report NO active file. A \
         `Some(\"term://…\")` means the active path is not filtered on `buftype`, and \
         core's `reopen_order` puts `active` LAST so a post-crash window would come \
         back focused on an empty buffer named after the terminal. Full mirror: {:?}",
        mirror.files
    );

    let terminal_entries: Vec<&PathBuf> = mirror
        .files
        .iter()
        .filter(|p| p.to_str().is_some_and(|s| s.starts_with(TERMINAL_SCHEME)))
        .collect();
    assert!(
        terminal_entries.is_empty(),
        "the crash mirror must carry no terminal buffer at all, but {} of its entries \
         begin with `{TERMINAL_SCHEME}`: {terminal_entries:?}. Each one is a name the \
         front-end would replay through `InputEvent::Open` after a crash, which opens an \
         empty buffer named after the terminal in its place, with no error and no message.",
        terminal_entries.len()
    );
    assert!(
        !mirror.files.contains(&terminal_name),
        "the terminal's own buffer name, as `win_buffers` reports it ({terminal_name:?}), \
         must be absent from the mirror, so a renamed scheme cannot hide the defect the \
         previous assertion describes. Mirror: {:?}",
        mirror.files
    );

    // Positive halves: the mirror is a real, populated set that simply excludes the
    // terminal — not an empty one that would satisfy the negatives by itself.
    assert!(
        mirror.files.iter().any(|p| norm(p) == canon_fixture),
        "the fixture opened before the terminal must still be in the mirror ({:?}); \
         without this the assertions above would also pass for a mirror that had gone \
         empty or vanished",
        mirror.files
    );
    assert!(
        mirror
            .files
            .iter()
            .any(|p| p.file_name().and_then(|s| s.to_str()) == Some("Untitled.md")),
        "the named-but-unsaved startup Untitled.md must still be in the mirror, got \
         {:?}",
        mirror.files
    );
    assert_eq!(
        mirror.files.len(),
        2,
        "a session with a scripted terminal mirrors exactly two FILES — the startup \
         Untitled.md and the fixture. Three means the terminal buffer leaked in; one \
         means something unrelated to this filter dropped a real file. Got {:?}",
        mirror.files
    );

    core.shutdown().expect("shutdown should be Ok");
    drop(fixture);
}

/// A restart request on a HEALTHY (Alive) core is intentionally a NO-OP: at the
/// core level `restart_nvim()` returns `Ok(false)` (false = no respawn happened)
/// without tearing down the live nvim, so the FFI `restart()` reports "nothing
/// changed" and nothing is rebound or reopened. The actual teardown+respawn path (`Ok(true)`) is covered
/// by `restart_reopens_the_open_files_active_last` from a Dead state. This pins the
/// no-op contract (the `Alive` check, behind the `restarting` reentrancy guard).
#[test]
fn restart_on_live_core_is_a_noop_ok_false() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    wait_for_initial_window(&core, &waiter);

    // A restart on an already-Alive core must be a no-op: Ok(false), NOT a respawn.
    let respawned = core
        .restart_nvim()
        .expect("restart_nvim on a live core should be Ok");
    assert!(
        !respawned,
        "restart_nvim() on an Alive core must be a NO-OP (Ok(false)), not a respawn"
    );
    assert_eq!(
        core.liveness(),
        Liveness::Alive,
        "a no-op restart must leave the live nvim Alive"
    );

    // A second request is likewise a harmless no-op (Ok(false)).
    let respawned_again = core
        .restart_nvim()
        .expect("a repeated restart on a live core should be Ok");
    assert!(
        !respawned_again,
        "a repeated restart_nvim() on an Alive core must also be a NO-OP (Ok(false))"
    );

    // The nvim was never disturbed: a blocking query answers normally. A live nvim always lists
    // its startup buffer, and a dead or wedged one answers with the empty fallback.
    assert!(
        !core.list_buffers().is_empty(),
        "list_buffers() answered with an empty list after the no-op restart requests: the \
         query got no answer, so the requests disturbed the live nvim"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Typing queued before a restart's handle swap never reaches the fresh nvim, so a half-typed
/// `:` command cannot arrive there as keys. State queued alongside it (a resize) still applies.
///
/// ## Why the pump is stalled with a read guard
///
/// The simple version of this test (kill, send keys while `Dead`, restart, look) passes with
/// or without the discard, so it cannot fail. nvim-rs 0.9.2 writes each call straight to the
/// child's stdin with no buffer, so a call against a dead nvim fails at once with EPIPE. The
/// pump drains its queue `INPUT_COALESCE_DELAY` (8 ms) after the first event, against
/// whatever handle it reads, and a respawn takes far longer. Keys sent while `Dead` therefore
/// die against the dead handle before the swap. Only keys still queued at the swap can reach
/// the fresh nvim, and the stall puts them there deterministically.
///
/// The pump takes the snapshot write lock for a key, mouse or scroll event only while a toast
/// that is not a prompt shows, to dismiss it before the event applies. So the test puts one up
/// with `echo_error`, which is not dismissing input, and asserts it still shows once nvim is
/// dead. Holding a [`wolf_core::SnapshotReadGuard`] then keeps the sacrificial `Esc` waiting on
/// the guard, and every event sent after it stays queued until the guard drops after the
/// restart. Holding the guard across `restart_nvim()` is safe: a snapshot writer waits for the
/// guard asleep on the runtime's timer while nvim-rs keeps answering RPCs, and no setup step
/// waits on a redraw. Nothing else may read the snapshot while the guard is held.
///
/// ## Why nvim is killed from outside
///
/// A `:lua` kill is typed, and typed keys would dismiss the toast the stall rests on. The test
/// therefore SIGKILLs nvim's pid from its own process. The probe that read the pid closed its
/// command line before the toast showed, since `echo_error` is queued behind it, and the test
/// asserts that precondition. The command-line assertion after the restart then depends only
/// on the queued input, not on the restart clearing the dead nvim's command line, which
/// [`restart_drops_the_dead_nvims_windows_and_command_line`] pins.
///
/// ## What `&columns` pins
///
/// The resize is queued in the same stall as the typing. `&columns` equal to [`STALE_COLS`]
/// proves stale state still applies, so the rule drops typing rather than everything queued.
#[test]
fn typing_queued_before_restart_never_reaches_the_fresh_nvim() {
    let dir = tempfile::tempdir().expect("failed to create probe tempdir");
    let probe = dir.path().join("probe.txt");
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    wait_for_initial_window(&core, &waiter);

    let pid = nvim_pid(&core, &probe);
    core.echo_error(STALL_TOAST_MARKER);
    poll_until(
        &waiter,
        &format!("premise: echo_error to show {STALL_TOAST_MARKER:?} in the toast before the kill"),
        || toast_shows(&core.read_snapshot(), STALL_TOAST_MARKER),
        |&ok| ok,
    );
    kill_from_outside(pid);
    wait_for_dead(&core, &waiter, "the SIGKILL");
    {
        let snap = core.read_snapshot();
        assert!(
            !snap.cmdline.active,
            "precondition: the snapshot's command line must be closed once the old nvim is \
             dead, or the command-line assertion after the restart would read the dead nvim's \
             leftover state; got {:?}",
            snap.cmdline.text()
        );
        assert!(
            toast_shows(&snap, STALL_TOAST_MARKER),
            "precondition: the toast showing {STALL_TOAST_MARKER:?}, not a prompt, must still \
             show once the old nvim is dead, or the sacrificial key has nothing to dismiss and \
             may not stall the pump; it is visible: {}, a prompt: {}, with {} message(s)",
            snap.toast.visible,
            snap.toast.is_prompt(),
            snap.toast.messages.len()
        );
    }

    // Stall the pump on the held guard: the sacrificial Esc is the batch that waits to dismiss.
    let stall = core.read_snapshot();
    core.send_input(key(Key::Esc));
    sleep(PUMP_STALL_SETTLE);

    core.paste(STALE_PASTE_MARKER.into());
    core.send_input(ch('i'));
    type_str(&core, STALE_KEY_MARKER);
    core.send_input(key(Key::Esc));
    core.send_input(ch(':'));
    type_str(&core, STALE_HALF_TYPED_CMD);
    core.resize(STALE_COLS, STALE_ROWS);

    let restarted = core
        .restart_nvim()
        .expect("restart_nvim should be Ok from a Dead state");
    assert!(
        restarted,
        "restart_nvim() from a Dead state must report an actual respawn (Ok(true))"
    );
    drop(stall);

    // The stale `:` must be checked before any probe, whose own `:call` it would garble.
    settle(&waiter, STALE_INPUT_SETTLE);
    {
        let snap = core.read_snapshot();
        assert!(
            !snap.cmdline.active && snap.cmdline.text().is_empty(),
            "the fresh nvim must show no command line after the restart, but active = {} with \
             text {:?}. Text {STALE_HALF_TYPED_CMD:?} means typing queued before the handle swap \
             was delivered to the fresh nvim (the discard is missing); any other open command \
             line comes from something other than this test's stale input",
            snap.cmdline.active,
            snap.cmdline.text()
        );
    }

    let values = probe_values(&core, &["join(getline(1, '$'), ',')", "&columns"], &probe);
    assert_eq!(
        values[0], "",
        "the fresh nvim's buffer must be empty: {STALE_PASTE_MARKER:?} in it means a paste \
         queued before the swap was delivered (Paste is not classified as typing), \
         {STALE_KEY_MARKER:?} means queued keys were; got {:?}",
        values[0]
    );
    assert_eq!(
        values[1],
        STALE_COLS.to_string(),
        "the resize queued before the swap is state and must still apply to the fresh nvim. \
         The default {} means stale state was discarded along with the typing; any other \
         width means the resize was misapplied",
        common::DEFAULT_COLS
    );

    // Positive control: typing sent after the swap is delivered, so the empty buffer above
    // is the discard at work and not a pump that delivers nothing.
    core.send_input(ch('i'));
    type_str(&core, CONTROL_MARKER);
    core.send_input(key(Key::Esc));
    let after = probe_values(&core, &["join(getline(1, '$'), ',')"], &probe);
    assert_eq!(
        after[0], CONTROL_MARKER,
        "typing sent after the restart must reach the fresh nvim's buffer; anything else means \
         post-swap input is dropped or misrouted, and the empty buffer asserted above proves \
         nothing about stale typing"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A restart drops the dead nvim's windows and its open command line from the snapshot, and
/// `seq` never goes back.
///
/// ## Why the handles collide
///
/// A fresh nvim numbers its windows from 1000 again, so the dead nvim's first window and the
/// fresh one share a handle, and the dead split's handle is the one the fresh nvim's next
/// split will get. A front-end that binds a pane by handle then binds a frozen grid, nothing,
/// or a later fresh window. The poll for `active_win == Some(first_win)` after the restart
/// measures that premise: it times out if the fresh nvim's first window has another handle.
///
/// ## Why nvim is killed from outside an open command line
///
/// nvim-rs drops the notifications still queued when nvim's stdout closes, so the last frames
/// before a death may never reach the snapshot. The test therefore waits until the snapshot
/// shows [`OPEN_CMDLINE_MARKER`] on an active command line before it kills nvim.
///
/// The SIGKILL comes from the test while nvim waits for input in that line. An Enter would end
/// the line, and whether its `cmdline_hide` is flushed before a `:lua` kill's body runs is
/// nvim's internal order, which nothing pins.
///
/// The precondition after the death, that the line is still active, keeps the command-line
/// assertion after the restart from passing because the line was never open.
///
/// ## Why so many flushes before the kill
///
/// The `seq` check must tell "carried forward" from "started over at 0". A fresh nvim's own
/// setup flushes bump a restarted counter too, so `seq` before the kill must clearly exceed
/// them. The test measures them on this core at startup and drives [`SEQ_MARGIN_FACTOR`]
/// times as many, plus [`MIN_FLUSHES_BEFORE_KILL`].
#[test]
fn restart_drops_the_dead_nvims_windows_and_command_line() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let first_win = attach_and_first_window(&core, &waiter);
    let fresh_windows = window_handles(&core);
    assert_eq!(
        fresh_windows,
        vec![first_win],
        "premise: a freshly started nvim shows exactly one window, its active one; the \
         assertion after the restart compares against this shape"
    );

    settle(&waiter, STARTUP_SETTLE);
    let startup_seq = core.read_snapshot().seq;
    drive_flushes(
        &core,
        &waiter,
        startup_seq * SEQ_MARGIN_FACTOR + MIN_FLUSHES_BEFORE_KILL,
    );

    ex_command(&core, "vsplit");
    let wins = poll_until(
        &waiter,
        "the snapshot to hold two windows after :vsplit",
        || window_handles(&core),
        |w| w.len() == 2 && w.contains(&first_win),
    );
    let split_win = *wins
        .iter()
        .find(|&&w| w != first_win)
        .expect("two distinct windows, one of them first_win");
    let seq_before = core.read_snapshot().seq;

    let dir = tempfile::tempdir().expect("failed to create probe tempdir");
    let probe = dir.path().join("probe.txt");
    let pid = nvim_pid(&core, &probe);

    core.send_input(ch(':'));
    type_str(&core, OPEN_CMDLINE_MARKER);
    poll_until(
        &waiter,
        "the snapshot to show the open command line, before nvim is killed",
        || {
            let snap = core.read_snapshot();
            snap.cmdline.active && snap.cmdline.text() == OPEN_CMDLINE_MARKER
        },
        |&ok| ok,
    );

    kill_from_outside(pid);
    wait_for_dead(&core, &waiter, "the SIGKILL");
    {
        let snap = core.read_snapshot();
        assert!(
            snap.windows.values().any(|w| w.win == split_win),
            "precondition: the dead nvim's split {split_win} must still be in the snapshot \
             before the restart, or its absence afterwards proves nothing; got {:?}",
            snap.windows.values().map(|w| w.win).collect::<Vec<_>>()
        );
        assert!(
            snap.cmdline.active,
            "precondition: the command line the snapshot showed open with \
             {OPEN_CMDLINE_MARKER:?} before the kill must still be active after the death, or \
             the command-line assertion after the restart proves nothing; false means a \
             cmdline_hide landed, with text now {:?}",
            snap.cmdline.text()
        );
    }

    restart_from_dead(&core, "the SIGKILL");
    let seq_after = core.read_snapshot().seq;
    assert!(
        seq_after >= seq_before,
        "seq must never go back across a restart, since waiters key on it advancing: it was \
         {seq_before} before the kill and is {seq_after} right after the restart, so the \
         fresh snapshot started its counter over (startup alone reached {startup_seq})"
    );

    poll_until(
        &waiter,
        "the fresh nvim to report its first window, which reuses the dead first window's handle",
        || core.read_snapshot().active_win,
        |a| *a == Some(first_win),
    );
    settle(&waiter, RESTART_SETTLE);

    let (wins, cmdline_active, cmdline_text) = {
        let snap = core.read_snapshot();
        let mut wins: Vec<i64> = snap.windows.values().map(|w| w.win).collect();
        wins.sort_unstable();
        (wins, snap.cmdline.active, snap.cmdline.text())
    };
    assert!(
        !wins.contains(&split_win),
        "the dead nvim's split {split_win} must be gone from the snapshot after the restart, \
         but windows holds {wins:?}: the restart kept the dead nvim's windows, and a pane bound \
         to that handle shows a frozen grid or catches the fresh nvim's next split"
    );
    assert_eq!(
        wins,
        vec![first_win],
        "after the restart the snapshot must hold exactly the fresh nvim's one window, as at \
         startup; more entries are windows kept from the dead nvim, none means the fresh \
         window's win_pos never landed"
    );
    assert!(
        !cmdline_active,
        "the dead nvim's command line must be closed after the restart, but it is active with \
         text {cmdline_text:?}: the restart kept the dead nvim's command line, which the \
         front-ends keep painting"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A restart drops the layout intents the dead nvim queued and the navigation history of its
/// windows.
///
/// Intents are drained once before the fixture work and never again before the restart, so
/// the `:vsplit`'s `Split` intent (which `layout_intents.rs` shows `:vsplit` emits) is still
/// queued when nvim dies. The restart reopens the open files, which gives the fresh first
/// window, reusing `first_win`'s handle, a history of its own; so the history check looks for a
/// visit only the dead history holds: a file visited, then wiped before the crash.
///
/// Premise, measured before the crash: the wiped file leaves the open-file mirror, so the
/// restart does not reopen it, while the dead history keeps its visit.
#[test]
fn restart_drops_the_dead_nvims_layout_intents_and_history() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let first_win = attach_and_first_window(&core, &waiter);
    let _ = core.drain_intents();

    let file_a = temp_md(DOC_A);
    let file_b = temp_md(DOC_B);
    let file_c = temp_md(DOC_C);
    let canon_b = norm(file_b.path());
    let canon_c = norm(file_c.path());
    let c_name = file_c
        .path()
        .file_name()
        .and_then(|n| n.to_str())
        .expect("a UTF-8 fixture name")
        .to_owned();
    let names_c = |rows: &[String]| rows.iter().any(|row| row.contains(&c_name));
    for file in [&file_a, &file_c, &file_b] {
        core.send_input(InputEvent::Open {
            path: file.path().to_path_buf(),
        });
    }
    poll_until(
        &waiter,
        "the first window to show the third fixture with history to go Back to",
        || {
            let current = core.read_snapshot().current_file.clone();
            (core.history_can_back(first_win), current)
        },
        |(back, current)| *back && current.as_deref().map(norm) == Some(canon_b.clone()),
    );

    ex_command(&core, &format!("bwipeout {}", canon_c.display()));
    poll_until(
        &waiter,
        "premise: the wiped fixture to leave the open-file mirror, so the restart cannot reopen it",
        || core.open_files(),
        |mirror| {
            mirror.as_ref().is_some_and(|m| {
                m.files.iter().any(|p| norm(p) == canon_b)
                    && !m.files.iter().any(|p| norm(p) == canon_c)
            })
        },
    );
    let dead_history = history_rows(&core, first_win);
    assert!(
        names_c(&dead_history),
        "premise: the first window's history must keep its visit to the wiped {c_name}, or the \
         history assertion after the restart is green whatever the restart keeps; read \
         {dead_history:?}"
    );

    ex_command(&core, "vsplit");
    let wins = poll_until(
        &waiter,
        "the snapshot to hold two windows after :vsplit",
        || window_handles(&core),
        |w| w.len() == 2 && w.contains(&first_win),
    );
    let split_win = *wins
        .iter()
        .find(|&&w| w != first_win)
        .expect("two distinct windows, one of them first_win");

    self_sigkill(&core);
    wait_for_dead(&core, &waiter, "the SIGKILL");
    restart_from_dead(&core, "the SIGKILL");
    poll_until(
        &waiter,
        "the fresh nvim to report its first window, which reuses the dead first window's handle",
        || core.read_snapshot().active_win,
        |a| *a == Some(first_win),
    );
    settle(&waiter, RESTART_SETTLE);

    let intents = core.drain_intents();
    let stale: Vec<&LayoutIntent> = intents
        .iter()
        .filter(|i| match i {
            LayoutIntent::Split { from, win, .. } => *from == split_win || *win == split_win,
            LayoutIntent::FocusDir { from, .. } => *from == split_win,
            LayoutIntent::DrawerOpen { win } => *win == split_win,
        })
        .collect();
    assert!(
        stale.is_empty(),
        "no layout intent naming the dead split {split_win} may survive the restart, but \
         {stale:?} did: the front-end would split a pane for a window of the dead nvim, whose \
         handle the fresh nvim's next split reuses. All intents drained: {intents:?}"
    );
    let fresh_history = history_rows(&core, first_win);
    assert!(
        !names_c(&fresh_history),
        "the fresh nvim's first window {first_win} must have no history of {c_name}, which the \
         dead nvim visited and wiped and the restart did not reopen; read {fresh_history:?}. \
         Back would open the dead nvim's files in the fresh window"
    );

    core.shutdown().expect("shutdown should be Ok");
    drop((file_a, file_b, file_c));
}

/// Every way the captive nvim can end is seen as `Dead`, and a restart recovers from each,
/// several times in a row on one core.
///
/// An evidence test, green on the base code. Each death closes the stdout the supervisor
/// watches; round 1's child job shows that a process outliving nvim cannot hold it open.
/// Each restart gets its own supervisor on the shared liveness cell, which the later rounds
/// show by being seen at all. A round that never reaches `Dead` is a finding about that mode.
#[test]
fn every_death_mode_is_seen_and_each_restart_recovers() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let _first_win = attach_and_first_window(&core, &waiter);
    let dir = tempfile::tempdir().expect("failed to create probe tempdir");
    let probe = dir.path().join("probe.txt");

    for (round, (mode, commands)) in DEATH_MODES.iter().enumerate() {
        let what = format!("round {} ({mode})", round + 1);
        for cmd in commands.iter() {
            ex_command(&core, cmd);
        }
        wait_for_dead(&core, &waiter, &what);
        restart_from_dead(&core, &what);

        let marker = format!("deathround{}marker", round + 1);
        type_marker(&core, &marker);
        let line = first_line(&core, &probe);
        assert_eq!(
            line, marker,
            "after {what} and its restart, typing must reach the fresh nvim's buffer: an empty \
             line means the keys never arrived (the pump kept the dead handle), and an earlier \
             round's marker means the fresh buffer recovered a swap of a dead one"
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// N1: a Neovim killed again after each respawn stops being restarted automatically once
/// [`AUTO_RESTART_LIMIT`] restarts began within the window, and stays refused while it is dead,
/// but the user's `restart_nvim` still respawns it.
///
/// The no-op restarts first show that only a restart past the `Alive` check counts. Each round
/// asks `may_auto_restart` once its nvim is `Dead`, as a front-end's wake does, and restarts it
/// only when allowed. The bound of one round past the limit lets a missing limit show as a
/// count above it rather than as a loop.
#[test]
fn repeated_crashes_stop_automatic_restarts_at_the_limit() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let _first_win = attach_and_first_window(&core, &waiter);

    for i in 0..AUTO_RESTART_LIMIT {
        let respawned = core
            .restart_nvim()
            .expect("restart_nvim on a live core should be Ok");
        assert!(
            !respawned,
            "precondition: no-op restart {} on an Alive core must be Ok(false); true means the \
             live nvim was torn down",
            i + 1
        );
    }

    let mut restarts = 0;
    for round in 1..=AUTO_RESTART_LIMIT + 1 {
        let what = format!("SIGKILL round {round}");
        self_sigkill(&core);
        wait_for_dead(&core, &waiter, &what);
        let allowed = core.may_auto_restart();
        if round == 1 {
            assert!(
                allowed,
                "the first crash must be restarted automatically after {AUTO_RESTART_LIMIT} \
                 Ok(false) restarts of the live nvim: false means the no-op restarts were \
                 counted, or may_auto_restart refuses a first death"
            );
        }
        if !allowed {
            break;
        }
        restart_from_dead(&core, &what);
        restarts += 1;
    }

    assert_eq!(
        restarts, AUTO_RESTART_LIMIT,
        "core must allow exactly AUTO_RESTART_LIMIT ({AUTO_RESTART_LIMIT}) automatic restarts \
         of a Neovim that dies after each respawn: more means the limit is gone and such a \
         Neovim is restarted forever; fewer means a restart was counted twice or the limit \
         refuses early"
    );
    assert_eq!(
        core.liveness(),
        Liveness::Dead,
        "the refused crash must leave the core Dead, its stopped state, until the user restarts it"
    );
    assert!(
        !core.may_auto_restart(),
        "may_auto_restart must keep refusing the same death when asked again: true means a \
         stopped tab's next wake restarts the loop"
    );

    restart_from_dead(&core, "the refused crash, restarted by the user");

    core.shutdown().expect("shutdown should be Ok");
}

/// A death while calls wait on nvim releases them: a front-end call made while nvim is
/// wedged returns once nvim dies, well inside its own budget, and the input pump, waiting on
/// a key sent into the wedge, delivers typing to the fresh nvim after the restart.
///
/// An evidence test, green on the base code, with the default 5 s RPC budget. The release
/// at EOF is nvim-rs 0.9.2's (`send_error_to_callers`), which no edit in this repository
/// removes, so the timing half records evidence rather than guarding code here.
#[test]
fn a_death_while_requests_wait_on_nvim_releases_them() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let _first_win = attach_and_first_window(&core, &waiter);

    ex_command(
        &core,
        &format!(
            "lua vim.fn.jobstart({{'sh', '-c', 'sleep {WEDGE_KILL_DELAY_S}; kill -9 ' .. \
             vim.fn.getpid()}}); (vim.uv or vim.loop).sleep({WEDGE_SLEEP_MS})"
        ),
    );
    sleep(WEDGE_SETTLE);
    core.send_input(key(Key::Esc));
    sleep(WEDGE_SETTLE);

    assert_ne!(
        core.liveness(),
        Liveness::Dead,
        "precondition: nvim must still be alive when the timed call is made, or the call fails \
         on a closed pipe and shows nothing about a waiter being released"
    );
    let started = Instant::now();
    let _ = core.list_buffers();
    let waited = started.elapsed();
    assert!(
        waited < WAITER_RELEASE_BUDGET,
        "a call waiting on a wedged nvim must return once nvim dies (about \
         {WEDGE_KILL_DELAY_S} s in), but it took {waited:?}: about 5 s means it ran to its \
         own RPC timeout and the death did not release it; longer means it was never bounded"
    );

    wait_for_dead(&core, &waiter, "the SIGKILL during the wedge");
    restart_from_dead(&core, "the SIGKILL during the wedge");

    let dir = tempfile::tempdir().expect("failed to create probe tempdir");
    let probe = dir.path().join("probe.txt");
    let marker = "afterwedgeoscar";
    type_marker(&core, marker);
    assert_eq!(
        first_line(&core, &probe),
        marker,
        "typing after the restart must reach the fresh nvim's buffer: anything else means the \
         pump, released from its wait on the dead nvim, did not move to the fresh handle"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Each core owns its liveness, its restart and its nvim: killing and restarting one leaves
/// a sibling core alive and untouched.
///
/// An evidence test, green on the base code.
#[test]
fn a_restart_leaves_a_sibling_core_alone() {
    let (core_a, waiter_a) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let (core_b, waiter_b) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let _ = attach_and_first_window(&core_a, &waiter_a);
    let _ = attach_and_first_window(&core_b, &waiter_b);

    self_sigkill(&core_a);
    wait_for_dead(&core_a, &waiter_a, "core A's SIGKILL");
    assert_eq!(
        core_b.liveness(),
        Liveness::Alive,
        "core B must stay Alive while only core A's nvim died: anything else means the two \
         cores share liveness state, and one project's crash shows on every window"
    );

    restart_from_dead(&core_a, "core A's SIGKILL");
    assert_eq!(
        core_b.liveness(),
        Liveness::Alive,
        "core B must stay Alive across core A's restart"
    );
    let b_restarted = core_b
        .restart_nvim()
        .expect("restart_nvim on the live core B should be Ok");
    assert!(
        !b_restarted,
        "core B's restart_nvim() must be the Alive no-op (Ok(false)): true means B believed its \
         own nvim dead and tore it down"
    );

    let dir = tempfile::tempdir().expect("failed to create probe tempdir");
    let probe_a = dir.path().join("probe-a.txt");
    let probe_b = dir.path().join("probe-b.txt");
    let marker_a = "siblingalpha";
    let marker_b = "siblingbravo";
    type_marker(&core_a, marker_a);
    type_marker(&core_b, marker_b);
    let line_a = first_line(&core_a, &probe_a);
    let line_b = first_line(&core_b, &probe_b);
    assert_eq!(
        line_a, marker_a,
        "core A's restarted nvim must hold only what was typed into core A; {marker_b:?} in it \
         means typing crossed between cores, empty means A's input was lost"
    );
    assert_eq!(
        line_b, marker_b,
        "core B's nvim must hold only what was typed into core B; {marker_a:?} in it means \
         typing crossed between cores, empty means B's input was lost"
    );

    core_a.shutdown().expect("core A shutdown should be Ok");
    core_b.shutdown().expect("core B shutdown should be Ok");
}
