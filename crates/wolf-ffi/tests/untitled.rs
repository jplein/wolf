//! Integration test for the ANONYMOUS-BUFFER naming feature: every anonymous/new
//! editable buffer gets a real, unsaved markdown name — `Untitled.md`, then
//! `Untitled 2.md`, `Untitled 3.md`, … (index 1 is un-numbered, so `Untitled 1.md`
//! is NEVER generated) — choosing the first name that collides with neither an
//! existing Neovim buffer NOR a file on disk in cwd. Naming sets `filetype=markdown`
//! (so the in-app preview gate passes) but NEVER writes the file to disk: an
//! `Untitled N.md` buffer is a new, unsaved document until the user explicitly
//! `:w`-saves it.
//!
//! This drives the RUST half against a REAL, hermetic Neovim — NO mocks, per the
//! project testing policy. It is the sibling of `file_actions.rs` / `preview.rs`
//! (same staging, reusing `tests/common/mod.rs`).
//!
//! ## Coverage
//!
//! 1. `startup_names_untitled_markdown_no_auto_write` — startup naming + no auto-write.
//! 2. `new_buffer_collides_up_the_sequence` — Cmd-N buffer collision: Untitled.md ->
//!    Untitled 2.md -> Untitled 3.md.
//! 3. `on_disk_collision_skips_to_untitled_2` — a real `Untitled.md` on disk forces
//!    the startup buffer to `Untitled 2.md`.
//! 4. `first_name_is_unnumbered_untitled` — index 1 is the bare `Untitled.md`, never
//!    `Untitled 1.md`.
//! 5. `new_buffer_writes_nothing_until_explicit_save` — naming never writes; an
//!    explicit `:w` DOES produce the file.
//! 6. `chdir_rehomes_anonymous_buffer` — opening a folder re-homes the untouched
//!    anonymous buffer into the new cwd (via the `Chdir` guard).
//! 7. `chdir_leaves_real_file_untouched` — the guard leaves a real, named file put
//!    across a `chdir` (no re-home).
//!
//! ## What backs it
//!
//! Backed by the `wolf_new_untitled` / `wolf_name_untitled_current` Lua helpers +
//! the `VimEnter` `WolfUntitled` autocmd in `runtime/nvim/init.lua`, wired into the
//! `NewBuffer` and `Chdir` arms of `crates/wolf-core/src/input.rs`. There is no
//! dedicated FFI method: this exercises the `new_buffer` / `chdir` / `open` /
//! `current_file` / `is_markdown_active` surface. The `//crates/wolf-ffi:untitled`
//! `rust_test` target runs this file under Bazel.

mod common;

use std::path::Path;

use common::{
    poll_last, send_ex_command, start_attached, wait_for_current_file, wait_for_cwd,
    wait_for_markdown_active,
};

/// The first (un-numbered) anonymous name; index 1 is implicit.
const UNTITLED_1: &str = "Untitled.md";
/// The second anonymous name (index 2 IS numbered).
const UNTITLED_2: &str = "Untitled 2.md";
/// The third anonymous name.
const UNTITLED_3: &str = "Untitled 3.md";
/// The name that must NEVER be generated (index 1 is un-numbered).
const UNTITLED_1_NUMBERED: &str = "Untitled 1.md";

