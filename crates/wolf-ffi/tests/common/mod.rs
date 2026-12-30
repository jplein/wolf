//! Shared helpers for `wolf-ffi` bridge integration tests.
//!
//! These tests drive a real, hermetic Neovim process (no mocks). The helpers the wolf-core and
//! wolf-gnome tests share live in the `wolf_test_support` crate and are re-exported here, among
//! them [`Lighthouse`], the oracle that reads expected colours from the pinned `lighthouse.lua`,
//! and its [`Background`], and the bounds of every wait, [`FLUSH_TIMEOUT`] and [`POLL_INTERVAL`].
//! Like the wolf-core suite, the wolf-ffi suite fails when it finds no nvim: [`nvim_bin_or_skip`]
//! panics when neither an absolute, existing `WOLF_NVIM_BIN` nor the Bazel-staged tree
//! (`WOLF_TEST_NVIM_DIR` → `//bazel/nvim:nvim_tree`) resolves, unless [`NVIM_SKIP_ENV`]
//! (`WOLF_TEST_ALLOW_NVIM_SKIP`) is `1`. A relative or missing `WOLF_NVIM_BIN` falls through to
//! the staged tree. It is also the state-dir funnel, so every test calls it before
//! `wolf_ffi_start`.
//!
//! The helpers defined below are wolf-ffi's own: the key constructors [`key_event`],
//! [`char_key`], [`named_key`], [`enter_key`] and [`esc_key`], [`type_str`] and
//! [`send_ex_command`]; the starters [`start_core`] and [`start_attached`], and
//! [`seed_markdown_cwd`]; the readers [`frame_text`], [`terminal_row_text`],
//! [`terminal_frame_text`], [`live_windows`], [`live_window_count`], [`ranked_snapshot`],
//! [`rows_ending_with`], [`bufnr_for_suffix`], [`in_place_row`] and [`active_in_place`]; the
//! polls [`poll_last`], [`poll_until`] and [`poll`], and the waits built on them, each named
//! `wait_for_…`, with [`focus_markdown_source`] and [`turn_in_place`]; [`canonicalize`]; the
//! vendored-tree resolvers, which read their variables through
//! `wolf_test_support::resolve_test_runfile`; and [`copy_dir_recursive`].
//!
//! A test waits through these rather than a deadline loop of its own, so that every wait is
//! bounded by [`FLUSH_TIMEOUT`] and polls every [`POLL_INTERVAL`].

#![allow(dead_code, unused_imports)] // Not every helper is used by every test binary.

use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use wolf_ffi::{
    wolf_ffi_start, FfiBufferRow, FfiFrame, FfiInPlace, FfiKeyEvent, FfiPreview, FfiTerminalFrame,
    WolfCoreHandle,
};
use wolf_test_support::resolve_test_runfile;

pub use wolf_test_support::{
    assert_child_passed, deescape, fresh_cwd, init_lua_path, list_tree, nvim_bin_or_skip,
    pin_default_shell, plant_home, planted_home_or_return, rg_bin_or_skip, run_child, Background,
    Lighthouse, ScratchDir, DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT, NVIM_SKIP_ENV, PLANT_BODY,
    PLANT_ENV, PLATFORM_STATE_REL, POLL_INTERVAL,
};

// -- FfiKeyEvent.kind discriminants (mirror `wolf-ffi/src/discriminants.rs` `mod kind`) --
/// A printable character (`ch` carries the Unicode scalar).
pub const KIND_CHAR: u8 = 0;
/// The Enter / Return key (executes the typed Ex command).
pub const KIND_ENTER: u8 = 1;
/// The Escape key (leaves insert mode back to normal mode).
pub const KIND_ESC: u8 = 2;

/// The lowest real WINDOW grid id (grid 1 is the outer/global grid; editor windows
/// are `>= 2` under `ext_multigrid`).
pub const WINDOW_GRID_MIN: u64 = 2;

/// A short settle between window-cycling `:wincmd w` attempts, long enough for the
/// `WinEnter`/`BufEnter` autocmd to re-emit `wolf_current_file` (so
/// `is_markdown_active()` reflects the newly-focused window).
pub const CYCLE_SETTLE: Duration = Duration::from_millis(150);

/// The `max` a [`ranked_snapshot`] asks for, large enough that no test's buffer set is
/// truncated.
const RANKED_MAX: usize = 100;

