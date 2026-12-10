//! Tests of the installed `wolf` package, `nix build .#wolf`'s `$out`, for a machine with no
//! desktop: its closure holds no GTK, and its `bin/wolf` serves a session with no Wolf variable
//! set, finding its runtime beside itself (`specs/sessions.md#finding-the-runtime`).
//!
//! Every test is `#[ignore]`d for the reason `packaged_layout.rs` gives: it reads a built store
//! path, handed over in `WOLF_PACKAGE_WOLF_OUT`, which no ordinary `cargo test` has. The commands
//! that run them build the package and export the variable first:
//!
//! ```sh
//! ./tools/wolf-package-smoke.sh
//! ```
//!
//! and, on Linux, `./gates.sh`, whose `package-wolf` step does so before its `package-wolf-tests`
//! step runs them. So [`packaged_out`] panics on an unset, empty or package-less value rather
//! than skipping.
//!
//! No Bazel wiring: `crates/wolf-gnome` has no `BUILD.bazel`
//! ([why](../../../notes/crates-wolf-gnome-decisions.md#platform-and-build)).
//!
//! ## Premises about the components
//!
//! - `nix-store --query --requisites` lists every store path a path's closure holds, the path
//!   itself included; P1 asserts the second before it relies on the first.
//! - A store path's name carries its package's name between hyphens, as `-gtk4-` in
//!   `<hash>-gtk4-<version>`.

use std::io::{BufRead as _, BufReader};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use wolf_core::session::{end_session, identify, registry};
use wolf_core::SessionId;
use wolf_test_support::{fresh_cwd, unique_temp_dir};

/// The variable carrying the `wolf` package's store path.
const OUT_ENV: &str = "WOLF_PACKAGE_WOLF_OUT";

/// The command that builds the package.
const BUILD_COMMAND: &str = "nix build .#wolf";

/// The command that sets [`OUT_ENV`] and runs every test in this file.
const SMOKE_COMMAND: &str = "./tools/wolf-package-smoke.sh";

/// The command whose Linux `package-wolf` step sets [`OUT_ENV`] before its later steps run these.
const GATE_COMMAND: &str = "./gates.sh";

/// The installed command, relative to the store root.
const WOLF_RELATIVE: &str = "bin/wolf";

/// The parts of a store path's name that mark a desktop package in a closure.
const DESKTOP_NAMES: [&str; 4] = ["-gtk4-", "-libadwaita-", "-webkitgtk-", "-wolf-gnome-"];

/// How long the packaged server may take to print its ID line: past a Neovim start.
const START_WAIT: Duration = Duration::from_secs(30);

/// How long it may take to exit after a forced end.
const END_WAIT: Duration = Duration::from_secs(10);

/// The packaged server's state dir, relative to the base [`enter_base_once`] enters.
const STATE: &str = "s";

/// The store path under test, checked to be a `wolf` package before anything reads it. Panics,
/// naming the command that provides it, when it is unset, empty, unreadable or holds no
/// [`WOLF_RELATIVE`].
fn packaged_out(test: &str) -> PathBuf {
    let raw = match std::env::var(OUT_ENV) {
        Ok(v) if !v.trim().is_empty() => v,
        Ok(_) => panic!(
            "{test}: {OUT_ENV} is set but empty. It must be the store path `{BUILD_COMMAND}` \
             produced, which `{SMOKE_COMMAND}` and the `package-wolf` step of `{GATE_COMMAND}` \
             export."
        ),
        Err(e) => panic!(
            "{test}: {OUT_ENV} is not set ({e}). Every test in this file is `#[ignore]`d and \
             reads the installed package, so it is run by `{SMOKE_COMMAND}`, or by \
             `{GATE_COMMAND}` on Linux, each of which runs `{BUILD_COMMAND}` first and exports \
             the store path."
        ),
    };
    let out = PathBuf::from(raw);
    let wolf = out.join(WOLF_RELATIVE);
    assert!(
        wolf.is_file(),
        "{test}: {} holds no `{WOLF_RELATIVE}`, so {OUT_ENV} names no wolf package; re-run \
         `{SMOKE_COMMAND}`.",
        out.display()
    );
    out
}

/// Makes a canonical temp dir and enters it, once, so the server's state dir is relative and its
/// socket path short, as wolf-core's session tests do.
fn enter_base_once() {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let base = std::fs::canonicalize(unique_temp_dir("wolf-pkg"))
            .expect("failed to canonicalize the base dir");
        std::env::set_current_dir(&base).expect("failed to enter the base dir");
        base
    });
}

/// A server child, killed and reaped on drop when it is still running.
struct ServerGuard(Child);

