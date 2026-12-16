//! Headless coverage of the stylesheet check's bridge: `wolf_ffi_dom_measure_script` and
//! `wolf_ffi_dom_fixture` cross wolf-core's `MEASURE_SCRIPT` and stylesheet fixtures as core and
//! the files hold them, and `wolf_ffi_dom_check` answers a line per violation `check` finds, and
//! a line for whatever leaves it judging nothing, so only the empty answer passes.
//!
//! Each case compares the bridge's answer with core's own for the same input, so it checks the
//! crossing and not the rules, which wolf-core's `markdown_dom_metrics.rs` covers.
//!
//! Needs no Neovim.

use std::panic::{catch_unwind, AssertUnwindSafe};

use wolf_core::markdown::dom_metrics::{check, Fixture, MEASURE_SCRIPT};
use wolf_ffi::{wolf_ffi_dom_check, wolf_ffi_dom_fixture, wolf_ffi_dom_measure_script};

/// Each stylesheet fixture of wolf-core's `tests/testdata/stylesheet/`, by its file stem.
const FIXTURES: [(&str, &str); 7] = [
    (
        "headings",
        include_str!("../../wolf-core/tests/testdata/stylesheet/headings.markdown"),
    ),
    (
        "paragraphs",
        include_str!("../../wolf-core/tests/testdata/stylesheet/paragraphs.markdown"),
    ),
    (
        "scenes",
        include_str!("../../wolf-core/tests/testdata/stylesheet/scenes.markdown"),
    ),
    (
        "inline-code",
        include_str!("../../wolf-core/tests/testdata/stylesheet/inline-code.markdown"),
    ),
    (
        "borders",
        include_str!("../../wolf-core/tests/testdata/stylesheet/borders.markdown"),
    ),
    (
        "faces",
        include_str!("../../wolf-core/tests/testdata/stylesheet/faces.markdown"),
    ),
    (
        "colours",
        include_str!("../../wolf-core/tests/testdata/stylesheet/colours.markdown"),
    ),
];

/// The metrics of a page with no block and no face, whose root carries no colour and whose root
/// and body are in the dark palette's colours.
const EMPTY_PAGE: &str = r#"{"root":{"top":0,"paddingTop":0,"style":""},"body":{"top":0,"bottom":0,"paddingTop":0,"paddingBottom":0},"blocks":[],"faces":[],"used":[],"scheme":"dark","colours":{"root":{"colorScheme":"light dark"},"body":{"color":"rgb(212, 212, 212)","backgroundColor":"rgb(27, 27, 27)"},"h1":null,"h2":null,"h3":null,"h4":null,"h5":null,"h6":null,"a":null,"code":null,"pre":null,"blockquote":null,"th":null,"td":null,"hr":null}}"#;

/// The metrics of a page whose one paragraph, `alfa`, names a parent past the block list, its
/// colours as [`EMPTY_PAGE`]'s.
const ORPHAN_PAGE: &str = r#"{"root":{"top":0,"paddingTop":0,"style":""},"body":{"top":0,"bottom":24,"paddingTop":0,"paddingBottom":0},"blocks":[{"parent":7,"path":"body>p","tag":"p","classes":[],"label":"alfa","top":0,"bottom":24,"left":0,"right":100,"marginTop":0,"marginBottom":0,"paddingTop":0,"paddingBottom":0,"borderTop":0,"textIndent":0,"textAlign":"start","lineHeight":24,"fontSize":16,"fontFamily":"Source Serif 4","fontStyle":"normal","fontWeight":400,"rows":null,"code":null,"lines":null}],"faces":[],"used":[],"scheme":"dark","colours":{"root":{"colorScheme":"light dark"},"body":{"color":"rgb(212, 212, 212)","backgroundColor":"rgb(27, 27, 27)"},"h1":null,"h2":null,"h3":null,"h4":null,"h5":null,"h6":null,"a":null,"code":null,"pre":null,"blockquote":null,"th":null,"td":null,"hr":null}}"#;

/// The fixture `name` as core parses it.
fn parsed(name: &str) -> Fixture {
    let (_, text) = FIXTURES
        .iter()
        .find(|(stem, _)| *stem == name)
        .unwrap_or_else(|| panic!("premise: this file's FIXTURES has no {name}"));
    Fixture::parse(text)
        .unwrap_or_else(|e| panic!("premise: {name}.markdown must parse in core: {e}"))
}

/// The script crosses as core's `MEASURE_SCRIPT`.
#[test]
fn the_script_is_cores() {
    let script = wolf_ffi_dom_measure_script();
    assert!(
        script == MEASURE_SCRIPT,
        "wolf_ffi_dom_measure_script() must answer core's MEASURE_SCRIPT: it answers {} byte(s) \
         against core's {}. Empty is the call's neutral value; any other length is another script",
        script.len(),
        MEASURE_SCRIPT.len()
    );
}

