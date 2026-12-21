//! Tests of `wolf_core::markdown::active_range_metrics`: the active-range fixtures under
//! `testdata/active-range/` parse into steps, `check` refuses readings of a scenario other than
//! the fixture's, and it fails a watched word the page took out of the body.
//!
//! Pure: no Neovim and no web view. What a real page does under `ACTIVE_RANGE_SCRIPT` is the
//! front-ends' tests', which run these fixtures' scenarios and judge the readings with `check`
//! against specs/markdown-stylesheet.md#active-range.
//!
//! A fixture's present steps draw sample rows the checker composes. Source Code Pro has no glyph
//! for `ა` (U+10D0), which a CoreText probe of
//! `crates/wolf-core/src/markdown/assets/source-code-pro-upright.woff2` found, so a run of it is
//! drawn from a fallback face.
//!
//! | ID | Test |
//! | --- | --- |
//! | AR1 | [`every_fixture_parses_with_steps`] |
//! | AR2 | [`readings_of_other_steps_are_judged_by_no_rule`] |
//! | AR3 | [`the_present_steps_carry_a_wide_a_lacking_and_a_tab_row`] |
//! | AR4 | [`a_watched_word_stands_where_it_stood_before_the_first_step`] |

use std::path::{Path, PathBuf};

use serde_json::Value;
use wolf_core::markdown::active_range_metrics::{check, CheckError, Fixture, Rule};

/// The variable Bazel names the active-range fixtures' runfiles in, separated by spaces.
const FIXTURES_ENV: &str = "WOLF_TEST_ACTIVE_RANGE_FIXTURES";

/// Every `.markdown` fixture of `testdata/active-range/` as (file stem, text), sorted by stem, as
/// the front-ends' tests load them: under Bazel the runfiles [`FIXTURES_ENV`] lists, relative to
/// the test's working directory, else the directory beside `CARGO_MANIFEST_DIR`. Panics as a
/// premise when it finds none, so that no test over them passes on an empty read.
fn fixtures() -> Vec<(String, String)> {
    let paths: Vec<PathBuf> = match std::env::var(FIXTURES_ENV) {
        Ok(listed) if !listed.trim().is_empty() => {
            listed.split_whitespace().map(PathBuf::from).collect()
        }
        _ => {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata/active-range");
            std::fs::read_dir(&dir)
                .unwrap_or_else(|e| panic!("premise: failed to list {}: {e}", dir.display()))
                .map(|entry| {
                    entry
                        .unwrap_or_else(|e| {
                            panic!("premise: failed to read {}: {e}", dir.display())
                        })
                        .path()
                })
                .collect()
        }
    };
    let mut found: Vec<(String, String)> = paths
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "markdown"))
        .map(|path| {
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_else(|| panic!("premise: {} has no UTF-8 stem", path.display()))
                .to_string();
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("premise: failed to read {}: {e}", path.display()));
            (stem, text)
        })
        .collect();
    found.sort();
    assert!(
        !found.is_empty(),
        "premise: no `.markdown` fixture was read, from {FIXTURES_ENV} under Bazel or from \
         testdata/active-range/ under Cargo, so every test over the fixtures would pass on none"
    );
    found
}

/// A reading of a page with no unit, no list item, no watched word, no slot and no rows, in the
/// shape of the scenario script's reading.
const EMPTY_READING: &str = r#"{"scrollX":0,"scrollY":0,"innerHeight":600,"scrollMax":0,"column":{"left":0,"right":800},"background":"rgb(27, 27, 27)","slots":[],"reported":null,"units":[],"markers":[],"watched":[],"calls":[],"cell":null,"advance":8.4,"baseline":24,"bodyTop":0,"bodyColor":"rgb(212, 212, 212)","codeFace":{"family":"Source Code Pro, monospace","size":"14px"},"rows":null,"mutated":[],"cells":[],"origin":{"left":0,"top":0},"codeFaces":[],"unsettled":null}"#;

