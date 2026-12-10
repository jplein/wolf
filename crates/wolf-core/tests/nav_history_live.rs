//! REAL-NVIM integration tests for the per-pane navigation history: the
//! `wolf_windows` -> `Snapshot.win_buffers` parse, the redraw fold's navigation
//! steps over `win_buffers` + `previews`, the `win_close` prune, and the six
//! `WolfCore::history_*` methods that move the pane through the two
//! `_G.wolf_history_*` Lua helpers.
//!
//! These drive a REAL, hermetic nvim (NO mocks, per the project testing policy)
//! via `WOLF_NVIM_BIN`; the common helpers PANIC loudly if it is unset (matching
//! the rest of the wolf-core suite). They mirror `pane_buffers.rs` /
//! `current_file.rs`: the `wolf_windows` notification arrives SEPARATELY from
//! redraw flushes, so every assertion POLLS with a generous timeout, draining
//! wakes as it goes.
//!
//! ## Surface under test
//!
//! On `WolfCore`:
//!   * `history_can_back(&self, win: i64) -> bool`
//!   * `history_can_forward(&self, win: i64) -> bool`
//!   * `history_back(&self, win: i64)`     (queued: the input pump's `Pump::move_history`
//!     makes the move at its turn and reverts the cursor when it fails)
//!   * `history_forward(&self, win: i64)`
//!   * `history_jump(&self, win: i64, index: usize)`
//!   * `history_entries(&self, win: i64) -> Vec<MenuRow>`  (newest-first, capped
//!     at `MAX_MENU_ROWS` distinct rows, home-abbreviated)
//!     plus `Snapshot.win_buffers: HashMap<i64, WinBuffer>` and the two Lua helpers
//!     `_G.wolf_history_open` / `_G.wolf_history_set_buf`. This file does NOT touch
//!     non-test source. It runs under the `//crates/wolf-core:nav_history_live`
//!     `rust_test` target, which mirrors `//crates/wolf-core:pane_buffers`.
//!
//! ## The four FRONT-END input paths (section 14)
//!
//! Every section but 14 drives nvim by typing. Section 14 drives it through the
//! `InputEvent`s a front-end sends — `Open`, `OpenAt`, `SwitchBuffer` and `Chdir` —
//! so that which of them record a navigation entry is measured against a real Neovim.
//! Two of the four cases are characterizations rather than discriminators and say so
//! in their own docs.
//!
//! ## The startup buffer is a NAMED `Untitled.md`
//!
//! The anonymous-buffer feature names the startup buffer `<cwd>/Untitled.md` at
//! `VimEnter`, so EVERY pane's history starts with an `Edit` entry for it. These
//! tests therefore never assert an absolute stack depth from startup — they assert
//! RELATIVE growth ("exactly one entry was added") and the newest-first row
//! prefix, which is robust to that prefix.
//!
//! ## Terminal panes have no history
//!
//! [`terminal_panes_and_the_drawer_have_no_history`] and
//! [`toggling_the_drawer_never_touches_a_survivor_panes_history`] assert that every terminal
//! pane, the drawer included, is excluded from navigation history. Two mechanisms deliver it,
//! and a regression in either is what they catch:
//!
//!   * core derives no target for a window whose `WinBuffer.terminal` carries a session, and
//!     prunes that window's stack, so a window that becomes a terminal pane through
//!     `:terminal` loses the entries it had and Back cannot replace its placeholder;
//!   * `_G.wolf_toggle_terminal`'s OPEN path runs inside `_G.wolf_suppress_windows`, which
//!     drops emits mid-build and re-emits exactly ONCE at the end, so the `botright split`
//!     whose brand-new window still shows the PREVIOUS buffer never reaches core's fold.

mod common;

use std::collections::HashSet;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{
    ch, ex_command, key, poll_until, type_str, FlushWaiter, FLUSH_TIMEOUT, POLL_INTERVAL,
};
use wolf_core::{InputEvent, Key, MenuRow, Snapshot, WolfCore};

/// Placeholder content for the temp markdown files opened by these tests.
const DOC: &str = "# Nav History\nbody\n";

/// How many BODY lines the multi-line fixture in section 14 carries, beneath its
/// heading.
///
/// It must exceed the LARGER of the two lines
/// [`open_at_records_an_entry_for_another_file_but_not_for_another_line_of_the_same_one`]
/// jumps to. Neovim CLAMPS an out-of-range `nvim_win_set_cursor` line to the end of
/// the buffer, so with a short fixture both jumps would land on the SAME row and
/// the "another line of the same file" premise would be false while every assertion
/// in that test still passed.
const LONG_DOC_LINES: u64 = 12;

/// The 1-based buffer line the FIRST `open_at` in section 14 targets.
const FIRST_JUMP_LINE: u64 = 3;

/// The 1-based buffer line the SECOND `open_at` in section 14 targets — a
/// DIFFERENT line of the SAME file, which is the case the
/// `crates/wolf-gnome/src/sidebar/README.md#the-search-panel` records as recording no
/// history entry.
const SECOND_JUMP_LINE: u64 = 9;

/// The outer/global grid id. Window content lives on grids >= 2.
const GLOBAL_GRID: u64 = 1;

/// How long to let late `wolf_windows` emits settle before
/// asserting that NOTHING was pushed. Generous so a late emit cannot sneak a false
/// positive past the assertion (mirrors `pane_buffers.rs`'s `UNNAMED_SETTLE`).
const HISTORY_SETTLE: Duration = Duration::from_secs(2);

/// The two-window count reached after a `:vsplit`.
const TWO_WINDOWS: usize = 2;

/// Starts a `WolfCore` rooted at an explicit `cwd` and waits for the first flush.
fn start_core_in(cwd: PathBuf) -> (WolfCore, FlushWaiter) {
    let (wake, waiter) = common::wake_channel();
    let core = WolfCore::start(
        common::config_in(cwd, common::DEFAULT_COLS, common::DEFAULT_ROWS),
        wake,
    )
    .expect("WolfCore::start failed (is WOLF_NVIM_BIN a valid nvim?)");
    waiter.wait_for_initial_flush(&core, FLUSH_TIMEOUT);
    (core, waiter)
}

