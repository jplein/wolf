//! Integration test for the `wolf-ffi` EDIT bridge surface: the INVERSE of
//! Preview under the pane-mode model. It exercises the "is the active pane a
//! preview" gate (`is_preview_active()`) and the IN-PLACE `edit_source()`
//! mechanism, which replaces the active preview pane's scratch with its SOURCE
//! buffer in the SAME window — no new pane, no other-pane scan — mirroring
//! `tests/preview.rs`.
//!
//! This drives the RUST half against a REAL, hermetic Neovim — NO mocks, per the
//! project testing policy. It is modeled on `tests/preview.rs`, reusing
//! `tests/common/mod.rs` and the same loud SKIP-when-no-nvim guard.
//!
//! ## The surface under test
//!
//! On `WolfCoreHandle`:
//!   * `open_preview(&self) -> i64` — takes no `mode`; always acts in place
//!   * `edit_source(&self) -> i64` — takes no `mode`; always acts in place,
//!     returning the preview's SOURCE bufnr, or `0` off a preview pane / on error
//!
//! ## SKIP-when-unset policy
//!
//! Like its siblings, this test needs a pinned nvim (`WOLF_NVIM_BIN` or the
//! Bazel-staged tree). It **loudly SKIPS** (no-op pass) when none is available.

mod common;

use std::thread::sleep;
use std::time::{Duration, Instant};

use common::{
    live_window_count, seed_markdown_cwd, send_ex_command, start_attached, wait_for_active_win,
    wait_for_current_file, wait_for_markdown_active, wait_for_previews,
};
use wolf_ffi::FfiPreview;

/// Generous overall timeout for nvim `--embed` startup plus each async effect
/// (filetype detection, the in-place `nvim_win_set_buf`, the out-of-band
/// `wolf_preview` / `wolf_current_file` notifications) to settle. Mirrors
/// `preview.rs`'s `FLUSH_TIMEOUT`.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// Poll cadence while waiting for an effect to surface. Mirrors `preview.rs`.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The single-pane window count: the in-place preview/edit pair never creates or
/// removes a pane.
const ONE_PANE: usize = 1;

/// The two-pane window count reached after a typed `:vsplit`.
const TWO_PANES: usize = 2;

/// Blocks until `handle.is_preview_active()` equals `target`, then asserts it. The
/// EDIT analogue of [`wait_for_markdown_active`]: `is_preview_active()` reads the
/// snapshot's `current_is_preview`, re-asserted async via `wolf_current_file`, so a
/// synchronous read right after an in-place bind races that emit.
fn wait_for_preview_active(handle: &wolf_ffi::WolfCoreHandle, target: bool, desc: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut got = handle.is_preview_active();
    while Instant::now() < deadline {
        got = handle.is_preview_active();
        if got == target {
            return;
        }
        sleep(POLL_INTERVAL);
    }
    assert_eq!(
        got, target,
        "is_preview_active() should be {target} ({desc})"
    );
}

/// Blocks until exactly `n` live editor window grids exist, then asserts it.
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
fn edit_gates_on_preview_pane_and_neutralizes_on_shutdown() {
    // Loud SKIP (no-op pass) when no pinned nvim is available, like the siblings.
    let Some(nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };
    std::env::set_var("WOLF_NVIM_BIN", &nvim_bin);

    let tmp = seed_markdown_cwd();
    let handle = start_attached(&tmp);

    // --- 1. A plain markdown buffer is NOT a preview -------------------------
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "after :e alpha.md");
    // Barrier on alpha.md being current: the startup `Untitled.md` is already markdown, so the
    // markdown gate returns at once and the sync RPC would race the buffered `:e`.
    wait_for_current_file(&handle, "alpha.md");
    wait_for_preview_active(
        &handle,
        false,
        "a plain markdown editor pane is not a preview",
    );

    // --- 2. open_preview() binds the scratch into the active pane, so it is the preview with no
    // focus cycling.
    let active_win = handle.active_win();
    assert!(
        active_win > 0,
        "the editing pane must carry a real window handle (> 0), got {active_win}"
    );
    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {preview_bufnr}"
    );
    wait_for_window_count(&handle, ONE_PANE, "in-place preview creates no pane");
    wait_for_preview_active(
        &handle,
        true,
        "the in-place preview leaves the SAME (now preview) pane current",
    );
    let previews = wait_for_previews(&handle, "one alpha.md preview", |p| {
        p.iter().any(|row| row.source_name() == "alpha.md")
    });
    let alpha_source_bufnr = previews
        .iter()
        .find(|row| row.source_name() == "alpha.md")
        .expect("a preview row for alpha.md must exist")
        .source_bufnr();

    // --- 3. edit_source() restores the source in place; the async `wolf_current_file` report
    // flips is_preview_active() to false and is_markdown_active() to true.
    let returned = handle.edit_source();
    assert_eq!(
        returned, alpha_source_bufnr,
        "edit_source() on the active preview pane must return its SOURCE bufnr"
    );
    wait_for_preview_active(
        &handle,
        false,
        "replacing the active preview with its source flips is_preview_active back to false",
    );
    wait_for_markdown_active(
        &handle,
        true,
        "the pane shows the markdown source again, so is_markdown_active rises",
    );
    wait_for_previews(&handle, "previews() drops the edited pane's row", |p| {
        p.is_empty()
    });
    assert_eq!(
        handle.active_win(),
        active_win,
        "edit_source() must stay in the SAME window (in place, no focus move)",
    );
    assert_eq!(
        live_window_count(&handle),
        ONE_PANE,
        "edit_source() must NOT create a new pane (still one live window)",
    );

    // --- 4. Shutdown neutralizes both accessors ------------------------------
    handle.shutdown();
    assert!(
        !handle.is_preview_active(),
        "after shutdown is_preview_active() must be the neutral false"
    );
    assert_eq!(
        handle.edit_source(),
        0,
        "after shutdown edit_source() must be the neutral 0"
    );

    drop(tmp);
}

