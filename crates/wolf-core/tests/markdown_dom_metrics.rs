//! Tests of `wolf_core::markdown::dom_metrics`: the stylesheet fixtures under
//! `testdata/stylesheet/` parse, and `check` judges hand-built metrics against the rules of
//! specs/markdown-stylesheet.md, naming each violation's rule and block.
//!
//! Pure: no Neovim and no web view. The metrics here stand in for `MEASURE_SCRIPT`'s JSON, so
//! they test the checker alone; what a real page lays out is the front-ends' DOM tests', which
//! load these fixtures.
//!
//! Every `check` case starts from [`conforming_page`], or from [`note_page`] for a footnote
//! definition's label, each a page that keeps every rule, changes the readings its case is about,
//! and compares the violations' `(rule, block)` pairs with the set that change breaks, so a case
//! fails both when the change goes unseen and when it is blamed elsewhere.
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
//! | K22 | [`a_colour_off_its_root_property_breaks_the_colour_rule`] |
//! | K23 | [`a_page_whose_root_carries_no_colour_takes_its_palettes`] |
//! | K24 | [`a_root_carrying_some_colours_breaks_the_colour_rule`] |
//! | K25 | [`every_colour_asks_for_each_coloured_element`] |
//! | K26 | [`a_code_box_outside_its_block_breaks_inline_code_leading`] |
//! | K27 | [`a_code_box_shorter_than_its_font_breaks_inline_code_leading`] |
//! | K28 | [`a_paragraph_off_the_table_breaks_the_baseline_grid`] |
//! | K29 | [`a_scene_marker_line_off_centre_breaks_the_scene_breaks`] |
//! | K30 | [`a_rule_off_its_border_or_margins_breaks_border_compensation`] |
//! | K31 | [`a_last_block_off_the_bodys_bottom_breaks_the_edge_rules`] |
//! | K32 | [`a_paragraph_in_another_family_breaks_the_faces`] |
//! | K33 | [`a_heading_off_its_weight_breaks_the_faces`] |
//! | K34 | [`a_page_whose_blocks_are_not_the_fixtures_is_an_error`] |
//! | K35 | [`an_opening_heading_with_a_top_margin_breaks_the_grid_and_the_edge_rules`] |
//! | K36 | [`parse_requires_one_blocks_line_with_its_tags`] |
//! | K37 | [`a_line_with_a_script_taller_than_its_lines_breaks_superscript_leading`] |
//! | K38 | [`a_script_box_above_its_line_breaks_superscript_leading`] |
//! | K39 | [`a_script_box_below_its_line_breaks_superscript_leading`] |
//! | K40 | [`a_script_link_a_point_misses_breaks_superscript_leading`] |
//! | K41 | [`a_script_box_past_a_headings_line_breaks_nothing`] |
//! | K42 | [`a_page_of_notes_has_no_violation`] |
//! | K43 | [`a_label_above_its_paragraphs_first_line_breaks_footnote_labels`] |
//! | K44 | [`a_first_line_below_its_label_breaks_footnote_labels`] |
//! | K45 | [`a_first_line_under_its_label_breaks_footnote_labels`] |
//! | K46 | [`a_first_line_indented_past_its_gap_breaks_footnote_labels`] |
//! | K47 | [`a_later_line_off_the_definitions_edge_breaks_footnote_labels`] |
//! | K48 | [`a_label_off_a_references_place_breaks_footnote_labels`] |
//! | K49 | [`a_label_off_the_definitions_edge_breaks_footnote_labels`] |
//! | K50 | [`a_first_list_beside_its_label_breaks_footnote_labels`] |
//! | K51 | [`an_empty_definition_two_lines_tall_breaks_footnote_labels`] |
//! | K52 | [`a_cell_script_box_above_its_line_breaks_superscript_leading`] |
//! | K53 | [`a_cell_script_box_below_its_line_breaks_superscript_leading`] |
//! | K54 | [`a_table_with_scripts_out_of_their_lines_reports_each`] |
//! | K55 | [`a_cell_script_link_a_point_misses_breaks_superscript_leading`] |
//! | K56 | [`a_script_or_cell_missing_a_key_is_an_error`] |
//! | K57 | [`a_cell_script_on_its_cells_second_line_breaks_nothing`] |

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use wolf_core::markdown::dom_metrics::{check, CheckError, Fixture, Rule, BUNDLED_FACES};
use wolf_core::markdown::{preview_head, PreviewTheme};

/// The variable Bazel names the stylesheet fixtures' runfiles in, separated by spaces.
const FIXTURES_ENV: &str = "WOLF_TEST_STYLESHEET_FIXTURES";

