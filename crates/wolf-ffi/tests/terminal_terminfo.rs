//! Integration test that `wolf_ffi_start` takes Wolf's terminfo directory from
//! `WOLF_TERMINFO_DIR`, which the macOS bundle defaults through `Project.swift`, so a session's
//! shell gets `TERM=xterm-ghostty` and `TERMINFO` naming that directory.
//!
//! A real, hermetic Neovim starts through `wolf_ffi_start` and a real `/bin/sh` runs in a pty;
//! the shell itself reports what it sees. Core's choice between the entry and the fallback is
//! proved by `crates/wolf-core/tests/terminal_terminfo.rs`; this test proves the bridge passes
//! the variable on.
//!
//! The test sets `WOLF_TERMINFO_DIR`, `TERM` and `TERMINFO` in its own process, so it is the
//! only test in its binary: a `setenv` would race a `getenv` on a neighbour's thread.
//!
//! The directory is the compiled entry the build stages in `WOLF_TEST_TERMINFO_DIR`: Bazel
//! `data` on macOS, the devShell's export of `${wolfGhosttyVt}/share/terminfo` on Linux. The
//! test panics when it does not resolve, since both environments always stage it.

mod common;

use common::{start_attached, wait_for_terminal_text};
use wolf_test_support::resolve_test_runfile;

/// `terminal_target::WINDOW`: show the session in the given window.
const TARGET_WINDOW: u8 = 0;

/// The variable the front-ends read Wolf's terminfo directory from.
const TERMINFO_DIR_ENV: &str = "WOLF_TERMINFO_DIR";

/// The variable that names the compiled terminfo directory the build staged for the tests.
const TEST_TERMINFO_ENV: &str = "WOLF_TEST_TERMINFO_DIR";

/// A `TERMINFO` that names no database: a shell showing it inherited the test's value.
const DECOY_TERMINFO: &str = "/nonexistent/wolf-decoy-terminfo";

/// The marker the shell prints last, once every field before it is on the row.
const DONE: &str = "|done";

/// `wolf_ffi_start` reads `WOLF_TERMINFO_DIR`, and a session it opens gives its shell
/// `TERM=xterm-ghostty` and that `TERMINFO`, over the inherited decoys.
#[test]
fn wolf_ffi_start_takes_the_terminfo_dir_from_its_variable() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let raw = std::env::var(TEST_TERMINFO_ENV).unwrap_or_default();
    let dir = resolve_test_runfile(TEST_TERMINFO_ENV).unwrap_or_else(|| {
        panic!(
            "{TEST_TERMINFO_ENV} is {raw:?}, which resolves to no directory. Bazel stages \
             //bazel/ghostty-vt:ghostty_terminfo through `data` and `env`, and the Linux devShell \
             exports ${{wolfGhosttyVt}}/share/terminfo; unset means the wiring or the export was \
             lost."
        )
    });
    let dir = std::fs::canonicalize(&dir)
        .unwrap_or_else(|e| panic!("failed to canonicalize {}: {e}", dir.display()));
    std::env::set_var(TERMINFO_DIR_ENV, &dir);
    std::env::set_var("TERM", "dumb");
    std::env::set_var("TERMINFO", DECOY_TERMINFO);

    let handle = start_attached(&common::fresh_cwd());

    let script = format!(
        "printf 'term=%s|' \"$TERM\"; \
         if [ \"$TERMINFO\" = '{}' ]; then printf 'terminfo-match{DONE}\\n'; \
         else printf 'terminfo-mismatch{DONE}\\n'; printf 'TERMINFO=%s\\n' \"$TERMINFO\"; fi; \
         exec sleep 1000",
        dir.display()
    );
    let id = handle.open_terminal(0, TARGET_WINDOW, script);
    assert_ne!(
        id, 0,
        "open_terminal returned 0: the pty or the shell could not be started"
    );

    let text = wait_for_terminal_text(&handle, id, DONE);
    assert!(
        text.contains("term=xterm-ghostty|"),
        "the shell must see TERM=xterm-ghostty once {TERMINFO_DIR_ENV} names a directory holding \
         the entry: term=xterm-256color means wolf_ffi_start did not read {TERMINFO_DIR_ENV} into \
         CoreConfig.terminfo_dir, term=dumb means TERM was inherited rather than set. The frame \
         reads:\n{text}"
    );
    assert!(
        text.contains("|terminfo-match|done"),
        "the shell must see TERMINFO={}; terminfo-mismatch means it was not set, so the inherited \
         decoy {DECOY_TERMINFO} or nothing shows on the TERMINFO= row. The frame reads:\n{text}",
        dir.display()
    );

    handle.shutdown();
}
