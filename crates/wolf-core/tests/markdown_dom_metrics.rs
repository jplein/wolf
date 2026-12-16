//! Tests of `wolf_core::markdown::dom_metrics`: the stylesheet fixtures under
//! `testdata/stylesheet/` parse, and `check` judges hand-built metrics against the rules of
//! specs/markdown-stylesheet.md, naming each violation's rule and block.
//!
//! Pure: no Neovim and no web view. The metrics here stand in for `MEASURE_SCRIPT`'s JSON, so
//! they test the checker alone; what a real page lays out is the front-ends' DOM tests', which
//! load these fixtures.
//!
//! Every `check` case starts from [`conforming_page`], a page that keeps every rule, changes one
//! reading, and compares the violations' `(rule, block)` pairs with the set that one change
//! breaks, so a case fails both when the change goes unseen and when it is blamed elsewhere.
//!
//! | ID | Test |
//! | --- | --- |
//! | K1 | [`bundled_faces_are_the_heads_text_faces`] |
//! | K2 | [`every_fixture_parses`] |
//! | K3 | [`parse_rejects_an_unknown_word_and_a_repeated_label`] |
//! | K4 | [`a_page_on_every_rule_has_no_violation`] |
//! | K5 | [`an_off_grid_block_breaks_the_baseline_grid`] |
//! | K6 | [`a_heading_margin_off_the_table_breaks_the_baseline_grid`] |
//! | K7 | [`a_missing_indent_breaks_the_paragraph_rule`] |
//! | K8 | [`an_unexpected_indent_breaks_the_paragraph_rule`] |
//! | K9 | [`a_tight_paragraph_with_space_below_breaks_the_paragraph_rule`] |
//! | K10 | [`an_uncentred_scene_marker_breaks_the_scene_breaks`] |
//! | K11 | [`a_table_off_its_compensation_breaks_border_compensation`] |
//! | K12 | [`a_rule_off_its_box_breaks_border_compensation`] |
//! | K13 | [`a_code_line_taller_than_its_lines_breaks_inline_code_leading`] |
//! | K14 | [`a_padded_body_breaks_the_edge_rules`] |
//! | K15 | [`a_used_face_that_failed_to_load_breaks_the_faces`] |
//! | K16 | [`a_heading_in_another_family_breaks_the_faces`] |
//! | K17 | [`a_label_no_paragraph_carries_is_an_error`] |
//! | K18 | [`metrics_that_are_not_the_scripts_json_are_an_error`] |
//! | K19 | [`an_every_face_page_missing_a_face_breaks_the_faces`] |
//! | K20 | [`a_heading_two_lines_below_the_block_before_it_breaks_the_baseline_grid`] |
//! | K21 | [`a_heading_flush_with_the_block_before_it_breaks_the_baseline_grid`] |

use std::collections::BTreeSet;

use serde_json::{json, Value};
use wolf_core::markdown::dom_metrics::{check, CheckError, Fixture, Rule, BUNDLED_FACES};
use wolf_core::markdown::{preview_head, PreviewTheme};

/// Each stylesheet fixture's name and text, as the front-ends' DOM tests load them.
const FIXTURES: [(&str, &str); 6] = [
    (
        "headings",
        include_str!("testdata/stylesheet/headings.markdown"),
    ),
    (
        "paragraphs",
        include_str!("testdata/stylesheet/paragraphs.markdown"),
    ),
    (
        "scenes",
        include_str!("testdata/stylesheet/scenes.markdown"),
    ),
    (
        "inline-code",
        include_str!("testdata/stylesheet/inline-code.markdown"),
    ),
    (
        "borders",
        include_str!("testdata/stylesheet/borders.markdown"),
    ),
    ("faces", include_str!("testdata/stylesheet/faces.markdown")),
];

/// The expectations [`conforming_page`] keeps: which of its paragraphs are tight, indented
/// and centred, and that it uses every bundled face.
const CONFORMING_FIXTURE: &str = "<!-- expect\nevery-face\nbravo tight\ncharlie indent\n\
                                  delta tight\necho indent\n§ centred\n-->\n";

/// [`CONFORMING_FIXTURE`], parsed.
fn conforming_fixture() -> Fixture {
    Fixture::parse(CONFORMING_FIXTURE)
        .unwrap_or_else(|e| panic!("the conforming fixture must parse, but parse said: {e}"))
}

