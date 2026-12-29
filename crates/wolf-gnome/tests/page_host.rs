//! Tests for `wolf_gnome::page_host`, which page a pane hosts and what each kind of page lets
//! through.
//!
//! Pure: no display, no Neovim and no compositor. Whether the pane view hosts the page these
//! answers name is the edit-in-place smokes' question, in `smoke_headless/edit_in_place_page.rs`.
//!
//! | ID | Test | Kind |
//! | --- | --- | --- |
//! | PG1 | [`a_preview_window_hosts_a_preview_page_of_its_source`] | join |
//! | PG2 | [`an_in_place_window_hosts_an_edit_in_place_page_of_its_entry`] | join |
//! | PG3 | [`a_window_in_both_hosts_the_preview`] | join |
//! | PG4 | [`only_a_preview_page_forwards_the_pointer`] | kind |
//! | PG5 | [`only_a_preview_page_previews_a_linked_file`] | kind |
//! | PG6 | [`only_an_edit_in_place_page_follows_no_link_clicked_with_alt`] | kind |

use std::path::PathBuf;

use wolf_core::{InPlaceInfo, MarkdownCursor, PreviewInfo};
use wolf_gnome::page_host::{hosted_page, HostedPage, PageKind};

/// A window's `Snapshot::previews` entry. Its buffer and path differ from [`in_place`]'s, so a
/// page names which entry it was built from.
fn preview() -> PreviewInfo {
    PreviewInfo {
        source_bufnr: 3,
        source_path: PathBuf::from("/p/alpha.md"),
        source_full_width: true,
        scratch_bufnr: 4,
    }
}

/// A window's `Snapshot::in_place` entry.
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
    }
}

#[test]
fn a_preview_window_hosts_a_preview_page_of_its_source() {
    let page = hosted_page(Some(&preview()), None);
    assert_eq!(
        page,
        Some(preview_page()),
        "a window with only a previews entry must host a Preview page of that entry's buffer, \
         path and full-width flag. None means the preview's page is lost; another kind, buffer \
         or flag means the entry was misread"
    );
}

#[test]
fn an_in_place_window_hosts_an_edit_in_place_page_of_its_entry() {
    let want = HostedPage {
        kind: PageKind::EditInPlace,
        source_bufnr: 9,
        source_path: PathBuf::from("/p/bravo.md"),
        full_width: true,
    };
    let page = hosted_page(None, Some(&in_place()));
    assert_eq!(
        page,
        Some(want),
        "a window with only an in_place entry must host an EditInPlace page of that entry's \
         buffer, path and full-width flag. None means the pane shows its grid where it should \
         show the page; another kind, buffer or flag means the entry was misread"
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
        "an edit-in-place pane's strip must forward no press or wheel to Neovim: true means a \
         wheel over its strip scrolls the hidden grid and moves the cursor, and a press places \
         the cursor"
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
fn only_an_edit_in_place_page_follows_no_link_clicked_with_alt() {
    for alt in [false, true] {
        assert!(
            PageKind::Preview.follows_link(alt),
            "a preview page must follow a clicked link with Alt held {alt}; false means a \
             preview stops following links"
        );
    }
    assert!(
        PageKind::EditInPlace.follows_link(false),
        "an edit-in-place page must follow a link clicked without Alt; false means a plain click \
         on a link does nothing"
    );
    assert!(
        !PageKind::EditInPlace.follows_link(true),
        "an edit-in-place page must follow no link clicked with Alt, whose press goes to core to \
         put the cursor inside the link; true means the link is followed as well"
    );
}
