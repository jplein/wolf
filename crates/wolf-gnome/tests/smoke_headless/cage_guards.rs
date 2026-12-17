//! The compositor-free guards over the cage launch in `main.rs`: that `cage` is spawned only
//! through `cage_command`, that each cage gets a private runtime directory and no host
//! session, that the cage slots bound concurrency, and that the cage log's tail follows its
//! variable.

use super::*;

/// One Rust source file of this crate's tests, as the source-scanning guards read it.
pub(crate) struct TestSource {
    /// The path relative to the crate's `tests/`, with `/` separators, such as
    /// `smoke_headless/main.rs`.
    pub(crate) path: String,
    pub(crate) text: String,
}

/// This binary's crate root, relative to the crate's `tests/`.
const SMOKE_MAIN: &str = "smoke_headless/main.rs";

/// Every `*.rs` file under `tests/<dir>` of this crate (`""` names `tests/` itself),
/// recursively and sorted by path, read at run time rather than through `include_str!`,
/// so a guard over this binary sees every module file.
///
/// Panics, naming the directory or file, when one cannot be read: an empty or partial
/// list would leave a guard that scans it checking less than it claims.
pub(crate) fn read_test_sources(dir: &str) -> Vec<TestSource> {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut pending = vec![tests.join(dir)];
    let mut sources = Vec::new();
    while let Some(current) = pending.pop() {
        let entries = std::fs::read_dir(&current).unwrap_or_else(|e| {
            panic!(
                "cannot read the test sources under {}: {e}. A source-scanning guard that read \
                 nothing would check nothing, so it fails instead.",
                current.display()
            )
        });
        for entry in entries {
            let path = entry
                .unwrap_or_else(|e| panic!("cannot list {}: {e}", current.display()))
                .path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension() == Some(OsStr::new("rs")) {
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
                let relative = path
                    .strip_prefix(&tests)
                    .unwrap_or_else(|e| panic!("{} is not under tests/: {e}", path.display()))
                    .to_string_lossy()
                    .replace('\\', "/");
                sources.push(TestSource {
                    path: relative,
                    text,
                });
            }
        }
    }
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    sources
}

/// Asserts that `sources` holds [`SMOKE_MAIN`] and, for every `mod <name>;` line in it,
/// `smoke_headless/<name>.rs`, so `guard` cannot pass by scanning fewer files than the
/// binary compiles.
pub(crate) fn assert_reads_every_module(guard: &str, sources: &[TestSource]) {
    let main = sources
        .iter()
        .find(|source| source.path == SMOKE_MAIN)
        .unwrap_or_else(|| {
            panic!(
                "{guard}: {SMOKE_MAIN} is not among the files it read ({:?}), so it is not \
                 scanning this binary at all and would pass over any source. Fix \
                 `read_test_sources` or the directory it is given.",
                sources.iter().map(|s| s.path.as_str()).collect::<Vec<_>>()
            )
        });
    let declared: Vec<String> = main
        .text
        .lines()
        .filter_map(|line| {
            let name = line.trim().strip_prefix("mod ")?.strip_suffix(';')?;
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
                .then(|| format!("smoke_headless/{name}.rs"))
        })
        .collect();
    assert!(
        !declared.is_empty(),
        "{guard}: found no `mod <name>;` line in {SMOKE_MAIN}. This binary is split into module \
         files, so either the declarations were reformatted out of this check's reach or it is \
         reading the wrong file; either way it cannot tell whether every module was scanned."
    );
    let missing: Vec<&String> = declared
        .iter()
        .filter(|path| !sources.iter().any(|source| &source.path == *path))
        .collect();
    assert!(
        missing.is_empty(),
        "{guard}: {SMOKE_MAIN} declares modules whose files it did not read: {missing:?}. A \
         module compiled into this binary but not scanned is a blind spot: whatever this guard \
         forbids could sit there and stay green."
    );
}

/// The source text that spawns the compositor, assembled from THREE FRAGMENTS so
/// that no test source contains it contiguously anywhere except inside
/// [`cage_command`].
///
/// The fragment construction is load-bearing, not stylistic — see
/// [`cage_is_only_spawned_through_the_isolating_helper`], which scans the crate's test
/// sources for it. Written as one contiguous literal it would match ITSELF, the count
/// would be two, and the guard would fail permanently no matter how correct the code
/// was. Do not "simplify" it.
const CAGE_SPAWN_NEEDLE: &str = concat!("Command::new(\"", "cage", "\")");

