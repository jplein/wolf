//! Integration test of an edit-in-place window's frame across the bridge,
//! `WolfCoreHandle::in_place_frame`, against a real, hermetic Neovim: the window of a Markdown
//! file carries the version and the HTML of the body its frame names, the frame's presentation,
//! with the focus the caller gives, and the string its page paints the search matches from; a
//! window with no frame, and any window once the core is shut down, carries none.
//!
//! Before the `:e`, the window shows the startup buffer, which has a frame of its own, so the
//! case waits for the frame whose body holds its document's heading. The presentation is read as
//! the JSON text it is: serde writes a struct's fields in declaration order, so the frame comes
//! first and the focus last, and the case needs no JSON parser.
//!
//! The case writes the setting into the binary's hermetic `wolf.sqlite` before its core starts,
//! so it is the binary's only `#[test]`.
//!
//! | ID | Test |
//! | --- | --- |
//! | FR1 | [`an_in_place_windows_frame_crosses_the_bridge`] |

mod common;

use std::path::Path;

use common::{
    canonicalize, enter_key, in_place_row, poll_last, poll_until, send_ex_command, start_attached,
    type_str, wait_for_current_file,
};
use wolf_core::SettingsStore;

/// The Markdown file the case opens.
const DOC: &str = "doc.md";

/// [`DOC`]'s text, whose first unit is lines 1 to 2, the heading and the blank line after it.
const DOC_TEXT: &str = "# Bridge Heading\n\nalpha\nbravo\ncharlie\n";

/// The text of [`DOC_TEXT`]'s heading, which a body rendered from it holds.
const HEADING: &str = "Bridge Heading";

/// A window no core ever opens.
const NO_WINDOW: i64 = 999_999;

/// The page range of [`DOC_TEXT`]'s one `alpha`, as `[first, last, start, end]`: bytes 0 to 5 of
/// the rendered text of unit 3-5, the paragraph it starts.
const SEARCHED_RANGE: &str = "[3,5,0,5]";

/// The string the page of a frame naming body `version` paints [`SEARCHED_RANGE`] from, with no
/// point, since that match covers rendered text, as `markdown::projection::paint_string` writes it.
fn searched_paint(version: u64) -> String {
    format!(
        "{{\"version\":{version},\"sets\":[{{\"name\":\"wolf-search\",\
         \"ranges\":[{SEARCHED_RANGE}],\"points\":[]}}]}}"
    )
}

/// FR1: the window of an edit pane that edits in place, with its cursor on line 1, crosses the
/// bridge with the frame of [`DOC`]'s first unit: the named body's version and HTML, and the
/// presentation of that range with the focus the caller passes; after `/alpha<CR>`, the string
/// painting its one match, in the body the frame names. An unknown window and a gone core carry an
/// empty frame.
#[test]
fn an_in_place_windows_frame_crosses_the_bridge() {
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
    let (win, version, presentation, _) = poll_until(
        &format!(
            "an in_place() row for the active window on the canonical {canonical_doc:?}, and an \
             in_place_frame(win, true) with a body_version() above 0, a non-empty presentation() \
             and an html() holding {HEADING:?}"
        ),
        || {
            let win = in_place_row(&handle, handle.active_win())
                .filter(|row| canonical_doc.as_path() == Path::new(&row.source_path()))
                .map_or(0, |row| row.win());
            let frame = handle.in_place_frame(win, true);
            (
                win,
                frame.body_version(),
                frame.presentation(),
                frame.html(),
            )
        },
        |(win, version, presentation, html)| {
            *win != 0 && *version > 0 && !presentation.is_empty() && html.contains(HEADING)
        },
    );

    let head = format!("{{\"frame\":{{\"version\":{version},\"first\":1,\"last\":2,");
    assert!(
        presentation.starts_with(&head),
        "with the cursor on line 1, window {win}'s presentation must open with the frame of \
         {DOC}'s first unit, lines 1 to 2, naming body {version}, the body_version() read beside \
         it: {head:?}. Another version means the presentation and the body came from two \
         snapshots; other lines mean another range. It reads {presentation:?}"
    );
    assert!(
        presentation.ends_with(",\"focused\":true}"),
        "in_place_frame(win, true)'s presentation must end with the focus it was given, true; it \
         reads {presentation:?}"
    );

    let unfocused = handle.in_place_frame(win, false).presentation();
    assert!(
        unfocused.ends_with(",\"focused\":false}"),
        "in_place_frame(win, false)'s presentation must end with the focus it was given, false; \
         it reads {unfocused:?}, while the focused read was {presentation:?}"
    );

    type_str(&handle, "/alpha");
    handle.send_key(enter_key());
    let (searched, paint) = poll_last(
        || {
            let frame = handle.in_place_frame(win, true);
            (frame.body_version(), frame.paint())
        },
        |(version, paint)| *paint == searched_paint(*version),
    );
    assert_eq!(
        paint,
        searched_paint(searched),
        "after /alpha<CR>, window {win}'s paint() must be the string of the one alpha, \
         {SEARCHED_RANGE}, in body {searched}, the body_version() read beside it; left is \
         paint(), empty for none"
    );

    let none = handle.in_place_frame(NO_WINDOW, true);
    let none_read = (
        none.body_version(),
        none.presentation(),
        none.html(),
        none.paint(),
    );
    assert_eq!(
        none_read,
        (0, String::new(), String::new(), String::new()),
        "window {NO_WINDOW} has no frame, so in_place_frame must read (body_version(), \
         presentation(), html(), paint()) empty; left is what it read"
    );

    handle.shutdown();
    let gone = handle.in_place_frame(win, true);
    let gone_read = (
        gone.body_version(),
        gone.presentation(),
        gone.html(),
        gone.paint(),
    );
    assert_eq!(
        gone_read,
        (0, String::new(), String::new(), String::new()),
        "after shutdown in_place_frame(win, true) must read (body_version(), presentation(), \
         html(), paint()) empty, though window {win} had a frame when the core went; left is \
         what it read"
    );
    drop(cwd);
}
