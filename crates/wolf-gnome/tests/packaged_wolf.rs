//! Tests of the installed `wolf` package, `nix build .#wolf`'s `$out`, for a machine with no
//! desktop: its closure holds no GTK; its `bin/wolf` serves a session with no Wolf variable set,
//! finding its runtime beside itself (`specs/sessions.md#finding-the-runtime`); a client through
//! a stand-in for `ssh` lists, searches and is served an image of its remote session; its
//! `bin/wolf` keeps its symbol table and crate list (P4); and its closure holds no Rust
//! toolchain, vendored crate or dependency build (P5).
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
//!   itself included; [`closure_paths`] asserts the second before a test relies on the first.
//! - A store path's name carries its package's name between hyphens, as `-gtk4-` in
//!   `<hash>-gtk4-<version>`.
//! - The packaged `bin/wolf` is a 64-bit little-endian ELF file; [`elf_section_names`] asserts
//!   it before it reads a section.
//! - `sshd` runs a command with the account's shell and `-c` in the account's home, with a system
//!   `PATH`; PW3's stand-in runs it so under `env -i`, so no Wolf runtime variable reaches the
//!   packaged `wolf` (`notes/crates-wolf-core-tests-decisions.md#a-stand-in-for-ssh`).

use std::io::{BufRead as _, BufReader};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use wolf_core::preview::link::base_uri_for;
use wolf_core::session::remote::{Remote, SSH_BIN_ENV};
use wolf_core::session::{end_session, identify, registry};
use wolf_core::{
    ClientOptions, CoreApi as _, FileSearch, InputEvent, SearchOptions, SessionClient, SessionId,
    WakeFn,
};
use wolf_test_support::{
    fresh_cwd, hermetic_state_dir, ssh_stand_in, unique_temp_dir, wake_channel, write_executable,
    FLUSH_TIMEOUT,
};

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

/// Makes a canonical temp dir and enters it, once, and returns it, so the server's state dir is
/// relative and its socket path short, as wolf-core's session tests do.
fn enter_base_once() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let base = std::fs::canonicalize(unique_temp_dir("wolf-pkg"))
            .expect("failed to canonicalize the base dir");
        std::env::set_current_dir(&base).expect("failed to enter the base dir");
        base
    })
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

/// Every store path in `out`'s closure, as `nix-store --query --requisites` lists them.
///
/// Premise: the query succeeds and lists `out` itself, which this asserts before returning.
fn closure_paths(test: &str, out: &Path) -> Vec<String> {
    let query = Command::new("nix-store")
        .args(["--query", "--requisites"])
        .arg(out)
        .output()
        .unwrap_or_else(|e| panic!("{test}: failed to run nix-store: {e}"));
    let paths: Vec<String> = String::from_utf8_lossy(&query.stdout)
        .lines()
        .map(str::to_owned)
        .collect();
    assert!(
        query.status.success() && paths.iter().any(|p| Path::new(p) == out),
        "{test}: premise: `nix-store --query --requisites {}` lists the package itself; it exited \
         {:?} listing {} paths, with stderr:\n{}",
        out.display(),
        query.status,
        paths.len(),
        String::from_utf8_lossy(&query.stderr)
    );
    paths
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
    let paths = closure_paths(TEST, &out);
    let desktop: Vec<&str> = paths
        .iter()
        .map(String::as_str)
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

/// The machines' directory under the base, each machine's home a directory in it named for it.
const MACHINES: &str = "machines";

/// The machine PW3 reaches through the stand-in.
const MACHINE: &str = "pw3-headless";

/// The local state directory PW3's channel keeps its control socket under, under the base.
const LOCAL: &str = "local";

/// A machine's state directory, relative to its home, where the stand-in starts the command.
const REMOTE_STATE: &str = "s";

/// The project PW3 opens, under the machine's home.
const PROJECT: &str = "project";

/// The bytes of the image PW3's preview is served.
const IMG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nin the packaged session";

/// Enters the base, points this process's `WOLF_STATE_DIR` at a throwaway directory, writes a
/// stand-in for `ssh` and points `WOLF_SSH_BIN` at it, once, and returns the base.
///
/// The stand-in enters the machine's home and runs the command with `/bin/sh` under `env -i`,
/// with `HOME`, `/bin/sh` as `SHELL`, a system `PATH`, `TMPDIR` and [`REMOTE_STATE`] as
/// `WOLF_STATE_DIR`, and no other variable.
fn ssh_base() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let base = enter_base_once().to_path_buf();
        hermetic_state_dir();
        let machines = base.join(MACHINES);
        for dir in [&machines, &base.join(LOCAL)] {
            std::fs::create_dir(dir)
                .unwrap_or_else(|e| panic!("failed to create {}: {e}", dir.display()));
        }
        let before = format!("root='{}'\n", machines.display());
        let after = format!(
            r#"dir="$root/$machine"
cd "$dir" || exit 255
exec /usr/bin/env -i HOME="$dir" SHELL=/bin/sh PATH=/usr/bin:/bin TMPDIR="${{TMPDIR:-/tmp}}" \
  WOLF_STATE_DIR={REMOTE_STATE} /bin/sh -c "$*"
"#
        );
        let stand_in = base.join("ssh-stand-in");
        write_executable(&stand_in, ssh_stand_in(&before, &after).as_bytes());
        std::env::set_var(SSH_BIN_ENV, &stand_in);
        base
    })
}

