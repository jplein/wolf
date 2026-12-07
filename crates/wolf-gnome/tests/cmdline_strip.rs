//! Tests for `wolf_gnome::cmdline_ui::cmdline_view`, what the one-row command-line strip shows
//! of a line and the strip column its caret is drawn at.
//!
//! A command wider than the strip scrolls so the caret stays on it, a line that fits is shown
//! from its start, and a wide character the strip's left edge cuts is left out rather than
//! drawn half off the strip. Every column is in grid cells, and every expected view is written
//! out by hand.
//!
//! Pure: no display, no Neovim and no Pango. `cell_text_paint.rs` paints the view.

use wolf_gnome::cmdline_ui::{cmdline_view, CmdlineView};

/// The strip's width, in cells, in every case here.
const COLS: usize = 10;

/// A line of 20 narrow cells, twice [`COLS`]: `firstc` then 19 digits, so no two
/// neighbouring columns hold the same character.
const LONG_LINE: &str = ":0123456789012345678";

/// A line of exactly [`COLS`] narrow cells.
const FITTING_LINE: &str = ":012345678";

/// A long line scrolls only once the caret would pass the strip's last cell, and from then on
/// keeps the caret on that cell, showing the characters to its left.
#[test]
fn a_command_line_wider_than_the_strip_keeps_its_caret_on_the_strip() {
    let cases = [
        (
            LONG_LINE,
            20,
            CmdlineView {
                first: 11,
                shown: "012345678",
                shown_col: 0,
                caret_col: 9,
            },
        ),
        (
            LONG_LINE,
            10,
            CmdlineView {
                first: 1,
                shown: "0123456789",
                shown_col: 0,
                caret_col: 9,
            },
        ),
        (
            LONG_LINE,
            9,
            CmdlineView {
                first: 0,
                shown: ":012345678",
                shown_col: 0,
                caret_col: 9,
            },
        ),
        (
            FITTING_LINE,
            10,
            CmdlineView {
                first: 1,
                shown: "012345678",
                shown_col: 0,
                caret_col: 9,
            },
        ),
    ];
    for (line, caret, expected) in cases {
        let view = cmdline_view(line, caret, COLS);
        assert_eq!(
            view, expected,
            "cmdline_view({line:?}, caret {caret}, {COLS} cols) gave {view:?}, expected \
             {expected:?}. A first of 0 with a caret_col of {COLS} or more leaves the caret off \
             the strip; a shown that starts a column after first drops the character at first."
        );
    }

    let cells = LONG_LINE.len();
    for caret in 0..=cells {
        let view = cmdline_view(LONG_LINE, caret, COLS);
        assert!(
            view.caret_col < COLS,
            "cmdline_view({LONG_LINE:?}, caret {caret}, {COLS} cols) puts the caret at strip \
             column {}, off a strip of {COLS} cells (first {}): a long command's caret is not \
             kept in view",
            view.caret_col,
            view.first
        );
        if caret < cells {
            let drawn = view
                .caret_col
                .checked_sub(view.shown_col)
                .and_then(|i| view.shown.get(i..=i));
            assert_eq!(
                drawn,
                LONG_LINE.get(caret..=caret),
                "cmdline_view({LONG_LINE:?}, caret {caret}, {COLS} cols) gave {view:?}: the \
                 character drawn at the caret's strip column (left) is not the line's character \
                 at the caret (right), so the caret marks another character than the one it is \
                 before, or none"
            );
        }
    }
}

/// A line no wider than the strip is drawn from its first cell, with no scroll.
#[test]
fn a_command_line_that_fits_the_strip_is_shown_from_its_start() {
    let cases = [
        (
            ":abc",
            4,
            CmdlineView {
                first: 0,
                shown: ":abc",
                shown_col: 0,
                caret_col: 4,
            },
        ),
        (
            ":abcdefgh",
            9,
            CmdlineView {
                first: 0,
                shown: ":abcdefgh",
                shown_col: 0,
                caret_col: 9,
            },
        ),
    ];
    for (line, caret, expected) in cases {
        let view = cmdline_view(line, caret, COLS);
        assert_eq!(
            view, expected,
            "cmdline_view({line:?}, caret {caret}, {COLS} cols) gave {view:?}, expected \
             {expected:?}. A first above 0 scrolled a line whose caret was still on the strip, \
             hiding its start."
        );
    }
}

/// A wide character that the scrolled strip's left edge falls inside is left out, and the
/// strip starts drawing one column in, at the next whole character.
#[test]
fn a_wide_character_the_left_edge_cuts_is_not_drawn() {
    let line = format!(":{}", "\u{4e2d}".repeat(10));
    let view = cmdline_view(&line, 21, COLS);
    let expected = CmdlineView {
        first: 12,
        shown: "\u{4e2d}\u{4e2d}\u{4e2d}\u{4e2d}",
        shown_col: 1,
        caret_col: 9,
    };
    assert_eq!(
        view, expected,
        "cmdline_view(\":\" + 10 x U+4E2D, caret 21, {COLS} cols) gave {view:?}, expected \
         {expected:?}. Column 12 falls inside the wide character on cells 11 and 12: a shown_col \
         of 0 draws every character after it one cell left of its column, and a shown with five \
         characters draws the cut one half off the strip."
    );
}
