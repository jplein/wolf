//! `wolf-gnome` — the GTK4/Adwaita front-end for Wolf.
//!
//! The pure, widget-free *seams* — everything that can be verified headlessly, with
//! no display server and no window:
//!
//! - [`gdk_key`]: a GDK keyval and modifier state to a [`wolf_core::KeyEvent`].
//! - [`mod@im_ui`]: what a window-level key event and an input-method `commit` become.
//! - [`paint`]: paints a [`wolf_core::Snapshot`] onto a Cairo context.
//! - [`mod@glyph_style`]: one cell's style to the decorations and colours Pango is asked for.
//! - [`grid_size_for`]: the pixel-to-grid geometry the window's resize handler uses.
//! - [`cell_at`]: a widget-local pointer position to the grid cell it lands on.
//! - [`mouse`]: GDK button and scroll events to Neovim's mouse grammar.
//! - [`mod@pane_drag`]: which press arms a pane drag, when it starts, what its release, Escape
//!   and a cancelled gesture do, and where its ghost lies.
//! - [`cursor`]: the cursor's geometry and mode-aware colours.
//! - [`mod@cell_metrics_math`]: the cell height and baseline the configured `line-height` drives.
//! - [`mod@font_size_ui`]: the size a tab's font size commands step it to, between the bounds.
//! - [`mod@editor_inset`]: the chrome around a pane's text grid, as arithmetic.
//! - [`mod@pane_damage`]: which panes a render wake redraws, and which grid rows a draw repaints.
//! - [`mod@frame_stats`]: the off-by-default frame-time measurement's buckets and report.
//! - [`mod@ready_seam`]: the test-only readiness file's predicate and contents.
//! - [`mod@scrollbar`]: a pane's scrollbar from its window's rows, what a press on it and a thumb
//!   drag ask for, and its fade.
//! - [`mod@statusbar_layout`]: the per-pane statusbar's geometry, font size and colours.
//! - [`mod@cmdline_ui`]: the command-line strip, the message toast and the completion popup.
//! - [`mod@config_seam`]: the rules for consuming a [`wolf_core::WolfConfig`].
//! - [`mod@init_lua`]: where the captive `runtime/nvim/init.lua` lives, as a function of values.
//! - [`mod@appearance`]: the configured appearance resolved against the desktop's dark/light.
//! - [`layout`] / [`tree`]: the arithmetic that renders core's pane tree as `gtk::Paned` chains,
//!   and the hierarchical file-tree projection.
//! - [`mod@drawer`]: the drawer divider's position for a share, and the share a drag leaves.
//! - [`ui_action_for`]: the total [`wolf_core::Command`] → [`UiAction`] mapping
//!   ([`command_action`]).
//! - [`mod@overlay_list`]: an overlay list's selection, activation and scroll rules.
//! - [`mod@picker`]: the file picker's rows, through the bounded ranker.
//! - [`mod@palette`]: the command palette's rows, its Open Recent candidates and their actions.
//! - [`mod@buffer_picker`]: the buffer picker's open guard, preselection and switch target.
//! - [`mod@terminal_picker`]: the terminal pickers' rows, placeholders and open refusal.
//! - [`mod@session_picker`]: the session picker's placeholder; its rows are [`mod@session_ui`]'s.
//! - [`mod@search_panel`]: the search panel's guard, rows, Enter rule, open route and status line.
//! - [`mod@sidebar`]: which of the sidebar's two pages may refresh.
//! - [`mod@sidebar_toggles`]: the header bar's Files/Search toggle state and its click rule.
//! - [`mod@pane_mode_ui`]: what the header bar's pane mode group shows of the active pane, what a
//!   click on it switches, and where its icons are.
//! - [`mod@preview_theme_ui`]: what the header bar's preview theme control shows of the active
//!   pane, and when it is enabled.
//! - [`launch_decision`] / [`workspace::reroot_decision`]: whether a project is open, where
//!   Neovim starts, and when the sidebar re-roots.
//! - [`mod@tree_gate`]: when the sidebar's file tree may refresh and rebuild.
//! - [`mod@refresh_coalescer`]: the sidebar's trailing refresh over a burst of batches.
//! - [`mod@refusal`]: the surface that says why a user action did not happen.
//! - [`window_title`]: the working directory rendered as a window title ([`title`]).
//! - [`mod@titlebar_background`]: the header bar's and tab bar's background from `WolfTitlebar`
//!   and `Normal`, and an empty tab's view's, from `Normal`.
//! - [`mod@open_folder`]: Open Folder's step for a directory, and the plan of the tab it opens.
//! - [`mod@open_request`]: where a path opened from outside Wolf goes: its tab.
//! - [`mod@remote_ui`]: what Open Remote Folder takes from its fields, what a typed path in a tab
//!   of another machine opens, and their refusals.
//! - [`mod@window_command`]: what a `wolf` command's `new-`, `close-` or `focus-` acts on, and
//!   what a `close-tab` answers.
//! - [`restore_plans`]: one launch plan per saved window, and the windows a commit names
//!   ([`state_seam`]).
//! - [`mod@liveness_ui`]: the crash and stall recovery rules.
//! - [`mod@nav_ui`]: which pane a Back or Forward press acts on, and when it may.
//! - [`mod@clipboard_ui`]: the Copy and Paste guards and what crosses each way.
//! - [`mod@preview_link`]: the toast and the scroll script of a link clicked inside the preview.
//! - [`mod@preview_ui`]: the Markdown preview's guards, reloads and statusbar lines.
//! - [`mod@preview_width`]: the root style that caps and centres a preview page's content and
//!   carries the editor's cells and the page's colours.
//! - [`mod@tabs_ui`]: the native tabs of one window, each with a captive Neovim of its own.
//! - [`mod@session_ui`]: whether tabs attach to session servers, how a tab's core starts, what
//!   a wake of an attached tab does, End Session's prompt and the session picker's rows.
//! - [`mod@tab_bar_slot`]: whether the tab bar sits below the header bar or inside it.
//! - [`mod@terminal`]: how a terminal pane paints its session and routes its input.
//! - [`mod@save_ui`]: the Save and Save As rules.
//! - [`actions`]: the action namespace and accelerator table as data.
//!
//! The windowed application restores its state at launch and persists it as it
//! runs: [`app::run`] activates a [`mod@coordinator`], which opens the ONE
//! `wolf_core::AppStateStore` over `wolf.sqlite` before any widget exists and turns
//! the saved window state into one [`RestorePlan`] per saved window, frontmost
//! first (window size, active tab, minimized, and one [`state_seam::TabPlan`] per
//! saved tab at its own directory). Each [`mod@window`] opens every saved tab: one attached
//! to a session whose server holds its tab shows that tab, and any other restores its saved
//! tab through core's pane model (`WolfCore::restore_panes`). Each tab's core captures and
//! posts its own tab to the store, handed what only the front-end holds through
//! [`persistence`]; the
//! window names its tabs in an entry and the coordinator orders the entries by the
//! [`mod@stacking`] order it keeps from focus changes and submits them.
//!
//! [`window::build`] builds an `adw::ApplicationWindow` with a
//! header bar whose editor area is a **native pane view** ([`pane_view`]) — a tree
//! of nested `gtk::Paned`s with one `gtk::Overlay` host per Neovim window, whose main
//! child is that pane's `gtk::DrawingArea` and whose only overlay child is a
//! `webkit6::WebView`, present exactly while the pane shows a rendered Markdown page,
//! laid out from the pane layout core publishes — plus a bottom **cmdline strip** showing the
//! command line, with the message toast and the completion popup as the pane view's
//! two overlay surfaces above it (the command line, messages and completions all live
//! outside the window grids under `ext_multigrid`, which is why these surfaces exist).
//! It attaches each tab to its core ([`mod@tab_core`]), a session server's client or a
//! [`wolf_core::WolfCore`] in the app, paints each pane's grid via [`grid_canvas`],
//! routes keys via [`gdk_key`] and pointer events via [`mouse`] and [`cell_at`],
//! sends every pane operation to core, resizes each grid via [`grid_size_for`], and — through
//! [`shell`] — installs a `gio` action namespace shared by the GNOME primary menu and the
//! accelerator table, shows an empty state when no project is open, and drains
//! `WolfCore::drain_commands()` on every wake. Files are opened via Neovim commands
//! (`:e`), the picker/tree, or the menu's native Open File / Open Folder dialogs, and
//! saved through `wolf_core::InputEvent::Save` / `InputEvent::SaveBufferAs` — the primary
//! menu's Save and Save As items and `Ctrl+Shift+S`, with Save As (and Save on a
//! nameless buffer) presenting a native dialog of its own
//! ([`mod@save_ui`]). Click-to-position, drag-to-select, a pane drag, the scrollbar and
//! vertical scroll ARE wired (per-pane, in [`pane_view`]); horizontal scroll, the
//! non-primary buttons over an editor pane and kinetic scrolling are not. Theming is
//! ONE-DIRECTIONAL: the configured `appearance` is resolved against the desktop's
//! light/dark preference and pushed into Neovim as `background=dark|light`, with
//! the GTK chrome's colour scheme set to match ([`mod@appearance`]), and Neovim's
//! colours reach the header bar, the tab bar and an empty tab's view
//! ([`mod@titlebar_background`]) — but
//! no OS COLOUR is read into Neovim's highlight groups. What remains
//! deferred is a native command line as Adw widgets: the one-row strip,
//! the message toast and the `ext_popupmenu` completion popup are all painted from
//! the folded `Snapshot::cmdline` / `Snapshot::toast` / `Snapshot::pum`, never from
//! grid 1, with the toast and the popup as overlay surfaces that cost the pane area
//! no height — so a message taller than its budget scrolls under a pointer gesture
//! rather than growing the strip. The seams above stay free functions and plain
//! value types, so they remain testable without a display.

