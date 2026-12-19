//! Tests for `wolf_gnome::page_host`, which page a pane hosts and what each kind of page lets
//! through, and `wolf_gnome::page_activation`, which unit an edit-in-place page shows as its active
//! range and the scripts that tell the page.
//!
//! Pure: no display, no Neovim and no compositor. Whether the pane view hosts the page these
//! answers name, and whether WebKitGTK shows the active range the scripts ask, are the
//! edit-in-place smokes' questions, in `smoke_headless/edit_in_place_page.rs` and
//! `smoke_headless/edit_in_place_active.rs`.
//!
//! | ID | Test | Kind |
//! | --- | --- | --- |
//! | PG1 | [`a_preview_window_hosts_a_preview_page_of_its_source`] | join |
//! | PG2 | [`an_in_place_window_hosts_an_edit_in_place_page_of_its_entry`] | join |
//! | PG3 | [`a_window_in_both_hosts_the_preview`] | join |
//! | PG4 | [`only_a_preview_page_forwards_the_pointer`] | kind |
//! | PG5 | [`only_a_preview_page_previews_a_linked_file`] | kind |
//! | PA1 | [`the_cursors_unit_is_active_behind_a_slot_of_its_lines`] | activation |
//! | PA2 | [`no_unit_is_active_for_an_unknown_cursor_or_cell`] | activation |
//! | PA3 | [`the_scripts_activate_and_deactivate_through_the_page_logic`] | script |
//! | PA4 | [`the_swap_reapplies_with_the_scroll_read_before_it`] | script |

use std::path::PathBuf;

use wolf_core::markdown::Unit;
use wolf_core::{InPlaceInfo, MarkdownCursor, PreviewInfo};
use wolf_gnome::page_activation::{activate_js, activation, swap_js, Activation, DEACTIVATE_JS};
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
         path and full-width flag, with no cursor (line 0) whose unit it shows. None means the \
         preview's page is lost; another kind, buffer or flag means the entry was misread; a \
         nonzero cursor means a preview's page has a cursor's unit to show as an active range"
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
         should show the page; a cursor of line 0 means the page never shows its cursor's unit \
         as its active range"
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

/// The height of one editor cell the activation tests pass, in CSS pixels.
const CELL_H: f64 = 17.5;

/// A unit table written out by hand: a heading's unit, a paragraph's with blank lines after it,
/// and a last paragraph's.
fn units() -> [Unit; 3] {
    [
        Unit {
            first_line: 1,
            last_line: 2,
        },
        Unit {
            first_line: 3,
            last_line: 6,
        },
        Unit {
            first_line: 7,
            last_line: 7,
        },
    ]
}

#[test]
fn the_cursors_unit_is_active_behind_a_slot_of_its_lines() {
    for (line, first, last, height) in [
        (1, 1, 2, 35.0),
        (4, 3, 6, 70.0),
        (5, 3, 6, 70.0),
        (7, 7, 7, 17.5),
        (9, 7, 7, 17.5),
    ] {
        let want = Activation {
            first,
            last,
            height,
        };
        assert_eq!(
            activation(&units(), at(line, 4), CELL_H),
            Some(want),
            "a cursor on line {line} must activate the unit {first}-{last} behind a slot of its \
             {} lines times the {CELL_H} px cell, {height} px; line 9 is past the table's end, so \
             it takes the last unit. Another unit means the cursor's line was looked up wrongly; \
             another height means the slot is not the unit's lines in cells; None leaves the \
             cursor's unit shown",
            last - first + 1
        );
    }
}

#[test]
fn no_unit_is_active_for_an_unknown_cursor_or_cell() {
    assert_eq!(
        activation(&units(), at(0, 0), CELL_H),
        None,
        "line 0 is the cursor-unknown sentinel, so no unit is active; Some hides a unit no cursor \
         is in"
    );
    assert_eq!(
        activation(&[], at(3, 0), CELL_H),
        None,
        "a table with no unit gives nothing to activate"
    );
    for cell_h in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            activation(&units(), at(3, 0), cell_h),
            None,
            "a cell height of {cell_h} gives no slot height, so no unit is active; Some sends the \
             page a slot of no usable height"
        );
    }
}

#[test]
fn the_scripts_activate_and_deactivate_through_the_page_logic() {
    let script = activate_js(Activation {
        first: 3,
        last: 6,
        height: 70.0,
    });
    assert_eq!(
        script, "window.__wolfInPlace && window.__wolfInPlace.activate(3, 6, 70);",
        "the activation script must call the page logic's activate with the unit's first and last \
         line and the slot's height"
    );
    assert_eq!(
        DEACTIVATE_JS, "window.__wolfInPlace && window.__wolfInPlace.deactivate();",
        "the deactivation script must call the page logic's deactivate"
    );
}

#[test]
fn the_swap_reapplies_with_the_scroll_read_before_it() {
    let activation = Activation {
        first: 3,
        last: 6,
        height: 70.0,
    };
    assert_eq!(
        swap_js("SWAP;", activation),
        "(function () { var y = window.scrollY; SWAP; var logic = window.__wolfInPlace; \
         if (!logic) { return; } logic.reapply(y); logic.activate(3, 6, 70); })();",
        "the swap must read the scroll before the swap, run the swap, then reapply with the \
         position it read and activate the unit, in one function. A reapply with no position \
         holds the scroll a shorter page clamped"
    );
}
