//! Headless-compositor end-to-end smoke tests for the real `wolf-gnome` window.
//!
//! ## What it proves
//!
//! That the built `wolf-gnome` binary launches a real GTK/Adwaita window under a
//! headless Wayland compositor, attaches Neovim, accepts keyboard input, and
//! *actually renders glyphs* — verified by screenshotting the live window and
//! OCR-ing it. Unlike the Tier-1 seam tests (which exercise `gdk_key`/`paint`
//! offscreen), the cage smokes here are the only tests that confirm the whole stack
//! draws a window a human could see.
//!
//! ## What this binary contains
//!
//! This file holds the cage launch: [`CageSlots`], the required tools, each cage's private
//! runtime directory, bus and GTK settings, [`cage_command`] and the scenario exit bands. The
//! rest of the shared harness has modules of its own: `smoke_dirs` for the temp, state, config
//! and shader-cache directories and what is seeded into them, `readiness` for the readiness
//! prelude, `smoke_geometry` for the shared geometry and the measured cell, `pointer_harness`
//! for pointer injection, `capture` for screenshots, capture decoding and OCR, `readbacks` for
//! Neovim readbacks and the frozen saved state, and `cage_guards` for the guards over the cage
//! launch. Each feature's fixtures, scenarios, helpers and smokes live in a module of their own,
//! declared below, and each smoke's own doc states its evidence.
//!
//! Every `*_under_cage` test is a cage smoke: it launches the real binary under `cage`,
//! and it runs in the standard suite. The `preview_dom`, `preview_patch`, `preview_active_range`
//! and `preview_loads` tests, `pane_mode_toggles`'s icon test and `preview_theme`'s control test
//! are the exception: under `cage` they launch one of this binary's `#[ignore]`d payloads instead
//! of the app. Every other test, those payloads aside, is a compositor-free guard, which
//! mechanically enforces an invariant the cage smokes depend on but cannot check
//! themselves: none calls `require_smoke_env`, takes a global cage slot or spawns a
//! subprocess, so they still guard on a machine where the compositor is unavailable.
//!
//! The guards that need something from the environment are named here, and the claim is
//! stated precisely rather than loosely. [`the_column_cap_cannot_bind_at_the_ocr_smokes_geometry`]
//! measures a real cell through [`cell_metrics_for_smoke`], so it needs the devShell's
//! pinned `FONTCONFIG_FILE`. That is not part of the cage toolchain listed below — it is
//! the same font pinning `tests/paint_golden.rs` needs — but it is not nothing, and a run
//! outside the devShell fails it for that reason rather than for the reason its message
//! names. [`every_cage_gets_a_private_runtime_dir_and_no_host_session`] builds real
//! [`cage_command`]s but looks nothing up on `PATH`: it needs only a writable
//! `temp_dir()`, where each command writes its bus configuration.
//!
//! So this target's summary line counts both kinds as `passed`. The `flake.nix` guards
//! are a binary of their own, `tests/flake_exports.rs`, because they read only
//! `flake.nix` and need none of this harness.
//!
//! The `#[ignore]`d PACKAGED smokes of the `packaged` module are NOT in that count. They
//! drive `$out/bin/wolf-gnome` — the artifact `nix build .#wolf-gnome` installs — rather
//! than `CARGO_BIN_EXE_wolf-gnome`, so they need a store path handed to them in
//! `WOLF_PACKAGE_OUT`. `./tools/wolf-package-smoke.sh` supplies it, and so does
//! `./gates.sh` on Linux.
//! An ignored test is not part of the default suite, which is a different thing from a
//! silently-skipped one — their precondition still fails loud. They live in this binary
//! because they launch through [`cage_command`] and hold a [`CAGE_SLOTS`] slot like every
//! other smoke.
//!
//! ## What the smokes read
//!
//! Most smokes OCR a screenshot of the live window, and some OCR a crop of it, where
//! which part of the window draws a term is the claim. A smoke whose claim is a colour or
//! a position decodes its own captures and reads raw pixels, which is the only route this
//! harness has to a claim OCR cannot make: it reads no colour, and it cannot answer
//! "where on the page is this". A smoke whose claim no capture could carry asserts on
//! readbacks the captive Neovim writes about its own state, on bytes on disk, on a frozen
//! copy of the saved window state or on its exit status alone.
//!
//! A smoke that needs two app launches — a relaunch, two configured values, two windows —
//! runs **both inside ONE `cage` instance** (one scenario string, two sequential
//! `"$WOLF_BIN" &` blocks), so it still holds one cage slot and starts one compositor,
//! and the second launch starts only after the first has exited. See
//! `restore::two_windows_two_neovims_and_two_saved_sessions_under_cage` for why a second
//! overlapping process is not an alternative.
//!
//! The pointer smokes additionally run **`wolf-pointer-inject`** inside cage — this repo's
//! own long-lived `zwlr_virtual_pointer_v1` client, see
//! `tools/wolf-pointer-inject/README.md` — started BEFORE the app so the seat already
//! carries `WL_SEAT_CAPABILITY_POINTER` when GTK does its first `wl_seat` roundtrip, and
//! driven over a FIFO with a poll-for-ack protocol. Most of them assert on files the
//! captive Neovim writes about its own state: exact values that no sidebar row and no
//! `:e` toast can satisfy, and that OCR is structurally incapable of answering, as in "did
//! the cursor land at exactly row 12, column 25".
//!
//! ## Readiness before the first input
//!
//! No scenario sends a key, a pointer event or a capture before `wait_ready` returns.
//! [`cage_command`] sets `WOLF_READY_FILE` and prepends [`READINESS_PRELUDE`], whose
//! `wait_ready` polls until the app has written its own pid there — which it does
//! once its launch windows accept keystrokes (`notes/crates-wolf-gnome-src-decisions.md#the-readiness-file`).
//! A launch that never gets there exits 40 after 30 s, and the
//! app's `wolf-ready: waiting on <condition>` stderr lines name the conjunct it was
//! stuck on. No fixed sleep stands in for this, because launch latency grows with
//! load. Before the scenario's first command, the prelude primes the seat with a
//! key-free `wtype ""`: `cage` activates a window at its map only when the seat
//! already has a keyboard, and one mapped before any keyboard receives no key from a
//! later key-free one, or loses the first key of a later typing one.
//!
//! ## When it runs
//!
//! The cage smokes run as part of the STANDARD suite — `cargo test -p
//! wolf-gnome` and `cargo test --workspace` — inside the flake devShell. They are
//! the Linux verification gate's only end-to-end proof that the GTK front-end draws
//! a window a human could see (see `build.md`, "The verification gate").
//!
//! They are deliberately NOT `#[ignore]`d. "They are slow" is not a reason to skip
//! the only real end-to-end test the front-end has; per `CLAUDE.md` a test the
//! suite command does not run is a silently-skipped test.
//!
//! They are, however, the slowest part of the suite: each drives a real
//! compositor. Under `cargo test` they run at most [`smoke_jobs`] at a time, each in a
//! [`CageSlots`] slot and a private runtime directory; `WOLF_SMOKE_JOBS=<n>` overrides the
//! count, and `1` runs them one at a time. Under `cargo nextest run` each smoke is a process of
//! its own, where `.config/nextest.toml`'s [`CAGE_TEST_GROUP`] bounds them instead, and
//! [`require_smoke_env`] fails a smoke run outside that group.
//!
//! ```text
//! nix develop --command cargo test -p wolf-gnome --test smoke_headless
//! ```
//!
//! A single smoke is selected by its module path, as in
//! `-- --exact editor::window_renders_typed_text_under_cage`.
//!
//! ## Requirements of the cage smokes (from the devShell's smoke toolchain)
//!
//! - `cage` (headless wlroots compositor), `dbus-run-session`, `wtype`, `grim`,
//!   `tesseract`, `wlr-randr` and `wolf-pointer-inject` on `PATH`. The last one is NOT an upstream package: it is
//!   built from this repo's own `tools/wolf-pointer-inject/` by `flake.nix`, so
//!   `command -v wolf-pointer-inject` succeeding can only mean the flake provided
//!   it. Only the pointer-driven smokes use it, but it is required
//!   unconditionally — see [`REQUIRED_TOOLS`]. Only the window-resize smokes use
//!   `wlr-randr`, through [`RESIZE_OUTPUT_FRAGMENT`], and it is required unconditionally too.
//! - No D-Bus configuration from the host or the store: [`smoke_bus_config`] writes
//!   each cage's own into its runtime directory.
//! - `WOLF_NVIM_BIN` pointing at the pinned Neovim (same contract as the other
//!   wolf-gnome tests; nvim is never taken from `PATH`).
//! - `WOLF_RG_BIN` pointing at the pinned ripgrep. `WolfCore::start_search` resolves
//!   it from that variable ALONE and never from `PATH`, so an unset one gives the
//!   project-search panel an immediately-complete session with zero matches. See
//!   [`require_smoke_env`], which fails loud rather than letting that surface as an
//!   empty result list.
//!
//! Per project policy every cage smoke FAILS LOUD if any of the above is
//! missing rather than silently skipping, mirroring `common::require_nvim_bin` — a
//! missing precondition means the smoke toolchain was not provisioned, which is a
//! setup bug we want surfaced, not hidden. Now that these tests run by default, that
//! hard fail matters more, not less: a missing tool means the suite was invoked
//! outside the devShell, and softening `require_smoke_env` to a skip would let the
//! gate pass green on an unprovisioned machine while proving nothing. Do not.
//!
//! `preview_new_view::preview_created_after_launch_renders_without_a_portal_under_cage` also
//! runs `dbus-send`, which the devShell's `pkgs.dbus` installs beside
//! `dbus-run-session`, to ask its bus what it can activate. It is not in
//! [`REQUIRED_TOOLS`], because no other smoke runs it; its absence fails that smoke,
//! loudly, with exit 17.
//!
//! `tab_move::a_tab_moves_between_windows_with_its_neovim_under_cage` runs `gdbus`, which
//! the devShell's `pkgs.glib` installs, to activate the app's armed tab-move action over
//! the cage's bus. It is not in [`REQUIRED_TOOLS`], because no other smoke runs it; its
//! absence fails that smoke, loudly, with exit 255.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use cairo::{Context, Format, ImageSurface};
use wolf_core::app_state::{
    Cursor, Layout, Node, Pane, PaneOrientation, PaneRef, ProjectState, Window, WindowState,
};
use wolf_core::config::CONFIG_FILE_NAME;
use wolf_core::preview::coalescer::PREVIEW_TRAILING_DELAY;
use wolf_core::{preferences_dir, state_dir, AppStateStore, CommandMru, RecentDirs};
use wolf_gnome::init_lua::INIT_LUA_ENV;
use wolf_gnome::{CellMetrics, WINDOW_TITLE_FALLBACK};

