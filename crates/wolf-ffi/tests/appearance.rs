//! Integration test for the `WolfCoreHandle::set_background(dark)` bridge method:
//! the macOS front-end resolves a dark/light appearance and fans it out to each
//! project's core over the FFI bridge, which must flip the captive Neovim's global
//! `&background`.
//!
//! This drives the RUST half of the swift-bridge appearance machinery against a
//! REAL, hermetic Neovim — NO mocks, per the project testing policy. It is the
//! sibling of `theme.rs` (same staging / SKIP-when-unset machinery, reusing
//! `tests/common/mod.rs`, and the same `send_key` Ex-command + `cursor_fill`
//! observation).
//!
//! ## Observing `&background` over the bridge
//!
//! The bridge exposes no direct `&background` accessor, so — exactly like the
//! wolf-core `appearance.rs` test — we observe it INDIRECTLY but deterministically:
//! define `WolfCursor guibg` to a marker color CHOSEN BY the live `&background`
//! (an `:execute` branching on `&background ==# 'light'`), fire `:doautocmd
//! ColorScheme` so the theme tracker re-reads it, then read the resolved
//! `FfiFrame::cursor_fill()` (which carries the `WolfCursor guibg`). The observed
//! marker is a direct function of `&background`, so it proves the flip.
//!
//! `set_background` is backed by `wolf_core::InputEvent::SetBackground`; the
//! `//crates/wolf-ffi:appearance` `rust_test` target runs this file under Bazel.
//!
//! ## SKIP-when-unset policy
//!
//! Like its siblings, this test needs a pinned nvim located via `WOLF_NVIM_BIN`
//! (or the Bazel-staged tree). It **loudly SKIPS** (no-op pass) when none is
//! available, via `common::nvim_bin_or_skip`. The plain repo `init.lua` is used
//! (no lighthouse sibling), so its lighthouse branch — the only place it sets
//! `vim.o.background` — never runs, and the initial observed state is Neovim's own
//! default, `dark`.

mod common;

use std::thread::sleep;
use std::time::{Duration, Instant};

use common::{send_ex_command, wait_for_attach};
use wolf_ffi::{wolf_ffi_start, WolfCoreHandle};

/// Generous overall timeout for nvim `--embed` startup plus each background flip
/// to settle. Mirrors the sibling tests' `FLUSH_TIMEOUT`.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// Poll cadence while waiting for attach / a background flip to surface. Mirrors
/// the sibling tests' `POLL_INTERVAL`.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

// -- WolfCursor guibg markers (0x00RRGGBB packing, like default_fg/bg) ----------
/// `WolfCursor guibg` marker written when the live `&background` is `light`.
const LIGHT_MARKER_BG: u32 = 0x0011_FF11;
/// `WolfCursor guibg` marker written when the live `&background` is `dark`.
const DARK_MARKER_BG: u32 = 0x00FF_1111;

/// Sets `WolfCursor guibg` to the marker color dictated by the LIVE `&background`
/// (light -> [`LIGHT_MARKER_BG`], else [`DARK_MARKER_BG`]), fires `ColorScheme` so
/// the theme tracker re-reads it, then polls `cursor_fill()` until it carries the
/// marker for the expected `&background`. `want_light == true` asserts `&background`
/// is `light`; `false` asserts `dark`.
fn assert_background_is(handle: &WolfCoreHandle, want_light: bool) {
    // `:execute` evaluates the ternary against the live `&background`: the marker read back is a
    // direct function of the option.
    send_ex_command(
        handle,
        ":execute 'hi WolfCursor guibg=' .. (&background ==# 'light' ? '#11ff11' : '#ff1111')",
    );
    // A plain `:hi`/`:execute hi` does not fire ColorScheme, so fire it explicitly
    // to make the tracker re-emit the theme (see module docs / `theme.rs`).
    send_ex_command(handle, ":doautocmd ColorScheme");

    let (want, label) = if want_light {
        (LIGHT_MARKER_BG, "light")
    } else {
        (DARK_MARKER_BG, "dark")
    };

    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut fill = handle.read_frame().cursor_fill();
    while Instant::now() < deadline {
        fill = handle.read_frame().cursor_fill();
        if fill.set && fill.rgb == want {
            break;
        }
        sleep(POLL_INTERVAL);
    }
    assert!(
        fill.set && fill.rgb == want,
        "expected &background to be {label} (cursor_fill marker {want:#08x}); \
         got set={}, rgb={:#08x}",
        fill.set,
        fill.rgb
    );
}

#[test]
fn set_background_over_the_bridge() {
    // Loud SKIP (no-op pass) when no pinned nvim is available, exactly like the
    // sibling tests. Otherwise export the resolved binary so wolf-core launches it.
    let Some(nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };
    std::env::set_var("WOLF_NVIM_BIN", &nvim_bin);

    let init_lua = common::init_lua_path();

    // A fresh temp cwd (it is nvim's working dir + search root, so it must outlive the session),
    // kept alive until after `shutdown()`, then dropped explicitly at the end.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");

    // Argument order mirrors the sibling tests exactly: (init_lua, cwd, cols, rows).
    let handle = wolf_ffi_start(
        init_lua.to_string_lossy().into_owned(),
        tmp.path().to_string_lossy().into_owned(),
        common::DEFAULT_COLS,
        common::DEFAULT_ROWS,
    )
    .expect("wolf_ffi_start should return a handle (is WOLF_NVIM_BIN a valid nvim?)");

    wait_for_attach(&handle);

    // Baseline: the captive nvim launches with `&background == "dark"`.
    assert_background_is(&handle, false);

    // set_background(false) -> `:set background=light`.
    handle.set_background(false);
    assert_background_is(&handle, true);

    // set_background(true) -> `:set background=dark`. Also proves the fire-and-forget
    // bridge method leaves the core live (the frame + theme keep updating).
    handle.set_background(true);
    assert_background_is(&handle, false);

    handle.shutdown();
    drop(tmp);
}
