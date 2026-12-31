//! The `wolf-gnome` application entry point: activate, and delegate.
//!
//! [`run`] builds an [`adw::Application`] and does nothing else itself. The FIRST
//! `activate` builds the process-scoped [`crate::coordinator::Coordinator`],
//! installs the `app.`-namespace actions on it, has it listen on the open channel,
//! and asks it to restore the saved session — one window per saved window, or exactly
//! one empty-state window when there is nothing to restore. Any LATER `activate` — a
//! second launch reaching the running primary instance over D-Bus — opens one fresh
//! window instead.
//!
//! The binary takes no arguments. A path reaches the app from the `wolf` command over
//! the open channel (`specs/cli-and-file-open.md` §2), never through argv or
//! GApplication's command-line forwarding.
//!
//! Everything a window is lives in [`mod@crate::window`]; everything the process
//! owns exactly once lives in [`mod@crate::coordinator`], which calls [`load_config`],
//! [`measure_metrics`], [`launch_font_pt`], [`open_state_store`] and [`ready_file_path`];
//! [`mod@crate::tab_view`] calls [`init_lua_path`] once per tab.
//! The split is `notes/wolf-gnome/the-coordinator-and-its-windows.md`'s to justify.
//!
//! The coordinator is held in an `Rc<RefCell<Option<_>>>` captured by the
//! `connect_activate` closure rather than in a `static`: this crate has no
//! process-global APPLICATION state, and keeping it that way is what makes two
//! `WolfCore`s in one process independent. The one carve-out is
//! [`mod@crate::frame_metrics`], whose diagnostic counters no application
//! behaviour reads.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use wolf_core::{AppStateStore, TerminalCommand, WolfConfig};

use crate::config_seam;
use crate::coordinator::{self, Coordinator};
use crate::frame_metrics;
use crate::init_lua;
use crate::ready_seam;
use crate::terminal;
use crate::CellMetrics;

/// The GApplication id. Adwaita uses it for resource paths, the default window
/// icon, and single-instance behavior.
const APP_ID: &str = "org.wolf.Wolf";

/// Environment override for the font size in points (used by the smoke test to
/// enlarge glyphs for OCR). It WINS over the configured `font-size`; the
/// precedence rule and its reason live in [`config_seam::resolve_font_pt`].
const FONT_PT_ENV: &str = "WOLF_FONT_PT";

/// The `gtk-xft-dpi` [`pin_unset_xft_dpi`] supplies when the session sets none: 96 dpi, in
/// GTK's unit of 1/1024 dot per inch.
///
/// A session without a desktop portal leaves the setting at -1, and WebKitGTK then lays a
/// web view created on a host that is not yet allocated — the preview a split creates — out
/// at a 0×0 viewport for good, so the pane shows its background and no document.
const FALLBACK_XFT_DPI: i32 = 96 * 1024;

/// The prefix of the one stderr line [`pin_unset_xft_dpi`] writes when it sets the dpi,
/// followed by the value it set.
///
/// Nothing is printed when the session supplied a dpi, so the cage smokes, whose sessions
/// supply none, can tell from their own log that the pin ran in their process.
pub const XFT_DPI_PINNED_PREFIX: &str = "wolf-xft-dpi-pinned: ";

/// Runs the windowed `wolf-gnome` application, returning the process exit code.
#[must_use]
pub fn run() -> glib::ExitCode {
    // First: every other `frame_metrics` entry point branches on the once-only read this forces.
    // A no-op beyond one environment read when `WOLF_FRAME_STATS` is unset.
    frame_metrics::install();
    // Before any core starts: core logs through `tracing`, whose warnings need this subscriber.
    wolf_core::init_tracing();
    let app = adw::Application::builder().application_id(APP_ID).build();
    // Built on the first activate: `load_config` and `measure_metrics` need a running GTK, and
    // `open_state_store` must not run in a process that turns out to be a remote instance.
    let coordinator: Rc<RefCell<Option<Coordinator>>> = Rc::new(RefCell::new(None));
    app.connect_activate(move |app| activate(app, &coordinator));
    // Paths arrive over the open channel, never argv; an empty list keeps GTK from parsing
    // (and rejecting) anything in the real one.
    let code = app.run_with_args::<&str>(&[]);
    // The one non-periodic flush, for a clean quit. A signal-killed process never reaches it, which
    // is why every report is appended to the file as it is emitted.
    frame_metrics::flush_final();
    code
}

