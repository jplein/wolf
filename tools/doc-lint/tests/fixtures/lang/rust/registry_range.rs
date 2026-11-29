// case: token spans joined by an ellipsis, two dots or three dots are reported

// The ids run `0` … `30`.
fn ellipsis() {}

/// The keys run `NEW_WINDOW` .. `ZOOM_PANE`.
fn dots() {}

// The keys run `F1`...`F12`.
fn three_dots() {}

// The ids run `Rule::A`..`Rule::B`.
fn paths() {}

// case: a dash joins digit spans only, and two ranges on one line give one finding

// The codes `12`–`15` and `82`-`85` echo a reason.
fn dashes() {}

// The codes `12`–`15` echo a reason.
fn en_dash() {}

// The codes `82`-`85` echo a reason.
fn hyphen() {}

// It subtracts `width` - `left`, and pairs `a`–`b`.
fn names() {}

// case: a quoted range is not reported

// The rule bans "`0` … `30`" in prose.
fn quoted() {}

// case: a single span, a span holding no token, bare numbers and an em dash are no range

// Loop over `0..30`, keep `<math`…`</math>` whole, and see steps 1–3.
fn not_ranges() {}

// The span `a` — `b` is punctuation.
fn em_dash() {}

// case: a range inside a string is not reported

fn strings() -> &'static str {
    "`0` … `30`"
}
