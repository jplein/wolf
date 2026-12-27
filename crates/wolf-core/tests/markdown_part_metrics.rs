//! Tests of the parts' judges, `part_metrics`' `tree_check`, `layout_check` and `cost_check`
//! (specs/markdown-stylesheet.md#tests), on hand-written readings: each passes a reading that
//! keeps its rule, fails one that breaks it naming what broke it, and fails a reading that is not
//! its script's.
//!
//! Pure: no Neovim and no web view. wolf-gnome's `preview_dom.rs` and wolf-macos's
//! `PreviewStylesheetDomTests.swift` run the scripts in a real page and judge what they answer.
//!
//! | ID | Test |
//! | --- | --- |
//! | PM1 | [`the_tree_check_passes_only_equal_trees_of_unnested_parts`] |
//! | PM2 | [`the_layout_check_passes_only_a_page_whose_parts_moved_nothing`] |
//! | PM3 | [`the_cost_check_passes_only_costs_within_the_fraction`] |

use wolf_core::markdown::part_metrics::{
    cost_check, layout_check, tree_check, FRACTION, TOLERANCE_PX,
};

/// The line `check` fails `reading` with; panics, naming `what`, when it passes the reading.
fn failure(check: fn(&str) -> Result<String, String>, reading: &str, what: &str) -> String {
    match check(reading) {
        Err(line) => line,
        Ok(line) => panic!("the check must fail {what}, {reading}: it passed it with {line:?}"),
    }
}

/// The tree script's reading of one source named `a`.
fn tree(equal: bool, children: usize, nested: usize) -> String {
    format!(r#"[{{"name":"a","equal":{equal},"children":{children},"nested":{nested}}}]"#)
}

/// A page as the layout script reads it: its height and two boxes, each `[top, height, left,
/// width]`, the second's top moved by `moved` px.
fn page(height: f64, moved: f64) -> String {
    format!(
        r#"{{"height":{height:?},"boxes":[[0.0,24.0,0.0,688.0],[{:?},24.0,0.0,688.0]]}}"#,
        24.0 + moved
    )
}

/// The layout script's reading of a body of `parts` parts, with `with_parts` and `with_none`.
fn layout(parts: usize, with_parts: &str, with_none: &str) -> String {
    format!(r#"{{"parts":{parts},"withParts":{with_parts},"withNone":{with_none}}}"#)
}

/// The cost script's reading: a layout of the whole body and each change's time, in ms.
fn costs(whole: f64, shrink: f64, hide: f64, replace: f64) -> String {
    format!(
        r#"{{"holder":"wolf-part","whole":{whole:?},"shrink":{shrink:?},"hide":{hide:?},"replace":{replace:?}}}"#
    )
}

/// PM1. A reading of a source whose body holds a part among its children, none below them, and
/// a tree equal to the one with no part passes; a tree that differs, a part below the body's
/// children and a body with no part each fail naming the source, and a reading of no source or
/// not the script's fails.
#[test]
fn the_tree_check_passes_only_equal_trees_of_unnested_parts() {
    let passing = tree(true, 2, 0);
    if let Err(line) = tree_check(&passing) {
        panic!(
            "tree_check must pass {passing}, a source with two parts among its body's children, \
             none below them and an equal tree: it failed it with {line:?}"
        );
    }
    for (reading, what) in [
        (
            tree(false, 2, 0),
            "a tree that differs from the one with no part",
        ),
        (tree(true, 2, 1), "a part below the body's children"),
        (tree(true, 0, 0), "a body with no part among its children"),
    ] {
        let line = failure(tree_check, &reading, what);
        assert!(
            line.contains("a:"),
            "tree_check's line failing {what}, {reading}, must name the source, \"a:\": it reads \
             {line:?}"
        );
    }
    for (reading, what) in [
        ("[]", "a reading of no source"),
        ("\"x\"", "a reading not JSON's array"),
    ] {
        failure(tree_check, reading, what);
    }
}

/// PM2. A reading of a page as tall and with every box the same, to `TOLERANCE_PX`, with its
/// parts and with none passes; a box or a height that differs, a body of one part, and a reading
/// not the script's each fail.
#[test]
fn the_layout_check_passes_only_a_page_whose_parts_moved_nothing() {
    let (near, far) = (TOLERANCE_PX / 2.0, 0.5);
    let same = page(100.0, 0.0);
    for (reading, what) in [
        (
            layout(3, &same, &same),
            "the same page with its parts and with none",
        ),
        (
            layout(3, &same, &page(100.0, near)),
            "a box half the tolerance off, under a layout unit",
        ),
    ] {
        if let Err(line) = layout_check(&reading) {
            panic!("layout_check must pass {what}, {reading}: it failed it with {line:?}");
        }
    }
    for (reading, what) in [
        (layout(3, &same, &page(100.0, far)), "a box 0.5 px off"),
        (
            layout(3, &same, &page(124.0, 0.0)),
            "a page 24 px taller with no part",
        ),
        (
            layout(1, &same, &same),
            "a body of one part, which shows nothing of the parts",
        ),
        ("\"x\"".to_string(), "a reading not the script's"),
    ] {
        failure(layout_check, &reading, what);
    }
}

/// PM3. Costs within `FRACTION` of a layout of the whole body pass; a spacer or a holder past it
/// fails naming that change, and not the other, among those past it, a layout that reads no time
/// fails saying so, and a reading not the script's fails.
#[test]
fn the_cost_check_passes_only_costs_within_the_fraction() {
    let whole = 300.0;
    let within = FRACTION * whole;
    let passing = costs(whole, within / 10.0, within / 3.0, within / 2.0);
    if let Err(line) = cost_check(&passing) {
        panic!(
            "cost_check must pass {passing}, each change at most half of FRACTION, {FRACTION}, \
             of the whole layout's {whole} ms: it failed it with {line:?}"
        );
    }
    for (reading, what, named, other) in [
        (
            costs(whole, 0.9 * whole, within / 3.0, within / 2.0),
            "a spacer that costs 0.9 of the whole layout",
            "spacer",
            "holder",
        ),
        (
            costs(whole, within / 10.0, within / 3.0, 1.5 * within),
            "a holder's replacement at 1.5 times FRACTION of the whole layout",
            "holder",
            "spacer",
        ),
    ] {
        let line = failure(cost_check, &reading, what);
        let past = line.rsplit_once("past ").map_or("", |(_, past)| past);
        assert!(
            past.contains(named) && !past.contains(other),
            "cost_check's line failing {what}, {reading}, must name the {named} and not the \
             {other} after its last \"past \", where it lists the changes past FRACTION: it reads \
             {line:?}. Nothing after it means the line lists none"
        );
    }
    let reading = costs(0.0, 1.0, 1.0, 1.0);
    let line = failure(cost_check, &reading, "a whole layout that reads 0 ms");
    assert!(
        line.contains("reads 0 ms"),
        "cost_check's line failing {reading}, a whole layout that reads 0 ms, must hold \
         \"reads 0 ms\": it reads {line:?}"
    );
    failure(cost_check, "\"x\"", "a reading not the script's");
}