/// Enforces mechanically that the compositor is spawned in exactly ONE place among
/// this crate's test sources — [`cage_command`] in this binary's `main.rs` — which is
/// the only thing that sets `WOLF_STATE_DIR`,
/// `HOME`, `XDG_CACHE_HOME`, `GTK_IM_MODULE`, `GSETTINGS_BACKEND`, `XDG_CONFIG_DIRS`,
/// `XDG_CONFIG_HOME`, `WOLF_READY_FILE` and the private `XDG_RUNTIME_DIR`, the only
/// thing that prepends
/// [`READINESS_PRELUDE`], and the only thing that CLEARS `DBUS_SESSION_BUS_ADDRESS`
/// and the host display variables.
///
/// ## What an extra occurrence costs
///
/// A smoke that builds its own `cage` command inherits the test process's
/// environment and nothing else, so its app resolves `wolf_core::state_dir()` to the
/// developer's REAL `~/.local/state/wolf/`. It then reads their real `wolf.sqlite` at
/// launch — restoring their windows, working directories and pane layouts into a
/// smoke that is supposed to start from a clean slate — and overwrites it at quit
/// with a throwaway one-pane temp-cwd layout. The developer's saved session is
/// destroyed by running the test suite, and the smoke stops being reproducible
/// because its starting state now depends on what the developer last had open. That
/// is the failure this guard exists to make impossible, and it is invisible in review:
/// a new smoke is a hundred lines of scenario in which one `.env` line is missing.
///
/// It costs a second thing now. Inheriting the developer's real `HOME` means the
/// header-bar title no longer abbreviates the temp cwd, so that smoke draws the full
/// `<tmpdir>/wolf-gnome-smoke-<pid>-<nanos>/project` — a DIFFERENT page on every run,
/// which is measured to make OCR stochastic (see [`cage_command`] and
/// [`SIDEBAR_FILLER_COUNT`] for the md5 evidence). That failure is worse than the
/// state-dir one in one respect: it is intermittent, so it looks like a flake in
/// whatever change happens to be in flight rather than like a missing `.env` line.
///
/// And a third, a cost rather than a flake: without [`cage_command`]'s
/// `XDG_CACHE_HOME` the app's mesa shader cache is whatever the inherited environment
/// gives it, which under a redirected `HOME` is a cold per-run directory. That costs
/// ~4.9 MB of shader rebuild on every launch, paid as time inside `wait_ready`. See
/// [`smoke_shader_cache_dir`].
///
/// A fourth, and it is the loudest of the set: without `WOLF_CONFIG_DIR` the app
/// resolves its preferences directory from `XDG_CONFIG_HOME` — which the `HOME`
/// redirect does not cover — or from `$HOME/.config`, where no file exists, at which
/// point `load_or_create` WRITES one carrying `default_config()`. The family in it is
/// `iA Writer Mono S`, which the pinned `FONTCONFIG_FILE` resolves, so that smoke
/// renders in a different typeface from the one [`cell_metrics_for_smoke`] measured
/// and every OCR term and every pointer target in it is computed against the wrong
/// cell. See [`smoke_config_dir`].
///
/// A fifth, and it is the one that would be least obvious in a red run because it
/// depends on the MACHINE. Without [`cage_command`]'s `GTK_IM_MODULE` the app takes
/// whichever input method the developer's environment names, and that context is
/// what every printable keystroke travels through — the window offers each press to
/// it before translating. On a host carrying the GTK 4 ibus module the typing in
/// that smoke reroutes through an engine whose daemon is not on the cage's private
/// bus, so keys are swallowed on that machine and nowhere else. See [`SMOKE_GTK_IM_MODULE`] for the
/// measurement and for why the value is named rather than the variable cleared.
///
/// A sixth, which is a REMOVAL rather than a setting and is the only one of the
/// eight that can take the app down before it draws anything at all. A smoke that
/// spawns `cage` itself inherits the developer's `DBUS_SESSION_BUS_ADDRESS`, and a
/// DANGLING one — a path that does not exist — is fatal under WebKit's mandatory
/// bubblewrap sandbox (measured: non-existent path fatal, unset fine,
/// existing-but-dead fine). The app dies before its first frame, so the scenario's
/// readiness wait reports `exit 11` and the run reads as a LAUNCH failure in whatever
/// change is in flight, on the developer's machine and nowhere else. See
/// [`cage_command`]'s bullet for the measurement and for why the sandbox cannot
/// simply be turned off.
///
/// A seventh, which fails loudly on every machine: the scenario loses
/// [`READINESS_PRELUDE`] and `WOLF_READY_FILE` together, so its first `wait_ready`
/// call exits 127 (no such command) — or, were the prelude copied in, `set -u` stops
/// it at the unset `WOLF_READY_FILE`.
///
/// And an eighth, which passes where it should fail: without the `dbus-run-session`
/// wrapper the scenario has no session bus of its own, so GIO finds the developer's
/// at `$XDG_RUNTIME_DIR/bus` in the inherited runtime directory, the launch hands off
/// to their running `wolf-gnome`, and the smoke drives that process instead of the one
/// under test. The wrapper is what blocks that hand-off. Losing the private
/// `XDG_RUNTIME_DIR` as well puts the cage's Wayland socket, WebKit proxy sockets and
/// runtime files in the developer's directory beside every other parallel cage.
///
/// ## Why the needle is built from fragments, and why that is load-bearing
///
/// This test reads every `*.rs` under the crate's `tests/` at run time through
/// [`read_test_sources`]: every module of this binary and every other test binary of
/// the crate, so a spawn in a second file is counted too. It asserts that it read
/// each module [`SMOKE_MAIN`] declares. Were [`CAGE_SPAWN_NEEDLE`]
/// spelled as one contiguous literal, the const's own line would contain it, the
/// count would be two, and the test would be red forever. The tempting "fix" for a
/// permanently-red count is to relax it to `<= 1` — at which point a needle that
/// matches NOTHING (someone renames the binary, or `cage` moves behind a const)
/// satisfies it vacuously and the guard silently stops guarding. That is exactly the
/// vacuity shape `crates/wolf-gnome/tests/smoke_headless/README.md#smoke-conventions`
/// records ("A red-run demonstration is a deliverable, not a formality"): a
/// check aimed at the right property, looking somewhere the defect cannot appear.
/// So the count is asserted from BOTH sides: at least one (the guard is not vacuous)
/// and at most one (the invariant holds).
///
/// This test is PURE: no compositor, no `require_smoke_env`, no cage slot, no
/// subprocess — the same shape as
/// `sidebar_filler_names_cannot_satisfy_any_smoke_assertion`, and it runs in
/// microseconds on a machine with no smoke toolchain at all.
#[test]
fn cage_is_only_spawned_through_the_isolating_helper() {
    let sources = read_test_sources("");
    assert_reads_every_module(
        "cage_is_only_spawned_through_the_isolating_helper",
        &sources,
    );
    let holders: Vec<(&str, usize)> = sources
        .iter()
        .map(|source| {
            (
                source.path.as_str(),
                source.text.matches(CAGE_SPAWN_NEEDLE).count(),
            )
        })
        .filter(|&(_, count)| count > 0)
        .collect();
    let occurrences: usize = holders.iter().map(|&(_, count)| count).sum();

    assert!(
        occurrences > 0,
        "the compositor-spawn needle {CAGE_SPAWN_NEEDLE:?} does not appear in any of the crate's \
         test sources AT ALL, so this guard is VACUOUS: it would accept any number of unguarded \
         spawns because it can no longer recognize one. Either the spawn in `cage_command` was \
         reworded (a binary name moved behind a const, a builder replaced the constructor, \
         rustfmt split the call across lines), or `read_test_sources` is no longer reading \
         {SMOKE_MAIN}. Fix the needle or the helper so the two agree again — do NOT relax the \
         exactly-once check below to an upper bound, which is what would let this zero-match \
         state pass."
    );
    assert!(
        occurrences == 1 && holders[0].0 == SMOKE_MAIN,
        "expected exactly ONE occurrence of {CAGE_SPAWN_NEEDLE:?} among the crate's test sources, \
         the one inside `cage_command` in {SMOKE_MAIN}; found {occurrences}, in (file, count) \
         {holders:?}. Every extra one is a compositor spawned OUTSIDE \
         `cage_command` and therefore without `WOLF_STATE_DIR`, `WOLF_CONFIG_DIR`, `HOME`, \
         `XDG_CACHE_HOME`, `GTK_IM_MODULE`, `WOLF_READY_FILE`, the readiness prelude, the \
         `dbus-run-session` wrapper or its private `XDG_RUNTIME_DIR`, and WITH whatever \
         `DBUS_SESSION_BUS_ADDRESS` and display the developer's session exported. Without the \
         wrapper there is no private session bus, so GIO finds the developer's at \
         `$XDG_RUNTIME_DIR/bus`, the launch hands off to their running wolf-gnome and the smoke \
         drives the wrong process; without the private directory the cage's Wayland socket, \
         WebKit proxy sockets and runtime files land in the developer's runtime directory \
         beside every other parallel cage. Five more of those losses are spelled out here: one is loud \
         on every machine, one is fatal, two are destructive and one is host-dependent. Losing the prelude is the loud one: its \
         `wait_ready` call exits 127 (or, with the prelude copied in, `set -u` stops at the \
         unset `WOLF_READY_FILE`). A DANGLING session-bus address is the fatal one: it kills the \
         app before its first frame under WebKit's mandatory sandbox, so that smoke exits 11 \
         and reads as a launch failure in whatever change is in flight. Without \
         `WOLF_STATE_DIR` that smoke's app resolves `state_dir()` to the developer's real \
         `~/.local/state/wolf/`, READS their real wolf.sqlite at launch (so it starts from the developer's last session instead of a clean \
         slate) and OVERWRITES it on quit with its own throwaway temp-cwd layout. Without \
         `WOLF_CONFIG_DIR` it resolves `preferences_dir()` from `XDG_CONFIG_HOME` or \
         `$HOME/.config` and `load_or_create` READS the developer's real wolf-config.yaml — or, \
         where none exists, CREATES one carrying `default_config()`, whose family \
         `iA Writer Mono S` the pinned FONTCONFIG_FILE resolves, so that smoke draws every glyph \
         in a different typeface from the one `cell_metrics_for_smoke` measured. Without \
         `GTK_IM_MODULE` it takes whichever input method the developer's environment names, and \
         every printable keystroke is offered to that context before it is translated — so on a \
         host carrying the GTK 4 ibus module the typing reroutes through an engine whose session \
         bus this harness removes, and the smoke fails on that machine and nowhere else. Route \
         the new smoke through `cage_command(scenario, &cwd, &runtime_dir)` and chain only its own `.env(...)` \
         additions on top; do not copy the helper's body."
    );
}

// ---------------------------------------------------------------------------
// Guards over the cage slots and the private runtime directory each cage runs in.