/// One `activate`: build the coordinator and restore the session the first time,
/// open a fresh window every time after.
///
/// The second-activate path is the single-instance behaviour a desktop gives
/// "launch it again" — unreachable from the cage smokes, which strip
/// `DBUS_SESSION_BUS_ADDRESS`, so a second process there becomes its own primary
/// instance rather than sending `activate`.
fn activate(app: &adw::Application, cell: &Rc<RefCell<Option<Coordinator>>>) {
    // Before any window, so no web view is created while the dpi is still unset.
    // See notes/crates/wolf-gnome/src/app.rs.md#pinning-gtk-xft-dpi
    pin_unset_xft_dpi();
    // Cloned out in its own statement so no borrow is live across the window-building calls below.
    let existing = cell.borrow().clone();
    if let Some(coordinator) = existing {
        coordinator.open_new_window(app);
        return;
    }
    let coordinator = coordinator::build();
    *cell.borrow_mut() = Some(coordinator.clone());
    // Before any window exists, so the primary menu and the chord controller
    // resolve `app.quit` from the first window's first frame.
    coordinator.install_app_actions(app);
    if smoke_tab_move_armed() {
        coordinator.install_smoke_tab_move(app);
    }
    if smoke_page_script_armed() {
        coordinator.install_smoke_page_script(app);
    }
    // Before the restore, which still runs first for any request; `Coordinator::listen` says why.
    coordinator.listen(app);
    coordinator.restore_session(app);
}

/// Sets GTK's `gtk-xft-dpi` to [`FALLBACK_XFT_DPI`] when it is unset (≤ 0), and leaves a
/// value the session supplied — through the desktop portal or GSettings — untouched.
/// Setting it prints one [`XFT_DPI_PINNED_PREFIX`] line.
///
/// Only a value present when this runs is kept. Once pinned, the setting outranks any
/// value the session supplies later, for the life of the process, because GTK ranks an
/// application-set value above its settings backends.
pub fn pin_unset_xft_dpi() {
    let Some(settings) = gtk::Settings::default() else {
        return;
    };
    if settings.gtk_xft_dpi() <= 0 {
        settings.set_gtk_xft_dpi(FALLBACK_XFT_DPI);
        stderr_line!("{XFT_DPI_PINNED_PREFIX}{FALLBACK_XFT_DPI}");
    }
}

/// The raw `WOLF_FONT_PT` value, parsed but NOT validated — the sole environment
/// read on this path.
///
/// Every rule about what a usable override is lives in
/// [`config_seam::resolve_font_pt`], so it can be tested without touching the
/// process environment.
fn font_pt_override() -> Option<f64> {
    std::env::var(FONT_PT_ENV)
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
}

/// Loads the user configuration, mirroring `wolf_ffi_load_config`'s resolution so
/// both front-ends read the same file the same way.
///
/// Degrades with ONE message, never a per-wake stream: an unresolvable
/// preferences directory yields the built-in defaults and the app runs normally.
/// `load_or_create` itself is infallible and CREATES the file when it is absent,
/// which is why every smoke pins `WOLF_CONFIG_DIR`.
#[must_use]
pub(crate) fn load_config() -> WolfConfig {
    let Some(dir) = wolf_core::preferences_dir() else {
        stderr_line!(
            "wolf-gnome: no preferences directory could be resolved; using the built-in defaults"
        );
        return wolf_core::default_config();
    };
    wolf_core::load_or_create(&dir)
}

/// Measures the monospace cell metrics of `config`'s family and line height at `pt` points,
/// using a throwaway 1x1 offscreen surface purely to obtain a Pango context (its pixel size is
/// irrelevant).
#[must_use]
pub(crate) fn measure_metrics(config: &WolfConfig, pt: f64) -> CellMetrics {
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 1, 1)
        .expect("failed to create probe surface for font measurement");
    let cr = cairo::Context::new(&surface).expect("failed to create probe Cairo context");
    CellMetrics::for_font(&cr, &config.font_family, pt, config.line_height)
}

/// The point size every tab opens at and Reset Font Size returns a tab to: `WOLF_FONT_PT` when
/// usable, else the configured `font-size` ([`config_seam::resolve_font_pt`]).
#[must_use]
pub(crate) fn launch_font_pt(config: &WolfConfig) -> f64 {
    config_seam::resolve_font_pt(font_pt_override(), config.font_size)
}

