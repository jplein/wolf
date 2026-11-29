//! Leg tables whose header cells are banned.

/// | # | edit | predicted red | measured |
/// | - | ---- | ------------- | -------- |
/// | 1 | a    | b             | c        |
fn first() {}

mod inner {
    //! | ID | Falsifier | Expected red symptom |
    //! | -- | --------- | -------------------- |
}

// | revert | smoke |
// | ------ | ----- |
fn second() {}

struct Probe;

impl Probe {
    /// | step | measured red |
    /// | ---- | ------------ |
    fn third() {}
}
