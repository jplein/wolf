//! Real-Neovim tests that a blocking query reaches Neovim only behind the input sent before it.
//!
//! Drives a real, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`).
//! Every case sends one input through `send_input` and calls its query at once, with no poll or
//! sleep between, then asserts the query saw the state that input made.
//!
//! ## Premises
//!
//! - The input pump holds input for `INPUT_COALESCE_DELAY` before it sends it, while a query
//!   sent straight from `WolfCore` reaches Neovim at once. So a query not ordered behind the
//!   input overtakes it, and each case fails.
//! - Neovim runs typeahead before queued requests, so a key the pump sent through `nvim_input`
//!   lands before a request sent after it. Measured against the pinned 0.12.6 by
//!   `prompt_input.rs`'s module doc.
//! - Back may leave a modified buffer, since Neovim's `hidden` is on by default and `init.lua`
//!   does not turn it off. [`a_key_then_back_edits_the_buffer_it_was_typed_in`] measures it: its
//!   `history_back` assertion fails if Back refuses to leave the edit.

mod common;

use std::path::Path;

use common::{ch, ex_command, poll_until, probe_values, start_core_with_temp_md, FlushWaiter};
use wolf_core::{UnsavedAnswer, WolfCore};

/// The fixture [`a_selection_key_then_copy_yanks_what_the_key_selected`] selects in: its first
/// WORD is the whole selection `v` then `e` make from column 0.
const COPY_FIXTURE: &str = "WOLFCOPY selection target\n";

/// What `ve` from column 0 of [`COPY_FIXTURE`] selects. `v` alone selects its first letter.
const COPY_WORD: &str = "WOLFCOPY";

/// A Markdown fixture, so `open_preview` has a source to preview.
const PREVIEW_FIXTURE: &str = "# Query Order\n\npreview body\n";

/// An unmodified fixture whose first line `x` edits.
const UNSAVED_FIXTURE: &str = "clean line\n";

/// The fixture [`a_key_then_back_edits_the_buffer_it_was_typed_in`] types `x` in.
const BACK_FIXTURE: &str = "WOLFBACK line\n";

/// [`BACK_FIXTURE`]'s first line after `x` deletes its first character.
const BACK_EDITED: &str = "OLFBACK line";

/// The name of the buffer Neovim starts with, which every pane's history begins at.
const STARTUP_BUFFER: &str = "Untitled.md";

/// The active window, once it is a window other than `skip`.
fn active_win_other_than(core: &WolfCore, waiter: &FlushWaiter, skip: i64) -> i64 {
    poll_until(
        waiter,
        &format!("the active window to be a window other than {skip}"),
        || core.read_snapshot().active_win,
        |win| win.is_some_and(|w| w != skip),
    )
    .expect("poll_until returned only once active_win was set")
}

/// The file name of `path`, a pattern `getbufline` matches the fixture's buffer by.
fn file_name(path: &Path) -> String {
    path.file_name()
        .expect("a temp fixture has a file name")
        .to_string_lossy()
        .into_owned()
}