#![deny(clippy::print_stderr, clippy::print_stdout)]

/// Writes one line to stderr as `eprintln!` does, and discards a failed write.
///
/// `eprintln!` panics when the write fails, as it does once a pipe's reader is gone, and a panic
/// cannot unwind out of a GTK callback, so it aborts the application. The crate denies clippy's
/// `print_stderr` and `print_stdout`, so every line it prints goes through here or a discarded
/// `write_all`. Defined ahead of every `mod`, since a `macro_rules!` macro is in scope only after
/// its definition.
macro_rules! stderr_line {
    ($($arg:tt)*) => {{
        use ::std::io::Write as _;
        let _ = ::std::writeln!(::std::io::stderr(), $($arg)*);
    }};
}

pub mod about;
pub mod actions;
pub mod app;
pub mod appearance;
#[path = "overlays/buffer_picker.rs"]
pub mod buffer_picker;
pub mod cell_metrics_math;
pub mod clipboard_ui;
pub mod cmdline_ui;
pub mod command_action;
pub mod config_seam;
pub mod coordinator;
pub mod crash_overlay;
pub mod cursor;
pub mod drawer;
pub mod editor_inset;
pub mod font_size_ui;
pub mod frame_metrics;
pub mod frame_stats;
pub mod geometry;
pub mod glyph_style;
pub mod grid_canvas;
pub mod im_ui;
pub mod init_lua;
pub mod input;
pub mod layout;
pub mod liveness_ui;
pub mod mouse;
pub mod nav_ui;
pub mod open_folder;
pub mod open_request;
#[path = "overlays/overlay_list.rs"]
pub mod overlay_list;
#[path = "overlays/overlay_style.rs"]
mod overlay_style;
#[path = "preview/page_host.rs"]
pub mod page_host;
#[path = "preview/page_presentation.rs"]
pub mod page_presentation;
#[path = "overlays/palette.rs"]
pub mod palette;
pub mod pane_damage;
pub mod pane_drag;
pub mod pane_mode_ui;
pub mod pane_view;
pub mod persistence;
#[path = "overlays/picker.rs"]
pub mod picker;
#[path = "preview/preview_link.rs"]
pub mod preview_link;
pub mod preview_theme_ui;
#[path = "preview/preview_ui.rs"]
pub mod preview_ui;
#[path = "preview/preview_width.rs"]
pub mod preview_width;
pub mod ready_seam;
pub mod refresh_coalescer;
pub mod refusal;
pub mod remote_ui;
pub mod render;
pub mod save_ui;
pub mod scrollbar;
#[path = "sidebar/search_panel.rs"]
pub mod search_panel;
#[path = "overlays/session_picker.rs"]
pub mod session_picker;
pub mod session_ui;
mod shape_paint;
pub mod shell;
#[path = "sidebar/sidebar.rs"]
pub mod sidebar;
#[path = "sidebar/sidebar_toggles.rs"]
pub mod sidebar_toggles;
pub mod stacking;
pub mod state_seam;
pub mod statusbar_layout;
pub mod tab_bar_slot;
pub mod tab_core;
pub mod tab_view;
pub mod tabs_ui;
pub mod terminal;
#[path = "overlays/terminal_picker.rs"]
pub mod terminal_picker;
pub mod text_dialogs;
pub mod title;
pub mod titlebar_background;
#[path = "sidebar/tree.rs"]
pub mod tree;
#[path = "sidebar/tree_gate.rs"]
pub mod tree_gate;
#[path = "sidebar/tree_view.rs"]
pub mod tree_view;
pub mod wake_pass;
pub mod window;
pub mod window_command;
pub mod workspace;

pub use command_action::{ui_action_for, UiAction};
pub use geometry::{cell_at, grid_size_for};
pub use input::gdk_key;
pub use liveness_ui::{liveness_ui, restart_button_rect, LivenessUi, OverlayMode, RestartOutcome};
pub use render::{paint, CellMetrics};
pub use state_seam::{restore_plans, RestorePlan};
pub use title::{window_title, WINDOW_TITLE_FALLBACK};
pub use workspace::{launch_decision, LaunchDecision};
