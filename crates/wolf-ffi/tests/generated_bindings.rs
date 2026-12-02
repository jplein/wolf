//! Guard: the committed swift-bridge bindings under `crates/wolf-ffi/generated/` are what
//! `gen_bindings` writes from `src/lib.rs`.
//!
//! Swift compiles against the committed headers and glue, and C linkage carries no types, so a
//! signature changed in `src/lib.rs` without a regeneration still compiles and links, then passes
//! its arguments in the wrong shape at run time. This test runs the real `gen_bindings` binary as
//! `bazel run //crates/wolf-ffi:gen_bindings` does, with `BUILD_WORKSPACE_DIRECTORY` naming the
//! workspace root, but names a scratch tree that holds only a copy of `src/lib.rs`. It then
//! compares what the binary wrote there with the committed files, byte for byte.
//!
//! The generator is Cargo's `CARGO_BIN_EXE_gen_bindings`, or under Bazel the `:gen_bindings`
//! runfile named by `WOLF_TEST_GEN_BINDINGS`. The crate directory is the grandparent of the
//! `src/lib.rs` runfile Bazel names in `WOLF_TEST_BRIDGE_SRC`, else `CARGO_MANIFEST_DIR`, which
//! under Bazel is a build-sandbox path that is gone at run time.
//!
//! The scratch `generated/` starts empty, so it must end up holding exactly the files the
//! generator writes: a generator that wrote nowhere, or into the real tree, fails the file set
//! before any content is compared. `module.modulemap` and `wolf_ffi_wake.h` are hand-written and
//! committed beside the generated files, so they are not in that set.

use std::path::{Path, PathBuf};
use std::process::Command;

use wolf_test_support::resolve_test_runfile;

/// The variable Bazel names the `:gen_bindings` runfile in.
const GEN_BINDINGS_ENV: &str = "WOLF_TEST_GEN_BINDINGS";

/// The variable Bazel names the `src/lib.rs` runfile in.
const BRIDGE_SRC_ENV: &str = "WOLF_TEST_BRIDGE_SRC";

/// The crate's path under the workspace root, where `gen_bindings` reads and writes.
const CRATE_REL: &str = "crates/wolf-ffi";

/// The files `gen_bindings` writes into `generated/`, sorted by name.
const GENERATED_FILES: [&str; 4] = [
    "SwiftBridgeCore.h",
    "SwiftBridgeCore.swift",
    "wolf-ffi.h",
    "wolf-ffi.swift",
];

/// The `gen_bindings` binary this build produced.
fn gen_bindings_bin() -> PathBuf {
    option_env!("CARGO_BIN_EXE_gen_bindings")
        .map(PathBuf::from)
        .or_else(|| resolve_test_runfile(GEN_BINDINGS_ENV))
        .unwrap_or_else(|| {
            panic!(
                "no gen_bindings binary: Cargo sets CARGO_BIN_EXE_gen_bindings for \
                 src/bin/gen_bindings.rs, and Bazel names the :gen_bindings runfile in \
                 {GEN_BINDINGS_ENV}. Neither means the binary or the target's data and env wiring \
                 is missing."
            )
        })
}

/// The directory holding the committed `src/lib.rs` and `generated/`.
fn crate_dir() -> PathBuf {
    if let Some(lib_rs) = resolve_test_runfile(BRIDGE_SRC_ENV) {
        return lib_rs
            .parent()
            .and_then(Path::parent)
            .unwrap_or_else(|| panic!("{} has no grandparent", lib_rs.display()))
            .to_path_buf();
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The 1-based number of the first line at which `a` and `b` differ, given that they differ.
fn first_differing_line(a: &str, b: &str) -> usize {
    let mut a_lines = a.split_inclusive('\n');
    let mut b_lines = b.split_inclusive('\n');
    let mut line = 1;
    loop {
        match (a_lines.next(), b_lines.next()) {
            (Some(x), Some(y)) if x == y => line += 1,
            _ => return line,
        }
    }
}

#[test]
fn the_committed_bindings_match_a_fresh_generation() {
    let bin = gen_bindings_bin();
    let crate_dir = crate_dir();
    let committed = crate_dir.join("generated");

    let scratch = tempfile::tempdir().expect("failed to create the scratch workspace");
    let scratch_crate = scratch.path().join(CRATE_REL);
    let scratch_generated = scratch_crate.join("generated");
    std::fs::create_dir_all(scratch_crate.join("src")).expect("failed to create the scratch src/");
    std::fs::create_dir_all(&scratch_generated).expect("failed to create the scratch generated/");
    let lib_rs = crate_dir.join("src").join("lib.rs");
    std::fs::copy(&lib_rs, scratch_crate.join("src").join("lib.rs")).unwrap_or_else(|e| {
        panic!(
            "copying {} into the scratch tree failed: {e}. Under Bazel {BRIDGE_SRC_ENV} must name \
             the src/lib.rs runfile; under Cargo it is read beside CARGO_MANIFEST_DIR.",
            lib_rs.display()
        )
    });

    // On the child only: a set_var would race this binary's other threads.
    let out = Command::new(&bin)
        .env("BUILD_WORKSPACE_DIRECTORY", scratch.path())
        .output()
        .unwrap_or_else(|e| panic!("failed to run {}: {e}", bin.display()));
    assert!(
        out.status.success(),
        "gen_bindings exited {} on a copy of {}: it no longer generates from the bridge module, \
         so no comparison could run.\n--- stdout ---\n{}\n--- stderr ---\n{}",
        out.status,
        lib_rs.display(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );

    let mut written: Vec<String> = std::fs::read_dir(&scratch_generated)
        .expect("failed to list the scratch generated/")
        .map(|entry| {
            entry
                .expect("failed to read a scratch generated/ entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    written.sort();
    assert_eq!(
        written, GENERATED_FILES,
        "gen_bindings wrote another file set into the scratch generated/. An empty set means it \
         wrote somewhere other than $BUILD_WORKSPACE_DIRECTORY/{CRATE_REL}/generated; other names \
         mean it renamed its outputs (such as the per-crate name it passes swift-bridge) or no \
         longer flattens swift-bridge's nested per-crate directory, and the committed set, and \
         the Bazel targets that name it, must follow."
    );

    let mut stale = Vec::new();
    for name in GENERATED_FILES {
        let fresh = std::fs::read(scratch_generated.join(name))
            .unwrap_or_else(|e| panic!("failed to read the generated {name}: {e}"));
        let kept = std::fs::read(committed.join(name)).unwrap_or_else(|e| {
            panic!(
                "failed to read the committed {}: {e}",
                committed.join(name).display()
            )
        });
        if fresh != kept {
            let line = first_differing_line(
                &String::from_utf8_lossy(&kept),
                &String::from_utf8_lossy(&fresh),
            );
            stale.push(format!("generated/{name} (first differs at line {line})"));
        }
    }
    assert!(
        stale.is_empty(),
        "the committed swift-bridge bindings are stale against src/lib.rs: {}. Swift would call \
         the Rust side through signatures it no longer has. Regenerate them with `bazel run \
         //crates/wolf-ffi:gen_bindings` and commit generated/.",
        stale.join(", ")
    );
}
