//! Integration test for the vendored **orlando** Neovim plugin load branch.
//!
//! This drives a REAL, hermetic Neovim — NO mocks, per the project testing policy
//! — and proves that the captive `runtime/nvim/init.lua` actually finds, adds to
//! `runtimepath`, and sources a sibling `orlando/` plugin tree (the macOS bundle
//! layout `Contents/Resources/{init.lua,orlando/}`). It is the ONLY automated
//! proof of the "orlando present" load branch (the absent-path no-op is covered by
//! `bridge_smoke`).
//!
//! ## How this proves the load (no exec_lua seam on the FFI surface)
//!
//! The `wolf-ffi` bridge exposes no Lua-eval accessor (only `send_key` etc.), so —
//! staying within the existing surface and the real-nvim policy — we make nvim
//! WRITE a sentinel file via a typed `:lua vim.fn.writefile(...)` Ex command and
//! read it back in Rust. The sentinel records two facts the plugin's load
//! guarantees: `vim.g.loaded_orlando` is truthy (set by `plugin/orlando.lua`) and
//! `require("orlando")` succeeds (the `lua/orlando/init.lua` module is on rtp).
//!
//! ## Why the sibling staging
//!
//! `init.lua` self-locates the plugin relative to ITS OWN directory
//! (`debug.getinfo(1,"S").source`), so a bare pointer at the staged tree would not
//! exercise the real code path. We therefore reconstruct the bundle layout in a
//! temp dir T: copy the staged `init.lua` to `T/init.lua` and recursively copy the
//! staged `<orlando_tree>/orlando` to `T/orlando`, then launch nvim with
//! `init_lua = T/init.lua`.
//!
//! ## When this test SKIPs, and what a SKIP means
//!
//! Like its siblings this test fails without a pinned nvim (`nvim_bin_or_skip`); it
//! ALSO needs the vendored orlando tree (`orlando_dir_or_none`), and skips without
//! it. That tree is staged on BOTH supported paths, so this test ASSERTS on macOS
//! and on Linux alike:
//!
//!   * Bazel stages `//bazel/orlando:orlando_tree` into the runfiles and wires
//!     `WOLF_TEST_ORLANDO_DIR` from the `rust_test` target's `env`.
//!   * `flake.nix`'s `linuxShell.shellHook` exports the same variable from the
//!     `wolfOrlando` derivation, which builds the commit
//!     `bazel/orlando/extensions.bzl` pins — `crates/wolf-gnome/tests/vendored_pins.rs`
//!     is what keeps those two pins equal.
//!
//! The SKIP branch is therefore what a run OUTSIDE both environments takes — a
//! bare `cargo test` on a host with no devShell — and it is correct behaviour
//! there. Inside either environment a SKIP is a LOST EXPORT, not the expected
//! state: it silently turns this file into a no-op pass and leaves the orlando load
//! branch unproven. `the_shellhook_still_stages_the_vendored_lua_trees_for_the_ffi_tests`
//! in `crates/wolf-gnome/tests/flake_exports.rs` fails if either vendored-tree
//! export is deleted from the `shellHook`.

mod common;

use common::{send_ex_command, start_core, wait_for_attach, wait_for_sentinel};

/// The two sentinel lines the `:lua` command writes: `[loaded_orlando, require]`.
const EXPECTED_SENTINEL_LINES: usize = 2;
/// The marker the `:lua` command writes for a satisfied condition.
const MARK_OK: &str = "OK";

#[test]
fn orlando_loads_from_sibling_dir() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // Skip without the orlando tree. Bazel stages it and the devShell exports it from
    // `wolfOrlando`, so inside either, reaching this skip means the export was lost.
    let Some(orlando_tree) = common::orlando_dir_or_none() else {
        eprintln!(
            "\nSKIP: wolf-ffi orlando_load — WOLF_TEST_ORLANDO_DIR is unset or names no \
             readable tree, so this run is outside BOTH stagers: Bazel's runfiles and the \
             Nix devShell's shellHook export. Outside them that is expected; INSIDE either \
             it is a bug, and the orlando load branch just went unproven. No-op pass.\n"
        );
        return;
    };

    // The staged TreeArtifact's inner content is `orlando/`; be defensive in case
    // the resolved dir IS already that inner dir.
    let orlando_src = {
        let inner = orlando_tree.join("orlando");
        if inner.is_dir() {
            inner
        } else {
            orlando_tree.clone()
        }
    };

    // Stage the bundle layout in a temp dir T (nvim's working dir + search root,
    // which must outlive the session; kept alive until after `shutdown()`).
    let tmp = tempfile::tempdir().expect("failed to create temp staging dir");
    let root = tmp.path();

    // init.lua next to a sibling orlando/ — the exact Contents/Resources/ layout.
    let staged_init = common::init_lua_path();
    let init_dst = root.join("init.lua");
    std::fs::copy(&staged_init, &init_dst).expect("failed to copy staged init.lua into temp dir");

    let orlando_dst = root.join("orlando");
    common::copy_dir_recursive(&orlando_src, &orlando_dst)
        .expect("failed to recursively copy the orlando tree into the temp dir");

    // Sanity: the sibling plugin file init.lua sources must be present after copy.
    let plugin_file = orlando_dst.join("plugin").join("orlando.lua");
    assert!(
        plugin_file.is_file(),
        "staged sibling plugin file should exist at {plugin_file:?} before launch"
    );

    let handle = start_core(&init_dst, root);

    // --- Attach ------------------------------------------------------------
    wait_for_attach(&handle);

    // --- Sentinel: a typed `:lua` (no Lua-eval accessor) writes `loaded_orlando` and whether
    // `require("orlando")` works. The tempdir path has no spaces or quotes, so it is typed verbatim.
    let sentinel = root.join("orlando_proof.txt");
    let sentinel_str = sentinel.to_string_lossy().into_owned();
    let lua_cmd = format!(
        ":lua vim.fn.writefile({{(vim.g.loaded_orlando and \"OK\" or \"NO\"), \
         (pcall(require, \"orlando\") and \"OK\" or \"NO\")}}, \"{sentinel_str}\")"
    );
    send_ex_command(&handle, &lua_cmd);

    // --- Poll for the sentinel file, then assert both markers ---------------
    let contents = wait_for_sentinel(&sentinel, EXPECTED_SENTINEL_LINES);

    let mut lines = contents.lines();
    let loaded = lines.next().unwrap_or("");
    let required = lines.next().unwrap_or("");
    assert_eq!(
        loaded, MARK_OK,
        "vim.g.loaded_orlando should be truthy after init.lua sources the sibling \
         plugin (sentinel line 1 = {loaded:?})"
    );
    assert_eq!(
        required, MARK_OK,
        "require(\"orlando\") should succeed after init.lua prepends the sibling \
         orlando dir to runtimepath (sentinel line 2 = {required:?})"
    );

    // --- Shutdown: clean teardown -------------------------------------------
    handle.shutdown();
    drop(tmp);
}