/// A line box from `top` to `bottom` and `left` to `right`.
fn line(top: f64, bottom: f64, left: f64, right: f64) -> Value {
    json!({ "top": top, "bottom": bottom, "left": left, "right": right })
}

/// One block of `MEASURE_SCRIPT`'s JSON: a body paragraph's readings, with `overrides`'
/// keys replacing them.
fn block(
    parent: Option<usize>,
    path: &str,
    label: &str,
    top: f64,
    bottom: f64,
    overrides: Value,
) -> Value {
    let tag = path.rsplit('>').next().expect("a path names its tag last");
    let mut block = json!({
        "parent": parent,
        "path": path,
        "tag": tag,
        "classes": [],
        "label": label,
        "top": top,
        "bottom": bottom,
        "left": 20.0,
        "right": 1260.0,
        "marginTop": 0.0,
        "marginBottom": 0.0,
        "paddingTop": 0.0,
        "paddingBottom": 0.0,
        "borderTop": 0.0,
        "textIndent": 0.0,
        "textAlign": "start",
        "lineHeight": 24.0,
        "fontSize": 16.0,
        "fontFamily": "Source Serif 4",
        "fontStyle": "normal",
        "fontWeight": 400.0,
        "rows": null,
        "code": null,
        "lines": null,
    });
    let fields = block.as_object_mut().expect("a block is an object");
    for (key, value) in overrides.as_object().expect("overrides are an object") {
        assert!(
            fields.contains_key(key),
            "override {key:?} names no field of a block, so it would change nothing"
        );
        fields.insert(key.clone(), value.clone());
    }
    block
}

/// A page that keeps every rule under [`CONFORMING_FIXTURE`]: a body from 20 to 548 below a
/// 20 px root padding, every block's top and bottom 24 px apart in whole steps from the body's
/// top (the table's bottom 1 px past, as its compensation wants), every bundled face used and
/// loaded, and the math face declared but unused.
fn conforming_page() -> Value {
    let faces: Vec<Value> = BUNDLED_FACES
        .iter()
        .map(|(family, style)| json!({ "family": family, "style": style, "status": "loaded", "check": true }))
        .chain(std::iter::once(json!({
            "family": "Latin Modern Math",
            "style": "normal",
            "status": "loaded",
            "check": true,
        })))
        .collect();
    let used: Vec<Value> = BUNDLED_FACES
        .iter()
        .map(|(family, style)| json!({ "family": family, "style": style }))
        .collect();
    let blocks = vec![
        block(
            None,
            "body>h2",
            "alfa",
            20.0,
            68.0,
            json!({
                "fontSize": 24.0,
                "lineHeight": 48.0,
                "marginBottom": 24.0,
                "fontFamily": "Source Sans 3",
                "fontWeight": 600.0,
                "lines": [line(28.0, 60.0, 20.0, 200.0)],
            }),
        ),
        block(
            None,
            "body>p",
            "bravo",
            92.0,
            116.0,
            json!({ "lines": [line(93.0, 115.0, 20.0, 300.0)] }),
        ),
        block(
            None,
            "body>p",
            "charlie",
            116.0,
            140.0,
            json!({
                "textIndent": 24.0,
                "marginBottom": 24.0,
                "lines": [line(117.0, 139.0, 44.0, 300.0)],
            }),
        ),
        block(
            None,
            "body>blockquote",
            "delta",
            164.0,
            212.0,
            json!({ "marginBottom": 24.0 }),
        ),
        block(
            Some(3),
            "body>blockquote>p",
            "delta",
            164.0,
            188.0,
            json!({ "left": 44.0, "right": 1236.0, "lines": [line(165.0, 187.0, 44.0, 300.0)] }),
        ),
        block(
            Some(3),
            "body>blockquote>p",
            "echo",
            188.0,
            212.0,
            json!({
                "textIndent": 24.0,
                "left": 44.0,
                "right": 1236.0,
                "lines": [line(189.0, 211.0, 68.0, 300.0)],
            }),
        ),
        block(
            None,
            "body>table",
            "hotel",
            236.0,
            333.0,
            json!({ "marginBottom": 23.0, "rows": 2 }),
        ),
        block(
            None,
            "body>p",
            "foxtrot",
            356.0,
            380.0,
            json!({ "marginBottom": 24.0, "lines": [line(357.0, 379.0, 20.0, 300.0)] }),
        ),
        block(
            None,
            "body>hr",
            "",
            404.0,
            428.0,
            json!({ "marginTop": 24.0, "borderTop": 1.0, "lines": [] }),
        ),
        block(
            None,
            "body>p",
            "golf",
            428.0,
            452.0,
            json!({
                "marginBottom": 24.0,
                "code": {
                    "top": 430.0,
                    "bottom": 452.0,
                    "left": 60.0,
                    "right": 100.0,
                    "fontSize": 14.0,
                    "fontFamily": "Source Code Pro",
                    "fontStyle": "normal",
                },
                "lines": [line(429.0, 452.0, 20.0, 300.0)],
            }),
        ),
        block(
            None,
            "body>p",
            "§",
            476.0,
            500.0,
            json!({
                "classes": ["wolf-scene-marker"],
                "textAlign": "center",
                "marginBottom": 24.0,
                "lines": [line(477.0, 499.0, 630.0, 650.0)],
            }),
        ),
        block(
            None,
            "body>h3",
            "india",
            524.0,
            548.0,
            json!({
                "marginTop": 24.0,
                "fontSize": 20.0,
                "fontFamily": "Source Sans 3",
                "fontWeight": 600.0,
                "lines": [line(525.0, 547.0, 20.0, 200.0)],
            }),
        ),
    ];
    json!({
        "root": { "top": 0.0, "paddingTop": 20.0 },
        "body": {
            "top": 20.0,
            "bottom": 548.0,
            "paddingTop": 0.0,
            "paddingBottom": 0.0,
            "background": "rgb(27, 27, 27)",
            "color": "rgb(212, 212, 212)",
        },
        "blocks": blocks,
        "faces": faces,
        "used": used,
    })
}

