//! Tests of `wolf_core::markdown::active_range_metrics`: the active-range fixtures under
//! `testdata/active-range/` parse into steps, `check` refuses readings of a scenario other than
//! the fixture's, and it fails a watched word the page took out of the body, a footnote label off
//! its place in its note, and a reading short of the labels its fixture counts. It tests that a
//! present step parses only with its rows inside its range, that `check` judges each marker
//! of a match with no rendered text against the latest paint step's points, and that it judges a
//! `read` step's answer against the fixture's `raw` lines, and a `restyle` step's faces against
//! its premise. It tests that `check` judges the cell by the slot's first block's size and line
//! height, the columns from the slot's left edge and the rows by the body's lines, the slot's left
//! edge against where that block's text stood, a point in a row's indent against its first cell,
//! and the act a frame wrapped at other columns than its slot fits passes on. It tests that a
//! `lapse` step parses only after a present step that `waits`, and that `check` judges the strip
//! beside each row of a slot whose first block paints a background: where a row wants one, its
//! box and its colour, and that a block painting none wants none.
//!
//! Pure: no Neovim and no web view. What a real page does under `ACTIVE_RANGE_SCRIPT` is the
//! front-ends' tests', which run these fixtures' scenarios and judge the readings with `check`
//! against specs/edit-in-place-page.md#active-range.
//!
//! A fixture's present steps draw sample rows the checker composes. iA Writer Mono S has no glyph
//! for `ა` (U+10D0): `fc-query` of
//! `crates/wolf-core/src/markdown/assets/ia-writer-mono-s-regular.woff2` lists none, as
//! notes/build-recipes.md#whether-a-bundled-face-has-a-glyph runs it, so a run of it is drawn
//! from a fallback face.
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
//! | AR8 | [`a_shown_label_keeps_its_place_in_its_note`] |
//! | AR9 | [`a_reading_short_of_the_fixtures_labels_breaks_its_premise`] |
//! | AR10 | [`the_footnotes_word_takes_one_count_once`] |
//! | AR-R | [`a_present_step_parses_only_with_its_rows_inside_its_range`] |
//! | AR-M | [`check_judges_each_marker_against_the_paint_steps_points`] |
//! | RA1 | [`check_fails_a_read_answer_that_is_not_the_fixtures`] |
//! | AR11 | [`a_restyle_that_unloads_no_face_breaks_its_premise`] |
//! | AR12 | [`check_judges_the_cell_by_its_first_blocks_line_height`] |
//! | AR13 | [`check_judges_the_cells_width_by_the_advance_at_its_blocks_size`] |
//! | AR14 | [`check_judges_the_columns_from_the_slots_left_edge`] |
//! | AR15 | [`check_judges_the_rows_by_the_bodys_line_height`] |
//! | AR16 | [`check_judges_the_slots_left_edge_against_its_blocks_text`] |
//! | AR17 | [`a_point_in_a_rows_indent_wants_its_first_cell`] |
//! | AR18 | [`a_frame_wrapped_at_other_columns_passes_its_act_on`] |
//! | AR19 | [`a_lapse_parses_only_after_a_step_that_waits`] |
//! | AR20 | [`check_wants_a_strip_beside_each_row_whose_last_run_has_a_bg`] |
//! | AR21 | [`check_judges_a_strips_box_and_colour`] |
//! | AR22 | [`check_wants_no_strip_beside_a_block_that_paints_none`] |

use std::path::{Path, PathBuf};

use serde_json::Value;
use wolf_core::markdown::active_range::{ACTIVE_RANGE_SCRIPT, OVERSCAN_ROWS};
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
const EMPTY_READING: &str = r#"{"scrollX":0,"scrollY":0,"innerHeight":600,"scrollMax":0,"column":{"left":0,"right":800},"background":"rgb(27, 27, 27)","slots":[],"reported":null,"units":[],"markers":[],"labels":[],"watched":[],"calls":[],"cell":null,"advance":8.4,"baseline":24,"bodyTop":0,"bodyColor":"rgb(212, 212, 212)","codeFace":{"family":"iA Writer Mono S, monospace","size":"14px"},"rows":null,"mutated":[],"cells":[],"origin":{"left":0,"top":0},"codeFaces":[],"unsettled":null}"#;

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
/// `wolf-`, as `{"name", "priority", "ranges"}`, each range as `{"text", "unit", "onBody"}`: its
/// text, the `F-L` of the keyed carrier holding its start or `null`, and whether both its
/// boundary nodes are connected and in `document.body`. A paint step's reading also counts the
/// mutation records of the body under `paintMutations`.
#[test]
fn check_judges_the_painted_ranges_against_the_string() {
    let text = painting_fixture("delta");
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
        |text: &str, unit: &str| format!(r#"{{"text":"{text}","unit":"{unit}","onBody":true}}"#);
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

    let exact = [("wolf-search", 0, vec![range("delta", &charlie)])];
    let found = painting(&exact);
    assert!(
        found.is_empty(),
        "readings whose registry holds exactly the string's `delta` in unit {charlie}, in its \
         set at its index's priority, must break no painting rule, and broke: {found:?}"
    );

    let extra = [(
        "wolf-search",
        0,
        vec![range("delta", &charlie), range("bravo", &alpha)],
    )];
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

/// The page logic's `swap(html, version)` method, from its opening line to the next method's or
/// the end of the object that holds it.
fn swap_method() -> &'static str {
    let open = "swap(html, version) {";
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

/// AR7: the page logic's `swap(html, version)` parses the body once as a document, moves its
/// children into one fragment with a loop and commits it with one `replaceChildren`, never by
/// spreading the children as arguments, which a long body's thousands of nodes can make throw
/// `RangeError`.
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
        "swap(html, version) must parse the body with a DOMParser as 'text/html' and move its \
         children into one fragment in a while loop; it lacks {missing:?}:\n{method}"
    );
    let commits = squeezed.matches("replaceChildren(").count();
    assert_eq!(
        commits, 1,
        "swap(html, version) must commit the fragment with one replaceChildren, and holds \
         {commits}:\n{method}"
    );
    let spread: Vec<&str> = [".apply(", "Array.from("]
        .into_iter()
        .filter(|hazard| squeezed.contains(hazard))
        .collect();
    assert!(
        spread.is_empty(),
        "swap(html, version) must not pass the children as arguments, which a long body can make \
         throw RangeError; it holds {spread:?}:\n{method}"
    );
}

/// A fixture of a note of two paragraphs, a note that opens with a list and a note that holds no
/// block, cited from the paragraph above them, which counts their labels and whose steps hide the
/// first note's label, activate its later paragraph, activate the paragraph above the notes and
/// release the range.
const NOTES: &str = "\
Alpha cites a note,[^1] a list[^2] and nothing.[^3]

[^1]: Bravo opens the note.

    Charlie closes it.

[^2]: - Echo is the item

[^3]:

<!-- expect
footnotes 3
activate Bravo 48
activate Charlie 48
activate Alpha 72
deactivate
-->
";

/// A footnote definition's label as the scenario reads it: the unit of its definition's first tag
/// or `None`, whether it shows, its box, and the box its place is read against, each `[top,
/// bottom, left, right]` in the document or `None`.
type LabelRead<'a> = (Option<&'a str>, bool, Option<[f64; 4]>, Option<[f64; 4]>);

