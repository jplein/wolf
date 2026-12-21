//! A test that the key every unit tag carries, `markdown::unit_key`, is drawn anew in each process
//! (specs/markdown-stylesheet.md#the-key), so a document's author cannot know it.
//!
//! A second process cannot be had in this one, so the test re-executes this binary twice on the
//! `#[ignore]`d payload [`key_payload`], as `state_processes.rs` does, and each child writes its
//! key to the file [`KEY_OUT_ENV`] names. A payload run with it unset, as by a run of ignored
//! tests, returns at once.
//!
//! Pure: no Neovim.
//!
//! | ID | Test |
//! | --- | --- |
//! | K1 | [`each_process_draws_its_own_key`] |

use std::path::Path;
use std::process::{Command, Stdio};

use wolf_core::markdown::unit_key;

/// The variable naming the file a payload writes its process's key to.
const KEY_OUT_ENV: &str = "MARKDOWN_KEY_OUT";

/// What libtest prints for a run of one test that passed.
const ONE_PASSED: &str = "test result: ok. 1 passed;";

/// Writes this process's [`unit_key`] to the file [`KEY_OUT_ENV`] names.
#[test]
#[ignore = "re-executed by each_process_draws_its_own_key in a child process"]
fn key_payload() {
    let Some(out) = std::env::var_os(KEY_OUT_ENV) else {
        return;
    };
    std::fs::write(&out, unit_key()).unwrap_or_else(|e| {
        panic!(
            "failed to write the key to {}: {e}",
            Path::new(&out).display()
        )
    });
}

/// Runs this binary again on [`key_payload`], which writes its key to `out`, and returns the key.
fn child_key(out: &Path) -> String {
    let exe = std::env::current_exe().expect("failed to resolve this test binary's path");
    let output = Command::new(exe)
        .args(["key_payload", "--exact", "--ignored", "--test-threads=1"])
        .env(KEY_OUT_ENV, out)
        .stdin(Stdio::null())
        .output()
        .expect("failed to re-execute the test binary for key_payload");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains(ONE_PASSED),
        "the child running key_payload must exit 0 having run that one test; it exited {} and \
         printed:\n{stdout}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read_to_string(out)
        .unwrap_or_else(|e| panic!("the child wrote no key to {}: {e}", out.display()))
}

/// K1. Two runs of this binary draw two keys, each 16 lowercase hexadecimal digits.
#[test]
fn each_process_draws_its_own_key() {
    let dir = tempfile::tempdir().expect("failed to create a temp dir for the keys");
    let keys: Vec<String> = ["first", "second"]
        .iter()
        .map(|name| child_key(&dir.path().join(name)))
        .collect();
    let well_formed = |key: &str| {
        key.len() == 16
            && key
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    assert!(
        keys.iter().all(|key| well_formed(key)),
        "each process's unit_key() must be 16 lowercase hexadecimal digits; the two children \
         wrote {keys:?}"
    );
    assert_ne!(
        keys[0], keys[1],
        "two processes must draw two keys, so that no key a document's author saw in one is the \
         key another tags its units with; both children wrote the left"
    );
}