/// The basename (final path component) of `path`, as an owned `String`.
fn basename(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[test]
fn startup_names_untitled_markdown_no_auto_write() {
    // Case 1: in a fresh, empty cwd the startup buffer is the markdown-typed `Untitled.md`, and
    // nothing is written to disk.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // Capture the cwd path BEFORE start so the disk assertion is unambiguous. Kept
    // alive until after `shutdown()`.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let cwd = tmp.path().to_path_buf();

    let handle = start_attached(&cwd);

    // The startup buffer is named Untitled.md and is markdown-typed.
    wait_for_current_file(&handle, UNTITLED_1);
    wait_for_markdown_active(&handle, true, "startup anonymous Untitled.md buffer");

    // ...but naming did NOT write the file to disk.
    assert!(
        !cwd.join(UNTITLED_1).exists(),
        "naming the anonymous buffer must NOT auto-write {UNTITLED_1} to disk"
    );

    handle.shutdown();
    drop(tmp);
}

#[test]
fn new_buffer_collides_up_the_sequence() {
    // Case 2: each `new_buffer` picks the next free buffer name: Untitled 2.md, then Untitled 3.md.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let cwd = tmp.path().to_path_buf();

    let handle = start_attached(&cwd);

    // Startup buffer occupies Untitled.md.
    wait_for_current_file(&handle, UNTITLED_1);

    // First Cmd-N: Untitled.md is taken by the (still-listed) startup buffer, so the
    // fresh buffer becomes Untitled 2.md.
    handle.new_buffer();
    wait_for_current_file(&handle, UNTITLED_2);

    // Second Cmd-N: Untitled.md and Untitled 2.md are both taken -> Untitled 3.md.
    handle.new_buffer();
    wait_for_current_file(&handle, UNTITLED_3);

    handle.shutdown();
    drop(tmp);
}

#[test]
fn on_disk_collision_skips_to_untitled_2() {
    // Case 3: a real `Untitled.md` file already on disk in cwd forces the startup
    // buffer to skip to `Untitled 2.md` (disk collision), still markdown-typed.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let cwd = tmp.path().to_path_buf();

    // Seed a real Untitled.md on disk BEFORE starting the core.
    std::fs::write(cwd.join(UNTITLED_1), "# pre-existing\n")
        .expect("failed to seed the on-disk Untitled.md");

    let handle = start_attached(&cwd);

    // The on-disk Untitled.md is a collision, so the anonymous buffer is Untitled 2.md.
    wait_for_current_file(&handle, UNTITLED_2);
    wait_for_markdown_active(
        &handle,
        true,
        "startup Untitled 2.md buffer (disk collision)",
    );

    handle.shutdown();
    drop(tmp);
}

#[test]
fn first_name_is_unnumbered_untitled() {
    // Case 4: the first index is the bare `Untitled.md` — the literal
    // `Untitled 1.md` must NEVER be generated.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let cwd = tmp.path().to_path_buf();

    let handle = start_attached(&cwd);

    wait_for_current_file(&handle, UNTITLED_1);

    // Exact-basename check: it is `Untitled.md`, not `Untitled 1.md`.
    let current = handle.current_file();
    let base = basename(&current);
    assert_eq!(
        base, UNTITLED_1,
        "the first anonymous name must be the un-numbered {UNTITLED_1:?}, got {base:?}"
    );
    assert_ne!(
        base, UNTITLED_1_NUMBERED,
        "the literal {UNTITLED_1_NUMBERED:?} must NEVER be generated"
    );

    handle.shutdown();
    drop(tmp);
}

#[test]
fn new_buffer_writes_nothing_until_explicit_save() {
    // Case 5: naming (startup + Cmd-N) never writes to disk; only an explicit `:w`
    // produces the file.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let cwd = tmp.path().to_path_buf();

    let handle = start_attached(&cwd);
    wait_for_current_file(&handle, UNTITLED_1);

    // Cmd-N -> Untitled 2.md.
    handle.new_buffer();
    wait_for_current_file(&handle, UNTITLED_2);

    // Neither the startup name nor the new name has been written to disk.
    assert!(
        !cwd.join(UNTITLED_1).exists(),
        "naming must NOT auto-write {UNTITLED_1} to disk"
    );
    assert!(
        !cwd.join(UNTITLED_2).exists(),
        "naming must NOT auto-write {UNTITLED_2} to disk"
    );

    // An explicit `:w` DOES write the current (Untitled 2.md) buffer — proving the
    // buffer is a normal, `:w`-able document.
    send_ex_command(&handle, ":w");
    let saved = poll_last(|| cwd.join(UNTITLED_2).exists(), |&saved| saved);
    assert!(
        saved,
        "an explicit :w must write {UNTITLED_2} to disk (the buffer is :w-able)"
    );

    handle.shutdown();
    drop(tmp);
}

#[test]
fn chdir_rehomes_anonymous_buffer() {
    // Case 6: a `chdir` re-homes the untouched anonymous buffer into the new cwd, still writing
    // nothing there.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // Two fresh, empty dirs: A (launch cwd) and B (the "opened folder").
    let dir_a = tempfile::tempdir().expect("failed to create temp cwd A");
    let dir_b = tempfile::tempdir().expect("failed to create temp cwd B");
    let cwd_a = dir_a.path().to_path_buf();
    let cwd_b = dir_b.path().to_path_buf();
    let canonical_b = cwd_b.canonicalize().expect("failed to canonicalize dir B");

    let handle = start_attached(&cwd_a);

    // Startup buffer is A/Untitled.md.
    wait_for_current_file(&handle, UNTITLED_1);

    // Open folder B: chdir re-homes the anonymous buffer into B.
    handle.chdir(cwd_b.to_string_lossy().into_owned());
    wait_for_cwd(&handle, &cwd_b);

    // Poll until current_file() is Untitled.md under B, comparing canonicalized parents
    // (`/var` vs `/private/var`).
    let rehomed = |current: &String| {
        current.ends_with(UNTITLED_1)
            && Path::new(current)
                .parent()
                .and_then(|parent| parent.canonicalize().ok())
                .is_some_and(|canonical_parent| canonical_parent == canonical_b)
    };
    let current = poll_last(|| handle.current_file(), rehomed);
    assert!(
        rehomed(&current),
        "chdir must re-home the anonymous buffer to <B>/{UNTITLED_1} (got {current:?}, B={canonical_b:?})"
    );

    // The re-home did NOT write a file into B.
    assert!(
        !cwd_b.join(UNTITLED_1).exists(),
        "re-homing must NOT auto-write {UNTITLED_1} into the opened folder"
    );

    handle.shutdown();
    drop(dir_a);
    drop(dir_b);
}

#[test]
fn chdir_leaves_real_file_untouched() {
    // Case 7: the re-home guard leaves a real, named file alone: after a chdir the current buffer
    // still names it.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    const REAL_FILE: &str = "real.md";

    let dir_a = tempfile::tempdir().expect("failed to create temp cwd A");
    let dir_b = tempfile::tempdir().expect("failed to create temp cwd B");
    let cwd_a = dir_a.path().to_path_buf();
    let cwd_b = dir_b.path().to_path_buf();

    // Seed a real markdown file in A and open it.
    let real_path = cwd_a.join(REAL_FILE);
    std::fs::write(&real_path, "# Real Heading\n\nBody.\n").expect("failed to seed real.md");

    let handle = start_attached(&cwd_a);

    handle.open(real_path.to_string_lossy().into_owned());
    wait_for_current_file(&handle, REAL_FILE);

    // chdir to B: the guard (name is a real, non-Untitled file) prevents re-home.
    handle.chdir(cwd_b.to_string_lossy().into_owned());
    wait_for_cwd(&handle, &cwd_b);

    // After the chdir landed, the current buffer is STILL the real file — the guard
    // left it untouched (it was NOT renamed to Untitled.md).
    let current = handle.current_file();
    assert!(
        current.ends_with(REAL_FILE),
        "the guard must leave a real named file put across a chdir (got {current:?})"
    );
    assert!(
        !current.ends_with(UNTITLED_1),
        "the guard must NOT re-home a real file to {UNTITLED_1} (got {current:?})"
    );

    handle.shutdown();
    drop(dir_a);
    drop(dir_b);
}
