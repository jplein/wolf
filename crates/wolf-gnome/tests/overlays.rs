//! Tests for the pure seams behind the transient overlays: `wolf_gnome::overlay_list`'s
//! scroll rule, which keeps a selected row in view, and `wolf_gnome::picker::picker_rows`,
//! the file picker's rows. A guard over the picker's source holds it to the bounded ranker.
//!
//! Pure: no display, no Neovim and no compositor. Whether the list applies the scroll rule
//! when the selection moves is `smoke_headless/editor.rs`'s scroll smoke.

use std::path::{Path, PathBuf};

use wolf_core::FileEntry;
use wolf_gnome::overlay_list::scroll_to_show;
use wolf_gnome::picker::{picker_rows, PICKER_MAX_ROWS};

/// One row's height in the scroll table, in pixels: the picker's selected row as
/// `smoke_headless/preview_picker.rs` measured it.
const ROW_H: f64 = 34.0;

/// The view's height in the scroll table, in pixels: ten rows and a part, so a row can sit
/// flush with the bottom edge or cross it.
const PAGE: f64 = 348.0;

/// How many entries the ranking fixture holds; the premise is that it exceeds
/// [`PICKER_MAX_ROWS`].
const N_ENTRIES: usize = 1000;

/// `scroll_to_show` moves the view by the least scroll that shows the whole row, and not at
/// all when the row is already whole in view.
#[test]
fn scroll_to_show_moves_a_row_into_view_by_the_least_scroll() {
    // (case, row top, view value, expected scroll value)
    let cases: [(&str, f64, f64, Option<f64>); 6] = [
        ("a row in view", 34.0, 0.0, None),
        ("a row flush with the bottom edge", 314.0, 0.0, None),
        (
            "a row one part past the bottom edge",
            340.0,
            0.0,
            Some(26.0),
        ),
        ("a row far below the view", 680.0, 0.0, Some(366.0)),
        ("a row above the view", 34.0, 200.0, Some(34.0)),
        ("a row flush with the top edge", 200.0, 200.0, None),
    ];
    for (case, top, value, expected) in cases {
        let bottom = top + ROW_H;
        let got = scroll_to_show(top, bottom, value, PAGE);
        assert_eq!(
            got, expected,
            "{case}: the row spans {top}..{bottom} in a view {PAGE} tall scrolled to {value}. \
             Expected {expected:?}: None leaves the view where it is, and Some(v) scrolls it to \
             v. A Some where None is expected scrolls a row that is already whole in view; a \
             None where a Some is expected leaves the row partly or wholly out of view; a \
             different Some scrolls by more or less than brings the row's near edge to the \
             view's edge"
        );
    }
}

/// The ranking fixture: `f0000.md` … `f0999.md`, none in the MRU, passed in DESCENDING order
/// so that input order and rank order differ.
fn descending_entries() -> Vec<FileEntry> {
    (0..N_ENTRIES)
        .rev()
        .map(|i| {
            let display = format!("f{i:04}.md");
            FileEntry {
                path: PathBuf::from(format!("/proj/{display}")),
                display,
                mru_rank: None,
            }
        })
        .collect()
}

/// The displays of `rows`, in order.
fn displays(rows: &[FileEntry]) -> Vec<String> {
    rows.iter().map(|row| row.display.clone()).collect()
}

