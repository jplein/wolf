// Resolves: `items.rs::near`
fn near() {}

// Resolves with a call: `items.rs::near()`
// Resolves by a longer path: `src/items.rs::near`
fn resolved() {}

// Resolves in the other candidate: `items.rs::far`
fn other() {}

// A second segment is no reference: `items.rs::Near::x`
// A module path is no reference: `crate::items::near`
fn not_references() {}

// A skipped prefix is no reference: `tools/doc-lint/tests/fixtures/x.rs::y`
fn skipped() {}

// Declared nowhere: `items.rs::nowhere`
fn nowhere_ref() {}

// Declared only in a comment: `items.rs::ghost`
// fn ghost() {}
fn ghost_ref() {}

// Declared only in a string: `items.rs::spectre`
fn spectre_ref() -> &'static str {
    "fn spectre() {}"
}

// In no file: `gone.rs::x`
fn gone_ref() {}

/// A doc comment is read too: `items.rs::absent()`
fn absent_ref() {}

fn string_ref() -> &'static str {
    "`items.rs::lost`"
}