/// Each fixture crosses by its file stem as the file's text, and an unknown name as nothing.
#[test]
fn each_fixture_crosses_by_its_file_stem() {
    for (stem, text) in FIXTURES {
        let crossed = wolf_ffi_dom_fixture(stem.to_owned());
        assert!(
            crossed == text,
            "wolf_ffi_dom_fixture({stem:?}) must answer {stem}.markdown's {} byte(s): it answers \
             {} byte(s), starting {:?}. Empty means the bridge has no fixture by that stem; other \
             text means it serves another file under it",
            text.len(),
            crossed.len(),
            crossed.chars().take(40).collect::<String>()
        );
    }
    let unknown = wolf_ffi_dom_fixture("no-such-fixture".to_owned());
    assert!(
        unknown.is_empty(),
        "wolf_ffi_dom_fixture(\"no-such-fixture\") must answer the empty string, which a test \
         reads as no fixture: it answers {} byte(s), starting {:?}",
        unknown.len(),
        unknown.chars().take(40).collect::<String>()
    );
}

/// Metrics that break no rule answer no line.
#[test]
fn a_page_that_breaks_no_rule_answers_no_line() {
    let core = check(&parsed("headings"), EMPTY_PAGE);
    assert!(
        matches!(&core, Ok(violations) if violations.is_empty()),
        "premise: core's check of headings on EMPTY_PAGE must find no violation, so the bridge's \
         answer can be compared with an empty one: core answered {core:?}"
    );
    let lines = wolf_ffi_dom_check("headings".to_owned(), EMPTY_PAGE.to_owned());
    assert!(
        lines.is_empty(),
        "wolf_ffi_dom_check(\"headings\", EMPTY_PAGE) must answer no line, as core's check finds \
         no violation: it answers {lines:?}"
    );
}

/// Each violation core finds answers one line, its `Display`, in core's order.
#[test]
fn each_violation_answers_its_own_line() {
    let core: Vec<String> = match check(&parsed("faces"), EMPTY_PAGE) {
        Ok(violations) => violations.iter().map(ToString::to_string).collect(),
        Err(e) => panic!("premise: core's check of faces on EMPTY_PAGE must judge it: {e}"),
    };
    assert!(
        !core.is_empty(),
        "premise: core's check of faces on EMPTY_PAGE must find violations, since the page uses \
         no face, so the bridge's lines can be compared with them: it finds none"
    );
    let lines = wolf_ffi_dom_check("faces".to_owned(), EMPTY_PAGE.to_owned());
    assert_eq!(
        lines,
        core,
        "wolf_ffi_dom_check(\"faces\", EMPTY_PAGE) must answer core's {} violation(s) as lines, \
         in order; left is the bridge's {} line(s), right core's",
        core.len(),
        lines.len()
    );
}

/// An unknown fixture, metrics that are not JSON and an expectation the page cannot match each
/// answer one line, so a check that judged nothing never reads as a pass.
#[test]
fn what_the_check_cannot_judge_answers_a_line() {
    let cases = [
        ("no-such-fixture", EMPTY_PAGE, "an unknown fixture"),
        ("headings", "not json", "metrics that are not JSON"),
        (
            "paragraphs",
            EMPTY_PAGE,
            "an expectation naming a paragraph the page lacks",
        ),
    ];
    for (fixture, metrics, what) in cases {
        let lines = wolf_ffi_dom_check(fixture.to_owned(), metrics.to_owned());
        assert!(
            lines.len() == 1 && !lines[0].is_empty(),
            "wolf_ffi_dom_check({fixture:?}, {metrics:?}), {what}, must answer exactly one \
             non-empty line saying why nothing was judged: it answers {} line(s), {lines:?}. No \
             line reads as a pass",
            lines.len()
        );
    }
}

/// A check that panics answers one line, not the empty answer that passes.
#[test]
fn a_panic_in_the_check_answers_a_line() {
    let fixture = parsed("headings");
    let core = catch_unwind(AssertUnwindSafe(|| check(&fixture, ORPHAN_PAGE)));
    assert!(
        core.is_err(),
        "premise: core's check of headings on ORPHAN_PAGE, whose block names a parent past the \
         list, must panic, so the bridge's answer to a panic is what is compared: core answered \
         {:?}",
        core.ok()
    );
    let lines = wolf_ffi_dom_check("headings".to_owned(), ORPHAN_PAGE.to_owned());
    assert!(
        lines.len() == 1 && !lines[0].is_empty(),
        "wolf_ffi_dom_check(\"headings\", ORPHAN_PAGE) must answer exactly one non-empty line \
         when the check panics: it answers {} line(s), {lines:?}. No line reads as a pass",
        lines.len()
    );
}
