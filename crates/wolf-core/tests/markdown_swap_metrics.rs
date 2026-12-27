//! Tests of the swap check's judge, `swap_metrics::check` (specs/markdown-stylesheet.md#tests),
//! on hand-written readings: a ratio of the two bodies' least swap times within `RATIO_BOUND`
//! passes, one past it fails naming the rule it breaks, and a reading that gives no ratio fails
//! saying why.
//!
//! Pure: no Neovim and no web view. wolf-gnome's `preview_dom.rs` and wolf-macos's
//! `PreviewStylesheetDomTests.swift` run `script` in a real page and judge what it answers.
//!
//! | ID | Test |
//! | --- | --- |
//! | SW1 | [`a_ratio_within_the_bound_passes`] |
//! | SW2 | [`a_ratio_past_the_bound_fails`] |
//! | SW3 | [`a_reading_with_no_ratio_fails`] |

use wolf_core::markdown::swap_metrics::{check, RATIO_BOUND};

/// The line `check` fails `reading` with; panics, naming `what`, when it passes the reading.
fn failure(reading: &str, what: &str) -> String {
    match check(reading) {
        Err(line) => line,
        Ok(line) => panic!("check must fail {what}, {reading}: it passed it with {line:?}"),
    }
}

/// The reading the swap script returns for each body's swap times, in milliseconds.
fn reading(small: &[f64], large: &[f64]) -> String {
    format!(r#"{{"small":{small:?},"large":{large:?}}}"#)
}

/// The ratio of `pick` of `large`'s times to `pick` of `small`'s, `pick` choosing one of two.
fn ratio(small: &[f64], large: &[f64], pick: fn(f64, f64) -> f64) -> f64 {
    let chosen = |times: &[f64]| times.iter().copied().reduce(pick).unwrap_or(f64::NAN);
    chosen(large) / chosen(small)
}

/// SW1. A reading whose bodies' least times are within the bound passes, though its largest
/// times are not, and its line gives each least time.
#[test]
fn a_ratio_within_the_bound_passes() {
    let (small, large) = ([40.0, 11.0, 11.0], [400.0, 44.0, 400.0]);
    let (least, most) = (
        ratio(&small, &large, f64::min),
        ratio(&small, &large, f64::max),
    );
    assert!(
        least <= RATIO_BOUND && most > RATIO_BOUND,
        "premise: the least times' ratio, {least}, must be within RATIO_BOUND, {RATIO_BOUND}, and \
         the largest times', {most}, past it, so that only a judge of each body's least time \
         passes this reading"
    );
    let reading = reading(&small, &large);
    let line = check(&reading).unwrap_or_else(|line| {
        panic!(
            "check must pass {reading}, whose least times are 11 and 44 ms, a ratio of {least} \
             within {RATIO_BOUND}: it failed it with {line:?}. A ratio of {most} in the line is \
             one of the largest times"
        )
    });
    for least in ["44 ms", "11 ms"] {
        assert!(
            line.contains(least),
            "check's line for {reading} must give each body's least time, {least:?} among them: \
             it reads {line:?}"
        );
    }
}

/// SW2. A reading whose larger body's least time passes the bound times the smaller's fails, its
/// line giving both times and linking the rule a sheet breaks.
#[test]
fn a_ratio_past_the_bound_fails() {
    let (small, large) = ([166.0, 161.0, 170.0], [2557.0, 2508.0, 2600.0]);
    let least = ratio(&small, &large, f64::min);
    assert!(
        least > RATIO_BOUND,
        "premise: the least times' ratio, {least}, must be past RATIO_BOUND, {RATIO_BOUND}, so \
         this reading must fail"
    );
    let reading = reading(&small, &large);
    let line = failure(&reading, "a ratio past the bound");
    for needle in ["2508 ms", "161 ms", "selector-cost"] {
        assert!(
            line.contains(needle),
            "check's line failing {reading} must hold {needle:?}: each body's least time, and the \
             spec's Selector cost, which the failure breaks. It reads {line:?}"
        );
    }
}

/// SW3. A reading that is not the script's, one with a body that has no time, and one whose
/// smaller body reads no time each fail with a line saying why, and none as a ratio past the
/// bound.
#[test]
fn a_reading_with_no_ratio_fails() {
    for (reading, what, needle) in [
        (
            "no reading",
            "a reading that is not JSON",
            "not the swap script's",
        ),
        (
            r#"{"small":[11],"large":[]}"#,
            "a reading whose larger body has no time",
            "no swap time",
        ),
        (
            r#"{"small":[0,0,0],"large":[44,45,46]}"#,
            "a reading whose smaller body reads 0 ms",
            "reads 0 ms",
        ),
    ] {
        let line = failure(reading, what);
        assert!(
            line.contains(needle) && !line.contains("selector-cost"),
            "check's line failing {what}, {reading}, must hold {needle:?} and not \
             \"selector-cost\": a reading with no ratio breaks no rule of the sheets. It reads \
             {line:?}"
        );
    }
}
