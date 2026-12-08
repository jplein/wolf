//! Real-nvim integration test for the COMPOSED-CHARACTER delivery path (the macOS
//! option-as-option feature): a single Unicode scalar such as "ü" (U+00FC),
//! delivered as ONE modifier-free `FfiKeyEvent { kind: char, ch, all mods false }`,
//! must land verbatim in the Neovim buffer in insert mode.
//!
//! This is the Rust-side proof for the Swift `KeyComposer` → `charEvents` →
//! `send_key` path: the AppKit/Carbon composition glue is not headlessly testable,
//! but the composed SCALAR crossing the FFI bridge and reaching nvim IS. It does NOT
//! involve Swift, AppKit, or any window — it builds `FfiKeyEvent`s and
//! calls `wolf_ffi_start` / `read_frame` / `send_key` directly, exactly like
//! `bridge_smoke`.

mod common;

use common::{char_key, init_lua_path, start_core, wait_for_frame_text};

/// The composed "ü" scalar (U+00FC, LATIN SMALL LETTER U WITH DIAERESIS) — the
/// canonical Option-u-then-u dead-key result the feature must deliver.
const U_UMLAUT: char = '\u{fc}';

/// A composed "é" scalar (U+00E9), used by the two-scalar sequence case.
const E_ACUTE: char = '\u{e9}';

#[test]
fn composed_scalar_lands_in_buffer() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let cwd = common::fresh_cwd();
    let handle = start_core(&init_lua_path(), &cwd);

    // --- Single composed scalar: in insert mode, ü as one modifier-free Char event, exactly what
    // `KeyComposition.charEvents("ü")` yields, must land verbatim.
    handle.send_key(char_key('i'));
    handle.send_key(char_key(U_UMLAUT));
    wait_for_frame_text(&handle, "ü");

    // --- Two-scalar sequence: one modifier-free event per scalar, which wolf-core fuses into one
    // nvim_input; both glyphs must land, in order.
    handle.send_key(char_key(E_ACUTE));
    handle.send_key(char_key(U_UMLAUT));
    // After the first "ü", appending "é" then "ü" yields the run "üéü".
    wait_for_frame_text(&handle, "üéü");

    // --- Shutdown: clean teardown -------------------------------------------
    handle.shutdown();
}
