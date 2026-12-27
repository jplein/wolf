//! The active range's page tests: each runs a fixture of wolf-core's `tests/testdata/active-range/`
//! in a preview web view built by the app's own constructor, and asserts that `check` finds no
//! violation of specs/edit-in-place-page.md#active-range in the page's readings.
//!
//! A fixture's page is the app's, loaded as the stylesheet's DOM tests load theirs, and the
//! script run in it is the fixture's `scenario_script`: it installs `ACTIVE_RANGE_SCRIPT`, runs
//! the fixture's steps and reads the page before the first and after each. `check` judges each
//! reading against the hidden units, the slot and the page rules for the steps the fixture
//! declares, and each step's premise against the viewport, so a viewport that does not set up a
//! step's case fails rather than passing it unjudged.
//!
//! The page's root is capped narrower than the cage's viewport, as an edit-in-place page's root
//! is by default, so its auto side margins put the content column right of the root's padding,
//! and `slot()`'s left edge is judged in the document's coordinates rather than the root's. A
//! page whose content column starts within the root's padding fails as a premise.
//!
//! [`CELL_FIXTURE`] also runs on a full-width root, whose content column starts at the root's
//! padding, so the cell's columns are judged against a column as wide as the cage allows. There a
//! content column that starts past the root's padding and 1 px fails as a premise.
//!
//! AG1 and AG2 run on a page in Traditional. AG3 runs what both run on a page in Modern, and AG4
//! on one in Manuscript, each page as `preview_page` composes it in that theme.
//!
//! No app runs. Each fixture runs in a cage of its own, through the stylesheet DOM tests'
//! payload, `preview_dom::measure_page_payload`. Nothing is captured or OCRed.
//!
//! | ID | Test |
//! | --- | --- |
//! | AG1 | [`active_range_fixtures_hold_in_the_dom_under_cage`] |
//! | AG2 | [`in_place_cell_metrics_hold_full_width_under_cage`] |
//! | AG3 | [`active_range_fixtures_hold_in_modern_under_cage`] |
//! | AG4 | [`active_range_fixtures_hold_in_manuscript_under_cage`] |

use wolf_core::markdown::active_range_metrics::{check, Fixture};
use wolf_core::markdown::PreviewTheme;
use wolf_gnome::editor_inset::{column_cap, EDITOR_PADDING_PX};

use super::preview_dom::{cage_reading, fixture_page_in};
use super::*;

/// The cell width the capped root's `MAX_GRID_COLS` columns are measured in, which makes the
/// root narrower than the cage's viewport.
const CAPPED_CELL_W: f64 = 8.0;

/// The stem of the fixture whose steps judge the cell, run on a full-width root too.
const CELL_FIXTURE: &str = "cell";

/// wolf-core's active-range fixtures, the directory every fixture is read from.
fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../wolf-core/tests/testdata/active-range")
}

/// Runs `fixture`'s scenario in its own cage, on a page in `theme`, on a capped root or with
/// `full_width` on a full-width one, and returns why `check` does not pass the readings, if it
/// does not: its violations, or the error that left it judging nothing, with the readings, or
/// the premise on where the content column starts that the root breaks.
fn fixture_failure(
    test: &str,
    theme: PreviewTheme,
    fixture: &str,
    full_width: bool,
) -> Option<String> {
    let source_path = fixture_dir().join(format!("{fixture}.markdown"));
    let (text, page, base) = fixture_page_in(
        theme,
        test,
        &source_path,
        column_cap(full_width, CAPPED_CELL_W),
        None,
    );
    let parsed = Fixture::parse(&text)
        .unwrap_or_else(|e| panic!("{test}: {fixture}.markdown does not parse: {e}"));
    let readings = cage_reading(
        test,
        &format!("{fixture}.markdown"),
        &page,
        &base,
        &parsed.scenario_script(),
    );
    let violations = match check(&parsed, &readings) {
        Ok(violations) => violations,
        Err(e) => {
            return Some(format!(
                "{fixture}.markdown in {theme:?}, full width {full_width}: check could not judge \
                 the payload's readings: {e}\n{readings}"
            ))
        }
    };

    let read: serde_json::Value = serde_json::from_str(&readings)
        .unwrap_or_else(|e| panic!("{test}: the readings check took are not JSON: {e}"));
    let scrolls: Vec<String> = read["steps"]
        .as_array()
        .map(|steps| {
            steps
                .iter()
                .map(|step| step["reading"]["scrollY"].to_string())
                .collect()
        })
        .unwrap_or_default();
    let column_left = read["before"]["column"]["left"].as_f64();
    eprintln!(
        "{test} {fixture} readings in {theme:?}, full width {full_width}: viewport {} tall; \
         column left {column_left:?}; scrollY before {} and after each step {scrolls:?}; {} \
         violation(s)",
        read["before"]["innerHeight"],
        read["before"]["scrollY"],
        violations.len()
    );
    if full_width && column_left.is_none_or(|left| left >= EDITOR_PADDING_PX + 1.0) {
        return Some(format!(
            "{fixture}.markdown in {theme:?}, full width {full_width}: premise: the content \
             column's left edge reads {column_left:?} in the document on a full-width root, \
             wants it within the root's {EDITOR_PADDING_PX} px padding and 1 px"
        ));
    }
    if !full_width && column_left.is_none_or(|left| left < EDITOR_PADDING_PX + 1.0) {
        return Some(format!(
            "{fixture}.markdown in {theme:?}, full width {full_width}: premise: the content \
             column's left edge reads {column_left:?} in the document, within the root's \
             {EDITOR_PADDING_PX} px padding and 1 px, so the capped root carries no left margin \
             and the page cannot tell a document coordinate from one read against the root"
        ));
    }
    if violations.is_empty() {
        return None;
    }
    let listed: Vec<String> = violations.iter().map(ToString::to_string).collect();
    Some(format!(
        "WebKitGTK's page of {fixture}.markdown in {theme:?}, full width {full_width}, breaks \
         the active range's rules, each line a rule's anchor, the step and what it read against \
         what the rule wants:\n{}",
        listed.join("\n")
    ))
}