/// The sorted, de-duplicated `(rule, block)` pairs `check` finds in `page` under `fixture`.
fn violations(fixture: &Fixture, page: &Value) -> BTreeSet<(Rule, String)> {
    check(fixture, &page.to_string())
        .unwrap_or_else(|e| panic!("check must judge the page's metrics, but it erred: {e}"))
        .into_iter()
        .map(|v| (v.rule, v.block))
        .collect()
}

/// Asserts that `page` breaks exactly `expected` under [`conforming_fixture`].
fn assert_breaks(case: &str, page: &Value, expected: &[(Rule, &str)]) {
    let found = violations(&conforming_fixture(), page);
    let expected: BTreeSet<(Rule, String)> = expected
        .iter()
        .map(|&(rule, block)| (rule, block.to_string()))
        .collect();
    assert_eq!(
        found, expected,
        "{case}: check found the (rule, block) pairs on the left, and the one change this case \
         makes to the conforming page breaks those on the right. An expected pair missing means \
         the checker does not see that change under that rule; an extra pair means it blames the \
         change on another rule or block, or reports a block of the unchanged page."
    );
}

/// K1: the faces the checker demands are the text faces the page's head declares.
#[test]
fn bundled_faces_are_the_heads_text_faces() {
    let head = preview_head(PreviewTheme::Default);
    for (family, style) in BUNDLED_FACES {
        let rule = format!("font-family:'{family}';font-weight:200 900;font-style:{style};");
        assert!(
            head.contains(&rule),
            "BUNDLED_FACES holds ({family:?}, {style:?}), but the preview head declares no face \
             `{rule}`: the checker would demand a face no page loads, or the head has dropped one."
        );
    }
}

/// K2: every fixture parses whole, and only the faces fixture asks for every face.
#[test]
fn every_fixture_parses() {
    for (name, text) in FIXTURES {
        let fixture = Fixture::parse(text)
            .unwrap_or_else(|e| panic!("fixture {name}.markdown must parse, but parse said: {e}"));
        assert_eq!(
            fixture.source(),
            text,
            "fixture {name}.markdown: source() must be the whole text, expectation block \
             included, since the DOM tests render it whole; left is source(), right the file."
        );
        assert_eq!(
            fixture.every_face(),
            name == "faces",
            "fixture {name}.markdown: every_face() read {}, and only faces.markdown declares \
             `every-face`.",
            fixture.every_face()
        );
    }
}

/// K3: an expectation block with an unknown word, or a label given twice, is refused.
#[test]
fn parse_rejects_an_unknown_word_and_a_repeated_label() {
    let unknown = "bravo lima.\n\n<!-- expect\nbravo wide\n-->\n";
    assert!(
        Fixture::parse(unknown).is_err(),
        "an expectation of the unknown word `wide` parsed, so a misspelt expectation would be \
         dropped and its paragraph judged as if unmarked."
    );
    let repeated = "bravo lima.\n\n<!-- expect\nbravo indent\nbravo indent\n-->\n";
    assert!(
        Fixture::parse(repeated).is_err(),
        "an expectation block naming `bravo` twice parsed, so one label's two lines could \
         disagree without an error."
    );
}

