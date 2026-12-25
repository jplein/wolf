//! Headless coverage of the stylesheet check's bridge: `wolf_ffi_dom_measure_script`,
//! `wolf_ffi_dom_fixture_names` and `wolf_ffi_dom_fixture` cross wolf-core's `MEASURE_SCRIPT` and
//! every stylesheet fixture of its directory as core and the files hold them,
//! `wolf_ffi_dom_fixture_style` crosses the style of the head of each fixture's theme, and
//! `wolf_ffi_dom_check` answers a line per violation `check` finds, and a line for whatever
//! leaves it judging nothing, so only the empty answer passes.
//!
//! Each case compares the bridge's answer with core's own for the same input, so it checks the
//! crossing and not the rules, which wolf-core's `markdown_dom_metrics.rs` covers.
//!
//! Needs no Neovim.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use wolf_core::markdown::dom_metrics::{check, Fixture, MEASURE_SCRIPT};
use wolf_core::markdown::preview_head;
use wolf_ffi::{
    wolf_ffi_dom_check, wolf_ffi_dom_fixture, wolf_ffi_dom_fixture_names,
    wolf_ffi_dom_fixture_style, wolf_ffi_dom_measure_script,
};

/// The variable Bazel names wolf-core's stylesheet fixtures' runfiles in, separated by spaces.
const FIXTURES_ENV: &str = "WOLF_TEST_STYLESHEET_FIXTURES";