/// Polls the snapshot until `pick` yields a window handle, and returns it.
fn poll_win_where(
    core: &WolfCore,
    waiter: &FlushWaiter,
    desc: &str,
    pick: impl Fn(&Snapshot) -> Option<i64>,
) -> i64 {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        {
            let snap = core.read_snapshot();
            if let Some(win) = pick(&snap) {
                return win;
            }
        }
        if Instant::now() >= deadline {
            panic!("timed out after {FLUSH_TIMEOUT:?} waiting for a window: {desc}");
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Polls `core.pane_status(grid).filename` until it equals `name`.
fn poll_pane_filename(core: &WolfCore, waiter: &FlushWaiter, grid: u64, name: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let st = core.pane_status(grid);
        if st.filename == name {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {FLUSH_TIMEOUT:?} waiting for grid {grid} to show \
                 {name:?}; last observed filename={:?}",
                st.filename
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Polls `core.history_entries(win)` until `pred` holds, returning those rows.
fn poll_history(
    core: &WolfCore,
    waiter: &FlushWaiter,
    win: i64,
    desc: &str,
    pred: impl Fn(&[MenuRow]) -> bool,
) -> Vec<MenuRow> {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let rows = core.history_entries(win);
        if pred(&rows) {
            return rows;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {FLUSH_TIMEOUT:?} waiting for {desc}; last observed \
                 rows: {:?}",
                displays(&rows)
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Burns `dur` draining wakes, so late notifications land BEFORE a
/// "nothing changed" assertion runs.
fn settle(waiter: &FlushWaiter, dur: Duration) {
    let deadline = Instant::now() + dur;
    while Instant::now() < deadline {
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The `display` strings of `rows`, in row order (newest-first).
fn displays(rows: &[MenuRow]) -> Vec<String> {
    rows.iter().map(|r| r.display.clone()).collect()
}

/// The checkmarked row's display, or `None`.
fn current_display(rows: &[MenuRow]) -> Option<String> {
    rows.iter()
        .find(|r| r.is_current)
        .map(|r| r.display.clone())
}

/// Runs `f` with this thread's `tracing` events at `WARN` and above captured, and returns its
/// value with the captured text, which is empty when nothing warned.
///
/// The default is thread-local, which suffices: `WolfCore` logs a failed or timed-out RPC on
/// the calling thread once `block_on` returns, in `timeout_block_on` and in the method itself.
fn capture_warnings<T>(f: impl FnOnce() -> T) -> (T, String) {
    struct Sink(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let buf = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&buf);
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .with_writer(move || Sink(Arc::clone(&sink)))
        .finish();
    let value = tracing::subscriber::with_default(subscriber, f);
    let text = String::from_utf8_lossy(&buf.lock().unwrap()).into_owned();
    (value, text)
}

/// Waits for an active WINDOW grid (id != 1) to appear and returns it.
fn wait_for_active_window_grid(core: &WolfCore, waiter: &FlushWaiter) -> u64 {
    poll_until(
        waiter,
        "an active window grid (id != 1) to appear",
        || {
            let snap = core.read_snapshot();
            !snap.windows.is_empty() && snap.active_grid_id() != GLOBAL_GRID
        },
        |&ok| ok,
    );
    core.read_snapshot().active_grid_id()
}

/// Waits until `grid` has a resolved nvim WINDOW handle and returns it.
fn wait_for_win_handle(core: &WolfCore, waiter: &FlushWaiter, grid: u64) -> i64 {
    poll_win_where(core, waiter, &format!("a handle for grid {grid}"), |snap| {
        snap.windows.get(&grid).map(|w| w.win).filter(|w| *w != 0)
    })
}

/// Waits until window handle `win` has a grid in [`Snapshot::windows`] and returns
/// that grid id — the inverse of [`wait_for_win_handle`], for the tests that build a
/// pane by handle and then need its grid to read `pane_status`.
fn wait_for_grid_of_win(core: &WolfCore, waiter: &FlushWaiter, win: i64) -> u64 {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        {
            let snap = core.read_snapshot();
            if let Some((grid, _)) = snap.windows.iter().find(|(_, w)| w.win == win) {
                return *grid;
            }
        }
        if Instant::now() >= deadline {
            panic!("timed out after {FLUSH_TIMEOUT:?} waiting for a grid for window {win}");
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The handle of the window nvim currently has FOCUSED, resolved through the grid
/// the cursor sits on, or `None` while no window grid is known.
fn active_win(core: &WolfCore) -> Option<i64> {
    let snap = core.read_snapshot();
    let grid = snap.active_grid_id();
    snap.windows.get(&grid).map(|w| w.win)
}

/// The set of live nvim window handles.
fn win_handles(core: &WolfCore) -> HashSet<i64> {
    core.read_snapshot()
        .windows
        .values()
        .map(|w| w.win)
        .collect()
}

/// Seeds `cwd` with `a.md` / `b.md` / `c.md`.
fn seed_three_markdown_files(cwd: &Path) {
    for name in ["a.md", "b.md", "c.md"] {
        std::fs::write(cwd.join(name), DOC)
            .unwrap_or_else(|e| panic!("failed to write {name}: {e}"));
    }
}

/// A markdown fixture of one heading plus [`LONG_DOC_LINES`] numbered body lines,
/// so a cursor jump to a named line is OBSERVABLE rather than clamped to the end of
/// a two-line buffer.
fn long_doc() -> String {
    let mut out = String::from("# Nav History Long\n");
    for line in 1..=LONG_DOC_LINES {
        out.push_str(&format!("line {line}\n"));
    }
    out
}

/// The cursor's 0-BASED buffer line for the window drawing into `grid`, as nvim's
/// own `win_viewport` reports it, or `None` while that grid is unknown.
fn cursor_line(core: &WolfCore, grid: u64) -> Option<u64> {
    core.read_snapshot()
        .windows
        .get(&grid)
        .map(|w| w.viewport.curline)
}

/// Polls until the window drawing into `grid` reports its cursor on the 0-based
/// buffer line `line`.
///
/// ## The premise this measures rather than assumes
///
/// `WinInfo::viewport` is fed by nvim's `win_viewport` redraw event, and this helper
/// exists because the test using it needs to KNOW — not hope — that a jump to a
/// named line took effect. If nvim did not emit `win_viewport` on a cursor-line
/// change, or if `nvim_win_set_cursor` clamped the line, this panics with the last
/// value observed instead of letting the caller's "nothing changed" assertion pass
/// against a jump that never happened.
fn poll_cursor_line(core: &WolfCore, waiter: &FlushWaiter, grid: u64, line: u64) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        if cursor_line(core, grid) == Some(line) {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {FLUSH_TIMEOUT:?} waiting for grid {grid}'s cursor to reach \
                 0-based buffer line {line}; last observed curline={:?}. Either the \
                 `nvim_win_set_cursor` that follows `:edit` never ran, or the line was CLAMPED \
                 because the fixture is shorter than the target (see LONG_DOC_LINES), or nvim \
                 stopped emitting `win_viewport` on a cursor-line change — in which case this \
                 file's cursor premise needs a different observable, not a longer timeout.",
                cursor_line(core, grid)
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Enters insert mode, types `text`, and returns to NORMAL mode — leaving the
/// focused window's buffer MODIFIED but never written to disk.
///
/// The trailing `<Esc>` matters: every caller sends further Ex commands through
/// [`common::ex_command`], which needs the cmdline, not an insert-mode `:`.
fn type_into_buffer(core: &WolfCore, text: &str) {
    core.send_input(ch('i'));
    type_str(core, text);
    core.send_input(key(Key::Esc));
}

/// The bufnr `Snapshot.win_buffers` reports for window `win`.
///
/// This reads the buffer the WINDOW actually holds (the `wolf_windows` emit walks
/// windows, not the buffer list), which is the only place a `bufadd`-created
/// duplicate is visible: `bufadd` leaves the new buffer UNLISTED, so
/// [`buffer_is_modified`]'s `getbufinfo({'buflisted': 1})` never sees it.
fn win_bufnr(core: &WolfCore, win: i64) -> i64 {
    core.read_snapshot()
        .win_buffers
        .get(&win)
        .map(|b| b.bufnr)
        .unwrap_or_else(|| panic!("win_buffers has no entry for window {win}"))
}

/// Whether nvim reports LISTED buffer `bufnr` as modified (unsaved), via
/// `WolfCore::list_buffers` (`getbufinfo({'buflisted': 1})`).
fn buffer_is_modified(core: &WolfCore, bufnr: i64) -> bool {
    core.list_buffers()
        .iter()
        .any(|b| b.bufnr == bufnr && b.modified)
}

/// Polls until nvim reports `bufnr` as modified, or panics after [`FLUSH_TIMEOUT`].
fn poll_buffer_modified(core: &WolfCore, waiter: &FlushWaiter, bufnr: i64) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        if buffer_is_modified(core, bufnr) {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {FLUSH_TIMEOUT:?} waiting for buffer {bufnr} to \
                 become MODIFIED"
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Returns once the input pump has made every history move queued before the call, and
/// reverted the ones that failed: `list_buffers` takes its turn behind them.
fn wait_for_queued_moves(core: &WolfCore) {
    let _ = core.list_buffers();
}

// === 1. Edit navigation: build, back (load-bearing absorb), forward, truncate ===

/// The core browser loop over `:e` navigation, including the **load-bearing
/// feedback-loop assertion**: `history_back` really MOVES the pane, and the
/// `wolf_windows` emit that move causes is ABSORBED rather than pushed.
///
/// The absorb is witnessed WITHOUT reaching into private state: had the echo
/// pushed, it would have truncated `b.md` away and parked the cursor at the top,
/// so `can_forward` would be FALSE and the `b.md` row would be GONE. Both survive
/// only when the echo was absorbed.
#[test]
fn back_moves_the_pane_and_the_resulting_emit_is_absorbed() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");
    ex_command(&core, "e b.md");
    poll_pane_filename(&core, &waiter, grid, "b.md");

    // --- 1. `:e a.md` then `:e b.md` builds Edit(a) -> Edit(b) ---------------
    let rows_before = poll_history(
        &core,
        &waiter,
        win,
        "the two newest history rows to be b.md then a.md",
        |rows| rows.len() >= 2 && rows[0].display == "b.md" && rows[1].display == "a.md",
    );
    let displays_before = displays(&rows_before);
    assert!(
        core.history_can_back(win),
        "two entries => Back is available"
    );
    assert!(
        !core.history_can_forward(win),
        "the cursor is at the TOP => Forward is not available"
    );
    assert_eq!(
        current_display(&rows_before).as_deref(),
        Some("b.md"),
        "the checkmark follows the cursor"
    );

    // --- 2. history_back ACTUALLY MOVES THE PANE -----------------------------
    core.history_back(win);
    poll_pane_filename(&core, &waiter, grid, "a.md");

    // --- 3. ...and the resulting wolf_windows emit is ABSORBED ---------------
    settle(&waiter, HISTORY_SETTLE);
    let rows_after = core.history_entries(win);
    assert_eq!(
        displays(&rows_after),
        displays_before,
        "the self-caused emit must not push: the rows (incl. b.md) are unchanged"
    );
    assert_eq!(
        current_display(&rows_after).as_deref(),
        Some("a.md"),
        "only the checkmark moved, onto the entry we navigated to"
    );
    assert!(
        core.history_can_forward(win),
        "LOAD-BEARING: Forward must still be available. A pushed echo would have \
         truncated b.md away and parked the cursor at the top."
    );

    // --- 4. history_forward returns to b.md ---------------------------------
    core.history_forward(win);
    poll_pane_filename(&core, &waiter, grid, "b.md");
    settle(&waiter, HISTORY_SETTLE);
    assert!(
        !core.history_can_forward(win),
        "back at the TOP => Forward is exhausted"
    );
    assert!(core.history_can_back(win), "Back is available again");
    assert_eq!(
        current_display(&core.history_entries(win)).as_deref(),
        Some("b.md"),
        "the checkmark followed Forward"
    );

    // --- 5. Truncate on new navigation: back to a.md, then `:e c.md` --------
    core.history_back(win);
    poll_pane_filename(&core, &waiter, grid, "a.md");
    settle(&waiter, HISTORY_SETTLE);

    ex_command(&core, "e c.md");
    poll_pane_filename(&core, &waiter, grid, "c.md");
    let rows = poll_history(
        &core,
        &waiter,
        win,
        "the two newest rows to be c.md then a.md",
        |rows| rows.len() >= 2 && rows[0].display == "c.md" && rows[1].display == "a.md",
    );
    assert!(
        !displays(&rows).iter().any(|d| d == "b.md"),
        "b.md was AHEAD of the cursor and must be truncated away: {:?}",
        displays(&rows)
    );
    assert!(
        !core.history_can_forward(win),
        "a new navigation parks the cursor at the top"
    );
    assert!(core.history_can_back(win), "a.md is still behind us");

    core.shutdown().expect("shutdown should be Ok");
}

// === 2. Preview transition + preview link-follow ===

/// A preview transition adds EXACTLY ONE entry — `Preview(a)` distinct from the
/// `Edit(a)` before it — with NO spurious entry for the transient frame in which
/// the window is in NEITHER map (the locked "no entry, no push, no prune" clause).
/// Following a preview link appends `Preview(b)`, and Back restores `Preview(a)`.
#[test]
fn preview_transition_and_link_follow_are_tracked() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);
    let b_abs = cwd.join("b.md").to_string_lossy().into_owned();

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");
    let rows_before = poll_history(&core, &waiter, win, "an a.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "a.md"
    });
    let count_before = rows_before.len();

    // --- 1. Turn THIS pane into a preview of a.md ---------------------------
    let preview_bufnr = core.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a scratch bufnr, \
         got {preview_bufnr}"
    );
    poll_until(
        &waiter,
        "previews[win] to report a.md as the source",
        || {
            let snap = core.read_snapshot();
            snap.previews
                .get(&win)
                .is_some_and(|p| p.source_path.ends_with("a.md"))
        },
        |&ok| ok,
    );

    poll_history(&core, &waiter, win, "a Preview: a.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "Preview: a.md"
    });
    settle(&waiter, HISTORY_SETTLE);
    let rows = core.history_entries(win);
    assert_eq!(
        rows.len(),
        count_before + 1,
        "the preview transition adds EXACTLY ONE entry (no spurious entry for the \
         frame where the window is in neither map): {:?}",
        displays(&rows)
    );
    assert_eq!(
        rows[0].display, "Preview: a.md",
        "the newest row is the preview"
    );
    assert_eq!(
        rows[1].display, "a.md",
        "Edit(a) stays as its own DISTINCT entry beneath it"
    );

    // --- 2. Preview link-follow appends Preview(b) --------------------------
    let started = Instant::now();
    let (src, logged) = capture_warnings(|| core.preview_file(win, &b_abs));
    let elapsed = started.elapsed();
    let liveness = core.liveness();
    let cause = if logged.is_empty() {
        "core logged no error, so init.lua's `wolf_preview_file` itself returned 0"
    } else if logged.contains("timed out") {
        "core logged an `NvimError::Timeout`: the RPC outlived `RPC_TIMEOUT_DEFAULT` and \
         init.lua's answer was dropped"
    } else {
        "core logged an `NvimError` other than a timeout, such as `Rpc`: the call itself failed"
    };
    assert!(
        src > 0,
        "preview_file(win, <abs b.md>) must return b.md's source bufnr, got {src} after \
         {elapsed:?} with liveness {liveness:?}. {cause}. Core logged: {logged:?}"
    );
    poll_until(
        &waiter,
        "previews[win] to report b.md as the source",
        || {
            let snap = core.read_snapshot();
            snap.previews
                .get(&win)
                .is_some_and(|p| p.source_path.ends_with("b.md"))
        },
        |&ok| ok,
    );
    let rows = poll_history(&core, &waiter, win, "a Preview: b.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "Preview: b.md"
    });
    assert_eq!(
        rows.len(),
        count_before + 2,
        "the link-follow adds exactly one more entry: {:?}",
        displays(&rows)
    );

    // --- 3. Back restores Preview(a) ----------------------------------------
    core.history_back(win);
    poll_until(
        &waiter,
        "previews[win] to be restored to a.md",
        || {
            let snap = core.read_snapshot();
            snap.previews
                .get(&win)
                .is_some_and(|p| p.source_path.ends_with("a.md"))
        },
        |&ok| ok,
    );
    settle(&waiter, HISTORY_SETTLE);
    assert!(
        core.history_can_forward(win),
        "the preview Back must also be ABSORBED, leaving Forward available"
    );
    assert_eq!(
        current_display(&core.history_entries(win)).as_deref(),
        Some("Preview: a.md"),
        "the checkmark is on the restored preview entry"
    );

    core.shutdown().expect("shutdown should be Ok");
}

// === 3. Terminals: neither a terminal pane nor the drawer has history ===

/// Typing `:terminal` in a NORMAL split turns that window into a terminal pane, and its
/// history is dropped: no rows, no Back. The terminal DRAWER (`toggle_terminal`) gets NO
/// history either.
///
/// The split's `a.md` row is asserted BEFORE the `:terminal`, so the empty stack afterwards
/// is a prune and not a window that never had history.
#[test]
fn terminal_panes_and_the_drawer_have_no_history() {
    common::pin_default_shell();
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win_a = wait_for_win_handle(&core, &waiter, grid);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");

    // --- 1. A :terminal in a NORMAL split drops that pane's history ----------
    ex_command(&core, "vsplit");
    poll_until(
        &waiter,
        "two live windows after :vsplit",
        || {
            let snap = core.read_snapshot();
            snap.windows.len() >= TWO_WINDOWS
        },
        |&ok| ok,
    );

    // `:vsplit` focuses the NEW window, which inherits a.md.
    let split_win = poll_win_where(&core, &waiter, "the second (split) window", |snap| {
        snap.windows.values().map(|w| w.win).find(|w| *w != win_a)
    });
    poll_history(
        &core,
        &waiter,
        split_win,
        "an a.md row on top of the split before the :terminal",
        |rows| !rows.is_empty() && rows[0].display == "a.md",
    );

    ex_command(&core, "terminal");
    let term_win = poll_win_where(
        &core,
        &waiter,
        "a non-drawer window whose WinBuffer carries a session; none means typed `:terminal` \
         opened no core session (no abbreviation, or no `wolf_terminal_open` handler)",
        |snap| {
            snap.win_buffers
                .iter()
                .find(|(_, b)| b.terminal.is_some() && !b.is_drawer)
                .map(|(w, _)| *w)
        },
    );
    assert_eq!(
        term_win, split_win,
        "`:terminal` must open the session in the current (split) window, not in window \
         {term_win}"
    );

    settle(&waiter, HISTORY_SETTLE);
    assert!(
        core.history_entries(term_win).is_empty(),
        "a window that became a terminal pane must lose its history; rows {:?} mean the fold \
         does not prune a terminal pane (its a.md row survives) or derives a target for it",
        displays(&core.history_entries(term_win))
    );
    assert!(
        !core.history_can_back(term_win),
        "a terminal pane can never go back: Back would replace its placeholder, hiding its terminal"
    );
    assert!(
        !core.history_entries(win_a).is_empty(),
        "the other pane's history must be untouched by the split's :terminal"
    );

    // --- 2. The drawer gets no history -----------------------------------------
    let before = win_handles(&core);
    core.toggle_terminal();
    let drawer_win = poll_win_where(&core, &waiter, "the drawer window to appear", |snap| {
        snap.windows
            .values()
            .map(|w| w.win)
            .find(|w| !before.contains(w))
    });
    poll_until(
        &waiter,
        "win_buffers to mark the drawer window with is_drawer and a session",
        || {
            let snap = core.read_snapshot();
            snap.win_buffers
                .get(&drawer_win)
                .is_some_and(|b| b.is_drawer && b.terminal.is_some())
        },
        |&ok| ok,
    );

    settle(&waiter, HISTORY_SETTLE);
    assert!(
        core.history_entries(drawer_win).is_empty(),
        "the terminal DRAWER is EXCLUDED from history entirely, got {:?}",
        displays(&core.history_entries(drawer_win))
    );
    assert!(
        !core.history_can_back(drawer_win),
        "the drawer pane can never go back"
    );
    assert!(
        !core.history_can_forward(drawer_win),
        "the drawer pane can never go forward"
    );

    core.shutdown().expect("shutdown should be Ok");
}

// === 4. Untitled (unnamed) buffers ===

/// A RAW `:enew` leaves a genuinely UNNAMED buffer, tracked by bufnr and labeled
/// `Untitled`. Contrast with the startup buffer: `wolf_new_untitled` NAMES it
/// `<cwd>/Untitled.md`, so it is an `Edit` entry labeled `Untitled.md`. Both are
/// asserted here.
#[test]
fn unnamed_buffers_are_untitled_entries_named_ones_are_edits() {
    let cwd = common::fresh_cwd();

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    // The NAMED startup buffer is an Edit entry labeled with its basename.
    poll_history(
        &core,
        &waiter,
        win,
        "the named startup buffer to appear as an Untitled.md Edit row",
        |rows| rows.iter().any(|r| r.display == "Untitled.md"),
    );

    // A raw `:enew` bypasses `wolf_new_untitled`, so the buffer stays UNNAMED.
    ex_command(&core, "enew");
    poll_until(
        &waiter,
        "win_buffers to report an unnamed buffer for this window",
        || {
            core.read_snapshot()
                .win_buffers
                .get(&win)
                .is_some_and(|b| b.path.is_none())
        },
        |&ok| ok,
    );

    let rows = poll_history(&core, &waiter, win, "an Untitled row on top", |rows| {
        !rows.is_empty() && rows[0].display == "Untitled"
    });
    assert!(
        rows.iter().any(|r| r.display == "Untitled.md"),
        "the NAMED startup buffer's Edit row is still distinct from the pathless \
         `Untitled` row: {:?}",
        displays(&rows)
    );
    assert!(
        core.history_can_back(win),
        "the unnamed buffer sits on top of the startup entry"
    );

    core.shutdown().expect("shutdown should be Ok");
}

// === 5. `win_close` pruning ===

/// Closing a window PRUNES that window's history (the `win_close` collector
/// resolves the handle from `Snapshot.windows` BEFORE the entry is removed).
#[test]
fn closing_a_window_prunes_its_history() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win_a = wait_for_win_handle(&core, &waiter, grid);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");

    // `:vsplit` focuses the NEW window; `:e b.md` lands there.
    ex_command(&core, "vsplit");
    poll_until(
        &waiter,
        "two live windows after :vsplit",
        || {
            let snap = core.read_snapshot();
            snap.windows.len() >= TWO_WINDOWS
        },
        |&ok| ok,
    );
    ex_command(&core, "e b.md");

    let win_b = poll_win_where(&core, &waiter, "the second (split) window", |snap| {
        snap.windows.values().map(|w| w.win).find(|w| *w != win_a)
    });
    poll_history(
        &core,
        &waiter,
        win_b,
        "a b.md row on top of the split",
        |rows| !rows.is_empty() && rows[0].display == "b.md",
    );

    // Close the focused (b.md) window.
    ex_command(&core, "close");
    poll_until(
        &waiter,
        "the split window's grid to drop out",
        || {
            core.read_snapshot()
                .windows
                .values()
                .all(|w| w.win != win_b)
        },
        |&ok| ok,
    );

    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while Instant::now() < deadline && !core.history_entries(win_b).is_empty() {
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
    assert!(
        core.history_entries(win_b).is_empty(),
        "the closed window's history must be pruned, got {:?}",
        displays(&core.history_entries(win_b))
    );
    assert!(
        !core.history_can_back(win_b),
        "a pruned pane can never go back"
    );
    assert!(
        !core.history_entries(win_a).is_empty(),
        "the SURVIVING window's history is untouched"
    );

    core.shutdown().expect("shutdown should be Ok");
}

// === 6. A failed restore reverts the cursor ===

/// When the recorded target no longer exists (a WIPED `Untitled` bufnr), the Lua
/// helper (`_G.wolf_history_set_buf`, which returns `0` for an invalid buffer)
/// makes the move fail, and the cursor is REVERTED — so Back stays
/// available and the pane does not silently drift.
///
/// This is the ONLY LIVE coverage of the `Pump::move_history` -> `NavHistory::revert`
/// wiring (revert is otherwise exercised headlessly at the `PaneHistory` level),
/// so all three properties below are load-bearing.
///
/// ## Why a MODIFIED unnamed buffer
///
/// `:e a.md` REUSES the empty unnamed buffer a raw `:enew` leaves (probed against the
/// pinned nvim: `after :enew bufnr=1`, `after :e a.md bufnr=1, reused=true`), so wiping
/// that bufnr would wipe the DISPLAYED buffer, move the window, and leave Back targeting
/// an `Edit(a.md)` that `bufadd` recreates — testing nothing about the revert path.
///
/// Neovim reuses only a buffer that is empty, unnamed and unmodified, so the buffer here
/// is given a line with `setline`: `:e` cannot reuse it, and wiping a buffer that is NOT
/// displayed anywhere does not move the window. The window is the SAME one throughout, so
/// the pane cannot drift for any reason other than a (wrongly) successful Back.
#[test]
fn a_failed_back_leaves_the_pane_and_reverts_the_cursor() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    // A raw `:enew` bypasses `wolf_new_untitled`, so the buffer is unnamed: `Untitled { bufnr }`.
    ex_command(&core, "enew");
    ex_command(&core, "call setline(1, 'doomed')");
    poll_until(
        &waiter,
        "win_buffers to report an unnamed buffer for this window",
        || {
            let snap = core.read_snapshot();
            snap.win_buffers
                .get(&win)
                .is_some_and(|b| b.path.is_none() && b.terminal.is_none())
        },
        |&ok| ok,
    );
    let doomed_bufnr = core
        .read_snapshot()
        .win_buffers
        .get(&win)
        .map(|b| b.bufnr)
        .expect("the window must have a WinBuffer entry");
    assert!(doomed_bufnr > 0, "the unnamed buffer has a real bufnr");
    poll_history(&core, &waiter, win, "an Untitled row on top", |rows| {
        !rows.is_empty() && rows[0].display == "Untitled"
    });

    // Navigate away in the SAME window ('hidden' is on, so the modified buffer
    // survives as a hidden buffer), then WIPE it out from under history.
    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");
    poll_history(&core, &waiter, win, "an a.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "a.md"
    });
    let shown_bufnr = core.read_snapshot().win_buffers.get(&win).map(|b| b.bufnr);
    assert_ne!(
        shown_bufnr,
        Some(doomed_bufnr),
        "`:e a.md` must open a.md in a NEW buffer; the same bufnr means it reused the doomed \
         buffer, so the wipe below would move the pane and this test would prove nothing"
    );
    assert!(
        core.history_can_back(win),
        "Back must be available BEFORE the wipe, or this test proves nothing"
    );

    ex_command(&core, &format!("bwipeout! {doomed_bufnr}"));
    settle(&waiter, HISTORY_SETTLE);
    // Wiping a buffer that is not displayed anywhere leaves the window alone, so
    // the pane is still on a.md going in.
    assert_eq!(
        core.pane_status(grid).filename,
        "a.md",
        "wiping the hidden unnamed buffer must not move the pane"
    );
    let rows_before = displays(&core.history_entries(win));

    // --- 1. history_back fails when the target buffer is gone ---------------
    core.history_back(win);
    wait_for_queued_moves(&core);
    settle(&waiter, HISTORY_SETTLE);

    // --- 2. the pane did NOT move -------------------------------------------
    assert_eq!(
        core.pane_status(grid).filename,
        "a.md",
        "the pane must not have moved"
    );
    let still_showing_a_md = {
        let snap = core.read_snapshot();
        snap.win_buffers
            .get(&win)
            .is_some_and(|b| b.path.as_ref().is_some_and(|p| p.ends_with("a.md")))
    };
    assert!(
        still_showing_a_md,
        "the window is still showing a.md, not another buffer"
    );

    // --- 3. the cursor was REVERTED -----------------------------------------
    assert!(
        core.history_can_back(win),
        "the failed move must REVERT the cursor, so Back is still available"
    );
    assert_eq!(
        current_display(&core.history_entries(win)).as_deref(),
        Some("a.md"),
        "the checkmark is back on the entry we never left"
    );
    assert!(
        !core.history_can_forward(win),
        "the reverted cursor is back on the NEWEST entry, so Forward is exhausted"
    );
    assert_eq!(
        displays(&core.history_entries(win)),
        rows_before,
        "a failed move never edits the stack, only the cursor"
    );

    core.shutdown().expect("shutdown should be Ok");
}

// === 7. Two panes keep independent stacks ===

/// Histories are keyed by WINDOW handle, so two panes navigate independently.
#[test]
fn two_panes_have_independent_stacks() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);

    let (core, waiter) = start_core_in(cwd);
    let grid_a = wait_for_active_window_grid(&core, &waiter);
    let win_a = wait_for_win_handle(&core, &waiter, grid_a);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid_a, "a.md");

    ex_command(&core, "vsplit");
    poll_until(
        &waiter,
        "two live windows after :vsplit",
        || {
            let snap = core.read_snapshot();
            snap.windows.len() >= TWO_WINDOWS
        },
        |&ok| ok,
    );
    ex_command(&core, "e b.md");
    let win_b = poll_win_where(&core, &waiter, "the second (split) window", |snap| {
        snap.windows.values().map(|w| w.win).find(|w| *w != win_a)
    });
    poll_history(
        &core,
        &waiter,
        win_b,
        "a b.md row on top of pane B",
        |rows| !rows.is_empty() && rows[0].display == "b.md",
    );
    ex_command(&core, "e c.md");
    poll_history(
        &core,
        &waiter,
        win_b,
        "a c.md row on top of pane B",
        |rows| !rows.is_empty() && rows[0].display == "c.md",
    );

    // Pane A never left a.md.
    let rows_a = core.history_entries(win_a);
    assert_eq!(
        current_display(&rows_a).as_deref(),
        Some("a.md"),
        "pane A is still parked on a.md: {:?}",
        displays(&rows_a)
    );
    assert!(
        !rows_a.iter().any(|r| r.display == "c.md"),
        "pane B's navigation must NOT leak into pane A: {:?}",
        displays(&rows_a)
    );

    // Moving pane B leaves pane A alone.
    let a_before = displays(&core.history_entries(win_a));
    core.history_back(win_b);
    let grid_b = wait_for_grid_of_win(&core, &waiter, win_b);
    poll_pane_filename(&core, &waiter, grid_b, "b.md");
    settle(&waiter, HISTORY_SETTLE);
    assert!(
        core.history_can_forward(win_b),
        "pane B's Back was absorbed, so Forward is available"
    );
    assert!(
        !core.history_can_forward(win_a),
        "pane A never moved, so it has no Forward"
    );
    assert_eq!(
        displays(&core.history_entries(win_a)),
        a_before,
        "pane A's rows are untouched by pane B's Back"
    );

    core.shutdown().expect("shutdown should be Ok");
}