/// The stem of every fixture of wolf-core's active-range directory, sorted. Panics as a premise
/// when it finds none, so that no test over them passes on an empty read.
fn fixture_stems(test: &str) -> Vec<String> {
    let dir = fixture_dir();
    let mut stems: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{test}: failed to list {}: {e}", dir.display()))
        .map(|entry| {
            entry
                .unwrap_or_else(|e| panic!("{test}: failed to read {}: {e}", dir.display()))
                .path()
        })
        .filter(|path| path.extension().is_some_and(|ext| ext == "markdown"))
        .map(|path| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_else(|| panic!("{test}: {} has no UTF-8 stem", path.display()))
                .to_string()
        })
        .collect();
    stems.sort();
    assert!(
        !stems.is_empty(),
        "{test}: premise: {} holds no `.markdown` fixture, so this test would run none",
        dir.display()
    );
    stems
}

/// AG1. Every fixture of wolf-core's active-range directory, each in a cage of its own, keeps
/// every rule of the active range at every step, so a new fixture is run with no test written
/// for it. Each fixture's lines are collected before the one assertion, so a red names every
/// fixture that fails.
#[test]
fn active_range_fixtures_hold_in_the_dom_under_cage() {
    const TEST: &str = "active_range_fixtures_hold_in_the_dom_under_cage";
    let stems = fixture_stems(TEST);
    let failures: Vec<String> = stems
        .iter()
        .filter_map(|stem| fixture_failure(TEST, PreviewTheme::Traditional, stem, false))
        .collect();
    assert!(
        failures.is_empty(),
        "{TEST}: {} of the {} fixture(s) {stems:?} fail in WebKitGTK:\n\n{}",
        failures.len(),
        stems.len(),
        failures.join("\n\n")
    );
}

/// Every fixture of wolf-core's active-range directory on a capped root, and [`CELL_FIXTURE`] on
/// a full-width one, each in a cage of its own on a page in `theme`, every failure collected
/// before the one assertion, naming `test`.
fn assert_fixtures_hold_in(test: &str, theme: PreviewTheme) {
    let stems = fixture_stems(test);
    let failures: Vec<String> = stems
        .iter()
        .filter_map(|stem| fixture_failure(test, theme, stem, false))
        .chain(fixture_failure(test, theme, CELL_FIXTURE, true))
        .collect();
    assert!(
        failures.is_empty(),
        "{test}: {} of the {} run(s), each fixture of {stems:?} capped and {CELL_FIXTURE} full \
         width, fail in WebKitGTK in {theme:?}:\n\n{}",
        failures.len(),
        stems.len() + 1,
        failures.join("\n\n")
    );
}

/// AG3. AG1 and AG2 on a page in Modern: every fixture keeps every rule of the active range at
/// every step, `cell.markdown` on a full-width root too, so the page logic holds under Modern's
/// sheets.
#[test]
fn active_range_fixtures_hold_in_modern_under_cage() {
    assert_fixtures_hold_in(
        "active_range_fixtures_hold_in_modern_under_cage",
        PreviewTheme::Modern,
    );
}

/// AG4. AG1 and AG2 on a page in Manuscript, whose rows are set in its own face and size and
/// whose cell is its own line tall.
#[test]
fn active_range_fixtures_hold_in_manuscript_under_cage() {
    assert_fixtures_hold_in(
        "active_range_fixtures_hold_in_manuscript_under_cage",
        PreviewTheme::Manuscript,
    );
}

/// AG2. [`CELL_FIXTURE`] on a full-width root keeps every rule of the active range at every
/// step, the cell's among them, so the columns `metrics()` answers are judged on a content column
/// that starts at the root's padding as well as on AG1's capped one.
#[test]
fn in_place_cell_metrics_hold_full_width_under_cage() {
    const TEST: &str = "in_place_cell_metrics_hold_full_width_under_cage";
    let failure = fixture_failure(TEST, PreviewTheme::Traditional, CELL_FIXTURE, true);
    assert!(
        failure.is_none(),
        "{TEST}: {CELL_FIXTURE}.markdown fails in WebKitGTK on a full-width root:\n\n{}",
        failure.unwrap_or_default()
    );
}
