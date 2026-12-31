//! The header bar's pane mode group: three toggles, Edit, Edit in Place and Preview, that show
//! the kind of the selected tab's active pane and switch it (`specs/window-toolbar.md`).
//!
//! [`reading`], [`switch_target`], [`segment_at`], [`icons_dir`] and the names are pure;
//! [`PaneModeToggles`] is the GTK glue, as [`crate::sidebar_toggles`] separates them. Only the
//! shell sets the group, from a [`reading`] of the active pane, so every route that changes the
//! pane moves it, and a click whose command changes nothing leaves it as it was.
//!
//! ## The group's own activation is bypassed
//!
//! As on the sidebar's group, a capture-phase `gtk::GestureClick` claims every primary press,
//! and on release maps the pointer's third of the homogeneous group to a toggle with
//! [`segment_at`]. Nothing connects to the group's `active`, so [`PaneModeToggles::show`] cannot
//! re-enter the click path, and the group never takes focus, so the keys stay the pane's.
//!
//! ## The icons
//!
//! Each toggle shows a symbolic icon of `resources/icons/toolbar/`, which GTK draws in the
//! header bar's text colour. [`PaneModeToggles::build`] adds [`process_icons_dir`] to the
//! display's icon theme once, so the toggles find their icons by name: beside the executable
//! once installed, else in the checkout this crate was built from.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use adw::prelude::*;
use wolf_core::Command;

/// The kind of a document pane, which the toggle of the same name shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneMode {
    /// An Edit pane, showing the plain character grid.
    Edit,
    /// An Edit in place pane.
    EditInPlace,
    /// A Preview pane.
    Preview,
}

/// The modes in toggle order, left to right.
pub const MODES: [PaneMode; 3] = [PaneMode::Edit, PaneMode::EditInPlace, PaneMode::Preview];

/// Where an installed Wolf keeps the group's icons, relative to the directory holding the
/// executable: `flake.nix` installs them there, and `packaged_layout.rs` joins this onto the
/// package's `bin/`.
pub const INSTALLED_ICONS_RELATIVE: &str = "../share/wolf/icons";

/// Where the checkout keeps the group's icons, relative to this crate's manifest directory.
pub const CHECKOUT_ICONS_RELATIVE: &str = "../../resources/icons/toolbar";

/// What the group reads of the active pane: reads of the layout the pane view last read, of its
/// terminal panes and of core's snapshot, none of them a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reads {
    /// Whether the tab has an active pane.
    pub has_pane: bool,
    /// Whether the active pane is the drawer's.
    pub drawer: bool,
    /// Whether the active pane shows a terminal session.
    pub terminal: bool,
    /// Whether the active pane's window shows a preview, by the snapshot's `previews`.
    pub preview: bool,
    /// Whether the layout has the active pane edit in place.
    pub edits_in_place: bool,
    /// Whether Neovim's current buffer, the one `markdown` reads, is no preview scratch and is
    /// the buffer the active pane's window shows: Neovim's current window is another while a
    /// focus request is in flight.
    pub current_is_panes: bool,
    /// Whether Neovim's current buffer's `filetype` is `markdown`.
    pub markdown: bool,
}

/// What a refresh does to the group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// Selects `mode`'s toggle, or for `None` disables the group with nothing selected.
    Mode(Option<PaneMode>),
    /// Leaves the group as it is, since the reads describe no one moment of the pane.
    Hold,
}

/// The group's reading of `reads`, taken while the snapshot's generation went from `since` to
/// `now`, where `since` was read before the sync whose layout they read.
///
/// A moved generation holds the group, since the layout then lags what the snapshot says, and so
/// does an edit pane whose window Neovim's current buffer is not. Each hold ends at the wake that
/// brings the reads together. A terminal, the drawer and a tab with no pane disable the group; a
/// preview selects Preview; an edit pane on Markdown selects Edit in Place or Edit by its mode,
/// and on any other buffer disables the group.
#[must_use]
pub fn reading(reads: Reads, since: u64, now: u64) -> Reading {
    if now != since {
        return Reading::Hold;
    }
    if !reads.has_pane || reads.drawer || reads.terminal {
        return Reading::Mode(None);
    }
    if reads.preview {
        return Reading::Mode(Some(PaneMode::Preview));
    }
    if !reads.current_is_panes {
        return Reading::Hold;
    }
    if !reads.markdown {
        return Reading::Mode(None);
    }
    let mode = if reads.edits_in_place {
        PaneMode::EditInPlace
    } else {
        PaneMode::Edit
    };
    Reading::Mode(Some(mode))
}

/// The mode a click on toggle `segment` switches the pane to while the group shows `shown`:
/// `None` for the selected toggle, a segment out of range and a group that shows no mode.
#[must_use]
pub fn switch_target(segment: i64, shown: Option<PaneMode>) -> Option<PaneMode> {
    let shown = shown?;
    let clicked = mode_at_segment(segment)?;
    (clicked != shown).then_some(clicked)
}

/// The toggle index of `mode`, counting from the left.
#[must_use]
pub fn segment_of(mode: PaneMode) -> usize {
    MODES.iter().position(|m| *m == mode).unwrap_or(0)
}

/// The mode of toggle `segment`, or `None` for a segment out of range, `-1` included, which is a
/// click outside the group.
#[must_use]
pub fn mode_at_segment(segment: i64) -> Option<PaneMode> {
    usize::try_from(segment)
        .ok()
        .and_then(|index| MODES.get(index).copied())
}