// === 8. `Snapshot.win_buffers` shape ===

/// The NEW parallel map: keyed by WINDOW handle, carrying the real bufnr, the
/// canonicalized path (`None` for an unnamed buffer — unlike `Snapshot.buffers`,
/// which OMITS unnamed windows), and EXCLUDING preview scratch panes.
#[test]
fn win_buffers_carries_bufnrs_unnamed_windows_and_skips_previews() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);
    let canon_a = std::fs::canonicalize(cwd.join("a.md")).expect("a.md should canonicalize");

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    // --- 1. A named buffer: real bufnr + canonicalized path -----------------
    ex_command(&core, "e a.md");
    poll_until(
        &waiter,
        "win_buffers[win] to report a.md",
        || {
            let snap = core.read_snapshot();
            snap.win_buffers
                .get(&win)
                .is_some_and(|b| b.path.as_deref() == Some(canon_a.as_path()))
        },
        |&ok| ok,
    );
    let named_bufnr = {
        let snap = core.read_snapshot();
        let entry = snap
            .win_buffers
            .get(&win)
            .expect("win_buffers must contain the window");
        assert!(entry.bufnr > 0, "win_buffers carries a real nvim bufnr");
        assert_eq!(entry.terminal, None, "a.md is not a terminal pane");
        assert!(!entry.is_drawer, "a.md is not the drawer");
        assert_eq!(
            snap.buffers.get(&win),
            Some(&canon_a),
            "the legacy `buffers` map still carries the same canonical path"
        );
        entry.bufnr
    };

    // --- 2. An UNNAMED window is PRESENT (path: None) -----------------------
    ex_command(&core, "enew");
    poll_until(
        &waiter,
        "win_buffers[win] to report the unnamed buffer",
        || {
            core.read_snapshot()
                .win_buffers
                .get(&win)
                .is_some_and(|b| b.path.is_none())
        },
        |&ok| ok,
    );
    {
        let snap = core.read_snapshot();
        let entry = snap
            .win_buffers
            .get(&win)
            .expect("an UNNAMED window is still PRESENT in win_buffers");
        assert!(entry.bufnr > 0, "the unnamed buffer has a real bufnr");
        assert_ne!(
            entry.bufnr, named_bufnr,
            ":enew created a NEW buffer, so the bufnr changed"
        );
        assert!(
            !snap.buffers.contains_key(&win),
            "the legacy `buffers` map still OMITS unnamed windows (unchanged behavior)"
        );
    }

    // --- 3. A preview scratch pane is ABSENT from win_buffers ---------------
    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");
    // A typed `:vsplit` first: the in-place open_preview() binds into the ACTIVE
    // (new split) pane, so the original a.md window keeps its win_buffers entry.
    ex_command(&core, "vsplit");
    poll_until(
        &waiter,
        "two live windows after :vsplit",
        || {
            let snap = core.read_snapshot();
            snap.windows.len() >= TWO_WINDOWS
        },
        |&ok| ok,
    );
    let preview_bufnr = core.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() must return a scratch bufnr, got {preview_bufnr}"
    );
    let preview_win = poll_win_where(&core, &waiter, "a preview window", |snap| {
        snap.previews.keys().copied().next()
    });
    settle(&waiter, HISTORY_SETTLE);
    let snap = core.read_snapshot();
    assert!(
        !snap.win_buffers.contains_key(&preview_win),
        "preview scratch panes stay out of win_buffers"
    );
    assert!(
        !snap.buffers.contains_key(&preview_win),
        "preview scratch panes are likewise absent from the legacy `buffers` map"
    );
    drop(snap);

    core.shutdown().expect("shutdown should be Ok");
}