/// The file picker's rows are the bounded ranker's best [`PICKER_MAX_ROWS`], best first.
///
/// For the query `f` every entry scores alike and has the same length, so the rank falls to
/// the display, and the best rows are `f0000.md` upward. For the empty query no entry is in
/// the MRU, so the rank keeps the input's order, and the best rows are the input's first,
/// `f0999.md` downward.
#[test]
fn picker_rows_are_the_bounded_rankers_best_rows() {
    const {
        assert!(
            N_ENTRIES > PICKER_MAX_ROWS,
            "premise: the fixture's N_ENTRIES must exceed PICKER_MAX_ROWS, or a ranker that \
             keeps every match returns the same rows as one bounded to the best PICKER_MAX_ROWS"
        );
    }
    let entries = descending_entries();

    let ranked = picker_rows("f", &entries);
    assert_eq!(
        ranked.len(),
        PICKER_MAX_ROWS,
        "picker_rows(\"f\") returned {} rows of the {N_ENTRIES} that match, not PICKER_MAX_ROWS \
         = {PICKER_MAX_ROWS}. {N_ENTRIES} means every match was ranked and kept; fewer than \
         {PICKER_MAX_ROWS} means matches were dropped",
        ranked.len()
    );
    let want: Vec<String> = (0..PICKER_MAX_ROWS)
        .map(|i| format!("f{i:04}.md"))
        .collect();
    let got = displays(&ranked);
    assert_eq!(
        got, want,
        "picker_rows(\"f\") must give f0000.md upward, the display tiebreak's order. Rows from \
         f0999.md downward mean the input's order was kept unranked; any other order means \
         the rows are not the ranker's best"
    );

    let unranked = picker_rows("", &entries);
    assert_eq!(
        unranked.len(),
        PICKER_MAX_ROWS,
        "picker_rows(\"\") returned {} rows of {N_ENTRIES} entries, not PICKER_MAX_ROWS = \
         {PICKER_MAX_ROWS}. {N_ENTRIES} means the empty query kept every entry",
        unranked.len()
    );
    let want: Vec<String> = (0..PICKER_MAX_ROWS)
        .map(|i| format!("f{:04}.md", N_ENTRIES - 1 - i))
        .collect();
    let got = displays(&unranked);
    assert_eq!(
        got, want,
        "picker_rows(\"\") must give the input's first rows in its order, f0999.md downward, \
         since no entry is in the MRU. Rows from f0000.md upward mean the empty query was \
         sorted by display"
    );
}

/// The file picker's source, relative to this crate's root.
const PICKER_SOURCE: &str = "src/overlays/picker.rs";

/// The lines of [`PICKER_SOURCE`] that are code: every line but those whose text starts with
/// `//`, so a comment or a doc that names a ranker counts for nothing.
fn picker_code_lines() -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(PICKER_SOURCE);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "could not read {}: {e}. That path is CARGO_MANIFEST_DIR joined with \
             `{PICKER_SOURCE}`, so an error here means the picker moved, not that it ranks \
             differently",
            path.display()
        )
    });
    text.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .map(str::to_owned)
        .collect()
}

/// The file picker ranks with `wolf_core::rank_matches_top_n` and never with
/// `wolf_core::rank_matches`.
///
/// The two give the same rows (`crates/wolf-core/tests/rank_bounded.rs`), so no output of
/// [`picker_rows`] tells them apart, and only the source can. The scan reads the layout rustfmt
/// gives, in which a call is the name directly followed by `(`.
#[test]
fn picker_ranks_with_rank_matches_top_n_and_never_rank_matches() {
    let code = picker_code_lines();
    let unbounded: Vec<&String> = code
        .iter()
        .filter(|line| {
            line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .any(|word| word == "rank_matches")
        })
        .collect();
    assert!(
        unbounded.is_empty(),
        "{PICKER_SOURCE} names `rank_matches`, which sorts and clones every match on each \
         keystroke, on {unbounded:?}. The picker must rank with `rank_matches_top_n`"
    );
    assert!(
        code.iter().any(|line| line.contains("rank_matches_top_n(")),
        "{PICKER_SOURCE} calls no `rank_matches_top_n(` outside its comments: the picker's rows \
         do not come from the bounded ranker in this file, so the check that it never names \
         `rank_matches` checks nothing"
    );
}

/// An entry of the dotted-directory fixture: `display` under the root `/proj`.
fn entry(display: &str) -> FileEntry {
    FileEntry {
        path: PathBuf::from(format!("/proj/{display}")),
        display: display.to_owned(),
        mru_rank: None,
    }
}

/// The file picker lists files under directories whose names begin with a period, for the empty
/// query and for a query that names one.
#[test]
fn picker_rows_list_files_under_dotted_directories() {
    let entries = [
        entry(".circleci/config.yml"),
        entry(".buildkite/pipeline/README.md"),
        entry("src/main.rs"),
    ];

    let all = displays(&picker_rows("", &entries));
    for dotted in [".circleci/config.yml", ".buildkite/pipeline/README.md"] {
        assert!(
            all.iter().any(|display| display == dotted),
            "picker_rows(\"\") must list {dotted:?}, a file under a directory whose name begins \
             with a period; it gives {all:?}"
        );
    }

    let named = displays(&picker_rows("circleci", &entries));
    assert_eq!(
        named.first().map(String::as_str),
        Some(".circleci/config.yml"),
        "picker_rows(\"circleci\") must give .circleci/config.yml first; it gives {named:?}"
    );
}