/// Force-ends, on drop, the session under `state`, if a server still takes a connect for it.
struct EndsSession {
    state: PathBuf,
    session: SessionId,
}

impl Drop for EndsSession {
    fn drop(&mut self) {
        if let Ok(stream) = registry::connect(&self.state, self.session) {
            let _ = end_session(stream, true);
        }
    }
}

/// Re-runs `observe` every 25 ms until `done` accepts what it returned, and returns that value,
/// panicking with `desc` and the last value after [`FLUSH_TIMEOUT`].
fn poll<T: std::fmt::Debug>(desc: &str, observe: impl Fn() -> T, done: impl Fn(&T) -> bool) -> T {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let seen = observe();
        if done(&seen) {
            return seen;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {FLUSH_TIMEOUT:?} waiting for {desc}; last observed: {seen:?}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Whether `search` is complete, and the displays of its entries, sorted.
fn listing(search: &FileSearch) -> (bool, Vec<String>) {
    let state = search.read();
    let mut displays: Vec<String> = state.entries.iter().map(|e| e.display.clone()).collect();
    displays.sort();
    (state.complete, displays)
}

/// PW3. A client attached through a stand-in for `ssh` to a session the packaged `wolf` serves,
/// with no Wolf variable but `WOLF_STATE_DIR`, lists the project's files, finds a line by content
/// search with no error, and is served a preview's image.
///
/// ## Falsifiers
///
/// Delete the `libexec/wolf/rg` link line from `wolfRuntimeInstall` (PW3a): the content search
/// ends with the error `WOLF_RG_BIN unset`. Have the server start no file search (PW3b): the
/// listing assertion fails.
#[test]
#[ignore = "reads the installed Nix output; run through ./tools/wolf-package-smoke.sh"]
fn the_wolf_package_serves_a_remote_sessions_tree_search_and_images() {
    const TEST: &str = "the_wolf_package_serves_a_remote_sessions_tree_search_and_images";
    let out = packaged_out(TEST);
    let base = ssh_base();
    let home = base.join(MACHINES).join(MACHINE);
    let project = home.join(PROJECT);
    std::fs::create_dir_all(project.join("docs"))
        .unwrap_or_else(|e| panic!("{TEST}: failed to create {}: {e}", project.display()));
    for (name, bytes) in [
        ("docs/guide.md", &b"# guide\n\nneedle here\n"[..]),
        ("doc.md", &b"# doc\n\n![](img.png)\n"[..]),
        ("img.png", IMG_BYTES),
    ] {
        std::fs::write(project.join(name), bytes)
            .unwrap_or_else(|e| panic!("{TEST}: failed to write {name}: {e}"));
    }
    let wolf = out.join(WOLF_RELATIVE);
    let wolf = wolf
        .to_str()
        .unwrap_or_else(|| panic!("{TEST}: {} is not UTF-8", wolf.display()));

    let remote = Remote::connect(&base.join(LOCAL), MACHINE, Some(wolf))
        .unwrap_or_else(|e| panic!("{TEST}: Remote::connect to the packaged wolf failed: {e}"));
    let opened = remote
        .open_dir(PROJECT)
        .unwrap_or_else(|e| panic!("{TEST}: open_dir({PROJECT:?}) failed: {e} ({e:?})"));
    let _ends = EndsSession {
        state: Path::new(MACHINES).join(MACHINE).join(REMOTE_STATE),
        session: opened.session,
    };
    let stream = remote
        .attach(opened.session)
        .unwrap_or_else(|e| panic!("{TEST}: Remote::attach failed: {e} ({e:?})"));
    let (wake, waiter) = wake_channel();
    let client = SessionClient::connect(stream, wake, ClientOptions::default())
        .unwrap_or_else(|e| panic!("{TEST}: SessionClient::connect through the relay: {e:?}"));
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    let no_wake: WakeFn = std::sync::Arc::new(|| {});

    let files = client.start_file_search(no_wake.clone());
    let (_, displays) = poll(
        "the file search to complete, as (complete, sorted displays)",
        || listing(&files),
        |(complete, _)| *complete,
    );
    assert!(
        ["doc.md", "docs/guide.md"]
            .iter()
            .all(|name| displays.iter().any(|d| d == name)),
        "{TEST}: the packaged server's file search must list doc.md and docs/guide.md; it lists \
         {displays:?}"
    );

    let search = client.start_search(
        SearchOptions {
            query: "needle".to_owned(),
            use_regex: false,
            case_sensitive: true,
            all_files: true,
        },
        no_wake,
    );
    let found = poll(
        "the content search to complete, as (complete, error, matches as (file, line))",
        || {
            let state = search.read();
            let matches: Vec<(String, u64)> = state
                .matches
                .iter()
                .map(|found| (found.rel_path.clone(), found.line_number))
                .collect();
            (state.complete, state.error.clone(), matches)
        },
        |(complete, _, _)| *complete,
    );
    assert_eq!(
        (found.1, found.2),
        (None, vec![("docs/guide.md".to_owned(), 3)]),
        "{TEST}: the packaged server's content search must find needle at docs/guide.md line 3 \
         with no error, as (error, matches); an error naming WOLF_RG_BIN means the packaged \
         wolf found no rg beside itself"
    );

    let doc = project.join("doc.md");
    let baseline = client.read_snapshot().seq;
    client.send_input(InputEvent::Open { path: doc.clone() });
    waiter.wait_for_open(&client, &doc, baseline, true, FLUSH_TIMEOUT);
    let preview = client.open_preview();
    assert!(
        preview > 0,
        "{TEST}: premise: open_preview on doc.md answers its preview buffer; it answered \
         {preview}"
    );
    let win = poll(
        "a preview window whose source is doc.md, as its window",
        || {
            client
                .read_snapshot()
                .previews
                .iter()
                .find(|(_, info)| info.source_path == doc)
                .map(|(win, _)| *win)
        },
        Option::is_some,
    )
    .expect("poll returned only once a preview showed doc.md");
    let img = project.join("img.png");
    let uri = base_uri_for(&img.to_string_lossy())
        .unwrap_or_else(|| panic!("{TEST}: premise: {} is absolute", img.display()));
    let served = client.preview_asset(win, &uri);
    assert_eq!(
        served
            .as_ref()
            .map(|asset| (asset.bytes.as_slice(), asset.mime)),
        Some((IMG_BYTES, "image/png")),
        "{TEST}: {uri}, beside the previewed doc.md, must be served by the packaged server as \
         img.png's bytes with image/png, as Some((bytes, mime))"
    );
}

/// The ELF sections the packaged `bin/wolf` keeps, as `readelf -SW` names them: `.symtab`, the
/// symbol table `[profile.release]`'s `strip = "none"` promises, and `.dep-v0`, the list of the
/// binary's crates that `cargo auditable` embeds.
const ELF_SECTIONS_KEPT: [&str; 2] = [".symtab", ".dep-v0"];

/// The names of the sections of the ELF file at `path`, in section-header order.
///
/// Panics, naming the file, unless it is a 64-bit little-endian ELF file, and on a header or
/// section table that points outside the file.
fn elf_section_names(test: &str, path: &Path) -> Vec<String> {
    let bytes = std::fs::read(path)
        .unwrap_or_else(|e| panic!("{test}: failed to read {}: {e}", path.display()));
    assert!(
        bytes.starts_with(b"\x7fELF") && bytes.get(4) == Some(&2) && bytes.get(5) == Some(&1),
        "{test}: premise: {} is a 64-bit little-endian ELF file, opening with \\x7fELF, class 2 \
         and data 1; its first bytes are {:?}",
        path.display(),
        bytes.get(..6)
    );
    let offset = |base: usize, add: usize| -> usize {
        base.checked_add(add).unwrap_or_else(|| {
            panic!(
                "{test}: {}: offset {base:#x} + {add:#x} overflows",
                path.display()
            )
        })
    };
    let field = |at: usize, len: usize| -> usize {
        let value = bytes
            .get(at..offset(at, len))
            .map(|le| {
                le.iter()
                    .rev()
                    .fold(0u64, |acc, b| (acc << 8) | u64::from(*b))
            })
            .unwrap_or_else(|| {
                panic!(
                    "{test}: {} ends before its {len}-byte field at {at:#x}; it is {} bytes",
                    path.display(),
                    bytes.len()
                )
            });
        usize::try_from(value).unwrap_or_else(|_| {
            panic!(
                "{test}: {}: the field at {at:#x} is {value:#x}",
                path.display()
            )
        })
    };
    let shoff = field(0x28, 8);
    let shentsize = field(0x3a, 2);
    let shnum = field(0x3c, 2);
    let shstrndx = field(0x3e, 2);
    assert!(
        shstrndx < shnum,
        "{test}: {}: the section-name table's index {shstrndx} is not below the section count \
         {shnum}",
        path.display()
    );
    let header = |index: usize| -> usize {
        let at = index.checked_mul(shentsize).unwrap_or_else(|| {
            panic!(
                "{test}: {}: section header {index} overflows",
                path.display()
            )
        });
        offset(shoff, at)
    };
    let names = field(offset(header(shstrndx), 0x18), 8);
    (0..shnum)
        .map(|index| {
            let at = offset(names, field(header(index), 4));
            let rest = bytes.get(at..).unwrap_or_default();
            let len = rest.iter().position(|b| *b == 0).unwrap_or_else(|| {
                panic!(
                    "{test}: {}: section {index}'s name at {at:#x} has no NUL before the end of \
                     the file, of {} bytes",
                    path.display(),
                    bytes.len()
                )
            });
            String::from_utf8_lossy(&rest[..len]).into_owned()
        })
        .collect()
}

/// P4. The packaged `bin/wolf` keeps its symbol table and the list of its crates.
#[test]
#[ignore = "reads the installed Nix output; run through ./tools/wolf-package-smoke.sh"]
fn the_wolf_package_binary_keeps_its_symbols_and_crate_list() {
    const TEST: &str = "the_wolf_package_binary_keeps_its_symbols_and_crate_list";
    let out = packaged_out(TEST);
    let wolf = out.join(WOLF_RELATIVE);
    let names = elf_section_names(TEST, &wolf);
    let missing: Vec<&str> = ELF_SECTIONS_KEPT
        .into_iter()
        .filter(|section| !names.iter().any(|name| name == section))
        .collect();
    assert!(
        missing.is_empty(),
        "{TEST}: {} must hold the sections {ELF_SECTIONS_KEPT:?}; it lacks {missing:?}. Without \
         `.symtab` it has lost the symbol table the release profile keeps, and without `.dep-v0` \
         it carries no `cargo auditable` crate list. Its sections are {names:?}",
        wolf.display()
    );
}

/// The parts of a store path's name that mark what only the build needs: the Rust toolchain's
/// `rustc-<version>-<target>` and `cargo-<version>-<target>`, a vendored crate's
/// `cargo-package-<crate>-<version>` and `vendor-cargo-deps`, and the packages' dependency
/// build, `wolf-deps-<version>`, each with the hyphen before it, as [`DESKTOP_NAMES`].
const BUILD_ONLY_NAMES: [&str; 3] = ["-rustc-", "-cargo-", "-wolf-deps-"];

/// P5. The `wolf` package's closure holds no Rust toolchain, no vendored crate and no
/// dependency build.
#[test]
#[ignore = "reads the installed Nix output; run through ./tools/wolf-package-smoke.sh"]
fn the_wolf_package_closure_holds_no_build_tool() {
    const TEST: &str = "the_wolf_package_closure_holds_no_build_tool";
    let out = packaged_out(TEST);
    let paths = closure_paths(TEST, &out);
    let build_only: Vec<&str> = paths
        .iter()
        .map(String::as_str)
        .filter(|p| BUILD_ONLY_NAMES.iter().any(|name| p.contains(name)))
        .collect();
    assert!(
        build_only.is_empty(),
        "{TEST}: the wolf package's closure of {} paths must hold none named \
         {BUILD_ONLY_NAMES:?}; it holds {build_only:?}",
        paths.len()
    );
}