/// [`EMPTY_READING`] holding each of `labels` as a footnote definition's label.
fn reading_labelled(labels: &[LabelRead]) -> String {
    let rect = |r: Option<[f64; 4]>| {
        r.map_or(Value::Null, |[top, bottom, left, right]| {
            serde_json::json!({ "top": top, "bottom": bottom, "left": left, "right": right })
        })
    };
    let labels: Vec<Value> = labels
        .iter()
        .map(|&(first, shown, label, against)| {
            serde_json::json!({
                "first": first, "shown": shown, "rect": rect(label), "against": rect(against)
            })
        })
        .collect();
    EMPTY_READING.replacen(
        r#""labels":[]"#,
        &format!(r#""labels":{}"#, Value::Array(labels)),
        1,
    )
}

/// The scenario's readings of `fixture`: `before` before the first step and each of `steps` at
/// its step.
fn readings_of(fixture: &Fixture, before: &str, steps: &[String]) -> String {
    let steps: Vec<String> = fixture
        .steps()
        .iter()
        .zip(steps)
        .map(|(step, reading)| {
            format!(
                r#"{{"step":{},"reading":{reading}}}"#,
                Value::String(step.clone())
            )
        })
        .collect();
    format!(r#"{{"before":{before},"steps":[{}]}}"#, steps.join(","))
}

/// AR8: while a footnote definition's label shows, at every step but `deactivate`, it keeps the
/// place it had before the first step against its definition's first tag, or its definition, so a
/// label that moved down the page with its note passes, and one that leaves its paragraph's first
/// line, its line above a list or its empty note fails naming it, while after `deactivate` its box
/// alone is judged.
#[test]
fn a_shown_label_keeps_its_place_in_its_note() {
    let fixture = Fixture::parse(NOTES)
        .unwrap_or_else(|e| panic!("premise: the notes fixture must parse: {e}"));
    let (bravo_unit, echo_unit) = (unit_holding(NOTES, 3), unit_holding(NOTES, 7));
    let (bravo, echo) = (Some(bravo_unit.as_str()), Some(echo_unit.as_str()));
    // The first label floats beside its paragraph's first line, the second stands on a line of
    // its own above its item, and the third alone in its empty note.
    let floated = |top: f64| Some([top, top + 24.0, 20.0, 26.5]);
    let alone = |top: f64| Some([top + 1.0, top + 17.5, 20.0, 26.5]);
    let paragraph = |top: f64| Some([top, top + 24.0, 20.0, 740.0]);
    let item = |top: f64| Some([top + 24.0, top + 42.0, 52.0, 220.0]);
    let note = |top: f64| Some([top, top + 24.0, 20.0, 740.0]);
    let kept = |down: f64| {
        vec![
            (bravo, true, floated(48.0 + down), paragraph(48.0 + down)),
            (echo, true, alone(120.0 + down), item(120.0 + down)),
            (None, true, alone(192.0 + down), note(192.0 + down)),
        ]
    };
    // A slot of two lines in place of the first paragraph, or of three in place of the paragraph
    // above the notes, moves every note below it down a line.
    let in_place = vec![
        vec![(bravo, false, None, None), kept(24.0)[1], kept(24.0)[2]],
        kept(0.0),
        kept(24.0),
        kept(0.0),
    ];
    for (case, step, labels, flagged) in [
        (
            "every label in its place, moved down with its note under a slot above it",
            None,
            vec![],
            vec![],
        ),
        (
            "the first note's label on a line of its own above its paragraph while its later \
             paragraph is active",
            Some(1),
            vec![
                (bravo, true, alone(48.0), paragraph(72.0)),
                kept(24.0)[1],
                kept(24.0)[2],
            ],
            vec![(1, 0)],
        ),
        (
            "the second note's label floated beside its item while the first note's later \
             paragraph is active",
            Some(1),
            vec![
                kept(0.0)[0],
                (echo, true, floated(120.0), item(96.0)),
                kept(-24.0)[2],
            ],
            vec![(1, 1)],
        ),
        (
            "the second note's label left where it stood as its note moved down under a slot \
             above it",
            Some(2),
            vec![
                kept(24.0)[0],
                (echo, true, alone(120.0), item(144.0)),
                kept(24.0)[2],
            ],
            vec![(2, 1)],
        ),
        (
            "the empty note's label left where it stood as its note moved down under a slot \
             above it",
            Some(2),
            vec![
                kept(24.0)[0],
                kept(24.0)[1],
                (None, true, alone(192.0), note(216.0)),
            ],
            vec![(2, 2)],
        ),
        (
            "the first note's label on a line of its own after deactivate, judged by its box alone",
            Some(3),
            vec![
                (bravo, true, alone(48.0), paragraph(72.0)),
                kept(24.0)[1],
                kept(24.0)[2],
            ],
            vec![],
        ),
    ] {
        let mut at = in_place.clone();
        if let Some(step) = step {
            at[step] = labels;
        }
        let steps: Vec<String> = at
            .iter()
            .map(|labels| reading_labelled(labels.as_slice()))
            .collect();
        let readings = readings_of(&fixture, &reading_labelled(&kept(0.0)), &steps);
        let violations = check(&fixture, &readings)
            .unwrap_or_else(|e| panic!("{case}: check must judge the readings, but said: {e}"));
        let named: Vec<(usize, usize)> = violations
            .iter()
            .filter(|v| v.rule == Rule::HiddenUnits && v.detail.contains("out of its place"))
            .filter_map(|v| {
                let index = v
                    .detail
                    .strip_prefix("footnote label #")?
                    .split(',')
                    .next()?;
                Some((v.step?, index.parse().ok()?))
            })
            .collect();
        assert_eq!(
            named, flagged,
            "{case}: the (step, label) pairs the out-of-place violations name, left, must be those \
             the case moved off their place, right, among the violations {violations:?}. One \
             missing on the left passes a label off its place; one extra fails a label that kept it"
        );
    }
}

/// AR9: a fixture's `footnotes` count has `check` judge, before any step, that the reading holds
/// that many footnote labels, each shown, so a scenario that read none, one too many or a hidden
/// one fails as a premise rather than passing every step.
#[test]
fn a_reading_short_of_the_fixtures_labels_breaks_its_premise() {
    let fixture = Fixture::parse(NOTES)
        .unwrap_or_else(|e| panic!("premise: the notes fixture must parse: {e}"));
    let shown: LabelRead = (
        None,
        true,
        Some([48.0, 72.0, 20.0, 26.5]),
        Some([48.0, 72.0, 20.0, 740.0]),
    );
    let hidden: LabelRead = (None, false, None, None);
    for (case, labels, flagged) in [
        ("the three labels, each shown", vec![shown; 3], false),
        ("no label", vec![], true),
        ("one label too many", vec![shown; 4], true),
        (
            "the three labels, one hidden",
            vec![shown, hidden, shown],
            true,
        ),
    ] {
        let reading = reading_labelled(&labels);
        let steps = vec![reading.clone(); fixture.steps().len()];
        let violations = check(&fixture, &readings_of(&fixture, &reading, &steps))
            .unwrap_or_else(|e| panic!("{case}: check must judge the readings, but said: {e}"));
        let found = violations.iter().any(|v| {
            v.rule == Rule::Premise && v.step.is_none() && v.detail.contains("footnote label(s)")
        });
        assert_eq!(
            found, flagged,
            "{case}: whether a premise violation, left, names the reading's footnote labels \
             against the fixture's `footnotes 3`, among the violations {violations:?}"
        );
    }
}

/// AR10: `footnotes` takes one count above 0 and stands once in an expectation block, so a
/// fixture cannot declare a page of no footnote label, or declare its labels twice.
#[test]
fn the_footnotes_word_takes_one_count_once() {
    for (case, block, refused) in [
        ("a count of 2", "footnotes 2", false),
        ("a count of 0", "footnotes 0", true),
        ("a count given twice", "footnotes 1\nfootnotes 1", true),
    ] {
        let text = format!("Alpha.\n\n<!-- expect\n{block}\nactivate Alpha 24\n-->\n");
        match (Fixture::parse(&text), refused) {
            (Ok(_), false) => {}
            (Ok(fixture), true) => panic!(
                "`footnotes` with {case} parsed, into {:?}, so a fixture could count its page's \
                 labels as none, or twice",
                fixture.steps()
            ),
            (Err(e), false) => panic!("`footnotes` with {case} must parse, but parse said: {e}"),
            (Err(e), true) => assert!(
                e.contains("footnotes"),
                "`footnotes` with {case} must fail naming the word; parse said: {e}"
            ),
        }
    }
}

/// A fixture of two paragraphs whose expectation block presents the first with `words` after its
/// rows' place.
fn presenting_fixture(words: &str) -> String {
    format!("Alpha bravo.\n\nCharlie delta.\n\n<!-- expect\npresent Alpha {words}\n-->\n")
}

/// AR-R: a present step parses only when its cursor's row, its change and its search row lie in
/// its lines and at or below the anchor's first drawn row, its anchor lies below its rows and in
/// i32's bounds, its rows below the anchor fit a u32, a search premise gives a search row, and
/// `columns` gives a whole number after `version`, so no fixture composes a presentation whose
/// rows the page cannot hold, or whose grid's columns it cannot read.
#[test]
fn a_present_step_parses_only_with_its_rows_inside_its_range() {
    let control = presenting_fixture(
        "3 anchor -1 cursor 1 0 block change 1 search row 1 version 2 columns 40",
    );
    if let Err(e) = Fixture::parse(&control) {
        panic!(
            "premise: a present step whose cursor, change and search row lie on the first row \
             below its anchor, with `columns` after `version`, must parse, so each refusal below \
             is its own; parse said: {e}"
        );
    }
    let cases: [(&str, &str, &[&str]); 13] = [
        (
            "R1",
            "3 anchor -1 cursor 0 0 block",
            &["lies above the range"],
        ),
        ("R2", "2 cursor 2 0 block", &["is not below its lines"]),
        (
            "R3",
            "3 anchor -1 change 0",
            &["the change 0", "lies above the range"],
        ),
        (
            "R4",
            "2 change 2",
            &["the change 2", "is not below its lines"],
        ),
        ("R5", "4 lines 2 search row 2", &["the search row 2"]),
        ("R6", "3 anchor -1 search row 0", &["the search row 0"]),
        ("R7", "2 anchor 2", &["is not below its rows"]),
        ("R8", "2 anchor -3000000000", &["outside i32's bounds"]),
        ("R9", "4294967295 anchor -1", &["more than u32::MAX"]),
        ("R10", "2 search stays", &["gives no `search row`"]),
        ("R10", "2 search lacks", &["gives no `search row`"]),
        ("R11", "2 columns x", &["`columns`", "not a whole number"]),
        (
            "R12",
            "2 columns 3 version 2",
            &["`version`", "out of order"],
        ),
    ];
    let mut failures = Vec::new();
    for (case, words, needles) in cases {
        match Fixture::parse(&presenting_fixture(words)) {
            Ok(fixture) => failures.push(format!(
                "{case}, `present Alpha {words}`, parsed into {:?}",
                fixture.steps()
            )),
            Err(e) if !needles.iter().all(|needle| e.contains(needle)) => failures.push(format!(
                "{case}, `present Alpha {words}`, failed without {needles:?}: {e}"
            )),
            Err(_) => {}
        }
    }
    assert!(
        failures.is_empty(),
        "each present step below must fail to parse with an error holding its refusal's words; \
         one that parsed composes rows the page draws nowhere, or a search premise judged against \
         no row, and one that failed otherwise was refused by another check:\n{}",
        failures.join("\n")
    );
}

/// The fixture AR-M checks: a paragraph presented, then a paint of `foxtrot`, which lies only in
/// the second paragraph's link address, so its one point is unit 3-4 after `Charlie delta`.
const MARKED: &str = "Alpha bravo.\n\nCharlie [delta](#echo-foxtrot).\n\n<!-- expect\npresent Alpha 1\npaint foxtrot=\n-->\n";

/// AR-M: `check` judges each marker of a reading against the latest paint step's points, so a
/// marker standing at its point's caret, an em wide, in the point's background, in the one layer
/// the key's span holds, breaks no marker rule, and a missing marker or one 3 px off its caret
/// breaks it once, at the paint step.
///
/// A reading's `matchMarks` lists each `div.wolf-marks` as `{inKey, zIndex, pointerEvents}`,
/// each `div.wolf-mark` as `{at, inLayer, left, top, width, height, background}` and each point
/// of the latest paint step as `{at, caret, em, background}`, the caret read without the page
/// logic; `scrollWidth` is the document's.
#[test]
fn check_judges_each_marker_against_the_paint_steps_points() {
    let fixture = Fixture::parse(MARKED)
        .unwrap_or_else(|e| panic!("premise: the marked fixture must parse: {e}"));
    let [present, paint] = fixture.steps() else {
        panic!(
            "premise: the marked fixture declares a present and a paint step, and parsed into {:?}",
            fixture.steps()
        );
    };
    assert_eq!(
        unit_holding(MARKED, 3),
        "3-4",
        "premise: the link's paragraph is unit 3-4, which the point names"
    );
    assert!(
        EMPTY_READING.ends_with(r#""unsettled":null}"#),
        "premise: EMPTY_READING ends with its `unsettled` key, which the readings here extend"
    );
    let extend = |more: &str| {
        EMPTY_READING.replacen(
            r#""unsettled":null}"#,
            &format!(r#""unsettled":null,"scrollWidth":800{more}}}"#),
            1,
        )
    };
    let point = r#"{"at":"3-4 13","caret":{"left":100,"top":30,"height":22},"em":16,"background":"rgb(1, 2, 3)"}"#;
    let layer = r#"{"inKey":true,"zIndex":"-1","pointerEvents":"none"}"#;
    let marker = |left: u32| {
        format!(
            r#"{{"at":"3-4 13","inLayer":true,"left":{left},"top":30,"width":16,"height":22,"background":"rgb(1, 2, 3)"}}"#
        )
    };
    let marks = |layers: &str, placed: &str| -> Vec<String> {
        let painted = extend(&format!(
            r#","painted":[],"paintMutations":0,"matchMarks":{{"layers":[{layers}],"placed":[{placed}],"points":[{point}]}}"#
        ));
        let readings = format!(
            r#"{{"before":{},"steps":[{{"step":{},"reading":{}}},{{"step":{},"reading":{painted}}}]}}"#,
            extend(""),
            Value::String(present.clone()),
            extend(""),
            Value::String(paint.clone()),
        );
        check(&fixture, &readings)
            .unwrap_or_else(|e| panic!("check must judge the hand-built readings, but said: {e}"))
            .into_iter()
            .filter(|v| v.rule == Rule::Marks)
            .map(|v| format!("step {:?}: {}", v.step, v.detail))
            .collect()
    };

    let found = marks(layer, &marker(100));
    assert!(
        found.is_empty(),
        "a reading whose one marker stands at `3-4 13`'s caret (100, 30, 22 tall), 16 px wide as \
         its em, in its background, in one layer of the key's span below the text, must break no \
         marker rule, and broke: {found:?}"
    );
    for (case, layers, placed) in [
        ("no marker and no layer", "", String::new()),
        (
            "the marker at left 103 against the caret's 100",
            layer,
            marker(103),
        ),
    ] {
        let found = marks(layers, &placed);
        assert!(
            found.len() == 1 && found[0].starts_with("step Some(1)"),
            "a reading with {case} at the paint step, step 1, must break the marker rule once \
             there, and broke it {} time(s): {found:?}",
            found.len()
        );
    }
}

/// The fixture RA1 checks: a paragraph, the raw-markup block `<div>bravo</div>`, whose page shows
/// the one node `bravo` at the start of a line, and a `read` step.
const READ: &str = "Alpha.\n\n<div>bravo</div>\n\n<!-- expect\nraw bravo l:bravo\nread\n-->\n";

/// RA1: `check` judges a `read` step's answer against the fixture's `raw` lines, so a reading
/// whose answer holds the block's declared node breaks no rule of
/// specs/raw-markup-text.md, and one whose answer lacks it breaks
/// specs/raw-markup-text.md#what-the-page-reads at the read step.
///
/// A `read` step's reading holds `read`, the string the page's `read(q, 1)` answered for the
/// step's first question, or `null`.
#[test]
fn check_fails_a_read_answer_that_is_not_the_fixtures() {
    let fixture = Fixture::parse(READ)
        .unwrap_or_else(|e| panic!("premise: the read fixture must parse: {e}"));
    let [read] = fixture.steps() else {
        panic!(
            "premise: the read fixture declares one step, read, and parsed into {:?}",
            fixture.steps()
        );
    };
    let block = unit_holding(READ, 3);
    assert_eq!(
        block, "3-4",
        "premise: the raw-markup block is unit 3-4, which the answers name"
    );
    let raw_rules = |nodes: &str| -> Vec<String> {
        let answer = format!(r#"{{"version":1,"blocks":[[3,4,[{nodes}]]]}}"#);
        let reading = EMPTY_READING.replacen(
            r#""unsettled":null}"#,
            &format!(r#""unsettled":null,"read":{}}}"#, Value::String(answer)),
            1,
        );
        let readings = format!(
            r#"{{"before":{EMPTY_READING},"steps":[{{"step":{},"reading":{reading}}}]}}"#,
            Value::String(read.clone()),
        );
        check(&fixture, &readings)
            .unwrap_or_else(|e| panic!("check must judge the hand-built readings, but said: {e}"))
            .into_iter()
            .map(|v| v.to_string())
            .filter(|line| line.contains("raw-markup-text.md"))
            .collect()
    };

    let found = raw_rules(r#"["bravo",true,false]"#);
    assert!(
        found.is_empty(),
        "a read answer holding exactly the declared node of block {block}, bravo starting a line, \
         must break no rule of raw-markup-text.md, and broke: {found:?}"
    );
    let found = raw_rules("");
    assert!(
        found
            .iter()
            .any(|line| line.contains("raw-markup-text.md#what-the-page-reads")),
        "a read answer whose block {block} lacks its declared node bravo must break \
         raw-markup-text.md#what-the-page-reads; the lines naming that spec were {found:?}, and \
         none means check never judged the answer"
    );
}

/// The fixture AR11 checks: a paragraph, a code block and a `restyle` step.
const RESTYLE: &str = "Alpha.\n\n```text\ncode\n```\n\n<!-- expect\nrestyle\n-->\n";

/// [`EMPTY_READING`] holding a `restyle` step's faces, each a (face, load status) pair, read
/// before its style joined the page and after it left.
fn reading_restyled(before: &[(&str, &str)], after: &[(&str, &str)]) -> String {
    let faces = |faces: &[(&str, &str)]| -> Value {
        faces
            .iter()
            .map(|&(face, status)| serde_json::json!({ "face": face, "status": status }))
            .collect()
    };
    let restyled = serde_json::json!({ "before": faces(before), "after": faces(after) });
    EMPTY_READING.replacen(
        r#""unsettled":null}"#,
        &format!(r#""unsettled":null,"restyled":{restyled}}}"#),
        1,
    )
}

/// AR11: a `restyle` step's reading breaks its premise unless a face that read `loaded` before
/// its style joined the page reads `unloaded` after the style left, so a page whose engine
/// rebuilt no face fails as a premise rather than passing the step's cell unjudged.
#[test]
fn a_restyle_that_unloads_no_face_breaks_its_premise() {
    let fixture = Fixture::parse(RESTYLE)
        .unwrap_or_else(|e| panic!("premise: the restyle fixture must parse: {e}"));
    let loaded = ("iA Writer Mono S italic 400", "loaded");
    let unloaded = ("iA Writer Mono S italic 400", "unloaded");
    for (case, reading, flagged) in [
        (
            "a face loaded before and unloaded after",
            reading_restyled(&[loaded], &[unloaded]),
            false,
        ),
        (
            "a face loaded before and after",
            reading_restyled(&[loaded], &[loaded]),
            true,
        ),
        (
            "a face unloaded before and after",
            reading_restyled(&[unloaded], &[unloaded]),
            true,
        ),
        ("no face read", EMPTY_READING.to_string(), true),
    ] {
        let violations = check(&fixture, &readings_of(&fixture, EMPTY_READING, &[reading]))
            .unwrap_or_else(|e| panic!("{case}: check must judge the readings, but said: {e}"));
        let found = violations
            .iter()
            .any(|v| v.rule == Rule::Premise && v.step == Some(0) && v.detail.contains("restyle"));
        assert_eq!(
            found, flagged,
            "{case}: whether a premise violation at the restyle step names the restyle, left, \
             among the violations {violations:?}"
        );
    }
}

/// [`EMPTY_READING`] with each of `fields`' keys set to its value.
fn reading_over(fields: Value) -> Value {
    let mut reading: Value = serde_json::from_str(EMPTY_READING)
        .unwrap_or_else(|e| panic!("premise: EMPTY_READING must be JSON: {e}"));
    let (Some(into), Some(from)) = (reading.as_object_mut(), fields.as_object()) else {
        panic!("premise: EMPTY_READING and the fields set over it must be JSON objects");
    };
    for (key, value) in from {
        into.insert(key.clone(), value.clone());
    }
    reading
}

/// The right edge of the content column of the hand-built readings of AR12 to AR18, whose left
/// edge is 0.
const COLUMN_RIGHT: f64 = 960.0;

/// The viewport's height in the hand-built readings of AR12 to AR18.
const INNER_HEIGHT: f64 = 600.0;

/// The body's line height in the hand-built readings, and a paragraph's.
const BODY_LINE: f64 = 24.0;

/// A heading's line height in the hand-built readings.
const HEADING_LINE: f64 = 48.0;

/// The code face's advance at the body's 16 px in the hand-built readings.
const BODY_ADVANCE: f64 = 9.6;

/// The code face's advance at a heading's 32 px in the hand-built readings.
const HEADING_ADVANCE: f64 = 19.2;

/// The rows of `line` px that cover [`INNER_HEIGHT`], plus the overscan.
fn rows_of(line: f64) -> f64 {
    (INNER_HEIGHT / line).ceil() + f64::from(OVERSCAN_ROWS)
}

/// `metrics()`'s answer of a cell `width` by `height` and a grid of `columns` by `rows`.
fn cell_json(width: f64, height: f64, columns: u32, rows: f64) -> Value {
    serde_json::json!({ "width": width, "height": height, "columns": columns, "rows": rows })
}

/// A tag the scenario reads: the element `tag` of `unit`, laid out from `top` to `bottom` across
/// the column or hidden with `None`, its block's computed `size` and `line`, and a `text` of
/// `null`, which a caller sets to where the block's text starts in the document.
fn tag_json(unit: &str, tag: &str, laid: Option<[f64; 2]>, size: &str, line: f64) -> Value {
    let rect = laid.map(|[top, bottom]| {
        serde_json::json!({ "top": top, "bottom": bottom, "left": 0.0, "right": COLUMN_RIGHT })
    });
    serde_json::json!({
        "unit": unit, "kind": "element", "tag": tag, "displayed": laid.is_some(), "rect": rect,
        "size": size, "line": line, "text": Value::Null,
    })
}

/// A slot from `top` to `bottom` whose left edge is `left` and right edge the column's, standing
/// after the tag of `before` and before that of `after`, as `"slots"` and `"reported"` read it.
fn slot_fields(top: f64, bottom: f64, left: f64, place: [Option<&str>; 2], empty: bool) -> Value {
    serde_json::json!({
        "slots": [{
            "top": top, "bottom": bottom, "left": left, "right": COLUMN_RIGHT,
            "background": "rgb(27, 27, 27)", "empty": empty,
            "place": { "before": place[0], "after": place[1], "holder": Value::Null },
        }],
        "reported": { "top": top, "left": left, "width": COLUMN_RIGHT - left, "height": bottom - top },
    })
}

/// The details of the violations of `rule` at step `step` whose detail starts with `prefix`.
fn flagged(
    fixture: &Fixture,
    readings: &str,
    rule: Rule,
    step: usize,
    prefix: &str,
) -> Vec<String> {
    check(fixture, readings)
        .unwrap_or_else(|e| panic!("check must judge the hand-built readings, but said: {e}"))
        .into_iter()
        .filter(|v| v.rule == rule && v.step == Some(step) && v.detail.starts_with(prefix))
        .map(|v| v.detail)
        .collect()
}

/// The fixture AR12 to AR16 check: a heading, a paragraph and a paragraph after it, and one
/// step activating the unit of `label`'s line behind a slot `height` px tall.
fn geometry_fixture(label: &str, height: u32) -> (Fixture, String) {
    let text = format!(
        "# Alpha heading\n\nBravo paragraph.\n\nCharlie paragraph.\n\n<!-- expect\nactivate \
         {label} {height}\n-->\n"
    );
    let fixture = Fixture::parse(&text)
        .unwrap_or_else(|e| panic!("premise: the geometry fixture must parse: {e}"));
    (fixture, text)
}

/// Readings of a [`geometry_fixture`] whose step activates the unit holding line `line`: before
/// the step the heading, 32 px on lines of [`HEADING_LINE`], and the two paragraphs, 16 px on
/// lines of [`BODY_LINE`], laid out with nothing active, the heading's and the first paragraph's
/// text at the column's left edge and the second paragraph's first line indented 24 px; at the
/// step that unit hidden behind a slot `height` px tall from `left`, and `metrics()` answering
/// `cell`. Every reading measured the code face's advance at 16 and 32 px.
fn geometry_readings(fixture: &Fixture, text: &str, line: u32, left: f64, cell: Value) -> String {
    let units = [
        (
            unit_holding(text, 1),
            "h1",
            [0.0, 48.0],
            "32px",
            HEADING_LINE,
            0.0,
        ),
        (
            unit_holding(text, 3),
            "p",
            [72.0, 96.0],
            "16px",
            BODY_LINE,
            0.0,
        ),
        (
            unit_holding(text, 5),
            "p",
            [120.0, 144.0],
            "16px",
            BODY_LINE,
            24.0,
        ),
    ];
    let active = unit_holding(text, line);
    let at = units
        .iter()
        .position(|unit| unit.0 == active)
        .unwrap_or_else(|| panic!("premise: the unit {active} is one of the fixture's blocks"));
    let height = match fixture.steps() {
        [step] => step
            .split_whitespace()
            .last()
            .and_then(|word| word.parse::<f64>().ok())
            .unwrap_or_else(|| panic!("premise: the step {step:?} ends with its height")),
        steps => panic!("premise: the geometry fixture declares one step, and holds {steps:?}"),
    };
    let measured = serde_json::json!({
        "column": { "left": 0.0, "right": COLUMN_RIGHT },
        "innerHeight": INNER_HEIGHT,
        "advance": BODY_ADVANCE,
        "baseline": BODY_LINE,
        "bodySize": "16px",
        "bodyLine": BODY_LINE,
        "advances": { "16px": BODY_ADVANCE, "32px": HEADING_ADVANCE },
    });
    let tags = |hidden: Option<usize>| -> Vec<Value> {
        units
            .iter()
            .enumerate()
            .map(|(k, (unit, tag, laid, size, line, text))| {
                let shown = (hidden != Some(k)).then_some(*laid);
                let mut tag = tag_json(unit, tag, shown, size, *line);
                if shown.is_some() {
                    tag["text"] = serde_json::json!(text);
                }
                tag
            })
            .collect()
    };
    let mut before = reading_over(measured.clone());
    before["units"] = Value::Array(tags(None));
    before["cell"] = cell_json(BODY_ADVANCE, BODY_LINE, 100, rows_of(BODY_LINE));
    let mut step = reading_over(measured);
    step["units"] = Value::Array(tags(Some(at)));
    step["cell"] = cell;
    let top = units[at].2[0];
    let place = [
        at.checked_sub(1).map(|k| units[k].0.as_str()),
        Some(active.as_str()),
    ];
    for (key, value) in slot_fields(top, top + height, left, place, true)
        .as_object()
        .into_iter()
        .flatten()
    {
        step[key] = value.clone();
    }
    readings_of(fixture, &before.to_string(), &[step.to_string()])
}

/// AR12: with a slot standing, `check` judges the cell's height against the line height of the
/// slot's first block as previewed, so a heading's slot whose cell is one body line tall breaks
/// `Cell`, and one whose cell is as tall as the heading's line does not.
#[test]
fn check_judges_the_cell_by_its_first_blocks_line_height() {
    let (fixture, text) = geometry_fixture("Alpha", 48);
    for (case, height, want) in [
        ("one body line tall", BODY_LINE, true),
        ("the heading's line tall", HEADING_LINE, false),
    ] {
        let cell = cell_json(HEADING_ADVANCE, height, 50, rows_of(BODY_LINE));
        let readings = geometry_readings(&fixture, &text, 1, 0.0, cell);
        let found = flagged(&fixture, &readings, Rule::Cell, 0, "the cell's height");
        assert_eq!(
            !found.is_empty(),
            want,
            "a cell {height} px tall, {case}, with the heading's slot standing, its tag reading \
             lines of {HEADING_LINE} px and the body's {BODY_LINE} px: left is whether `Cell` \
             flags the cell's height at the step, right whether it must; the details flagged \
             are {found:?}"
        );
    }
}

/// AR13: with a slot standing, `check` judges the cell's width against the code face's advance
/// at the font size of the slot's first block, as the reading's probe measured it, so a heading's
/// slot whose cell is the body size's advance wide breaks `Cell`, and one whose cell is the
/// heading size's advance wide does not.
#[test]
fn check_judges_the_cells_width_by_the_advance_at_its_blocks_size() {
    let (fixture, text) = geometry_fixture("Alpha", 48);
    for (case, width, columns, want) in [
        ("the advance at the body's 16px", BODY_ADVANCE, 100, true),
        (
            "the advance at the heading's 32px",
            HEADING_ADVANCE,
            50,
            false,
        ),
    ] {
        let cell = cell_json(width, HEADING_LINE, columns, rows_of(BODY_LINE));
        let readings = geometry_readings(&fixture, &text, 1, 0.0, cell);
        let found = flagged(&fixture, &readings, Rule::Cell, 0, "the cell's width");
        assert_eq!(
            !found.is_empty(),
            want,
            "a cell {width} px wide, {case}, with the heading's slot standing, its tag reading \
             32px, and the reading's advances {BODY_ADVANCE} at 16px and {HEADING_ADVANCE} at \
             32px: left is whether `Cell` flags the cell's width at the step, right whether it \
             must; the details flagged are {found:?}"
        );
    }
}

/// AR14: with a slot standing, `check` judges the columns `metrics()` answers against the whole
/// cells between the slot's left edge and the content column's right edge, so a slot from 24 px
/// whose grid holds the whole column's cells breaks `Cell`, and one holding the cells right of its
/// left edge does not.
#[test]
fn check_judges_the_columns_from_the_slots_left_edge() {
    let (fixture, text) = geometry_fixture("Charlie", 24);
    let left = 24.0;
    for (case, columns, want) in [
        ("the whole column's cells", 100, true),
        ("the cells right of the slot's left edge", 97, false),
    ] {
        let cell = cell_json(BODY_ADVANCE, BODY_LINE, columns, rows_of(BODY_LINE));
        let readings = geometry_readings(&fixture, &text, 5, left, cell);
        let found = flagged(&fixture, &readings, Rule::Cell, 0, "the columns");
        assert_eq!(
            !found.is_empty(),
            want,
            "{columns} columns, {case}, of {BODY_ADVANCE} px, for a slot from {left} px in a \
             column from 0 to {COLUMN_RIGHT} px: left is whether `Cell` flags the columns at the \
             step, right whether it must; the details flagged are {found:?}"
        );
    }
}

/// AR15: `check` judges the rows `metrics()` answers in the body's line height whatever the cell,
/// so a heading's slot whose grid counts the viewport in the heading's lines breaks `Cell`, and
/// one counting it in the body's does not.
#[test]
fn check_judges_the_rows_by_the_bodys_line_height() {
    let (fixture, text) = geometry_fixture("Alpha", 48);
    for (case, rows, want) in [
        ("the heading's lines", rows_of(HEADING_LINE), true),
        ("the body's lines", rows_of(BODY_LINE), false),
    ] {
        let cell = cell_json(HEADING_ADVANCE, HEADING_LINE, 50, rows);
        let readings = geometry_readings(&fixture, &text, 1, 0.0, cell);
        let found = flagged(&fixture, &readings, Rule::Cell, 0, "the rows");
        assert_eq!(
            !found.is_empty(),
            want,
            "{rows} rows, {INNER_HEIGHT} px counted in {case} plus {OVERSCAN_ROWS}, for a cell \
             {HEADING_LINE} px tall and a body of {BODY_LINE} px lines: left is whether `Cell` \
             flags the rows at the step, right whether it must; the details flagged are {found:?}"
        );
    }
}

/// AR16: `check` judges the slot's left edge against where its first block's text stood in the
/// reading before with nothing active, so a slot at the column's left edge in place of a
/// paragraph whose first line was indented 24 px breaks `Slot`, and one 24 px in does not.
#[test]
fn check_judges_the_slots_left_edge_against_its_blocks_text() {
    let (fixture, text) = geometry_fixture("Charlie", 24);
    for (case, left, columns, want) in [
        ("the column's left edge", 0.0, 100, true),
        ("where the paragraph's text stood", 24.0, 97, false),
    ] {
        let cell = cell_json(BODY_ADVANCE, BODY_LINE, columns, rows_of(BODY_LINE));
        let readings = geometry_readings(&fixture, &text, 5, left, cell);
        let found = flagged(&fixture, &readings, Rule::Slot, 0, "the slot's left edge");
        assert_eq!(
            !found.is_empty(),
            want,
            "a slot from {left} px, {case}, in place of a paragraph whose text stood 24 px into \
             the column before the step: left is whether `Slot` flags the slot's left edge at \
             the step, right whether it must; the details flagged are {found:?}"
        );
    }
}

/// The fixture AR17 checks: two paragraphs, the first presented with a cursor and then hit in
/// its first row's indent.
const INDENTED: &str =
    "Alpha bravo.\n\nCharlie delta.\n\n<!-- expect\npresent Alpha 1 cursor 0 0 block\nhit indent 0\n-->\n";

/// AR17: a `hit indent` step wants `hit()` to answer the first cell of its row for a point left
/// of the slot, so an answer of the row's second cell breaks `Hit` and one of its first does
/// not, and a slot that stands less than a pixel right of the column breaks its premise.
///
/// A `hit indent` step's reading records under `hit` the slot's left edge less the column's, as
/// `indent`.
#[test]
fn a_point_in_a_rows_indent_wants_its_first_cell() {
    let fixture = Fixture::parse(INDENTED)
        .unwrap_or_else(|e| panic!("premise: the indented fixture must parse: {e}"));
    let (alpha, charlie) = (unit_holding(INDENTED, 1), unit_holding(INDENTED, 3));
    let (first, last) = alpha
        .split_once('-')
        .unwrap_or_else(|| panic!("premise: the unit {alpha} is `F-L`"));
    let left = 24.0;
    let tags = |shown: bool| {
        Value::Array(vec![
            tag_json(&alpha, "p", shown.then_some([0.0, 24.0]), "16px", BODY_LINE),
            tag_json(&charlie, "p", Some([48.0, 72.0]), "16px", BODY_LINE),
        ])
    };
    let measured = serde_json::json!({
        "column": { "left": 0.0, "right": COLUMN_RIGHT },
        "cell": cell_json(BODY_ADVANCE, BODY_LINE, 97, rows_of(BODY_LINE)),
        "advance": BODY_ADVANCE,
        "bodySize": "16px",
        "bodyLine": BODY_LINE,
        "advances": { "16px": BODY_ADVANCE },
    });
    let mut before = reading_over(measured.clone());
    before["units"] = tags(true);
    let mut presented = reading_over(measured);
    presented["units"] = tags(false);
    for (key, value) in slot_fields(0.0, 24.0, left, [None, Some(&alpha)], false)
        .as_object()
        .into_iter()
        .flatten()
    {
        presented[key] = value.clone();
    }
    let judged = |col: u32, indent: f64| {
        let answer = format!(
            r#"{{"frame":{{"version":1,"first":{first},"last":{last}}},"cell":{{"row":0,"col":{col}}}}}"#
        );
        let mut hit = presented.clone();
        hit["hit"] = serde_json::json!({
            "x": left / 2.0, "y": BODY_LINE / 2.0, "between": Value::Null, "answer": answer,
            "rootLeft": 0.0, "rootRight": COLUMN_RIGHT, "innerWidth": COLUMN_RIGHT,
            "indent": indent,
        });
        let readings = readings_of(
            &fixture,
            &before.to_string(),
            &[presented.to_string(), hit.to_string()],
        );
        (
            flagged(&fixture, &readings, Rule::Hit, 1, ""),
            flagged(&fixture, &readings, Rule::Premise, 1, ""),
        )
    };
    for (case, col, indent, hit_wanted, premise_wanted) in [
        ("the row's first cell", 0, left, Some(false), false),
        ("the row's second cell", 1, left, Some(true), false),
        (
            "the first cell, the slot standing at the column's edge",
            0,
            0.0,
            None,
            true,
        ),
    ] {
        let (hits, premises) = judged(col, indent);
        if let Some(want) = hit_wanted {
            assert_eq!(
                !hits.is_empty(),
                want,
                "a point in row 0's indent answered column {col}, {case}, with the slot {indent} px \
                 right of the column: left is whether `Hit` flags the hit step, right whether it \
                 must; the details flagged are {hits:?}"
            );
        }
        assert_eq!(
            !premises.is_empty(),
            premise_wanted,
            "a point in row 0's indent answered column {col}, {case}, with the slot {indent} px \
             right of the column: left is whether `Premise` flags the hit step, right whether it \
             must; the details flagged are {premises:?}"
        );
    }
}

/// The fixture AR18 checks: two paragraphs, the first presented with a cursor in a grid of one
/// column, then in two rows with the cursor on the second, answering a scroll.
const CARRIED: &str = "Alpha bravo.\n\nCharlie delta.\n\n<!-- expect\npresent Alpha 1 cursor 0 0 \
                       block columns 1\npresent Alpha 2 cursor 1 0 block scrolled\n-->\n";

/// AR18: a presentation that acted and was wrapped at other columns than `metrics()` answers
/// passes its act on, so the next presentation, answering a scroll with the act of the one
/// before, follows the cursor: with its second row below the viewport, a page that held its
/// scroll breaks `PageRules`, and one that scrolled the row into view does not.
#[test]
fn a_frame_wrapped_at_other_columns_passes_its_act_on() {
    let fixture = Fixture::parse(CARRIED)
        .unwrap_or_else(|e| panic!("premise: the carried fixture must parse: {e}"));
    let (alpha, charlie) = (unit_holding(CARRIED, 1), unit_holding(CARRIED, 3));
    let top = 1000.0;
    let tags = |shown: bool| {
        Value::Array(vec![
            tag_json(
                &alpha,
                "p",
                shown.then_some([top, top + BODY_LINE]),
                "16px",
                BODY_LINE,
            ),
            tag_json(
                &charlie,
                "p",
                Some([top + 2.0 * BODY_LINE, top + 3.0 * BODY_LINE]),
                "16px",
                BODY_LINE,
            ),
        ])
    };
    let measured = serde_json::json!({
        "column": { "left": 0.0, "right": COLUMN_RIGHT },
        "innerHeight": INNER_HEIGHT,
        "scrollMax": 2000.0,
        "cell": cell_json(BODY_ADVANCE, BODY_LINE, 100, rows_of(BODY_LINE)),
        "advance": BODY_ADVANCE,
        "bodySize": "16px",
        "bodyLine": BODY_LINE,
        "advances": { "16px": BODY_ADVANCE },
    });
    let mut before = reading_over(measured.clone());
    before["units"] = tags(true);
    let presented = |rows: f64, scroll: f64| {
        let mut reading = reading_over(measured.clone());
        reading["units"] = tags(false);
        reading["scrollY"] = serde_json::json!(scroll);
        let slot = slot_fields(
            top,
            top + rows * BODY_LINE,
            0.0,
            [None, Some(&alpha)],
            false,
        );
        for (key, value) in slot.as_object().into_iter().flatten() {
            reading[key] = value.clone();
        }
        reading.to_string()
    };
    // The first presentation follows its cursor's row to the viewport's bottom.
    let first = top + BODY_LINE - INNER_HEIGHT;
    let follows = top + 2.0 * BODY_LINE - INNER_HEIGHT;
    for (case, scroll, want) in [
        ("held where the first left it", first, true),
        ("scrolled to the cursor's row", follows, false),
    ] {
        let readings = readings_of(
            &fixture,
            &before.to_string(),
            &[presented(1.0, first), presented(2.0, scroll)],
        );
        let found = flagged(&fixture, &readings, Rule::PageRules, 1, "scrollY reads");
        assert_eq!(
            !found.is_empty(),
            want,
            "the second presentation's scrollY {scroll}, {case}, after a first wrapped at 1 \
             column where metrics() answered 100, its cursor's row {}..{} below the viewport \
             {first}..{}: left is whether `PageRules` flags its scroll, right whether it must; \
             the details flagged are {found:?}",
            top + BODY_LINE,
            top + 2.0 * BODY_LINE,
            first + INNER_HEIGHT
        );
    }
}

/// A fixture of two paragraphs whose expectation block runs `steps`, one step a line.
fn stepping_fixture(steps: &str) -> String {
    format!("Alpha bravo.\n\nCharlie delta.\n\n<!-- expect\n{steps}\n-->\n")
}

/// AR19: `columns grid` parses on a present step, and `lapse` parses only right after a present
/// step that `waits`, which parses only with `columns` and without `whole`, so no fixture waits
/// for the page to draw a presentation it never declared held back, or declares one held that
/// the hold's rule never holds (specs/edit-in-place-page.md#page-rules). A refusal must name the
/// word it refuses and not call it unknown, so a grammar that lacks the word passes no case.
#[test]
fn a_lapse_parses_only_after_a_step_that_waits() {
    let accepted: [(&str, &str, usize); 2] = [
        ("A1", "present Alpha 1 cursor 0 0 block columns grid", 1),
        (
            "A2",
            "present Alpha 1 cursor 0 0 block columns grid\npresent Charlie 1 cursor 0 0 block \
             columns grid waits\nlapse",
            3,
        ),
    ];
    for (case, steps, count) in accepted {
        let fixture = Fixture::parse(&stepping_fixture(steps)).unwrap_or_else(|e| {
            panic!(
                "premise: {case}, the steps {steps:?}, must parse, so each refusal below is its \
                 own; parse said: {e}"
            )
        });
        assert_eq!(
            fixture.steps().len(),
            count,
            "{case}: the steps {steps:?} must parse into one step a line, so a `lapse` is a step \
             the scenario runs and reads; left is the steps parsed, {:?}, right the lines",
            fixture.steps()
        );
    }
    let present = "present Alpha 1 cursor 0 0 block columns grid";
    let waiting = "present Charlie 1 cursor 0 0 block columns grid waits";
    let cases: [(&str, String, &str); 5] = [
        ("L1", format!("lapse\n{present}"), "lapse"),
        ("L2", format!("{present}\nlapse"), "lapse"),
        ("L3", format!("{present}\n{waiting}\nlapse\nlapse"), "lapse"),
        (
            "W1",
            format!("{present}\npresent Charlie 1 cursor 0 0 block waits"),
            "waits",
        ),
        (
            "W2",
            format!("{present}\npresent Alpha 2 whole columns grid waits"),
            "waits",
        ),
    ];
    let mut failures = Vec::new();
    for (case, steps, word) in &cases {
        match Fixture::parse(&stepping_fixture(steps)) {
            Ok(fixture) => failures.push(format!(
                "{case}, the steps {steps:?}, parsed into {:?}",
                fixture.steps()
            )),
            Err(e) if !e.contains(word) || e.contains("unknown") => failures.push(format!(
                "{case}, the steps {steps:?}, failed without naming `{word}`, or calling it \
                 unknown: {e}"
            )),
            Err(_) => {}
        }
    }
    assert!(
        failures.is_empty(),
        "each of these steps must fail to parse with an error naming the word it refuses: L1 a \
         `lapse` first, L2 one after a present step with no `waits`, L3 one after a `lapse`, W1 \
         `waits` on a step with no `columns`, W2 `waits` on a step with `whole`. One that parsed \
         lets a fixture wait on, or declare held, a presentation the page draws at once; one that \
         failed otherwise was refused by another check, or by a grammar that lacks the word:\n{}",
        failures.join("\n")
    );
}

/// The fixture AR20 to AR22 check: a fenced code block on lines 1 to 3, then a paragraph, the
/// block presented in three rows.
const STRIPPED: &str = "```text\nAlpha code.\n```\n\nBravo paragraph.\n\n<!-- expect\npresent \
                        Alpha 3 cursor 0 0 block\n-->\n";

/// The code block's left border and padding in AR20 to AR22's readings, where its box starts at
/// the column's left edge, so its slot and its text stand this far right of that edge.
const CODE_SIDES: f64 = 24.0;

/// The code block's own computed background in AR20 to AR22's readings, which no run paints.
const CODE_BACKGROUND: &str = "rgb(44, 46, 51)";

/// The strips each of the three rows of AR20 to AR22.s slot holds, as the scenario reads them.
type RowStrips = [Vec<Value>; 3];

/// An alteration of a tag as the scenario reads it.
type Alteration = fn(&mut Value);

/// `#rrggbb` as the page computes a colour, `rgb(r, g, b)`; panics as a premise on any other text.
fn computed_rgb(hex: &str) -> String {
    let channel = |at: usize| {
        hex.strip_prefix('#')
            .filter(|digits| digits.len() == 6)
            .and_then(|digits| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok())
            .unwrap_or_else(|| panic!("premise: the run's bg {hex:?} must be #rrggbb"))
    };
    format!("rgb({}, {}, {})", channel(0), channel(2), channel(4))
}

/// The `bg` of the last run of row `k` of [`STRIPPED`]'s presentation, as `fixture` composes it,
/// computed as [`computed_rgb`] reads it, or `None` when that run has none.
fn last_run_bg(fixture: &Fixture, k: usize) -> Option<String> {
    let [p] = fixture.presentations()[..] else {
        panic!("premise: the stripped fixture composes one presentation");
    };
    let p = serde_json::to_value(p)
        .unwrap_or_else(|e| panic!("premise: the stripped presentation must serialize: {e}"));
    let line = p["lines"][k]
        .as_array()
        .unwrap_or_else(|| panic!("premise: the stripped presentation has a line {k}: {p}"));
    let tail = line
        .last()
        .unwrap_or_else(|| panic!("premise: line {k} of the stripped presentation has runs"));
    tail["bg"].as_str().map(computed_rgb)
}

/// A strip as the scenario reads it: its box in the document, from `top` to `bottom` and from
/// `left` to `right`, and its computed `background`.
fn strip_json(top: f64, bottom: f64, left: f64, right: f64, background: &str) -> Value {
    serde_json::json!({
        "rect": { "top": top, "bottom": bottom, "left": left, "right": right },
        "background": background,
    })
}

/// The strip row `k` of AR20 to AR22's slot wants in `background`: from the code block's left
/// edge, the column's, to the slot's, and as tall as the row.
fn row_strip(k: usize, background: &str) -> Value {
    let top = k as f64 * BODY_LINE;
    strip_json(top, top + BODY_LINE, 0.0, CODE_SIDES, background)
}

/// Readings of [`STRIPPED`]: before the step the code block laid out with nothing active, a
/// `pre` from 0 to 72 px whose box starts at the column's left edge, [`CODE_SIDES`] of left
/// border and padding, painting [`CODE_BACKGROUND`], as `block` then alters it; at the step that
/// tag hidden behind a slot from [`CODE_SIDES`] holding three rows of [`BODY_LINE`], each with no
/// run and row `k` holding `strips[k]`.
fn stripped_readings(
    fixture: &Fixture,
    block: impl Fn(&mut Value),
    strips: [Vec<Value>; 3],
) -> String {
    let (code, bravo) = (unit_holding(STRIPPED, 2), unit_holding(STRIPPED, 5));
    let mut laid = tag_json(&code, "pre", Some([0.0, 72.0]), "14px", BODY_LINE);
    laid["text"] = serde_json::json!(CODE_SIDES);
    laid["edge"] = serde_json::json!(0.0);
    laid["sides"] = serde_json::json!(CODE_SIDES);
    laid["background"] = serde_json::json!(CODE_BACKGROUND);
    block(&mut laid);
    let mut hidden = laid.clone();
    for key in ["rect", "text", "edge"] {
        hidden[key] = Value::Null;
    }
    hidden["displayed"] = serde_json::json!(false);
    let mut paragraph = tag_json(&bravo, "p", Some([96.0, 120.0]), "16px", BODY_LINE);
    paragraph["text"] = serde_json::json!(0.0);
    paragraph["edge"] = serde_json::json!(0.0);
    paragraph["sides"] = serde_json::json!(0.0);
    paragraph["background"] = serde_json::json!("rgba(0, 0, 0, 0)");
    let measured = serde_json::json!({
        "column": { "left": 0.0, "right": COLUMN_RIGHT },
        "cell": cell_json(BODY_ADVANCE, BODY_LINE, 97, rows_of(BODY_LINE)),
        "advance": BODY_ADVANCE,
        "bodySize": "16px",
        "bodyLine": BODY_LINE,
        "advances": { "16px": BODY_ADVANCE },
    });
    let mut before = reading_over(measured.clone());
    before["units"] = serde_json::json!([laid, paragraph]);
    let mut step = reading_over(measured);
    step["units"] = serde_json::json!([hidden, paragraph]);
    for (key, value) in slot_fields(0.0, 72.0, CODE_SIDES, [None, Some(&code)], false)
        .as_object()
        .into_iter()
        .flatten()
    {
        step[key] = value.clone();
    }
    let lines: Vec<Value> = strips
        .into_iter()
        .enumerate()
        .map(|(k, strips)| {
            let top = k as f64 * BODY_LINE;
            let rect = serde_json::json!({
                "top": top, "bottom": top + BODY_LINE, "left": CODE_SIDES, "right": COLUMN_RIGHT,
            });
            serde_json::json!({
                "row": k,
                "rect": rect,
                "runs": [],
                "strips": strips,
            })
        })
        .collect();
    step["rows"] = serde_json::json!({
        "family": "iA Writer Mono S, monospace", "size": "14px", "lineHeight": "24px",
        "ligatures": "none", "kerning": "none", "whiteSpace": "pre", "userSelect": "none",
        "cursor": Value::Null, "lines": lines,
    });
    readings_of(fixture, &before.to_string(), &[step.to_string()])
}

/// The `Rows` details of the present step of `readings` that name a strip, leaving out what the
/// hand-built rows break otherwise, such as their runs.
fn strip_details(fixture: &Fixture, readings: &str) -> Vec<String> {
    flagged(fixture, readings, Rule::Rows, 0, "")
        .into_iter()
        .filter(|detail| detail.contains("strip"))
        .collect()
}

/// [`STRIPPED`] parsed, and the computed `bg` of its presentation's row 2's last run, after
/// checking as premises that rows 0 and 1's last runs have none.
fn stripped_fixture() -> (Fixture, String) {
    let fixture = Fixture::parse(STRIPPED)
        .unwrap_or_else(|e| panic!("premise: the stripped fixture must parse: {e}"));
    for k in [0, 1] {
        if let Some(bg) = last_run_bg(&fixture, k) {
            panic!(
                "premise: row {k}'s last run must have no bg, so it wants no strip; it has {bg}"
            );
        }
    }
    let bg = last_run_bg(&fixture, 2)
        .unwrap_or_else(|| panic!("premise: row 2's last run must have a bg, so it wants a strip"));
    assert_ne!(
        bg, CODE_BACKGROUND,
        "premise: row 2's last run's bg must differ from the code block's own background, so a \
         strip of the block's colour is told from one of the run's"
    );
    (fixture, bg)
}

/// AR20: in a slot whose first block is a code block painting a background, `check` wants one
/// strip beside each row whose last run has a `bg`, here row 2 alone, and none beside any other.
/// Case (i), a strip of that `bg` beside row 2 and none beside rows 0 and 1, flags no strip; (ii)
/// row 2 with none flags it, which a checker skipping a row with no strip passes; (iii) row 0
/// with one flags row 0, which a checker letting one strip through where none is wanted passes;
/// and (iv) row 2 with two flags it, which a checker judging only a row's first strip passes. A
/// checker that wants the strip in any other colour than the run's fails (i).
#[test]
fn check_wants_a_strip_beside_each_row_whose_last_run_has_a_bg() {
    let (fixture, bg) = stripped_fixture();
    let strip = |k| row_strip(k, &bg);
    let cases: [(&str, RowStrips, Option<&str>); 4] = [
        (
            "(i) row 2 alone holds one",
            [vec![], vec![], vec![strip(2)]],
            None,
        ),
        (
            "(ii) no row holds one",
            [vec![], vec![], vec![]],
            Some("row 2 reads 0 strip(s), wants one"),
        ),
        (
            "(iii) rows 0 and 2 hold one each",
            [vec![strip(0)], vec![], vec![strip(2)]],
            Some("row 0 reads 1 strip(s), wants none"),
        ),
        (
            "(iv) row 2 holds two",
            [vec![], vec![], vec![strip(2), strip(2)]],
            Some("row 2 reads 2 strip(s), wants one"),
        ),
    ];
    for (case, strips, wanted) in cases {
        let readings = stripped_readings(&fixture, |_| {}, strips);
        let found = strip_details(&fixture, &readings);
        let matches = match wanted {
            None => found.is_empty(),
            Some(want) => matches!(found.as_slice(), [detail] if detail.starts_with(want)),
        };
        assert!(
            matches,
            "{case}, beside a code block's slot whose row 2 alone has a last run with the bg \
             {bg}: the `Rows` details naming a strip are {found:?}, and must be none for \
             None, else exactly one starting with {wanted:?}"
        );
    }
}

/// AR21: `check` judges a wanted strip's box and colour, so row 2's strip is flagged as `row 2's
/// strip reads`, naming the one attribute that is wrong and no other, when it starts 2 px right
/// of the block's left edge at its width, is 20 px wide from that edge, ends 12 px short of the
/// row's bottom, or paints the block's own background in place of the row's last run's `bg`. A
/// checker that skips any one of those judgements passes its case.
#[test]
fn check_judges_a_strips_box_and_colour() {
    let (fixture, bg) = stripped_fixture();
    let top = 2.0 * BODY_LINE;
    let bottom = top + BODY_LINE;
    let cases = [
        (
            "starting 2 px right of the block's left edge",
            strip_json(top, bottom, 2.0, CODE_SIDES + 2.0, &bg),
            "left",
        ),
        (
            "20 px wide",
            strip_json(top, bottom, 0.0, 20.0, &bg),
            "width",
        ),
        (
            "from 48 to 60",
            strip_json(top, top + 12.0, 0.0, CODE_SIDES, &bg),
            "from",
        ),
        (
            "in the block's own background",
            strip_json(top, bottom, 0.0, CODE_SIDES, CODE_BACKGROUND),
            "background",
        ),
    ];
    let prefix = "row 2's strip reads ";
    for (case, strip, attribute) in cases {
        let readings = stripped_readings(&fixture, |_| {}, [vec![], vec![], vec![strip]]);
        let found = strip_details(&fixture, &readings);
        let named: Vec<Vec<&str>> = found
            .iter()
            .map(|detail| {
                detail
                    .strip_prefix(prefix)
                    .map(|wrong| {
                        wrong
                            .split("; ")
                            .filter_map(|part| part.split_whitespace().next())
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(
            named,
            vec![vec![attribute]],
            "row 2's strip {case}, beside a code block's slot, the block's box from 0 with \
             {CODE_SIDES} px of left border and padding and row 2 from {top} to {bottom}, its last \
             run's bg {bg}: left is the attributes each `Rows` detail starting {prefix:?} names, \
             right the one that must be named; the details naming a strip are {found:?}"
        );
    }
}

/// AR22: `check` wants no strip beside a slot whose first block paints no background, or has no
/// element of its own, whatever its rows' runs carry. With a strip of its last run's `bg` beside
/// row 2, the code block as it paints flags no strip, the control; (i) the `pre` reading a
/// transparent background with its 24 px of left border and padding flags row 2, which a checker
/// taking any background read for a painted one passes; and (ii) the tag a run's, a tight item's
/// text, whose holding element paints the background, flags row 2, which a checker judging the
/// block's paint alone passes.
#[test]
fn check_wants_no_strip_beside_a_block_that_paints_none() {
    let (fixture, bg) = stripped_fixture();
    let transparent = |tag: &mut Value| tag["background"] = serde_json::json!("rgba(0, 0, 0, 0)");
    let run = |tag: &mut Value| {
        tag["kind"] = serde_json::json!("run");
        tag["tag"] = serde_json::json!("span");
    };
    let cases: [(&str, Alteration, Option<&str>); 3] = [
        ("the control, the code block as it paints", |_| {}, None),
        (
            "(i) the pre reading a transparent background",
            transparent,
            Some("row 2 reads 1 strip(s), wants none"),
        ),
        (
            "(ii) the tag a run's, its holder painting",
            run,
            Some("row 2 reads 1 strip(s), wants none"),
        ),
    ];
    for (case, block, wanted) in cases {
        let readings =
            stripped_readings(&fixture, block, [vec![], vec![], vec![row_strip(2, &bg)]]);
        let found = strip_details(&fixture, &readings);
        let matches = match wanted {
            None => found.is_empty(),
            Some(want) => matches!(found.as_slice(), [detail] if detail.starts_with(want)),
        };
        assert!(
            matches,
            "{case}, with a strip of row 2's last run's bg {bg} beside it: the `Rows` details \
             naming a strip are {found:?}, and must be none for None, else \
             exactly one starting with {wanted:?}"
        );
    }
}