mod cage_guards;
mod capture;
mod close_pane;
mod close_tab;
mod close_window;
mod compose;
mod config;
mod drawer_divider;
mod edit_in_place_click;
mod edit_in_place_frames;
mod edit_in_place_menu;
mod edit_in_place_page;
mod edit_in_place_patch;
mod edit_in_place_search;
mod edit_in_place_view;
mod edit_in_place_whole;
mod editor;
mod extras;
mod file_open;
mod fixture_guards;
mod font_size;
mod frame_stats;
mod geometry_log;
mod header_bar;
mod ink;
mod lighthouse;
mod new_tab;
mod open_folder;
mod packaged;
mod page_font_scale;
mod pane_drag;
mod pane_mode_toggles;
mod panes;
mod pointer;
mod pointer_harness;
mod preview;
mod preview_active_range;
mod preview_appearance;
mod preview_click;
mod preview_dom;
mod preview_in_flight;
mod preview_link;
mod preview_loads;
mod preview_margins;
mod preview_new_view;
mod preview_other_pane;
mod preview_pager;
mod preview_patch;
mod preview_picker;
mod preview_render;
mod preview_search;
mod preview_theme;
mod preview_trust;
mod readbacks;
mod readiness;
mod recovery;
mod refusals;
mod restore;
mod scrub_lists;
mod search_toggles;
mod session_commands;
mod sessions;
mod sidebar;
mod sidebar_toggles;
mod smoke_dirs;
mod smoke_geometry;
mod split_commands;
mod symbols;
mod tab_bar;
mod tab_move;
mod terminal;
mod terminal_colours;
mod terminal_picker;
mod terminal_terminfo;
mod titlebar;
mod titlebar_tabs;
mod tree_reveal;
mod window_commands;
mod zoom_pane;

use scrub_lists::{PACKAGED_SCRUB_ALWAYS, PACKAGED_SCRUB_FONT_STACK, PACKAGED_SCRUB_GTK_RUNTIME};

// The harness modules' items, so each module's `use super::*` reaches the whole harness.
use capture::*;
use pointer_harness::*;
use readbacks::*;
use readiness::*;
use smoke_dirs::*;
use smoke_geometry::*;

/// The environment variable that sets how many cage smokes run at once. `1` runs
/// them one at a time; unset, [`parse_smoke_jobs`] derives the default.
const SMOKE_JOBS_ENV: &str = "WOLF_SMOKE_JOBS";

/// Host threads per cage in the default job count: unset, [`SMOKE_JOBS_ENV`] is
/// `available_parallelism / DEFAULT_SMOKE_JOBS_CPUS_PER_CAGE`, clamped to
/// `1..=`[`DEFAULT_SMOKE_JOBS_CAP`].
///
/// Each cage runs a compositor, a GTK app with WebKit, a captive Neovim and, after
/// the scenario, `tesseract`, and every scenario waits on fixed settles that load
/// stretches. The per-cage share and the cap come from measurement; the table is in
/// [`DEFAULT_SMOKE_JOBS_CAP`]'s doc.
const DEFAULT_SMOKE_JOBS_CPUS_PER_CAGE: usize = 2;

/// The most cages the default runs at once, whatever the host.
///
/// Measured on the 32-thread development host (AMD Ryzen AI MAX+ 395), full
/// `smoke_headless` runs at each `WOLF_SMOKE_JOBS`, every one `73 passed`:
///
/// | jobs | `finished in` | process user time |
/// | --- | --- | --- |
/// | 1 | 543.2 s | 73.4 s |
/// | 2 | 280.3 s | 67.8 s |
/// | 4 | 137.4 s | 64.9 s |
/// | 8 | 77.1 s, 75.1 s | 65.6 s, 65.1 s |
/// | 12 | 76.0 s, 70.5 s | 65.2 s, 66.1 s |
/// | 16 | 65.2 s, 64.2 s | 66.5 s, 65.4 s |
///
/// The default is the smallest count whose mean of two runs is within about 10 % of
/// the best mean, with no failure: 16 (64.7 s against 73.3 s at 12), so the pair
/// gives 16 on that host. Past 8 the wall time is
/// bounded by the slowest smokes rather than by the slots. The user time is the
/// harness's own reaped children and undercounts the killed apps, so it shows only
/// that the work does not grow with concurrency.
///
/// `.cargo/config.toml`'s `RUST_TEST_THREADS` must be no lower than this cap, or
/// libtest's pool holds the default below it. Under nextest, `.config/nextest.toml`'s
/// [`CAGE_TEST_GROUP`] runs at most this many smokes at once, as [`require_smoke_env`]
/// checks.
const DEFAULT_SMOKE_JOBS_CAP: usize = 16;

/// The cage-slot count for a [`SMOKE_JOBS_ENV`] value `raw` (`None` when unset) on
/// a host with `parallelism` threads.
///
/// An explicit value is trimmed and must be at least 1. It is deliberately not
/// capped: the cap shapes the default only, and a stress run needs to go past it.
/// `0` is an error rather than "the default", because zero slots would block every
/// smoke in [`CageSlots::acquire`] with nothing reported.
///
/// **Gotcha:** the lack of a cap has a practical ceiling. Each running cage takes one
/// X display number for its Xwayland, and wlroots tries only about 33 of them, so a
/// value much above about 30 can leave a cage's Xwayland with no display to start
/// on. 24 is the largest value measured green.
fn parse_smoke_jobs(raw: Option<&str>, parallelism: usize) -> Result<usize, String> {
    let Some(raw) = raw else {
        return Ok(
            (parallelism / DEFAULT_SMOKE_JOBS_CPUS_PER_CAGE).clamp(1, DEFAULT_SMOKE_JOBS_CAP)
        );
    };
    match raw.trim().parse::<usize>() {
        Ok(jobs) if jobs >= 1 => Ok(jobs),
        Ok(_) => Err(format!(
            "{SMOKE_JOBS_ENV}={raw:?} admits no cage at all; it must be at least 1 (1 runs the \
             cage smokes one at a time)"
        )),
        Err(e) => Err(format!(
            "{SMOKE_JOBS_ENV}={raw:?} is not a whole number of cage slots ({e}); unset it for the \
             default, or set 1 to run the cage smokes one at a time"
        )),
    }
}

/// This process's cage-slot count: [`SMOKE_JOBS_ENV`] through [`parse_smoke_jobs`],
/// read once. Panics with the parse error when the variable is set but unusable.
fn smoke_jobs() -> usize {
    static JOBS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *JOBS.get_or_init(|| {
        let raw = match std::env::var(SMOKE_JOBS_ENV) {
            Ok(raw) => Some(raw),
            Err(std::env::VarError::NotPresent) => None,
            Err(e) => panic!("{SMOKE_JOBS_ENV} is unreadable: {e}"),
        };
        let parallelism = std::thread::available_parallelism().map_or(1, usize::from);
        parse_smoke_jobs(raw.as_deref(), parallelism).unwrap_or_else(|e| panic!("{e}"))
    })
}

/// A counting semaphore over the cage smokes.
///
/// **Decisions**
///
/// - It is per process. Two `cargo test` invocations each size their slots for the
///   whole host, so running them at once oversubscribes it; nothing here can bound
///   across them, which is why the docs still say not to overlap runs.
/// - A smoke holds its slot for its whole body, OCR included, because `tesseract`
///   competes for the same cores as the next cage's fixed settles.
/// - Under `cargo test`, concurrency is `min(`[`SMOKE_JOBS_ENV`]`, --test-threads)`:
///   libtest's own thread pool is the outer bound, and a slot only throttles below it.
///   The pool is `RUST_TEST_THREADS` from the root `.cargo/config.toml`, unless
///   `--test-threads` or an exported `RUST_TEST_THREADS` overrides it.
/// - Under `cargo nextest run` every test is a process of its own, so a smoke always
///   finds a slot here, and the [`CAGE_TEST_GROUP`] test group bounds the cages instead.
/// - A poisoned mutex is recovered with `into_inner`, so one panicking smoke does
///   not fail the rest; the counter is only ever changed under the lock.
struct CageSlots {
    /// Holders inside.
    running: std::sync::Mutex<usize>,
    freed: std::sync::Condvar,
}

impl CageSlots {
    const fn new() -> Self {
        Self {
            running: std::sync::Mutex::new(0),
            freed: std::sync::Condvar::new(),
        }
    }

    /// Blocks until fewer than `limit` slots are held, and holds one until the
    /// returned guard drops.
    fn acquire(&self, limit: usize) -> CageSlotGuard<'_> {
        let running = self
            .running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut running = self
            .freed
            .wait_while(running, |running| *running >= limit)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *running += 1;
        CageSlotGuard { slots: self }
    }
}

/// One held slot of a [`CageSlots`]; dropping it frees the slot and wakes every
/// waiter.
struct CageSlotGuard<'a> {
    slots: &'a CageSlots,
}

impl Drop for CageSlotGuard<'_> {
    fn drop(&mut self) {
        let mut running = self
            .slots
            .running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *running -= 1;
        drop(running);
        self.slots.freed.notify_all();
    }
}

/// The cage slots every smoke in this process takes through [`require_smoke_env`].
static CAGE_SLOTS: CageSlots = CageSlots::new();

/// `.config/nextest.toml`'s test group for this binary, which bounds the cage smokes under
/// `cargo nextest run`, where [`CAGE_SLOTS`] bounds one process holding one smoke.
const CAGE_TEST_GROUP: &str = "cage-smokes";

/// The variable nextest sets in every test process to the way it runs tests, unset outside it.
const NEXTEST_EXECUTION_MODE_ENV: &str = "NEXTEST_EXECUTION_MODE";

/// The [`NEXTEST_EXECUTION_MODE_ENV`] value of a run that gives each test a process of its own.
const NEXTEST_PROCESS_PER_TEST: &str = "process-per-test";

/// The variable nextest sets to the test group a test runs in, `@global` outside any.
const NEXTEST_TEST_GROUP_ENV: &str = "NEXTEST_TEST_GROUP";

/// The variable nextest sets to the test's slot in its group: the smallest free one, from 0
/// and below the group's `max-threads`, so slot `n` means at least `n` other smokes of the
/// group are running (nextest's glossary, "Slot numbers").
const NEXTEST_TEST_GROUP_SLOT_ENV: &str = "NEXTEST_TEST_GROUP_SLOT";

