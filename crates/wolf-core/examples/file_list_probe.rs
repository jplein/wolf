//! Times a file search of a large git repository to its complete list, and reports the process's
//! peak memory. A person's timed run, like `remote_probe`; no gate runs it:
//!
//! ```text
//! cargo run --release -q -p wolf-core --example file_list_probe -- <dir>       # Linux
//! bazel run -c opt //crates/wolf-core:file_list_probe -- <dir>                  # macOS
//! ```
//!
//! When `<dir>` is missing it is made a repository first, with [`generate`]'s layout: the
//! [`DOTTED`] directories at the top, whose names begin with a period, a nested `packages/` tree,
//! untracked and ignored files, `LISTABLE` listable files in all. Then a core starts with `<dir>`
//! as its cwd and one file search runs to `complete`. The probe prints one line: the entries
//! listed, `truncated`, the milliseconds from `start_file_search` to the first read that shows
//! `complete`, and the peak RSS in MiB before the search and after it.
//!
//! `WOLF_STATE_DIR` is pointed at a temp directory unless it is set, and the Neovim paths are
//! found as `local_hop`'s are. `git` runs with the developer's configuration shut out.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use wolf_core::{CoreConfig, WakeFn, WolfCore};

/// The directories at the top of the generated repository whose names begin with a period.
const DOTTED: [&str; 10] = [
    ".buildkite/pipeline",
    ".circleci",
    ".config/mise",
    ".github/workflows",
    ".devcontainer",
    ".husky",
    ".vscode",
    ".cargo",
    ".changeset",
    ".storybook",
];

/// The files each [`DOTTED`] directory holds, as `f0.yml` and on.
const PER_DOTTED: usize = 20;

/// The `packages/p<n>` directories, each holding `src/m*/d*/f*.ts`, ten of each level.
const PACKAGES: usize = 250;

/// The untracked `scratch/u<n>.md` files.
const UNTRACKED: usize = 1_000;

/// The ignored `build/out/o<n>.o` files.
const IGNORED_BUILD: usize = 2_000;

/// The ignored `logs/l<n>.log` files.
const IGNORED_LOGS: usize = 1_000;

/// The files the git rule lists in the generated repository.
const LISTABLE: usize = DOTTED.len() * PER_DOTTED + 4 + PACKAGES * 1_000 + UNTRACKED;

/// How long the search may take to reach `complete`.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(600);

/// Prefers `WOLF_TEST_INIT_LUA`, set by the Bazel target, as `local_hop` does.
fn init_lua_path() -> PathBuf {
    if let Some(p) = env_path("WOLF_TEST_INIT_LUA") {
        return p;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("runtime")
        .join("nvim")
        .join("init.lua")
}

/// Reads a non-empty path from `var`, made absolute against the current directory.
fn env_path(var: &str) -> Option<PathBuf> {
    let raw = std::env::var_os(var).filter(|v| !v.is_empty())?;
    let path = PathBuf::from(raw);
    Some(std::fs::canonicalize(&path).unwrap_or(path))
}

/// Runs `git` with `args` in `dir`, with the developer's configuration shut out, and exits on a
/// failure.
fn git_in(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Wolf Probe")
        .env("GIT_AUTHOR_EMAIL", "wolf-probe@example.invalid")
        .env("GIT_COMMITTER_NAME", "Wolf Probe")
        .env("GIT_COMMITTER_EMAIL", "wolf-probe@example.invalid")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .status()
        .unwrap_or_else(|e| panic!("could not run git {args:?}: {e}"));
    assert!(status.success(), "git {args:?} exited with {status}");
}

/// Writes `text` to `path`, creating its parent directories.
fn put(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("failed to create a directory");
    }
    std::fs::write(path, text).expect("failed to write a file");
}