/// Builds an `FfiKeyEvent` of `kind` carrying `ch`, with Ctrl as given and no other modifier.
pub fn key_event(kind: u8, ch: char, ctrl: bool) -> FfiKeyEvent {
    FfiKeyEvent {
        kind,
        ch: ch as u32,
        fnum: 0,
        ctrl,
        shift: false,
        alt: false,
        meta: false,
    }
}

/// Builds a printable-character `FfiKeyEvent` (kind=Char) for `c`, all modifiers
/// false.
pub fn char_key(c: char) -> FfiKeyEvent {
    key_event(KIND_CHAR, c, false)
}

/// Builds an `FfiKeyEvent` of `kind` that carries no character, such as Escape or Tab, all
/// modifiers false.
pub fn named_key(kind: u8) -> FfiKeyEvent {
    key_event(kind, '\0', false)
}

/// Builds an Enter `FfiKeyEvent` (kind=Enter), all modifiers false.
pub fn enter_key() -> FfiKeyEvent {
    named_key(KIND_ENTER)
}

/// Builds an Escape `FfiKeyEvent` (kind=Esc), all modifiers false.
pub fn esc_key() -> FfiKeyEvent {
    named_key(KIND_ESC)
}

/// Types each char of `s` through the same `send_key`/`FfiKeyEvent` path the
/// generated Swift glue uses, and presses nothing after them.
pub fn type_str(handle: &WolfCoreHandle, s: &str) {
    for c in s.chars() {
        handle.send_key(char_key(c));
    }
}

/// Types `cmd` as an Ex command and presses Enter, through the same
/// `send_key`/`FfiKeyEvent` path the generated Swift glue uses. `cmd` includes
/// the leading `:`, e.g. `":vsplit"`.
///
/// A command typed through it reaches `runtime/nvim/init.lua`'s command-line routing,
/// as a user's would, so `:q` and `:qa!` are Wolf's quits, which close a pane or notify
/// `close_tab` and leave Neovim running, not Vim's.
/// See runtime/nvim/README.md#decisions
pub fn send_ex_command(handle: &WolfCoreHandle, cmd: &str) {
    type_str(handle, cmd);
    handle.send_key(enter_key());
}

/// Starts a core over `init_lua` in `cwd` at the default grid size, without waiting for it
/// to attach.
pub fn start_core(init_lua: &Path, cwd: &Path) -> WolfCoreHandle {
    wolf_ffi_start(
        init_lua.to_string_lossy().into_owned(),
        cwd.to_string_lossy().into_owned(),
        DEFAULT_COLS,
        DEFAULT_ROWS,
    )
    .expect("wolf_ffi_start should return a handle (is WOLF_NVIM_BIN a valid nvim?)")
}

/// Starts a core over the captive `init.lua` in `cwd` and blocks until it attaches.
pub fn start_attached(cwd: &Path) -> WolfCoreHandle {
    let handle = start_core(&init_lua_path(), cwd);
    wait_for_attach(&handle);
    handle
}

/// Seeds a fresh temp cwd with a single real Markdown file `alpha.md`. Returns the
/// live `TempDir` (kept alive until after `shutdown()`) so it outlives the core as
/// nvim's working dir + search root.
pub fn seed_markdown_cwd() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(
        tmp.path().join("alpha.md"),
        "# Alpha Heading\n\nSome paragraph text.\n",
    )
    .expect("failed to write alpha.md");
    tmp
}

/// The text of `frame`'s cells, row-major, joined with no separator.
pub fn frame_text(frame: &FfiFrame) -> String {
    frame.cells().into_iter().map(|cell| cell.text).collect()
}

/// Row `row`'s text from `row_cells`, an empty cell as one space, trailing spaces trimmed.
pub fn terminal_row_text(frame: &FfiTerminalFrame, row: u16) -> String {
    let mut text: String = frame
        .row_cells(row)
        .iter()
        .map(|cell| {
            let t = cell.text();
            if t.is_empty() {
                " ".to_owned()
            } else {
                t
            }
        })
        .collect();
    text.truncate(text.trim_end_matches(' ').len());
    text
}