/// Every `.markdown` fixture of `testdata/stylesheet/` as (file stem, text), sorted by stem, as
/// the front-ends' DOM tests load them: under Bazel the runfiles [`FIXTURES_ENV`] lists, relative
/// to the test's working directory, else the directory beside `CARGO_MANIFEST_DIR`. Panics as a
/// premise when it finds none, so that no test over them passes on an empty read.
fn fixtures() -> Vec<(String, String)> {
    let paths: Vec<PathBuf> = match std::env::var(FIXTURES_ENV) {
        Ok(listed) if !listed.trim().is_empty() => {
            listed.split_whitespace().map(PathBuf::from).collect()
        }
        _ => {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata/stylesheet");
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
         testdata/stylesheet/ under Cargo, so every test over the fixtures would pass on none"
    );
    found
}

/// Each colour the colour rule judges, re-typed from the spec's Colours table: the element as
/// `MEASURE_SCRIPT` names it under `colours`, its computed style property, and the root's custom
/// property that gives it.
const COLOUR_READINGS: [(&str, &str, &str); 23] = [
    ("root", "colorScheme", "--wolf-color-scheme"),
    ("body", "color", "--wolf-normal-fg"),
    ("body", "backgroundColor", "--wolf-normal-bg"),
    ("h1", "color", "--wolf-h1"),
    ("h2", "color", "--wolf-h2"),
    ("h3", "color", "--wolf-h3"),
    ("h4", "color", "--wolf-h4"),
    ("h5", "color", "--wolf-h5"),
    ("h6", "color", "--wolf-h6"),
    ("a", "color", "--wolf-link"),
    ("a", "textDecorationLine", "--wolf-link-decoration"),
    ("code", "color", "--wolf-code-fg"),
    ("code", "backgroundColor", "--wolf-code-bg"),
    ("pre", "backgroundColor", "--wolf-pre-bg"),
    ("blockquote", "color", "--wolf-quote"),
    ("th", "borderTopColor", "--wolf-rule"),
    ("th", "backgroundColor", "--wolf-th-bg"),
    ("td", "borderTopColor", "--wolf-rule"),
    ("hr", "borderTopColor", "--wolf-rule"),
    ("p::highlight(wolf-search)", "color", "--wolf-search-fg"),
    (
        "p::highlight(wolf-search)",
        "backgroundColor",
        "--wolf-search-bg",
    ),
    (
        "p::highlight(wolf-cur-search)",
        "color",
        "--wolf-cur-search-fg",
    ),
    (
        "p::highlight(wolf-cur-search)",
        "backgroundColor",
        "--wolf-cur-search-bg",
    ),
];

/// The colour custom properties [`conforming_page`]'s root carries, each distinct from every
/// other and from its palette value: the property, its value on the root, and what WebKit
/// computes from it.
const CARRIED: [Row; 21] = [
    ("--wolf-color-scheme", "dark", "dark"),
    ("--wolf-normal-fg", "#d0d1d2", "rgb(208, 209, 210)"),
    ("--wolf-normal-bg", "#101112", "rgb(16, 17, 18)"),
    ("--wolf-h1", "#e10101", "rgb(225, 1, 1)"),
    ("--wolf-h2", "#e20202", "rgb(226, 2, 2)"),
    ("--wolf-h3", "#e30303", "rgb(227, 3, 3)"),
    ("--wolf-h4", "#e40404", "rgb(228, 4, 4)"),
    ("--wolf-h5", "#e50505", "rgb(229, 5, 5)"),
    ("--wolf-h6", "#e60606", "rgb(230, 6, 6)"),
    ("--wolf-link", "#4a7001", "rgb(74, 112, 1)"),
    ("--wolf-link-decoration", "underline", "underline"),
    ("--wolf-code-fg", "#6dce01", "rgb(109, 206, 1)"),
    ("--wolf-code-bg", "#2d2e01", "rgb(45, 46, 1)"),
    ("--wolf-pre-bg", "#252501", "rgb(37, 37, 1)"),
    ("--wolf-quote", "#ffde01", "rgb(255, 222, 1)"),
    ("--wolf-rule", "#7f7f8c", "rgb(127, 127, 140)"),
    ("--wolf-th-bg", "#c2bfa5", "rgb(194, 191, 165)"),
    ("--wolf-search-fg", "#5a5a03", "rgb(90, 90, 3)"),
    ("--wolf-search-bg", "#1a1a03", "rgb(26, 26, 3)"),
    ("--wolf-cur-search-fg", "#5b5b04", "rgb(91, 91, 4)"),
    ("--wolf-cur-search-bg", "#1b1b04", "rgb(27, 27, 4)"),
];

/// Each colour property's palette value as WebKit computes it, dark then light: what a page
/// whose root carries none of them shows. Re-typed from `themes/default.css`.
const PALETTE: [Row; 21] = [
    ("--wolf-color-scheme", "light dark", "light dark"),
    ("--wolf-normal-fg", "rgb(212, 212, 212)", "rgb(31, 31, 31)"),
    ("--wolf-normal-bg", "rgb(27, 27, 27)", "rgb(244, 244, 244)"),
    ("--wolf-h1", "rgb(255, 255, 255)", "rgb(17, 17, 17)"),
    ("--wolf-h2", "rgb(255, 255, 255)", "rgb(17, 17, 17)"),
    ("--wolf-h3", "rgb(255, 255, 255)", "rgb(17, 17, 17)"),
    ("--wolf-h4", "rgb(255, 255, 255)", "rgb(17, 17, 17)"),
    ("--wolf-h5", "rgb(255, 255, 255)", "rgb(17, 17, 17)"),
    ("--wolf-h6", "rgb(255, 255, 255)", "rgb(17, 17, 17)"),
    ("--wolf-link", "rgb(78, 161, 255)", "rgb(9, 105, 218)"),
    ("--wolf-link-decoration", "none", "none"),
    ("--wolf-code-fg", "rgb(230, 230, 230)", "rgb(31, 31, 31)"),
    ("--wolf-code-bg", "rgb(43, 43, 43)", "rgb(232, 232, 232)"),
    ("--wolf-pre-bg", "rgb(37, 37, 37)", "rgb(255, 255, 255)"),
    ("--wolf-quote", "rgb(168, 168, 168)", "rgb(101, 101, 101)"),
    ("--wolf-rule", "rgb(58, 58, 58)", "rgb(208, 208, 208)"),
    ("--wolf-th-bg", "rgb(38, 38, 38)", "rgb(234, 234, 234)"),
    ("--wolf-search-fg", "rgb(212, 212, 212)", "rgb(31, 31, 31)"),
    ("--wolf-search-bg", "rgb(78, 51, 23)", "rgb(249, 243, 195)"),
    (
        "--wolf-cur-search-fg",
        "rgb(212, 212, 212)",
        "rgb(31, 31, 31)",
    ),
    (
        "--wolf-cur-search-bg",
        "rgb(150, 90, 13)",
        "rgb(253, 224, 152)",
    ),
];

/// The layout declarations a front-end's root style carries ahead of any colour.
const LAYOUT_STYLE: &str = "box-sizing:border-box;padding:20px 20px 0;max-width:1280px";

/// [`LAYOUT_STYLE`] followed by each of `carried`'s properties at its root value.
fn root_style(carried: &[Row]) -> String {
    std::iter::once(LAYOUT_STYLE.to_string())
        .chain(
            carried
                .iter()
                .map(|(property, value, _)| format!("{property}:{value}")),
        )
        .collect::<Vec<_>>()
        .join(";")
}

/// `MEASURE_SCRIPT`'s `colours` object with every element present, each reading
/// [`COLOUR_READINGS`] names given by `reading` from its property.
fn colour_readings(reading: impl Fn(&str) -> String) -> Value {
    let mut elements: BTreeMap<&str, serde_json::Map<String, Value>> = BTreeMap::new();
    for (element, style, property) in COLOUR_READINGS {
        elements
            .entry(element)
            .or_default()
            .insert(style.to_string(), json!(reading(property)));
    }
    json!(elements)
}

/// A row of [`CARRIED`] or [`PALETTE`]: a property and two values.
type Row = (&'static str, &'static str, &'static str);

/// A row's first value: [`CARRIED`]'s root value, or [`PALETTE`]'s dark one.
fn first(row: &Row) -> &'static str {
    row.1
}

/// A row's second value: [`CARRIED`]'s computed value, or [`PALETTE`]'s light one.
fn second(row: &Row) -> &'static str {
    row.2
}