/// Under nextest, panics unless this smoke runs in [`CAGE_TEST_GROUP`] at a slot below
/// [`DEFAULT_SMOKE_JOBS_CAP`]; outside nextest it does nothing.
///
/// A smoke outside the group fails rather than skips, because no bound at all holds its cage
/// there. The slot is checked against [`DEFAULT_SMOKE_JOBS_CAP`] and not [`smoke_jobs`],
/// because the group's size is fixed whatever the host, where [`smoke_jobs`] follows the
/// host's threads.
fn require_nextest_cage_group() {
    match std::env::var(NEXTEST_EXECUTION_MODE_ENV) {
        Err(std::env::VarError::NotPresent) => return,
        Ok(mode) if mode == NEXTEST_PROCESS_PER_TEST => {}
        Ok(mode) => panic!(
            "wolf-gnome headless smoke test: {NEXTEST_EXECUTION_MODE_ENV} is {mode:?}, neither \
             unset nor {NEXTEST_PROCESS_PER_TEST:?}: in a mode whose smokes may share a process, \
             the harness cannot tell whether the test group or CAGE_SLOTS bounds the cages"
        ),
        Err(std::env::VarError::NotUnicode(raw)) => panic!(
            "wolf-gnome headless smoke test: {NEXTEST_EXECUTION_MODE_ENV} is {raw:?}, not \
             Unicode: the harness cannot tell which runner started it, so it cannot tell what \
             bounds the cages"
        ),
    }

    let group = std::env::var(NEXTEST_TEST_GROUP_ENV).unwrap_or_else(|e| {
        panic!(
            "wolf-gnome headless smoke test: nextest runs this smoke but {NEXTEST_TEST_GROUP_ENV} \
             is not readable ({e}), so whether the {CAGE_TEST_GROUP:?} group bounds its cage \
             cannot be checked"
        )
    });
    assert!(
        group == CAGE_TEST_GROUP,
        "wolf-gnome headless smoke test: nextest runs this smoke in test group {group:?}, not \
         {CAGE_TEST_GROUP:?}. CAGE_SLOTS bounds one process, which under nextest holds this smoke \
         alone, so outside that group nothing bounds the cages running at once. \
         `.config/nextest.toml`'s override must put the binary `wolf-gnome::smoke_headless` in \
         the {CAGE_TEST_GROUP:?} group"
    );

    let raw_slot = std::env::var(NEXTEST_TEST_GROUP_SLOT_ENV).unwrap_or_else(|e| {
        panic!(
            "wolf-gnome headless smoke test: nextest runs this smoke in {group:?} but \
             {NEXTEST_TEST_GROUP_SLOT_ENV} is not readable ({e}), so how many cages run beside it \
             cannot be checked"
        )
    });
    let slot = raw_slot.trim().parse::<usize>().unwrap_or_else(|e| {
        panic!(
            "wolf-gnome headless smoke test: {NEXTEST_TEST_GROUP_SLOT_ENV} is {raw_slot:?}, not a \
             slot number ({e}), so how many cages run beside this one cannot be checked"
        )
    });
    assert!(
        slot < DEFAULT_SMOKE_JOBS_CAP,
        "wolf-gnome headless smoke test: this smoke drew slot {slot} of the {CAGE_TEST_GROUP:?} \
         group, counted from 0, against a DEFAULT_SMOKE_JOBS_CAP of {DEFAULT_SMOKE_JOBS_CAP}: \
         at least {} cages ran at once, more than the measured cap, so the group's \
         `max-threads` in `.config/nextest.toml` is above it",
        slot + 1
    );
}

/// External binaries the scenario shells out to. All come from the flake's
/// smoke toolchain; absence means the devShell was not entered.
///
/// `wolf-pointer-inject` is the odd one out and deliberately so: it is not an
/// upstream nixpkgs package but THIS REPO'S OWN tool, built from
/// `tools/wolf-pointer-inject/` by `flake.nix`'s `wolfPointerInject` derivation and
/// put on the devShell `PATH`. The name is repo-namespaced precisely so that
/// `command -v wolf-pointer-inject` succeeding can only mean the flake provided it —
/// a bare `pointer-inject` could be shadowed by something on the host. It is
/// required unconditionally, not just by the pointer-driven smokes: a devShell missing
/// it is an unprovisioned devShell, and the project policy is to fail loud rather
/// than let the gate pass green while proving less than it claims.
///
/// `wlr-randr` is required unconditionally for the same reason, though only the
/// window-resize smokes run it, through [`RESIZE_OUTPUT_FRAGMENT`].
const REQUIRED_TOOLS: [&str; 7] = [
    "cage",
    "dbus-run-session",
    "wtype",
    "grim",
    "tesseract",
    "wlr-randr",
    "wolf-pointer-inject",
];

/// Confirms `tool` resolves on `PATH` (via `command -v`). Returns true if found.
fn tool_on_path(tool: &str) -> bool {
    Command::new("sh")
        .arg("-c")
        .arg(format!("command -v {tool} >/dev/null 2>&1"))
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Under `cargo nextest run`, first checks through [`require_nextest_cage_group`] that
/// [`CAGE_TEST_GROUP`] bounds this smoke's cage, at a slot below [`DEFAULT_SMOKE_JOBS_CAP`].
///
/// Takes one of this process's [`CAGE_SLOTS`] (blocking until one is free), then
/// panics with an actionable message unless every smoke precondition holds: the seven
/// [`REQUIRED_TOOLS`] are on `PATH`, and `WOLF_NVIM_BIN` and `WOLF_RG_BIN`
/// are set. Returns the smoke's [`CageRuntime`]: its slot plus a fresh private runtime
/// directory, which every capture and readback path is joined onto and which
/// [`cage_command`] hands the cage as `XDG_RUNTIME_DIR`.
///
/// Bind the result to a named variable for the whole body; `let _ =` drops it at
/// once, freeing the slot and deleting the directory.
///
/// Both binary variables are checked here, for every smoke, rather than only in the
/// smokes that need them. `cage_command` inherits this process's environment, so a
/// variable missing here is a variable the app under test will not have either, and
/// the failure it produces there is silent: `WolfCore::start_search` does not
/// panic and does not block on an unset `WOLF_RG_BIN` — it hands back a session that
/// is already complete with zero matches. Checking unconditionally is what turns
/// "the result list stayed empty" into "the devShell was not entered".
fn require_smoke_env() -> CageRuntime<'static> {
    require_nextest_cage_group();
    let slot = CAGE_SLOTS.acquire(smoke_jobs());

    let missing: Vec<&str> = REQUIRED_TOOLS
        .iter()
        .copied()
        .filter(|t| !tool_on_path(t))
        .collect();
    assert!(
        missing.is_empty(),
        "wolf-gnome headless smoke test: missing required tool(s) {missing:?} on PATH. \
         These are provided by the flake devShell smoke toolchain (cage, dbus-run-session, \
         wtype, grim, tesseract, wlr-randr, wolf-pointer-inject). Run via `nix develop --command cargo test -p \
         wolf-gnome`. Note that `wolf-pointer-inject` is built from this repo's own \
         `tools/wolf-pointer-inject/` by flake.nix, NOT from nixpkgs — if it alone is \
         missing, the devShell is stale, so re-enter `nix develop`."
    );

    match std::env::var("WOLF_NVIM_BIN") {
        Ok(v) if !v.trim().is_empty() => {}
        _ => panic!(
            "wolf-gnome headless smoke test: WOLF_NVIM_BIN is not set (or empty). It must \
             point at the pinned Neovim binary exported by the flake devShell; nvim is NOT \
             taken from PATH."
        ),
    }

    match std::env::var("WOLF_RG_BIN") {
        Ok(v) if !v.trim().is_empty() => {}
        _ => panic!(
            "wolf-gnome headless smoke test: WOLF_RG_BIN is not set (or empty). It must point \
             at the pinned ripgrep binary exported by the flake devShell; rg is NOT taken from \
             PATH. This is a LOUD failure rather than a skip because the alternative is silent: \
             `WolfCore::start_search` resolves that variable alone and, when it is unset, \
             returns an ALREADY-COMPLETE session carrying zero matches and the error \
             \"WOLF_RG_BIN unset\". `search_panel_streams_results_and_opens_the_match_under_cage` \
             would then find an empty panel and fail on its first sidebar assertion, pointing at \
             the panel when the real cause is an unprovisioned shell. Run via `nix develop \
             --command cargo test -p wolf-gnome`."
        ),
    }

    CageRuntime::fresh(slot)
}

/// The input-method module every smoke's app is launched with, pinned rather than
/// inherited.
///
/// ## Why a pin, and why it is not tidiness
///
/// `gtk::IMMulticontext` selects its slave from `GtkSettings:gtk-im-module`, which
/// GTK initializes from the `GTK_IM_MODULE` environment variable, and
/// [`cage_command`] inherits the developer's environment wholesale. On the
/// development host that variable reads `ibus`, the GTK 4 ibus module is not
/// installed, and GTK falls back to its built-in simple context — which is exactly
/// the context every input-method measurement was taken against.
/// That fallback is a property of THAT HOST, not of this harness.
///
/// The variable decides which context every smoke's typing goes through — and that
/// is ALL typing, not only accents, since the context filters plain printables with
/// no sequence pending. On a host
/// that does have the GTK 4 ibus module — a different NixOS configuration, or a
/// future flake that pulls ibus in for some other reason — the entire suite's typing
/// would silently reroute through an engine that cannot reach its daemon, because
/// the only bus a cage has is its own private one from `dbus-run-session`, where no
/// engine runs. **The attached context is
/// what makes the smokes' typing host-dependent at all, and this pin is what takes
/// that back.**
///
/// ## Why this value rather than removing the variable
///
/// Removing it lets GTK apply its own default selection, which on Wayland consults
/// the compositor for `zwp_text_input_manager_v3` — a `cage`/wlroots-dependent
/// branch that would make the choice depend on the compositor build rather than on
/// anything this repository pins. `gtk-im-context-simple` names the same context on
/// every host and every compositor.
///
/// ## What the pin does NOT buy
///
/// It makes no smoke evidence about any OUT-OF-PROCESS input method. None can be:
/// the flake ships no input-method engine and no GTK 4 ibus module, so nothing on a
/// cage's private bus could serve one. The pin
/// documents that constraint instead of leaving it to the ambient environment, and
/// `ctrl_shift_s_saves_the_focused_buffer_to_disk_under_cage`'s
/// `GDK_DEBUG` note is the same species of per-smoke isolation.
const SMOKE_GTK_IM_MODULE: &str = "gtk-im-context-simple";

