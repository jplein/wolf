//! Times content searches of a large git repository to their first match and to `complete`. A
//! person's timed run, like `file_list_probe`; no gate runs it:
//!
//! ```text
//! cargo run --release -q -p wolf-core --example content_search_probe -- <dir> <word>...   # Linux
//! bazel run -c opt //crates/wolf-core:content_search_probe -- <dir> <word>...              # macOS
//! ```
//!
//! When `<dir>` is missing it is made a repository first, with `file_list_probe`'s layout
//! ([`generate`]): each `packages/**/f*.ts` holds eight lines, two of them with `return`, and
//! every thousandth also holds `zebrafish`. Then a core starts with `<dir>` as its cwd, and each
//! word is searched three times in turn, as a literal, case-insensitively, over all files.
//!
//! Each run prints one line: the matches, `truncated`, the error, and the milliseconds from
//! `start_search` to the first read that holds a match and to the first that shows `complete`.
//!
//! `WOLF_STATE_DIR` is pointed at a temp directory unless it is set, and `WOLF_NVIM_BIN` and
//! `WOLF_RG_BIN` are made absolute. `git` runs with the developer's configuration shut out.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use wolf_core::{CoreConfig, SearchOptions, WakeFn, WolfCore};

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

/// The runs of each word.
const RUNS: usize = 3;

/// How long one search may take to reach `complete`.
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

/// The body of `packages/**/f*.ts` number `n`.
fn ts_body(n: usize) -> String {
    let mut body = format!(
        "import {{ thing }} from \"./dep\";\nexport function f{n}(x: number): number {{\n  const y = x * 2;\n  if (y > 10) {{\n    return y - 1;\n  }}\n  return y + {n};\n}}\n"
    );
    if n % 1000 == 7 {
        body.push_str("// zebrafish marker\n");
    }
    body
}

/// Makes `dir` a repository: the dotted directories, `.gitignore` and `packages/` committed, then
/// untracked `scratch/` and ignored `build/out/` and `logs/` written.
fn generate(dir: &Path) {
    std::fs::create_dir_all(dir).expect("failed to create the repository directory");
    for dotted in DOTTED {
        for n in 0..PER_DOTTED {
            put(
                &dir.join(dotted).join(format!("f{n}.yml")),
                "key: value\nreturn: x\n",
            );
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
                    let n = ((p * 10 + m) * 10 + d) * 10 + f;
                    std::fs::write(leaf.join(format!("f{f}.ts")), ts_body(n))
                        .expect("failed to write a file");
                }
            }
        }
    }
    git_in(dir, &["init", "-q", "-b", "main"]);
    git_in(dir, &["add", "-A"]);
    git_in(dir, &["commit", "-q", "-m", "probe"]);
    for n in 0..UNTRACKED {
        put(
            &dir.join(format!("scratch/u{n}.md")),
            &format!("return untracked {n}\n"),
        );
    }
    for n in 0..IGNORED_BUILD {
        put(&dir.join(format!("build/out/o{n}.o")), "return ignored\n");
    }
    for n in 0..IGNORED_LOGS {
        put(&dir.join(format!("logs/l{n}.log")), "return ignored\n");
    }
}

/// Searches `word` once on `core` and prints its line, waiting on `rx` for each wake.
fn run_once(core: &WolfCore, rx: &mpsc::Receiver<()>, wake: &WakeFn, word: &str, run: usize) {
    while rx.try_recv().is_ok() {}
    let opts = SearchOptions {
        query: word.to_string(),
        use_regex: false,
        case_sensitive: false,
        all_files: true,
    };
    let started = Instant::now();
    let search = core.start_search(opts, wake.clone());
    let deadline = started + SEARCH_TIMEOUT;
    let mut first: Option<Duration> = None;
    let complete = loop {
        {
            let guard = search.read();
            if first.is_none() && !guard.matches.is_empty() {
                first = Some(started.elapsed());
            }
            if guard.complete {
                break started.elapsed();
            }
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(
            rx.recv_timeout(left).is_ok(),
            "the search did not complete within {SEARCH_TIMEOUT:?}"
        );
    };
    let guard = search.read();
    let first_ms = first.map_or_else(|| "-".to_string(), |t| t.as_millis().to_string());
    println!(
        "word={word} run={run} matches={} truncated={} error={} first_ms={first_ms} complete_ms={}",
        guard.matches.len(),
        guard.truncated,
        guard.error.as_deref().unwrap_or("-"),
        complete.as_millis()
    );
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let Some(dir) = args.next().map(PathBuf::from) else {
        eprintln!("usage: content_search_probe <dir> <word>...");
        std::process::exit(2);
    };
    let words: Vec<String> = args.map(|w| w.to_string_lossy().into_owned()).collect();
    if words.is_empty() {
        eprintln!("usage: content_search_probe <dir> <word>...");
        std::process::exit(2);
    }
    for var in ["WOLF_NVIM_BIN", "WOLF_RG_BIN"] {
        if std::env::var(var).map_or(true, |v| v.trim().is_empty()) {
            eprintln!("{var} is not set. Enter the flake devShell first.");
            std::process::exit(1);
        }
        // Bazel's paths are runfiles-relative: make them absolute, as grid_dump does.
        if let Some(bin) = env_path(var) {
            std::env::set_var(var, bin);
        }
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
            "generated the repository in {:.1}s",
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
        cwd: dir,
        terminfo_dir: None,
    };
    let core = WolfCore::start(config, wake.clone()).expect("WolfCore::start failed");

    for word in &words {
        for run in 1..=RUNS {
            run_once(&core, &rx, &wake, word, run);
        }
    }
    core.shutdown().expect("shutdown should be Ok");
}