/// [`EMPTY_READING`] with each of `watched`, `(label, shown, total)`, standing in `total` places
/// of the body's text outside the slot, of which a box shows `shown`.
fn reading_watching(watched: &[(&str, u32, u32)]) -> String {
    let watched: Vec<String> = watched
        .iter()
        .map(|(label, shown, total)| {
            format!(r#"{{"label":"{label}","shown":{shown},"total":{total}}}"#)
        })
        .collect();
    EMPTY_READING.replacen(
        r#""watched":[]"#,
        &format!(r#""watched":[{}]"#, watched.join(",")),
        1,
    )
}

/// The spaces a tab takes at the default `tabstop`, which a sample row of the present steps holds
/// in one run.
const TAB_SPACES: &str = "        ";

/// AR1: every fixture parses, keeps its whole text as its source, and declares a step, so the
/// front-ends' tests run a scenario on each.
#[test]
fn every_fixture_parses_with_steps() {
    for (name, text) in fixtures() {
        let fixture = Fixture::parse(&text)
            .unwrap_or_else(|e| panic!("fixture {name}.markdown must parse, but parse said: {e}"));
        assert_eq!(
            fixture.source(),
            text.as_str(),
            "fixture {name}.markdown: source() must be the whole text, expectation block \
             included, since the front-ends render it whole; left is source(), right the file."
        );
        assert!(
            !fixture.steps().is_empty(),
            "fixture {name}.markdown parsed with no step, so its scenario would read the page \
             once and judge nothing that the page logic does."
        );
    }
}

/// AR2: readings that hold none of the fixture's steps are an error naming the steps declared
/// and read, never a pass, so a page that ran no scenario breaks no rule only by failing.
#[test]
fn readings_of_other_steps_are_judged_by_no_rule() {
    let fixture = Fixture::parse("Alpha.\n\n<!-- expect\nactivate Alpha 24\n-->\n")
        .unwrap_or_else(|e| panic!("premise: the one-step fixture must parse: {e}"));
    assert_eq!(
        fixture.steps().len(),
        1,
        "premise: the one-step fixture must declare one step, so readings of none differ from \
         it: it declares {:?}",
        fixture.steps()
    );
    let readings = format!(r#"{{"before":{EMPTY_READING},"steps":[]}}"#);
    let result = check(&fixture, &readings);
    assert!(
        matches!(&result, Err(CheckError::Steps { read, .. }) if read.is_empty()),
        "check of readings with no step, against a fixture declaring {:?}, gave {result:?}, not \
         Err(Steps) reading no step: Ok(_) means a page that ran no step passes every rule, and \
         another error means the readings were refused before their steps were compared.",
        fixture.steps()
    );
}

/// AR3: some line of the fixtures' present steps holds a wide character's run of two cells, a
/// run of a character the code face lacks and a run holding a tab's worth of spaces, so the
/// front-ends' tests judge a run's column past each on one row.
#[test]
fn the_present_steps_carry_a_wide_a_lacking_and_a_tab_row() {
    let mut presented = 0;
    let mut holding: Vec<String> = Vec::new();
    for (name, text) in fixtures() {
        let fixture = Fixture::parse(&text)
            .unwrap_or_else(|e| panic!("fixture {name}.markdown must parse, but parse said: {e}"));
        for p in fixture.presentations() {
            presented += 1;
            let p = serde_json::to_value(p).unwrap_or_else(|e| {
                panic!("a presentation of {name}.markdown does not serialize: {e}")
            });
            let lines = p["lines"].as_array().cloned().unwrap_or_default();
            for line in &lines {
                let runs = line.as_array().cloned().unwrap_or_default();
                let has = |want: &dyn Fn(&str, &Value) -> bool| {
                    runs.iter()
                        .any(|run| want(run["text"].as_str().unwrap_or_default(), run))
                };
                if has(&|text, run| text == "漢" && run["cells"] == 2)
                    && has(&|text, _| text == "ა")
                    && has(&|text, _| text.contains(TAB_SPACES))
                {
                    holding.push(format!("{name}.markdown: {line}"));
                }
            }
        }
    }
    assert!(
        !holding.is_empty(),
        "no line of the {presented} presentation(s) the fixtures' present steps compose holds, \
         together, a run `漢` of 2 cells, a run `ა` and a run holding {} spaces in a row, so no \
         front-end's test judges a run's column past a wide character, a fallback glyph and a \
         tab on one row",
        TAB_SPACES.len()
    );
}

/// AR4: a watched word stands in as many places at each step as before the first, so one the page
/// took out of the body, which no box shows, passes as neither hidden nor shown: outside the
/// range in force, where it must show, or inside it, where it must not.
#[test]
fn a_watched_word_stands_where_it_stood_before_the_first_step() {
    let fixture = Fixture::parse(
        "Alpha.\n\nBravo.\n\n<!-- expect\nwatch Alpha Bravo\nactivate Alpha 24\n-->\n",
    )
    .unwrap_or_else(|e| panic!("premise: the watching fixture must parse: {e}"));
    let step = fixture
        .steps()
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("premise: the watching fixture declares one step"));
    let before = reading_watching(&[("Alpha", 1, 1), ("Bravo", 1, 1)]);
    for (case, at_step, flagged) in [
        (
            "both kept, Alpha hidden in the range and Bravo shown outside it",
            [("Alpha", 0, 1), ("Bravo", 1, 1)],
            None,
        ),
        (
            "Bravo, outside the range, taken out of the body",
            [("Alpha", 0, 1), ("Bravo", 0, 0)],
            Some("Bravo"),
        ),
        (
            "Alpha, inside the range, taken out of the body",
            [("Alpha", 0, 0), ("Bravo", 1, 1)],
            Some("Alpha"),
        ),
    ] {
        let readings = format!(
            r#"{{"before":{before},"steps":[{{"step":{},"reading":{}}}]}}"#,
            Value::String(step.clone()),
            reading_watching(&at_step)
        );
        let violations = check(&fixture, &readings)
            .unwrap_or_else(|e| panic!("{case}: check must judge the readings, but said: {e}"));
        let named: Vec<&str> = ["Alpha", "Bravo"]
            .into_iter()
            .filter(|label| {
                violations.iter().any(|v| {
                    v.rule == Rule::HiddenUnits
                        && v.step == Some(0)
                        && v.detail.contains(&format!("watched word `{label}`"))
                })
            })
            .collect();
        assert_eq!(
            named,
            flagged.into_iter().collect::<Vec<_>>(),
            "{case}: the HiddenUnits violations of step 0 must name exactly the watched word \
             taken out of the body; left is the words they name, among the violations \
             {violations:?}. A word missing on the left passes as both shown and hidden; one \
             extra on the left fails a word that stood where it stood"
        );
    }
}