/// Declares each scenario's band of exit codes as a `const`, and lists them all in
/// [`EXIT_BANDS`] for [`exit_bands_do_not_overlap`].
macro_rules! exit_bands {
    ($($(#[$doc:meta])* $name:ident = $band:expr;)+) => {
        $($(#[$doc])* const $name: std::ops::RangeInclusive<i32> = $band;)+
        /// Every band above, by name, for `exit_bands_do_not_overlap`.
        const EXIT_BANDS: &[(&str, std::ops::RangeInclusive<i32>)] =
            &[$((stringify!($name), $name)),+];
    };
}

exit_bands! {
    /// The exit codes `new_tab::NEW_TAB_BODY` adds to [`POINTER_PREAMBLE`]'s.
    NT_EXITS = 21..=28;
    /// The exit codes of `window_commands::WC_SCENARIO`, past its 11 and 40.
    WC_EXITS = 33..=39;
    /// The exit codes of `editor::OV_SCENARIO`, past its 11 and 40 and `quit_app`'s 241 and 242.
    OV_EXITS = 61..=63;
    /// The exit codes of `editor::SAVEPIN_SCENARIO`, past its 11 and 40.
    SAVEPIN_EXITS = 64..=65;
    /// The exit codes of `editor::OVSC_SCENARIO`, past its 11 and 40 and `quit_app`'s 241 and
    /// 242.
    OVSC_EXITS = 66..=68;
    /// The exit codes `drawer_divider::DRAWER_DIVIDER_BODY` adds to [`POINTER_PREAMBLE`]'s
    /// 11-15 and 40.
    DD_EXITS = 71..=81;
    /// The exit codes of `zoom_pane::ZOOM_LAYOUT`'s readbacks, which the Zoom Pane bodies run
    /// before their own codes.
    ZP_LAYOUT_EXITS = 82..=85;
    /// The exit codes `zoom_pane::ZOOM_PANE_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40,
    /// past [`ZP_LAYOUT_EXITS`].
    ZP_EXITS = 86..=95;
    /// The exit code of `sidebar::STOP_SEARCH_SCENARIO`, past its 11 and 40.
    ES_EXITS = 96..=96;
    /// The exit codes `zoom_pane::ZOOM_RESIZE_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40,
    /// past [`ZP_LAYOUT_EXITS`]; [`RESIZE_OUTPUT_FRAGMENT`]'s two are 108 and 109.
    ZP_RESIZE_EXITS = 102..=109;
    /// The exit codes `extras::CV_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40.
    CV_EXITS = 110..=119;
    /// The exit codes `extras::PS_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40.
    PS_EXITS = 120..=129;
    /// The exit codes `extras::TH_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40, up to its
    /// reap; its freeze's is [`TH_LATE_EXITS`].
    TH_EXITS = 177..=179;
    /// The exit code of `extras::TH_BODY`'s freeze, below [`HT_EXITS`], since the codes after
    /// [`TH_EXITS`] are taken.
    TH_LATE_EXITS = 169..=169;
    /// The exit codes `extras::SB_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40.
    SB_EXITS = 133..=133;
    /// The exit codes of `extras::DZ_SCENARIO`, past its 11 and 40.
    DZ_EXITS = 134..=139;
    /// The exit codes `drawer_divider::TAB_SHARES_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15
    /// and 40.
    DD_TAB_SHARES_EXITS = 140..=149;
    /// The exit codes `preview_margins::PM_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40.
    PM_EXITS = 150..=153;
    /// The exit codes of `extras::RV_SCENARIO`, past its 40 and `quit_app`'s 241 and 242.
    RV_EXITS = 154..=155;
    /// The exit codes `extras::HB_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40, up to its
    /// Alt+Left; the rest are [`HB_LATE_EXITS`].
    HB_EXITS = 97..=101;
    /// The exit codes of `extras::HB_BODY` from its Alt+Left on, past [`PS_EXITS`], since
    /// [`HB_EXITS`] fills the codes between [`ES_EXITS`] and [`ZP_RESIZE_EXITS`].
    HB_LATE_EXITS = 130..=132;
    /// The exit codes `preview_trust::PT_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40.
    PT_EXITS = 156..=157;
    /// The exit code `preview_trust::LR_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40.
    LR_EXITS = 158..=158;
    /// The exit code `refusals::RF_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40.
    RF_EXITS = 159..=159;
    /// The exit codes `tab_bar::TAB_BAR_BODY` adds to [`POINTER_PREAMBLE`]'s.
    TB_EXITS = 160..=163;
    /// The exit codes `close_tab::CLOSE_TAB_BATCH_BODY` adds to [`POINTER_PREAMBLE`]'s.
    CTB_EXITS = 164..=168;
    /// The exit codes of `close_tab::CLOSE_TAB_BATCH_BODY`'s trigger, past [`THEME_EXITS`], since
    /// the codes after [`CTB_EXITS`] are taken.
    CTB_SYNC_EXITS = 31..=32;
    /// The exit codes `titlebar_tabs::HT_BODY` and `titlebar_tabs::HN_BODY` add to
    /// [`POINTER_PREAMBLE`]'s.
    HT_EXITS = 170..=175;
    /// The exit codes `close_tab::CLOSE_TAB_BODY` adds to [`POINTER_PREAMBLE`]'s.
    CT_EXITS = 180..=189;
    /// The exit codes `close_pane::CLOSE_PANE_BODY` adds to [`POINTER_PREAMBLE`]'s.
    CP_EXITS = 190..=199;
    /// The exit codes `close_window::CLOSE_WINDOW_BODY` adds to [`POINTER_PREAMBLE`]'s.
    CW_EXITS = 200..=209;
    /// The exit codes `close_window::QUIT_BODY` adds to [`POINTER_PREAMBLE`]'s.
    Q_EXITS = 210..=219;
    /// The exit codes `close_tab::CLOSE_TAB_NO_ANSWER_BODY` adds to [`POINTER_PREAMBLE`]'s.
    CTN_EXITS = 220..=223;
    /// The exit code of `close_tab::CLOSE_TAB_NO_ANSWER_BODY`'s swap readback, past
    /// [`DD_RESIZE_EXITS`], since the codes after [`CTN_EXITS`] are taken.
    CTN_SWAP_EXITS = 231..=231;
    /// The exit codes `drawer_divider::DRAWER_RESIZE_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15
    /// and 40, [`RESIZE_OUTPUT_FRAGMENT`]'s two included.
    DD_RESIZE_EXITS = 224..=230;
    /// The exit codes of `tab_move::TM_BODY`, past the prelude's 40 and `quit_app`'s 241 and
    /// 242.
    TM_EXITS = 243..=255;
    /// The exit code of `tab_move::TM_BODY`'s window count, below `quit_app`'s 241 and 242,
    /// since [`TM_EXITS`] fills the codes above them.
    TM_WINDOW_EXITS = 240..=240;
    /// The exit codes of `terminal_picker::TPK_SCENARIO`, past its 11 and 40.
    TPK_EXITS = 232..=239;
    /// The exit code of `terminal_picker::TPK_SCENARIO`'s last liveness check, below
    /// [`CT_EXITS`], since [`TPK_EXITS`] fills the codes between [`CTN_SWAP_EXITS`] and
    /// [`TM_WINDOW_EXITS`].
    TPK_KILL_EXITS = 176..=176;
    /// The exit codes of `sessions::SS_SCENARIO` up to run 2's readback, beside the prelude's 40.
    SS_EXITS = 3..=10;
    /// The exit codes of `sessions::SS_SCENARIO` from its `:qa!` on, since the codes after
    /// [`SS_EXITS`] are taken.
    SS_LATE_EXITS = 57..=59;
    /// The exit code of `session_commands::SC_SCENARIO`'s wait for the new window's Neovim,
    /// past its 11 and 40 and `quit_app`'s 241 and 242.
    SC_EXITS = 60..=60;
    /// The exit codes of `packaged::packaged_terminfo_scenario`'s second leg, past its first
    /// leg's 11, 31 and 40.
    PK_TI_EXITS = 41..=44;
    /// The exit codes `pane_drag::PDA_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40.
    PDA_EXITS = 45..=52;
    /// The exit codes `pane_drag::PDB_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40, up to
    /// its click's release; the rest are [`PDB_HOLD_EXITS`].
    PDB_EXITS = 53..=56;
    /// The exit codes of `pane_drag::PDB_BODY`'s `wtype` holding Ctrl+Alt, below
    /// [`DD_EXITS`], since [`PDB_EXITS`] fills the codes up to [`SS_LATE_EXITS`].
    PDB_HOLD_EXITS = 69..=70;
    /// The exit codes `preview_theme`'s bodies add to [`POINTER_PREAMBLE`]'s 11-15 and 40, past
    /// `page_script`'s 16, which [`SLA_EXITS`] holds.
    THEME_EXITS = 29..=30;
    /// The exit codes of `preview_in_flight::IF_BODY`, past its 11 and 40.
    IF_EXITS = 16..=17;
    /// The exit codes `preview_in_flight::IF_SCROLL_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15
    /// and 40, past `quit_app`'s 241 and 242.
    IF_SCROLL_EXITS = 18..=19;
    /// The exit codes `edit_in_place_page::EP_B_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40.
    EP_B_EXITS = 45..=50;
    /// The exit codes `edit_in_place_page::EP_A_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40.
    EP_A_EXITS = 69..=70;
    /// The exit codes `edit_in_place_frames::FA_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and
    /// 40.
    FA_EXITS = 51..=54;
    /// The exit codes `edit_in_place_frames::FB_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and
    /// 40.
    FB_EXITS = 55..=56;
    /// The exit codes `edit_in_place_frames::FC_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and
    /// 40, between [`TPK_KILL_EXITS`] and [`CT_EXITS`].
    FC_EXITS = 177..=179;
    /// The exit codes `edit_in_place_frames::FE_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and
    /// 40, [`FC_EXITS`]'s, which its file's scenarios share.
    FE_EXITS = 177..=179;
    /// The exit code `edit_in_place_frames::FD_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40,
    /// between [`CTB_EXITS`] and [`HT_EXITS`].
    FD_EXITS = 169..=169;
    /// The exit code `edit_in_place_menu::EM_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40.
    EM_EXITS = 29..=29;
    /// The exit codes `edit_in_place_view::SLA_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40,
    /// up to its F1 readback; the rest are [`SLA_LATE_EXITS`].
    SLA_EXITS = 16..=20;
    /// The exit codes of `edit_in_place_view::SLA_BODY` from its W0 readback on, below
    /// [`WC_EXITS`], since [`SLA_EXITS`] fills the codes between the preamble's and [`NT_EXITS`].
    SLA_LATE_EXITS = 30..=31;
    /// The exit code `edit_in_place_view::SLB_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40,
    /// `quit_app`'s 241 and 242 and `page_script`'s 16, which [`SLA_EXITS`] holds.
    SLB_EXITS = 32..=32;
    /// The exit codes `preview_pager::PG_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40,
    /// over [`CT_EXITS`] and [`CP_EXITS`].
    PG_EXITS = 180..=195;
    /// The exit codes `preview_pager::PW_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40, over
    /// [`CW_EXITS`].
    PW_EXITS = 200..=203;
    /// The exit codes `preview::BD_BODY` adds to [`POINTER_PREAMBLE`]'s 11-15 and 40, over
    /// [`Q_EXITS`].
    BD_EXITS = 210..=213;
    /// The exit codes `preview_search::QG1_BODY` and `preview_search::QG2_BODY` add to
    /// [`POINTER_PREAMBLE`]'s 11-15 and 40, over [`Q_EXITS`] past [`BD_EXITS`].
    QG_EXITS = 214..=216;
}

/// The pairs of [`EXIT_BANDS`], by name, that share exit codes.
///
/// The 8-bit exit status has no free code left for either band of a pair, outside every band
/// and the codes the preambles and `quit_app` share, so no renumbering can part them. A smoke
/// reads its scenario's exit only against its own band, so a shared code is
/// ambiguous only in a failure message that spells both bands out.
const SHARED_EXIT_BANDS: &[(&str, &str)] = &[
    ("CTB_SYNC_EXITS", "SLA_LATE_EXITS"),
    ("CTB_SYNC_EXITS", "SLB_EXITS"),
    ("THEME_EXITS", "EM_EXITS"),
    ("THEME_EXITS", "SLA_LATE_EXITS"),
    ("PDB_HOLD_EXITS", "EP_A_EXITS"),
    ("PDA_EXITS", "EP_B_EXITS"),
    ("PDA_EXITS", "FA_EXITS"),
    ("PDB_EXITS", "FA_EXITS"),
    ("PDB_EXITS", "FB_EXITS"),
    ("TH_EXITS", "FC_EXITS"),
    ("TH_EXITS", "FE_EXITS"),
    ("FC_EXITS", "FE_EXITS"),
    ("TH_LATE_EXITS", "FD_EXITS"),
    ("IF_EXITS", "SLA_EXITS"),
    ("IF_SCROLL_EXITS", "SLA_EXITS"),
    ("PG_EXITS", "CT_EXITS"),
    ("PG_EXITS", "CP_EXITS"),
    ("PW_EXITS", "CW_EXITS"),
    ("BD_EXITS", "Q_EXITS"),
    ("QG_EXITS", "Q_EXITS"),
];

/// No two scenario exit bands share a code but the pairs [`SHARED_EXIT_BANDS`] names, so an
/// exit code names one scenario's leg among the bands its smoke reads.
///
/// A smoke reads its scenario's exit through its band: a code inside it is a leg that failed,
/// and a code outside it is the harness's. Two bands sharing a code make that code ambiguous
/// in every failure message that spells either band out. Every pair [`SHARED_EXIT_BANDS`]
/// names must be two bands of [`EXIT_BANDS`] that share a code, so that the list cannot outlive
/// the overlap it admits.
#[test]
fn exit_bands_do_not_overlap() {
    assert!(
        EXIT_BANDS.len() >= 2,
        "EXIT_BANDS lists {} band(s), so there is no pair to compare and this guard checks \
         nothing. The `exit_bands!` invocation in main.rs lost its entries, or the macro stopped \
         listing them.",
        EXIT_BANDS.len()
    );
    for (name, band) in EXIT_BANDS {
        assert!(
            band.start() <= band.end(),
            "{name} = {band:?} is empty: its start is past its end, so it contains no code and \
             no overlap check can see it. Write the band as start..=end."
        );
    }
    let band = |name: &str| EXIT_BANDS.iter().find(|(n, _)| *n == name).map(|(_, b)| b);
    let overlap = |a: &std::ops::RangeInclusive<i32>, b: &std::ops::RangeInclusive<i32>| {
        a.start() <= b.end() && b.start() <= a.end()
    };
    for &(a_name, b_name) in SHARED_EXIT_BANDS {
        let (a, b) = (band(a_name), band(b_name));
        assert!(
            a.zip(b).is_some_and(|(a, b)| overlap(a, b)),
            "SHARED_EXIT_BANDS lists {a_name} with {b_name}, which must be two bands of \
             EXIT_BANDS sharing a code; {a_name} is {a:?} and {b_name} is {b:?}, `None` being a \
             name EXIT_BANDS lacks. Remove the pair from SHARED_EXIT_BANDS, or rename it to the \
             bands that share."
        );
    }
    for (i, (a_name, a)) in EXIT_BANDS.iter().enumerate() {
        for (b_name, b) in &EXIT_BANDS[i + 1..] {
            let listed = SHARED_EXIT_BANDS
                .iter()
                .any(|&pair| pair == (*a_name, *b_name) || pair == (*b_name, *a_name));
            assert!(
                listed || !overlap(a, b),
                "{a_name} = {a:?} and {b_name} = {b:?} share exit codes, and SHARED_EXIT_BANDS \
                 lists no such pair, so a failure message cannot say which scenario's leg a \
                 shared code came from. Pick a free band for one of them in main.rs's \
                 `exit_bands!` table and renumber its scenario."
            );
        }
    }
}

/// Distinguishes the runtime directories of one test process's cages.
static SMOKE_RUNTIME_SEQ: AtomicUsize = AtomicUsize::new(0);

/// The fixed leading part of every [`CageRuntime`] directory's name; the rest is the
/// process id and [`SMOKE_RUNTIME_SEQ`]. It deliberately does not start with
/// [`TEMP_CWD_PREFIX`].
const RUNTIME_DIR_PREFIX: &str = "wolf-smoke-rt-";

/// The longest [`CageRuntime`] directory path, in bytes.
///
/// Every socket a cage's tree makes under `XDG_RUNTIME_DIR` must fit a 108-byte
/// `sun_path` (107 bytes plus the NUL). The longest measured under live cages,
/// sampled every second across full runs at 1 to 16 jobs, is WebKit's
/// `webkitgtk/a11y-proxy-XXXXXX`, 27 bytes past the directory; this leaves that plus
/// its separator and an 8-byte margin. Under `nix develop` the directory is 45–46
/// bytes.
const RUNTIME_DIR_MAX_BYTES: usize = 71;

/// The app's `WOLF_READY_FILE`, inside its cage's runtime directory.
const READY_FILE_NAME: &str = "wolf-ready";

/// Where [`cage_command`] sends the cage's stdout and stderr, inside its runtime
/// directory: the scenario's own diagnostics, the app's `wolf-ready:` lines and the
/// compositor's log.
const CAGE_LOG_NAME: &str = "cage.log";

/// How much of [`CAGE_LOG_NAME`] a failing smoke prints when [`CAGE_LOG_LINES_ENV`] is
/// unset.
const CAGE_LOG_TAIL_LINES: usize = 80;

/// The environment variable that overrides [`CAGE_LOG_TAIL_LINES`] for diagnosis: a
/// whole number of lines of at least 1, or `all`. [`parse_cage_log_lines`] reads it.
const CAGE_LOG_LINES_ENV: &str = "WOLF_SMOKE_CAGE_LOG_LINES";

/// The cage-log tail length for a [`CAGE_LOG_LINES_ENV`] value `raw` (`None` when
/// unset): [`CAGE_LOG_TAIL_LINES`] unset, `usize::MAX` for a trimmed `all`, and a
/// trimmed whole number of at least 1 as itself.
///
/// `0` is an error rather than "print nothing", as in [`parse_smoke_jobs`]: a failing
/// smoke that printed no log line would look like one whose cage wrote none.
fn parse_cage_log_lines(raw: Option<&str>) -> Result<usize, String> {
    let Some(raw) = raw else {
        return Ok(CAGE_LOG_TAIL_LINES);
    };
    let trimmed = raw.trim();
    if trimmed == "all" {
        return Ok(usize::MAX);
    }
    match trimmed.parse::<usize>() {
        Ok(lines) if lines >= 1 => Ok(lines),
        Ok(_) => Err(format!(
            "{CAGE_LOG_LINES_ENV}={raw:?} would print none of a failing smoke's cage log; it \
             must be a whole number of at least 1, or `all` (unset, it is \
             {CAGE_LOG_TAIL_LINES})"
        )),
        Err(e) => Err(format!(
            "{CAGE_LOG_LINES_ENV}={raw:?} is not a number of lines ({e}); it must be a whole \
             number of at least 1, or `all` (unset, it is {CAGE_LOG_TAIL_LINES})"
        )),
    }
}

/// This process's cage-log tail length: [`CAGE_LOG_LINES_ENV`] through
/// [`parse_cage_log_lines`], read once. Panics with the parse error when the variable
/// is set but unusable.
fn cage_log_tail_lines() -> usize {
    static LINES: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *LINES.get_or_init(|| {
        let raw = match std::env::var(CAGE_LOG_LINES_ENV) {
            Ok(raw) => Some(raw),
            Err(std::env::VarError::NotPresent) => None,
            Err(e) => panic!("{CAGE_LOG_LINES_ENV} is unreadable: {e}"),
        };
        parse_cage_log_lines(raw.as_deref()).unwrap_or_else(|e| panic!("{e}"))
    })
}

/// The last `lines` lines of `log`, joined by `\n`; all of them when it has fewer.
fn cage_log_tail(log: &str, lines: usize) -> String {
    let all: Vec<&str> = log.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// One smoke's cage slot plus the private `XDG_RUNTIME_DIR` its cage runs in.
///
/// It dereferences to that directory, which also holds the smoke's captures,
/// readbacks, ready file and [`CAGE_LOG_NAME`].
///
/// **Decisions**
///
/// - A fresh mode-0700 directory per cage, created non-recursively so a name
///   collision fails at construction. It separates each cage's Wayland socket,
///   WebKit proxy sockets and runtime files; shared, two cages contend for one
///   Wayland socket.
/// - What blocks a launch from handing off to the developer's running `wolf-gnome`
///   is [`cage_command`]'s `dbus-run-session`, not this directory. Measured with an
///   `org.wolf.Wolf` owner live on `$XDG_RUNTIME_DIR/bus`: without the
///   `XDG_RUNTIME_DIR` line the window smoke stays green and nothing reaches that
///   bus; without the wrapper as well the launch hands off to the owner and exits 11.
///   The directory is defence in depth: it holds no `bus`, so should the wrapper go,
///   GIO's `$XDG_RUNTIME_DIR/bus` fallback finds nothing to hand off to.
/// - Under `temp_dir()`, not beside the cwd: the typed-`:cd` smoke re-roots the
///   sidebar to the cwd's parent, where a directory appearing mid-run is drawn.
/// - Removed on drop when the smoke passed, which bounds the footprint of a full
///   run; kept when it panicked, with its path and the tail of [`CAGE_LOG_NAME`]
///   printed into the failure output, [`CAGE_LOG_LINES_ENV`] setting its length.
/// - With `wolf_gnome::window::GEOMETRY_LOG_ENV` on in the test process, which every
///   cage's app inherits, drop prints the log's geometry lines whether the smoke passed
///   or failed, before the directory goes.
/// - [`cage_command`] takes it by reference, so no cage can be spawned without both
///   a slot and a private directory.
///
/// **Gotcha:** bind it to a named variable for the whole body. `let _ =` drops it at
/// once, freeing the slot and deleting the directory under the running cage.
struct CageRuntime<'a> {
    dir: PathBuf,
    /// [`cage_log_tail_lines`], read at construction so `Drop` never parses.
    log_tail_lines: usize,
    /// Whether this process's `WOLF_GEOMETRY_LOG` is on, so `Drop` prints the geometry lines.
    geometry_log: bool,
    _slot: CageSlotGuard<'a>,
}

impl<'a> CageRuntime<'a> {
    /// Creates the directory and takes ownership of `slot`. Panics if the path is
    /// longer than [`RUNTIME_DIR_MAX_BYTES`] or already exists.
    fn fresh(slot: CageSlotGuard<'a>) -> Self {
        use std::os::unix::fs::DirBuilderExt;

        // Before the directory exists, so an unusable value leaves nothing behind to clean up.
        let log_tail_lines = cage_log_tail_lines();
        let geometry_log = wolf_gnome::frame_stats::is_enabled(
            std::env::var(wolf_gnome::window::GEOMETRY_LOG_ENV)
                .ok()
                .as_deref(),
        );
        let seq = SMOKE_RUNTIME_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("{RUNTIME_DIR_PREFIX}{}-{seq}", std::process::id()));
        let len = dir.as_os_str().len();
        assert!(
            len <= RUNTIME_DIR_MAX_BYTES,
            "the cage runtime directory {} is {len} bytes, over RUNTIME_DIR_MAX_BYTES \
             ({RUNTIME_DIR_MAX_BYTES}), so the cage's Wayland socket under it would not fit a \
             108-byte sun_path. It lives under TMPDIR ({}); point TMPDIR somewhere shorter.",
            dir.display(),
            std::env::temp_dir().display()
        );
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .unwrap_or_else(|e| {
                panic!(
                    "failed to create the cage runtime directory {}: {e}. It must be new: a \
                     shared runtime directory is a shared Wayland socket and session-bus fallback.",
                    dir.display()
                )
            });
        Self {
            dir,
            log_tail_lines,
            geometry_log,
            _slot: slot,
        }
    }
}

impl std::ops::Deref for CageRuntime<'_> {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.dir
    }
}

impl Drop for CageRuntime<'_> {
    fn drop(&mut self) {
        let log_path = self.dir.join(CAGE_LOG_NAME);
        let log = std::fs::read_to_string(&log_path);
        if self.geometry_log {
            let geometry = match &log {
                Ok(log) => log
                    .lines()
                    .filter(|line| line.starts_with(wolf_gnome::window::GEOMETRY_LOG_PREFIX))
                    .collect::<Vec<_>>()
                    .join("\n"),
                Err(e) => format!("<could not read {}: {e}>", log_path.display()),
            };
            eprintln!(
                "{} lines of {}:\n{geometry}",
                wolf_gnome::window::GEOMETRY_LOG_PREFIX,
                log_path.display()
            );
        }
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.dir);
            return;
        }
        let (printed, tail) = match &log {
            Ok(log) => {
                let tail = cage_log_tail(log, self.log_tail_lines);
                (tail.lines().count(), tail)
            }
            Err(e) => (0, format!("<could not read {}: {e}>", log_path.display())),
        };
        eprintln!(
            "cage runtime directory kept for post-mortem: {}\n\
             last {printed} lines of {} (set {CAGE_LOG_LINES_ENV} for more):\n{tail}",
            self.dir.display(),
            log_path.display()
        );
    }
}

