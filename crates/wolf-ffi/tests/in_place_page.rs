//! Integration test of the page of an edit pane that edits in place across the bridge,
//! `WolfCoreHandle::in_place`, against a real, hermetic Neovim: with the edit-in-place setting
//! on, the window of a Markdown file carries a row naming its buffer, path, base and width flag,
//! joined to the body core pushed, and no preview; the row's cursor follows the window's; the
//! toggle takes the row away and brings it back; and once the core is shut down there is none.
//!
//! The case writes the setting into the binary's hermetic `wolf.sqlite` before its core starts,
//! so it is the binary's only `#[test]`.

mod common;

use std::path::Path;

use common::{
    bufnr_for_suffix, canonicalize, poll, poll_last, poll_until, ranked_snapshot, send_ex_command,
    start_attached, wait_for_current_file,
};
use wolf_core::SettingsStore;
use wolf_ffi::{FfiInPlace, FfiPreview, WolfCoreHandle};

/// The Markdown file the case opens.
const DOC: &str = "doc.md";

/// [`DOC`]'s text. Its third line starts with a non-blank character.
const DOC_TEXT: &str = "# Bridge Heading\n\nalpha\nbravo\ncharlie\n";

/// The text of [`DOC_TEXT`]'s heading, which a body rendered from it holds.
const HEADING: &str = "Bridge Heading";

/// The `in_place()` row of window `win`, after a `sync_panes`, which advances the in-process
/// pane model that tells Neovim which windows edit in place.
fn row_of(handle: &WolfCoreHandle, win: i64) -> Option<FfiInPlace> {
    handle.sync_panes();
    handle.in_place().into_iter().find(|row| row.win() == win)
}

/// IF1: a window of an edit pane that edits in place crosses the bridge as an `in_place()` row
/// with its buffer, path, base, width flag and own cursor, beside a pushed body, and no row is
/// left once the pane is plain or the core is gone.
#[test]
fn an_in_place_window_crosses_the_bridge() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let state_dir = wolf_core::state_dir().expect("state_dir() resolves once the funnel set it");
    SettingsStore::open(&state_dir).set_edit_in_place(true);

    let cwd = tempfile::tempdir().expect("failed to create temp cwd directory");
    let doc_path = cwd.path().join(DOC);
    std::fs::write(&doc_path, DOC_TEXT).expect("failed to write doc.md");
    let handle = start_attached(cwd.path());
    send_ex_command(&handle, &format!(":e {DOC}"));
    wait_for_current_file(&handle, DOC);

    // The startup buffer, `Untitled.md`, is Markdown too, so the row is awaited on doc.md's path.
    let canonical_doc = canonicalize(&doc_path.to_string_lossy());
    let row = poll_until(
        &format!(
            "an in_place() row for the active window on the canonical {canonical_doc:?} with a \
             pushed body (body_version above 0)"
        ),
        || row_of(&handle, handle.active_win()),
        |row| {
            row.as_ref().is_some_and(|row| {
                canonical_doc.as_path() == Path::new(&row.source_path()) && row.body_version() > 0
            })
        },
    )
    .expect("poll_until returned only once the row was present");
    let win = row.win();
    let source_path = row.source_path();
    let bufnr = bufnr_for_suffix(&ranked_snapshot(&handle), DOC);
    assert_eq!(
        Some(row.source_bufnr()),
        bufnr,
        "the row's source_bufnr() must be the number of the buffer its window shows; left is the \
         row's, right the buffer picker's for {DOC}"
    );
    assert_eq!(
        row.base_uri(),
        wolf_core::preview::link::base_uri_for(&source_path).unwrap_or_default(),
        "the row's base_uri() must be core's base for the row's own source path {source_path:?}"
    );
    assert!(
        !row.source_full_width(),
        "a buffer never toggled to full width must cross as source_full_width() false; it was \
         true"
    );
    let previews: Vec<i64> = handle.previews().iter().map(FfiPreview::win).collect();
    assert!(
        previews.is_empty(),
        "an edit-in-place window is no preview, and no other pane previews, so previews() must \
         be empty; it holds the windows {previews:?}, the in-place window being {win}"
    );
    let body = handle.preview_body(row.source_bufnr());
    assert!(
        body.contains(HEADING),
        "preview_body() of the row's buffer must hold the heading {HEADING:?} once the row's \
         body_version() is {}; it reads {body:?}",
        row.body_version()
    );

    send_ex_command(&handle, ":call cursor(3, 1)");
    let cursor = poll_last(
        || row_of(&handle, win).map(|row| (row.cursor_line(), row.cursor_col())),
        |cursor| *cursor == Some((3, 0)),
    );
    assert_eq!(
        cursor,
        Some((3, 0)),
        "after `:call cursor(3, 1)` window {win}'s row must carry its cursor as (line 3, \
         character column 0); left is the row's (cursor_line(), cursor_col()), None for no row, \
         (0, 0) for a cursor never reported"
    );

    handle.toggle_edit_in_place();
    let left = poll_last(|| row_of(&handle, win).is_some(), |&present| !present);
    assert!(
        !left,
        "toggle_edit_in_place() over the in-place pane turns it plain, so window {win} must \
         leave in_place(); its row stayed"
    );
    handle.toggle_edit_in_place();
    poll(
        &format!("window {win}'s row to return once the pane edits in place again"),
        || row_of(&handle, win).is_some(),
    );

    handle.shutdown();
    let rows = handle.in_place().len();
    assert_eq!(
        rows, 0,
        "after shutdown in_place() must be empty, though the pane edited in place when the core \
         went; left is how many rows it held"
    );
    drop(cwd);
}
