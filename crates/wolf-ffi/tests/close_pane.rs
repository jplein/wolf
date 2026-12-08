//! Integration test for `WolfCoreHandle::close_pane()`: the FFI method
//! backing the macOS "Close Pane" command, which runs `init.lua`'s `wolf_close_pane`
//! to drop the CURRENT split (NOT the buffer — that is `:bdelete`, exercised
//! elsewhere).
//!
//! This drives the RUST half against a REAL, hermetic Neovim — NO mocks, per the
//! project testing policy. It is the sibling of `panes.rs` (same staging,
//! reusing `tests/common/mod.rs`, and the same
//! `windows()` live-grid polling pattern). The method is backed by
//! `wolf_core::InputEvent::ClosePane` -> `wolf_close_pane()` over `nvim_exec_lua`,
//! and the `//crates/wolf-ffi:close_pane` `rust_test` target runs this file under
//! Bazel.
//!
//! ## Why the FFI method, NOT typed `:close`
//!
//! A typed `:close<CR>` reaches `wolf_do_close` through the captive `init.lua`'s
//! command-line routing, while the method reaches `wolf_close_pane`, so typing
//! it would test another helper and prove nothing about the method. This test
//! drives `handle.close_pane()` DIRECTLY (only the setup `:vsplit` is typed — that
//! path emits a layout intent and is deterministic headless, exactly as in
//! `panes.rs`).
//!
//! ## What this asserts
//!
//! From a single editor window, a typed `:vsplit` yields two live editor window
//! grids; calling `handle.close_pane()` drops one, returning to exactly one live
//! editor window grid. (The `:close` split-drop coverage that also inspects the
//! layout intent lives in `panes.rs`; this file proves the FFI method itself
//! closes a split over RPC.)

mod common;

use common::{send_ex_command, start_attached, wait_for_window_count};

// -- Window grids -------------------------------------------------------------
/// Expected live editor window grids at startup and after `close_pane()`.
const ONE_WINDOW: usize = 1;
/// Expected live editor window grids after a `:vsplit`.
const TWO_WINDOWS: usize = 2;

#[test]
fn close_pane_drops_one_split() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // A fresh temp cwd (it is nvim's working dir + search root, so it must outlive the session), kept
    // alive until after `shutdown()`, then dropped explicitly at the end.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");

    // --- 1. Start and attach -----------------------------------------------
    let handle = start_attached(tmp.path());

    // --- 2. Baseline: exactly one live editor window grid --------------------
    wait_for_window_count(&handle, ONE_WINDOW, "at startup");

    // --- 3. Type `:vsplit<CR>`; poll windows() until TWO live grids ---------
    send_ex_command(&handle, ":vsplit");
    wait_for_window_count(&handle, TWO_WINDOWS, "after :vsplit");

    // --- 4. close_pane() -> wolf_close_pane() over RPC; poll back to one live grid.
    // Call the method, not a typed `:close<CR>`, which init.lua routes to wolf_do_close instead.
    handle.close_pane();
    wait_for_window_count(&handle, ONE_WINDOW, "after close_pane()");

    // --- 5. Shutdown: clean teardown ----------------------------------------
    handle.shutdown();
    drop(tmp);
}