/// The session-bus wrapper [`cage_command`] runs every scenario under, by the name it
/// is spawned with and looked up on `PATH`.
const DBUS_RUN_SESSION_BIN: &str = "dbus-run-session";

/// The `dbus-run-session` flag that names the bus daemon's configuration file, in the
/// one-argument `--config-file=FILENAME` form its manual gives.
const DBUS_CONFIG_FILE_FLAG: &str = "--config-file=";

/// The name [`smoke_bus_config`] gives the configuration it writes into each
/// [`CageRuntime`] directory.
///
/// It is not `bus`, which is the name GIO's `$XDG_RUNTIME_DIR/bus` fallback looks for
/// and the one entry [`every_cage_gets_a_private_runtime_dir_and_no_host_session`]'s
/// check 4 forbids in that directory.
const SMOKE_BUS_CONFIG_NAME: &str = "smoke-bus.conf";

/// The token [`SMOKE_BUS_CONFIG_TEMPLATE`] carries where the runtime directory goes.
const SMOKE_BUS_LISTEN_DIR_TOKEN: &str = "@LISTEN_DIR@";

/// The configuration every cage's session-bus daemon reads, with
/// [`SMOKE_BUS_LISTEN_DIR_TOKEN`] standing for that cage's runtime directory.
///
/// It is the stock session configuration's semantics minus everything that reaches
/// outside the cage: a session bus that keeps the caller's umask, authenticates by
/// `EXTERNAL` (the peer's uid over the socket) and lets every connection own, send and
/// eavesdrop, which is what a single-user session bus allows. It listens in the
/// cage's own runtime directory, so the socket is private to the cage and removed with
/// it; `dbus-daemon` names it `dbus-` plus ten characters, so the path stays inside the
/// 108-byte `sun_path` that [`RUNTIME_DIR_MAX_BYTES`] budgets for.
///
/// **Decisions**
///
/// - No `<servicedir>`, no `<standard_session_servicedirs/>`, and no `<include>` or
///   `<includedir>` that could bring either back. With no service directory nothing on
///   the bus is activatable: no desktop portal, no dconf writer, no accessibility bus.
///   `<standard_session_servicedirs/>` expands the inherited `XDG_DATA_DIRS`, which on
///   a NixOS host reaches `/run/current-system/sw/share`, and through it a cage's
///   private bus activated the HOST's `xdg-desktop-portal`. That portal masked a real
///   defect, measured: with no portal reachable GTK leaves `gtk-xft-dpi` unset, and a
///   preview web view created after launch on a host not yet allocated lays its page
///   out at a 0×0 viewport and draws blank for good. Forcing `GDK_DEBUG=no-portals` on
///   the host reproduced it exactly, and a container with no portal showed it on every
///   run. A user on a minimal desktop has no portal either, so every smoke runs in that
///   configuration; [`SMOKE_GTK_SETTINGS_INI`] supplies what a portal would otherwise
///   have, except the dpi.
/// - Generated per cage rather than taken from an installation. An installed
///   `session.conf` carries the service directories above, and the host's
///   `/etc/dbus-1/session.conf`, which the daemon reads when no file is named, does not
///   exist in a container built from the flake, where `dbus-run-session` then exits 127
///   before the scenario's first line.
///
/// [`every_cage_gets_a_private_runtime_dir_and_no_host_session`] checks 11 and 12 pin
/// where the file lives and what it may not contain, and
/// `preview_created_after_launch_renders_without_a_portal_under_cage` asks a live
/// daemon what it can activate.
const SMOKE_BUS_CONFIG_TEMPLATE: &str = r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <keep_umask/>
  <listen>unix:dir=@LISTEN_DIR@</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

