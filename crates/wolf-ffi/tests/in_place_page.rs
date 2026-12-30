//! Integration test of the page of an edit pane that edits in place across the bridge,
//! `WolfCoreHandle::in_place`, against a real, hermetic Neovim: with the first pane turned in
//! place by Edit in Place, the window of a Markdown file carries a row naming its buffer, path,
//! base and width flag, joined to the body core pushed, and no preview; the row's cursor follows
//! the window's; Edit takes the row away and Edit in Place brings it back; and once the core is
//! shut down there is none.

mod common;

use std::path::Path;

use common::{
    bufnr_for_suffix, canonicalize, in_place_row, poll, poll_last, poll_until, ranked_snapshot,
    send_ex_command, start_attached, turn_in_place, wait_for_current_file,
};
use wolf_ffi::FfiPreview;

/// The Markdown file the case opens.
const DOC: &str = "doc.md";

/// [`DOC`]'s text. Its third line starts with a non-blank character.
const DOC_TEXT: &str = "# Bridge Heading\n\nalpha\nbravo\ncharlie\n";

/// The text of [`DOC_TEXT`]'s heading, which a body rendered from it holds.
const HEADING: &str = "Bridge Heading";

/// IF1: a window of an edit pane that edits in place crosses the bridge as an `in_place()` row
/// with its buffer, path, base, width flag and own cursor, beside a pushed body, and no row is
/// left once the pane is plain or the core is gone.
#[test]
fn an_in_place_window_crosses_the_bridge() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let cwd = tempfile::tempdir().expect("failed to create temp cwd directory");
    let doc_path = cwd.path().join(DOC);
    std::fs::write(&doc_path, DOC_TEXT).expect("failed to write doc.md");
    let handle = start_attached(cwd.path());
    turn_in_place(&handle);
    send_ex_command(&handle, &format!(":e {DOC}"));
    wait_for_current_file(&handle, DOC);

    // The startup buffer, `Untitled.md`, is Markdown too, so the row is awaited on doc.md's path.
    let canonical_doc = canonicalize(&doc_path.to_string_lossy());
    let row = poll_until(
        &format!(
            "an in_place() row for the active window on the canonical {canonical_doc:?} with a \
             pushed body (body_version above 0)"
        ),
        || in_place_row(&handle, handle.active_win()),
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
    let body = handle.pushed_body(row.source_bufnr()).html();
    assert!(
        body.contains(HEADING),
        "the HTML of pushed_body() of the row's buffer must hold the heading {HEADING:?} once the \
         row's body_version() is {}; it reads {body:?}",
        row.body_version()
    );

    send_ex_command(&handle, ":call cursor(3, 1)");
    let cursor = poll_last(
        || in_place_row(&handle, win).map(|row| (row.cursor_line(), row.cursor_col())),
        |cursor| *cursor == Some((3, 0)),
    );
    assert_eq!(
        cursor,
        Some((3, 0)),
        "after `:call cursor(3, 1)` window {win}'s row must carry its cursor as (line 3, \
         character column 0); left is the row's (cursor_line(), cursor_col()), None for no row, \
         (0, 0) for a cursor never reported"
    );

    let edited = handle.edit_source();
    assert!(
        edited > 0,
        "premise: edit_source() over the in-place pane makes it plain and answers its buffer; it \
         answered {edited}"
    );
    let left = poll_last(|| in_place_row(&handle, win).is_some(), |&present| !present);
    assert!(
        !left,
        "edit_source() over the in-place pane turns it plain, so window {win} must leave \
         in_place(); its row stayed"
    );
    assert!(
        handle.edit_in_place(),
        "premise: edit_in_place() over the plain pane on {DOC} turns it in place; it answered \
         false"
    );
    poll(
        &format!("window {win}'s row to return once the pane edits in place again"),
        || in_place_row(&handle, win).is_some(),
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
