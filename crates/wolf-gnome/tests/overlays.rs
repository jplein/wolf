//! Tests for the pure seams behind the transient overlays: `wolf_gnome::overlay_list`'s
//! scroll rule, which keeps a selected row in view, `wolf_gnome::picker::picker_rows`, the
//! file picker's rows, and `wolf_gnome::palette::palette_rows`, the command palette's rows. A
//! guard over the picker's source holds it to the bounded ranker.
//!
//! Pure: no display, no Neovim and no compositor. Whether the list applies the scroll rule
//! when the selection moves is `smoke_headless/editor.rs`'s scroll smoke.

use std::path::{Path, PathBuf};

use wolf_core::{FileEntry, MruRanks, PaletteRow};
use wolf_gnome::overlay_list::scroll_to_show;
use wolf_gnome::palette::palette_rows;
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

    let ranked = picker_rows("f", &entries, &MruRanks::default());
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

    let unranked = picker_rows("", &entries, &MruRanks::default());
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

    let all = displays(&picker_rows("", &entries, &MruRanks::default()));
    for dotted in [".circleci/config.yml", ".buildkite/pipeline/README.md"] {
        assert!(
            all.iter().any(|display| display == dotted),
            "picker_rows(\"\") must list {dotted:?}, a file under a directory whose name begins \
             with a period; it gives {all:?}"
        );
    }

    let named = displays(&picker_rows("circleci", &entries, &MruRanks::default()));
    assert_eq!(
        named.first().map(String::as_str),
        Some(".circleci/config.yml"),
        "picker_rows(\"circleci\") must give .circleci/config.yml first; it gives {named:?}"
    );
}

/// The picker's fixture of recently-opened files: seven entries under `/proj`, three of them
/// ranked, with the ranks beside the entries.
fn recent_fixture() -> (Vec<FileEntry>, MruRanks) {
    let entries = [
        "crates/wolf-core/src/rank.rs",
        "crates/wolf-core/src/files.rs",
        "crates/wolf-macos/main.swift",
        "README.md",
        "docs/manual.md",
        "src/main.rs",
        "core/wolf-stuff.md",
    ]
    .map(entry)
    .to_vec();
    let ranks = MruRanks::new([(3, 0), (4, 1), (1, 2)]);
    (entries, ranks)
}

/// The file picker puts its recently-opened files first, by rank: for the empty query ahead
/// of every other file, and for a query ahead of a stronger match.
///
/// The fixture is `crates/wolf-core/tests/rank_bounded.rs`'s `mru_mixed_set`, and the rows are
/// the order its `ranks_order_*` tests assert, as displays. With no ranks the empty query keeps
/// the input's order, and `s` puts `src/main.rs` first and `docs/manual.md` last.
#[test]
fn picker_rows_put_recent_files_first_as_today() {
    let (entries, ranks) = recent_fixture();

    let all = displays(&picker_rows("", &entries, &ranks));
    let want = [
        "README.md",
        "docs/manual.md",
        "crates/wolf-core/src/files.rs",
        "crates/wolf-core/src/rank.rs",
        "crates/wolf-macos/main.swift",
        "src/main.rs",
        "core/wolf-stuff.md",
    ];
    assert_eq!(
        all, want,
        "picker_rows(\"\") must give the ranked README.md, docs/manual.md and files.rs first, \
         by rank, then the rest in the input's order. The input's order throughout is a picker \
         that ranks with no ranks"
    );

    let matched = displays(&picker_rows("s", &entries, &ranks));
    let want = [
        "docs/manual.md",
        "crates/wolf-core/src/files.rs",
        "src/main.rs",
        "crates/wolf-core/src/rank.rs",
        "crates/wolf-macos/main.swift",
        "core/wolf-stuff.md",
    ];
    assert_eq!(
        matched, want,
        "picker_rows(\"s\") must give the ranked docs/manual.md and files.rs first, by rank, \
         then the rest by score. src/main.rs first and docs/manual.md last is the order by score \
         alone"
    );
}

/// The displays of the leading `n` palette rows, in order.
fn leading_palette_displays(rows: &[PaletteRow], n: usize) -> Vec<String> {
    rows.iter().take(n).map(|row| row.display.clone()).collect()
}

/// The command palette puts its recently-run commands first, by rank: for the empty query
/// ahead of every other row, and for a query ahead of a stronger match.
///
/// `recent` lists Show Terminal… before New Terminal, the reverse of their registry order.
/// For `terminal`, Terminal matches at its start, and New Terminal and Kill Terminal… rank
/// ahead of Show Terminal… by text, so by text alone the order is Terminal, New Terminal, Kill
/// Terminal…, Show Terminal…: only the ranks put Show Terminal… first.
#[test]
fn palette_rows_put_recent_commands_first_as_today() {
    let recent = ["show_terminal".to_owned(), "new_terminal".to_owned()];

    let all = palette_rows(&[], &[], &recent, "", usize::MAX);
    let got = leading_palette_displays(&all, 3);
    assert_eq!(
        got,
        ["Show Terminal…", "New Terminal", "New Window"],
        "palette_rows(\"\") must lead with the recent Show Terminal… and New Terminal, by rank, \
         then the first row of the registry; New Window first is the registry's order with no \
         ranks"
    );

    let matched = palette_rows(&[], &[], &recent, "terminal", usize::MAX);
    let got = leading_palette_displays(&matched, 3);
    assert_eq!(
        got,
        ["Show Terminal…", "New Terminal", "Terminal"],
        "palette_rows(\"terminal\") must lead with the recent Show Terminal… and New Terminal, \
         by rank, then Terminal; Terminal, New Terminal, Kill Terminal… is the order by text \
         alone"
    );
}
