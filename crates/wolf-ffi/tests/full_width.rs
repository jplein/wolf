//! Integration test for the `wolf-ffi` FULL-WIDTH (per-buffer content width)
//! bridge surface: the native-facing editor-affecting toggle that backs the macOS
//! "Use full width for content" command (`:WolfFullWidth`).
//!
//!   * `WolfCoreHandle::toggle_full_width(&self)` -> `InputEvent::ToggleFullWidth`
//!     -> the `wolf_toggle_full_width()` Lua helper in `init.lua`, which flips the
//!     effective buffer's `b:wolf_full_width` (targeting the SOURCE buffer when the
//!     active pane is a preview scratch) and re-emits the current-file /
//!     per-window full-width / previews notifications.
//!   * `WolfCoreHandle::is_full_width_active(&self) -> bool` — the active buffer's
//!     flag (drives the View-menu checkmark).
//!   * `WolfCoreHandle::full_width_for_win(&self, win: i64) -> bool` — the
//!     per-window map that threads `maxCols: nil` (full) vs `90` (default) into the
//!     front-end pane geometry.
//!   * `FfiPreview::source_full_width() -> bool` — the preview's SOURCE-buffer flag.
//!
//! This drives the RUST half against a REAL, hermetic Neovim — NO mocks, per the
//! project testing policy. It is the sibling of `terminal.rs` (the other
//! editor-affecting toggle) and `preview.rs` (same staging / SKIP-when-unset
//! machinery, reusing `tests/common/mod.rs`).
//!
//! ## What backs it
//!
//! The `wolf_core::InputEvent::ToggleFullWidth` variant, the
//! `Snapshot.current_is_full_width` / `full_width` state, the `wolf_full_width`
//! notification, and the `wolf_toggle_full_width()` / `wolf_setup_full_width()`
//! helpers in `runtime/nvim/init.lua`. The `//crates/wolf-ffi:full_width`
//! `rust_test` target runs this file under Bazel.
//!
//! We drive `toggle_full_width()` (the HANDLE method that actually runs the helper)
//! rather than relying on `:WolfFullWidth` to toggle — the Ex-command only enqueues
//! an `FfiCommand` with no front-end dispatcher present to call the method back
//! (exactly as `terminal.rs` drives `toggle_terminal()` directly). The command
//! channel itself is proven separately below by draining the kind `wolf_ffi_command_kind` gives
//! `full_width`.
//!
//! ## SKIP-when-unset policy
//!
//! Like its siblings, this test needs a pinned nvim (`WOLF_NVIM_BIN` or the
//! Bazel-staged tree). It **loudly SKIPS** (no-op pass) when none is available, via
//! `common::nvim_bin_or_skip`. See `tests/common/mod.rs`.

mod common;

use std::thread::sleep;
use std::time::{Duration, Instant};

use common::{
    focus_markdown_source, live_window_count, send_ex_command, wait_for_attach,
    wait_for_current_file, wait_for_markdown_active, wait_for_previews,
};
use wolf_ffi::{wolf_ffi_command_kind, wolf_ffi_start};

/// Generous overall timeout for nvim `--embed` startup plus each async effect (the
/// `toggle_full_width` notification round-trip, the out-of-band `wolf_full_width` /
/// `wolf_current_file` / `wolf_preview` re-emits) to settle. Mirrors the sibling
/// tests' `FLUSH_TIMEOUT`.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// Poll cadence while waiting for an effect to surface. Mirrors the siblings.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The two-pane window count reached after a typed `:vsplit`.
const TWO_PANES: usize = 2;

/// The registry `id` of Use Full Width, whose drained kind step 3 polls for.
const FULL_WIDTH_ID: &str = "full_width";

/// Polls `handle.drain_commands()` until an `FfiCommand` with the given `kind`
/// appears, or panics after [`FLUSH_TIMEOUT`].
fn poll_for_command_kind(handle: &wolf_ffi::WolfCoreHandle, kind: u8, desc: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while Instant::now() < deadline {
        for cmd in handle.drain_commands() {
            if cmd.kind() == kind {
                return;
            }
        }
        sleep(POLL_INTERVAL);
    }
    panic!("timed out after {FLUSH_TIMEOUT:?} waiting for command kind {kind} ({desc})");
}

/// Blocks until `handle.is_full_width_active()` equals `target`, then asserts it.
fn wait_for_full_width_active(handle: &wolf_ffi::WolfCoreHandle, target: bool, desc: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut got = handle.is_full_width_active();
    while Instant::now() < deadline {
        got = handle.is_full_width_active();
        if got == target {
            return;
        }
        sleep(POLL_INTERVAL);
    }
    assert_eq!(
        got, target,
        "is_full_width_active() should be {target} ({desc})"
    );
}

/// Blocks until `handle.full_width_for_win(win)` equals `target`, then asserts it.
fn wait_for_win_full_width(handle: &wolf_ffi::WolfCoreHandle, win: i64, target: bool, desc: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut got = handle.full_width_for_win(win);
    while Instant::now() < deadline {
        got = handle.full_width_for_win(win);
        if got == target {
            return;
        }
        sleep(POLL_INTERVAL);
    }
    assert_eq!(
        got, target,
        "full_width_for_win({win}) should be {target} ({desc})"
    );
}

/// Blocks until exactly `n` live editor window grids exist, then asserts it.
/// Mirrors `preview.rs`.
fn wait_for_window_count(handle: &wolf_ffi::WolfCoreHandle, n: usize, desc: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut count = live_window_count(handle);
    while Instant::now() < deadline {
        count = live_window_count(handle);
        if count == n {
            return;
        }
        sleep(POLL_INTERVAL);
    }
    assert_eq!(count, n, "there should be {n} live window grids ({desc})");
}

