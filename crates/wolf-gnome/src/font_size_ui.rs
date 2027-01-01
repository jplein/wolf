//! A tab's font size commands, as arithmetic: the size Increase Font Size and Decrease Font Size
//! step a tab to, between the bounds, the size Reset Font Size returns it to, and the font scale
//! a page of the tab is drawn at.
//!
//! Its pure seams are `next_size`, over `clamped`, `increased` and `decreased`, and `scale`.

/// The smallest point size a font size command steps a tab to.
pub const MIN_POINT_SIZE: f64 = 6.0;

/// The largest point size a font size command steps a tab to.
pub const MAX_POINT_SIZE: f64 = 72.0;

/// How far Increase Font Size and Decrease Font Size step a tab's size, in points.
pub const STEP: f64 = 1.0;

/// A font size command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontSizeChange {
    /// Increase Font Size: one [`STEP`] up, to at most [`MAX_POINT_SIZE`].
    Increase,
    /// Decrease Font Size: one [`STEP`] down, to at least [`MIN_POINT_SIZE`].
    Decrease,
    /// Reset Font Size: back to the size the app launched with.
    Reset,
}

/// `size` clamped into `[MIN_POINT_SIZE, MAX_POINT_SIZE]`.
#[must_use]
pub fn clamped(size: f64) -> f64 {
    size.clamp(MIN_POINT_SIZE, MAX_POINT_SIZE)
}

/// The next size up from `current`: `clamped(current + STEP)`.
#[must_use]
pub fn increased(current: f64) -> f64 {
    clamped(current + STEP)
}

/// The next size down from `current`: `clamped(current - STEP)`.
#[must_use]
pub fn decreased(current: f64) -> f64 {
    clamped(current - STEP)
}

/// The size `change` takes a tab at `current` points to, which opened at `launch` points, or
/// `None` when the tab stays at `current`, as a step at a bound and a Reset at `launch` do.
///
/// A `launch` outside the bounds is where Reset returns, and the first step from it lands inside
/// them.
#[must_use]
pub fn next_size(change: FontSizeChange, current: f64, launch: f64) -> Option<f64> {
    let next = match change {
        FontSizeChange::Increase => increased(current),
        FontSizeChange::Decrease => decreased(current),
        FontSizeChange::Reset => launch,
    };
    (next != current).then_some(next)
}

/// A tab's font scale (`specs/preview.md#font-size`): its size `current` over the size it opened
/// at, `launch`, both in points, or 1 while either is not finite and positive.
#[must_use]
pub fn scale(current: f64, launch: f64) -> f64 {
    let positive = |size: f64| size.is_finite() && size > 0.0;
    if positive(current) && positive(launch) {
        current / launch
    } else {
        1.0
    }
}
