//! Table tests for `font_size_ui`, the size a tab's font size commands step it to: the
//! bounds and the step, `increased`, `decreased` and `clamped`, `next_size`, which
//! answers the size a command takes a tab to, or `None` when the size stays, and `scale`,
//! the tab's font scale.
//!
//! The cases of `constants` to `clamped_in_range_is_unchanged`, and the scale's FZ1 and
//! FZ2, are `crates/wolf-macos/Tests/WolfKeyMapTests/FontSizeSeamTests.swift`'s, with its
//! names without `test`, its values and its tolerance, its initial size the launch size.
//! The `next_size` cases are this side's own, since the Swift seam has no Reset and
//! no `next_size`. Every expected value is a literal, never one of the seam's constants.
//!
//! | test | what it pins |
//! | --- | --- |
//! | `constants` | the bounds 6 and 72 and the step 1 |
//! | `increased_steps_up_by_one_below_max` | 14 steps up to 15 |
//! | `increased_clamps_at_max` | 71 steps up to 72, and 72 stays |
//! | `decreased_steps_down_by_one_above_min` | 14 steps down to 13 |
//! | `decreased_clamps_at_min` | 7 steps down to 6, and 6 stays |
//! | `clamped_below_min_returns_min` | 3 clamps to 6 |
//! | `clamped_above_max_returns_max` | 100 clamps to 72 |
//! | `clamped_in_range_is_unchanged` | 14, 6 and 72 pass through |
//! | `next_size_steps_by_the_change` | Increase and Decrease from 14 |
//! | `reset_returns_the_launch_size` | Reset returns the launch size, in or out of the bounds |
//! | `a_change_that_keeps_the_size_is_none` | a step at a bound, and a Reset at the launch size |
//! | `a_launch_outside_the_bounds_steps_into_them` | the first step from 100 or 3 |
//! | `scale_is_the_current_size_over_the_launch_size` | FZ1: 16 over 14, and 14 over 14 |
//! | `scale_is_one_while_a_size_is_not_finite_and_positive` | FZ2: a size of 0, -1, NaN or infinity |

use wolf_gnome::font_size_ui::{
    clamped, decreased, increased, next_size, scale, FontSizeChange, MAX_POINT_SIZE,
    MIN_POINT_SIZE, STEP,
};

/// Tolerance for the exact-valued `f64` assertions below, `FontSizeSeamTests.swift`'s `eps`.
const EPS: f64 = 1e-9;

/// Asserts `got` is `want` within [`EPS`], with `what` naming the case.
fn assert_size(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() <= EPS, "{what}: got {got}, want {want}");
}

/// The documented bounds and step.
#[test]
fn constants() {
    assert_size(
        MIN_POINT_SIZE,
        6.0,
        "MIN_POINT_SIZE == 6, the smallest size a command steps a tab to",
    );
    assert_size(
        MAX_POINT_SIZE,
        72.0,
        "MAX_POINT_SIZE == 72, the largest size a command steps a tab to",
    );
    assert_size(STEP, 1.0, "STEP == 1 point a command");
}

/// A step up well below the maximum adds one point.
#[test]
fn increased_steps_up_by_one_below_max() {
    assert_size(
        increased(14.0),
        15.0,
        "increased(14) == 14 + 1 == 15 (well below the max); 16 means a step of two",
    );
}

/// A step up reaches the maximum exactly, and stays there.
#[test]
fn increased_clamps_at_max() {
    assert_size(
        increased(71.0),
        72.0,
        "increased(71) == 72 (steps up to exactly the max)",
    );
    assert_size(
        increased(72.0),
        72.0,
        "increased(72) stays at 72 (already at the max); 73 means the step is not clamped",
    );
}

/// A step down well above the minimum takes one point off.
#[test]
fn decreased_steps_down_by_one_above_min() {
    assert_size(
        decreased(14.0),
        13.0,
        "decreased(14) == 14 - 1 == 13 (well above the min); 12 means a step of two",
    );
}

/// A step down reaches the minimum exactly, and stays there.
#[test]
fn decreased_clamps_at_min() {
    assert_size(
        decreased(7.0),
        6.0,
        "decreased(7) == 6 (steps down to exactly the min)",
    );
    assert_size(
        decreased(6.0),
        6.0,
        "decreased(6) stays at 6 (already at the min); 5 means the step is not clamped",
    );
}

/// A size below the minimum is pinned to it.
#[test]
fn clamped_below_min_returns_min() {
    assert_size(
        clamped(3.0),
        6.0,
        "clamped(3) == 6 (below the min is pinned to the min); 3 means no lower bound",
    );
}

