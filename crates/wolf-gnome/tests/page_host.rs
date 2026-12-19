//! Tests for `wolf_gnome::page_host`, which page a pane hosts and what each kind of page lets
//! through, and `wolf_gnome::page_follow`, how an edit-in-place page follows its cursor.
//!
//! Pure: no display, no Neovim and no compositor. Whether the pane view hosts the page these
//! answers name, and whether WebKitGTK scrolls as the follow script says, are the edit-in-place
//! page smokes' questions, in `smoke_headless/edit_in_place_page.rs`.
//!
//! | ID | Test | Kind |
//! | --- | --- | --- |
//! | PG1 | [`a_preview_window_hosts_a_preview_page_of_its_source`] | join |
//! | PG2 | [`an_in_place_window_hosts_an_edit_in_place_page_of_its_entry`] | join |
//! | PG3 | [`a_window_in_both_hosts_the_preview`] | join |
//! | PG4 | [`only_a_preview_page_forwards_the_pointer`] | kind |
//! | PG5 | [`only_a_preview_page_previews_a_linked_file`] | kind |
//! | PF1 | [`the_unknown_cursor_names_no_marker_and_gets_no_script`] | anchors |
//! | PF2 | [`a_column_past_the_stride_names_its_rounded_marker_then_its_line`] | anchors |
//! | PF3 | [`a_column_short_of_the_stride_names_its_line_marker_once`] | anchors |
//! | PF4 | [`a_page_owes_a_scroll_to_a_known_cursor_it_has_not_followed`] | due |
//! | PF5 | [`the_script_tries_the_cursors_markers_and_scrolls_by_the_band`] | script |

use std::path::PathBuf;

use wolf_core::{InPlaceInfo, MarkdownCursor, PreviewInfo};
use wolf_gnome::page_follow::{anchor_ids, follow_due, follow_js};
use wolf_gnome::page_host::{hosted_page, HostedPage, PageKind};

/// A window's `Snapshot::previews` entry. Its buffer and path differ from [`in_place`]'s, so a
/// page names which entry it was built from.
fn preview() -> PreviewInfo {
    PreviewInfo {
        source_bufnr: 3,
        source_path: PathBuf::from("/p/alpha.md"),
        source_full_width: true,
    }
}

/// A window's `Snapshot::in_place` entry, with a cursor that is not the cursor-unknown sentinel.
fn in_place() -> InPlaceInfo {
    InPlaceInfo {
        source_bufnr: 9,
        source_path: PathBuf::from("/p/bravo.md"),
        source_full_width: true,
        cursor: MarkdownCursor { line: 12, col: 5 },
    }
}

/// The page [`preview`] hosts, written out by hand.
fn preview_page() -> HostedPage {
    HostedPage {
        kind: PageKind::Preview,
        source_bufnr: 3,
        source_path: PathBuf::from("/p/alpha.md"),
        full_width: true,
        cursor: MarkdownCursor { line: 0, col: 0 },
    }
}

/// A cursor at `line` and `col`.
const fn at(line: u32, col: u32) -> MarkdownCursor {
    MarkdownCursor { line, col }
}

#[test]
fn a_preview_window_hosts_a_preview_page_of_its_source() {
    let page = hosted_page(Some(&preview()), None);
    assert_eq!(
        page,
        Some(preview_page()),
        "a window with only a previews entry must host a Preview page of that entry's buffer, \
         path and full-width flag, following no cursor (line 0). None means the preview's page \
         is lost; another kind, buffer or flag means the entry was misread; a nonzero cursor \
         means a preview would scroll to a cursor this front-end never gives it"
    );
}

#[test]
fn an_in_place_window_hosts_an_edit_in_place_page_of_its_entry() {
    let want = HostedPage {
        kind: PageKind::EditInPlace,
        source_bufnr: 9,
        source_path: PathBuf::from("/p/bravo.md"),
        full_width: true,
        cursor: at(12, 5),
    };
    let page = hosted_page(None, Some(&in_place()));
    assert_eq!(
        page,
        Some(want),
        "a window with only an in_place entry must host an EditInPlace page of that entry's \
         buffer, path, full-width flag and cursor. None means the pane shows its grid where it \
         should show the page; a cursor of line 0 means the page never follows its cursor"
    );
}

#[test]
fn a_window_in_both_hosts_the_preview() {
    let page = hosted_page(Some(&preview()), Some(&in_place()));
    assert_eq!(
        page,
        Some(preview_page()),
        "a window named by both entries must host the preview's page, as macOS's PageHostSeam \
         does. An EditInPlace page of buffer 9 means the in_place entry won; None means the \
         two entries cancelled each other"
    );
}