#[test]
fn full_width_toggles_active_buffer_and_routes_the_command() {
    // Loud SKIP (no-op pass) when no pinned nvim is available, exactly like the
    // sibling tests. Otherwise export the resolved binary so wolf-core launches it.
    let Some(nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };
    std::env::set_var("WOLF_NVIM_BIN", &nvim_bin);

    let init_lua = common::init_lua_path();

    // A fresh temp cwd (it is nvim's working dir + search root, so it must outlive the session), kept
    // alive until after `shutdown()`, then dropped explicitly at the end.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");

    // Argument order mirrors the sibling tests exactly: (init_lua, cwd, cols, rows).
    let handle = wolf_ffi_start(
        init_lua.to_string_lossy().into_owned(),
        tmp.path().to_string_lossy().into_owned(),
        common::DEFAULT_COLS,
        common::DEFAULT_ROWS,
    )
    .expect("wolf_ffi_start should return a handle (is WOLF_NVIM_BIN a valid nvim?)");

    // --- 1. Attach ----------------------------------------------------------
    wait_for_attach(&handle);

    // --- 2. A fresh buffer defaults to the ~90-char width (not full width) ---
    assert!(
        !handle.is_full_width_active(),
        "a fresh buffer must default to the ~90-char content width (is_full_width_active == false)"
    );

    // --- 3. :WolfFullWidth<CR> only enqueues a command: nothing acts on the drain, so the flag
    // stays put. Drain startup noise first.
    let _ = handle.drain_commands();
    send_ex_command(&handle, ":WolfFullWidth");
    poll_for_command_kind(
        &handle,
        wolf_ffi_command_kind(FULL_WIDTH_ID.to_string()),
        ":WolfFullWidth",
    );
    // The routed-but-undispatched command left the flag untouched.
    assert!(
        !handle.is_full_width_active(),
        "an undispatched :WolfFullWidth command must NOT toggle the flag on its own"
    );

    // --- 4. Direct editor-affecting toggle flips the flag ON -----------------
    let win = handle.active_win();
    assert_ne!(
        win, 0,
        "attach should report a nonzero active window handle"
    );
    handle.toggle_full_width();
    wait_for_full_width_active(&handle, true, "after the first toggle_full_width()");
    wait_for_win_full_width(
        &handle,
        win,
        true,
        "the active window's per-window flag flips true",
    );

    // --- 5. Toggling again flips the flag back to the ~90-char default -------
    handle.toggle_full_width();
    wait_for_full_width_active(&handle, false, "after the second toggle_full_width()");
    wait_for_win_full_width(
        &handle,
        win,
        false,
        "the active window's per-window flag flips back to false",
    );

    // --- 6. Shutdown: clean teardown ----------------------------------------
    handle.shutdown();
    drop(tmp);
}

#[test]
fn full_width_flag_flows_to_the_preview_source() {
    // Loud SKIP (no-op pass) when no pinned nvim is available, like the siblings.
    let Some(nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };
    std::env::set_var("WOLF_NVIM_BIN", &nvim_bin);

    let init_lua = common::init_lua_path();

    // A fresh temp cwd holding a markdown file, kept alive until after `shutdown()`.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(
        tmp.path().join("alpha.md"),
        "# Alpha Heading\n\nSome paragraph text.\n",
    )
    .expect("failed to write alpha.md");

    let handle = wolf_ffi_start(
        init_lua.to_string_lossy().into_owned(),
        tmp.path().to_string_lossy().into_owned(),
        common::DEFAULT_COLS,
        common::DEFAULT_ROWS,
    )
    .expect("wolf_ffi_start should return a handle (is WOLF_NVIM_BIN a valid nvim?)");

    // --- 1. Attach; open alpha.md; split via :vsplit; preview it in place -----
    wait_for_attach(&handle);
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "after :e alpha.md");
    // Barrier on alpha.md being current: the startup `Untitled.md` is already markdown, so the
    // markdown gate returns at once and the sync `open_preview` would race the buffered `:e`.
    wait_for_current_file(&handle, "alpha.md");

    // open_preview() binds the scratch into the active pane, so `:vsplit` first keeps a second pane
    // editing alpha.md for the toggle below.
    send_ex_command(&handle, ":vsplit");
    wait_for_window_count(&handle, TWO_PANES, "after the typed :vsplit");
    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {preview_bufnr}"
    );

    // --- 2. previews() surfaces one row for alpha.md, defaulting to NOT full width
    let previews = wait_for_previews(&handle, "one alpha.md preview", |p| {
        p.iter().any(|row| row.source_name() == "alpha.md")
    });
    let alpha_row = previews
        .iter()
        .find(|row| row.source_name() == "alpha.md")
        .expect("a preview row for alpha.md must exist");
    assert!(
        !alpha_row.source_full_width(),
        "a fresh markdown source defaults to the ~90-char width, so the preview row's \
         source_full_width() must start false"
    );

    // --- 3. Toggle the source full width; the re-emitted `wolf_preview` row's flag follows.
    // Wait for the gate to go false first, or `focus_markdown_source` reads a stale true.
    wait_for_markdown_active(
        &handle,
        false,
        "the in-place bind leaves the (non-markdown) preview scratch pane current",
    );
    focus_markdown_source(&handle);
    handle.toggle_full_width();
    wait_for_previews(
        &handle,
        "the preview row's source_full_width() flips true after toggling the source",
        |p| {
            p.iter()
                .any(|row| row.source_name() == "alpha.md" && row.source_full_width())
        },
    );

    // --- 4. Shutdown: clean teardown ----------------------------------------
    handle.shutdown();
    drop(tmp);
}