/// The toggle under a group-local `x` in a group `width` wide, or `-1` outside it. Each toggle
/// takes a third, counted from the right when `rtl`; this holds because the group is
/// homogeneous.
#[must_use]
pub fn segment_at(x: f64, width: f64, rtl: bool) -> i64 {
    if !(0.0..width).contains(&x) {
        return -1;
    }
    let third = (x * 3.0 / width).floor() as i64;
    if rtl {
        2 - third
    } else {
        third
    }
}

/// The command a click on `mode`'s toggle runs: the one its Ex command and palette row run.
#[must_use]
pub fn command(mode: PaneMode) -> Command {
    match mode {
        PaneMode::Edit => Command::Edit,
        PaneMode::EditInPlace => Command::EditInPlace,
        PaneMode::Preview => Command::Preview,
    }
}

/// The title the command registry gives `mode`'s command, which its toggle's tooltip shows.
#[must_use]
pub fn title(mode: PaneMode) -> &'static str {
    command(mode).spec().title
}

/// The icon name of `mode`'s toggle: its file's name in `resources/icons/toolbar/`, without
/// `.svg`. The `-symbolic` ending is what has GTK draw it in the text colour.
#[must_use]
pub fn icon_name(mode: PaneMode) -> &'static str {
    match mode {
        PaneMode::Edit => "pane-mode-edit-symbolic",
        PaneMode::EditInPlace => "pane-mode-edit-in-place-symbolic",
        PaneMode::Preview => "pane-mode-preview-symbolic",
    }
}

/// The group's name for `mode`'s toggle.
fn toggle_name(mode: PaneMode) -> &'static str {
    match mode {
        PaneMode::Edit => "edit",
        PaneMode::EditInPlace => "edit-in-place",
        PaneMode::Preview => "preview",
    }
}

/// The directory of the group's icons: `exe_dir` joined with [`INSTALLED_ICONS_RELATIVE`], not
/// normalized, when `is_dir` finds it, else `checkout`.
#[must_use]
pub fn icons_dir(
    exe_dir: Option<&Path>,
    is_dir: impl Fn(&Path) -> bool,
    checkout: &Path,
) -> PathBuf {
    exe_dir
        .map(|dir| dir.join(INSTALLED_ICONS_RELATIVE))
        .filter(|installed| is_dir(installed))
        .unwrap_or_else(|| checkout.to_path_buf())
}

thread_local! {
    /// Whether [`process_icons_dir`] is on the default display's icon theme, which serves every
    /// window, so it is added once.
    static ICONS_INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// The directory this process takes the group's icons from: [`icons_dir`] over the executable's
/// own directory and the checkout this crate was built from.
#[must_use]
pub fn process_icons_dir() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join(CHECKOUT_ICONS_RELATIVE);
    icons_dir(exe_dir.as_deref(), Path::is_dir, &checkout)
}

/// Adds [`process_icons_dir`] to the default display's icon theme on first call.
fn install_icons() {
    ICONS_INSTALLED.with(|installed| {
        if installed.get() {
            return;
        }
        let Some(display) = gtk::gdk::Display::default() else {
            return;
        };
        gtk::IconTheme::for_display(&display).add_search_path(process_icons_dir());
        installed.set(true);
    });
}

/// A handle to the built group, packed into the header bar by [`crate::window`] and set by
/// [`crate::shell`].
#[derive(Clone)]
pub struct PaneModeToggles {
    group: adw::ToggleGroup,
}

impl PaneModeToggles {
    /// Builds the group disabled with no toggle active, first adding the icons' directory to the
    /// display's icon theme; the shell sets it.
    #[must_use]
    pub fn build() -> PaneModeToggles {
        install_icons();
        let group = adw::ToggleGroup::builder()
            .homogeneous(true)
            .can_focus(false)
            .sensitive(false)
            .build();
        for mode in MODES {
            group.add(
                adw::Toggle::builder()
                    .name(toggle_name(mode))
                    .icon_name(icon_name(mode))
                    .tooltip(title(mode))
                    .build(),
            );
        }
        group.set_active_name(None);
        PaneModeToggles { group }
    }

    /// The group, for the header bar's `pack_end`.
    #[must_use]
    pub fn widget(&self) -> gtk::Widget {
        self.group.clone().upcast()
    }

    /// Shows `mode`: its toggle active and the group enabled, or for `None` no toggle active and
    /// the group disabled.
    pub fn show(&self, mode: Option<PaneMode>) {
        self.group.set_active_name(mode.map(toggle_name));
        self.group.set_sensitive(mode.is_some());
    }

    /// Calls `f` with [`segment_at`]'s toggle for each primary click on the group. The group's
    /// own activation never runs; see the module docs.
    pub fn connect_click(&self, f: impl Fn(i64) + 'static) {
        let gesture = gtk::GestureClick::builder()
            .button(gtk::gdk::BUTTON_PRIMARY)
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        gesture.connect_pressed(|gesture, _n_press, _x, _y| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
        });
        gesture.connect_released(move |gesture, _n_press, x, y| {
            let Some(widget) = gesture.widget() else {
                return;
            };
            if !widget.contains(x, y) {
                return;
            }
            let rtl = widget.direction() == gtk::TextDirection::Rtl;
            f(segment_at(x, f64::from(widget.width()), rtl));
        });
        self.group.add_controller(gesture);
    }
}
