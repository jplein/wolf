// case: a root-relative reference that resolves, anchor included
// See notes/kept.md#kept-heading
fn kept() {}

// case: a root-relative reference to a file the root does not hold
// See notes/gone.md
fn gone() {}

// case: an anchor that matches no heading, which --files leaves to --root
// See notes/kept.md#absent
fn absent() {}