#[test]
fn only_a_preview_page_forwards_the_pointer() {
    assert!(
        PageKind::Preview.forwards_pointer(),
        "a preview page's strip must forward a press or a wheel to Neovim, as over any grid; \
         false means a preview pane's strip stops scrolling or clicking its scratch grid"
    );
    assert!(
        !PageKind::EditInPlace.forwards_pointer(),
        "an edit-in-place page must forward no press or wheel to Neovim: true means a wheel over \
         its strip scrolls the hidden grid and moves the cursor, and a press places the cursor"
    );
}

#[test]
fn only_a_preview_page_previews_a_linked_file() {
    assert!(
        PageKind::Preview.previews_linked_files(),
        "a preview page must preview a clicked local file in its pane; false means a preview \
         refuses every local link"
    );
    assert!(
        !PageKind::EditInPlace.previews_linked_files(),
        "an edit-in-place page must refuse a clicked local file; true means the click previews \
         it, which turns the edit pane into a preview pane and drops its mode"
    );
}

#[test]
fn the_unknown_cursor_names_no_marker_and_gets_no_script() {
    let cursor = at(0, 7);
    assert_eq!(
        anchor_ids(cursor),
        Vec::<String>::new(),
        "line 0 is the cursor-unknown sentinel, so it names no marker; any id means the page \
         scrolls to a line the cursor never reported"
    );
    assert_eq!(
        follow_js(cursor),
        None,
        "the cursor-unknown sentinel gets no script; Some means the page runs a scroll with no \
         marker to scroll to"
    );
}

#[test]
fn a_column_past_the_stride_names_its_rounded_marker_then_its_line() {
    for (cursor, want) in [
        (at(150, 230), ["wl-150-200", "wl-150-0"]),
        (at(3, 100), ["wl-3-100", "wl-3-0"]),
    ] {
        assert_eq!(
            anchor_ids(cursor),
            want,
            "cursor {cursor:?} must name the marker at its column rounded down to the stride of \
             100, then its line's own marker. An unrounded column names a marker core never \
             emits; a missing line marker leaves no fallback when the column marker is absent"
        );
    }
}

#[test]
fn a_column_short_of_the_stride_names_its_line_marker_once() {
    for cursor in [at(7, 42), at(7, 99)] {
        assert_eq!(
            anchor_ids(cursor),
            ["wl-7-0"],
            "cursor {cursor:?} lies before the first column marker, so it names its line's \
             marker alone, once; two entries mean the line marker is tried twice"
        );
    }
}

#[test]
fn a_page_owes_a_scroll_to_a_known_cursor_it_has_not_followed() {
    let c = at(40, 3);
    let other = at(41, 3);
    for (cursor, followed, want, meaning) in [
        (
            at(0, 0),
            None,
            false,
            "the unknown cursor is owed no scroll, even by a page that followed none",
        ),
        (
            c,
            Some(c),
            false,
            "a page that followed this cursor owes no second scroll, or every wake scrolls it",
        ),
        (
            c,
            None,
            true,
            "a page that followed no cursor owes a scroll to a known one, or it never arrives",
        ),
        (
            c,
            Some(other),
            true,
            "a page that followed another cursor owes a scroll, or it does not follow a move",
        ),
    ] {
        assert_eq!(
            follow_due(cursor, followed),
            want,
            "follow_due({cursor:?}, {followed:?}): {meaning}"
        );
    }
}

#[test]
fn the_script_tries_the_cursors_markers_and_scrolls_by_the_band() {
    let script = follow_js(at(150, 230)).expect("a known cursor gets a script");
    for (part, meaning) in [
        (
            r#"ids = ["wl-150-200","wl-150-0"]"#,
            "the cursor's own markers, column marker first",
        ),
        (
            "line - i <= 200",
            "the scan above the line, bounded at 200 lines",
        ),
        (
            r#".wolf-src[data-col="0"]"#,
            "the sweep over line markers alone",
        ),
        (
            "Math.max(48, vh * 0.15)",
            "the band's floor of 48 px and its fraction of 0.15",
        ),
        ("vh * 0.35)", "the band's ceiling of 0.35 of the viewport"),
        (
            "top - vh * 0.33)",
            "the rest position at 0.33 of the viewport",
        ),
    ] {
        assert!(
            script.contains(part),
            "the follow script for cursor 150/230 lacks {part:?}, {meaning}; it reads \
             {script:?}"
        );
    }
}