/// The GSettings backend every smoke's app is launched with, pinned rather than
/// inherited: `memory`, which reads no settings database and writes nowhere.
///
/// ## Why a pin
///
/// GIO's default backend is dconf, which reads the user's database at
/// `$XDG_CONFIG_HOME/dconf/user` and writes through the `ca.desrt.dconf` service on
/// the session bus. The cage's bus activates nothing (see
/// [`SMOKE_BUS_CONFIG_TEMPLATE`]), so a write could only fail, and where GIO has no
/// dconf module at all it falls back to `memory` by itself and logs that it did.
/// Leaving the variable unset makes the backend a property of the host.
///
/// ## What the pin does NOT buy
///
/// It does not pin what GTK renders with. Measured on a cage's bus, which offers no
/// portal, GTK leaves its font and xft settings unset rather than taking them from
/// GSettings; [`SMOKE_GTK_SETTINGS_INI`] is what pins those. No smoke is evidence about
/// a desktop's live settings or about settings persisting. [`SMOKE_GTK_IM_MODULE`] is
/// the same species of pin.
const SMOKE_GSETTINGS_BACKEND: &str = "memory";

/// The directory inside each [`CageRuntime`] that [`cage_command`] hands the cage as its
/// only `XDG_CONFIG_DIRS` entry. [`smoke_gtk_config_dirs`] writes
/// [`SMOKE_GTK_SETTINGS_INI`] under it.
const SMOKE_XDG_CONFIG_DIR_NAME: &str = "xdg-config";

/// Where GTK 4 looks for a settings file under each `XDG_CONFIG_DIRS` entry.
const GTK_SETTINGS_RELATIVE: &str = "gtk-4.0/settings.ini";

/// The GTK settings every smoke's app starts from, read by GTK from
/// [`GTK_SETTINGS_RELATIVE`] under the cage's `XDG_CONFIG_DIRS`.
///
/// ## Why a pin
///
/// On a desktop GTK takes these from the portal's Settings interface. A cage's bus
/// offers no portal, and measured there GTK leaves them unset: xft antialiasing and
/// hinting at -1, no hint style or subpixel order, and the font `Sans 10`. What it
/// draws then depends on those defaults, which is host-dependent and visibly so —
/// `file_picker_covers_the_live_preview_under_cage`'s assertion 4 read 27 pixels of
/// glyph residue inside its reference band that vanish with these keys pinned. The
/// values are the `org.gnome.desktop.interface` defaults from gsettings-desktop-schemas;
/// `Adwaita Sans` is not among the pinned fonts, so the pinned fontconfig's last-resort
/// rule resolves it to DejaVu Sans.
///
/// **Decisions**
///
/// - It deliberately does NOT set `gtk-xft-dpi`. The app pins that itself in
///   `crates/wolf-gnome/src/app.rs` when it is unset, because without it WebKitGTK lays
///   a view created after launch out at a 0×0 page viewport; a dpi here would satisfy
///   the pin's condition, and every preview smoke would pass with the pin deleted.
///   [`every_cage_gets_a_private_runtime_dir_and_no_host_session`] check 15 refuses one.
/// - Through `XDG_CONFIG_DIRS`, which REPLACES the host's system directories, so a
///   `gtk-4.0/settings.ini` under the host's `/etc/xdg` cannot reach a smoke. GTK lets a
///   user-level file override the system ones, which is why [`cage_command`] also points
///   `XDG_CONFIG_HOME` at the smoke home's empty `.config`. GTK's compiled-in
///   sysconfdir file is the one source this does not replace; `DPI_PIN_STDERR_PREFIX`
///   is what catches a dpi arriving from it.
const SMOKE_GTK_SETTINGS_INI: &str = "\
[Settings]
gtk-font-name=Adwaita Sans 11
gtk-xft-antialias=1
gtk-xft-hinting=1
gtk-xft-hintstyle=hintslight
gtk-xft-rgba=none
";

/// Whether `byte` may appear unescaped in a D-Bus address value: the spec's
/// optionally-escaped set, `[-0-9A-Za-z_/.\*]`.
///
/// None of them is special to XML either, so a directory made only of these can be
/// written into [`SMOKE_BUS_CONFIG_TEMPLATE`]'s `<listen>` element as it is.
fn is_dbus_address_safe(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-_/.\\*".contains(&byte)
}

/// Writes [`SMOKE_BUS_CONFIG_TEMPLATE`] for the cage whose runtime directory is
/// `runtime` into that directory, as [`SMOKE_BUS_CONFIG_NAME`], and returns its path.
/// [`cage_command`] hands the path to `dbus-run-session`.
///
/// Panics when the directory holds a byte a D-Bus address would need escaped, which
/// can only come from `TMPDIR`; the message says so rather than writing an address the
/// daemon would misread. Each call rewrites the file, so building several commands
/// over one runtime is harmless.
fn smoke_bus_config(runtime: &Path) -> PathBuf {
    let dir = runtime
        .to_str()
        .filter(|dir| dir.bytes().all(is_dbus_address_safe))
        .unwrap_or_else(|| {
            panic!(
                "the cage runtime directory {} holds a byte outside the D-Bus address set \
                 [-0-9A-Za-z_/.\\*], so it cannot be written unescaped into the session bus's \
                 `<listen>unix:dir=…</listen>`. It lives under TMPDIR ({}); point TMPDIR at a \
                 plain path.",
                runtime.display(),
                std::env::temp_dir().display()
            )
        });
    let path = runtime.join(SMOKE_BUS_CONFIG_NAME);
    let text = SMOKE_BUS_CONFIG_TEMPLATE.replace(SMOKE_BUS_LISTEN_DIR_TOKEN, dir);
    std::fs::write(&path, text).unwrap_or_else(|e| {
        panic!(
            "failed to write the cage's session-bus configuration {}: {e}",
            path.display()
        )
    });
    path
}

