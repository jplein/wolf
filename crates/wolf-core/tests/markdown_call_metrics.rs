//! Tests of the page logic's cost checks' judges, `call_metrics::cost_check` and
//! `call_metrics::swap_check` (specs/edit-in-place-page.md#active-range), on hand-written
//! readings: each call within its bound in `BOUNDS` passes and one past it fails naming it, each
//! swap within `SWAP_BOUND` times the swap before the calls passes and one past it fails naming
//! it, and a reading that gives nothing to judge fails saying why.
//!
//! Pure: no Neovim and no web view. wolf-gnome's `preview_dom.rs` and wolf-macos's
//! `PreviewStylesheetDomTests.swift` run `cost_script` and `swap_script` in a real page and judge
//! what they answer.
//!
//! | ID | Test |
//! | --- | --- |
//! | CM1 | [`the_cost_check_passes_each_call_at_its_bound`] |
//! | CM2 | [`the_cost_check_fails_each_call_past_its_bound`] |
//! | CM3 | [`the_cost_check_judges_nothing_it_cannot_read`] |
//! | CM4 | [`the_swap_check_passes_swaps_at_its_bound`] |
//! | CM5 | [`the_swap_check_fails_each_swap_past_its_bound`] |
//! | CM6 | [`the_swap_check_judges_nothing_it_cannot_read`] |

use wolf_core::markdown::call_metrics::{cost_check, swap_check, BOUNDS, SWAP_BOUND};

/// What a cost check's failing line holds before the line of every call, which names only the
/// calls past their bounds.
const EVERY_CALL: &str = "; every call:";

/// The swaps `swap_check` judges after the calls, by the names its reading gives them.
const AFTER: [&str; 3] = ["views", "hit", "paint"];

/// One body of a cost reading: `children` after the key's span, `parts` among them, the active
/// `paragraph`'s index and each call's time in ms, the time of `name` given by `time(name)` or
/// left out for `None`.
fn body(
    children: usize,
    parts: usize,
    paragraph: i64,
    time: impl Fn(&str) -> Option<f64>,
) -> String {
    let times: Vec<String> = BOUNDS
        .iter()
        .filter_map(|&(name, _)| time(name).map(|ms| format!(r#""{name}":{ms:?}"#)))
        .collect();
    format!(
        r#"{{"children":{children},"parts":{parts},"paragraph":{paragraph},"rows":[8,1,1,1],"times":{{{}}}}}"#,
        times.join(",")
    )
}

/// A short body of two parts whose every call reads 1 ms.
fn short() -> String {
    body(2, 2, 5, |_| Some(1.0))
}

/// A long body of two parts whose every call reads its bound in ms, so a ratio of its bound
/// against [`short`].
fn long() -> String {
    body(2, 2, 5, |name| Some(bound(name)))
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

/// The reading `swap_script` returns.
fn swaps(before: f64, after: [f64; 3], answered: bool, painted: usize) -> String {
    let [views, hit, paint] = after;
    format!(
        r#"{{"before":{before:?},"views":{views:?},"hit":{hit:?},"paint":{paint:?},"answered":{answered},"painted":{painted}}}"#
    )
}

/// The line `check` fails `reading` with; panics, naming `what`, when it passes the reading.
fn failure(check: fn(&str) -> Result<String, String>, reading: &str, what: &str) -> String {
    match check(reading) {
        Err(line) => line,
        Ok(line) => panic!("the check must fail {what}, {reading}: it passed it with {line:?}"),
    }
}

/// CM1. A reading whose every call takes its bound times as long in the long body passes, and
/// its line names every call.
#[test]
fn the_cost_check_passes_each_call_at_its_bound() {
    let reading = costs(&short(), &long());
    let line = cost_check(&reading).unwrap_or_else(|line| {
        panic!(
            "cost_check must pass {reading}, whose every call reads exactly its bound in the long \
             body against 1 ms in the short: it failed it with {line:?}. A bound is the most a \
             ratio may be, so a call at its bound is within it"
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

/// CM2. A reading with one call past its bound, at 1.25 times it, and every other at its bound
/// fails, naming that call and no other among the calls past their bounds.
#[test]
fn the_cost_check_fails_each_call_past_its_bound() {
    for &(name, b) in BOUNDS {
        let long = body(2, 2, 5, |n| {
            Some(if n == name { 1.25 * b } else { bound(n) })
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
/// paragraph to time, a call with no time and a call that reads 0 ms in the short body each fail
/// with a line saying why, and none as a call past its bound.
#[test]
fn the_cost_check_judges_nothing_it_cannot_read() {
    let (last, _) = BOUNDS[BOUNDS.len() - 1];
    let (first, _) = BOUNDS[0];
    let cases = [
        (
            costs(&short(), &body(4, 3, 5, |name| Some(bound(name)))),
            "a long body of 3 parts among 4 children",
            "the long body holds 3 part(s) among its",
        ),
        (
            costs(&body(0, 0, 5, |_| Some(1.0)), &long()),
            "a short body of 0 parts and 0 children",
            "the short body holds 0 part(s) among its",
        ),
        (
            costs(&body(2, 2, -1, |_| Some(1.0)), &long()),
            "a short body whose paragraph is -1",
            "the short body holds no paragraph",
        ),
        (
            costs(
                &short(),
                &body(2, 2, 5, |name| (name != last).then(|| bound(name))),
            ),
            "a long body with no time for the last call",
            "has no time",
        ),
        (
            costs(
                &body(2, 2, 5, |name| Some(if name == first { 0.0 } else { 1.0 })),
                &long(),
            ),
            "a short body whose first call reads 0 ms",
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

/// CM6. A reading whose swap before the calls reads 0 ms, whose hit answered nothing or whose
/// paint left no range each fails with a line saying nothing reads, and none as a swap past its
/// bound.
#[test]
fn the_swap_check_judges_nothing_it_cannot_read() {
    for (reading, what) in [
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
