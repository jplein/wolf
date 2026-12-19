//! The active range's page tests: each runs a fixture of wolf-core's `tests/testdata/active-range/`
//! in a preview web view built by the app's own constructor, and asserts that `check` finds no
//! violation of specs/markdown-stylesheet.md#active-range in the page's readings.
//!
//! A fixture's page is the app's, loaded as the stylesheet's DOM tests load theirs, and the
//! script run in it is the fixture's `scenario_script`: it installs `ACTIVE_RANGE_SCRIPT`, runs
//! the fixture's steps, activating, resizing, scrolling, swapping the body and deactivating, and
//! reads the page before the first and after each. `check` judges each reading against the
//! hidden units, the slot and the page rules for the steps the fixture declares, and each step's
//! premise against the viewport, so a viewport that does not set up a step's case fails rather
//! than passing it unjudged.
//!
//! The page's root is capped narrower than the cage's viewport, as an edit-in-place page's root
//! is by default, so its auto side margins put the content column right of the root's padding,
//! and `slot()`'s left edge is judged in the document's coordinates rather than the root's. A
//! page whose content column starts within the root's padding fails as a premise.
//!
//! No app runs. Each fixture runs in a cage of its own, through the stylesheet DOM tests'
//! payload, `preview_dom::measure_page_payload`. Nothing is captured or OCRed.
//!
//! | ID | Test |
//! | --- | --- |
//! | AG1 | [`active_range_fixtures_hold_in_the_dom_under_cage`] |

use wolf_core::markdown::active_range_metrics::{check, Fixture};
use wolf_gnome::editor_inset::{column_cap, EDITOR_PADDING_PX};

use super::preview_dom::{cage_reading, fixture_page};
use super::*;

/// The cell width the capped root's `MAX_GRID_COLS` columns are measured in, which makes the
/// root narrower than the cage's viewport.
const CAPPED_CELL_W: f64 = 8.0;

/// wolf-core's active-range fixtures, the directory every fixture is read from.
fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../wolf-core/tests/testdata/active-range")
}

/// Runs `fixture`'s scenario in its own cage and returns why `check` does not pass the readings,
/// if it does not: its violations, or the error that left it judging nothing, with the readings.
fn fixture_failure(test: &str, fixture: &str) -> Option<String> {
    let source_path = fixture_dir().join(format!("{fixture}.markdown"));
    let (text, page, base) =
        fixture_page(test, &source_path, column_cap(false, CAPPED_CELL_W), None);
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
                "{fixture}.markdown: check could not judge the payload's readings: {e}\n{readings}"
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
        "{test} {fixture} readings: viewport {} tall; column left {column_left:?}; scrollY before \
         {} and after each step {scrolls:?}; {} violation(s)",
        read["before"]["innerHeight"],
        read["before"]["scrollY"],
        violations.len()
    );
    if column_left.is_none_or(|left| left < EDITOR_PADDING_PX + 1.0) {
        return Some(format!(
            "{fixture}.markdown: premise: the content column's left edge reads {column_left:?} in \
             the document, within the root's {EDITOR_PADDING_PX} px padding and 1 px, so the \
             capped root carries no left margin and the page cannot tell a document coordinate \
             from one read against the root"
        ));
    }
    if violations.is_empty() {
        return None;
    }
    let listed: Vec<String> = violations.iter().map(ToString::to_string).collect();
    Some(format!(
        "WebKitGTK's page of {fixture}.markdown breaks the active range's rules, each line a \
         rule's anchor, the step and what it read against what the rule wants:\n{}",
        listed.join("\n")
    ))
}

/// AG1. Every fixture of wolf-core's active-range directory, each in a cage of its own, keeps
/// every rule of the active range at every step, so a new fixture is run with no test written
/// for it. Each fixture's lines are collected before the one assertion, so a red names every
/// fixture that fails.
#[test]
fn active_range_fixtures_hold_in_the_dom_under_cage() {
    const TEST: &str = "active_range_fixtures_hold_in_the_dom_under_cage";
    let dir = fixture_dir();
    let mut stems: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{TEST}: failed to list {}: {e}", dir.display()))
        .map(|entry| {
            entry
                .unwrap_or_else(|e| panic!("{TEST}: failed to read {}: {e}", dir.display()))
                .path()
        })
        .filter(|path| path.extension().is_some_and(|ext| ext == "markdown"))
        .map(|path| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_else(|| panic!("{TEST}: {} has no UTF-8 stem", path.display()))
                .to_string()
        })
        .collect();
    stems.sort();
    assert!(
        !stems.is_empty(),
        "{TEST}: premise: {} holds no `.markdown` fixture, so this test would run none",
        dir.display()
    );

    let failures: Vec<String> = stems
        .iter()
        .filter_map(|stem| fixture_failure(TEST, stem))
        .collect();
    assert!(
        failures.is_empty(),
        "{TEST}: {} of the {} fixture(s) {stems:?} fail in WebKitGTK:\n\n{}",
        failures.len(),
        stems.len(),
        failures.join("\n\n")
    );
}
