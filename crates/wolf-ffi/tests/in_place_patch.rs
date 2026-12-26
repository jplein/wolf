//! Integration test of the patch between two bodies across the bridge, `FfiInPlaceFrame::patch`
//! and `FfiPushedBody::patch` (specs/edit-in-place-page.md#the-patch), against a real, hermetic
//! Neovim: a frame's body kept through `FfiInPlaceFrame::body`, then a later frame's patch from
//! it, which both accessors answer as core does for the edit; and `""` from or to an object with
//! no body, and from a frame once the core is shut down.
//!
//! The patch is read as the JSON text it is: serde writes a struct's fields in declaration
//! order, so the case builds the string it expects and needs no JSON parser.
//!
//! The case writes the setting into the binary's hermetic `wolf.sqlite` before its core starts,
//! so it is the binary's only `#[test]`.
//!
//! | ID | Test |
//! | --- | --- |
//! | FP1 | [`a_frames_patch_crosses_the_bridge`] |

mod common;

use std::path::Path;

use common::{
    canonicalize, in_place_row, poll_last, send_ex_command, start_attached, wait_for_current_file,
};
use wolf_core::SettingsStore;
use wolf_ffi::{FfiInPlaceFrame, FfiPushedBody};

/// The Markdown file the case opens.
const DOC: &str = "doc.md";

/// [`DOC`]'s text: a heading, then two paragraphs, each a part of its body.
const DOC_TEXT: &str = "# Patch Heading\n\nalpha\n\nbravo\n";

/// The text of [`DOC_TEXT`]'s heading, which a body rendered from it holds.
const HEADING: &str = "Patch Heading";

/// The text the case's edit gives the first paragraph.
const EDITED: &str = "alphax";

/// The parts of `html`, a body's, each from its start tag to the next part's, the last to the
/// body's end, found by the key the body's span declares.
fn parts(html: &str) -> Vec<&str> {
    let open = "data-wolf-key=\"";
    let at = html
        .find(open)
        .unwrap_or_else(|| panic!("a body must declare its key in a data-wolf-key span: {html}"))
        + open.len();
    let keyed = format!(" data-wolf-part=\"{}\">", &html[at..at + 16]);
    let starts: Vec<usize> = html
        .match_indices("<wolf-part")
        .map(|(start, _)| start)
        .filter(|&start| {
            html[start..]
                .find('>')
                .is_some_and(|close| html[start..=start + close].ends_with(&keyed))
        })
        .collect();
    (0..starts.len())
        .map(|i| &html[starts[i]..starts.get(i + 1).copied().unwrap_or(html.len())])
        .collect()
}

/// `text` as a JSON string's contents, escaped as serde_json escapes it.
fn json_escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out
}

/// FP1: the body of the frame of [`DOC`]'s window, kept through `body()`, and the frame after
/// `alpha` becomes [`EDITED`]: the later frame's `patch` from it and its body's `patch` from it
/// both answer the patch that replaces the first paragraph's part alone. An object with no body
/// on either side, and a frame of a core shut down, answer `""`.
#[test]
fn a_frames_patch_crosses_the_bridge() {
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

    let canonical_doc = canonicalize(&doc_path.to_string_lossy());
    let frame_of = || {
        let win = in_place_row(&handle, handle.active_win())
            .filter(|row| canonical_doc.as_path() == Path::new(&row.source_path()))
            .map_or(0, |row| row.win());
        (win, handle.in_place_frame(win, true))
    };
    let (win, older) = poll_last(frame_of, |(win, frame)| {
        *win != 0 && frame.body_version() > 0 && frame.html().contains(HEADING)
    });
    let (from, older_html) = (older.body_version(), older.html());
    assert!(
        win != 0 && from > 0 && older_html.contains(HEADING),
        "timed out waiting for an in_place() row for the active window on {canonical_doc:?} \
         whose frame names a body holding {HEADING:?}: window {win}, body {from}, html \
         {older_html:?}"
    );
    let kept = older.body();
    assert_eq!(
        kept.html(),
        older_html,
        "the frame's body(), kept for its page, must hold the html() the frame names, right"
    );

    send_ex_command(&handle, &format!(":3s/alpha/{EDITED}/"));
    let (_, newer) = poll_last(frame_of, |(_, frame)| {
        frame.body_version() > from && frame.html().contains(EDITED)
    });
    let (to, newer_html) = (newer.body_version(), newer.html());
    assert!(
        to > from && newer_html.contains(EDITED),
        "timed out waiting for window {win}'s frame to name a body after {from} holding \
         {EDITED:?}: body {to}, html {newer_html:?}"
    );

    let newer_parts = parts(&newer_html);
    let older_count = parts(&older_html).len();
    assert!(
        older_count == 3 && newer_parts.len() == 3,
        "premise: {DOC}'s bodies must hold a part for the heading and for each paragraph, 3: the \
         older holds {older_count}, the newer {}. Body: {newer_html}",
        newer_parts.len()
    );
    let expected = format!(
        "{{\"from\":{from},\"to\":{to},\"parts\":3,\"replace\":[{{\"at\":1,\"count\":1,\
         \"html\":\"{}\"}}],\"moves\":[]}}",
        json_escaped(newer_parts[1])
    );
    let patched = newer.patch(&kept);
    assert_eq!(
        patched, expected,
        "the frame of body {to}'s patch from the kept body {from}, left, must replace part 1, the \
         edited paragraph's, with its newer HTML and keep the rest unmoved, right. \"\" is no \
         patch; swapped versions, a patch from the newer to the older"
    );
    let through_body = newer.body().patch(&kept);
    assert_eq!(
        through_body, patched,
        "the frame's body()'s patch from the kept body, left, must be the frame's own patch, \
         right"
    );

    let empty = [
        (
            "the frame's patch from a body that holds none",
            newer.patch(&FfiPushedBody::default()),
        ),
        (
            "a body that holds none's patch from the kept body",
            FfiPushedBody::default().patch(&kept),
        ),
        (
            "an empty frame's patch from the kept body",
            FfiInPlaceFrame::default().patch(&kept),
        ),
        (
            "an empty frame's body()'s html()",
            FfiInPlaceFrame::default().body().html(),
        ),
    ];
    let answered: Vec<_> = empty.iter().filter(|(_, read)| !read.is_empty()).collect();
    assert!(
        answered.is_empty(),
        "each of these must read \"\", having no body on one side: {answered:?}"
    );

    handle.shutdown();
    let gone = handle.in_place_frame(win, true).patch(&kept);
    assert_eq!(
        gone,
        String::new(),
        "after shutdown in_place_frame(win, true)'s patch from the kept body must be \"\", though \
         window {win} had a frame when the core went; left is what it read"
    );
    drop(cwd);
}