/// Resolves the captive `runtime/nvim/init.lua` this process launches Neovim with.
///
/// GLUE only: the three environment and filesystem reads live here, and the RULE
/// that orders them lives in [`init_lua::resolve_init_lua`] — the same neighbourhood
/// convention [`FONT_PT_ENV`] and [`config_seam::resolve_font_pt`] follow.
///
/// The `CARGO_MANIFEST_DIR` fallback is what keeps `cargo run` and every compositor
/// smoke working, so it is passed unconditionally rather than guarded.
///
/// Under the package's wrapper the installed `$out/bin/wolf-gnome` is a wrapper that
/// `exec`s `$out/bin/.wolf-gnome-wrapped`, and `current_exe()` reads
/// `/proc/self/exe` — so the parent directory is still `$out/bin` and the
/// `../share/…` join still resolves. A wrapper does not break the middle branch; do
/// not "fix" this by reaching for `argv[0]`.
#[must_use]
pub(crate) fn init_lua_path() -> PathBuf {
    let env_override = std::env::var(init_lua::INIT_LUA_ENV).ok();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let manifest_fallback =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime/nvim/init.lua");
    init_lua::resolve_init_lua(
        env_override.as_deref(),
        exe_dir.as_deref(),
        &manifest_fallback,
        |p: &Path| p.exists(),
    )
}

/// The test-only readiness file `WOLF_READY_FILE` names, or `None` when it names
/// none — which is the shipped default.
///
/// GLUE only, shaped like [`init_lua_path`]: the environment read lives here and
/// the rule lives in [`ready_seam::ready_file_path`]. Called once per process, by
/// [`crate::coordinator::build`].
#[must_use]
pub(crate) fn ready_file_path() -> Option<PathBuf> {
    let raw = std::env::var(ready_seam::READY_FILE_ENV).ok();
    ready_seam::ready_file_path(raw.as_deref()).map(PathBuf::from)
}

/// Whether the test-only [`coordinator::SMOKE_TAB_MOVE_ENV`] is set and non-empty, which
/// installs the tab-move action ([`coordinator::Coordinator::install_smoke_tab_move`]).
///
/// GLUE only, shaped like [`ready_file_path`]. Called once per process, in `activate`.
#[must_use]
pub(crate) fn smoke_tab_move_armed() -> bool {
    std::env::var_os(coordinator::SMOKE_TAB_MOVE_ENV).is_some_and(|raw| !raw.is_empty())
}

/// Whether the test-only [`coordinator::SMOKE_PAGE_SCRIPT_ENV`] is set and non-empty, which
/// installs the page-script action ([`coordinator::Coordinator::install_smoke_page_script`]).
///
/// GLUE only, shaped like [`ready_file_path`]. Called once per process, in `activate`.
#[must_use]
pub(crate) fn smoke_page_script_armed() -> bool {
    std::env::var_os(coordinator::SMOKE_PAGE_SCRIPT_ENV).is_some_and(|raw| !raw.is_empty())
}

/// The program the test-only [`terminal::SMOKE_TERMINAL_ENV`] asks each window's first pane
/// to run as a terminal session, if any.
///
/// GLUE only, shaped like [`ready_file_path`]: the environment read lives here and the rule
/// lives in [`terminal::smoke_terminal_command`]. Read once per window by
/// [`crate::window::build`].
#[must_use]
pub(crate) fn smoke_terminal_command() -> Option<TerminalCommand> {
    let raw = std::env::var(terminal::SMOKE_TERMINAL_ENV).ok();
    terminal::smoke_terminal_command(raw.as_deref())
}

/// Opens the application-state store, `wolf.sqlite` in the platform state
/// directory.
///
/// `None` — with one message, not a per-wake stream — when
/// `wolf_core::state_dir()` cannot be resolved (no `WOLF_STATE_DIR` override and
/// no home directory). Every later state operation degrades to a no-op, so the
/// app runs normally and simply neither restores nor saves.
///
/// Called exactly ONCE per process, by [`crate::coordinator::build`]: a second
/// store over the same `wolf.sqlite` replaces the other's whole window state with
/// its own.
#[must_use]
pub(crate) fn open_state_store() -> Option<AppStateStore> {
    let Some(dir) = wolf_core::state_dir() else {
        stderr_line!(
            "wolf-gnome: no state directory could be resolved; state will not be saved or restored"
        );
        return None;
    };
    Some(AppStateStore::open(&dir))
}