// === 9. The `bufadd` rebind contract: Back to an unsaved buffer ===

/// Navigating Back to an unsaved buffer rebinds **that same modified buffer**
/// instead of reading a file that was never written to disk.
///
/// This is the contract `specs/init-lua-contract.md`'s `wolf_history_open`
/// states, and it is **LOAD-BEARING**: the startup buffer is a NAMED
/// `<cwd>/Untitled.md` (`wolf_name_untitled`) that has no file behind it, so
/// `_G.wolf_history_open`'s `vim.fn.bufadd(<cwd>/Untitled.md)` must resolve to the
/// EXISTING buffer. [`unnamed_buffers_are_untitled_entries_named_ones_are_edits`]
/// only asserts the LABELS; no other test modifies a buffer and navigates back to
/// it.
///
/// ## What actually discriminates
///
/// **Bufnr identity**, read from the `wolf_windows` emit
/// ([`Snapshot::win_buffers`], which reports whatever buffer the WINDOW holds). A
/// duplicate created by `bufadd` is UNLISTED, so `getbufinfo({'buflisted': 1})`
/// never sees it and the ORIGINAL would still report modified — only the
/// per-window bufnr exposes the split. The modified flag is then asserted on the
/// bufnr actually BOUND, which is the user-visible symptom: a freshly `bufload`ed
/// duplicate reads clean and the unsaved edit appears to vanish.
///
/// ## Scope — this is the plain, non-symlinked form
///
/// `fresh_cwd()` alone cannot introduce a symlink anywhere in the path: nvim takes
/// its cwd from `getcwd(2)`, which the OS has ALREADY symlink-resolved, so every
/// buffer name nvim derives from it is canonical by construction and matches what
/// `std::fs::canonicalize` stored in the history stack.
/// [`back_to_a_symlinked_path_rebinds_the_same_buffer`] covers the same contract
/// for a file reached through an in-`cwd` directory symlink (and records, at
/// length, why that shape does not discriminate `wolf_history_open`'s
/// buffer-name scan either).
#[test]
fn back_to_an_unsaved_buffer_rebinds_the_same_modified_buffer() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    // --- 1. The NAMED, never-saved startup buffer ---------------------------
    poll_until(
        &waiter,
        "win_buffers[win] to report the startup Untitled.md",
        || {
            let snap = core.read_snapshot();
            snap.win_buffers
                .get(&win)
                .and_then(|b| b.path.as_deref())
                .is_some_and(|p| p.ends_with("Untitled.md"))
        },
        |&ok| ok,
    );
    let untitled_bufnr = win_bufnr(&core, win);
    assert!(
        untitled_bufnr > 0,
        "the startup Untitled.md buffer has a real bufnr"
    );

    // --- 2. Make it DIRTY, without ever writing it to disk -------------------
    type_into_buffer(&core, "unsaved");
    poll_buffer_modified(&core, &waiter, untitled_bufnr);

    // --- 3. Navigate away ('hidden' is on, so it survives modified) ----------
    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");
    let rows = poll_history(&core, &waiter, win, "an a.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "a.md"
    });
    assert!(
        rows.iter().any(|r| r.display == "Untitled.md"),
        "the unsaved startup buffer is still an entry behind us: {:?}",
        displays(&rows)
    );
    assert!(
        core.history_can_back(win),
        "Back must be available, or this test proves nothing"
    );

    // --- 4. Back REBINDS the same modified buffer ---------------------------
    core.history_back(win);
    poll_pane_filename(&core, &waiter, grid, "Untitled.md");
    settle(&waiter, HISTORY_SETTLE);

    let bound = win_bufnr(&core, win);
    assert_eq!(
        bound, untitled_bufnr,
        "LOAD-BEARING: Back must rebind the EXISTING buffer for \
         <cwd>/Untitled.md, not `bufadd` a second one for a path that has no file \
         behind it"
    );
    assert!(
        buffer_is_modified(&core, bound),
        "the rebound buffer must still hold the UNSAVED edit; a duplicate loaded \
         fresh from disk would read clean (and be unlisted)"
    );
    assert!(
        core.history_can_forward(win),
        "the Back was absorbed, so a.md is still ahead of the cursor"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The general REBIND contract again, this time for a file reached through a
/// DIRECTORY symlink (`link -> real`, then `:e link/doc.md`): Back must land on
/// nvim's existing, still-MODIFIED buffer rather than a second one loaded fresh
/// from disk. Same shape as a project opened through a symlinked home directory.
///
/// ## This test does NOT discriminate the symlink hardening — recorded so a future
/// reader does not mistake it for a regression guard
///
/// `_G.wolf_history_open` scans `nvim_list_bufs()` for a buffer whose
/// `vim.fn.resolve(name)` equals the canonicalized stack path before falling back
/// to `vim.fn.bufadd(path)`. That scan was added as a fix for a suspected
/// duplicate-buffer bug, but it was then shown empirically NOT to be one: this test
/// passes with AND without the scan, because the pinned Neovim already covers this
/// shape twice over.
///
///   1. nvim resolves DIRECTORY symlinks in buffer names itself (measured on
///      Neovim 0.12.6) — after `:e link/doc.md`, `nvim_buf_get_name(0)` is already
///      `<cwd>/real/doc.md`, exactly the canonical form core stores, so the two
///      names never diverge here at all.
///   2. Buffer lookup is by FILE ID (device + inode), not by name (`buflist_new` ->
///      `buflist_findname_file_id`), so even a genuinely divergent name (a FILE
///      symlink, whose name nvim does keep) still finds the SAME buffer whenever the
///      file exists on disk.
///
/// The only remaining name-only gap is a NEVER-WRITTEN buffer — and there
/// `std::fs::canonicalize` fails, so core stores the raw path and the names match
/// anyway (that case is
/// [`back_to_an_unsaved_buffer_rebinds_the_same_modified_buffer`]). Discriminating
/// the scan would require defeating nvim's directory resolution AND its file-id
/// match simultaneously; that was judged contrived and deliberately not built. The
/// scan is retained as defensive hardening — it makes the rebind independent of
/// which nvim mechanism happens to apply, and covers a buffer whose file was later
/// replaced or moved — and this test is retained as ordinary rebind coverage of the
/// symlinked-path shape.
#[test]
fn back_to_a_symlinked_path_rebinds_the_same_buffer() {
    let cwd = common::fresh_cwd();
    let real_dir = cwd.join("real");
    std::fs::create_dir_all(&real_dir).expect("failed to create the real/ directory");
    std::fs::write(real_dir.join("doc.md"), DOC).expect("failed to write real/doc.md");
    std::fs::write(cwd.join("other.md"), DOC).expect("failed to write other.md");
    symlink(&real_dir, cwd.join("link")).expect("failed to create the link -> real symlink");

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    // --- 1. Open doc.md through the symlink: core canonicalizes to `<cwd>/real/doc.md`, and nvim
    // resolves the directory symlink in the buffer name itself, so both names agree.
    ex_command(&core, "e link/doc.md");
    poll_pane_filename(&core, &waiter, grid, "doc.md");
    let doc_bufnr = win_bufnr(&core, win);
    assert!(doc_bufnr > 0, "the symlinked doc.md has a real bufnr");

    // --- 2. Dirty it, so a duplicate buffer would LOSE the edit -------------
    type_into_buffer(&core, "unsaved");
    poll_buffer_modified(&core, &waiter, doc_bufnr);

    // --- 3. Navigate away, then Back ----------------------------------------
    ex_command(&core, "e other.md");
    poll_pane_filename(&core, &waiter, grid, "other.md");
    poll_history(&core, &waiter, win, "an other.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "other.md"
    });
    assert!(
        core.history_can_back(win),
        "Back must be available, or this test proves nothing"
    );
    core.history_back(win);
    poll_pane_filename(&core, &waiter, grid, "doc.md");
    settle(&waiter, HISTORY_SETTLE);

    // --- 4. The SAME buffer, edits intact -----------------------------------
    let bound = win_bufnr(&core, win);
    assert_eq!(
        bound, doc_bufnr,
        "Back must bind nvim's EXISTING buffer for this file, never a second one \
         created for the canonicalized stack path"
    );
    assert!(
        buffer_is_modified(&core, bound),
        "the rebound buffer must still hold the UNSAVED edit — the whole point of \
         rebinding rather than re-reading from disk"
    );

    core.shutdown().expect("shutdown should be Ok");
}

