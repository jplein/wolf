//! Tests of `wolf_core::markdown::active_range_metrics`: the active-range fixtures under
//! `testdata/active-range/` parse into steps, `check` refuses readings of a scenario other than
//! the fixture's, and it fails a watched word the page took out of the body.
//!
//! Pure: no Neovim and no web view. What a real page does under `ACTIVE_RANGE_SCRIPT` is the
//! front-ends' tests', which run these fixtures' scenarios and judge the readings with `check`
//! against specs/edit-in-place-page.md#active-range.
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
//! | AR5 | [`a_paint_step_parses_only_with_needles_that_occur_and_count_their_units`] |
//! | AR6 | [`check_judges_the_painted_ranges_against_the_string`] |
//! | AR7 | [`the_page_logics_swap_parses_once_into_one_fragment`] |

use std::path::{Path, PathBuf};

use serde_json::Value;
use wolf_core::markdown::active_range::ACTIVE_RANGE_SCRIPT;
use wolf_core::markdown::active_range_metrics::{check, CheckError, Fixture, Rule};
use wolf_core::markdown::unit_table;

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

/// A reading of a page with no unit, no list item, no footnote label, no watched word, no slot and
/// no rows, in the shape of the scenario script's reading.
const EMPTY_READING: &str = r#"{"scrollX":0,"scrollY":0,"innerHeight":600,"scrollMax":0,"column":{"left":0,"right":800},"background":"rgb(27, 27, 27)","slots":[],"reported":null,"units":[],"markers":[],"labels":[],"watched":[],"calls":[],"cell":null,"advance":8.4,"baseline":24,"bodyTop":0,"bodyColor":"rgb(212, 212, 212)","codeFace":{"family":"Source Code Pro, monospace","size":"14px"},"rows":null,"mutated":[],"cells":[],"origin":{"left":0,"top":0},"codeFaces":[],"unsettled":null}"#;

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

/// A fixture of two paragraphs whose expectation block presents the first and then runs `paint`,
/// the step's words given.
fn painting_fixture(paint: &str) -> String {
    format!("Alpha bravo.\n\nCharlie delta.\n\n<!-- expect\npresent Alpha 1\npaint {paint}\n-->\n")
}

/// AR5: a paint step's needle must occur in the text outside the expectation block, and its
/// expected texts must number the page ranges each occurrence maps to, so a fixture cannot declare
/// a case the page is never asked to paint, or one whose cut across units it misstates.
#[test]
fn a_paint_step_parses_only_with_needles_that_occur_and_count_their_units() {
    let good = painting_fixture(r"bravo.\n\nCharlie=bravo.|Charlie");
    let parsed = Fixture::parse(&good).unwrap_or_else(|e| {
        panic!(
            "a paint step whose needle runs across two units and names both their texts must \
             parse, but parse said: {e}"
        )
    });
    assert_eq!(
        parsed.steps().len(),
        2,
        "the fixture declares a present and a paint step, and parsed into {:?}",
        parsed.steps()
    );

    let nowhere = painting_fixture("zulu");
    match Fixture::parse(&nowhere) {
        Ok(fixture) => panic!(
            "a paint step whose needle `zulu` occurs nowhere in the text parsed, into {:?}: its \
             case would paint nothing and pass",
            fixture.steps()
        ),
        Err(e) => assert!(
            e.contains("zulu"),
            "a paint step whose needle `zulu` occurs nowhere must fail naming it; parse said: {e}"
        ),
    }

    let needle = r"bravo.\n\nCharlie";
    let fewer = painting_fixture(&format!("{needle}=bravo."));
    match Fixture::parse(&fewer) {
        Ok(fixture) => panic!(
            "a paint step whose needle `{needle}` covers two units, with one expected text, parsed, \
             into {:?}: the page range of the second unit would be judged against no text",
            fixture.steps()
        ),
        Err(e) => assert!(
            e.contains(needle) || e.contains("bravo.\n\nCharlie"),
            "a paint step whose expected texts number fewer than its page ranges must fail naming \
             its needle `{needle}`; parse said: {e}"
        ),
    }
}

/// The unit, as `F-L`, that holds line `line` of `text`.
fn unit_holding(text: &str, line: u32) -> String {
    unit_table(text)
        .iter()
        .find(|unit| unit.first_line <= line && line <= unit.last_line)
        .map(|unit| format!("{}-{}", unit.first_line, unit.last_line))
        .unwrap_or_else(|| panic!("premise: no unit of the fixture holds line {line}"))
}