/// Every row of `frame`, as [`terminal_row_text`] reads it, joined by newlines.
pub fn terminal_frame_text(frame: &FfiTerminalFrame) -> String {
    (0..frame.rows())
        .map(|row| terminal_row_text(frame, row))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The live editor WINDOW grids (id + win handle) from `windows()`: grids >=
/// [`WINDOW_GRID_MIN`] that are not hidden. `windows()` returns ALL windows (the
/// Swift side filters), so this applies the same filter the pane container
/// uses to count live panes.
pub fn live_windows(handle: &WolfCoreHandle) -> Vec<(u64, i64)> {
    handle
        .windows()
        .iter()
        .filter(|w| !w.hidden() && w.grid() >= WINDOW_GRID_MIN)
        .map(|w| (w.grid(), w.win()))
        .collect()
}

/// How many [`live_windows`] there are.
pub fn live_window_count(handle: &WolfCoreHandle) -> usize {
    handle
        .windows()
        .iter()
        .filter(|w| !w.hidden() && w.grid() >= WINDOW_GRID_MIN)
        .count()
}

/// A fresh buffer-picker snapshot ranked over the empty query. The picker snapshots
/// `list_buffers()` at construction, so every read constructs a new picker.
pub fn ranked_snapshot(handle: &WolfCoreHandle) -> Vec<FfiBufferRow> {
    handle.buffer_picker().ranked(String::new(), RANKED_MAX)
}

/// The number of ranked rows whose `display()` ends with `suffix` (robust to
/// cwd-relative vs. absolute display and `/var`↔`/private/var` symlinking).
pub fn rows_ending_with(rows: &[FfiBufferRow], suffix: &str) -> usize {
    rows.iter()
        .filter(|r| r.display().ends_with(suffix))
        .count()
}

/// The `bufnr()` of the first ranked row whose `display()` ends with `suffix`.
pub fn bufnr_for_suffix(rows: &[FfiBufferRow], suffix: &str) -> Option<i64> {
    rows.iter()
        .find(|r| r.display().ends_with(suffix))
        .map(FfiBufferRow::bufnr)
}

/// The `in_place()` row of window `win`, after a `sync_panes`, which advances the in-process
/// pane model that tells Neovim which windows edit in place.
pub fn in_place_row(handle: &WolfCoreHandle, win: i64) -> Option<FfiInPlace> {
    handle.sync_panes();
    handle.in_place().into_iter().find(|row| row.win() == win)
}

/// `path` canonicalized, or as given when it does not resolve on disk, for a comparison
/// robust to macOS `/var` -> `/private/var` symlinking.
pub fn canonicalize(path: &str) -> PathBuf {
    Path::new(path)
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from(path))
}

/// Calls `read` until `done` holds of what it returns, and returns that, or the last value
/// read once [`FLUSH_TIMEOUT`] has passed, for the caller to assert on.
pub fn poll_last<T>(mut read: impl FnMut() -> T, done: impl Fn(&T) -> bool) -> T {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let value = read();
        if done(&value) || Instant::now() >= deadline {
            return value;
        }
        sleep(POLL_INTERVAL);
    }
}

/// [`poll_last`], panicking with `what` and the last value read when `done` never holds.
pub fn poll_until<T: Debug>(what: &str, read: impl FnMut() -> T, done: impl Fn(&T) -> bool) -> T {
    let value = poll_last(read, &done);
    assert!(
        done(&value),
        "timed out after {FLUSH_TIMEOUT:?} waiting for {what}; the last read was {value:?}"
    );
    value
}

/// Polls `pred` until it returns `true`; panics with `desc` after [`FLUSH_TIMEOUT`].
pub fn poll(desc: &str, pred: impl FnMut() -> bool) {
    assert!(
        poll_last(pred, |&done| done),
        "timed out after {FLUSH_TIMEOUT:?} waiting for: {desc}"
    );
}

/// Blocks until the attached active frame reports a non-empty grid (`cols > 0`), the
/// attach handshake.
pub fn wait_for_attach(handle: &WolfCoreHandle) {
    poll_until(
        "the core to attach and report a non-empty active frame (cols)",
        || handle.read_frame().cols(),
        |&cols| cols > 0,
    );
}