/// `e`, sent at once before Copy, extends the selection before the yank.
#[test]
fn a_selection_key_then_copy_yanks_what_the_key_selected() {
    let (core, waiter, _file) = start_core_with_temp_md(COPY_FIXTURE);

    core.send_input(ch('g'));
    core.send_input(ch('g'));
    core.send_input(ch('0'));
    core.send_input(ch('v'));
    poll_until(
        &waiter,
        "is_visual_mode() true after gg0v; never means the keys were not applied",
        || core.read_snapshot().is_visual_mode(),
        |&ok| ok,
    );

    core.send_input(ch('e'));
    let selection = core.copy_visual_selection();
    assert_eq!(
        selection.as_deref(),
        Some(COPY_WORD),
        "copy_visual_selection() right after `e` must yank the selection `e` made. Some(\"W\") \
         means the yank overtook `e`, still in the input pump; None means the yank ran outside \
         visual mode; any other text means the keys selected something else"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A focus move, sent at once before Preview, chooses the window the preview opens in.
#[test]
fn a_focus_move_then_preview_opens_in_the_window_focused() {
    let (core, waiter, _file) = start_core_with_temp_md(PREVIEW_FIXTURE);
    let win_a = common::active_window(&core, &waiter);

    ex_command(&core, "vsplit");
    let win_new = active_win_other_than(&core, &waiter, win_a);

    core.focus_win(win_a);
    let bufnr = core.open_preview();
    assert!(
        bufnr > 0,
        "open_preview() right after focus_win({win_a}) must return the preview's buffer number; \
         {bufnr} means the preview failed, as on a window that does not show the Markdown source"
    );

    let previews = poll_until(
        &waiter,
        "Snapshot::previews to name a preview window after open_preview()",
        || {
            let mut wins: Vec<i64> = core.read_snapshot().previews.keys().copied().collect();
            wins.sort_unstable();
            wins
        },
        |wins| !wins.is_empty(),
    );
    assert!(
        previews.contains(&win_a) && !previews.contains(&win_new),
        "the preview must open in {win_a}, the window focused right before it, not in {win_new}, \
         the split's window; got previews in {previews:?}. {win_new} alone means the preview \
         overtook the focus move, still in the input pump"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// An edit, sent at once before the unsaved check, makes the check answer `Unsaved`.
#[test]
fn an_edit_then_request_unsaved_counts_the_edit() {
    let (core, _waiter, _file) = start_core_with_temp_md(UNSAVED_FIXTURE);
    assert_eq!(
        core.request_unsaved(),
        UnsavedAnswer::Clean,
        "premise: request_unsaved() on the freshly opened fixture must answer Clean, or the edit \
         below cannot be what makes it Unsaved"
    );

    core.send_input(ch('x'));
    let answer = core.request_unsaved();
    assert_eq!(
        answer,
        UnsavedAnswer::Unsaved,
        "request_unsaved() right after `x` must count the edit. Clean means the check overtook \
         `x`, still in the input pump, so Quit would discard the edit; NoAnswer or Waiting means \
         the check was not answered at all"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A key sent at once before Back edits the buffer it was typed in, not the one Back opens.
#[test]
fn a_key_then_back_edits_the_buffer_it_was_typed_in() {
    let (core, waiter, file) = start_core_with_temp_md(BACK_FIXTURE);
    let win = common::active_window(&core, &waiter);
    poll_until(
        &waiter,
        &format!(
            "history_can_back({win}) to be true, with {STARTUP_BUFFER} behind the fixture; never \
             means the open recorded no history entry"
        ),
        || core.history_can_back(win),
        |&can| can,
    );

    core.send_input(ch('x'));
    assert!(
        core.history_back(win),
        "history_back({win}) right after `x` must move the pane; false means Back failed, as when \
         Neovim refuses to leave the modified fixture"
    );

    let probe_dir = tempfile::tempdir().expect("failed to create the probe's temp dir");
    let probe = probe_dir.path().join("probe.out");
    let fixture = file_name(file.path());
    let values = probe_values(
        &core,
        &["expand('%:t')", &format!("getbufline('{fixture}', 1)[0]")],
        &probe,
    );
    assert_eq!(
        values[0], STARTUP_BUFFER,
        "Back must leave the pane on {STARTUP_BUFFER}, the entry behind the fixture; got \
         {values:?}"
    );
    assert_eq!(
        values[1],
        BACK_EDITED,
        "`x`, sent before Back, must edit the fixture it was typed in. {:?} unchanged means Back \
         overtook `x`, still in the input pump, and `x` hit {STARTUP_BUFFER}; got {values:?}",
        BACK_FIXTURE.trim_end()
    );

    core.shutdown().expect("shutdown should be Ok");
}