/// Writes [`SMOKE_GTK_SETTINGS_INI`] at [`GTK_SETTINGS_RELATIVE`] under
/// [`SMOKE_XDG_CONFIG_DIR_NAME`] inside `runtime`, and returns that directory, which
/// [`cage_command`] hands the cage as `XDG_CONFIG_DIRS`. Each call rewrites the file.
fn smoke_gtk_config_dirs(runtime: &Path) -> PathBuf {
    let dir = runtime.join(SMOKE_XDG_CONFIG_DIR_NAME);
    let file = dir.join(GTK_SETTINGS_RELATIVE);
    let parent = file
        .parent()
        .expect("GTK_SETTINGS_RELATIVE names a file inside a directory");
    std::fs::create_dir_all(parent).unwrap_or_else(|e| {
        panic!(
            "failed to create the cage's GTK settings directory {}: {e}",
            parent.display()
        )
    });
    std::fs::write(&file, SMOKE_GTK_SETTINGS_INI).unwrap_or_else(|e| {
        panic!(
            "failed to write the cage's GTK settings {}: {e}",
            file.display()
        )
    });
    dir
}

/// Builds the `cage` invocation every smoke runs its scenario through — and is the
/// SINGLE place in this crate's tests where the compositor is ever spawned.
///
/// It fixes the invocation (`cage -- dbus-run-session --config-file=<smoke-bus.conf>
/// -- sh -c <READINESS_PRELUDE><scenario>`, with `cwd`
/// as the working directory, which is how the app comes to derive `CoreConfig.cwd`
/// from it), its stdout and stderr (appended to the runtime's [`CAGE_LOG_NAME`], so
/// parallel cages do not interleave), the environment variables EVERY smoke
/// must have, and the ones it must NOT have:
///
/// * `WOLF_FONT_PT` = [`SMOKE_FONT_PT`] — a large font, so the rendered glyphs are
///   legible to `tesseract`, AND the exact number [`cell_metrics_for_smoke`]
///   measures against: the pointer smokes derive every pixel target from it, so the
///   app and this test must be handed the same string. The `:qa` smoke captures no
///   image at all and keeps it only for parity, so that a manual repro of that
///   scenario still renders legibly.
/// * `WOLF_STATE_DIR` = [`smoke_state_dir`] — the isolation that keeps a smoke run
///   out of the developer's real `~/.local/state/wolf/`. Read that function's doc
///   comment before changing anything here. It is also what lets the two RELAUNCH
///   smokes work at all: both launches inside one scenario are handed the same
///   directory, so the second reads exactly the window state the first wrote.
/// * `WOLF_CONFIG_DIR` = [`smoke_config_dir`] — the isolation that keeps a smoke
///   run out of the developer's real `~/.config/wolf/`, and the thing that pins the
///   app's font family and line-height to what [`cell_metrics_for_smoke`] measures.
///   Read that function's doc comment before changing anything here. Without it
///   `preferences_dir()` falls through to `XDG_CONFIG_HOME`, and on ANY host
///   `load_or_create` CREATES an absent file carrying `default_config()`: family
///   `iA Writer Mono S`, which the pinned `FONTCONFIG_FILE` resolves, so every glyph
///   in every OCR smoke would change shape.
/// * `HOME` = [`smoke_home`] — the cwd's PARENT, which is what pins the rendered
///   window title to the constant `~/project`. See below; this one is an OCR
///   DETERMINISM control, not tidiness.
/// * `XDG_CACHE_HOME` = [`smoke_shader_cache_dir`] — ONE directory shared by every
///   smoke of a `cargo test` invocation, so mesa's shader cache is warm for all of
///   them but the first. It does NOT carry into the next invocation: the path is
///   under `TMPDIR`, which `nix develop --command` rewrites every time (measured; see
///   that function). Of the paths set here it is the only one that is
///   deliberately NOT per-smoke, and it is the direct counterweight to the `HOME` line above:
///   redirecting `HOME` also redirected `$HOME/.cache`, which made every launch
///   rebuild ~4.9 MB of shaders. A cold cache costs launch time spent in `wait_ready`,
///   not correctness. Read that function's doc comment — including why sharing
///   carries no state between smokes — before changing it, and do not make it
///   per-smoke.
/// * `GTK_IM_MODULE` = [`SMOKE_GTK_IM_MODULE`] — which input method every smoke's
///   typing goes through. `gtk::IMMulticontext` selects its slave from
///   `GtkSettings:gtk-im-module`, which GTK initializes from this variable, and this
///   function inherits the developer's environment wholesale. Read that const's doc
///   comment before changing it: the pin is what stops the suite's typing becoming
///   host-dependent, and it does NOT make any smoke evidence about an
///   out-of-process input method.
/// * `GSETTINGS_BACKEND` = [`SMOKE_GSETTINGS_BACKEND`] — so the settings backend is
///   the same on every host and never reaches for a dconf writer the cage's bus cannot
///   activate. Read that const's doc comment before changing it.
/// * `XDG_CONFIG_DIRS` = [`smoke_gtk_config_dirs`] — a directory inside the runtime
///   directory holding [`SMOKE_GTK_SETTINGS_INI`], the font and xft settings a portal
///   would otherwise supply, and NOT the dpi. Read that const's doc comment before
///   changing it: a dpi there masks the app's own pin, which the preview smokes exist
///   to test.
/// * `XDG_CONFIG_HOME` = the `.config` directory under [`smoke_home`], which is where
///   it defaults to anyway and where nothing exists. Inherited, a host exporting it
///   hands GTK the developer's own `gtk-4.0/settings.ini`, which overrides the pinned
///   one — `gtk-xft-dpi` included. It is also exactly the directory
///   `HOME_CONFIG_DIR_FALLBACK` is relative to, so a config leak still lands where
///   `single_pane_file_survives_relaunch_under_cage` looks for it.
/// * `XDG_RUNTIME_DIR` = the [`CageRuntime`]'s private directory, where the cage
///   makes its Wayland socket and WebKit its proxy sockets. It holds no `bus`, which
///   is defence in depth behind `dbus-run-session`, the thing that keeps a launch off
///   the developer's session bus. See [`CageRuntime`].
/// * `WOLF_READY_FILE` = [`READY_FILE_NAME`] inside that directory — where the app
///   writes its pid once its launch windows accept keystrokes, read by the
///   `wait_ready` that [`READINESS_PRELUDE`] defines. The prelude is prepended to
///   every scenario here, which is what lets no scenario carry its own copy and none
///   forget it.
/// * `WOLF_INIT_LUA` is REMOVED: with it and the `wolf` beside the app, a development app
///   attaches its folder tabs to session server processes, which outlive its cage, holding its
///   state directory and a Neovim. Without it every tab's core runs in a session server inside
///   the app, which ends with it. A smoke that stages an `init.lua`, or whose subject is session
///   servers, sets it after this call and ends every server it started.
/// * `WOLF_SESSION_ID` is REMOVED: a suite run from a Wolf terminal inherits that terminal's
///   session ID, and a `wolf` command a scenario runs would then name a session of the
///   developer's, which the app under `cage` treats as shown by no tab only by luck.
/// * `XDG_ACTIVATION_TOKEN` is REMOVED: a suite run from a desktop terminal may inherit
///   one, which the app would hand the cage with its first window and every `wolf`
///   command would send, so a scenario sets one only where it means to.
/// * `WAYLAND_DISPLAY`, `WAYLAND_SOCKET` and `DISPLAY` are REMOVED: each names the
///   developer's own display. libwayland prefers `WAYLAND_SOCKET` over the
///   `WAYLAND_DISPLAY` cage sets for its child, wlroots picks a nested backend from
///   `WAYLAND_DISPLAY` wherever `WLR_BACKENDS` is unset, and with `DISPLAY` set GIO
///   can autolaunch a session bus over X11.
/// * `DBUS_SESSION_BUS_ADDRESS` is REMOVED rather than set. **A DANGLING one kills
///   the app before its first frame**:
///   measured under `cage` in three cases, a path that does not exist is FATAL (the
///   proximate message on the measurement host is
///   `bwrap: Can't create file at /.flatpak-info: Permission denied`, from WebKit's
///   mandatory bubblewrap sandbox), while unset is fine and an existing-but-dead
///   socket path is fine. `WEBKIT_FORCE_SANDBOX=0` does not exist in this ABI — the
///   sandbox cannot be turned off — so clearing the variable is the only lever there
///   is. Every smoke inherits the developer's environment except for what this
///   function overrides, so before the `env_remove` the smokes were safe here purely
///   by luck: a developer whose session bus address points at a stale path would see
///   every one of them fail at launch (exit 11), reading as a launch failure in
///   whatever change happened to be in flight.
///
/// ## Why the scenario runs under `dbus-run-session`, on a bus that activates nothing
///
/// It gives each cage exactly one session bus, private to it and gone when it exits.
/// The app takes the address `dbus-run-session` sets and never looks for
/// `$XDG_RUNTIME_DIR/bus`, so this wrapper is what keeps a launch from handing off to
/// the developer's running `wolf-gnome` (measured; see [`CageRuntime`]). Without the
/// wrapper GIO finds no address and autolaunches a bus through `dbus-launch` on the
/// cage's own Xwayland `DISPLAY`, starting an Xwayland and a stray `dbus-daemon` per
/// launch. The `env_remove`s above still apply to the cage itself;
/// `dbus-run-session` sets its own address for `sh`.
///
/// The daemon reads the configuration [`smoke_bus_config`] writes into the runtime
/// directory, never one installed on the host or in the store, and that file names no
/// service directory. The cause is measured: a bus configured from an installed
/// `session.conf` activated the host's desktop portal through the inherited
/// `XDG_DATA_DIRS`, and the portal supplied the `gtk-xft-dpi` without which a preview
/// view created after launch draws blank — so the smokes passed on a NixOS host and
/// failed in every container, as the app does on every minimal desktop.
/// [`SMOKE_BUS_CONFIG_TEMPLATE`] carries the measurement, and
/// [`SMOKE_GTK_SETTINGS_INI`] supplies the portal's other settings.
///
/// The wrapper itself is there for the hand-off isolation above.
///
/// ## Why `HOME` is set, and why it is the cwd's parent
///
/// The `adw::HeaderBar` renders the app's working directory, so the temp
/// directory's name is page text in every capture — and
/// `tesseract` classifies a word by the WHOLE page (see [`SIDEBAR_FILLER_COUNT`]).
/// While the title drew the run-varying `<tmpdir>/wolf-gnome-smoke-<pid>-<nanos>`,
/// the captured page differed on every run, measured:
///
/// | arm | five consecutive capture md5s | size |
/// | --- | --- | --- |
/// | title rendering the run-varying temp path | all five DIFFERENT | 34.2–35.0 KB, varying |
/// | `set_title` suppressed (the base page) | `5ea4d070…` ×5, byte-identical | 26074 ×5 |
///
/// and `window_renders_typed_text_under_cage` failed ~2% of runs (2 in ~93) with
/// the documented ligature signature. Setting `HOME` to the cwd's parent makes
/// `title::display_title`'s home abbreviation collapse the entire varying prefix to
/// `~`, leaving the constant **`~/project`** ([`TEMP_CWD_BASENAME`]) — so the page is
/// bit-for-bit reproducible again, as it was before the title existed. **Removing
/// this line, or reintroducing a run-varying cwd name, reintroduces that flake**, and
/// raising [`SIDEBAR_FILLER_COUNT`] cannot fix it.
///
/// `HOME` is safe to move here. Everything else the app resolves from it is either
/// overridden (`state_dir()` reads `WOLF_STATE_DIR` first; the captive Neovim runs
/// `--clean -u <init.lua> -i NONE` with all four `XDG_*` dirs pinned under the state
/// root) or absent-and-defaulted (GTK finds no `$HOME/.config/gtk-4.0`, so it takes
/// only the system settings `XDG_CONFIG_DIRS` names, [`SMOKE_GTK_SETTINGS_INI`] — the
/// same for every smoke, `empty_state_shows_open_folder_button_under_cage` included,
/// whose `HOME` is the cwd). Fontconfig is
/// unaffected: `FONTCONFIG_FILE` pins both the font directory and a `/tmp` cache dir.
///
/// One consequence was NOT harmless and had to be paid for separately: `$HOME/.cache`
/// moved too, so mesa's shader cache went cold on every launch. That is what the
/// explicit `XDG_CACHE_HOME` above exists to undo; see [`smoke_shader_cache_dir`] for
/// the measured cost and for why one shared directory is the right shape.
///
/// The cwd's parent is also never equal to the cwd, so `workspace::launch_decision`'s
/// `cwd == home` branch does not fire and every smoke stays in the `Folder` branch —
/// except the one that deliberately points both at the same directory.
///
/// Some smokes chain their OWN `HOME` after this call and deliberately win, such as
/// `empty_state_shows_open_folder_button_under_cage` (`HOME` == the cwd, to fire
/// the `EmptyState` branch) and
/// `window_title_shows_the_working_directory_under_cage` (`HOME` == its nested
/// project's parent, which is the value its abbreviation assertion is written
/// against). Both still render a CONSTANT title (`~` and `~/titlezulu`
/// respectively), so both keep the determinism property this default exists for.
///
/// Callers chain only their own scenario-specific `.env(...)` / `.arg(...)`
/// additions on top. Two per-smoke font notes live at their call sites rather than
/// on the `WOLF_FONT_PT` line: the vsplit / hsplit / three-pane smokes point at
/// the OCR width and height note in notes/crates/wolf-gnome/tests/smoke_headless/panes.rs.md#split-pane-smokes,
/// because if two or three panes are ever too narrow or too short for 28 pt OCR the
/// fix is per-test (widen the window, or lower the font for THAT test) and must not
/// be applied here to every smoke.
///
/// [`cage_is_only_spawned_through_the_isolating_helper`] enforces the "single place"
/// property mechanically, because a smoke that spawned the compositor directly would
/// silently lose every variable above, the readiness prelude and the private runtime
/// directory.
fn cage_command(scenario: &str, cwd: &Path, runtime: &CageRuntime<'_>) -> Command {
    let log_path = runtime.join(CAGE_LOG_NAME);
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .unwrap_or_else(|e| panic!("failed to open the cage log {}: {e}", log_path.display()));
    let log_err = log
        .try_clone()
        .unwrap_or_else(|e| panic!("failed to clone the cage log {}: {e}", log_path.display()));
    let mut session_conf = std::ffi::OsString::from(DBUS_CONFIG_FILE_FLAG);
    session_conf.push(smoke_bus_config(runtime));
    let mut cmd = Command::new("cage");
    cmd.arg("--")
        // The cage's one private session bus, which dies with it.
        .arg(DBUS_RUN_SESSION_BIN)
        // Generated in the runtime dir: no service dirs, so nothing on the bus is activatable.
        .arg(session_conf)
        .arg("--")
        .arg("sh")
        .arg("-c")
        .arg(format!("{READINESS_PRELUDE}\n{scenario}"))
        .current_dir(cwd)
        .env("HOME", smoke_home(cwd))
        .env("XDG_CACHE_HOME", smoke_shader_cache_dir())
        .env("WOLF_FONT_PT", SMOKE_FONT_PT)
        .env("WOLF_STATE_DIR", smoke_state_dir(cwd))
        .env("WOLF_CONFIG_DIR", smoke_config_dir(cwd))
        // Pinned rather than inherited: see `SMOKE_GTK_IM_MODULE`.
        .env("GTK_IM_MODULE", SMOKE_GTK_IM_MODULE)
        // Pinned rather than inherited: see `SMOKE_GSETTINGS_BACKEND`.
        .env("GSETTINGS_BACKEND", SMOKE_GSETTINGS_BACKEND)
        // A portal's font and xft settings, never the dpi: see `SMOKE_GTK_SETTINGS_INI`.
        .env("XDG_CONFIG_DIRS", smoke_gtk_config_dirs(runtime))
        // Its default, pinned: a host's export would let a user settings.ini override the pin.
        .env("XDG_CONFIG_HOME", smoke_home(cwd).join(".config"))
        // The cage's own Wayland socket, and no `bus` for GIO to fall back to.
        .env("XDG_RUNTIME_DIR", &**runtime)
        // Where the app writes its pid once it accepts input; `wait_ready` in
        // `READINESS_PRELUDE` reads it.
        .env("WOLF_READY_FILE", runtime.join(READY_FILE_NAME))
        // A folder tab's server process would outlive the cage; a smoke that wants one sets it again.
        .env_remove(INIT_LUA_ENV)
        // Removed, never set: a dangling session-bus address kills the app under WebKit's sandbox.
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        // The developer's display, which nothing inside the cage may reach.
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("DISPLAY")
        // A suite run from a Wolf terminal would hand every `wolf` in a scenario its session.
        .env_remove("WOLF_SESSION_ID")
        // A desktop terminal's token, which the app and every `wolf` in a scenario would pass on.
        .env_remove("XDG_ACTIVATION_TOKEN")
        .stdout(log)
        .stderr(log_err);
    cmd
}

