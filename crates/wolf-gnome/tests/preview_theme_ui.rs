//! Tests for `wolf_gnome::preview_theme_ui::state`: the theme the header bar's preview theme
//! control shows, and when it is enabled (`specs/window-toolbar.md#the-preview-theme-control`).
//!
//! Pure: no display, no Neovim and no compositor. The cases are those of
//! `PreviewThemeToolbarSeamTests.swift`, with its ids. Where the Swift names a theme core does not
//! list, `sepia`, these name Manuscript over [`LISTED`], a list that leaves it out.
//!
//! | ID | Test |
//! | --- | --- |
//! | TS1 | [`the_control_shows_the_panes_theme_else_the_default_else_the_first`] |
//! | TS2 | [`the_control_is_enabled_exactly_while_the_pane_shows_a_page`] |

use wolf_core::PreviewTheme::{self, Manuscript, Modern, Traditional};
use wolf_gnome::preview_theme_ui::state;

/// Core's themes, Traditional first, as `PaneLayout::themes` lists them.
const THEMES: [PreviewTheme; 3] = [Traditional, Modern, Manuscript];

/// Core's themes without Manuscript, so that Manuscript is a theme the list does not hold.
const LISTED: [PreviewTheme; 2] = [Traditional, Modern];

/// TS1. The control shows the pane's theme, else the default, else the first theme, a theme the
/// list does not hold counting as none, and with no theme listed it shows none. It lists every
/// theme whatever it shows.
#[test]
fn the_control_shows_the_panes_theme_else_the_default_else_the_first() {
    assert_eq!(
        wolf_core::PaneLayout::default().themes(),
        THEMES,
        "premise: the cases' themes must be core's, in core's order"
    );
    type Row = (
        &'static str,
        &'static [PreviewTheme],
        Option<PreviewTheme>,
        Option<PreviewTheme>,
        Option<PreviewTheme>,
    );
    let rows: [Row; 6] = [
        (
            "a pane's theme over the default",
            &THEMES,
            Some(Manuscript),
            Some(Modern),
            Some(Manuscript),
        ),
        (
            "the default for a pane with none",
            &THEMES,
            None,
            Some(Modern),
            Some(Modern),
        ),
        (
            "the first theme with neither",
            &THEMES,
            None,
            None,
            Some(Traditional),
        ),
        (
            "the default for an unlisted pane theme",
            &LISTED,
            Some(Manuscript),
            Some(Modern),
            Some(Modern),
        ),
        (
            "the first theme for an unlisted default",
            &LISTED,
            None,
            Some(Manuscript),
            Some(Traditional),
        ),
        (
            "the first theme for both unlisted",
            &LISTED,
            Some(Manuscript),
            Some(Manuscript),
            Some(Traditional),
        ),
    ];
    for (name, themes, pane, fallback, shown) in rows {
        for shows_page in [true, false] {
            let control = state(themes, pane, fallback, shows_page);
            assert_eq!(
                control.shown, shown,
                "{name}, showing a page {shows_page}, the control must show {shown:?}"
            );
            assert_eq!(
                control.themes, themes,
                "{name}: the control lists every theme"
            );
        }
    }
    let empty = state(&[], Some(Modern), Some(Modern), true);
    assert_eq!(
        empty.shown, None,
        "with no theme listed the control must show none"
    );
}

/// TS2. The control is enabled exactly while the active pane shows a page and core lists a
/// theme, whichever theme it shows.
#[test]
fn the_control_is_enabled_exactly_while_the_pane_shows_a_page() {
    let rows: [(&str, &'static [PreviewTheme], bool, bool); 4] = [
        ("a pane showing a page", &THEMES, true, true),
        ("a pane showing no page", &THEMES, false, false),
        ("a page with no theme listed", &[], true, false),
        ("no page and no theme listed", &[], false, false),
    ];
    for (name, themes, shows_page, enabled) in rows {
        for (pane, fallback) in [
            (Some(Modern), Some(Modern)),
            (None, Some(Manuscript)),
            (None, None),
        ] {
            let control = state(themes, pane, fallback, shows_page);
            assert_eq!(
                control.enabled,
                enabled,
                "over {name}, with pane theme {pane:?} and default {fallback:?}, the control \
                 must be {}",
                if enabled { "enabled" } else { "disabled" }
            );
        }
    }
}
