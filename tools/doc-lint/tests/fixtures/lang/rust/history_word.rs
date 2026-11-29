// case: each phrase is reported, in a line or doc comment and in any case

// Keep the order from this change.
fn change() {}

/// It was rewritten in this increment.
fn increment() {}

// It USED TO BE slower.
fn used() {}

// The pre-change order holds.
fn pre() {}

// It follows the earlier decision.
fn decision() {}

// Nothing checked it until now.
fn until() {}

// case: the adverb after a verb is reported, but not after the, a, an or no

// It was previously slower.
fn was() {}

// Keep the previously cached value.
fn the() {}

// It keeps no previously drawn grid.
fn no() {}

// case: a phrase matches whole words joined by one space, on one line

// It drops previously-seen grids and keeps pre-changed text.
fn whole() {}

// It is this  change of state.
fn spaced() {}

// Keep this
// change in step.
fn split() {}

// case: two phrases on one line give one finding

// It was slow until now, before this change.
fn twice() {}

// case: the bare words of a runtime change of state are not reported

// The pane is now focused, the old process is gone, and the path no longer exists.
fn runtime() {}

// case: a phrase inside a string is not reported

fn strings() -> &'static str {
    "it used to be slower"
}