// === 10. Drawer toggle round-trip leaves a survivor pane's history alone ===

/// Opening AND then hiding the terminal drawer must never push into a REAL pane's
/// history.
///
/// [`terminal_panes_and_the_drawer_have_no_history`] covers the
/// drawer's OWN (empty) history on the open path. This covers the SURVIVOR pane
/// across the full round trip: the OPEN path needs `wolf_suppress_windows` (the
/// `botright split` fires `WinNew`/`WinEnter` while the new window still shows the
/// PREVIOUS buffer), while the HIDE path needs no suppression at all — the drawer
/// window is gone, `win_close` prunes it, and the survivors' derived targets are
/// unchanged so the fold sees nothing new.
#[test]
fn toggling_the_drawer_never_touches_a_survivor_panes_history() {
    common::pin_default_shell();
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");
    poll_history(&core, &waiter, win, "an a.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "a.md"
    });
    settle(&waiter, HISTORY_SETTLE);
    let rows_before = displays(&core.history_entries(win));
    let can_back_before = core.history_can_back(win);
    let can_forward_before = core.history_can_forward(win);

    // --- 1. OPEN the drawer -------------------------------------------------
    let before = win_handles(&core);
    core.toggle_terminal();
    let drawer_win = poll_win_where(&core, &waiter, "the drawer window to appear", |snap| {
        snap.windows
            .values()
            .map(|w| w.win)
            .find(|w| !before.contains(w))
    });
    poll_until(
        &waiter,
        "win_buffers to mark the drawer window with is_drawer",
        || {
            let snap = core.read_snapshot();
            snap.win_buffers
                .get(&drawer_win)
                .is_some_and(|b| b.is_drawer)
        },
        |&ok| ok,
    );
    settle(&waiter, HISTORY_SETTLE);
    assert_eq!(
        displays(&core.history_entries(win)),
        rows_before,
        "OPENING the drawer must not push into the survivor pane's history"
    );
    assert!(
        core.history_entries(drawer_win).is_empty(),
        "the drawer pane itself is excluded from history, got {:?}",
        displays(&core.history_entries(drawer_win))
    );

    // --- 2. Hide the drawer ---------------------------------------------------
    core.toggle_terminal();
    poll_until(
        &waiter,
        "the drawer window to disappear",
        || {
            let snap = core.read_snapshot();
            snap.windows.values().all(|w| w.win != drawer_win)
        },
        |&ok| ok,
    );
    settle(&waiter, HISTORY_SETTLE);

    let rows_after = displays(&core.history_entries(win));
    assert_eq!(
        rows_after, rows_before,
        "the HIDE path needs no emit suppression — the drawer window is gone, \
         `win_close` prunes it, and the survivor's derived target never changed"
    );
    assert_eq!(
        core.history_can_back(win),
        can_back_before,
        "the survivor pane's Back availability is unchanged by the round trip"
    );
    assert_eq!(
        core.history_can_forward(win),
        can_forward_before,
        "the survivor pane's Forward availability is unchanged by the round trip"
    );
    assert_eq!(
        current_display(&core.history_entries(win)).as_deref(),
        Some("a.md"),
        "the survivor pane's cursor never moved: {rows_after:?}"
    );
    assert!(
        core.history_entries(drawer_win).is_empty(),
        "the closed drawer window still has no history, got {:?}",
        displays(&core.history_entries(drawer_win))
    );

    core.shutdown().expect("shutdown should be Ok");
}

// === 11. A failed Back to a preview target reverts the cursor ===

/// The OTHER realistic failure, alongside the wiped `Untitled`
/// bufnr that [`a_failed_back_leaves_the_pane_and_reverts_the_cursor`] covers: a
/// `Preview` whose SOURCE file has been deleted from disk.
///
/// It matters separately because the move takes a DIFFERENT route —
/// `_G.wolf_preview_file` (which returns `0` when `filereadable(path) == 0`, or
/// when the file is not Markdown) rather than `_G.wolf_history_set_buf`. The same
/// three properties are asserted: the move fails, the pane does not
/// move, and the cursor is REVERTED so Back stays available.
#[test]
fn a_failed_back_to_a_deleted_preview_source_reverts_the_cursor() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);
    let a_path = cwd.join("a.md");
    let b_abs = cwd.join("b.md").to_string_lossy().into_owned();

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");

    // --- 1. Preview(a), then a link-follow to Preview(b) --------------------
    let preview_bufnr = core.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a scratch bufnr, \
         got {preview_bufnr}"
    );
    poll_until(
        &waiter,
        "previews[win] to report a.md as the source",
        || {
            let snap = core.read_snapshot();
            snap.previews
                .get(&win)
                .is_some_and(|p| p.source_path.ends_with("a.md"))
        },
        |&ok| ok,
    );
    poll_history(&core, &waiter, win, "a Preview: a.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "Preview: a.md"
    });

    let src = core.preview_file(win, &b_abs);
    assert!(
        src > 0,
        "preview_file(win, <abs b.md>) must return b.md's source bufnr, got {src}"
    );
    poll_until(
        &waiter,
        "previews[win] to report b.md as the source",
        || {
            let snap = core.read_snapshot();
            snap.previews
                .get(&win)
                .is_some_and(|p| p.source_path.ends_with("b.md"))
        },
        |&ok| ok,
    );
    poll_history(&core, &waiter, win, "a Preview: b.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "Preview: b.md"
    });
    settle(&waiter, HISTORY_SETTLE);
    assert!(
        core.history_can_back(win),
        "Back must be available BEFORE the delete, or this test proves nothing"
    );
    let rows_before = displays(&core.history_entries(win));

    // --- 2. Delete the previous preview's source: `wolf_preview_file`'s `filereadable` gate is the
    // only way a preview restore fails. No settle: a delete behind nvim's back fires no autocmd.
    std::fs::remove_file(&a_path).expect("failed to delete a.md");

    // --- 3. history_back fails: `wolf_preview_file` returns 0 for an unreadable path
    core.history_back(win);
    wait_for_queued_moves(&core);
    settle(&waiter, HISTORY_SETTLE);

    // --- 4. the pane did NOT move -------------------------------------------
    let still_previewing_b = {
        let snap = core.read_snapshot();
        snap.previews
            .get(&win)
            .is_some_and(|p| p.source_path.ends_with("b.md"))
    };
    assert!(
        still_previewing_b,
        "the pane must still preview b.md — a failed restore never drifts the pane"
    );

    // --- 5. the cursor was REVERTED -----------------------------------------
    assert!(
        core.history_can_back(win),
        "the failed move must REVERT the cursor, so Back is still available"
    );
    assert!(
        !core.history_can_forward(win),
        "the reverted cursor is back on the NEWEST entry, so Forward is exhausted"
    );
    assert_eq!(
        current_display(&core.history_entries(win)).as_deref(),
        Some("Preview: b.md"),
        "the checkmark is back on the entry we never left"
    );
    assert_eq!(
        displays(&core.history_entries(win)),
        rows_before,
        "a failed move never edits the stack, only the cursor"
    );

    core.shutdown().expect("shutdown should be Ok");
}

// === 12. A bind that throws after the validity checks reverts the cursor ===

