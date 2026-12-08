//! Integration test for the COPY / PASTE / visual-mode FFI surface:
//! `WolfCoreHandle::is_visual_mode()`, `copy_selection()`, and `paste(text)`.
//!
//! This drives the RUST half of the swift-bridge command machinery against a REAL,
//! hermetic Neovim — NO mocks, per the project testing policy. It is the sibling of
//! `close_pane.rs` (same staging, reusing
//! `tests/common/mod.rs`, and the same `read_frame` live-grid polling pattern).
//!
//! The bridge methods are backed by `WolfCore::copy_visual_selection` / `paste` /
//! `Snapshot::is_visual_mode`; the `//crates/wolf-ffi:copy_paste` target runs this
//! file under Bazel. Their signatures:
//!
//!   * `fn is_visual_mode(&self) -> bool;`
//!   * `fn copy_selection(&self) -> String;` (empty string when not visual / empty)
//!   * `fn paste(&self, text: String);`

mod common;

use common::{char_key, esc_key, frame_text, poll, start_attached, type_str};

/// The distinctive, space-free word typed then visually selected. `v e` from its
/// first char selects exactly this token, so `copy_selection()` must CONTAIN it.
const SELECT_WORD: &str = "WOLF";

/// A single distinctive glyph pasted into the buffer; it must surface in the grid.
const PASTE_GLYPH: char = 'Z';

#[test]
fn copy_selection_and_paste_round_trip() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // A fresh temp cwd (it is nvim's working dir + search root, so it must outlive the session), kept
    // alive until after `shutdown()`, then dropped explicitly at the end.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");

    // --- 1. Start and attach -----------------------------------------------
    let handle = start_attached(tmp.path());

    // Fresh, empty buffer: normal mode, so NOT visual.
    poll(
        "a freshly attached buffer starts in normal mode (is_visual_mode == false)",
        || !handle.is_visual_mode(),
    );

    // --- 2. Type a known word, escape, anchor at line start -----------------
    // `i` -> insert, type SELECT_WORD, `<Esc>` -> normal (cursor on last char).
    handle.send_key(char_key('i'));
    type_str(&handle, SELECT_WORD);
    handle.send_key(esc_key());
    // Wait until the typed word shows in the grid so the buffer is settled.
    poll(
        &format!("the typed word {SELECT_WORD:?} should appear in the grid after insert"),
        || frame_text(&handle.read_frame()).contains(SELECT_WORD),
    );

    // --- 3. `0`, `v`, `e`: an inclusive character-wise selection of exactly SELECT_WORD.
    handle.send_key(char_key('0'));
    handle.send_key(char_key('v'));
    handle.send_key(char_key('e'));

    poll(
        "after `v e` the handle should report visual mode (is_visual_mode == true)",
        || handle.is_visual_mode(),
    );

    // copy_selection() yanks the visual selection out of nvim and returns it.
    let selection = handle.copy_selection();
    assert!(
        selection.contains(SELECT_WORD),
        "copy_selection() should return the selected word {SELECT_WORD:?}; got {selection:?}"
    );

    // --- 4. Leave visual mode -> is_visual_mode() goes false ----------------
    handle.send_key(esc_key());
    poll(
        "after <Esc> the handle should report normal mode (is_visual_mode == false)",
        || !handle.is_visual_mode(),
    );

    // --- 5. paste() inserts the glyph; poll the grid until it appears -------
    // In normal mode, `paste` uses nvim_paste, which inserts at the cursor.
    handle.paste(PASTE_GLYPH.to_string());
    poll(
        &format!(
            "the pasted glyph {PASTE_GLYPH:?} should appear somewhere in the grid after paste"
        ),
        || frame_text(&handle.read_frame()).contains(PASTE_GLYPH),
    );

    // --- 6. Shutdown: clean teardown ----------------------------------------
    handle.shutdown();
    drop(tmp);
}