/// Every cage runs in a private runtime directory of its own, nothing in its
/// environment names the developer's session bus or display, its own bus can activate
/// no service, and GTK reads its settings from the cage alone.
///
/// ## What it closes
///
/// A launch that reaches the developer's session bus hands off to their running
/// `wolf-gnome` through single-instance activation. The smoke then drives the wrong
/// process, and on a host with no `wolf-gnome` running it passes anyway, so a green
/// run elsewhere proves nothing. The `dbus-run-session` wrapper (check 10) is what
/// blocks that hand-off: it gives each cage a private session bus that dies with it.
/// Measured with an `org.wolf.Wolf` owner live on the bus a cage would otherwise
/// find: deleting only the `XDG_RUNTIME_DIR` line stays green with nothing reaching
/// that bus, while removing the wrapper as well brings the full hand-off back.
///
/// The private runtime directory (checks 1 to 5) does a different job. Several cages
/// run at once ([`CageSlots`]), and a directory two of them share holds one set of
/// Wayland sockets, WebKit proxy sockets and runtime files for both. It is also
/// defence in depth should the wrapper go: GIO's fallback without an address is
/// `$XDG_RUNTIME_DIR/bus`, and the private directory offers none. Every property
/// below is one `.env` line, one argument or one `DirBuilder` argument, far from any
/// smoke that depends on it.
///
/// ## What it checks
///
/// It builds two [`CageRuntime`]s on a local [`CageSlots`] and reads, through
/// `Command::get_envs`, the commands [`cage_command`] and [`packaged_cage_command`]
/// build over them. There an `.env` shows as `(name, Some(value))`, an `.env_remove`
/// as `(name, None)`, and an inherited variable not at all.
///
/// - **Non-vacuity:** `HOME`, `WOLF_STATE_DIR` and `WOLF_CONFIG_DIR` are set, so the
///   map really is the one [`cage_command`] builds.
/// 1. `XDG_RUNTIME_DIR` is set to runtime A's directory, which differs from this
///    process's own value.
/// 2. Runtimes A and B have different directories, and B's command carries B's.
/// 3. Each directory is a real directory (not a symlink), mode `0700`, owned by the
///    temp cwd's owner.
/// 4. Neither directory has a `bus` entry after its command is built.
/// 5. Each path is at most [`RUNTIME_DIR_MAX_BYTES`].
/// 6. `DBUS_SESSION_BUS_ADDRESS` is removed.
/// 7. `WAYLAND_DISPLAY`, `WAYLAND_SOCKET` and `DISPLAY` are each removed, and every
///    missing one is reported.
/// 8. `WOLF_READY_FILE` lies inside its own runtime's directory, for A and B.
/// 9. Both [`packaged_cage_command`] arms, [`GtkRuntimeEnv::Scrubbed`] and
///    [`GtkRuntimeEnv::Inherited`], keep checks 1, 6 and 7.
/// 10. [`cage_command`] over A and over B, and both [`packaged_cage_command`] arms,
///     pass `cage` exactly `--`, `dbus-run-session`, one `--config-file=<path>`, `--`,
///     `sh`, `-c` and then one argument, the script, so every scenario runs under a
///     private session bus that dies with its cage. Without the wrapper GIO
///     autolaunches a bus through the cage's own Xwayland `DISPLAY`. Without the
///     `--config-file`, `dbus-run-session` still runs on a host with `/etc/dbus-1` and
///     exits 127 in a container without it.
/// 11. Each `<path>` is absolute, a regular file rather than a symlink, and a direct
///     child of the runtime directory its command was built over: A's in A, B's in B.
/// 12. Each file's text listens in its own runtime directory, which also says it is
///     the generated configuration, and contains no `<servicedir`, no
///     `<standard_session_servicedirs` and no `<include`.
/// 13. `GSETTINGS_BACKEND` is set to `memory` on [`cage_command`] and on both
///     [`packaged_cage_command`] arms.
/// 14. `XDG_CONFIG_DIRS` is set, on all four commands, to one absolute directory
///     directly inside the runtime directory the command was built over, holding a
///     regular `gtk-4.0/settings.ini`.
/// 15. That file's `[Settings]` section holds exactly the five font and xft keys of
///     [`SMOKE_GTK_SETTINGS_INI`], re-typed here, and nothing outside it; in
///     particular it does not set `gtk-xft-dpi`, and a failure names that masked pin.
/// 16. `XDG_CONFIG_HOME` is set to the `.config` directory under the `HOME` the same
///     command sets.
///
/// ## The premise, and what it does not cover
///
/// `get_envs` and `get_args` report what the builder applies at spawn, which is what
/// std documents for them. The guard spawns nothing, so what `cage` itself exports to
/// its child (for example a `DISPLAY` from Xwayland) is outside its reach and is
/// measured instead; check 10 pins the wrapper that gives that child its own bus
/// whatever `cage` exports.
///
/// Check 12 reads the configuration as text and parses no XML, so it says what the
/// file names and not what a daemon does with it.
/// `preview_created_after_launch_renders_without_a_portal_under_cage` asks a live
/// daemon started from it what it can activate. Check 15 likewise says what GTK is
/// handed, not what it applies. A dpi reaching GTK some other way — its compiled-in
/// sysconfdir `gtk-4.0/settings.ini`, which `XDG_CONFIG_DIRS` does not replace — masks
/// the app's pin and leaves every preview smoke GREEN, so no pixel can catch it; what
/// does is that smoke asserting its cage log carries the pin's `DPI_PIN_STDERR_PREFIX`
/// line.
///
/// A semaphore broken so that two slots cannot be held at once hangs this guard in
/// `acquire`; [`cage_slots_bound_concurrency`] is the guard that turns that into a
/// failure.
///
/// ## What it needs
///
/// No compositor, no [`require_smoke_env`], no global cage slot, no subprocess and no
/// `PATH` lookup. It writes a temp cwd, two runtime directories and the bus and GTK
/// configuration [`cage_command`] writes into each under `temp_dir()`; the runtimes
/// remove theirs when dropped and the guard removes the cwd's parent, so a passing run
/// leaves nothing behind.
#[test]
fn every_cage_gets_a_private_runtime_dir_and_no_host_session() {
    const GUARD: &str = "every_cage_gets_a_private_runtime_dir_and_no_host_session";
    // Re-typed rather than shared with `cage_command`, so renaming a variable there
    // fails here instead of moving the check along with it.
    const RUNTIME_VAR: &str = "XDG_RUNTIME_DIR";
    const READY_VAR: &str = "WOLF_READY_FILE";
    const BUS_VAR: &str = "DBUS_SESSION_BUS_ADDRESS";
    const DISPLAY_VARS: [&str; 3] = ["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"];
    const ISOLATION_VARS: [&str; 3] = ["HOME", "WOLF_STATE_DIR", "WOLF_CONFIG_DIR"];
    // GIO's session-bus fallback, relative to `XDG_RUNTIME_DIR`.
    const GIO_BUS_FALLBACK: &str = "bus";
    // Room for both runtimes below to hold a slot at once.
    const LOCAL_LIMIT: usize = 2;
    // What `cage` must run, ahead of the script: a private session bus around `sh`,
    // with the flag naming its configuration between the two halves.
    const BUS_WRAPPER: [&str; 2] = ["--", "dbus-run-session"];
    const CONFIG_FLAG: &str = "--config-file=";
    const SHELL_WRAPPER: [&str; 3] = ["--", "sh", "-c"];
    // Elements that would make a service activatable on the cage's bus, as text.
    const SERVICE_DIR_ELEMENTS: [&str; 3] =
        ["<servicedir", "<standard_session_servicedirs", "<include"];
    const SETTINGS_VAR: &str = "GSETTINGS_BACKEND";
    const SETTINGS_BACKEND: &str = "memory";
    // GTK's settings file under each XDG_CONFIG_DIRS entry, and what it must pin.
    const CONFIG_DIRS_VAR: &str = "XDG_CONFIG_DIRS";
    const GTK_SETTINGS_FILE: &str = "gtk-4.0/settings.ini";
    const GTK_SETTINGS_SECTION: &str = "Settings";
    const GTK_DPI_KEY: &str = "gtk-xft-dpi";
    const WANT_GTK_SETTINGS: [(&str, &str); 5] = [
        ("gtk-font-name", "Adwaita Sans 11"),
        ("gtk-xft-antialias", "1"),
        ("gtk-xft-hinting", "1"),
        ("gtk-xft-hintstyle", "hintslight"),
        ("gtk-xft-rgba", "none"),
    ];
    // The user-level config directory must be the one under the command's own HOME.
    const HOME_VAR: &str = "HOME";
    const CONFIG_HOME_VAR: &str = "XDG_CONFIG_HOME";
    const USER_CONFIG_RELATIVE: &str = ".config";

    type EnvMap = std::collections::BTreeMap<std::ffi::OsString, Option<std::ffi::OsString>>;

    fn env_map(cmd: &Command) -> EnvMap {
        cmd.get_envs()
            .map(|(name, value)| (name.to_owned(), value.map(OsStr::to_owned)))
            .collect()
    }

    // How `name` reaches the child, in words a failure message can carry.
    fn reach(envs: &EnvMap, name: &str) -> String {
        match envs.get(OsStr::new(name)) {
            None => format!(
                "not mentioned, so the child INHERITS this process's value ({:?})",
                std::env::var_os(name)
            ),
            Some(None) => "removed".to_owned(),
            Some(Some(value)) => format!("SET to {value:?}"),
        }
    }

    let local = CageSlots::new();
    let cwd = make_temp_cwd();
    let rt_a = CageRuntime::fresh(local.acquire(LOCAL_LIMIT));
    let rt_b = CageRuntime::fresh(local.acquire(LOCAL_LIMIT));
    let dir_a: &Path = &rt_a;
    let dir_b: &Path = &rt_b;
    let envs_a = env_map(&cage_command("true", &cwd, &rt_a));
    let envs_b = env_map(&cage_command("true", &cwd, &rt_b));

    // --- Non-vacuity: the map is the one `cage_command` builds ------------------
    let unset: Vec<String> = ISOLATION_VARS
        .into_iter()
        .filter(|name| !matches!(envs_a.get(OsStr::new(name)), Some(Some(_))))
        .map(|name| format!("{name}: {}", reach(&envs_a, name)))
        .collect();
    assert!(
        unset.is_empty(),
        "{GUARD}: the command `cage_command` built does not SET {unset:?}. Those are its own \
         per-smoke isolation, set on every call, so either `get_envs` is not reading the command \
         `cage_command` returned or that helper lost its isolation. Either way every check below \
         would be judging the wrong environment; fix this first."
    );

    // --- Check 1: the cage gets its runtime's directory, not this process's -----
    let want_a = Some(dir_a.as_os_str().to_owned());
    assert_eq!(
        envs_a.get(OsStr::new(RUNTIME_VAR)),
        Some(&want_a),
        "{GUARD}: check 1: {RUNTIME_VAR} is {}, where it must be SET to the CageRuntime's own \
         directory {}. Inherited, the cage puts its Wayland socket, WebKit proxy sockets and \
         runtime files in the developer's runtime directory beside every other parallel cage, \
         and the only thing between the app and the developer's session bus at \
         `$XDG_RUNTIME_DIR/bus` is the `dbus-run-session` wrapper: drop that too and a launch \
         hands off to their running wolf-gnome, and the smoke drives the wrong process. Restore \
         `.env(\"{RUNTIME_VAR}\", …)` in `cage_command`.",
        reach(&envs_a, RUNTIME_VAR),
        dir_a.display()
    );
    assert_ne!(
        std::env::var_os(RUNTIME_VAR).as_deref(),
        Some(dir_a.as_os_str()),
        "{GUARD}: check 1: the CageRuntime's directory {} IS this test process's own \
         {RUNTIME_VAR}. A cage there shares the developer's Wayland socket directory and runtime \
         files, and loses the defence in depth against a hand-off that the private directory \
         gives should the `dbus-run-session` wrapper go: the developer's `bus` sits right there \
         for GIO's fallback. `CageRuntime::fresh` must create a new directory under `temp_dir()`, never \
         reuse the inherited one.",
        dir_a.display()
    );

    // --- Check 2: one directory per cage ---------------------------------------
    assert_ne!(
        dir_a,
        dir_b,
        "{GUARD}: check 2: two CageRuntimes built back to back share the directory {}. Two cages \
         running at once would then share one Wayland socket directory (the second `cage` fails \
         on the first's lockfile) plus every capture, readback and ready file under it. \
         `CageRuntime::fresh` must name each directory uniquely, with the pid and a process-wide \
         sequence, and create it non-recursively so a collision fails at construction.",
        dir_a.display()
    );
    let want_b = Some(dir_b.as_os_str().to_owned());
    assert_eq!(
        envs_b.get(OsStr::new(RUNTIME_VAR)),
        Some(&want_b),
        "{GUARD}: check 2: the command built over the SECOND CageRuntime has {RUNTIME_VAR} {}, \
         not that runtime's own directory {}. `cage_command` must read the directory from the \
         runtime it is handed, never from a cached or shared value, or every parallel cage lands \
         in one directory again.",
        reach(&envs_b, RUNTIME_VAR),
        dir_b.display()
    );

    // --- Check 3: a real 0700 directory owned by this user ---------------------
    let cwd_meta = std::fs::metadata(&cwd).unwrap_or_else(|e| {
        panic!(
            "{GUARD}: could not stat the temp cwd {} that `make_temp_cwd` just created: {e}",
            cwd.display()
        )
    });
    let cwd_uid = std::os::unix::fs::MetadataExt::uid(&cwd_meta);
    for dir in [dir_a, dir_b] {
        let meta = std::fs::symlink_metadata(dir).unwrap_or_else(|e| {
            panic!(
                "{GUARD}: check 3: could not stat the runtime directory {}: {e}. It must exist from \
                 `CageRuntime::fresh` until the runtime is dropped.",
                dir.display()
            )
        });
        let mode = std::os::unix::fs::MetadataExt::mode(&meta) & 0o777;
        let uid = std::os::unix::fs::MetadataExt::uid(&meta);
        let kind = if meta.is_dir() {
            "a directory"
        } else if meta.file_type().is_symlink() {
            "a SYMLINK"
        } else {
            "NOT a directory"
        };
        assert!(
            meta.is_dir() && mode == 0o700 && uid == cwd_uid,
            "{GUARD}: check 3: the runtime directory {} is {kind} with mode {mode:o}, owned by uid \
             {uid}. It must be a real directory, mode 700, owned by uid {cwd_uid} (the owner of \
             the temp cwd). A symlink puts the cage's socket and the GIO bus fallback wherever it \
             points; a wider mode lets another user connect to the cage's Wayland socket and read \
             its captures, against the XDG base-directory spec's 0700. Create it with \
             `DirBuilder::new().mode(0o700)`.",
            dir.display()
        );
    }

    // --- Check 4: no `bus` for GIO to fall back to -----------------------------
    for dir in [dir_a, dir_b] {
        let fallback = dir.join(GIO_BUS_FALLBACK);
        match std::fs::symlink_metadata(&fallback) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            found => panic!(
                "{GUARD}: check 4: the runtime directory {} has an entry at {} ({found:?}), where it \
                 must have none. Inside the cage `dbus-run-session` sets {BUS_VAR} to its own \
                 private bus, so this entry is not consulted while that wrapper is in place. The \
                 check is the defence in depth for when it is not: with no address set, GIO \
                 connects to `$XDG_RUNTIME_DIR/bus`, so this entry would decide which session bus \
                 the app joins, and a socket or link reaching the developer's bus would hand the \
                 launch off to their running wolf-gnome, leaving the smoke driving the wrong \
                 process.",
                dir.display(),
                fallback.display()
            ),
        }
    }

    // --- Check 5: short enough for every socket under it -----------------------
    for dir in [dir_a, dir_b] {
        let len = dir.as_os_str().len();
        assert!(
            len <= RUNTIME_DIR_MAX_BYTES,
            "{GUARD}: check 5: the runtime directory {} is {len} bytes, over RUNTIME_DIR_MAX_BYTES \
             ({RUNTIME_DIR_MAX_BYTES}). Every socket made under it, the cage's Wayland socket first, \
             must fit a 108-byte `sun_path`, and that limit was measured from the longest one under \
             a live cage. Past it, binding fails and the cage or the app dies at startup. A long \
             TMPDIR is the usual cause; shorten it rather than raising the limit.",
            dir.display()
        );
    }

    // --- Check 6: no session-bus address ---------------------------------------
    assert_eq!(
        envs_a.get(OsStr::new(BUS_VAR)),
        Some(&None),
        "{GUARD}: check 6: {BUS_VAR} is {}, where it must be REMOVED. Inherited, the app joins \
         the developer's session bus and hands off to their running wolf-gnome; a DANGLING \
         inherited address kills the app before its first frame under WebKit's sandbox (see \
         `cage_command`). Restore its `.env_remove`.",
        reach(&envs_a, BUS_VAR)
    );

    // --- Check 7: no host display ----------------------------------------------
    let leaked: Vec<String> = DISPLAY_VARS
        .into_iter()
        .filter(|name| envs_a.get(OsStr::new(name)) != Some(&None))
        .map(|name| format!("{name}: {}", reach(&envs_a, name)))
        .collect();
    assert!(
        leaked.is_empty(),
        "{GUARD}: check 7: {leaked:?}. Each must be REMOVED from the cage's environment, because \
         each names the developer's own display to a process that must only ever see the cage's: \
         libwayland prefers WAYLAND_SOCKET over the WAYLAND_DISPLAY cage sets for its child, \
         wlroots picks a nested backend from WAYLAND_DISPLAY wherever WLR_BACKENDS is not pinned, \
         and with DISPLAY set GIO can autolaunch or find a session bus over X11. Restore the \
         missing `.env_remove`s in `cage_command`."
    );

    // --- Check 8: the ready file belongs to its own cage -----------------------
    for (envs, dir) in [(&envs_a, dir_a), (&envs_b, dir_b)] {
        let ready = match envs.get(OsStr::new(READY_VAR)) {
            Some(Some(value)) => Some(Path::new(value)),
            _ => None,
        };
        assert!(
            ready.is_some_and(|path| path.starts_with(dir) && path != dir),
            "{GUARD}: check 8: {READY_VAR} is {}, which is not a file inside this cage's runtime \
             directory {}. Outside it nothing ties the file to this cage: a path another cage can \
             also name lets that cage's app satisfy this cage's `wait_ready`, so input starts \
             before this app accepts it, and the file outlives the runtime directory's cleanup.",
            reach(envs, READY_VAR),
            dir.display()
        );
    }

    // --- Check 9: the packaged smokes keep all of it ---------------------------
    let mut undone = Vec::new();
    for arm in [GtkRuntimeEnv::Scrubbed, GtkRuntimeEnv::Inherited] {
        let envs = env_map(&packaged_cage_command("true", &cwd, &rt_a, arm));
        if envs.get(OsStr::new(RUNTIME_VAR)) != Some(&want_a) {
            undone.push(format!(
                "{arm:?}: {RUNTIME_VAR} is {}",
                reach(&envs, RUNTIME_VAR)
            ));
        }
        for name in std::iter::once(BUS_VAR).chain(DISPLAY_VARS) {
            if envs.get(OsStr::new(name)) != Some(&None) {
                undone.push(format!("{arm:?}: {name} is {}", reach(&envs, name)));
            }
        }
    }
    assert!(
        undone.is_empty(),
        "{GUARD}: check 9: `packaged_cage_command` undoes the cage isolation: {undone:#?}\n\
         Every packaged smoke runs the STORE binary, which is the binary a developer also has \
         installed and running, so a packaged cage that reaches the developer's runtime directory \
         or display hands its launch off to that running copy and passes against the wrong \
         process. Either a name in PACKAGED_SCRUB_ALWAYS, PACKAGED_SCRUB_GTK_RUNTIME or \
         PACKAGED_SCRUB_FONT_STACK is one of these isolation variables (take it off: the scrub \
         lists hold devShell exports, never harness isolation), or `packaged_cage_command` no \
         longer builds on `cage_command` with the runtime it was handed."
    );

    // --- Checks 10 to 16 read four commands, each with the directory it was built over
    let mut built: Vec<(String, &Path, Vec<std::ffi::OsString>, EnvMap)> = Vec::new();
    for (builder, dir, cmd) in [
        (
            "cage_command over runtime A".to_owned(),
            dir_a,
            cage_command("true", &cwd, &rt_a),
        ),
        (
            "cage_command over runtime B".to_owned(),
            dir_b,
            cage_command("true", &cwd, &rt_b),
        ),
        (
            "packaged_cage_command(Scrubbed) over runtime A".to_owned(),
            dir_a,
            packaged_cage_command("true", &cwd, &rt_a, GtkRuntimeEnv::Scrubbed),
        ),
        (
            "packaged_cage_command(Inherited) over runtime A".to_owned(),
            dir_a,
            packaged_cage_command("true", &cwd, &rt_a, GtkRuntimeEnv::Inherited),
        ),
    ] {
        let args = cmd.get_args().map(OsStr::to_owned).collect();
        built.push((builder, dir, args, env_map(&cmd)));
    }

    // --- Check 10: every scenario runs under its cage's own session bus --------
    let config_at = BUS_WRAPPER.len();
    let want_len = BUS_WRAPPER.len() + 1 + SHELL_WRAPPER.len() + 1;
    let config_of = |args: &[std::ffi::OsString]| -> Option<PathBuf> {
        use std::os::unix::ffi::OsStrExt;
        if args.len() != want_len
            || args[..config_at]
                .iter()
                .map(|arg| arg.as_os_str())
                .ne(BUS_WRAPPER.into_iter().map(OsStr::new))
            || args[config_at + 1..want_len - 1]
                .iter()
                .map(|arg| arg.as_os_str())
                .ne(SHELL_WRAPPER.into_iter().map(OsStr::new))
        {
            return None;
        }
        let rest = args[config_at]
            .as_bytes()
            .strip_prefix(CONFIG_FLAG.as_bytes())?;
        Some(PathBuf::from(OsStr::from_bytes(rest)))
    };
    let unwrapped: Vec<String> = built
        .iter()
        .filter(|(_, _, args, _)| config_of(args).is_none())
        // The last argument is the whole readiness prelude plus the scenario, so only
        // the leading ones and the count are printed.
        .map(|(builder, _, args, _)| {
            let head: Vec<_> = args.iter().take(want_len - 1).collect();
            format!("{builder}: {} args, starting {head:?}", args.len())
        })
        .collect();
    assert!(
        unwrapped.is_empty(),
        "{GUARD}: check 10: these commands do not pass `cage` exactly {BUS_WRAPPER:?}, one \
         `{CONFIG_FLAG}<path>`, {SHELL_WRAPPER:?} and then the one script argument: \
         {unwrapped:#?}\n\
         Three distinguishable losses. Without `dbus-run-session` around `sh`, each cage's \
         scenario has no session bus of its own. That wrapper is what blocks a launch from \
         handing off to the developer's running wolf-gnome; without it GIO finds a bus some other \
         way, autolaunching one through the cage's own Xwayland `DISPLAY` (a stray `dbus-daemon` \
         and an Xwayland start per launch). Without the `{CONFIG_FLAG}` argument the bus daemon \
         reads whatever configuration the host's /etc/dbus-1 holds: the smokes pass on a NixOS \
         host, activating whatever its service directories offer, and every one exits 127 in a \
         container built from the flake, which has no /etc/dbus-1. Any other argument count \
         means the script is no longer the single `sh -c` argument, so `sh` would run something \
         other than the readiness prelude plus the scenario. Restore `--`, `dbus-run-session`, \
         `{CONFIG_FLAG}` plus `smoke_bus_config(runtime)`, `--` ahead of `sh -c` in \
         `cage_command`."
    );

    // --- Check 11: the configuration is the cage's own file -------------------
    let mut configs: Vec<(&str, &Path, PathBuf)> = Vec::new();
    for (builder, dir, args, _) in &built {
        let conf = config_of(args).expect("check 10 established that every command names one");
        let kind = match std::fs::symlink_metadata(&conf) {
            Ok(meta) if meta.is_file() => None,
            Ok(meta) if meta.file_type().is_symlink() => Some("a SYMLINK".to_owned()),
            Ok(_) => Some("NOT a regular file".to_owned()),
            Err(e) => Some(format!("MISSING ({e})")),
        };
        let place = if !conf.is_absolute() {
            Some("RELATIVE, so it resolves against each smoke's cwd")
        } else if conf.parent() == Some(*dir) {
            None
        } else if conf.parent() == Some(dir_a) || conf.parent() == Some(dir_b) {
            Some("in the OTHER runtime's directory, so one cage's file serves another")
        } else {
            Some("OUTSIDE its runtime directory")
        };
        assert!(
            kind.is_none() && place.is_none(),
            "{GUARD}: check 11: {builder} hands `dbus-run-session` {}, which is {}{}. It must be \
             an absolute path to a regular file directly inside {}, the runtime directory the \
             command was built over, as `smoke_bus_config` writes it. A file installed beside \
             `dbus-run-session` (its share/dbus-1/session.conf) or the host's /etc/dbus-1 carries \
             service directories, through which a NixOS host's portal supplies the dpi whose \
             absence blanks a preview created after launch; a file outside the runtime \
             directory outlives the cage \
             and is shared between cages; a missing one stops the bus daemon before the scenario \
             starts.",
            conf.display(),
            kind.as_deref().unwrap_or("a regular file"),
            place.map(|p| format!(", {p}")).unwrap_or_default(),
            dir.display()
        );
        configs.push((builder.as_str(), *dir, conf));
    }

    // --- Check 12: nothing on the cage's bus is activatable ---------------------
    for (builder, dir, conf) in &configs {
        let text = std::fs::read_to_string(conf).unwrap_or_else(|e| {
            panic!(
                "{GUARD}: check 12: could not read {builder}'s bus configuration {}: {e}. Check 11 \
                 just found it a regular file.",
                conf.display()
            )
        });
        let want_listen = format!("<listen>unix:dir={}</listen>", dir.display());
        let named: Vec<&str> = SERVICE_DIR_ELEMENTS
            .into_iter()
            .filter(|element| text.contains(element))
            .collect();
        assert!(
            text.contains(&want_listen) && named.is_empty(),
            "{GUARD}: check 12: {builder}'s bus configuration {} {}, and names {named:?} of \
             {SERVICE_DIR_ELEMENTS:?}. It must carry `{want_listen}` and none of them. Each named \
             element makes services activatable on the cage's bus: `<standard_session_servicedirs` \
             expands the inherited XDG_DATA_DIRS, which on a NixOS host activates the HOST's \
             xdg-desktop-portal, and that portal supplies the `gtk-xft-dpi` the app's own pin \
             exists for, so `preview_created_after_launch_renders_without_a_portal_under_cage` \
             passes there with the pin deleted and fails in a container; an `<include` can \
             bring either element back. A missing listen element \
             means this is not the file `smoke_bus_config` writes from SMOKE_BUS_CONFIG_TEMPLATE, \
             or that the socket is made outside the cage's own directory. File contents:\n{text}",
            conf.display(),
            if text.contains(&want_listen) {
                "listens in its own runtime directory"
            } else {
                "does NOT listen in its own runtime directory"
            }
        );
    }

    // --- Check 13: GSettings is the in-memory backend, on every builder -------
    let want_backend = Some(std::ffi::OsString::from(SETTINGS_BACKEND));
    let wrong_backend: Vec<String> = built
        .iter()
        .filter(|(_, _, _, envs)| envs.get(OsStr::new(SETTINGS_VAR)) != Some(&want_backend))
        .map(|(builder, _, _, envs)| format!("{builder}: {}", reach(envs, SETTINGS_VAR)))
        .collect();
    assert!(
        wrong_backend.is_empty(),
        "{GUARD}: check 13: {SETTINGS_VAR} must be SET to {SETTINGS_BACKEND:?} on every command, \
         and is not on {wrong_backend:#?}\n\
         Inherited or removed, GIO picks dconf where its module is installed, which reads the \
         user database under XDG_CONFIG_HOME (the smoke home's empty `.config`, check 16) and \
         writes through a `ca.desrt.dconf` service the cage's bus cannot activate, and falls \
         back to memory with a log line where it is not — so the backend becomes a property of \
         the host. It does not decide what GTK renders with: measured on a cage's bus, GTK takes \
         no font or xft value from GSettings, which is why the GTK settings file of checks 14 \
         and 15 exists. Restore \
         `.env(\"{SETTINGS_VAR}\", SMOKE_GSETTINGS_BACKEND)` in `cage_command`, and keep the name \
         off the packaged scrub lists: it is harness isolation, not a devShell export."
    );

    // --- Check 14: GTK's system settings come from the cage's own directory ----
    let mut settings_files: Vec<(&str, PathBuf)> = Vec::new();
    for (builder, dir, _, envs) in &built {
        let config_dirs = match envs.get(OsStr::new(CONFIG_DIRS_VAR)) {
            Some(Some(value)) => Some(PathBuf::from(value)),
            _ => None,
        };
        let file = config_dirs.as_ref().map(|d| d.join(GTK_SETTINGS_FILE));
        let is_file = file
            .as_ref()
            .is_some_and(|f| std::fs::symlink_metadata(f).is_ok_and(|meta| meta.is_file()));
        let in_runtime = config_dirs
            .as_ref()
            .is_some_and(|d| d.is_absolute() && d.parent() == Some(*dir));
        assert!(
            in_runtime && is_file,
            "{GUARD}: check 14: {builder} has {CONFIG_DIRS_VAR} {}, and {GTK_SETTINGS_FILE} under \
             it is {}. It must be SET to ONE absolute directory directly inside {}, the runtime \
             directory the command was built over, holding a regular file at {GTK_SETTINGS_FILE}, \
             as `smoke_gtk_config_dirs` writes it. Inherited, GTK reads the host's system \
             settings (a NixOS /etc/xdg can carry one) and leaves the font and xft settings unset \
             where it has none, which put 27 pixels of glyph residue into the picker smoke's \
             reference band; outside the runtime directory the file outlives the cage and is \
             shared between cages. Restore `.env(\"{CONFIG_DIRS_VAR}\", \
             smoke_gtk_config_dirs(runtime))` in `cage_command`.",
            reach(envs, CONFIG_DIRS_VAR),
            if is_file {
                "a regular file"
            } else {
                "MISSING or not a regular file"
            },
            dir.display()
        );
        settings_files.push((
            builder.as_str(),
            file.expect("check 14 established the file"),
        ));
    }

    // --- Check 15: those settings pin the font and xft keys, and never the dpi --
    for (builder, file) in &settings_files {
        let text = std::fs::read_to_string(file).unwrap_or_else(|e| {
            panic!(
                "{GUARD}: check 15: could not read {builder}'s GTK settings {}: {e}. Check 14 just \
                 found it a regular file.",
                file.display()
            )
        });
        let mut section = None;
        let mut got = std::collections::BTreeMap::new();
        let mut outside = Vec::new();
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = Some(name);
            } else if let Some((key, value)) = line.split_once('=') {
                if section == Some(GTK_SETTINGS_SECTION) {
                    got.insert(key.trim(), value.trim());
                } else {
                    outside.push(line);
                }
            } else {
                outside.push(line);
            }
        }
        let want: std::collections::BTreeMap<&str, &str> = WANT_GTK_SETTINGS.into_iter().collect();
        let verdict = if got.contains_key(GTK_DPI_KEY) {
            "it SETS gtk-xft-dpi, which satisfies the app's own pin and lets every preview smoke \
             pass with that pin deleted from crates/wolf-gnome/src/app.rs"
        } else if !outside.is_empty() {
            "some lines sit outside the [Settings] section, where GTK ignores them"
        } else {
            "its keys or values differ from the pinned set"
        };
        assert!(
            got == want && outside.is_empty(),
            "{GUARD}: check 15: {builder}'s GTK settings {} hold {got:?} under \
             [{GTK_SETTINGS_SECTION}] and {outside:?} outside it: {verdict}. They must be exactly \
             {want:?}, the font and xft settings a portal would otherwise supply, and must NOT \
             set {GTK_DPI_KEY}: the preview smokes are the end-to-end evidence for the app's \
             dpi pin, and only an unset dpi reaches it. File contents:\n{text}",
            file.display()
        );
    }

    // --- Check 16: no user-level GTK settings can override them ----------------
    let wrong_home: Vec<String> = built
        .iter()
        .filter(|(_, _, _, envs)| {
            let home = match envs.get(OsStr::new(HOME_VAR)) {
                Some(Some(value)) => Some(Path::new(value).join(USER_CONFIG_RELATIVE)),
                _ => None,
            };
            let config_home = match envs.get(OsStr::new(CONFIG_HOME_VAR)) {
                Some(Some(value)) => Some(PathBuf::from(value)),
                _ => None,
            };
            home.is_none() || home != config_home
        })
        .map(|(builder, _, _, envs)| {
            format!(
                "{builder}: {CONFIG_HOME_VAR} is {}, {HOME_VAR} is {}",
                reach(envs, CONFIG_HOME_VAR),
                reach(envs, HOME_VAR)
            )
        })
        .collect();
    assert!(
        wrong_home.is_empty(),
        "{GUARD}: check 16: {CONFIG_HOME_VAR} must be SET to the `{USER_CONFIG_RELATIVE}` \
         directory under the {HOME_VAR} the same command sets, and is not on {wrong_home:#?}\n\
         GTK lets a user-level gtk-4.0/settings.ini override the system ones, so an inherited \
         {CONFIG_HOME_VAR} hands a smoke the developer's own GTK settings — a gtk-xft-dpi among \
         them masks the app's pin — and moves where a wolf-config.yaml leak would land away from \
         the directory `single_pane_file_survives_relaunch_under_cage` checks. Restore \
         `.env(\"{CONFIG_HOME_VAR}\", smoke_home(cwd).join(\".config\"))` in `cage_command`."
    );

    if let Some(parent) = cwd.parent() {
        let _ = std::fs::remove_dir_all(parent);
    }
}