/// Makes `dir` a repository: the dotted directories, `.gitignore` and `packages/` committed, then
/// untracked `scratch/` and ignored `build/out/` and `logs/` written.
fn generate(dir: &Path) {
    std::fs::create_dir_all(dir).expect("failed to create the repository directory");
    for dotted in DOTTED {
        for n in 0..PER_DOTTED {
            put(&dir.join(dotted).join(format!("f{n}.yml")), "x\n");
        }
    }
    put(&dir.join(".buildkite/pipeline/README.md"), "x\n");
    put(&dir.join(".circleci/config.yml"), "x\n");
    put(&dir.join(".config/mise/.gitignore"), "*.tmp\n");
    put(&dir.join(".gitignore"), "*.log\n/build/\n");
    for p in 0..PACKAGES {
        for m in 0..10 {
            for d in 0..10 {
                let leaf = dir.join(format!("packages/p{p}/src/m{m}/d{d}"));
                std::fs::create_dir_all(&leaf).expect("failed to create a directory");
                for f in 0..10 {
                    std::fs::write(leaf.join(format!("f{f}.ts")), "x\n")
                        .expect("failed to write a file");
                }
            }
        }
    }
    git_in(dir, &["init", "-q", "-b", "main"]);
    git_in(dir, &["add", "-A"]);
    git_in(dir, &["commit", "-q", "-m", "probe"]);
    for n in 0..UNTRACKED {
        put(&dir.join(format!("scratch/u{n}.md")), "x\n");
    }
    for n in 0..IGNORED_BUILD {
        put(&dir.join(format!("build/out/o{n}.o")), "x\n");
    }
    for n in 0..IGNORED_LOGS {
        put(&dir.join(format!("logs/l{n}.log")), "x\n");
    }
}

/// The process's peak resident set in MiB. `ru_maxrss` is in bytes on macOS and KiB elsewhere.
fn peak_rss_mib() -> f64 {
    // SAFETY: `getrusage` writes only the `rusage` it is handed, which outlives the call.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    };
    let unit = if cfg!(target_os = "macos") {
        1.0
    } else {
        1024.0
    };
    usage.ru_maxrss as f64 * unit / (1024.0 * 1024.0)
}

fn main() {
    let Some(dir) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: file_list_probe <dir>");
        std::process::exit(2);
    };
    if std::env::var("WOLF_NVIM_BIN").map_or(true, |v| v.trim().is_empty()) {
        eprintln!("WOLF_NVIM_BIN is not set. Enter the flake devShell first.");
        std::process::exit(1);
    }
    // Bazel's WOLF_NVIM_BIN is runfiles-relative: make it absolute, as grid_dump does.
    if let Some(bin) = env_path("WOLF_NVIM_BIN") {
        std::env::set_var("WOLF_NVIM_BIN", bin);
    }
    let _state = std::env::var_os("WOLF_STATE_DIR").is_none().then(|| {
        let state = tempfile::tempdir().expect("failed to create the state dir");
        std::env::set_var("WOLF_STATE_DIR", state.path());
        state
    });
    if !dir.exists() {
        let made = Instant::now();
        generate(&dir);
        eprintln!(
            "generated {LISTABLE} listable files in {:.1}s",
            made.elapsed().as_secs_f64()
        );
    }
    let dir = std::fs::canonicalize(&dir).expect("failed to canonicalize the directory");

    let (tx, rx) = mpsc::channel();
    let wake: WakeFn = Arc::new(move || {
        let _ = tx.send(());
    });
    let config = CoreConfig {
        init_lua: init_lua_path(),
        cols: 80,
        rows: 24,
        cwd: dir.clone(),
        terminfo_dir: None,
    };
    let core = WolfCore::start(config, wake.clone()).expect("WolfCore::start failed");

    let rss_before = peak_rss_mib();
    let started = Instant::now();
    let search = core.start_file_search(wake);
    let deadline = started + SEARCH_TIMEOUT;
    loop {
        if search.read().complete {
            break;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(
            rx.recv_timeout(left).is_ok(),
            "the search did not complete within {SEARCH_TIMEOUT:?}"
        );
    }
    let elapsed = started.elapsed();
    let rss_after = peak_rss_mib();
    let (entries, truncated) = {
        let guard = search.read();
        (guard.entries.len(), guard.truncated)
    };
    println!(
        "entries={entries} truncated={truncated} complete_ms={} peak_rss_mib_before={rss_before:.1} peak_rss_mib_after={rss_after:.1}",
        elapsed.as_millis()
    );
    drop(search);
    core.shutdown().expect("shutdown should be Ok");
}