/// Blocks until the core's `current_file()` ends with `suffix` (a BASENAME match, robust
/// to absolute-vs-cwd-relative display and to `/var`↔`/private/var` symlinking),
/// deterministically confirming that file is the ACTIVE buffer. Unlike
/// `is_markdown_active` — which stays true across a markdown→markdown `:e` and so cannot
/// witness the switch — this only flips once the `wolf_current_file` notification for the
/// new buffer has landed. Panics with `suffix` on timeout.
pub fn wait_for_current_file(handle: &WolfCoreHandle, suffix: &str) {
    poll_until(
        &format!("current_file() to end with {suffix}"),
        || handle.current_file(),
        |current| current.ends_with(suffix),
    );
}

/// Blocks until `handle.is_markdown_active()` equals `target`, then asserts it.
pub fn wait_for_markdown_active(handle: &WolfCoreHandle, target: bool, desc: &str) {
    let got = poll_last(|| handle.is_markdown_active(), |&got| got == target);
    assert_eq!(
        got, target,
        "is_markdown_active() should be {target} ({desc})"
    );
}

/// Whether the active pane of `handle`'s published layout edits in place, by its
/// `pane_in_place()` column; `None` while no bound pane is active.
pub fn active_in_place(handle: &WolfCoreHandle) -> Option<bool> {
    let layout = handle.pane_layout();
    let at = layout
        .pane_ids()
        .iter()
        .position(|&id| id == layout.active())?;
    layout.pane_in_place().get(at).copied()
}

/// Runs Edit in Place over the active pane once it is bound and Neovim's current buffer is
/// Markdown, then polls, syncing the panes, until the layout's `pane_in_place()` column holds it
/// in place. Panics, as a premise, when Edit in Place answers `false`.
pub fn turn_in_place(handle: &WolfCoreHandle) {
    poll(
        "premise: a bound active pane over a Markdown buffer before Edit in Place",
        || {
            handle.sync_panes();
            active_in_place(handle).is_some() && handle.is_markdown_active()
        },
    );
    assert!(
        handle.edit_in_place(),
        "premise: Edit in Place turns the active pane, plain on a Markdown buffer, in place; it \
         answered false"
    );
    poll(
        "the active pane to edit in place after Edit in Place, by pane_in_place()",
        || {
            handle.sync_panes();
            active_in_place(handle) == Some(true)
        },
    );
}

/// Blocks until `handle.is_preview_active()` equals `target`, then asserts it. The
/// preview analogue of [`wait_for_markdown_active`]: `is_preview_active()` reads the
/// snapshot's `current_is_preview`, re-asserted async via `wolf_current_file`, so a
/// synchronous read right after an in-place bind races that emit.
pub fn wait_for_preview_active(handle: &WolfCoreHandle, target: bool, desc: &str) {
    let got = poll_last(|| handle.is_preview_active(), |&got| got == target);
    assert_eq!(
        got, target,
        "is_preview_active() should be {target} ({desc})"
    );
}

/// Blocks until `handle.active_win()` equals `target`, then asserts it. Focus and
/// window identity ride the async notification path, so a synchronous read right
/// after a typed `:vsplit` or an in-place bind can be stale.
pub fn wait_for_active_win(handle: &WolfCoreHandle, target: i64, desc: &str) {
    let got = poll_last(|| handle.active_win(), |&got| got == target);
    assert_eq!(got, target, "active_win() should be {target} ({desc})");
}

/// Blocks until `handle.active_win()` reports a real (nonzero) handle, returning it.
pub fn wait_for_nonzero_active_win(handle: &WolfCoreHandle) -> i64 {
    poll_until(
        "a nonzero active_win()",
        || handle.active_win(),
        |&win| win != 0,
    )
}

/// Blocks until exactly `n` [`live_windows`] exist, then asserts it.
pub fn wait_for_window_count(handle: &WolfCoreHandle, n: usize, desc: &str) {
    let count = poll_last(|| live_window_count(handle), |&count| count == n);
    assert_eq!(count, n, "there should be {n} live window grids ({desc})");
}

/// Blocks until `predicate(&previews)` holds on a fresh `previews()` snapshot,
/// returning that snapshot. Panics with `desc` on timeout.
pub fn wait_for_previews(
    handle: &WolfCoreHandle,
    desc: &str,
    predicate: impl Fn(&[FfiPreview]) -> bool,
) -> Vec<FfiPreview> {
    let previews = poll_last(|| handle.previews(), |previews| predicate(previews));
    assert!(
        predicate(&previews),
        "timed out after {FLUSH_TIMEOUT:?} waiting for previews() ({desc})"
    );
    previews
}