/// The THIRD way a history move can fail, and the one that can pass for a
/// SUCCESS: `_G.wolf_history_set_buf`'s guards (`nvim_win_is_valid`,
/// `nvim_buf_is_valid`) both PASS and the `nvim_win_set_buf` inside
/// `_G.wolf_switch_buffer` then THROWS.
///
/// The two existing revert tests both fail at a gate, before any bind is attempted:
/// [`a_failed_back_leaves_the_pane_and_reverts_the_cursor`] wipes the target bufnr
/// (caught by `nvim_buf_is_valid`) and
/// [`a_failed_back_to_a_deleted_preview_source_reverts_the_cursor`] deletes the
/// source file (caught by `wolf_preview_file`'s `filereadable`). Neither reaches the
/// bind itself. `wolf_switch_buffer` wraps its whole body in a `pcall`, so a throw
/// there is SILENT; `wolf_history_set_buf` consumes that `pcall`'s ok flag and
/// returns `0` precisely so the pump reverts instead of leaving the history
/// cursor on an entry the pane never moved to.
///
/// ## How the throw is arranged
///
/// `'winfixbuf'` (nvim >= 0.10, so present in the pinned Neovim) pins a window to
/// its current buffer: `nvim_win_set_buf` into it raises `E1513` instead of
/// switching. Both handles stay VALID, so the guards above pass and the failure
/// lands exactly where this test needs it. (The other route to a throwing bind is
/// the cmdwin, where Neovim waits on the user and a queued move waits with it.)
///
/// The last step — clearing `'winfixbuf'` and going Back again, successfully —
/// keeps the test honest twice over: it shows the failure came from the pinned
/// window rather than from a Back that never works, and it shows the revert left the
/// stack usable rather than wedged.
#[test]
fn a_back_whose_bind_throws_leaves_the_pane_and_reverts_the_cursor() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");
    ex_command(&core, "e b.md");
    poll_pane_filename(&core, &waiter, grid, "b.md");
    poll_history(&core, &waiter, win, "b.md over a.md", |rows| {
        rows.len() >= 2 && rows[0].display == "b.md" && rows[1].display == "a.md"
    });
    assert!(
        core.history_can_back(win),
        "Back must be available BEFORE the window is pinned, or this test proves \
         nothing"
    );

    // --- 1. Pin the window: 'winfixbuf' is window-local and fires no WolfBuffers autocmd, so the
    // history is untouched; both handles stay valid and only the bind fails.
    ex_command(&core, "setlocal winfixbuf");
    settle(&waiter, HISTORY_SETTLE);
    let rows_before = displays(&core.history_entries(win));

    // --- 2. history_back fails: nvim_win_set_buf THROWS after the validity checks pass, and
    // wolf_switch_buffer's pcall turns that into the 0 core reverts on.
    core.history_back(win);
    wait_for_queued_moves(&core);
    settle(&waiter, HISTORY_SETTLE);

    // --- 3. the pane did NOT move -------------------------------------------
    assert_eq!(
        core.pane_status(grid).filename,
        "b.md",
        "a pinned window cannot change buffer, so the pane is still on b.md"
    );
    let still_on_b = {
        let snap = core.read_snapshot();
        snap.win_buffers
            .get(&win)
            .and_then(|b| b.path.as_deref())
            .is_some_and(|p| p.ends_with("b.md"))
    };
    assert!(still_on_b, "win_buffers agrees the window never moved");

    // --- 4. the cursor was REVERTED -----------------------------------------
    assert!(
        core.history_can_back(win),
        "the failed move must REVERT the cursor, so Back is still available"
    );
    assert!(
        !core.history_can_forward(win),
        "the reverted cursor is back on the NEWEST entry, so Forward is exhausted"
    );
    assert_eq!(
        current_display(&core.history_entries(win)).as_deref(),
        Some("b.md"),
        "the checkmark is back on the entry we never left"
    );
    assert_eq!(
        displays(&core.history_entries(win)),
        rows_before,
        "a failed move never edits the stack, only the cursor"
    );

    // --- 5. UNPIN: the very same Back now succeeds --------------------------
    ex_command(&core, "setlocal nowinfixbuf");
    settle(&waiter, HISTORY_SETTLE);
    // The very same Back now moves the pane, so the failure above came from the failed bind.
    core.history_back(win);
    poll_pane_filename(&core, &waiter, grid, "a.md");
    settle(&waiter, HISTORY_SETTLE);
    assert!(
        core.history_can_forward(win),
        "the revert left the stack intact, so b.md is still ahead of the cursor"
    );
    assert_eq!(
        displays(&core.history_entries(win)),
        rows_before,
        "the successful Back was ABSORBED too: same rows, only the checkmark moved"
    );
    assert_eq!(
        current_display(&core.history_entries(win)).as_deref(),
        Some("a.md"),
        "the checkmark followed the successful Back"
    );

    core.shutdown().expect("shutdown should be Ok");
}

// === 13. Navigating a pane that is not nvim's current window ===

/// Back in a BACKGROUND pane lands completely — the pane shows the new file, core's
/// snapshots agree, and focus never moves — with no further user input.
///
/// Every other test in this file drives the window nvim is currently in, where the
/// ordinary autocmds fire along the way. This one drives a window that is NOT
/// current, which is what `_G.wolf_history_set_buf`'s trailing
/// `_G.wolf_emit_windows()` + `_G.wolf_emit_current_file()` exist for (mirroring
/// `wolf_preview_file` / `wolf_edit_source`, which carry the same pair for the same
/// reason).
///
/// The stale-`previews` assertion is the sharp one. `derive_target` gives `previews`
/// PRECEDENCE over `win_buffers`, so an entry left behind for this window would keep
/// core deriving `Preview` for a pane that is now showing a FILE — and would keep the
/// front-end's overlay web view on a pane that has moved on.
///
/// ## What this does and does not discriminate
///
/// It asserts the observable CONTRACT (the pane is correct, unattended), not the
/// mechanism. `runtime/nvim/init.lua` makes two contradictory claims about whether a
/// background `nvim_win_set_buf` fires `BufWinEnter` —
/// `wolf_setup_current_file_tracking` says it DOES, `wolf_open_preview` says it does
/// NOT — so the state asserted here may also arrive via the ordinary autocmds, in
/// which case the test would still hold with the re-emits removed. Read it as
/// coverage of background navigation, NOT as a guard that pins the re-emits
/// themselves; see [`back_to_a_symlinked_path_rebinds_the_same_buffer`] for the same
/// distinction, drawn the hard way.
#[test]
fn back_in_a_background_pane_updates_it_without_moving_focus() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);

    let (core, waiter) = start_core_in(cwd);
    let grid_a = wait_for_active_window_grid(&core, &waiter);
    let win_a = wait_for_win_handle(&core, &waiter, grid_a);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid_a, "a.md");

    // --- 1. A second, focused pane previewing a.md: `:vsplit` focuses the new window, which inherits
    // a.md and seeds Edit(a); the in-place `open_preview()` then pushes Preview(a).
    ex_command(&core, "vsplit");
    poll_until(
        &waiter,
        "two live windows after :vsplit",
        || {
            let snap = core.read_snapshot();
            snap.windows.len() >= TWO_WINDOWS
        },
        |&ok| ok,
    );
    let win_b = poll_win_where(&core, &waiter, "the second (split) window", |snap| {
        snap.windows.values().map(|w| w.win).find(|w| *w != win_a)
    });
    let grid_b = wait_for_grid_of_win(&core, &waiter, win_b);
    poll_pane_filename(&core, &waiter, grid_b, "a.md");

    let preview_bufnr = core.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a scratch bufnr, \
         got {preview_bufnr}"
    );
    poll_until(
        &waiter,
        "previews[win_b] to report a.md as the source",
        || {
            let snap = core.read_snapshot();
            snap.previews
                .get(&win_b)
                .is_some_and(|p| p.source_path.ends_with("a.md"))
        },
        |&ok| ok,
    );
    let rows_b = poll_history(
        &core,
        &waiter,
        win_b,
        "a Preview: a.md row on top of pane B",
        |rows| !rows.is_empty() && rows[0].display == "Preview: a.md",
    );
    assert!(
        rows_b.len() >= 2 && rows_b[1].display == "a.md",
        "pane B inherited a.md, so Preview(a) sits on an Edit(a) entry: {:?}",
        displays(&rows_b)
    );

    // --- 2. Move focus AWAY: pane B is now a BACKGROUND window --------------
    core.focus_win(win_a);
    poll_until(
        &waiter,
        "focus to land back on pane A",
        || {
            let snap = core.read_snapshot();
            snap.windows
                .get(&snap.active_grid_id())
                .is_some_and(|w| w.win == win_a)
        },
        |&ok| ok,
    );
    settle(&waiter, HISTORY_SETTLE);
    assert_eq!(
        active_win(&core),
        Some(win_a),
        "pane A is nvim's CURRENT window going in — pane B is the background one"
    );
    assert_ne!(
        core.pane_status(grid_b).filename,
        "a.md",
        "precondition: a previewing pane stays out of win_buffers, so \
         pane B's statusbar names no file at all right now"
    );
    let rows_b_before = displays(&core.history_entries(win_b));
    let rows_a_before = displays(&core.history_entries(win_a));

    // --- 3. Back in the pane that is NOT focused ----------------------------
    core.history_back(win_b);

    // --- 4. ...and it lands COMPLETELY, with no further user input ----------
    poll_pane_filename(&core, &waiter, grid_b, "a.md");
    poll_until(
        &waiter,
        "previews to DROP the now-stale entry for pane B",
        || !core.read_snapshot().previews.contains_key(&win_b),
        |&ok| ok,
    );
    settle(&waiter, HISTORY_SETTLE);
    {
        let snap = core.read_snapshot();
        assert!(
            !snap.previews.contains_key(&win_b),
            "a leftover previews entry would keep derive_target returning Preview for \
             a pane that is now showing a FILE (previews take PRECEDENCE)"
        );
        assert!(
            snap.win_buffers
                .get(&win_b)
                .and_then(|b| b.path.as_deref())
                .is_some_and(|p| p.ends_with("a.md")),
            "win_buffers must report the file pane B was moved to"
        );
    }
    assert_eq!(
        active_win(&core),
        Some(win_a),
        "the bind is WINDOW-SCOPED (nvim_win_set_buf, never `:edit`), so it must \
         never steal focus from pane A"
    );
    assert_eq!(
        core.pane_status(grid_a).filename,
        "a.md",
        "the focused pane is untouched by its neighbour's navigation"
    );

    // --- 5. the background move was ABSORBED, not pushed --------------------
    assert!(
        core.history_can_forward(win_b),
        "Preview(a) is still ahead of pane B's cursor, so Forward is available"
    );
    assert_eq!(
        current_display(&core.history_entries(win_b)).as_deref(),
        Some("a.md"),
        "the checkmark moved onto the Edit entry pane B navigated to"
    );
    assert_eq!(
        displays(&core.history_entries(win_b)),
        rows_b_before,
        "the self-caused emits must not push: pane B's rows are unchanged"
    );
    assert_eq!(
        displays(&core.history_entries(win_a)),
        rows_a_before,
        "pane A's history is untouched by pane B's Back"
    );

    core.shutdown().expect("shutdown should be Ok");
}

// === 14. Front-end input paths, one case per InputEvent; growth needs a target new to the pane ===
// See notes/crates/wolf-core/tests/nav_history_live.rs.md#growth-needs-distinct-targets