/// A size above the maximum is pinned to it.
#[test]
fn clamped_above_max_returns_max() {
    assert_size(
        clamped(100.0),
        72.0,
        "clamped(100) == 72 (above the max is pinned to the max); 100 means no upper bound",
    );
}

/// A size in the bounds, the bounds included, passes through.
#[test]
fn clamped_in_range_is_unchanged() {
    assert_size(
        clamped(14.0),
        14.0,
        "clamped(14) == 14 (an in-range value is passed through)",
    );
    assert_size(
        clamped(6.0),
        6.0,
        "clamped(6) == 6 (the min is in range); 7 means the bound is exclusive or moved",
    );
    assert_size(
        clamped(72.0),
        72.0,
        "clamped(72) == 72 (the max is in range); 71 means the bound is exclusive or moved",
    );
}

/// Increase and Decrease take a tab one step from its size, whatever its launch size.
/// This side's own case: the Swift seam has no `next_size`.
#[test]
fn next_size_steps_by_the_change() {
    assert_eq!(
        next_size(FontSizeChange::Increase, 14.0, 14.0),
        Some(15.0),
        "Increase from 14 must answer 15; 13 means Increase steps down, None that it does nothing"
    );
    assert_eq!(
        next_size(FontSizeChange::Decrease, 14.0, 14.0),
        Some(13.0),
        "Decrease from 14 must answer 13; 15 means Decrease steps up, None that it does nothing"
    );
}

/// Reset returns a tab to the size it launched at, which a launch size outside the bounds
/// is too. This side's own case: the Swift seam has no Reset.
#[test]
fn reset_returns_the_launch_size() {
    assert_eq!(
        next_size(FontSizeChange::Reset, 20.0, 14.0),
        Some(14.0),
        "Reset at 20 of a tab launched at 14 must answer 14; None or 20 means Reset keeps the \
         tab's size"
    );
    assert_eq!(
        next_size(FontSizeChange::Reset, 72.0, 100.0),
        Some(100.0),
        "Reset at 72 of a tab launched at 100 must answer 100; None means Reset clamps the \
         launch size into the bounds, where 72 already is"
    );
}

/// A command that leaves the size where it is answers `None`, so nothing is laid out again:
/// a step at a bound, and a Reset at the launch size. This side's own case.
#[test]
fn a_change_that_keeps_the_size_is_none() {
    let cases = [
        (
            FontSizeChange::Increase,
            72.0,
            14.0,
            "Increase at the max of 72",
        ),
        (
            FontSizeChange::Decrease,
            6.0,
            14.0,
            "Decrease at the min of 6",
        ),
        (
            FontSizeChange::Reset,
            14.0,
            14.0,
            "Reset at the launch size of 14",
        ),
    ];
    for (change, current, launch, what) in cases {
        assert_eq!(
            next_size(change, current, launch),
            None,
            "{what} (current {current}, launch {launch}) leaves the size where it is, so it \
             must answer None; Some({current}) means an unchanged size is reported as a change"
        );
    }
}

/// The first Increase or Decrease from a launch size outside the bounds lands inside them.
/// This side's own case, the Swift seam's `increased(100) == 72` through `next_size`.
#[test]
fn a_launch_outside_the_bounds_steps_into_them() {
    assert_eq!(
        next_size(FontSizeChange::Increase, 100.0, 100.0),
        Some(72.0),
        "Increase from a launch size of 100 must land on the max of 72; Some(101.0) means the \
         step is not clamped"
    );
    assert_eq!(
        next_size(FontSizeChange::Decrease, 3.0, 3.0),
        Some(6.0),
        "Decrease from a launch size of 3 must land on the min of 6; Some(2.0) means the step \
         is not clamped"
    );
}

/// FZ1. The scale is the current size over the launch size.
#[test]
fn scale_is_the_current_size_over_the_launch_size() {
    assert_size(
        scale(16.0, 14.0),
        16.0 / 14.0,
        "scale(16, 14) == 16 / 14; 14 / 16 means the sizes are swapped",
    );
    assert_size(
        scale(14.0, 14.0),
        1.0,
        "scale(14, 14) == 1, the scale of a tab at the size it opened at",
    );
}

/// FZ2. The scale is 1 while either size is not finite and positive.
#[test]
fn scale_is_one_while_a_size_is_not_finite_and_positive() {
    for (current, launch) in [
        (14.0, 0.0),
        (14.0, -1.0),
        (0.0, 14.0),
        (14.0, f64::NAN),
        (f64::INFINITY, 14.0),
        (14.0, f64::INFINITY),
    ] {
        assert_size(
            scale(current, launch),
            1.0,
            &format!(
                "scale({current}, {launch}) == 1, since one size is not finite and positive; any \
                 other answer zooms a page by no size a tab has"
            ),
        );
    }
}