/// Blocks until the `previews()` row of `source_bufnr` announces a pushed body, then until the
/// HTML of `pushed_body(source_bufnr)` holds `text`, and returns that HTML. Panics naming `text`
/// on timeout.
pub fn wait_for_pushed_body(handle: &WolfCoreHandle, source_bufnr: i64, text: &str) -> String {
    wait_for_previews(
        handle,
        &format!("a body_version above 0 on source buffer {source_bufnr}'s row"),
        |p| {
            p.iter()
                .any(|row| row.source_bufnr() == source_bufnr && row.body_version() > 0)
        },
    );
    poll_until(
        &format!("source buffer {source_bufnr}'s pushed body to hold {text:?}"),
        || handle.pushed_body(source_bufnr).html(),
        |body| body.contains(text),
    )
}

/// Blocks until `predicate(&rows)` holds on a fresh [`ranked_snapshot`], returning that
/// snapshot. Panics with `desc` on timeout.
pub fn wait_for_ranked(
    handle: &WolfCoreHandle,
    desc: &str,
    predicate: impl Fn(&[FfiBufferRow]) -> bool,
) -> Vec<FfiBufferRow> {
    let rows = poll_last(|| ranked_snapshot(handle), |rows| predicate(rows));
    assert!(
        predicate(&rows),
        "timed out after {FLUSH_TIMEOUT:?} waiting for a ranked picker snapshot ({desc})"
    );
    rows
}

/// Blocks until the active frame's [`frame_text`] holds `needle`, returning that text.
pub fn wait_for_frame_text(handle: &WolfCoreHandle, needle: &str) -> String {
    let text = poll_last(
        || frame_text(&handle.read_frame()),
        |text| text.contains(needle),
    );
    assert!(
        text.contains(needle),
        "timed out after {FLUSH_TIMEOUT:?} waiting for the active frame to render \
         {needle:?} (last frame text: {text:?})"
    );
    text
}

/// Blocks until session `id`'s [`terminal_frame_text`] holds `needle`, returning that
/// text. Panics with the frame's text on timeout.
pub fn wait_for_terminal_text(handle: &WolfCoreHandle, id: u64, needle: &str) -> String {
    let text = poll_last(
        || terminal_frame_text(&handle.terminal_frame(id)),
        |text| text.contains(needle),
    );
    assert!(
        text.contains(needle),
        "timed out after {FLUSH_TIMEOUT:?} waiting for session {id} to show {needle:?}; its \
         frame reads:\n{text}"
    );
    text
}

/// Drains layout intents until one of `kind` arrives, returning its `win()`. Panics with
/// `desc` and the kinds drained before it on timeout.
pub fn wait_for_intent(handle: &WolfCoreHandle, kind: u8, desc: &str) -> i64 {
    let mut seen = Vec::new();
    let win = poll_last(
        || {
            for intent in handle.drain_intents() {
                if intent.kind() == kind {
                    return Some(intent.win());
                }
                seen.push(intent.kind());
            }
            None
        },
        Option::is_some,
    );
    win.unwrap_or_else(|| {
        panic!("timed out after {FLUSH_TIMEOUT:?} waiting for {desc}; intent kinds seen: {seen:?}")
    })
}

/// Blocks until `handle.cwd()` and `target` canonicalize to the same path, then asserts
/// it.
pub fn wait_for_cwd(handle: &WolfCoreHandle, target: &Path) {
    let target = target
        .canonicalize()
        .expect("failed to canonicalize the chdir target");
    let reported = poll_last(|| handle.cwd(), |reported| canonicalize(reported) == target);
    assert_eq!(
        canonicalize(&reported),
        target,
        "cwd() should follow chdir (reported={reported:?})"
    );
}

/// Blocks until the file at `path` holds at least `lines` lines, returning its contents.
/// A test reads Neovim's state from such a sentinel, which a typed
/// `:lua vim.fn.writefile(…)` writes.
pub fn wait_for_sentinel(path: &Path, lines: usize) -> String {
    let contents = poll_last(
        || std::fs::read_to_string(path).unwrap_or_default(),
        |contents| contents.lines().count() >= lines,
    );
    assert!(
        contents.lines().count() >= lines,
        "nvim should have written {} with {lines} lines within {FLUSH_TIMEOUT:?} (got \
         {contents:?})",
        path.display()
    );
    contents
}