/// The FILE-PICKER / sidebar / Open-File-dialog path records one navigation entry.
///
/// All three front-end affordances send the same `InputEvent::Open { path }`, which
/// the input pump turns into `:edit`. The buffer the window holds changes, so
/// `derive_target` yields a different `Edit{path}` and the fold pushes.
#[test]
fn open_records_a_navigation_entry() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);
    let b_abs = cwd.join("b.md");

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");
    poll_history(&core, &waiter, win, "an a.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "a.md"
    });
    settle(&waiter, HISTORY_SETTLE);
    let rows_before = displays(&core.history_entries(win));
    assert!(
        !rows_before.iter().any(|d| d == "b.md"),
        "precondition: b.md must NOT already be in this pane's history, or the growth assertion \
         below would be measuring a row `menu_rows` DEDUPLICATES away and would fail for a reason \
         that has nothing to do with the Open path: {rows_before:?}"
    );

    // A front-end always sends an absolute path: picker, sidebar row and Open File dialog alike.
    core.send_input(InputEvent::Open { path: b_abs });
    poll_pane_filename(&core, &waiter, grid, "b.md");
    poll_history(&core, &waiter, win, "a b.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "b.md"
    });
    settle(&waiter, HISTORY_SETTLE);

    let rows_after = displays(&core.history_entries(win));
    assert_eq!(
        rows_after.len(),
        rows_before.len() + 1,
        "one InputEvent::Open must grow the pane's stack by EXACTLY ONE entry. Before: \
         {rows_before:?}, after: {rows_after:?}"
    );
    assert_eq!(
        &rows_after[1..],
        &rows_before[..],
        "the new entry sits ON TOP of the pane's previous rows, which are unchanged"
    );
    assert_eq!(
        rows_after.first().map(String::as_str),
        Some("b.md"),
        "the NEWEST row must name the file that was opened: {rows_after:?}"
    );
    assert_eq!(
        current_display(&core.history_entries(win)).as_deref(),
        Some("b.md"),
        "the checkmark follows the cursor onto the entry just pushed"
    );
    assert!(
        core.history_can_back(win),
        "a.md is behind the new entry, so Back is available"
    );
    assert!(
        !core.history_can_forward(win),
        "a push parks the cursor at the TOP, so Forward is exhausted"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The PROJECT-SEARCH path, both halves in one case: activating a match in ANOTHER
/// file records an entry, and activating a match on another LINE OF THE SAME FILE
/// records nothing.
///
/// `InputEvent::OpenAt { path, line, col }` is `:edit` followed by
/// `nvim_win_set_cursor`. The cross-file half changes the window's buffer, so
/// `derive_target` yields a different `Edit{path}` and the fold pushes. The
/// same-file half changes only the cursor, and `NavTarget::Edit` carries no line
/// number, so the derived target is identical and nothing is pushed.
///
/// ## The same-file half is a CHARACTERIZATION, not a discriminator
///
/// No production line can be removed to make a same-file jump record: doing so
/// needs `NavTarget` to carry a position, which is a `wolf-core` public-API change
/// shared with `wolf-ffi` and the macOS front-end. What this half is for is to pin
/// the same-file claim of `crates/wolf-gnome/src/sidebar/README.md#the-search-panel`
/// executably, and to go RED the day `NavTarget` does gain a position — at which point that
/// claim is the thing to fix.
///
/// ## The premises, measured rather than assumed
///
/// Both halves rest on the second `open_at` having taken effect at all; a "nothing
/// was recorded" assertion is satisfied trivially by an event that never arrived.
/// [`poll_cursor_line`] is what measures it, against nvim's own `win_viewport`
/// report of the cursor's buffer line, and the fixture is long enough
/// ([`LONG_DOC_LINES`]) that the two target lines cannot both clamp to the same row.
///
/// The last step is the sharp form of the negative claim. Row COUNT alone is weak
/// here — `menu_rows` deduplicates, so a spuriously pushed DUPLICATE `Edit` entry
/// would leave the count unchanged — so the case finishes by going Back and
/// asserting the pane lands on `a.md`. A duplicate entry would put `long.md`
/// immediately behind the cursor, and Back would appear to do nothing.
#[test]
fn open_at_records_an_entry_for_another_file_but_not_for_another_line_of_the_same_one() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);
    // Count the fixture's lines from the bytes on disk, not LONG_DOC_LINES, so a drifting `long_doc`
    // fails the precondition below rather than a later poll_cursor_line timeout.
    let fixture = long_doc();
    let doc_lines = u64::try_from(fixture.lines().count())
        .expect("the fixture is a handful of lines, so its count fits in a u64");
    std::fs::write(cwd.join("long.md"), &fixture).expect("failed to write long.md");
    let long_abs = cwd.join("long.md");

    // Both target lines must exist and differ: nvim clamps an out-of-range cursor line to the end,
    // so either failure lands both jumps on one row and makes the second half vacuous.
    assert!(
        FIRST_JUMP_LINE < SECOND_JUMP_LINE && SECOND_JUMP_LINE <= doc_lines,
        "the two jump targets must be DIFFERENT lines that the fixture actually holds, but \
         `long_doc()` measures {doc_lines} line(s) while FIRST_JUMP_LINE is {FIRST_JUMP_LINE} and \
         SECOND_JUMP_LINE is {SECOND_JUMP_LINE}. Two distinguishable failures land here. If \
         SECOND_JUMP_LINE exceeds {doc_lines}, the fixture is too SHORT and nvim clamps the second \
         jump to the end of the buffer, landing it on the same row as the first. If FIRST_JUMP_LINE \
         is not below SECOND_JUMP_LINE, the two targets name the same line (or are inverted) and \
         the second `open_at` moves the cursor nowhere at all. Either way the same-file half of \
         this case goes vacuous: it would be asserting that a jump which never happened recorded \
         nothing. Lengthen `long_doc`'s body or separate the two targets — never lower \
         SECOND_JUMP_LINE to fit a short fixture."
    );

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");
    poll_history(&core, &waiter, win, "an a.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "a.md"
    });
    settle(&waiter, HISTORY_SETTLE);
    let rows_before = displays(&core.history_entries(win));
    assert!(
        !rows_before.iter().any(|d| d == "long.md"),
        "precondition: long.md must NOT already be in this pane's history, or the cross-file \
         growth assertion below is measuring a row `menu_rows` deduplicates away: {rows_before:?}"
    );

    // --- 1. CROSS-FILE: a match in another file pushes ONE entry ------------
    core.open_at(long_abs.clone(), FIRST_JUMP_LINE, 0);
    poll_pane_filename(&core, &waiter, grid, "long.md");
    poll_cursor_line(&core, &waiter, grid, FIRST_JUMP_LINE - 1);
    settle(&waiter, HISTORY_SETTLE);

    let rows_mid = displays(&core.history_entries(win));
    assert_eq!(
        rows_mid.len(),
        rows_before.len() + 1,
        "a CROSS-FILE OpenAt must grow the pane's stack by EXACTLY ONE entry — the same fold every \
         `:e` goes through. Before: {rows_before:?}, after: {rows_mid:?}"
    );
    assert_eq!(
        rows_mid.first().map(String::as_str),
        Some("long.md"),
        "the newest row must name the file the search match was in: {rows_mid:?}"
    );
    assert_eq!(
        &rows_mid[1..],
        &rows_before[..],
        "the new entry sits on top of the pane's previous rows, unchanged"
    );
    let can_back_mid = core.history_can_back(win);
    let can_forward_mid = core.history_can_forward(win);
    assert!(
        can_back_mid,
        "a.md is behind the new entry, so Back must be available BEFORE the same-file jump, or the \
         final step of this case proves nothing"
    );

    // --- 2. SAME FILE, ANOTHER LINE: nothing is recorded --------------------
    core.open_at(long_abs, SECOND_JUMP_LINE, 0);
    poll_cursor_line(&core, &waiter, grid, SECOND_JUMP_LINE - 1);
    settle(&waiter, HISTORY_SETTLE);

    assert_eq!(
        core.pane_status(grid).filename,
        "long.md",
        "precondition: the second OpenAt targets the SAME file, so the pane must still be showing \
         it — otherwise this is a cross-file jump in disguise"
    );
    let rows_after = displays(&core.history_entries(win));
    assert_eq!(
        rows_after, rows_mid,
        "a jump to another LINE of the SAME file must record NO history entry: `NavTarget::Edit` \
         carries no line number, so the derived target is identical and the fold has nothing new \
         to push. If this fails because `NavTarget` gained a position, the search panel's \
         history rule in `crates/wolf-gnome/src/sidebar/README.md` is what must change — not \
         this assertion."
    );
    assert_eq!(
        core.history_can_back(win),
        can_back_mid,
        "a same-file jump must leave Back availability untouched"
    );
    assert_eq!(
        core.history_can_forward(win),
        can_forward_mid,
        "a same-file jump must leave Forward availability untouched"
    );
    assert_eq!(
        current_display(&core.history_entries(win)).as_deref(),
        Some("long.md"),
        "the checkmark has not moved: the pane is on the same entry it was on"
    );

    // --- 3. The sharp form: a pushed duplicate is invisible to row count and can_back/can_forward,
    // but Back would then land on long.md again instead of a.md.
    core.history_back(win);
    poll_until(
        &waiter,
        "Back to land on a.md, the file the pane came FROM; long.md again means the same-file \
         jump pushed a DUPLICATE Edit entry, which `menu_rows` deduplicates out of the row list",
        || core.pane_status(grid).filename,
        |file| file == "a.md",
    );
    settle(&waiter, HISTORY_SETTLE);
    let landed = core.pane_status(grid).filename;
    assert_eq!(
        landed, "a.md",
        "Back landed on {landed:?}, not on a.md. The entry immediately behind the cursor must be \
         the file the pane came FROM: landing on long.md again means the same-file jump pushed a \
         DUPLICATE Edit entry, which `menu_rows` deduplicates out of the row list and which none \
         of the assertions above can see."
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The BUFFER-PICKER path records one navigation entry.
///
/// `InputEvent::SwitchBuffer { win, bufnr }` is a window-scoped `nvim_win_set_buf`
/// (never `:edit`), so it is the one front-end open path that does not go through a
/// filename at all. The window's buffer still changes, so `derive_target` yields a
/// different `Edit{path}` and the fold pushes.
///
/// ## Why the target is a `:badd`ed buffer, and not a file this pane already showed
///
/// `history_entries` deduplicates by distinct `NavTarget`, so switching back to a
/// file the pane has already visited leaves the ROW COUNT unchanged and there is
/// nothing to assert growth against. The buffer picker's candidate list is
/// `getbufinfo({'buflisted': 1})` — every listed buffer in the whole nvim, including
/// ones opened in another pane — so a listed buffer this pane has never shown is
/// the realistic case as well as the measurable one. `:badd` produces exactly that
/// in one command and without disturbing this window.
///
/// The bufnr is resolved through `WolfCore::list_buffers`, which is the same call
/// `buffer_picker::BufferPickerInner::open` makes, so this case sends the number the
/// front-end would have sent rather than one read out of a different map.
#[test]
fn switch_buffer_records_a_navigation_entry() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");
    poll_history(&core, &waiter, win, "an a.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "a.md"
    });

    // A listed buffer this window never displayed: `:badd` loads nothing and touches no window, so
    // the pane's history is untouched.
    ex_command(&core, "badd c.md");
    settle(&waiter, HISTORY_SETTLE);

    let rows_before = displays(&core.history_entries(win));
    assert!(
        !rows_before.iter().any(|d| d == "c.md"),
        "precondition: c.md must NOT be in this pane's history — `:badd` lists a buffer without \
         showing it anywhere, so if it appears here the pane displayed it somehow and the growth \
         assertion below would be measuring a row `menu_rows` deduplicates away: {rows_before:?}"
    );

    let listed = core.list_buffers();
    let target = listed
        .iter()
        .find(|buf| buf.name.ends_with("c.md"))
        .unwrap_or_else(|| {
            panic!(
                "`:badd c.md` did not put c.md in `getbufinfo({{'buflisted': 1}})`, which is the \
                 candidate list the buffer picker itself reads, so this case has no bufnr to \
                 switch to. Listed buffers were: {:?}",
                listed.iter().map(|b| b.name.clone()).collect::<Vec<_>>()
            )
        });
    let target_bufnr = target.bufnr;
    assert!(
        target_bufnr > 0,
        "the `:badd`ed c.md must carry a real nvim bufnr, got {target_bufnr}"
    );
    assert_ne!(
        target_bufnr,
        win_bufnr(&core, win),
        "precondition: the switch target must not be the buffer the window is ALREADY showing, or \
         `nvim_win_set_buf` is a no-op and the fold has nothing to derive differently"
    );

    // --- The buffer-picker activation, verbatim ------------------------------
    core.switch_buffer(win, target_bufnr);
    poll_pane_filename(&core, &waiter, grid, "c.md");
    poll_history(&core, &waiter, win, "a c.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "c.md"
    });
    settle(&waiter, HISTORY_SETTLE);

    let rows_after = displays(&core.history_entries(win));
    assert_eq!(
        rows_after.len(),
        rows_before.len() + 1,
        "one InputEvent::SwitchBuffer must grow the pane's stack by EXACTLY ONE entry. Before: \
         {rows_before:?}, after: {rows_after:?}"
    );
    assert_eq!(
        rows_after.first().map(String::as_str),
        Some("c.md"),
        "the NEWEST row must name the buffer that was switched to: {rows_after:?}"
    );
    assert_eq!(
        &rows_after[1..],
        &rows_before[..],
        "the new entry sits on top of the pane's previous rows, unchanged"
    );
    assert_eq!(
        win_bufnr(&core, win),
        target_bufnr,
        "the window must be holding the bufnr the picker sent, not some other buffer for the same \
         file"
    );
    assert!(
        core.history_can_back(win),
        "a.md is behind the new entry, so Back is available"
    );
    assert!(
        !core.history_can_forward(win),
        "a push parks the cursor at the TOP, so Forward is exhausted"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A crash restart's `.chdir` re-root records NOTHING: a directory change is not a file visit.
///
/// `InputEvent::Chdir { path }` is `:tcd`. No window changes its buffer, so every
/// pane's derived target is what it already was and the fold has nothing to push.
/// The pane keeps showing what it was showing, which is exactly what the user sees.
///
/// ## The negative half is a CHARACTERIZATION; the POSITIVE CONTROL is the
/// discriminator
///
/// No production line exists whose removal would make `:tcd` record, so nothing
/// reverts to redden the "rows unchanged" assertions alone. Without the control
/// they would also pass against a core that recorded NOTHING AT ALL — a deleted
/// `hist.observe(..)` in the fold — which is why the case ends by opening a file in
/// the NEW directory and asserting the stack grows by exactly one. That half
/// carries the shared revert.
///
/// ## Two premises this case measures rather than assumes
///
/// * **The chdir really happened.** "Nothing changed" is satisfied trivially by an
///   event that never arrived, so the case polls `WolfCore::live_cwd` — fed by the
///   `wolf_cwd` / `DirChanged` notification `:tcd` fires — until it names the new
///   directory.
/// * **The pane is showing a REAL FILE, not the startup buffer.** The `Chdir` input
///   handler re-homes an untouched ANONYMOUS buffer into the new cwd, which renames
///   it and would legitimately push an entry. The guard makes that a no-op for a
///   real file, so this case opens `a.md` first and asserts the pane is on it.
#[test]
fn changing_directory_records_no_navigation_entry() {
    let cwd = common::fresh_cwd();
    seed_three_markdown_files(&cwd);

    // A SECOND project directory, with a file of its own for the positive control.
    let other_dir = common::fresh_cwd();
    std::fs::write(other_dir.join("d.md"), DOC).expect("failed to write d.md in the second dir");
    let other_canon =
        std::fs::canonicalize(&other_dir).expect("the second temp dir should canonicalize");
    let d_abs = other_dir.join("d.md");

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");
    poll_history(&core, &waiter, win, "an a.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "a.md"
    });
    settle(&waiter, HISTORY_SETTLE);

    assert_eq!(
        core.pane_status(grid).filename,
        "a.md",
        "precondition: the pane must be showing a REAL file. The Chdir handler re-homes an \
         UNTOUCHED anonymous buffer into the new cwd, which renames it and would push an entry of \
         its own — the guard makes that a no-op only for a named, real file."
    );
    let rows_before = displays(&core.history_entries(win));
    let can_back_before = core.history_can_back(win);
    let can_forward_before = core.history_can_forward(win);
    let current_before = current_display(&core.history_entries(win));

    // --- 1. The crash restart's re-root, verbatim -----------------------------
    core.send_input(InputEvent::Chdir { path: other_dir });

    // Prove the chdir first: `live_cwd` is fed by the `wolf_cwd` notification `DirChanged` fires,
    // and is already canonicalized.
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while Instant::now() < deadline && core.live_cwd().as_deref() != Some(other_canon.as_path()) {
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
    assert_eq!(
        core.live_cwd().as_deref(),
        Some(other_canon.as_path()),
        "the captive nvim never reported a working directory of {}. Every assertion below is a \
         \"nothing changed\" assertion, and a chdir that never happened satisfies all of them — so \
         this precondition is what stops the case passing vacuously.",
        other_canon.display()
    );

    settle(&waiter, HISTORY_SETTLE);

    // --- 2. Nothing was recorded (the CHARACTERIZATION half) ----------------
    assert_eq!(
        displays(&core.history_entries(win)),
        rows_before,
        "a `:tcd` must record NO navigation entry: a directory change is not a file visit, and no \
         window changed its buffer, so every pane's derived target is what it already was"
    );
    assert_eq!(
        core.history_can_back(win),
        can_back_before,
        "a chdir must leave Back availability untouched"
    );
    assert_eq!(
        core.history_can_forward(win),
        can_forward_before,
        "a chdir must leave Forward availability untouched"
    );
    assert_eq!(
        current_display(&core.history_entries(win)),
        current_before,
        "a chdir must leave the history CURSOR where it was — the pane is still showing the file \
         it was showing"
    );
    assert_eq!(
        core.pane_status(grid).filename,
        "a.md",
        "a chdir must not move the pane off its buffer either"
    );

    // --- 3. Positive control (the discriminator): without it, all of the above also passes against
    // a core that records nothing, e.g. a deleted `history.observe(..)` in the effects' `Nav` arm.
    core.send_input(InputEvent::Open { path: d_abs });
    poll_pane_filename(&core, &waiter, grid, "d.md");
    poll_history(&core, &waiter, win, "a d.md row on top", |rows| {
        !rows.is_empty() && rows[0].display == "d.md"
    });
    settle(&waiter, HISTORY_SETTLE);

    let rows_after = displays(&core.history_entries(win));
    assert_eq!(
        rows_after.len(),
        rows_before.len() + 1,
        "POSITIVE CONTROL: opening a file in the NEW directory must still grow the stack by exactly \
         one. If this fails, the \"chdir records nothing\" assertions above are vacuous — the fold \
         is recording nothing whatsoever — and THAT is the finding, not the chdir. Before: \
         {rows_before:?}, after: {rows_after:?}"
    );
    assert_eq!(
        rows_after.first().map(String::as_str),
        Some("d.md"),
        "POSITIVE CONTROL: the newest row must name the file opened after the chdir: {rows_after:?}"
    );
    assert_eq!(
        &rows_after[1..],
        &rows_before[..],
        "POSITIVE CONTROL: the chdir left no entry BENEATH the new one either — the rows under it \
         are exactly the ones that were there before the chdir"
    );

    core.shutdown().expect("shutdown should be Ok");
}

// === 15. Edit entries keep their view across Back and Forward ===

/// How many numbered lines each of section 15's fixtures holds: far more than the core's grid
/// shows, so `zt` on [`VIEW_A_LINE`] or [`VIEW_B_LINE`] puts that line at the top.
const VIEW_DOC_LINES: u32 = 300;

/// The line section 15 scrolls to the top of `a.md`.
const VIEW_A_LINE: u32 = 120;

/// The line section 15 scrolls to the top of `b.md`, apart from [`VIEW_A_LINE`] so a view
/// carried from one file to the other reads differently.
const VIEW_B_LINE: u32 = 60;

/// A fixture of [`VIEW_DOC_LINES`] numbered lines.
fn view_doc() -> String {
    (1..=VIEW_DOC_LINES)
        .map(|n| format!("view line {n}\n"))
        .collect()
}

/// Polls until window `win` reads `(line, top_line)` as its cursor line and first visible line,
/// both 1-based, naming `when` on a timeout.
fn poll_view(core: &WolfCore, waiter: &FlushWaiter, win: i64, want: (u32, u32), when: &str) {
    poll_until(
        waiter,
        &format!("window {win} to read (cursor line, top line) = {want:?} {when}"),
        || core.window_cursor(win).map(|c| (c.cursor.line, c.top_line)),
        |seen| *seen == Some(want),
    );
}

/// T11: Back and Forward between two edit entries put each file's cursor and first visible line
/// back where the pane left them.
///
/// The positions are set with Ex line numbers and `zt`, and each is read before the pane leaves
/// it, so a timeout after Back or Forward names a view that was not restored rather than one
/// that was never there.
#[test]
fn edit_entries_keep_their_view_across_back_and_forward() {
    let cwd = common::fresh_cwd();
    for name in ["a.md", "b.md"] {
        std::fs::write(cwd.join(name), view_doc())
            .unwrap_or_else(|e| panic!("failed to write {name}: {e}"));
    }

    let (core, waiter) = start_core_in(cwd);
    let grid = wait_for_active_window_grid(&core, &waiter);
    let win = wait_for_win_handle(&core, &waiter, grid);
    let a_view = (VIEW_A_LINE, VIEW_A_LINE);
    let b_view = (VIEW_B_LINE, VIEW_B_LINE);

    ex_command(&core, "e a.md");
    poll_pane_filename(&core, &waiter, grid, "a.md");
    ex_command(&core, &VIEW_A_LINE.to_string());
    type_str(&core, "zt");
    poll_view(&core, &waiter, win, a_view, "premise: on a.md after `zt`");

    ex_command(&core, "e b.md");
    poll_pane_filename(&core, &waiter, grid, "b.md");
    ex_command(&core, &VIEW_B_LINE.to_string());
    type_str(&core, "zt");
    poll_view(&core, &waiter, win, b_view, "premise: on b.md after `zt`");
    poll_history(
        &core,
        &waiter,
        win,
        "the two newest history rows to be b.md then a.md",
        |rows| rows.len() >= 2 && rows[0].display == "b.md" && rows[1].display == "a.md",
    );

    core.history_back(win);
    poll_pane_filename(&core, &waiter, grid, "a.md");
    poll_view(
        &core,
        &waiter,
        win,
        a_view,
        "after Back to a.md: another line means Back does not restore the edit entry's cursor, \
         and the right line under another top line that it restores the cursor but not the view",
    );

    core.history_forward(win);
    poll_pane_filename(&core, &waiter, grid, "b.md");
    poll_view(
        &core,
        &waiter,
        win,
        b_view,
        "after Forward to b.md: another line or top line means Forward does not restore the \
         edit entry's view",
    );

    core.shutdown().expect("shutdown should be Ok");
}
