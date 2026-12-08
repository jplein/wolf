//! Integration test for the `wolf-ffi` FILE-ACTION bridge surface:
//! two native-facing Neovim actions on `WolfCoreHandle` that back the macOS
//! "Open Folder…" and "New" commands:
//!
//!   * `WolfCoreHandle::chdir(&self, path: String)` -> `InputEvent::Chdir` ->
//!     `:cd <path>` (GLOBAL working-directory change)
//!   * `WolfCoreHandle::new_buffer(&self)` -> `InputEvent::NewBuffer` ->
//!     `wolf_new_untitled()` (a fresh, MODIFIABLE, unsaved buffer in the current
//!     window, named `Untitled.md` / `Untitled 2.md` / … — the first name that
//!     collides with neither an existing buffer nor a file on disk in cwd — so
//!     `current_file()` ends with an `Untitled( N)?.md` name, NOT an empty
//!     `[No Name]`. In THIS test the earlier `chdir` re-homes the startup
//!     `Untitled.md` into the target dir (a listed buffer collision), so the
//!     `new_buffer()` collision walk skips index 1 and lands on `Untitled 2.md`.)
//!
//! (The `:close`/`close_pane` split-drop action lives in its own real-nvim test,
//! `close_pane.rs` — it is observed structurally via `windows()`, not via
//! `current_file()`.)
//!
//! This drives the RUST half against a REAL, hermetic Neovim — NO mocks, per the
//! project testing policy. It is the sibling of `commands.rs` (same
//! staging, reusing `tests/common/mod.rs`, and the
//! same "poll `read_frame()` until attached" pattern).
//!
//! ## What backs `new_buffer`
//!
//! The `wolf_core::InputEvent::NewBuffer` variant runs the `wolf_new_untitled()` Lua
//! helper (naming + `filetype=markdown`, no auto-write). The
//! `//crates/wolf-ffi:file_actions` `rust_test` target runs this file under Bazel.
//!
//! ## SINGLE #[test]
//!
//! Both file actions share ONE `#[test]` (like `commands.rs`): a
//! single real nvim is started, then `chdir` and `new_buffer` are exercised in
//! sequence against it. Neither action mutates the process-global `WOLF_STATE_DIR`,
//! so no env staging or lock is needed here.

mod common;

use std::path::Path;

use common::{canonicalize, poll_last, start_attached, wait_for_cwd};

/// Placeholder content for the temp file opened before `new_buffer`.
const FILE_CONTENT: &str = "# new me\nbody\n";

/// True when `name` is a valid anonymous-buffer BASENAME — bare `Untitled.md` or
/// `Untitled <n>.md` for a run of digits `n` — i.e. it matches the regex
/// `^Untitled( \d+)?\.md$`. Implemented WITHOUT a regex dependency (the wolf-ffi
/// test deps do not carry one).
fn is_untitled_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("Untitled") else {
        return false;
    };
    let Some(mid) = rest.strip_suffix(".md") else {
        return false;
    };
    // `mid` is either empty (bare `Untitled.md`) or ` <digits>` (`Untitled 2.md`).
    if mid.is_empty() {
        return true;
    }
    match mid.strip_prefix(' ') {
        Some(digits) => !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()),
        None => false,
    }
}

#[test]
fn file_actions_chdir_and_new_buffer() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // A fresh temp cwd (it is nvim's working dir + search root, so it must outlive the session),
    // kept alive until after `shutdown()`, then dropped explicitly at the end.
    let tmp_cwd = tempfile::tempdir().expect("failed to create temp cwd directory");

    // --- 1. Start and attach -----------------------------------------------
    let handle = start_attached(tmp_cwd.path());

    // --- 2. chdir(dir): cwd() follows, compared canonicalized (macOS `/var` -> `/private/var`).
    let target_dir = tempfile::tempdir().expect("failed to create temp chdir target dir");
    handle.chdir(target_dir.path().to_string_lossy().into_owned());
    wait_for_cwd(&handle, target_dir.path());

    // --- 3. open(file): current_file() reports a file under the original cwd, opened by
    // absolute path.
    let file_path = tmp_cwd.path().join("new_me.md");
    std::fs::write(&file_path, FILE_CONTENT).expect("failed to write the temp file to open");
    let canonical_file = file_path
        .canonicalize()
        .expect("failed to canonicalize the file to open");
    handle.open(file_path.to_string_lossy().into_owned());

    let current = poll_last(
        || handle.current_file(),
        |current| canonicalize(current) == canonical_file,
    );
    assert_eq!(
        canonicalize(&current),
        canonical_file,
        "current_file() should report the opened file \
         (reported={current:?}, target={canonical_file:?})"
    );

    // --- 4. new_buffer() names the fresh buffer `Untitled 2.md`: the chdir re-homed the startup
    // `Untitled.md` into the target dir, so the collision walk skips index 1.
    const UNTITLED_2: &str = "Untitled 2.md";
    handle.new_buffer();

    let after_new = poll_last(
        || handle.current_file(),
        |after_new| after_new.ends_with(UNTITLED_2),
    );
    let basename = Path::new(&after_new)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert!(
        is_untitled_name(&basename),
        "current_file() basename should match ^Untitled( \\d+)?\\.md$ after new_buffer() \
         (wolf_new_untitled names the fresh, unsaved buffer), got basename {basename:?} \
         from {after_new:?}"
    );
    assert!(
        after_new.ends_with(UNTITLED_2),
        "with the re-homed startup Untitled.md occupying index 1, the new_buffer() \
         collision walk must yield {UNTITLED_2:?}, got {after_new:?}"
    );

    // --- 5. Shutdown: clean teardown ----------------------------------------
    handle.shutdown();
    drop(target_dir);
    drop(tmp_cwd);
}