/// AR6: at each reading, `check` takes the registry's sets to be exactly what the latest paint
/// step's string paints on the body shown, less the units of the range in force, so readings
/// holding exactly those ranges break no painting rule and one more range breaks it once.
///
/// A reading lists in `painted` each highlight the registry holds under a name starting
/// `wolf-`, as `{"name", "priority", "ranges"}`, each range as `{"text", "unit", "live"}`: its
/// `toString()`, the `F-L` of the keyed carrier holding its start or `null`, and whether both its
/// boundary nodes are connected and in `document.body`. A paint step's reading also counts the
/// mutation records of the body under `paintMutations`.
#[test]
fn check_judges_the_painted_ranges_against_the_string() {
    let text = painting_fixture("delta current delta");
    let fixture = Fixture::parse(&text)
        .unwrap_or_else(|e| panic!("premise: the painting fixture must parse: {e}"));
    let [present, paint] = fixture.steps() else {
        panic!(
            "premise: the painting fixture declares a present and a paint step, and parsed into \
             {:?}",
            fixture.steps()
        );
    };
    let alpha = unit_holding(&text, 1);
    let charlie = unit_holding(&text, 3);
    let range =
        |text: &str, unit: &str| format!(r#"{{"text":"{text}","unit":"{unit}","live":true}}"#);
    assert!(
        EMPTY_READING.ends_with(r#""unsettled":null}"#),
        "premise: EMPTY_READING ends with its `unsettled` key, which the readings here extend"
    );
    let reading = |painted: &[(&str, u32, Vec<String>)], mutations: Option<u32>| {
        let sets: Vec<String> = painted
            .iter()
            .map(|(name, priority, ranges)| {
                format!(
                    r#"{{"name":"{name}","priority":{priority},"ranges":[{}]}}"#,
                    ranges.join(",")
                )
            })
            .collect();
        let count = mutations
            .map(|n| format!(r#","paintMutations":{n}"#))
            .unwrap_or_default();
        EMPTY_READING.replacen(
            r#""unsettled":null}"#,
            &format!(
                r#""unsettled":null,"painted":[{}]{count}}}"#,
                sets.join(",")
            ),
            1,
        )
    };
    let readings = |painted: &[(&str, u32, Vec<String>)]| {
        format!(
            r#"{{"before":{EMPTY_READING},"steps":[{{"step":{},"reading":{}}},{{"step":{},"reading":{}}}]}}"#,
            Value::String(present.clone()),
            reading(&[], None),
            Value::String(paint.clone()),
            reading(painted, Some(0)),
        )
    };
    let painting = |painted: &[(&str, u32, Vec<String>)]| -> Vec<String> {
        check(&fixture, &readings(painted))
            .unwrap_or_else(|e| panic!("check must judge the hand-built readings, but said: {e}"))
            .into_iter()
            .filter(|v| v.rule == Rule::Painting)
            .map(|v| format!("step {:?}: {}", v.step, v.detail))
            .collect()
    };

    let exact = [
        ("wolf-search", 0, vec![range("delta", &charlie)]),
        ("wolf-cur-search", 1, vec![range("delta", &charlie)]),
    ];
    let found = painting(&exact);
    assert!(
        found.is_empty(),
        "readings whose registry holds exactly the string's `delta` in unit {charlie}, in both \
         sets at their indices' priorities, must break no painting rule, and broke: {found:?}"
    );

    let extra = [
        (
            "wolf-search",
            0,
            vec![range("delta", &charlie), range("bravo", &alpha)],
        ),
        ("wolf-cur-search", 1, vec![range("delta", &charlie)]),
    ];
    let found = painting(&extra);
    assert_eq!(
        found.len(),
        1,
        "readings whose registry holds `bravo` in unit {alpha}, which the string does not paint and \
         the range in force hides, beside the string's ranges, must break the painting rule once, \
         at the paint step, and broke it {} times: {found:?}",
        found.len()
    );
    assert!(
        found[0].starts_with("step Some(1)"),
        "the extra range stands at the paint step's reading, step 1, and the painting rule \
         reported {found:?}"
    );
}

/// The page logic's `swap(html)` method, from its opening line to the next method's or the end of
/// the object that holds it.
fn swap_method() -> &'static str {
    let open = "swap(html) {";
    let starts: Vec<usize> = ACTIVE_RANGE_SCRIPT
        .match_indices(open)
        .map(|(at, _)| at)
        .collect();
    let [start] = starts.as_slice() else {
        panic!(
            "ACTIVE_RANGE_SCRIPT must define `{open}` once, as a method of window.__wolfInPlace, \
             and holds it {} times",
            starts.len()
        );
    };
    let rest = &ACTIVE_RANGE_SCRIPT[*start..];
    let mut end = rest.len();
    let mut at = rest.find('\n').unwrap_or(rest.len());
    while at < rest.len() {
        let line_end = rest[at + 1..].find('\n').map_or(rest.len(), |n| at + 1 + n);
        let line = &rest[at + 1..line_end];
        let method = line.starts_with("    ")
            && line[4..].starts_with(|c: char| c.is_ascii_alphabetic())
            && line.trim_end().ends_with(") {");
        if method || line.trim_end() == "  };" {
            end = at;
            break;
        }
        at = line_end;
    }
    &rest[..end]
}

/// AR7: the page logic's `swap(html)` parses the body once as a document, moves its children into
/// one fragment with a loop and commits it with one `replaceChildren`, never by spreading the
/// children as arguments, which a long body's thousands of nodes can make throw `RangeError`.
#[test]
fn the_page_logics_swap_parses_once_into_one_fragment() {
    let method = swap_method();
    let squeezed: String = method.chars().filter(|c| !c.is_whitespace()).collect();
    let missing: Vec<&str> = [
        "DOMParser",
        "parseFromString(",
        "'text/html'",
        "createDocumentFragment",
        "while(",
    ]
    .into_iter()
    .filter(|want| !squeezed.contains(want))
    .collect();
    assert!(
        missing.is_empty(),
        "swap(html) must parse the body with a DOMParser as 'text/html' and move its children \
         into one fragment in a while loop; it lacks {missing:?}:\n{method}"
    );
    let commits = squeezed.matches("replaceChildren(").count();
    assert_eq!(
        commits, 1,
        "swap(html) must commit the fragment with one replaceChildren, and holds {commits}:\n{method}"
    );
    let spread: Vec<&str> = [".apply(", "Array.from("]
        .into_iter()
        .filter(|hazard| squeezed.contains(hazard))
        .collect();
    assert!(
        spread.is_empty(),
        "swap(html) must not pass the children as arguments, which a long body can make throw \
         RangeError; it holds {spread:?}:\n{method}"
    );
}
