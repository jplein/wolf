//! Tests of the page logic's cost checks' judges, `call_metrics::cost_check` and
//! `call_metrics::swap_check` (specs/edit-in-place-page.md#active-range), on hand-written
//! readings: each call within its bound in `BOUNDS` passes and one past it fails naming it, each
//! swap within `SWAP_BOUND` times the swap before the calls passes and one past it fails naming
//! it, and a reading that gives nothing to judge fails saying why. A reading gives each call's
//! `RUNS` runs and each swap's `SWAP_RUNS`, and each check judges the least of them wherever it
//! stands among them.
//!
//! It tests the patch checks too (specs/edit-in-place-page.md#the-patch): each group of
//! `patch_metrics::GROUPS` has a script and no other name does, `patch_metrics::check` passes a
//! case the patch left as the swap did and fails each way a case can part from it, judges a
//! refused case by its answer and its body and each group's own premises, judges the `preview`
//! group's rule by the key's span and the children it kept, and
//! `patch_metrics::cost_check` judges each share against `FRACTION` and reads nothing where the
//! page refused a patch it timed. It judges a paint of `POINTS` hidden points against the typed
//! character's patch, and the painted group's markers after the patch.
//!
//! Pure: no Neovim and no web view. wolf-gnome's `preview_dom.rs` and wolf-macos's
//! `PreviewStylesheetDomTests.swift` run `cost_script`, `swap_script` and the patch scripts in a
//! real page and judge what they answer.
//!
//! | ID | Test |
//! | --- | --- |
//! | CM1 | [`the_cost_check_passes_each_call_at_its_bound`] |
//! | CM2 | [`the_cost_check_fails_each_call_past_its_bound`] |
//! | CM3 | [`the_cost_check_judges_nothing_it_cannot_read`] |
//! | CM4 | [`the_swap_check_passes_swaps_at_its_bound`] |
//! | CM5 | [`the_swap_check_fails_each_swap_past_its_bound`] |
//! | CM6 | [`the_swap_check_judges_nothing_it_cannot_read`] |
//! | CM7 | [`the_cost_check_judges_each_call_by_its_least_run_in_the_long_body`] |
//! | CM8 | [`the_cost_check_judges_each_call_by_its_least_run_in_the_short_body`] |
//! | CM9 | [`the_swap_check_judges_each_later_swap_by_its_least_run`] |
//! | CM10 | [`the_swap_check_judges_the_first_swap_by_its_least_run`] |
//! | PJ1 | [`each_patch_group_has_a_script_and_no_other_name_does`] |
//! | PJ2 | [`the_patch_check_passes_a_case_the_patch_left_as_the_swap`] |
//! | PJ3 | [`the_patch_check_fails_each_way_a_patch_can_part_from_the_swap`] |
//! | PJ4 | [`the_patch_check_judges_a_refused_case_by_its_answer_and_body`] |
//! | PJ5 | [`the_kept_and_painted_groups_judge_their_own_premises`] |
//! | PJ6 | [`the_patch_check_names_a_reading_it_cannot_judge`] |
//! | PJ7 | [`the_cost_check_judges_each_share_against_the_fraction`] |
//! | PJ8 | [`the_preview_group_passes_a_rule_that_kept_what_the_patch_keeps`] |
//! | PJ9 | [`the_preview_group_fails_a_rule_that_replaced_the_key_or_a_child`] |
//! | PJ10 | [`the_cost_check_judges_the_hidden_paint_against_the_typed_patch`] |
//! | PJ11 | [`the_painted_group_judges_the_markers_after_the_patch`] |

use serde_json::{json, Value};
use wolf_core::markdown::active_range::ACTIVE_RANGE_SCRIPT;
use wolf_core::markdown::call_metrics::{
    cost_check, swap_check, BOUNDS, RUNS, SWAP_BOUND, SWAP_RUNS,
};
use wolf_core::markdown::patch_metrics::{self, FRACTION, GROUPS, POINTS};

/// What a cost check's failing line holds before the line of every call, which names only the
/// calls past their bounds.
const EVERY_CALL: &str = "; every call:";

/// The swaps `swap_check` judges after the calls, by the names its reading gives them.
const AFTER: [&str; 3] = ["views", "hit", "paint"];

/// `count` runs that read `least` ms at place `at` and `others` ms at every other place.
fn runs_of(count: usize, least: f64, at: usize, others: f64) -> Vec<f64> {
    (0..count)
        .map(|k| if k == at { least } else { others })
        .collect()
}

/// `count` runs whose least, `least` ms, stands in the middle, and whose every other run reads
/// half as long again.
fn spread(count: usize, least: f64) -> Vec<f64> {
    runs_of(count, least, count / 2, 1.5 * least)
}