impl Drop for ServerGuard {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// P1. The `wolf` package's closure holds no GTK, libadwaita, WebKitGTK or `wolf-gnome`.
///
/// ## Falsifiers
///
/// Link `${pkgs.gtk4}` into `$out/share/wolf` in `wolfPackage`'s `postInstall` (P1): the
/// assertion on the desktop paths fires.
#[test]
#[ignore = "reads the installed Nix output; run through ./tools/wolf-package-smoke.sh"]
fn the_wolf_package_holds_no_gtk() {
    const TEST: &str = "the_wolf_package_holds_no_gtk";
    let out = packaged_out(TEST);
    let query = Command::new("nix-store")
        .args(["--query", "--requisites"])
        .arg(&out)
        .output()
        .unwrap_or_else(|e| panic!("{TEST}: failed to run nix-store: {e}"));
    let listing = String::from_utf8_lossy(&query.stdout);
    let paths: Vec<&str> = listing.lines().collect();
    assert!(
        query.status.success() && paths.iter().any(|p| Path::new(p) == out.as_path()),
        "{TEST}: premise: `nix-store --query --requisites {}` lists the package itself; it exited \
         {:?} listing {} paths, with stderr:\n{}",
        out.display(),
        query.status,
        paths.len(),
        String::from_utf8_lossy(&query.stderr)
    );
    let desktop: Vec<&str> = paths
        .iter()
        .copied()
        .filter(|p| DESKTOP_NAMES.iter().any(|name| p.contains(name)))
        .collect();
    assert!(
        desktop.is_empty(),
        "{TEST}: the wolf package's closure of {} paths must hold none named {DESKTOP_NAMES:?}; \
         it holds {desktop:?}",
        paths.len()
    );
}

/// P2. The packaged `bin/wolf` serves a session with no Wolf variable but `WOLF_STATE_DIR`, so it
/// finds Neovim and `init.lua` beside itself.
///
/// ## Falsifiers
///
/// Delete the `libexec/wolf/nvim` link line from `wolfRuntimeInstall` (P2): the server prints no
/// ID line.
#[test]
#[ignore = "reads the installed Nix output; run through ./tools/wolf-package-smoke.sh"]
fn the_wolf_package_serves_a_session_with_no_runtime_variables() {
    const TEST: &str = "the_wolf_package_serves_a_session_with_no_runtime_variables";
    let out = packaged_out(TEST);
    enter_base_once();
    let dir = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    let home = fresh_cwd();
    let stderr_path = unique_temp_dir("wolf-pkg-stderr").join("stderr");
    let stderr_file =
        std::fs::File::create(&stderr_path).expect("failed to create the stderr file");
    let stderr = || std::fs::read_to_string(&stderr_path).unwrap_or_default();

    let spawned = Command::new(out.join(WOLF_RELATIVE))
        .args(["internal-server", "--foreground", "--dir"])
        .arg(&dir)
        .env_clear()
        .env("WOLF_STATE_DIR", STATE)
        .env("HOME", &home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(stderr_file)
        .spawn()
        .unwrap_or_else(|e| panic!("{TEST}: failed to spawn the packaged wolf: {e}"));
    let mut server = ServerGuard(spawned);
    let stdout = server
        .0
        .stdout
        .take()
        .expect("the server's stdout is piped");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
        let _ = tx.send(line);
        let _ = std::io::copy(&mut reader, &mut std::io::sink());
    });
    let line = rx.recv_timeout(START_WAIT).unwrap_or_default();
    let Some(session) = SessionId::parse(line.trim()) else {
        let status = server.0.try_wait();
        panic!(
            "{TEST}: the packaged server with no runtime variable must print its session ID; it \
             printed {line:?}, and its exit status is {status:?} (Ok(None) is still running), \
             with stderr:\n{}",
            stderr()
        );
    };

    let state = Path::new(STATE);
    let connect = || -> UnixStream {
        registry::connect(state, session)
            .unwrap_or_else(|e| panic!("{TEST}: registry::connect failed: {e:?}"))
    };
    let reply = identify(connect());
    assert!(
        matches!(&reply, Ok(hello) if hello.session == session),
        "{TEST}: the packaged server must answer a hello with session {session}; it gave {:?}",
        reply.as_ref().map(|hello| hello.session)
    );
    let ended = end_session(connect(), true);
    assert!(
        matches!(&ended, Ok(reply) if reply.ended),
        "{TEST}: a forced end must end the packaged server's session; it gave {ended:?}"
    );

    let deadline = Instant::now() + END_WAIT;
    let status = loop {
        if let Some(status) = server.0.try_wait().expect("try_wait on the server failed") {
            break Some(status);
        }
        if Instant::now() >= deadline {
            break None;
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    assert!(
        status.is_some_and(|s| s.success()),
        "{TEST}: the packaged server must exit 0 within {END_WAIT:?} of its end; its status is \
         {status:?} (None is still running), with stderr:\n{}",
        stderr()
    );
}