/// K4: the conforming page breaks nothing.
#[test]
fn a_page_on_every_rule_has_no_violation() {
    let found = check(&conforming_fixture(), &conforming_page().to_string())
        .unwrap_or_else(|e| panic!("check must judge the conforming page, but it erred: {e}"));
    let listed: Vec<String> = found.iter().map(ToString::to_string).collect();
    assert!(
        found.is_empty(),
        "the conforming page keeps every rule, yet check reported {} violation(s): {listed:#?}",
        found.len()
    );
}

/// K5: a block one pixel below the grid breaks the baseline grid.
#[test]
fn an_off_grid_block_breaks_the_baseline_grid() {
    let mut page = conforming_page();
    page["blocks"][7]["top"] = json!(357.0);
    page["blocks"][7]["bottom"] = json!(381.0);
    assert_breaks(
        "K5",
        &page,
        &[(Rule::BaselineGrid, "body>p #7 \"foxtrot\"")],
    );
}

/// K6: an h2 whose bottom margin is not the heading table's breaks the baseline grid.
#[test]
fn a_heading_margin_off_the_table_breaks_the_baseline_grid() {
    let mut page = conforming_page();
    page["blocks"][0]["marginBottom"] = json!(12.0);
    assert_breaks("K6", &page, &[(Rule::BaselineGrid, "body>h2 #0 \"alfa\"")]);
}

/// K7: a paragraph its fixture marks `indent` with no indent breaks the paragraph rule.
#[test]
fn a_missing_indent_breaks_the_paragraph_rule() {
    let mut page = conforming_page();
    page["blocks"][2]["textIndent"] = json!(0.0);
    assert_breaks("K7", &page, &[(Rule::Paragraphs, "body>p #2 \"charlie\"")]);
}

/// K8: an indent on a paragraph its fixture does not mark `indent` breaks the paragraph rule.
#[test]
fn an_unexpected_indent_breaks_the_paragraph_rule() {
    let mut page = conforming_page();
    page["blocks"][1]["textIndent"] = json!(24.0);
    assert_breaks("K8", &page, &[(Rule::Paragraphs, "body>p #1 \"bravo\"")]);
}

/// K9: a bottom margin on a paragraph its fixture marks `tight` breaks the paragraph rule.
#[test]
fn a_tight_paragraph_with_space_below_breaks_the_paragraph_rule() {
    let mut page = conforming_page();
    page["blocks"][1]["marginBottom"] = json!(24.0);
    assert_breaks("K9", &page, &[(Rule::Paragraphs, "body>p #1 \"bravo\"")]);
}

/// K10: a scene marker set at the start of its line breaks the scene breaks.
#[test]
fn an_uncentred_scene_marker_breaks_the_scene_breaks() {
    let mut page = conforming_page();
    page["blocks"][10]["textAlign"] = json!("start");
    page["blocks"][10]["lines"] = json!([line(477.0, 499.0, 20.0, 40.0)]);
    assert_breaks("K10", &page, &[(Rule::SceneBreaks, "body>p #10 \"§\"")]);
}

/// K11: a two-row table one pixel taller than its compensated height breaks border compensation.
#[test]
fn a_table_off_its_compensation_breaks_border_compensation() {
    let mut page = conforming_page();
    page["blocks"][6]["bottom"] = json!(334.0);
    assert_breaks(
        "K11",
        &page,
        &[(Rule::BorderCompensation, "body>table #6 \"hotel\"")],
    );
}

/// K12: a rule one pixel short of its 24 px box breaks border compensation, and the grid at its
/// bottom.
#[test]
fn a_rule_off_its_box_breaks_border_compensation() {
    let mut page = conforming_page();
    page["blocks"][8]["bottom"] = json!(427.0);
    assert_breaks(
        "K12",
        &page,
        &[
            (Rule::BaselineGrid, "body>hr #8 \"\""),
            (Rule::BorderCompensation, "body>hr #8 \"\""),
        ],
    );
}

/// K13: a one-line paragraph with code a pixel taller than its line breaks inline-code leading,
/// and the grid at its bottom.
#[test]
fn a_code_line_taller_than_its_lines_breaks_inline_code_leading() {
    let mut page = conforming_page();
    page["blocks"][9]["bottom"] = json!(453.0);
    assert_breaks(
        "K13",
        &page,
        &[
            (Rule::BaselineGrid, "body>p #9 \"golf\""),
            (Rule::InlineCodeLeading, "body>p #9 \"golf\""),
        ],
    );
}