/// [`parse_smoke_jobs`] honours `WOLF_SMOKE_JOBS`, and [`CageSlots`] never admits
/// more cages than its limit.
///
/// ## What it closes
///
/// Under `cargo test`, the cage slots are the only thing between the smokes and an
/// oversubscribed host.
/// A semaphore that admits one cage too many passes on an idle machine and stretches
/// every fixed settle on a loaded one, so its failures arrive as scattered flakes in
/// unrelated smokes rather than as a failure naming it. A parse that drops the
/// override, or accepts `0`, either ignores the knob the docs give for serial runs or
/// blocks every smoke forever.
///
/// ## What it checks
///
/// **(a) The parse**, as a table. `(Some("1"), 32)` is `Ok(1)`. `(Some(" 12 "), 32)`
/// is `Ok(12)`, above the cap; falsify with `.min(DEFAULT_SMOKE_JOBS_CAP)` on the
/// override. `(None, 32)` is the value computed from
/// [`DEFAULT_SMOKE_JOBS_CPUS_PER_CAGE`] and [`DEFAULT_SMOKE_JOBS_CAP`], which is
/// also asserted to be the literal `16`, the default measured on that 32-thread host;
/// falsify by re-tuning either constant without the measurement. `(None, 12)` is
/// computed the same way and catches a default that ignores `parallelism` or divides
/// by another number; falsify with `None => Ok(DEFAULT_SMOKE_JOBS_CAP)`. `(None, 1)`
/// and `(None, 3)` are `1`; falsify by removing the clamp's lower bound. `"0"`, `""`,
/// `"x"` and `"-1"` are each an `Err`; falsify by accepting `0`.
///
/// **(b) The bound**, at limits 1 and 3. Six threads contend for one local
/// [`CageSlots`]. Each holder waits, under a deadline, until every thread has arrived
/// and the run is full (or everyone has been admitted), then keeps its slot a moment
/// longer so that a semaphore admitting one more has the time to do it. The most
/// holders ever inside at once must equal the limit exactly. A semaphore that admits
/// fewer than its limit, or never wakes a waiter, fails on a holder's deadline or on
/// the overall one instead.
///
/// ## Timing
///
/// Every blocking wait here ends at a deadline, and every thread that could block in
/// a broken `acquire` is abandoned rather than joined, so a broken semaphore fails
/// loudly instead of hanging the suite; that is why the slots are leaked to
/// `'static`. The extra hold only widens the window for an over-admission: a correct
/// semaphore can never exceed its limit, however long the hold.
///
/// ## What it needs
///
/// No compositor, no [`require_smoke_env`], no global cage slot, no subprocess and no
/// environment: it builds its own [`CageSlots`] and uses only std threads.
#[test]
fn cage_slots_bound_concurrency() {
    use std::sync::{mpsc, Arc};
    use std::time::Instant;

    const GUARD: &str = "cage_slots_bound_concurrency";
    // The host the default was measured on, and the default measured there.
    const MEASUREMENT_HOST_THREADS: usize = 32;
    const EXPECT_DEFAULT_JOBS_ON_MEASUREMENT_HOST: usize = 16;
    // A host between the clamp's two bounds, where the division itself decides.
    const MID_HOST_THREADS: usize = 12;
    // Contenders per bound run: more than either limit, so some always wait.
    const CONTENDERS: usize = 6;
    // Every blocking wait in this guard ends here.
    const DEADLINE: Duration = Duration::from_secs(5);
    // How long a holder keeps its slot once the run is full.
    const OVERADMIT_WINDOW: Duration = Duration::from_millis(100);

    // --- (a) The WOLF_SMOKE_JOBS parse ------------------------------------------
    let default_on_host = (MEASUREMENT_HOST_THREADS / DEFAULT_SMOKE_JOBS_CPUS_PER_CAGE)
        .clamp(1, DEFAULT_SMOKE_JOBS_CAP);
    assert_eq!(
        default_on_host, EXPECT_DEFAULT_JOBS_ON_MEASUREMENT_HOST,
        "{GUARD}: (a) DEFAULT_SMOKE_JOBS_CPUS_PER_CAGE ({DEFAULT_SMOKE_JOBS_CPUS_PER_CAGE}) and \
         DEFAULT_SMOKE_JOBS_CAP ({DEFAULT_SMOKE_JOBS_CAP}) give {default_on_host} cage slots on \
         the {MEASUREMENT_HOST_THREADS}-thread host the default was measured on, but the measured \
         default there is {EXPECT_DEFAULT_JOBS_ON_MEASUREMENT_HOST}. A constant moved without a \
         measurement. If a new measurement moved the default, update this literal together with \
         the table in those constants' doc comment."
    );
    let ok_rows: [(Option<&str>, usize, usize, &str); 6] = [
        (Some("1"), MEASUREMENT_HOST_THREADS, 1, "an explicit 1 is the serial run"),
        (
            Some(" 12 "),
            MEASUREMENT_HOST_THREADS,
            12,
            "an explicit value is trimmed and is NOT capped at DEFAULT_SMOKE_JOBS_CAP: the cap \
             shapes the default only, and capping the override silently refuses a stress run",
        ),
        (
            None,
            MEASUREMENT_HOST_THREADS,
            default_on_host,
            "unset, the default is one cage per DEFAULT_SMOKE_JOBS_CPUS_PER_CAGE threads, capped",
        ),
        (
            None,
            MID_HOST_THREADS,
            (MID_HOST_THREADS / DEFAULT_SMOKE_JOBS_CPUS_PER_CAGE).clamp(1, DEFAULT_SMOKE_JOBS_CAP),
            "the default scales with the host, so one that ignores `parallelism`, or divides it by \
             another number, answers something else here",
        ),
        (
            None,
            1,
            1,
            "a one-thread host still runs one cage: without the clamp's lower bound the default \
             is 0 and every smoke blocks in `acquire` forever",
        ),
        (
            None,
            3,
            (3 / DEFAULT_SMOKE_JOBS_CPUS_PER_CAGE).clamp(1, DEFAULT_SMOKE_JOBS_CAP),
            "a host with fewer threads than one cage's share still runs one cage, for the same \
             reason",
        ),
    ];
    for (raw, parallelism, expected, why) in ok_rows {
        let got = parse_smoke_jobs(raw, parallelism);
        assert_eq!(
            got,
            Ok(expected),
            "{GUARD}: (a) parse_smoke_jobs({raw:?}, {parallelism}) answered {got:?}, expected \
             Ok({expected}): {why}."
        );
    }
    let err_rows: [(&str, &str); 4] = [
        (
            "0",
            "zero slots admit no cage at all, so every smoke would block in `acquire` with no \
             failure ever reported",
        ),
        (
            "",
            "a set-but-empty value is a mistake on the caller's command line, and reading it as \
             unset would run the default the caller was trying to override",
        ),
        ("x", "a typo would silently become the default"),
        ("-1", "a negative count is not a count"),
    ];
    for (raw, why) in err_rows {
        let got = parse_smoke_jobs(Some(raw), MEASUREMENT_HOST_THREADS);
        assert!(
            got.is_err(),
            "{GUARD}: (a) {SMOKE_JOBS_ENV}={raw:?} parsed as {got:?}, where it must be an Err that \
             `smoke_jobs` turns into a panic naming the variable: {why}."
        );
    }

    // --- (b) Never more than `limit` holders at once ----------------------------
    for limit in [1, 3] {
        let slots: &'static CageSlots = Box::leak(Box::new(CageSlots::new()));
        let arrived = Arc::new(AtomicUsize::new(0));
        let entered = Arc::new(AtomicUsize::new(0));
        let inside = Arc::new(AtomicUsize::new(0));
        let most_inside = Arc::new(AtomicUsize::new(0));
        let (done_tx, done_rx) = mpsc::channel::<Result<(), String>>();
        for _ in 0..CONTENDERS {
            let arrived = Arc::clone(&arrived);
            let entered = Arc::clone(&entered);
            let inside = Arc::clone(&inside);
            let most_inside = Arc::clone(&most_inside);
            let done_tx = done_tx.clone();
            std::thread::spawn(move || {
                arrived.fetch_add(1, Ordering::SeqCst);
                let slot = slots.acquire(limit);
                let now = inside.fetch_add(1, Ordering::SeqCst) + 1;
                most_inside.fetch_max(now, Ordering::SeqCst);
                entered.fetch_add(1, Ordering::SeqCst);
                let give_up = Instant::now() + DEADLINE;
                let outcome = loop {
                    let all_arrived = arrived.load(Ordering::SeqCst) == CONTENDERS;
                    let full = inside.load(Ordering::SeqCst) >= limit;
                    let all_admitted = entered.load(Ordering::SeqCst) == CONTENDERS;
                    if all_arrived && (full || all_admitted) {
                        break Ok(());
                    }
                    if Instant::now() >= give_up {
                        break Err(format!(
                            "a holder waited {DEADLINE:?} for the run to fill, with {} inside \
                             against a limit of {limit}, {} of {CONTENDERS} admitted so far and {} \
                             arrived",
                            inside.load(Ordering::SeqCst),
                            entered.load(Ordering::SeqCst),
                            arrived.load(Ordering::SeqCst)
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(1));
                };
                // Keep the slot a moment longer, so a semaphore that admits one more
                // than `limit` has the time to do it while this holder is still in.
                std::thread::sleep(OVERADMIT_WINDOW);
                inside.fetch_sub(1, Ordering::SeqCst);
                drop(slot);
                let _ = done_tx.send(outcome);
            });
        }
        drop(done_tx);

        let give_up = Instant::now() + DEADLINE * 2;
        for finished in 0..CONTENDERS {
            match done_rx.recv_timeout(give_up.saturating_duration_since(Instant::now())) {
                Ok(Ok(())) => {}
                Ok(Err(why)) => panic!(
                    "{GUARD}: (b) at limit {limit}, {why}. The semaphore admits FEWER holders than \
                     its limit, or does not wake a waiter when a slot frees (a release without \
                     `notify_all`). Under the smokes that runs the suite at a fraction of \
                     WOLF_SMOKE_JOBS, or leaves a smoke that never starts."
                ),
                Err(e) => panic!(
                    "{GUARD}: (b) at limit {limit}, only {finished} of {CONTENDERS} contenders \
                     finished within {:?} ({e}); {} were admitted in all and {} are inside now. \
                     The rest are blocked in `acquire` while slots are free: a release that never \
                     notifies, or a wait predicate that never clears. Under the smokes that hangs \
                     the suite with no failure reported.",
                    DEADLINE * 2,
                    entered.load(Ordering::SeqCst),
                    inside.load(Ordering::SeqCst)
                ),
            }
        }
        let most = most_inside.load(Ordering::SeqCst);
        assert_eq!(
            most, limit,
            "{GUARD}: (b) at limit {limit}, {most} holders were inside at once. Above the limit, \
             the semaphore admits one cage too many (`running > limit` where `running >= limit` \
             belongs): every extra cage stretches the others' fixed settles, so the smokes pass on \
             an idle host and flake on a loaded one, and WOLF_SMOKE_JOBS=1 no longer runs them \
             serially. Below it, a holder's deadline would have fired first, so this reading is \
             not reachable."
        );
    }
}

/// [`CAGE_LOG_LINES_ENV`]'s parse and the tail it slices, so a failing smoke prints the
/// cage log the variable asked for.
///
/// ## What it checks
///
/// - **The parse.** Unset is [`CAGE_LOG_TAIL_LINES`]; `"200"` and `" 7 "` are themselves,
///   above and below the default, so an override that is capped or ignored fails; `"all"`
///   is `usize::MAX`. `"0"`, `"-1"` and `"x"` are each an `Err`, and the `Err` names the
///   variable, so the panic in [`cage_log_tail_lines`] says what to fix.
/// - **The tail.** Two lines of three are the last two, and `usize::MAX` of three is all
///   three, so `all` cannot underflow the slice; an empty log is an empty tail.
///
/// Pure: no compositor, no cage slot, no environment, no subprocess.
#[test]
fn cage_log_tail_lines_follow_their_variable() {
    const GUARD: &str = "cage_log_tail_lines_follow_their_variable";

    for (raw, want) in [
        (None, CAGE_LOG_TAIL_LINES),
        (Some("200"), 200),
        (Some(" 7 "), 7),
        (Some("all"), usize::MAX),
    ] {
        let got = parse_cage_log_lines(raw);
        assert_eq!(
            got,
            Ok(want),
            "{GUARD}: parse_cage_log_lines({raw:?}) answered {got:?}, expected Ok({want}). An Err \
             means a usable {CAGE_LOG_LINES_ENV} value is refused, and every smoke would panic as \
             it starts. Another Ok means the value is ignored, capped or mis-trimmed, so a failing \
             smoke prints a tail of a length nobody asked for."
        );
    }
    for raw in ["0", "-1", "x"] {
        let got = parse_cage_log_lines(Some(raw));
        assert!(
            got.as_ref()
                .is_err_and(|why| why.contains(CAGE_LOG_LINES_ENV)),
            "{GUARD}: parse_cage_log_lines(Some({raw:?})) answered {got:?}, expected an Err naming \
             {CAGE_LOG_LINES_ENV}. An Ok means an unusable value is accepted: `0` would print none \
             of a failing smoke's log, and the others would print a tail of some guessed length. \
             An Err without the name leaves the panic it becomes unable to say what to fix."
        );
    }
    for (log, lines, want) in [
        ("a\nb\nc", 2, "b\nc"),
        ("a\nb\nc", usize::MAX, "a\nb\nc"),
        ("", 5, ""),
    ] {
        let got = cage_log_tail(log, lines);
        assert_eq!(
            got, want,
            "{GUARD}: cage_log_tail({log:?}, {lines}) answered {got:?}, expected {want:?}. The \
             first lines instead of the last mean the slice is taken from the wrong end, and the \
             failure output would show a cage's start-up rather than what it did before it \
             failed; a missing line is an off-by-one in the slice's start."
        );
    }
}
