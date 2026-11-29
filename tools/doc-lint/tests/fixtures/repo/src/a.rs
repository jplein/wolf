// See notes/src/a.rs.md#good-heading
fn good() {}

// See notes/src/a.rs.md#the-foo-call and notes/src/a.rs.md#dup
fn foo() {}

// See notes/src/a.rs.md#dup-1, and the whole file in notes/src/a.rs.md.
fn dup() {}

// Broken path: notes/src/missing.rs.md
fn missing() {}

// Broken anchor: notes/src/a.rs.md#nope
fn nope() {}

/// Doc comments are scanned for references too: specs/nope.md
fn doc() {}

fn string() -> &'static str {
    "notes/x.md"
}

// A placeholder is not a reference: notes/<crate>-decisions.md
fn placeholder() {}

// Counterpart: crates/x/Present.swift, and with a fragment, crates/x/Present.swift#L1
fn swift() {}

// Missing counterpart: crates/x/Missing.swift
fn missing_swift() {}

// Swift mirror: notes/crates/x/Present.swift.md#absent
fn swift_mirror() {}