/// One body of a cost reading: `children` after the key's span, `parts` among them, the active
/// `paragraph`'s index and each call's runs in ms, those of `name` given by `runs(name)` or left
/// out for `None`.
fn body(
    children: usize,
    parts: usize,
    paragraph: i64,
    runs: impl Fn(&str) -> Option<Vec<f64>>,
) -> String {
    let times: Vec<String> = BOUNDS
        .iter()
        .filter_map(|&(name, _)| runs(name).map(|ms| format!(r#""{name}":{}"#, json!(ms))))
        .collect();
    format!(
        r#"{{"children":{children},"parts":{parts},"paragraph":{paragraph},"rows":[8,1,1,1],"times":{{{}}}}}"#,
        times.join(",")
    )
}

/// A short body of two parts whose every call's least run reads 1 ms, as [`spread`] spreads them.
fn short() -> String {
    body(2, 2, 5, |_| Some(spread(RUNS, 1.0)))
}

/// A long body of two parts whose every call's least run reads its bound in ms, as [`spread`]
/// spreads them, so a ratio of its bound against [`short`].
fn long() -> String {
    body(2, 2, 5, |name| Some(spread(RUNS, bound(name))))
}

/// The bound `BOUNDS` gives `name`.
fn bound(name: &str) -> f64 {
    BOUNDS
        .iter()
        .find(|&&(n, _)| n == name)
        .map(|&(_, b)| b)
        .unwrap_or_else(|| panic!("premise: BOUNDS names {name:?}"))
}

/// The reading `cost_script` returns for two bodies.
fn costs(short: &str, long: &str) -> String {
    format!(r#"{{"short":{short},"long":{long}}}"#)
}

/// The reading `swap_script` returns, with the runs of the swap before the calls and of each
/// after them given.
fn swaps_of(before: &[f64], after: [Vec<f64>; 3], answered: bool, painted: usize) -> String {
    let [views, hit, paint] = after;
    json!({
        "before": before, "views": views, "hit": hit, "paint": paint, "answered": answered,
        "painted": painted,
    })
    .to_string()
}

/// The reading `swap_script` returns, each swap's least run given and its runs as [`spread`]
/// spreads them.
fn swaps(before: f64, after: [f64; 3], answered: bool, painted: usize) -> String {
    let around = |ms| spread(SWAP_RUNS, ms);
    swaps_of(&around(before), after.map(around), answered, painted)
}

/// The line `check` fails `reading` with; panics, naming `what`, when it passes the reading.
fn failure(check: impl Fn(&str) -> Result<String, String>, reading: &str, what: &str) -> String {
    match check(reading) {
        Err(line) => line,
        Ok(line) => panic!("the check must fail {what}, {reading}: it passed it with {line:?}"),
    }
}

/// CM1. A reading whose every call's least run takes its bound times as long in the long body
/// passes, and its line names every call.
#[test]
fn the_cost_check_passes_each_call_at_its_bound() {
    let reading = costs(&short(), &long());
    let line = cost_check(&reading).unwrap_or_else(|line| {
        panic!(
            "cost_check must pass {reading}, whose every call's least run reads exactly its bound \
             in the long body against 1 ms in the short: it failed it with {line:?}. A bound is \
             the most a ratio may be, so a call at its bound is within it"
        )
    });
    for &(name, _) in BOUNDS {
        assert!(
            line.contains(&format!("`{name}`")),
            "cost_check's line passing {reading} must name every call of BOUNDS, `{name}` among \
             them: it reads {line:?}"
        );
    }
}

/// CM2. A reading with one call's least run past its bound, at 1.25 times it, and every other's
/// at its bound fails, naming that call and no other among the calls past their bounds.
#[test]
fn the_cost_check_fails_each_call_past_its_bound() {
    for &(name, b) in BOUNDS {
        let long = body(2, 2, 5, |n| {
            Some(spread(RUNS, if n == name { 1.25 * b } else { bound(n) }))
        });
        let reading = costs(&short(), &long);
        let line = failure(
            cost_check,
            &reading,
            &format!("`{name}` at 1.25 times its bound"),
        );
        let past = line.split(EVERY_CALL).next().unwrap_or_default();
        assert!(
            line.contains(EVERY_CALL) && past.contains(&format!("`{name}`")),
            "cost_check's line failing {reading} must name `{name}`, at 1.25 times its bound {b}, \
             before {EVERY_CALL:?}, which starts the line of every call: it reads {line:?}"
        );
        for &(other, _) in BOUNDS.iter().filter(|&&(n, _)| n != name) {
            assert!(
                !past.contains(&format!("`{other}`")),
                "cost_check's line failing {reading} must name only `{name}` among the calls past \
                 their bounds, and `{other}` reads exactly its bound: the part before \
                 {EVERY_CALL:?} reads {past:?}"
            );
        }
    }
}

/// CM3. A long body whose children are not all parts, a short body of no parts, a body with no
/// paragraph to time, a call with no runs, a call with a run fewer than `RUNS` and a call whose
/// least run reads 0 ms in the short body each fail with a line saying why, and none as a call
/// past its bound.
#[test]
fn the_cost_check_judges_nothing_it_cannot_read() {
    let (last, _) = BOUNDS[BOUNDS.len() - 1];
    let (first, _) = BOUNDS[0];
    let cases = [
        (
            costs(
                &short(),
                &body(4, 3, 5, |name| Some(spread(RUNS, bound(name)))),
            ),
            "a long body of 3 parts among 4 children",
            "the long body holds 3 part(s) among its",
        ),
        (
            costs(&body(0, 0, 5, |_| Some(spread(RUNS, 1.0))), &long()),
            "a short body of 0 parts and 0 children",
            "the short body holds 0 part(s) among its",
        ),
        (
            costs(&body(2, 2, -1, |_| Some(spread(RUNS, 1.0))), &long()),
            "a short body whose paragraph is -1",
            "the short body holds no paragraph",
        ),
        (
            costs(
                &short(),
                &body(2, 2, 5, |name| {
                    (name != last).then(|| spread(RUNS, bound(name)))
                }),
            ),
            "a long body with no runs for the last call",
            "run(s) in the long body, not",
        ),
        (
            costs(
                &short(),
                &body(2, 2, 5, |name| {
                    let runs = spread(RUNS, bound(name));
                    Some(if name == first {
                        runs[1..].to_vec()
                    } else {
                        runs
                    })
                }),
            ),
            "a long body with a run fewer than RUNS for the first call",
            "run(s) in the long body, not",
        ),
        (
            costs(
                &body(2, 2, 5, |name| {
                    Some(if name == first {
                        runs_of(RUNS, 0.0, RUNS / 2, 1.0)
                    } else {
                        spread(RUNS, 1.0)
                    })
                }),
                &long(),
            ),
            "a short body whose first call's least run reads 0 ms",
            "no ratio reads",
        ),
    ];
    for (reading, what, needle) in cases {
        let line = failure(cost_check, &reading, what);
        assert!(
            line.contains(needle) && !line.contains(EVERY_CALL),
            "cost_check's line failing {what}, {reading}, must hold {needle:?} and not \
             {EVERY_CALL:?}, which only a judgement of the calls' ratios writes: it reads {line:?}"
        );
    }
}

/// CM4. A reading whose every swap after the calls takes `SWAP_BOUND` times the swap before
/// them passes, and its line gives each swap.
#[test]
fn the_swap_check_passes_swaps_at_its_bound() {
    let before = 10.0;
    let at = SWAP_BOUND * before;
    let reading = swaps(before, [at; 3], true, 4);
    let line = swap_check(&reading).unwrap_or_else(|line| {
        panic!(
            "swap_check must pass {reading}, whose every swap after the calls reads {at} ms, \
             exactly SWAP_BOUND {SWAP_BOUND} times the {before} ms before them: it failed it \
             with {line:?}. A bound is the most a swap may be, so a swap at it is within it"
        )
    });
    for name in AFTER {
        assert!(
            line.contains(&format!("`{name}`")),
            "swap_check's line passing {reading} must give the swap after `{name}`: it reads \
             {line:?}"
        );
    }
}

/// CM5. A reading with one swap after the calls at 1.25 times its bound, and the others at it,
/// fails, naming that swap and no other among those past the bound.
#[test]
fn the_swap_check_fails_each_swap_past_its_bound() {
    let before = 10.0;
    let at = SWAP_BOUND * before;
    for (i, name) in AFTER.into_iter().enumerate() {
        let mut after = [at; 3];
        after[i] = 1.25 * at;
        let reading = swaps(before, after, true, 4);
        let line = failure(
            swap_check,
            &reading,
            &format!("the swap after `{name}` past"),
        );
        assert!(
            line.contains(&format!("\"{name}\"")),
            "swap_check's line failing {reading} must name {name:?}, read {} ms against the \
             bound of {at} ms, among the swaps past the bound: it reads {line:?}",
            after[i]
        );
        for other in AFTER.into_iter().filter(|&o| o != name) {
            assert!(
                !line.contains(&format!("\"{other}\"")),
                "swap_check's line failing {reading} must name only {name:?} among the swaps \
                 past the bound, and {other:?} reads exactly {at} ms: it reads {line:?}"
            );
        }
    }
}

/// CM6. A reading whose swap before the calls reads 0 ms, whose hit answered nothing, whose
/// paint left no range or whose swap after the hit has a run fewer than `SWAP_RUNS` each fails
/// with a line saying nothing reads, and none as a swap past its bound.
#[test]
fn the_swap_check_judges_nothing_it_cannot_read() {
    let ten = spread(SWAP_RUNS, 10.0);
    for (reading, what) in [
        (
            swaps_of(&ten, [ten.clone(), ten[1..].to_vec(), ten.clone()], true, 4),
            "a swap after the hit with a run fewer than SWAP_RUNS",
        ),
        (
            swaps(0.0, [10.0; 3], true, 4),
            "a swap before the calls of 0 ms",
        ),
        (
            swaps(10.0, [10.0; 3], false, 4),
            "a hit that answered nothing",
        ),
        (
            swaps(10.0, [10.0; 3], true, 0),
            "a paint that left no range",
        ),
    ] {
        let line = failure(swap_check, &reading, what);
        assert!(
            line.contains("nothing reads") && !line.contains("costs more"),
            "swap_check's line failing {what}, {reading}, must hold \"nothing reads\" and not \
             \"costs more\", which only a judgement of the swaps' times writes: it reads {line:?}"
        );
    }
}

/// A played case of the patch harness's reading, named `name`, that the patch left as the swap
/// did, with `fields` over it.
fn played(name: &str, fields: &Value) -> Value {
    let mut case = json!({
        "name": name, "answered": [true, true], "equal": true, "apart": null, "differs": {},
        "second": [null, null], "viewport": [0, 0, 800, 600], "recorded": [null, null],
        "landed": [null, null], "kept": [], "painted": [0, 0], "marked": [1, 1],
        "cleared": [0, 0], "astray": [0, 0],
    });
    if let (Some(case), Some(fields)) = (case.as_object_mut(), fields.as_object()) {
        case.extend(fields.clone());
    }
    case
}

/// A refused case of the patch harness's reading, named `name`, that the page refused and left
/// untouched, with `fields` over it.
fn refused(name: &str, fields: &Value) -> Value {
    let mut case = json!({
        "name": name, "refuse": true, "first": null, "answered": false, "untouched": true,
    });
    if let (Some(case), Some(fields)) = (case.as_object_mut(), fields.as_object()) {
        case.extend(fields.clone());
    }
    case
}

/// The patch harness's reading of `cases`, in order.
fn reading(cases: &[Value]) -> String {
    Value::from(cases.to_vec()).to_string()
}

/// The name of the passing case each failing reading holds beside its failing one.
const SOUND: &str = "a sound case";

/// Asserts that `patch_metrics::check(group, …)` fails a reading of a [`SOUND`] case and
/// `failing`, with a line that names `failing`'s case and holds `needle`, the fault's own words,
/// and never names the sound case.
fn assert_fails(group: &str, sound: &Value, failing: &Value, needle: &str) {
    let name = failing["name"].as_str().unwrap_or_default().to_owned();
    let read = reading(&[sound.clone(), failing.clone()]);
    let line = failure(
        |r| patch_metrics::check(group, r),
        &read,
        &format!("{name} in group {group}"),
    );
    assert!(
        line.contains(&name) && line.contains(needle),
        "patch_metrics::check({group:?}) failing {read} must name the case {name:?} and hold \
         {needle:?}, the words of its fault: it reads {line:?}. Without the name the line points at \
         no case; without the words another fault failed it"
    );
    assert!(
        !line.contains(SOUND),
        "patch_metrics::check({group:?}) failing {read} must not name {SOUND:?}, which the patch \
         left as the swap did: it reads {line:?}"
    );
}

/// PJ1. Each group of `GROUPS` has a script that installs the page logic first, the cost check
/// has one, and a name that is no group's, `cost` among them, has none.
#[test]
fn each_patch_group_has_a_script_and_no_other_name_does() {
    for &group in GROUPS {
        let script = patch_metrics::script(group).unwrap_or_else(|| {
            panic!(
                "patch_metrics::script({group:?}) must answer the script of a group GROUPS holds"
            )
        });
        assert!(
            script.starts_with(ACTIVE_RANGE_SCRIPT),
            "patch_metrics::script({group:?}) must start with ACTIVE_RANGE_SCRIPT, which installs \
             the page logic it plays its cases on: it starts {:?}",
            script.chars().take(60).collect::<String>()
        );
    }
    assert!(
        patch_metrics::cost_script().is_some(),
        "patch_metrics::cost_script() must answer a script: None means the long document holds no \
         paragraph it can edit near the top"
    );
    for other in ["cost", "other"] {
        let script = patch_metrics::script(other);
        assert!(
            script.is_none(),
            "patch_metrics::script({other:?}) must answer None, since GROUPS holds no group of that \
             name: it answers {} byte(s)",
            script.map_or(0, |s| s.len())
        );
    }
}

/// PJ2. A played case both ways answered true, with equal bodies, nothing apart, no second slot
/// and no marked node passes.
#[test]
fn the_patch_check_passes_a_case_the_patch_left_as_the_swap() {
    let read = reading(&[played(SOUND, &json!({}))]);
    let line = patch_metrics::check("equal", &read).unwrap_or_else(|line| {
        panic!(
            "patch_metrics::check(\"equal\") must pass {read}, a case both ways answered true with \
             equal bodies and nothing differing: it failed it with {line:?}"
        )
    });
    assert!(
        line.contains("1 case(s)"),
        "patch_metrics::check(\"equal\")'s line passing {read} must count the 1 case it judged: it \
         reads {line:?}"
    );
}

/// PJ3. A played case whose bodies differ, whose readings differ, whose patch was refused, whose
/// second slot is not the viewport or whose landing missed the recorded position fails, naming
/// it and not a sound case beside it.
#[test]
fn the_patch_check_fails_each_way_a_patch_can_part_from_the_swap() {
    let sound = played(SOUND, &json!({}));
    let whole = json!([[0, 0, 9, 9], [0, 0, 9, 9]]);
    let cases = [
        (
            played(
                "the case of unequal bodies",
                &json!({ "equal": false, "apart": { "child": 3 } }),
            ),
            "the bodies differ",
        ),
        (
            played(
                "the case of another slot",
                &json!({ "differs": { "slot": [1, 2] } }),
            ),
            "differ in",
        ),
        (
            played(
                "the case of a refused patch",
                &json!({ "answered": [false, true] }),
            ),
            "the patch and the swap answered",
        ),
        (
            played(
                "the case of a small second slot",
                &json!({ "second": [[0, 0, 1, 1], [0, 0, 1, 1]], "viewport": [0, 0, 9, 9] }),
            ),
            "the second slots stand at",
        ),
        (
            played(
                "the case of a missed landing",
                &json!({
                    "second": whole, "viewport": [0, 0, 9, 9], "landed": [5, 5],
                    "recorded": [0, 0],
                }),
            ),
            "the landings scrolled to",
        ),
    ];
    for (failing, needle) in &cases {
        assert_fails("equal", &sound, failing, needle);
    }
}

/// PJ4. A refused case that answered false and left the body as it was passes, and one the page
/// took, one whose body changed and one the page refused the first of two times fails.
#[test]
fn the_patch_check_judges_a_refused_case_by_its_answer_and_body() {
    let sound = refused(SOUND, &json!({}));
    let read = reading(std::slice::from_ref(&sound));
    let passed = patch_metrics::check("refused", &read);
    assert!(
        passed.is_ok(),
        "patch_metrics::check(\"refused\") must pass {read}, a patch the page refused, answering \
         false, with its body untouched: it answers {passed:?}"
    );
    let cases = [
        (
            refused("the case the page took", &json!({ "answered": true })),
            "took a patch it must refuse",
        ),
        (
            refused("the case that changed", &json!({ "untouched": false })),
            "a refused patch changed the body",
        ),
        (
            refused("the case refused at once", &json!({ "first": false })),
            "refused the patch the first time",
        ),
    ];
    for (failing, needle) in &cases {
        assert_fails("refused", &sound, failing, needle);
    }
}

/// PJ5. The kept group passes a mark the patch kept and the swap lost, and fails a mark the
/// patch lost, one the swap kept too, which is the premise, and no mark at all; the painted group
/// fails a patched page that painted no range and passes one that painted.
#[test]
fn the_kept_and_painted_groups_judge_their_own_premises() {
    let sound = played(SOUND, &json!({ "kept": [["kept", true, false]] }));
    let read = reading(std::slice::from_ref(&sound));
    let passed = patch_metrics::check("kept", &read);
    assert!(
        passed.is_ok(),
        "patch_metrics::check(\"kept\") must pass {read}, a node the patch kept and the swap \
         replaced: it answers {passed:?}"
    );
    let cases = [
        (
            played(
                "the case of a lost mark",
                &json!({ "kept": [["kept", false, false]] }),
            ),
            "is another node after the patch",
        ),
        (
            played(
                "the case of a mark both kept",
                &json!({ "kept": [["kept", true, true]] }),
            ),
            "survived the swap",
        ),
        (
            played("the case of no mark", &json!({ "kept": [] })),
            "no node was marked",
        ),
    ];
    for (failing, needle) in &cases {
        assert_fails("kept", &sound, failing, needle);
    }
    let sound = played(SOUND, &json!({ "painted": [2, 2] }));
    let read = reading(std::slice::from_ref(&sound));
    let passed = patch_metrics::check("painted", &read);
    assert!(
        passed.is_ok(),
        "patch_metrics::check(\"painted\") must pass {read}, a patched page that painted 2 \
         ranges as the swapped one did: it answers {passed:?}"
    );
    assert_fails(
        "painted",
        &sound,
        &played("the case of no paint", &json!({ "painted": [0, 0] })),
        "painted no range",
    );
}

/// PJ6. A reading that is not JSON, one whose every case was skipped, and a group `GROUPS` does
/// not hold each fail saying why nothing was judged.
#[test]
fn the_patch_check_names_a_reading_it_cannot_judge() {
    let skipped = reading(&[json!({ "name": "a skipped case", "skipped": true })]);
    let sound = reading(&[played(SOUND, &json!({}))]);
    let cases = [
        ("equal", "not json".to_owned(), "is not the patch script's"),
        ("equal", skipped, "holds no case it played"),
        ("other", sound, "no patch check is named"),
    ];
    for (group, read, needle) in &cases {
        let line = failure(
            |r| patch_metrics::check(group, r),
            read,
            &format!("group {group:?}"),
        );
        assert!(
            line.contains(needle),
            "patch_metrics::check({group:?}) failing {read} must say {needle:?}, why it judged \
             nothing: it reads {line:?}"
        );
    }
}

/// What a patch cost check's failing line holds before the line of every cost, which names only
/// the costs past the fraction.
const EVERY_COST: &str = "; every cost:";

/// The costs `patch_metrics::cost_check` judges, by the names its reading gives them.
const COSTS: [&str; 3] = ["replaced", "moved", "painted"];

/// The reading `patch_metrics::cost_script` returns for a body of `parts` parts whose paint left
/// `ranges` ranges, with each cost of [`COSTS`] at `shares` of a 400 ms swap, the page taking
/// every patch the script handed it, and a paint of hidden points taking 1 ms and marking 40.
fn patch_costs(parts: u64, ranges: u64, shares: [f64; 3]) -> String {
    let swap = 400.0;
    let cost = |share: f64| json!({ "patch": share * swap, "swap": swap });
    let mut painted = cost(shares[2]);
    painted["painting"] = json!(1.0);
    painted["ranges"] = json!(ranges);
    json!({
        "parts": parts, "replaced": cost(shares[0]), "moved": cost(shares[1]), "painted": painted,
        "taken": true, "hidden": 1.0, "marks": 40,
    })
    .to_string()
}

/// PJ7. A reading whose every patch takes half `FRACTION` of its swap passes, one with a cost at
/// twice `FRACTION` fails naming that cost alone among those past it, and a body of few parts, a
/// paint that left no range, a page that refused a patch it timed or a reading that does not say
/// the page took each patch fails saying nothing reads.
#[test]
fn the_cost_check_judges_each_share_against_the_fraction() {
    let within = 0.5 * FRACTION;
    let past = 2.0 * FRACTION;
    let read = patch_costs(2000, 5000, [within; 3]);
    let line = patch_metrics::cost_check(&read).unwrap_or_else(|line| {
        panic!(
            "patch_metrics::cost_check must pass {read}, whose every patch takes {within} of its \
             swap against FRACTION {FRACTION}: it failed it with {line:?}"
        )
    });
    for name in COSTS {
        assert!(
            line.contains(&format!("`{name}`")),
            "patch_metrics::cost_check's line passing {read} must give the cost `{name}`: it reads \
             {line:?}"
        );
    }
    for (i, name) in COSTS.into_iter().enumerate() {
        let mut shares = [within; 3];
        shares[i] = past;
        let read = patch_costs(2000, 5000, shares);
        let line = failure(
            patch_metrics::cost_check,
            &read,
            &format!("`{name}` at {past} of its swap"),
        );
        let named = line.split(EVERY_COST).next().unwrap_or_default();
        assert!(
            line.contains(EVERY_COST) && named.contains(&format!("`{name}`")),
            "patch_metrics::cost_check's line failing {read} must name `{name}`, at {past} of its \
             swap against FRACTION {FRACTION}, before {EVERY_COST:?}: it reads {line:?}"
        );
        for other in COSTS.into_iter().filter(|&o| o != name) {
            assert!(
                !named.contains(&format!("`{other}`")),
                "patch_metrics::cost_check's line failing {read} must name only `{name}` among the \
                 costs past FRACTION, and `{other}` takes {within} of its swap: the part before \
                 {EVERY_COST:?} reads {named:?}"
            );
        }
    }
    let sound: Value = serde_json::from_str(&patch_costs(2000, 5000, [within; 3]))
        .expect("patch_costs writes JSON");
    let mut refused = sound.clone();
    refused["taken"] = json!(false);
    let mut unsaid = sound;
    unsaid
        .as_object_mut()
        .expect("patch_costs writes an object")
        .remove("taken");
    for (read, what) in [
        (patch_costs(10, 5000, [within; 3]), "a body of 10 parts"),
        (
            patch_costs(2000, 0, [within; 3]),
            "a paint that left 0 ranges",
        ),
        (refused.to_string(), "a page that refused a patch it timed"),
        (unsaid.to_string(), "a reading with no `taken`"),
    ] {
        let line = failure(patch_metrics::cost_check, &read, what);
        assert!(
            line.contains("nothing reads") && !line.contains(EVERY_COST),
            "patch_metrics::cost_check's line failing {what}, {read}, must hold \"nothing reads\" \
             and not {EVERY_COST:?}, which only a judgement of the shares writes: it reads {line:?}"
        );
    }
}

/// A sound case of the `preview` group: the rule kept the key's span, which the swap replaced, 7
/// of the older body's children, the count the case expects, and a node marked in a kept part,
/// which the swap lost.
fn previewed() -> Value {
    played(
        SOUND,
        &json!({
            "kept": [["kept", true, false]], "key": [true, false], "held": [7, 0], "expected": 7,
        }),
    )
}

/// PJ8. The preview group passes a case whose rule kept the key's span and the children the case
/// expects, and its line counts the one case.
#[test]
fn the_preview_group_passes_a_rule_that_kept_what_the_patch_keeps() {
    let read = reading(&[previewed()]);
    let line = patch_metrics::check("preview", &read).unwrap_or_else(|line| {
        panic!(
            "patch_metrics::check(\"preview\") must pass {read}, a rule that kept the key's span \
             and the 7 children the case expects: it failed it with {line:?}"
        )
    });
    assert!(
        line.contains("1 case(s)"),
        "patch_metrics::check(\"preview\")'s line passing {read} must count the 1 case it judged: \
         it reads {line:?}"
    );
}

/// PJ9. The preview group fails a case whose key's span is another node after the rule, one
/// whose swap kept the span, which is the premise, and one whose rule kept another count of
/// children, each naming it and not a sound case beside it.
#[test]
fn the_preview_group_fails_a_rule_that_replaced_the_key_or_a_child() {
    let sound = previewed();
    let case_of = |name: &str, fields: Value| {
        let mut case = previewed();
        case["name"] = json!(name);
        if let (Some(case), Value::Object(fields)) = (case.as_object_mut(), fields) {
            case.extend(fields);
        }
        case
    };
    let cases = [
        (
            case_of(
                "the case of a replaced key",
                json!({ "key": [false, false] }),
            ),
            "the key's span is another node after the rule",
        ),
        (
            case_of(
                "the case of a key both kept",
                json!({ "key": [true, true] }),
            ),
            "the key's span survived the swap",
        ),
        (
            case_of("the case of a child replaced", json!({ "held": [6, 0] })),
            "the rule kept 6 of the older body's children, not 7",
        ),
    ];
    for (failing, needle) in &cases {
        assert_fails("preview", &sound, failing, needle);
    }
}

/// CM7. A reading whose long body reads each call at its bound in one run and at 1.25 times it in
/// every other passes, wherever that run stands: the check takes each call's least run.
#[test]
fn the_cost_check_judges_each_call_by_its_least_run_in_the_long_body() {
    let short = body(2, 2, 5, |_| Some(vec![1.0; RUNS]));
    for at in 0..RUNS {
        let long = body(2, 2, 5, |name| {
            Some(runs_of(RUNS, bound(name), at, 1.25 * bound(name)))
        });
        let reading = costs(&short, &long);
        if let Err(line) = cost_check(&reading) {
            panic!(
                "cost_check must pass {reading}, whose long body reads each call at its bound in \
                 run {at} and at 1.25 times it in every other, against 1 ms in each run of the \
                 short: it failed it with {line:?}. A call's time in a body is its least run"
            );
        }
    }
}

/// CM8. A reading whose short body reads each call at 1 ms in one run and 1.25 ms in every other,
/// against 1.2 times its bound in each run of the long body, fails naming every call, wherever
/// that run stands: the short body's least run sets each ratio.
#[test]
fn the_cost_check_judges_each_call_by_its_least_run_in_the_short_body() {
    let long = body(2, 2, 5, |name| Some(vec![1.2 * bound(name); RUNS]));
    for at in 0..RUNS {
        let short = body(2, 2, 5, |_| Some(runs_of(RUNS, 1.0, at, 1.25)));
        let reading = costs(&short, &long);
        let line = failure(
            cost_check,
            &reading,
            &format!("a short body whose least run is run {at}"),
        );
        let past = line.split(EVERY_CALL).next().unwrap_or_default();
        for &(name, _) in BOUNDS {
            assert!(
                line.contains(EVERY_CALL) && past.contains(&format!("`{name}`")),
                "cost_check's line failing {reading} must name `{name}`, at 1.2 times its bound \
                 over the short body's least run, run {at}, before {EVERY_CALL:?}: it reads \
                 {line:?}"
            );
        }
    }
}

/// CM9. A reading whose every swap after the calls reads its bound in one run and 1.25 times it in
/// every other passes, wherever that run stands: the check takes each swap's least run.
#[test]
fn the_swap_check_judges_each_later_swap_by_its_least_run() {
    let before = 10.0;
    let at_bound = SWAP_BOUND * before;
    for at in 0..SWAP_RUNS {
        let after = runs_of(SWAP_RUNS, at_bound, at, 1.25 * at_bound);
        let reading = swaps_of(
            &[before; SWAP_RUNS],
            [after.clone(), after.clone(), after],
            true,
            4,
        );
        if let Err(line) = swap_check(&reading) {
            panic!(
                "swap_check must pass {reading}, whose every swap after the calls reads {at_bound} \
                 ms, SWAP_BOUND {SWAP_BOUND} times the {before} ms before them, in run {at} and \
                 1.25 times it in every other: it failed it with {line:?}. A swap's time is its \
                 least run"
            );
        }
    }
}

/// CM10. A reading whose swap before the calls reads 10 ms in one run and 12.5 ms in every other,
/// against 1.2 times `SWAP_BOUND` times 10 ms in each run of every later swap, fails naming each
/// later swap, wherever that run stands: the first swap's least run sets the bound.
#[test]
fn the_swap_check_judges_the_first_swap_by_its_least_run() {
    let after = vec![1.2 * SWAP_BOUND * 10.0; SWAP_RUNS];
    for at in 0..SWAP_RUNS {
        let reading = swaps_of(
            &runs_of(SWAP_RUNS, 10.0, at, 12.5),
            [after.clone(), after.clone(), after.clone()],
            true,
            4,
        );
        let line = failure(
            swap_check,
            &reading,
            &format!("a first swap whose least run is run {at}"),
        );
        for name in AFTER {
            assert!(
                line.contains(&format!("\"{name}\"")),
                "swap_check's line failing {reading} must name {name:?}, at 1.2 times SWAP_BOUND \
                 over the first swap's least run, run {at}, among the swaps past the bound: it \
                 reads {line:?}"
            );
        }
    }
}

/// PJ10. A paint of hidden points that takes no longer than the typed character's patch and marks
/// a few of `POINTS` passes, naming its time, and one dearer than that patch, one that marked
/// none, one that marked a tenth of them or more, and a reading without the paint's time or its
/// markers each fail naming `hidden`, so a key pays no more for its markers than for a patch.
#[test]
fn the_cost_check_judges_the_hidden_paint_against_the_typed_patch() {
    let within = 0.5 * FRACTION;
    let read = patch_costs(2000, 5000, [within; 3]);
    let sound: Value = serde_json::from_str(&read).expect("patch_costs writes JSON");
    let patch = sound["replaced"]["patch"]
        .as_f64()
        .expect("patch_costs writes the replaced patch's time");
    let line = patch_metrics::cost_check(&read).unwrap_or_else(|line| {
        panic!(
            "patch_metrics::cost_check must pass {read}, whose paint of hidden points takes 1 ms \
             against the typed patch's {patch} ms and marks 40 of {POINTS}: it failed it with \
             {line:?}"
        )
    });
    assert!(
        line.contains("`hidden`"),
        "patch_metrics::cost_check's line passing {read} must give the cost `hidden`: it reads \
         {line:?}"
    );
    let with = |field: &str, value: Option<Value>| {
        let mut read = sound.clone();
        let fields = read.as_object_mut().expect("patch_costs writes an object");
        match value {
            Some(value) => fields.insert(field.to_owned(), value),
            None => fields.remove(field),
        };
        read.to_string()
    };
    for (read, what) in [
        (
            with("hidden", Some(json!(patch + 1.0))),
            format!(
                "a hidden paint of {} ms against the patch's {patch}",
                patch + 1.0
            ),
        ),
        (
            with("marks", Some(json!(0))),
            "a hidden paint that marked 0".to_owned(),
        ),
        (
            with("marks", Some(json!(POINTS / 10))),
            format!("a hidden paint that marked {} of {POINTS}", POINTS / 10),
        ),
        (
            with("hidden", None),
            "a reading with no `hidden`".to_owned(),
        ),
        (with("marks", None), "a reading with no `marks`".to_owned()),
    ] {
        let line = failure(patch_metrics::cost_check, &read, &what);
        assert!(
            line.contains("`hidden`"),
            "patch_metrics::cost_check's line failing {what}, {read}, must name `hidden`, the \
             paint of hidden points: it reads {line:?}"
        );
    }
}

/// PJ11. The painted group fails a patch that left a marker of the older body standing before
/// the present, and a marker off its text after the patch or after the swap, each naming it and
/// not a sound case beside it. It fails a reading whose every patched page drew no marker, which
/// is the premise, and passes a case that drew none beside one that drew some, since the page
/// draws only the markers near its viewport.
#[test]
fn the_painted_group_judges_the_markers_after_the_patch() {
    let sound = played(SOUND, &json!({ "painted": [2, 2] }));
    let read = reading(std::slice::from_ref(&sound));
    let passed = patch_metrics::check("painted", &read);
    assert!(
        passed.is_ok(),
        "patch_metrics::check(\"painted\") must pass {read}, a patched page whose one marker \
         stands at its text both ways and none of the older body's after the patch: it answers \
         {passed:?}"
    );
    let painted = |name: &str, fields: Value| {
        let mut case = sound.clone();
        case["name"] = json!(name);
        if let (Some(case), Value::Object(fields)) = (case.as_object_mut(), fields) {
            case.extend(fields);
        }
        case
    };
    let cases = [
        (
            painted("the case of a stale marker", json!({ "cleared": [1, 0] })),
            "left",
        ),
        (
            painted("the case of a marker astray", json!({ "astray": [1, 0] })),
            "off their text",
        ),
        (
            painted(
                "the case of a swapped marker astray",
                json!({ "astray": [0, 1] }),
            ),
            "off their text",
        ),
    ];
    for (failing, needle) in &cases {
        assert_fails("painted", &sound, failing, needle);
    }
    let none = painted("the case of no marker", json!({ "marked": [0, 0] }));
    let alone = reading(std::slice::from_ref(&none));
    let line = failure(
        |r| patch_metrics::check("painted", r),
        &alone,
        "a painted reading whose one case drew no marker",
    );
    assert!(
        line.contains("drew no marker"),
        "patch_metrics::check(\"painted\") failing {alone}, whose every patched page drew no \
         marker, must say so, the group's premise: it reads {line:?}"
    );
    let beside = reading(&[sound, none]);
    let passed = patch_metrics::check("painted", &beside);
    assert!(
        passed.is_ok(),
        "patch_metrics::check(\"painted\") must pass {beside}, a case that drew no marker beside \
         one that drew one, since the page draws only the markers near its viewport: it answers \
         {passed:?}"
    );
}