/// K14: padding on the body breaks the edge rules, at the body.
#[test]
fn a_padded_body_breaks_the_edge_rules() {
    let mut page = conforming_page();
    page["body"]["paddingTop"] = json!(48.0);
    assert_breaks("K14", &page, &[(Rule::EdgeRules, "body")]);
}

/// K15: a used face whose load failed breaks the faces, at that face, though `check()` says
/// true.
#[test]
fn a_used_face_that_failed_to_load_breaks_the_faces() {
    let mut page = conforming_page();
    let faces = page["faces"].as_array_mut().expect("faces is an array");
    let italic = faces
        .iter_mut()
        .find(|f| f["family"] == "Source Serif 4" && f["style"] == "italic")
        .expect("the conforming page declares Source Serif 4 italic");
    italic["status"] = json!("error");
    assert_breaks("K15", &page, &[(Rule::Faces, "Source Serif 4 italic")]);
}

/// K16: a heading set in a family other than the heading face breaks the faces, at that heading.
#[test]
fn a_heading_in_another_family_breaks_the_faces() {
    let mut page = conforming_page();
    page["blocks"][0]["fontFamily"] = json!("Helvetica");
    assert_breaks("K16", &page, &[(Rule::Faces, "body>h2 #0 \"alfa\"")]);
}

/// K17: an expectation whose label no paragraph carries is an error, not a pass.
#[test]
fn a_label_no_paragraph_carries_is_an_error() {
    let text = CONFORMING_FIXTURE.replace("-->\n", "zulu indent\n-->\n");
    let fixture = Fixture::parse(&text)
        .unwrap_or_else(|e| panic!("the fixture with `zulu indent` must parse, but: {e}"));
    let result = check(&fixture, &conforming_page().to_string());
    assert!(
        matches!(
            &result,
            Err(CheckError::Label { label, matches: 0 }) if label == "zulu"
        ),
        "an expectation for `zulu`, which no paragraph's first word is, gave {result:?}, not \
         Err(Label {{ label: \"zulu\", matches: 0 }}): an Ok means the expectation was dropped \
         unchecked; another Err names the wrong cause."
    );
}

/// K18: metrics that are not the script's JSON are an error, never an empty list of violations.
#[test]
fn metrics_that_are_not_the_scripts_json_are_an_error() {
    let result = check(&conforming_fixture(), "{}");
    assert!(
        matches!(result, Err(CheckError::Metrics(_))),
        "check of `{{}}`, which holds none of the script's keys, gave {result:?}, not \
         Err(Metrics(_)): an Ok means a page whose script returned nothing would pass every rule."
    );
}

/// K19: an `every-face` page that never uses one bundled face breaks the faces, at that face.
#[test]
fn an_every_face_page_missing_a_face_breaks_the_faces() {
    let mut page = conforming_page();
    page["used"]
        .as_array_mut()
        .expect("used is an array")
        .retain(|u| !(u["family"] == "Source Code Pro" && u["style"] == "italic"));
    assert_breaks("K19", &page, &[(Rule::Faces, "Source Code Pro italic")]);
}

/// K20: a heading two lines below the block before it breaks the baseline grid, though its
/// margins are the heading table's.
#[test]
fn a_heading_two_lines_below_the_block_before_it_breaks_the_baseline_grid() {
    let mut page = conforming_page();
    page["blocks"][11]["top"] = json!(548.0);
    page["blocks"][11]["bottom"] = json!(572.0);
    page["body"]["bottom"] = json!(572.0);
    assert_breaks(
        "K20",
        &page,
        &[(Rule::BaselineGrid, "body>h3 #11 \"india\"")],
    );
}

/// K21: a heading flush with the block before it breaks the baseline grid, though its margins
/// are the heading table's.
#[test]
fn a_heading_flush_with_the_block_before_it_breaks_the_baseline_grid() {
    let mut page = conforming_page();
    page["blocks"][11]["top"] = json!(500.0);
    page["blocks"][11]["bottom"] = json!(524.0);
    page["body"]["bottom"] = json!(524.0);
    assert_breaks(
        "K21",
        &page,
        &[(Rule::BaselineGrid, "body>h3 #11 \"india\"")],
    );
}
