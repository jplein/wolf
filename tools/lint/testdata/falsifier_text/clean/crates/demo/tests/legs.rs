//! Leg tables whose header cells are all allowed, and prose that names no record.

/// | # | assertion | kind |
/// | - | --------- | ---- |
/// | 1 | edit      | seam |
///
/// | editor | measured value | verbatim output |
/// | ------ | -------------- | --------------- |
/// | vim    | 3              | ok              |
fn legs() {}

// | edit |
fn lone_row() {}

/// The value predicted: three. STORED: yes. RENDERED: yes.
///
/// MEASURED: the probe reads three. FALSIFIABLE: every row.
///
/// This is the one falsifying edit that exists, and red-run reverts are kept out.
fn prose() {
    let _ = format!("{FILE_IGNORED:?}");
}