/// The value `table` gives `property` in the column `pick` takes. Panics when it has none.
fn value_of(table: &[Row], property: &str, pick: fn(&Row) -> &'static str) -> String {
    let row = table
        .iter()
        .find(|row| row.0 == property)
        .unwrap_or_else(|| panic!("the table holds no {property}"));
    pick(row).to_string()
}

/// [`conforming_page`] with no colour property on its root, under `scheme`, its elements in
/// that scheme's palette colours.
fn palette_page(scheme: &str, style: &str) -> Value {
    let pick: fn(&Row) -> &'static str = if scheme == "dark" { first } else { second };
    let mut page = conforming_page();
    page["root"]["style"] = json!(style);
    page["scheme"] = json!(scheme);
    page["colours"] = colour_readings(|property| value_of(&PALETTE, property, pick));
    page
}

/// The expectations [`conforming_page`] keeps: its top-level blocks, which of its paragraphs
/// are tight, indented and centred, and that it uses every bundled face.
const CONFORMING_FIXTURE: &str = "<!-- expect\nblocks h2 p p blockquote table p hr p p h3\n\
                                  every-face\nbravo tight\ncharlie indent\ndelta tight\n\
                                  echo indent\n§ centred\n-->\n";

/// The tags of [`CONFORMING_FIXTURE`]'s `blocks` line, re-typed.
const CONFORMING_TAGS: [&str; 10] = [
    "h2",
    "p",
    "p",
    "blockquote",
    "table",
    "p",
    "hr",
    "p",
    "p",
    "h3",
];

/// [`CONFORMING_FIXTURE`], parsed.
fn conforming_fixture() -> Fixture {
    Fixture::parse(CONFORMING_FIXTURE)
        .unwrap_or_else(|e| panic!("the conforming fixture must parse, but parse said: {e}"))
}

/// A line box from `top` to `bottom` and `left` to `right`.
fn line(top: f64, bottom: f64, left: f64, right: f64) -> Value {
    json!({ "top": top, "bottom": bottom, "left": left, "right": right })
}

/// A `sup` or `sub` of a block's `scripts`, `tag`, a footnote reference when `reference`, with its
/// box from `top` to `bottom` and `hit`, whether a point at the centre of its link hits that link,
/// `None` for no link in view, in no table cell.
fn script(tag: &str, reference: bool, top: f64, bottom: f64, hit: Option<bool>) -> Value {
    json!({
        "tag": tag,
        "reference": reference,
        "top": top,
        "bottom": bottom,
        "left": 200.0,
        "right": 206.0,
        "hit": hit,
        "cell": null,
    })
}

/// `script` as a table's, in the cell `tag` whose text's first word is `label` and whose border
/// box's top is `top`, under a 1 px border and a 12 px padding at the body's 24 px leading, as
/// `base.css` sets a cell.
fn in_cell(mut script: Value, tag: &str, label: &str, top: f64) -> Value {
    script["cell"] = json!({
        "tag": tag,
        "label": label,
        "top": top,
        "borderTop": 1.0,
        "paddingTop": 12.0,
        "lineHeight": 24.0,
    });
    script
}

/// The block a violation in [`conforming_page`]'s header cell names.
const TH: &str = "body>table #6 \"hotel\" > th \"hotel1\"";

/// The block a violation in [`conforming_page`]'s body cell names.
const TD: &str = "body>table #6 \"hotel\" > td \"kilo2\"";

/// A footnote definition's `note`: its label's text box from `top` to `bottom` and `left` to
/// `right`, and `space`, a space's advance in the face of the definition's first block, `None`
/// when that is not a paragraph.
fn note(top: f64, bottom: f64, left: f64, right: f64, space: Option<f64>) -> Value {
    json!({ "top": top, "bottom": bottom, "left": left, "right": right, "space": space })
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
        "scripts": [],
        "note": null,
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
/// loaded, and the math face declared but unused. Its table's header cell and body cell each hold
/// a footnote reference whose box stands 0.976 below its cell's line's top and 6.572 above its
/// bottom. Its root carries every colour property of [`CARRIED`], under the dark scheme, and every
/// coloured element is on it in its property's colour.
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
            json!({
                "marginBottom": 23.0,
                "rows": 2,
                "scripts": [
                    in_cell(
                        script("sup", true, 249.976, 266.428, Some(true)),
                        "th",
                        "hotel1",
                        236.0,
                    ),
                    in_cell(
                        script("sup", true, 297.976, 314.428, Some(true)),
                        "td",
                        "kilo2",
                        284.0,
                    ),
                ],
            }),
        ),
        block(
            None,
            "body>p",
            "foxtrot",
            356.0,
            380.0,
            json!({
                "marginBottom": 24.0,
                "lines": [line(357.0, 379.0, 20.0, 300.0)],
                "scripts": [script("sup", true, 357.0, 373.5, Some(true))],
            }),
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
        "root": { "top": 0.0, "paddingTop": 20.0, "style": root_style(&CARRIED) },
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
        "scheme": "dark",
        "colours": colour_readings(|property| value_of(&CARRIED, property, second)),
    })
}

/// The expectations [`note_page`] keeps: its top-level blocks, a paragraph and three footnote
/// definitions.
const NOTE_FIXTURE: &str = "<!-- expect\nblocks p div div div\n-->\n";

