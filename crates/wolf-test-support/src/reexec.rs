//! The re-exec harness of the state-isolation guards: a scratch `HOME` holding a planted
//! `init_user.lua`, and the re-execution of the test binary under it.
//!
//! A guard's visible test plants a home with [`plant_home`], re-executes its own binary with
//! [`run_child`] to run one `#[ignore]`d payload in a fresh process, and checks the child with
//! [`assert_child_passed`]. The payload opens with [`planted_home_or_return`], so it checks
//! nothing when it is not such a child.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Names the scratch `HOME` a payload runs under. Its presence is what marks a process as a
/// child of a guard's visible test, set by [`run_child`].
pub const PLANT_ENV: &str = "WOLF_TEST_PLANTED_HOME";

/// The planted `init_user.lua`. `ignorecase` is off in nvim's defaults and in the captive
/// `init.lua`, so reading it back on is proof the plant was sourced.
pub const PLANT_BODY: &str = "vim.o.ignorecase = true\n";

/// Wolf's default state dir relative to `$HOME`, as `wolf_core::state_dir` resolves it with no
/// override: `dirs::data_dir()/Wolf` on macOS.
#[cfg(target_os = "macos")]
pub const PLATFORM_STATE_REL: &str = "Library/Application Support/Wolf";

/// Wolf's default state dir relative to `$HOME`, as `wolf_core::state_dir` resolves it with no
/// override: `dirs::state_dir()/wolf`, i.e. `$HOME/.local/state/wolf` once `XDG_STATE_HOME` is
/// removed.
#[cfg(not(target_os = "macos"))]
pub const PLATFORM_STATE_REL: &str = ".local/state/wolf";

/// A scratch directory removed, with everything under it, when dropped.
///
/// It stands in for `tempfile::TempDir` because this crate depends on `std` and wolf-core alone.
pub struct ScratchDir(PathBuf);

impl ScratchDir {
    /// The directory's path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Creates a scratch home holding `<home>/<PLATFORM_STATE_REL>/runtime_user/init_user.lua` with
/// [`PLANT_BODY`]. Returns the home (deleted on drop) and the planted state root. Never touches
/// the real `HOME`.
#[must_use]
pub fn plant_home() -> (ScratchDir, PathBuf) {
    let home = ScratchDir(crate::unique_temp_dir("wolf-test-home"));
    let root = home.path().join(PLATFORM_STATE_REL);
    let runtime_user = root.join("runtime_user");
    std::fs::create_dir_all(&runtime_user).expect("failed to create the planted runtime_user/");
    std::fs::write(runtime_user.join("init_user.lua"), PLANT_BODY)
        .expect("failed to write the planted init_user.lua");
    (home, root)
}

/// Re-executes this test binary to run exactly the ignored payload `name`, under `home` and with
/// every variable that could redirect Wolf's state dir removed. `extra_env`, when given, is set
/// after the removals, so it may set one of them again.
pub fn run_child(name: &str, home: &Path, extra_env: Option<(&str, &Path)>) -> Output {
    let exe = std::env::current_exe().expect("failed to resolve this test binary's path");
    let mut cmd = Command::new(exe);
    cmd.args([
        name,
        "--exact",
        "--ignored",
        "--nocapture",
        "--test-threads=1",
    ])
    .env("HOME", home)
    .env(PLANT_ENV, home)
    .env_remove("WOLF_STATE_DIR")
    .env_remove("XDG_STATE_HOME")
    .env_remove("XDG_DATA_HOME");
    if let Some((key, value)) = extra_env {
        cmd.env(key, value);
    }
    cmd.output()
        .unwrap_or_else(|e| panic!("failed to re-execute the test binary for {name}: {e}"))
}

/// Panics, with the child's full output, unless it exited successfully having run and passed
/// exactly one test, so a renamed payload, which libtest reports as "0 passed", cannot pass.
pub fn assert_child_passed(name: &str, out: &Output) {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let ran_one = stdout.contains("test result: ok. 1 passed;");
    assert!(
        out.status.success() && ran_one,
        "child payload `{name}` did not pass (status {status}, exactly one test passed: \
         {ran_one}). A failed status is the payload's own assertion, quoted below; a success \
         that ran no test means `{name}` no longer names an ignored test in this file, so \
         nothing was checked.\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
        status = out.status,
    );
}

/// Lists every path under `root`, relative to it, recursively and sorted.
#[must_use]
pub fn list_tree(root: &Path) -> BTreeSet<String> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeSet<String>) {
        let entries = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("failed to list {}: {e}", dir.display()));
        for entry in entries {
            let path = entry.expect("failed to read a directory entry").path();
            let rel = path.strip_prefix(root).expect("entry outside its root");
            out.insert(rel.to_string_lossy().into_owned());
            if path.is_dir() {
                walk(root, &path, out);
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(root, root, &mut out);
    out
}

/// The scratch home a payload must check, read from [`PLANT_ENV`], or `None` when this process
/// is not a child of the guard's visible test. The payload then returns without checking
/// anything, so `cargo test -- --include-ignored` never runs one against the real `HOME`.
#[must_use]
pub fn planted_home_or_return(name: &str) -> Option<PathBuf> {
    let Some(home) = std::env::var_os(PLANT_ENV) else {
        eprintln!(
            "{name}: {PLANT_ENV} is unset, so this is not a child of \
             a_planted_user_init_lua_never_reaches_a_test_core; nothing to check."
        );
        return None;
    };
    Some(PathBuf::from(home))
}