/// Cycles editor windows with `:wincmd w` until the active window reports a
/// markdown buffer (`is_markdown_active()`), so a subsequent edit lands on the
/// SOURCE pane rather than the (non-markdown) preview scratch pane. With exactly
/// two panes this needs at most one cycle.
pub fn focus_markdown_source(handle: &WolfCoreHandle) {
    poll("the window cycle to focus the markdown source pane", || {
        if handle.is_markdown_active() {
            return true;
        }
        send_ex_command(handle, ":wincmd w");
        sleep(CYCLE_SETTLE);
        false
    });
}

/// Resolves the vendored orlando plugin tree from `WOLF_TEST_ORLANDO_DIR`, whose
/// inner content is `orlando/` (i.e. `<dir>/orlando/plugin/orlando.lua`). BOTH
/// supported environments stage that tree and set the variable: Bazel's runfiles on
/// macOS (`$(rootpath //bazel/orlando:orlando_tree)`, wired in the `rust_test`'s
/// `env`) and `flake.nix`'s `linuxShell.shellHook` on Linux (from the `wolfOrlando`
/// derivation, which builds the commit `bazel/orlando/extensions.bzl` pins).
///
/// `None` is what a run OUTSIDE both gets — a bare `cargo test` on a host with no
/// devShell — where `orlando_load` / `orlando_bg_stress` SKIP correctly; inside
/// either environment a `None` is a LOST EXPORT, silently turning those tests into
/// no-op passes.
/// `the_shellhook_still_stages_the_vendored_lua_trees_for_the_ffi_tests` in
/// `crates/wolf-gnome/tests/flake_exports.rs` is the guard against that deletion.
/// Mirrors the `*_or_none` / `*_or_skip` convention of the other runfile helpers and
/// reuses the same [`resolve_test_runfile`] mechanism as [`init_lua_path`] /
/// [`nvim_bin_or_skip`].
#[must_use]
pub fn orlando_dir_or_none() -> Option<PathBuf> {
    resolve_test_runfile("WOLF_TEST_ORLANDO_DIR")
}

/// Resolves the vendored lighthouse colorscheme tree from `WOLF_TEST_LIGHTHOUSE_DIR`,
/// whose inner content is `lighthouse/` (i.e. `<dir>/lighthouse/colors/lighthouse.lua`).
/// BOTH supported environments stage that tree and set the variable: Bazel's runfiles
/// on macOS (`$(rootpath //bazel/lighthouse:lighthouse_tree)`, wired in the
/// `rust_test`'s `env`) and `flake.nix`'s `linuxShell.shellHook` on Linux (from the
/// `wolfLighthouse` derivation, which builds the commit
/// `bazel/lighthouse/extensions.bzl` pins).
///
/// `None` is what a run OUTSIDE both gets — a bare `cargo test` on a host with no
/// devShell — where `lighthouse_load` SKIPS correctly and `orlando_bg_stress` drops
/// its colorscheme overlay; inside either environment a `None` is a LOST EXPORT,
/// silently turning `lighthouse_load` into a no-op pass.
/// `the_shellhook_still_stages_the_vendored_lua_trees_for_the_ffi_tests` in
/// `crates/wolf-gnome/tests/flake_exports.rs` is the guard against that deletion.
/// Mirrors the `*_or_none` / `*_or_skip` convention of the other runfile helpers and
/// reuses the same [`resolve_test_runfile`] mechanism as [`init_lua_path`] /
/// [`nvim_bin_or_skip`].
#[must_use]
pub fn lighthouse_dir_or_none() -> Option<PathBuf> {
    resolve_test_runfile("WOLF_TEST_LIGHTHOUSE_DIR")
}