/// [`NOTE_FIXTURE`], parsed.
fn note_fixture() -> Fixture {
    Fixture::parse(NOTE_FIXTURE)
        .unwrap_or_else(|e| panic!("the note fixture must parse, but parse said: {e}"))
}

/// A page that keeps every rule under [`NOTE_FIXTURE`], with [`conforming_page`]'s root, faces
/// and colours and a body from 20 to 236: a paragraph whose footnote reference's box stands
/// 0.976 below its line's top and 6.572 above its bottom; a definition whose label stands at its
/// left edge, in that place in its paragraph's first line, 3.724 before the line's text against a
/// space's 3.765, with the paragraph's second line at the edge; a definition opening with a list
/// a line below its label; and a definition holding no block, one line tall, which ends the page.
fn note_page() -> Value {
    let blocks = vec![
        block(
            None,
            "body>p",
            "alfa",
            20.0,
            44.0,
            json!({
                "marginBottom": 24.0,
                "lines": [line(21.0, 43.0, 20.0, 300.0)],
                "scripts": [script("sup", true, 20.976, 37.428, Some(true))],
            }),
        ),
        block(
            None,
            "body>div",
            "1bravo",
            68.0,
            116.0,
            json!({
                "scripts": [script("sup", false, 68.0, 92.0, None)],
                "note": note(68.976, 85.428, 20.0, 26.464, Some(3.765)),
            }),
        ),
        block(
            Some(1),
            "body>div>p",
            "bravo",
            68.0,
            116.0,
            json!({
                "marginBottom": 24.0,
                "lines": [
                    line(69.031, 90.969, 30.188, 1260.0),
                    line(93.031, 114.969, 20.0, 600.0),
                ],
            }),
        ),
        block(
            None,
            "body>div",
            "2golf",
            140.0,
            188.0,
            json!({
                "scripts": [script("sup", false, 140.976, 157.428, None)],
                "note": note(140.976, 157.428, 20.0, 26.464, None),
            }),
        ),
        block(
            Some(3),
            "body>div>ul",
            "golf",
            164.0,
            188.0,
            json!({ "marginBottom": 24.0 }),
        ),
        block(
            Some(4),
            "body>div>ul>li",
            "golf",
            164.0,
            188.0,
            json!({ "left": 52.0, "lines": [line(165.0, 187.0, 52.0, 300.0)] }),
        ),
        block(
            None,
            "body>div",
            "3",
            212.0,
            236.0,
            json!({
                "lines": [line(212.976, 229.428, 20.0, 26.464)],
                "scripts": [script("sup", false, 212.976, 229.428, None)],
                "note": note(212.976, 229.428, 20.0, 26.464, None),
            }),
        ),
    ];
    let mut page = conforming_page();
    page["body"]["bottom"] = json!(236.0);
    page["blocks"] = json!(blocks);
    page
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
    assert_breaks_under(&conforming_fixture(), case, page, expected);
}

