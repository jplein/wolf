//! Falsifier records under each label the check bans.

/// FALSIFYING EDIT: return early.
///
/// SECOND FALSIFYING EDIT: drop the guard.
///
/// PREDICTED: the probe fails.
///
/// RED: the probe fails.
///
/// Falsifying edits: drop both calls.
///
/// Falsifier: drop the call.
///
/// 1. The flag is set. Falsify: clear it.
///
/// ## Red-run reverts
///
/// ## Measured red run
fn records() {
    const S: &str = "#   RED: the probe fails";
    let _ = S;
}