/// Every `.markdown` fixture of wolf-core's `tests/testdata/stylesheet/` as (file stem, text),
/// sorted by stem: under Bazel the runfiles [`FIXTURES_ENV`] lists, relative to the test's
/// working directory, else the directory beside `CARGO_MANIFEST_DIR`. Panics as a premise when
/// it finds none, so that no test over them passes on an empty read.
fn fixtures() -> Vec<(String, String)> {
    let paths: Vec<PathBuf> = match std::env::var(FIXTURES_ENV) {
        Ok(listed) if !listed.trim().is_empty() => {
            listed.split_whitespace().map(PathBuf::from).collect()
        }
        _ => {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../wolf-core/tests/testdata/stylesheet");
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
         wolf-core's testdata/stylesheet/ under Cargo, so every test over the fixtures would pass \
         on none"
    );
    found
}

/// The metrics of a page with no block and no face, whose root carries no colour and whose root
/// and body are in the dark palette's colours.
const EMPTY_PAGE: &str = r#"{"root":{"top":0,"paddingTop":0,"style":""},"body":{"top":0,"bottom":0,"paddingTop":0,"paddingBottom":0,"cellWidth":9},"blocks":[],"faces":[],"used":[],"scheme":"dark","colours":{"root":{"colorScheme":"light dark"},"body":{"color":"rgb(212, 212, 212)","backgroundColor":"rgb(27, 27, 27)"},"h1":null,"h2":null,"h3":null,"h4":null,"h5":null,"h6":null,"a":null,"code":null,"pre":null,"blockquote":null,"th":null,"td":null,"hr":null},"links":[]}"#;

/// The metrics of a page that keeps every rule under `faces.markdown`: its blocks `p h2 p pre`
/// on the grid, every bundled face used and loaded, and a root carrying no colour, with the root
/// and body in the dark palette's colours.
const FACES_PAGE: &str = r#"{"root":{"top":0,"paddingTop":0,"style":""},"body":{"top":0,"bottom":216,"paddingTop":0,"paddingBottom":0,"cellWidth":9},"blocks":[{"parent":null,"path":"body>p","tag":"p","classes":[],"label":"alfa","top":0,"bottom":24,"left":0,"right":600,"marginTop":0,"marginBottom":24,"paddingTop":0,"paddingBottom":0,"borderTop":0,"textIndent":0,"textAlign":"start","lineHeight":24,"fontSize":16,"fontFamily":"Source Serif 4","fontStyle":"normal","fontWeight":400,"rows":null,"code":null,"lines":null},{"parent":null,"path":"body>h2","tag":"h2","classes":[],"label":"echo","top":48,"bottom":96,"left":0,"right":600,"marginTop":24,"marginBottom":24,"paddingTop":0,"paddingBottom":0,"borderTop":0,"textIndent":0,"textAlign":"start","lineHeight":48,"fontSize":24,"fontFamily":"Source Sans 3","fontStyle":"normal","fontWeight":600,"rows":null,"code":null,"lines":null},{"parent":null,"path":"body>p","tag":"p","classes":[],"label":"hotel","top":120,"bottom":144,"left":0,"right":600,"marginTop":0,"marginBottom":24,"paddingTop":0,"paddingBottom":0,"borderTop":0,"textIndent":0,"textAlign":"start","lineHeight":24,"fontSize":16,"fontFamily":"Source Serif 4","fontStyle":"normal","fontWeight":400,"rows":null,"code":{"top":122,"bottom":142,"left":40,"right":80,"fontSize":14,"fontFamily":"Source Code Pro","fontStyle":"normal"},"lines":[{"top":120,"bottom":144,"left":0,"right":300}]},{"parent":null,"path":"body>pre","tag":"pre","classes":[],"label":"lima","top":168,"bottom":216,"left":0,"right":600,"marginTop":0,"marginBottom":0,"paddingTop":0,"paddingBottom":0,"borderTop":0,"textIndent":0,"textAlign":"start","lineHeight":24,"fontSize":14,"fontFamily":"Source Code Pro","fontStyle":"normal","fontWeight":400,"rows":null,"code":{"top":180,"bottom":204,"left":40,"right":80,"fontSize":14,"fontFamily":"Source Code Pro","fontStyle":"normal"},"lines":null}],"faces":[{"family":"Source Serif 4","style":"normal","status":"loaded","check":true},{"family":"Source Serif 4","style":"italic","status":"loaded","check":true},{"family":"Source Sans 3","style":"normal","status":"loaded","check":true},{"family":"Source Sans 3","style":"italic","status":"loaded","check":true},{"family":"Source Code Pro","style":"normal","status":"loaded","check":true},{"family":"Source Code Pro","style":"italic","status":"loaded","check":true}],"used":[{"family":"Source Serif 4","style":"normal"},{"family":"Source Serif 4","style":"italic"},{"family":"Source Sans 3","style":"normal"},{"family":"Source Sans 3","style":"italic"},{"family":"Source Code Pro","style":"normal"},{"family":"Source Code Pro","style":"italic"}],"scheme":"dark","colours":{"root":{"colorScheme":"light dark"},"body":{"color":"rgb(212, 212, 212)","backgroundColor":"rgb(27, 27, 27)"},"h1":null,"h2":null,"h3":null,"h4":null,"h5":null,"h6":null,"a":null,"code":null,"pre":null,"blockquote":null,"th":null,"td":null,"hr":null},"links":[]}"#;

/// [`FACES_PAGE`]'s first block with a parent past the block list and the label `zulu`: a block
/// that is not top-level, so the page's top-level tags still match, which the check indexes out
/// of bounds.
const ORPHAN_BLOCK: &str = r#"{"parent":7,"path":"body>p","tag":"p","classes":[],"label":"zulu","top":0,"bottom":24,"left":0,"right":600,"marginTop":0,"marginBottom":24,"paddingTop":0,"paddingBottom":0,"borderTop":0,"textIndent":0,"textAlign":"start","lineHeight":24,"fontSize":16,"fontFamily":"Source Serif 4","fontStyle":"normal","fontWeight":400,"rows":null,"code":null,"lines":null}"#;

/// The fixture `name` as core parses it.
fn parsed(name: &str) -> Fixture {
    let (_, text) = fixtures()
        .into_iter()
        .find(|(stem, _)| stem == name)
        .unwrap_or_else(|| panic!("premise: wolf-core's fixture directory has no {name}"));
    Fixture::parse(&text)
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

/// The bridge names exactly the fixtures of wolf-core's directory, each name crosses as its
/// file's text, and an unknown name as nothing, so a test that runs every name the bridge gives
/// runs every fixture.
#[test]
fn the_bridge_serves_every_fixture_of_the_directory() {
    let files = fixtures();
    let stems: Vec<String> = files.iter().map(|(stem, _)| stem.clone()).collect();
    let mut names = wolf_ffi_dom_fixture_names();
    names.sort();
    assert_eq!(
        names, stems,
        "wolf_ffi_dom_fixture_names(), sorted, on the left, must be the file stems of wolf-core's \
         tests/testdata/stylesheet/, sorted, on the right. A stem only on the right is a fixture \
         the macOS DOM tests never load; a name only on the left is one with no file behind it"
    );
    for (stem, text) in &files {
        let crossed = wolf_ffi_dom_fixture(stem.clone());
        assert!(
            crossed == *text,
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

/// The text between the first `<style>` and the last `</style>` of `head`, or `None` when it has
/// no such pair.
fn style_text(head: &str) -> Option<&str> {
    let start = head.find("<style>")? + "<style>".len();
    let end = head.rfind("</style>")?;
    head.get(start..end)
}

/// B1. Each fixture's style crosses as the style text of the head of the theme the fixture
/// names, which tells the Manuscript fixture's from a Traditional one's, and an unknown name
/// crosses as nothing.
#[test]
fn each_fixture_style_is_its_themes_head_style() {
    for (stem, _) in fixtures() {
        let theme = parsed(&stem).theme();
        let head = preview_head(theme);
        let want = style_text(head).unwrap_or_else(|| {
            panic!("premise: preview_head({theme:?}) holds no <style>…</style>")
        });
        let crossed = wolf_ffi_dom_fixture_style(stem.clone());
        assert!(
            !crossed.is_empty() && crossed == want,
            "wolf_ffi_dom_fixture_style({stem:?}) must answer the {} byte(s) of the style of \
             preview_head({theme:?}), the theme {stem}.markdown names: it answers {} byte(s). \
             Empty means the bridge has no fixture by that stem or did not parse it; another \
             length is the style of another theme's head",
            want.len(),
            crossed.len()
        );
    }
    let manuscript = wolf_ffi_dom_fixture_style("manuscript".to_owned());
    let headings = wolf_ffi_dom_fixture_style("headings".to_owned());
    assert!(
        manuscript != headings,
        "wolf_ffi_dom_fixture_style must answer the Manuscript fixture another style than the \
         Traditional headings fixture, but both answer the same {} byte(s)",
        manuscript.len()
    );
    let unknown = wolf_ffi_dom_fixture_style("no-such-fixture".to_owned());
    assert!(
        unknown.is_empty(),
        "wolf_ffi_dom_fixture_style(\"no-such-fixture\") must answer the empty string, which a \
         test reads as no fixture: it answers {} byte(s)",
        unknown.len()
    );
}

/// Metrics that break no rule answer no line.
#[test]
fn a_page_that_breaks_no_rule_answers_no_line() {
    let core = check(&parsed("faces"), FACES_PAGE);
    assert!(
        matches!(&core, Ok(violations) if violations.is_empty()),
        "premise: core's check of faces on FACES_PAGE must find no violation, so the bridge's \
         answer can be compared with an empty one: core answered {core:?}"
    );
    let lines = wolf_ffi_dom_check("faces".to_owned(), FACES_PAGE.to_owned());
    assert!(
        lines.is_empty(),
        "wolf_ffi_dom_check(\"faces\", FACES_PAGE) must answer no line, as core's check finds no \
         violation: it answers {lines:?}"
    );
}

/// Each violation core finds answers one line, its `Display`, in core's order.
#[test]
fn each_violation_answers_its_own_line() {
    let page = FACES_PAGE.replace("\"status\":\"loaded\"", "\"status\":\"error\"");
    assert!(
        page != FACES_PAGE,
        "premise: FACES_PAGE must hold a `\"status\":\"loaded\"` face to fail, or the page judged \
         is FACES_PAGE itself"
    );
    let core: Vec<String> = match check(&parsed("faces"), &page) {
        Ok(violations) => violations.iter().map(ToString::to_string).collect(),
        Err(e) => panic!("premise: core's check of faces on the failed faces must judge it: {e}"),
    };
    assert!(
        !core.is_empty(),
        "premise: core's check of faces on FACES_PAGE with every face failed must find \
         violations, since the page uses every face, so the bridge's lines can be compared with \
         them: it finds none"
    );
    let lines = wolf_ffi_dom_check("faces".to_owned(), page);
    assert_eq!(
        lines,
        core,
        "wolf_ffi_dom_check(\"faces\", …) on FACES_PAGE with every face failed must answer core's \
         {} violation(s) as lines, in order; left is the bridge's {} line(s), right core's",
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
            "a page whose top-level blocks are not the fixture's",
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
    let page = FACES_PAGE.replacen("\"blocks\":[", &format!("\"blocks\":[{ORPHAN_BLOCK},"), 1);
    assert!(
        page != FACES_PAGE,
        "premise: FACES_PAGE must hold `\"blocks\":[` for the orphan to go first, or the page \
         judged is FACES_PAGE itself"
    );
    let fixture = parsed("faces");
    let core = catch_unwind(AssertUnwindSafe(|| check(&fixture, &page)));
    assert!(
        core.is_err(),
        "premise: core's check of faces on FACES_PAGE with ORPHAN_BLOCK first, a block naming a \
         parent past the list, must panic, so the bridge's answer to a panic is what is compared: \
         core answered {:?}",
        core.ok()
    );
    let lines = wolf_ffi_dom_check("faces".to_owned(), page);
    assert!(
        lines.len() == 1 && !lines[0].is_empty(),
        "wolf_ffi_dom_check(\"faces\", …) on FACES_PAGE with ORPHAN_BLOCK first must answer \
         exactly one non-empty line when the check panics: it answers {} line(s), {lines:?}. No \
         line reads as a pass",
        lines.len()
    );
}