/// Resolves a compiled treesitter-parsers tree from either platform's provider,
/// Bazel first:
///
/// 1. `WOLF_TEST_PARSERS_DIR` → `$(rootpath //bazel/treesitter-parsers:parsers_tree)`,
///    the `parsers_tree` TreeArtifact whose inner content is `parsers/` (i.e.
///    `<dir>/parsers/parser/go.so`).
/// 2. `WOLF_PARSERS_DIR`, the Linux devShell's export (`flake.nix`), a store path
///    whose content is flat (`<dir>/parser/go.so`). It is the same variable
///    `runtime/nvim/init.lua`'s gate falls back to.
///
/// **The Bazel variable wins, and the order is load-bearing.** Under Bazel the
/// staged runfiles are what the target's `data` guarantees and what its assertions
/// were written against, so a stray devShell variable inherited into a Bazel
/// invocation must never shadow them. On the cargo path `WOLF_TEST_PARSERS_DIR` is
/// never set, so the second arm is reached unconditionally.
///
/// Returns `None` only when NEITHER resolves — a host with neither the Bazel
/// staging nor the devShell exports — so `treesitter_parser_abi` SKIPS gracefully
/// there rather than failing. Mirrors the `*_or_none` / `*_or_skip` convention of
/// the other runfile helpers and reuses the same [`resolve_test_runfile`] mechanism as
/// [`init_lua_path`] / [`nvim_bin_or_skip`]; that helper returns an absolute
/// existing path unchanged, which is what lets a `/nix/store/…` value work with no
/// change to it.
#[must_use]
pub fn parsers_dir_or_none() -> Option<PathBuf> {
    resolve_test_runfile("WOLF_TEST_PARSERS_DIR")
        .or_else(|| resolve_test_runfile("WOLF_PARSERS_DIR"))
}

/// Resolves a vendored nvim-treesitter (main queries) tree from either platform's
/// provider, Bazel first:
///
/// 1. `WOLF_TEST_NVIM_TREESITTER_DIR` →
///    `$(rootpath //bazel/nvim-treesitter:nvim_treesitter_tree)`, the
///    `nvim_treesitter_tree` TreeArtifact whose inner content is `nvim-treesitter/`
///    (i.e. `<dir>/nvim-treesitter/queries/markdown/injections.scm`).
/// 2. `WOLF_NVIM_TREESITTER_DIR`, the Linux devShell's export (`flake.nix`),
///    pointing at the flake's assembled runtimepath-shaped nvim-treesitter tree,
///    with `queries/`, `lua/` and `plugin/` as siblings (i.e.
///    `<dir>/queries/markdown/injections.scm`). It is the same variable
///    `runtime/nvim/init.lua`'s gate falls back to. Its revision comes from the
///    flake's nixpkgs, a pin separate from Bazel's that is matched to it by hand,
///    so the two queries trees diverge only when one pin is bumped without the
///    other — see `bazel/nvim-treesitter/README.md#the-pin`.
///
/// **The Bazel variable wins, and the order is load-bearing** — see
/// [`parsers_dir_or_none`] for why. Callers must accommodate both layouts: probe
/// for an inner `nvim-treesitter/` and fall back to the directory itself.
///
/// Returns `None` only when NEITHER resolves — a host with neither the Bazel
/// staging nor the devShell exports — so `treesitter_highlight` SKIPS gracefully
/// there rather than failing. Mirrors the `*_or_none` / `*_or_skip` convention of
/// the other runfile helpers and reuses the same [`resolve_test_runfile`] mechanism as
/// [`init_lua_path`] / [`nvim_bin_or_skip`].
#[must_use]
pub fn nvim_treesitter_dir_or_none() -> Option<PathBuf> {
    resolve_test_runfile("WOLF_TEST_NVIM_TREESITTER_DIR")
        .or_else(|| resolve_test_runfile("WOLF_NVIM_TREESITTER_DIR"))
}

/// Recursively copies the directory tree at `src` into `dst` (creating `dst` and
/// any parent dirs), preserving the relative layout.
///
/// Used by the `orlando_load` test to stage a sibling `orlando/` next to a temp
/// `init.lua`, because the captive `init.lua` self-locates the plugin relative to
/// ITS OWN directory. Entries are classified with [`std::fs::metadata`] (which
/// FOLLOWS symlinks) rather than [`std::fs::DirEntry::file_type`], because under
/// Bazel the runfiles entries are symlinks into the output tree and would
/// otherwise be skipped; [`std::fs::copy`] likewise follows the source symlink to
/// copy the real file content.
pub fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        // metadata() follows symlinks so a symlinked dir is recursed into and a
        // symlinked file is copied by content (correct for Bazel runfiles).
        let meta = std::fs::metadata(&from)?;
        if meta.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}