/// Checks each palette query, paired with its registry id, selects exactly its command's title
/// as a case-insensitive subsequence, so which row Enter runs rests on no ranking.
pub(crate) fn assert_palette_queries_are_unique(smoke: &str, queries: &[(&str, &str)]) {
    let is_subsequence = |query: &str, title: &str| {
        let mut chars = title.chars().map(|c| c.to_ascii_lowercase());
        query.chars().all(|q| chars.any(|c| c == q))
    };
    for &(query, id) in queries {
        let matched: Vec<(&str, &str)> = wolf_core::COMMAND_SPECS
            .iter()
            .filter(|spec| is_subsequence(query, spec.title))
            .map(|spec| (spec.id, spec.title))
            .collect();
        assert!(
            matched.len() == 1 && matched[0].0 == id,
            "{smoke}: the palette query {query:?} must match exactly the {id:?} command's title \
             as a case-insensitive subsequence; it matches {matched:?}. No match means the \
             command is not registered; more than one means Enter runs whichever ranks first, \
             so the smoke could run the wrong command."
        );
    }
}

/// Whether a packaged scenario also removes [`PACKAGED_SCRUB_GTK_RUNTIME`] and
/// [`PACKAGED_SCRUB_FONT_STACK`] — the two lists that a scenario with an unwrapped
/// launch in it has to keep.
///
/// A named pair rather than a `bool`, because a positional boolean at a call site
/// reads as neither of the two things it can mean, and the two arms make two
/// different claims about the artifact.
#[derive(Clone, Copy, Debug)]
enum GtkRuntimeEnv {
    /// The wrapper must supply the GTK runtime — and the package its own font
    /// configuration — because every launch in the scenario is the wrapped store
    /// binary. [`PACKAGED_SCRUB_FONT_STACK`] goes with
    /// [`PACKAGED_SCRUB_GTK_RUNTIME`] on this arm.
    Scrubbed,
    /// The devShell's values are left in place: an UNWRAPPED binary launches in the
    /// same scenario and cannot reach `activate` without the GTK runtime, and the two
    /// launches must resolve the SAME faces or every derived rectangle moves under one
    /// of them. See [`PACKAGED_SCRUB_FONT_STACK`] for the second half.
    Inherited,
}

/// [`cage_command`] plus the environment scrub every packaged smoke needs.
///
/// It goes THROUGH [`cage_command`] rather than building its own invocation, which
/// is mandatory rather than tidy: that helper is the single spawn site
/// [`cage_is_only_spawned_through_the_isolating_helper`] enforces, and it carries
/// `WOLF_STATE_DIR`, `WOLF_CONFIG_DIR`, `HOME`, `XDG_CACHE_HOME`, `GTK_IM_MODULE`,
/// `GSETTINGS_BACKEND`, `XDG_CONFIG_DIRS`, `XDG_CONFIG_HOME`, `WOLF_READY_FILE` (with
/// the readiness prelude), the private `XDG_RUNTIME_DIR` of `runtime`, the generated
/// session-bus configuration, and the removal of `DBUS_SESSION_BUS_ADDRESS` and the host display
/// variables. None of those is a devShell export and none of them may be scrubbed:
/// they are the harness's own isolation. The runtime directory is what keeps the
/// store binary from handing its launch off to a copy the developer has installed and
/// running, and the config directory is what pins the font family, size, line-height
/// and appearance that every derived band below is computed against.
///
/// What IS removed is [`PACKAGED_SCRUB_ALWAYS`], plus
/// [`PACKAGED_SCRUB_GTK_RUNTIME`] and [`PACKAGED_SCRUB_FONT_STACK`] when
/// `gtk_runtime` is [`GtkRuntimeEnv::Scrubbed`]. `WOLF_FONT_PT` is NOT removed, and
/// that is not an oversight: it is set by [`cage_command`], not by the `shellHook`,
/// and it is the number [`cell_metrics_for_smoke`] measures against.
/// [`SMOKE_GTK_IM_MODULE`] is classified exactly the same way — harness isolation
/// set by [`cage_command`] rather than by the `shellHook` — so it is inherited here
/// and must never join [`PACKAGED_SCRUB_ALWAYS`].
///
/// `every_shellhook_export_is_scrubbed_or_deliberately_kept` is what keeps the three
/// scrub lists tracking `flake.nix` as it changes.
fn packaged_cage_command(
    scenario: &str,
    cwd: &Path,
    runtime: &CageRuntime<'_>,
    gtk_runtime: GtkRuntimeEnv,
) -> Command {
    let mut cmd = cage_command(scenario, cwd, runtime);
    for name in PACKAGED_SCRUB_ALWAYS {
        cmd.env_remove(name);
    }
    if matches!(gtk_runtime, GtkRuntimeEnv::Scrubbed) {
        for name in PACKAGED_SCRUB_GTK_RUNTIME {
            cmd.env_remove(name);
        }
        for name in PACKAGED_SCRUB_FONT_STACK {
            cmd.env_remove(name);
        }
    }
    cmd
}