#[test]
fn edit_in_place_leaves_the_other_pane_alone() {
    // Two panes: the in-place edit never creates a pane, moves focus, or touches the alpha.md
    // editor beside it. Loud skip (no-op pass) without a pinned nvim.
    let Some(nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };
    std::env::set_var("WOLF_NVIM_BIN", &nvim_bin);

    let tmp = seed_markdown_cwd();
    let handle = start_attached(&tmp);

    // --- 1. alpha.md, then a typed :vsplit into TWO editor panes -------------
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "after :e alpha.md");
    // Barrier on alpha.md being current: the startup `Untitled.md` is already markdown, so the
    // markdown gate returns at once and the sync RPC would race the buffered `:e`.
    wait_for_current_file(&handle, "alpha.md");
    send_ex_command(&handle, ":vsplit");
    wait_for_window_count(&handle, TWO_PANES, "after the typed :vsplit");

    // --- 2. Preview alpha.md in place in the new split. Read the preview window from previews(),
    // not a pre-captured `active_win()`, which can lag the typed `:vsplit`.
    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {preview_bufnr}"
    );
    let previews = wait_for_previews(&handle, "one alpha.md preview", |p| {
        p.len() == 1 && p.iter().any(|row| row.source_name() == "alpha.md")
    });
    let preview_win = previews[0].win();
    assert!(
        preview_win > 0,
        "the preview row must carry a real window handle (> 0), got {preview_win}"
    );
    let alpha_source_bufnr = previews[0].source_bufnr();
    wait_for_preview_active(
        &handle,
        true,
        "the in-place preview leaves the preview pane current",
    );
    wait_for_active_win(
        &handle,
        preview_win,
        "the active window settles on the (in-place) preview pane",
    );

    // --- 3. edit_source(): the SAME pane flips back to the source ------------
    let returned = handle.edit_source();
    assert_eq!(
        returned, alpha_source_bufnr,
        "edit_source() must return the preview's SOURCE bufnr"
    );

    // The only preview was in `preview_win`; replacing it leaves previews() empty.
    wait_for_previews(
        &handle,
        "the replaced preview no longer lists a preview row",
        |p| p.is_empty(),
    );
    assert_eq!(
        handle.active_win(),
        preview_win,
        "edit_source() must stay in the SAME (now source) window",
    );
    assert_eq!(
        live_window_count(&handle),
        TWO_PANES,
        "edit_source() must NOT create or close a pane (still two live windows)",
    );
    wait_for_preview_active(
        &handle,
        false,
        "the pane shows the source again, so is_preview_active falls",
    );
    wait_for_markdown_active(
        &handle,
        true,
        "the pane shows the markdown source again, so is_markdown_active rises",
    );

    handle.shutdown();
    drop(tmp);
}

#[test]
fn edit_source_is_a_noop_off_a_preview_pane() {
    // Loud SKIP (no-op pass) when no pinned nvim is available, like the siblings.
    let Some(nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };
    std::env::set_var("WOLF_NVIM_BIN", &nvim_bin);

    let tmp = seed_markdown_cwd();
    let handle = start_attached(&tmp);

    // --- 1. A plain markdown editor pane (NOT a preview) --------------------
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "after :e alpha.md");
    // Barrier on alpha.md being current: the startup `Untitled.md` is already markdown, so the
    // markdown gate returns at once and the sync RPC would race the buffered `:e`.
    wait_for_current_file(&handle, "alpha.md");
    wait_for_preview_active(
        &handle,
        false,
        "a plain markdown editor pane is not a preview",
    );

    let windows_before = live_window_count(&handle);
    assert!(
        handle.previews().is_empty(),
        "no preview windows should exist before the negative edit_source: {:?}",
        handle
            .previews()
            .iter()
            .map(FfiPreview::win)
            .collect::<Vec<_>>(),
    );

    // --- 2. edit_source off a preview pane returns 0 and changes nothing -----
    let returned = handle.edit_source();
    assert_eq!(
        returned, 0,
        "edit_source() off a NON-preview pane must return the neutral 0"
    );
    assert_eq!(
        live_window_count(&handle),
        windows_before,
        "a rejected edit_source must not change the window layout",
    );
    assert!(
        handle.previews().is_empty(),
        "a rejected edit_source must leave previews() empty: {:?}",
        handle
            .previews()
            .iter()
            .map(FfiPreview::win)
            .collect::<Vec<_>>(),
    );

    handle.shutdown();
    drop(tmp);
}