/// Asserts that `page` breaks exactly `expected` under `fixture`.
fn assert_breaks_under(fixture: &Fixture, case: &str, page: &Value, expected: &[(Rule, &str)]) {
    let found = violations(fixture, page);
    let expected: BTreeSet<(Rule, String)> = expected
        .iter()
        .map(|&(rule, block)| (rule, block.to_string()))
        .collect();
    assert_eq!(
        found, expected,
        "{case}: check found the (rule, block) pairs on the left, and the one change this case \
         makes to the page it starts from breaks those on the right. An expected pair missing \
         means the checker does not see that change under that rule; an extra pair means it \
         blames the change on another rule or block, or reports a block of the unchanged page."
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

/// K2: every fixture of `testdata/stylesheet/` parses whole, only the faces fixture asks for
/// every face, and only the colours fixture for every coloured element.
#[test]
fn every_fixture_parses() {
    for (name, text) in fixtures() {
        let fixture = Fixture::parse(&text)
            .unwrap_or_else(|e| panic!("fixture {name}.markdown must parse, but parse said: {e}"));
        assert_eq!(
            fixture.source(),
            text.as_str(),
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
        assert_eq!(
            fixture.every_colour(),
            name == "colours",
            "fixture {name}.markdown: every_colour() read {}, and only colours.markdown declares \
             `every-colour`.",
            fixture.every_colour()
        );
    }
}

/// K3: an expectation block with an unknown word, or a label given twice, is refused.
#[test]
fn parse_rejects_an_unknown_word_and_a_repeated_label() {
    let unknown = "bravo lima.\n\n<!-- expect\nblocks p\nbravo wide\n-->\n";
    assert!(
        Fixture::parse(unknown).is_err(),
        "an expectation of the unknown word `wide` parsed, so a misspelt expectation would be \
         dropped and its paragraph judged as if unmarked."
    );
    let repeated = "bravo lima.\n\n<!-- expect\nblocks p\nbravo indent\nbravo indent\n-->\n";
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

/// K22: each coloured element computing a colour other than its root property's breaks the
/// colour rule, at that element alone. The wrong colour is the dark palette's, which an element
/// whose stylesheet ignores the root's property shows.
#[test]
fn a_colour_off_its_root_property_breaks_the_colour_rule() {
    for (element, style, property) in COLOUR_READINGS {
        let wrong = value_of(&PALETTE, property, first);
        let mut page = conforming_page();
        page["colours"][element][style] = json!(wrong);
        assert_breaks(
            &format!(
                "K22, {element}'s {style} read {wrong} where the root's {property} gives another"
            ),
            &page,
            &[(Rule::Colours, element)],
        );
    }
}

/// K23: a page whose root carries no colour property is judged against the palette of its
/// scheme, dark and light, and one element off that palette breaks the colour rule.
#[test]
fn a_page_whose_root_carries_no_colour_takes_its_palettes() {
    let dark = palette_page("dark", "");
    assert_breaks("K23, an empty root style and the dark palette", &dark, &[]);
    let mut off = dark.clone();
    off["colours"]["blockquote"]["color"] = json!(value_of(&PALETTE, "--wolf-quote", second));
    assert_breaks(
        "K23, a dark page's quote in the light palette's colour",
        &off,
        &[(Rule::Colours, "blockquote")],
    );

    let light = palette_page("light", LAYOUT_STYLE);
    assert_breaks(
        "K23, a root style of layout alone and the light palette",
        &light,
        &[],
    );
    let mut off = light.clone();
    off["colours"]["pre"]["backgroundColor"] = json!(value_of(&PALETTE, "--wolf-pre-bg", first));
    assert_breaks(
        "K23, a light page's code block in the dark palette's background",
        &off,
        &[(Rule::Colours, "pre")],
    );
}

/// K24: a root that carries some colour properties but not all breaks the colour rule, at the
/// root alone.
#[test]
fn a_root_carrying_some_colours_breaks_the_colour_rule() {
    let partial: Vec<Row> = CARRIED
        .into_iter()
        .filter(|(property, _, _)| *property != "--wolf-quote")
        .collect();
    let mut page = conforming_page();
    page["root"]["style"] = json!(root_style(&partial));
    assert_breaks(
        "K24, a root style carrying every colour property but --wolf-quote",
        &page,
        &[(Rule::Colours, "root")],
    );
}

/// K25: under `every-colour`, a page missing a coloured element breaks the colour rule at that
/// element, and without the word the same page breaks nothing; the word is refused given twice
/// or with a word after it.
#[test]
fn every_colour_asks_for_each_coloured_element() {
    let mut page = conforming_page();
    page["colours"]["hr"] = Value::Null;
    let asking =
        Fixture::parse(&CONFORMING_FIXTURE.replace("every-face\n", "every-face\nevery-colour\n"))
            .unwrap_or_else(|e| {
                panic!("the conforming fixture with `every-colour` must parse: {e}")
            });
    let found = violations(&asking, &page);
    let expected: BTreeSet<(Rule, String)> = [(Rule::Colours, "hr".to_string())].into();
    assert_eq!(
        found, expected,
        "K25: a page with no hr under `every-colour` must break the colour rule at hr alone; \
         left is what check found. An empty left means the word asks for nothing."
    );
    let found = violations(&conforming_fixture(), &page);
    assert!(
        found.is_empty(),
        "K25: without `every-colour` a page with no hr is judged on the elements it has, yet \
         check found {found:?}"
    );

    for (text, what) in [
        (
            "<!-- expect\nblocks p\nevery-colour\nevery-colour\n-->\n",
            "given twice",
        ),
        (
            "<!-- expect\nblocks p\nevery-colour now\n-->\n",
            "with the word `now` after it",
        ),
    ] {
        assert!(
            Fixture::parse(text).is_err(),
            "an expectation block with `every-colour` {what} parsed, so a garbled block would \
             pass for a plain one"
        );
    }
}

/// K26: from the conforming page, a code box reaching above or below its paragraph's box breaks
/// inline-code leading, at that paragraph.
#[test]
fn a_code_box_outside_its_block_breaks_inline_code_leading() {
    for (case, edge, value) in [
        ("K26 (a), the code box above its block", "top", 427.0),
        ("K26 (b), the code box below its block", "bottom", 453.0),
    ] {
        let mut page = conforming_page();
        page["blocks"][9]["code"][edge] = json!(value);
        assert_breaks(
            case,
            &page,
            &[(Rule::InlineCodeLeading, "body>p #9 \"golf\"")],
        );
    }
}

/// K27: from the conforming page, a code box shorter than its font size breaks inline-code
/// leading, at its paragraph.
#[test]
fn a_code_box_shorter_than_its_font_breaks_inline_code_leading() {
    let mut page = conforming_page();
    page["blocks"][9]["code"]["top"] = json!(440.0);
    assert_breaks(
        "K27, a code box 12 px tall at font size 14",
        &page,
        &[(Rule::InlineCodeLeading, "body>p #9 \"golf\"")],
    );
}

/// K28: from the conforming page, a paragraph off the spec table's font size, line height or
/// top margin breaks the baseline grid, at that paragraph. The paragraph holds a superscript, so
/// off its line height it breaks superscript leading too: its height is then other than its one
/// line at its own leading.
#[test]
fn a_paragraph_off_the_table_breaks_the_baseline_grid() {
    let grid = (Rule::BaselineGrid, "body>p #7 \"foxtrot\"");
    let alone = [grid];
    let both = [grid, (Rule::SuperscriptLeading, "body>p #7 \"foxtrot\"")];
    for (case, key, value, expected) in [
        ("K28 (a), font-size 15", "fontSize", 15.0, &alone[..]),
        ("K28 (b), line-height 25", "lineHeight", 25.0, &both[..]),
        ("K28 (c), margin-top 24", "marginTop", 24.0, &alone[..]),
    ] {
        let mut page = conforming_page();
        page["blocks"][7][key] = json!(value);
        assert_breaks(case, &page, expected);
    }
}

/// K29: from the conforming page, a scene marker still set `center` whose one line sits off its
/// block's centre, or which lays out two lines, breaks the scene breaks, at that marker.
#[test]
fn a_scene_marker_line_off_centre_breaks_the_scene_breaks() {
    for (case, lines) in [
        (
            "K29 (a), the marker's line at the start of its block",
            json!([line(477.0, 499.0, 20.0, 40.0)]),
        ),
        (
            "K29 (b), the marker on two line boxes",
            json!([
                line(477.0, 488.0, 630.0, 650.0),
                line(488.0, 499.0, 630.0, 650.0)
            ]),
        ),
    ] {
        let mut page = conforming_page();
        page["blocks"][10]["lines"] = lines;
        assert_breaks(case, &page, &[(Rule::SceneBreaks, "body>p #10 \"§\"")]);
    }
}

/// K30: from the conforming page, a rule with no top border, no top margin or a bottom margin
/// breaks border compensation, at the rule.
#[test]
fn a_rule_off_its_border_or_margins_breaks_border_compensation() {
    for (case, key, value) in [
        ("K30 (a), border-top 0", "borderTop", 0.0),
        ("K30 (b), margin-top 0", "marginTop", 0.0),
        ("K30 (c), margin-bottom 24", "marginBottom", 24.0),
    ] {
        let mut page = conforming_page();
        page["blocks"][8][key] = json!(value);
        assert_breaks(
            case,
            &page,
            &[(Rule::BorderCompensation, "body>hr #8 \"\"")],
        );
    }
}

/// K31: from the conforming page, a last block whose bottom is not the body's, or which keeps a
/// bottom margin, breaks the edge rules at that block; the margin breaks the heading row too.
#[test]
fn a_last_block_off_the_bodys_bottom_breaks_the_edge_rules() {
    let mut page = conforming_page();
    page["body"]["bottom"] = json!(572.0);
    assert_breaks(
        "K31 (a), the body's bottom a line below its last block",
        &page,
        &[(Rule::EdgeRules, "body>h3 #11 \"india\"")],
    );

    let mut page = conforming_page();
    page["blocks"][11]["marginBottom"] = json!(24.0);
    assert_breaks(
        "K31 (b), the last block's margin-bottom 24",
        &page,
        &[
            (Rule::BaselineGrid, "body>h3 #11 \"india\""),
            (Rule::EdgeRules, "body>h3 #11 \"india\""),
        ],
    );
}

/// K32: from the conforming page, a paragraph set in a family other than the body face breaks
/// the faces, at that paragraph.
#[test]
fn a_paragraph_in_another_family_breaks_the_faces() {
    let mut page = conforming_page();
    page["blocks"][1]["fontFamily"] = json!("Helvetica");
    assert_breaks("K32", &page, &[(Rule::Faces, "body>p #1 \"bravo\"")]);
}

/// K33: from the conforming page, a heading at a weight other than 600 breaks the faces, at that
/// heading.
#[test]
fn a_heading_off_its_weight_breaks_the_faces() {
    let mut page = conforming_page();
    page["blocks"][0]["fontWeight"] = json!(400.0);
    assert_breaks("K33", &page, &[(Rule::Faces, "body>h2 #0 \"alfa\"")]);
}

/// K34: from the conforming page, a page whose top-level blocks are not the fixture's is an
/// error naming both tag lists, never a judged page: an empty body, a missing last block, every
/// block under one wrapper, and a block of another kind at the same count.
#[test]
fn a_page_whose_blocks_are_not_the_fixtures_is_an_error() {
    let tags = |list: &[&str]| -> Vec<String> { list.iter().map(ToString::to_string).collect() };

    let mut empty = conforming_page();
    empty["blocks"] = json!([]);

    let mut short = conforming_page();
    short["blocks"]
        .as_array_mut()
        .expect("blocks is an array")
        .pop();

    let mut wrapped = conforming_page();
    let blocks = wrapped["blocks"]
        .as_array_mut()
        .expect("blocks is an array");
    for block in blocks.iter_mut() {
        let parent = block["parent"].as_u64().map_or(0, |parent| parent + 1);
        block["parent"] = json!(parent);
    }
    blocks.insert(0, block(None, "body>div", "alfa", 20.0, 548.0, json!({})));

    let mut retagged = conforming_page();
    retagged["blocks"][6]["tag"] = json!("div");
    retagged["blocks"][6]["path"] = json!("body>div");
    let mut fifth = CONFORMING_TAGS;
    fifth[4] = "div";

    for (case, page, read) in [
        ("K34 (a), an empty body", empty, tags(&[])),
        (
            "K34 (b), the last block missing",
            short,
            tags(&CONFORMING_TAGS[..9]),
        ),
        (
            "K34 (c), every block under one wrapper",
            wrapped,
            tags(&["div"]),
        ),
        ("K34 (d), the table read as a div", retagged, tags(&fifth)),
    ] {
        let result = check(&conforming_fixture(), &page.to_string());
        let declared = tags(&CONFORMING_TAGS);
        assert!(
            matches!(
                &result,
                Err(CheckError::Blocks { declared: d, read: r }) if *d == declared && *r == read
            ),
            "{case}: check gave {result:?}, not Err(Blocks {{ declared: {declared:?}, read: \
             {read:?} }}). An Ok means a page other than the fixture's is judged by the rules, \
             which it may all keep; another Err, or other tag lists, names the wrong cause."
        );
    }
}

/// K35: from the conforming page, an opening heading with a top margin breaks both the heading
/// row of the baseline grid and the edge rules, at that heading.
#[test]
fn an_opening_heading_with_a_top_margin_breaks_the_grid_and_the_edge_rules() {
    let mut page = conforming_page();
    page["blocks"][0]["marginTop"] = json!(24.0);
    assert_breaks(
        "K35",
        &page,
        &[
            (Rule::BaselineGrid, "body>h2 #0 \"alfa\""),
            (Rule::EdgeRules, "body>h2 #0 \"alfa\""),
        ],
    );
}

/// K36: an expectation block with no `blocks` line, with it twice, or with it naming no tag is
/// refused, each with an error naming that fault.
#[test]
fn parse_requires_one_blocks_line_with_its_tags() {
    for (text, fault, wording) in [
        (
            "bravo lima.\n\n<!-- expect\nbravo indent\n-->\n",
            "no `blocks` line",
            "no `blocks` line",
        ),
        (
            "bravo lima.\n\n<!-- expect\nblocks p\nblocks p\nbravo indent\n-->\n",
            "`blocks` given twice",
            "given twice",
        ),
        (
            "bravo lima.\n\n<!-- expect\nblocks\nbravo indent\n-->\n",
            "`blocks` with no tag",
            "with no tag after it",
        ),
    ] {
        let result = Fixture::parse(text);
        assert!(
            matches!(&result, Err(e) if e.contains(wording)),
            "K36: an expectation block with {fault} parsed to {result:?}, not an Err containing \
             {wording:?}. An Ok means a fixture can leave its page's blocks unsaid or garbled; \
             another Err names another fault."
        );
    }
}

/// K37: from the conforming page, a one-line paragraph holding a superscript and taller than its
/// line breaks superscript leading, and the grid at its bottom.
#[test]
fn a_line_with_a_script_taller_than_its_lines_breaks_superscript_leading() {
    let mut page = conforming_page();
    page["blocks"][7]["bottom"] = json!(385.375);
    assert_breaks(
        "K37",
        &page,
        &[
            (Rule::BaselineGrid, "body>p #7 \"foxtrot\""),
            (Rule::SuperscriptLeading, "body>p #7 \"foxtrot\""),
        ],
    );
}

/// K38: from the conforming page, a superscript box reaching above the top of its line breaks
/// superscript leading, at its paragraph.
#[test]
fn a_script_box_above_its_line_breaks_superscript_leading() {
    let mut page = conforming_page();
    page["blocks"][7]["scripts"][0]["top"] = json!(355.0);
    assert_breaks(
        "K38, the sup's box from 355 in a line from 356",
        &page,
        &[(Rule::SuperscriptLeading, "body>p #7 \"foxtrot\"")],
    );
}

/// K39: from the conforming page, a superscript box reaching below the bottom of its line breaks
/// superscript leading, at its paragraph.
#[test]
fn a_script_box_below_its_line_breaks_superscript_leading() {
    let mut page = conforming_page();
    page["blocks"][7]["scripts"][0]["bottom"] = json!(381.0);
    assert_breaks(
        "K39, the sup's box to 381 in a line to 380",
        &page,
        &[(Rule::SuperscriptLeading, "body>p #7 \"foxtrot\"")],
    );
}

/// K40: from the conforming page, a superscript whose link a point at its centre misses breaks
/// superscript leading, at its paragraph.
#[test]
fn a_script_link_a_point_misses_breaks_superscript_leading() {
    let mut page = conforming_page();
    page["blocks"][7]["scripts"][0]["hit"] = json!(false);
    assert_breaks(
        "K40, the sup's link missed by a point at its centre",
        &page,
        &[(Rule::SuperscriptLeading, "body>p #7 \"foxtrot\"")],
    );
}

/// K41: from the conforming page, a superscript box past its line's top in a heading breaks
/// nothing, since a heading's own text's box may stand past its line.
#[test]
fn a_script_box_past_a_headings_line_breaks_nothing() {
    let mut page = conforming_page();
    page["blocks"][11]["scripts"] = json!([script("sup", true, 522.5, 542.4, None)]);
    assert_breaks(
        "K41, the h3's sup from 522.5 in a line from 524",
        &page,
        &[],
    );
}

/// K42: the note page breaks nothing.
#[test]
fn a_page_of_notes_has_no_violation() {
    assert_breaks_under(&note_fixture(), "K42", &note_page(), &[]);
}

/// K43: from the note page, a label a line above its paragraph's first line, with no reference
/// on the page to place it against, breaks footnote labels at its definition.
#[test]
fn a_label_above_its_paragraphs_first_line_breaks_footnote_labels() {
    let mut page = note_page();
    page["blocks"][0]["scripts"] = json!([]);
    page["blocks"][1]["note"]["top"] = json!(44.976);
    page["blocks"][1]["note"]["bottom"] = json!(61.428);
    assert_breaks_under(
        &note_fixture(),
        "K43, the label from 44.976 above a first line from 68",
        &page,
        &[(Rule::FootnoteLabels, "body>div #1 \"1bravo\"")],
    );
}

/// K44: from the note page, a paragraph whose first line stands a line below its label breaks
/// footnote labels at its definition.
#[test]
fn a_first_line_below_its_label_breaks_footnote_labels() {
    let mut page = note_page();
    page["blocks"][2]["lines"][0] = line(93.031, 114.969, 30.188, 1260.0);
    assert_breaks_under(
        &note_fixture(),
        "K44, the first line's middle at 104 against a label's line to 92",
        &page,
        &[(Rule::FootnoteLabels, "body>div #1 \"1bravo\"")],
    );
}

/// K45: from the note page, a first line whose text starts at the definition's edge, under its
/// label, breaks footnote labels at its definition.
#[test]
fn a_first_line_under_its_label_breaks_footnote_labels() {
    let mut page = note_page();
    page["blocks"][2]["lines"][0]["left"] = json!(20.0);
    assert_breaks_under(
        &note_fixture(),
        "K45, a gap of -6.464 against a space's 3.765",
        &page,
        &[(Rule::FootnoteLabels, "body>div #1 \"1bravo\"")],
    );
}

/// K46: from the note page, a first line whose text starts far past a space after its label
/// breaks footnote labels at its definition.
#[test]
fn a_first_line_indented_past_its_gap_breaks_footnote_labels() {
    let mut page = note_page();
    page["blocks"][2]["lines"][0]["left"] = json!(54.188);
    assert_breaks_under(
        &note_fixture(),
        "K46, a gap of 27.724 against a space's 3.765",
        &page,
        &[(Rule::FootnoteLabels, "body>div #1 \"1bravo\"")],
    );
}

/// K47: from the note page, a first paragraph's second line that hangs past the definition's
/// left edge breaks footnote labels at its definition.
#[test]
fn a_later_line_off_the_definitions_edge_breaks_footnote_labels() {
    let mut page = note_page();
    page["blocks"][2]["lines"][1]["left"] = json!(30.188);
    assert_breaks_under(
        &note_fixture(),
        "K47, the second line from 30.188 against the definition's edge at 20",
        &page,
        &[(Rule::FootnoteLabels, "body>div #1 \"1bravo\"")],
    );
}

/// K48: from the note page, a label inside its first line but 4.2 px below where the page's
/// reference stands in its own breaks footnote labels at its definition.
#[test]
fn a_label_off_a_references_place_breaks_footnote_labels() {
    let mut page = note_page();
    page["blocks"][1]["note"]["top"] = json!(73.176);
    page["blocks"][1]["note"]["bottom"] = json!(89.628);
    assert_breaks_under(
        &note_fixture(),
        "K48, the label 5.176 below its line's top against a reference's 0.976",
        &page,
        &[(Rule::FootnoteLabels, "body>div #1 \"1bravo\"")],
    );
}

/// K49: from the note page, a label 10 px in from the definition's left edge, its first line
/// moved with it so the gap stands, breaks footnote labels at its definition.
#[test]
fn a_label_off_the_definitions_edge_breaks_footnote_labels() {
    let mut page = note_page();
    page["blocks"][1]["note"]["left"] = json!(30.0);
    page["blocks"][1]["note"]["right"] = json!(36.464);
    page["blocks"][2]["lines"][0]["left"] = json!(40.188);
    assert_breaks_under(
        &note_fixture(),
        "K49, the label from 30 against the definition's edge at 20",
        &page,
        &[(Rule::FootnoteLabels, "body>div #1 \"1bravo\"")],
    );
}

/// K50: from the note page, a list that opens a definition at the definition's top, beside its
/// label rather than a line below it, breaks footnote labels at its definition.
#[test]
fn a_first_list_beside_its_label_breaks_footnote_labels() {
    let mut page = note_page();
    page["blocks"][4]["top"] = json!(140.0);
    page["blocks"][5]["top"] = json!(140.0);
    assert_breaks_under(
        &note_fixture(),
        "K50, the list from 140, the definition's top, wants 164",
        &page,
        &[(Rule::FootnoteLabels, "body>div #3 \"2golf\"")],
    );
}

/// K51: from the note page, a definition holding no block that stands two lines tall breaks
/// footnote labels, and superscript leading for its label's grown line, at that definition.
#[test]
fn an_empty_definition_two_lines_tall_breaks_footnote_labels() {
    let mut page = note_page();
    page["blocks"][6]["bottom"] = json!(260.0);
    page["body"]["bottom"] = json!(260.0);
    assert_breaks_under(
        &note_fixture(),
        "K51, the empty definition 48 tall, wants 24",
        &page,
        &[
            (Rule::FootnoteLabels, "body>div #6 \"3\""),
            (Rule::SuperscriptLeading, "body>div #6 \"3\""),
        ],
    );
}

/// K52: from the conforming page, a superscript box in a header cell or a body cell reaching
/// above the top of its cell's line breaks superscript leading, at that cell of its table.
#[test]
fn a_cell_script_box_above_its_line_breaks_superscript_leading() {
    for (case, index, top, cell) in [
        ("K52 (a), the th's sup from 248", 0, 248.0, TH),
        ("K52 (b), the td's sup from 296", 1, 296.0, TD),
    ] {
        let mut page = conforming_page();
        page["blocks"][6]["scripts"][index]["top"] = json!(top);
        assert_breaks(case, &page, &[(Rule::SuperscriptLeading, cell)]);
    }
}

/// K53: from the conforming page, a superscript box in a header cell or a body cell reaching
/// below the bottom of its cell's line breaks superscript leading, at that cell of its table.
#[test]
fn a_cell_script_box_below_its_line_breaks_superscript_leading() {
    for (case, index, bottom, cell) in [
        ("K53 (a), the th's sup to 274", 0, 274.0, TH),
        ("K53 (b), the td's sup to 322", 1, 322.0, TD),
    ] {
        let mut page = conforming_page();
        page["blocks"][6]["scripts"][index]["bottom"] = json!(bottom);
        assert_breaks(case, &page, &[(Rule::SuperscriptLeading, cell)]);
    }
}

/// K54: from the conforming page, a table whose header cell's superscript reaches above its line
/// and whose body cell's reaches below its own breaks superscript leading at each cell.
#[test]
fn a_table_with_scripts_out_of_their_lines_reports_each() {
    let mut page = conforming_page();
    page["blocks"][6]["scripts"][0]["top"] = json!(248.0);
    page["blocks"][6]["scripts"][1]["bottom"] = json!(322.0);
    assert_breaks(
        "K54, the th's sup from 248 and the td's to 322",
        &page,
        &[
            (Rule::SuperscriptLeading, TH),
            (Rule::SuperscriptLeading, TD),
        ],
    );
}

/// K55: from the conforming page, a superscript in a header cell or a body cell whose link a
/// point at its centre misses breaks superscript leading, at that cell of its table.
#[test]
fn a_cell_script_link_a_point_misses_breaks_superscript_leading() {
    for (case, index, cell) in [
        ("K55 (a), the th's sup's link missed", 0, TH),
        ("K55 (b), the td's sup's link missed", 1, TD),
    ] {
        let mut page = conforming_page();
        page["blocks"][6]["scripts"][index]["hit"] = json!(false);
        assert_breaks(case, &page, &[(Rule::SuperscriptLeading, cell)]);
    }
}

/// K56: from the conforming page, a script with no `cell` key, or a cell missing any of its
/// keys, is an error, never a script judged as if outside a cell or a cell with no line.
#[test]
fn a_script_or_cell_missing_a_key_is_an_error() {
    let mut page = conforming_page();
    page["blocks"][7]["scripts"][0]
        .as_object_mut()
        .expect("a script is an object")
        .remove("cell");
    let mut cases = vec![("K56 (a), foxtrot's sup with no `cell`".to_string(), page)];
    for key in [
        "tag",
        "label",
        "top",
        "borderTop",
        "paddingTop",
        "lineHeight",
    ] {
        let mut page = conforming_page();
        page["blocks"][6]["scripts"][0]["cell"]
            .as_object_mut()
            .expect("a cell is an object")
            .remove(key);
        cases.push((format!("K56 (b), the th's cell with no `{key}`"), page));
    }
    for (case, page) in cases {
        let result = check(&conforming_fixture(), &page.to_string());
        assert!(
            matches!(result, Err(CheckError::Metrics(_))),
            "{case}: check gave {result:?}, not Err(Metrics(_)): an Ok means a key the script \
             writes can go missing unseen, and the script or cell is judged without it."
        );
    }
}

/// K57: from the conforming page, a body cell's superscript on the cell's second line, inside
/// that line, breaks nothing, since a cell's script is judged against the line its middle is on.
#[test]
fn a_cell_script_on_its_cells_second_line_breaks_nothing() {
    let mut page = conforming_page();
    page["blocks"][6]["scripts"][1]["top"] = json!(321.976);
    page["blocks"][6]["scripts"][1]["bottom"] = json!(338.428);
    assert_breaks(
        "K57, the td's sup from 321.976 to 338.428 in its second line, 321 to 345",
        &page,
        &[],
    );
}
