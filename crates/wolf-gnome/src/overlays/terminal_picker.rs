//! The GNOME TERMINAL-PICKER overlays for `wolf-gnome`: Show Terminal and Kill Terminal.
//!
//! Trigger: the palette's Show Terminal… and Kill Terminal… rows, and `:WolfShowTerminal` and
//! `:WolfKillTerminal`, which [`crate::shell`] dispatches as
//! [`UiAction::ShowTerminalPicker`](crate::UiAction::ShowTerminalPicker) and
//! [`UiAction::KillTerminalPicker`](crate::UiAction::KillTerminalPicker).
//!
//! Each picker is a search entry over the selected tab's running terminals, as
//! [`WolfCore::terminal_list`] lists them. `Enter` (or a row click) on Show Terminal's list
//! shows the chosen terminal in the active pane, the drawer included, through
//! [`WolfCore::show_terminal`]; on Kill Terminal's it hangs the terminal up through
//! [`WolfCore::close_terminal`]. Either then closes.
//!
//! **The two pickers are two lists behind one handle, never one list with a second action.**
//! Each list's [`Mode`] and placeholder are fixed when it is built, and
//! [`TerminalPickersHandle`] opens one by closing the other.
//!
//! **The rows are fixed at open, so this module has no wake bridge.** `terminal_list` issues no
//! RPC, so the open reads it on the GTK main thread, and a terminal that exits while a list is
//! open keeps its row until the next open. A tab with no running terminal opens nothing:
//! [`open_refusal`] names why, through [`refusal::refuse`].
//!
//! Its pure, display-free seams are [`title`], [`rows`], [`Mode::placeholder`] and
//! [`open_refusal`], tested in `tests/terminal_picker.rs`. The widgets are two
//! [`crate::overlay_list::OverlayList`]s, which own the keys, the selection and the scrolling.

use std::cell::RefCell;
use std::rc::Rc;

#[cfg(doc)]
use wolf_core::WolfCore;
use wolf_core::{TerminalId, TerminalInfo};

use crate::overlay_list::{top_row, Activation, FocusTarget, ListHeight, ListParts, OverlayList};
use crate::refusal;
use crate::tab_view::{with_core, CoreSource};
use crate::title::display_title;
use crate::workspace;

/// What separates a row's program from its directory.
const SEPARATOR: &str = "  ";

/// What ends the row of a terminal a program runs in.
const RUNNING_MARKER: &str = "  (running)";

/// Show Terminal's refusal of a terminal that exited after its picker listed it.
pub const TERMINAL_NOT_SHOWN: &str = "terminal not shown: it has exited";

/// What choosing a row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Show Terminal: shows the chosen terminal in the active pane, the drawer included.
    Show,
    /// Kill Terminal: hangs the chosen terminal up.
    Kill,
}

impl Mode {
    /// The text of the empty search entry.
    #[must_use]
    pub fn placeholder(self) -> &'static str {
        match self {
            Mode::Show => "Show terminal…",
            Mode::Kill => "Kill terminal…",
        }
    }
}

/// One row of a picker: the terminal it names and the text it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The terminal the row names.
    pub id: TerminalId,
    /// The row's text, by [`title`].
    pub title: String,
}

/// The row text of `terminal`: its program, then its directory with `home` shown as `~`, as
/// [`display_title`] shows a window's, then [`RUNNING_MARKER`] while a program runs in it. An
/// unknown directory is left out.
#[must_use]
pub fn title(terminal: &TerminalInfo, home: &str) -> String {
    let mut text = terminal.program.clone();
    let cwd = terminal
        .cwd
        .as_ref()
        .map(|cwd| cwd.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = display_title(&cwd, home);
    if !dir.is_empty() {
        text.push_str(SEPARATOR);
        text.push_str(&dir);
    }
    if terminal.running {
        text.push_str(RUNNING_MARKER);
    }
    text
}

/// The rows for `query`, in `terminals`' order: each terminal whose title holds every
/// whitespace-separated word of `query`, ignoring case. A blank query keeps them all.
#[must_use]
pub fn rows(terminals: &[TerminalInfo], query: &str, home: &str) -> Vec<Row> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    terminals
        .iter()
        .map(|terminal| Row {
            id: terminal.id,
            title: title(terminal, home),
        })
        .filter(|row| {
            let lower = row.title.to_lowercase();
            words.iter().all(|word| lower.contains(word.as_str()))
        })
        .collect()
}

/// Why the picker of `mode` opens nothing over `listed`, the tab's running terminals, as a
/// refusal's message, or `None` when it opens.
#[must_use]
pub fn open_refusal(mode: Mode, listed: &[TerminalInfo]) -> Option<&'static str> {
    if !listed.is_empty() {
        return None;
    }
    Some(match mode {
        Mode::Show => "no terminal shown: this tab has no running terminal",
        Mode::Kill => "no terminal killed: this tab has no running terminal",
    })
}

/// Acts on `row` by `mode` through the selected tab's core, and has the list close. A
/// terminal Show Terminal can no longer show is refused with [`TERMINAL_NOT_SHOWN`].
fn activate(core: &CoreSource, mode: Mode, row: &Row) -> Activation {
    match mode {
        Mode::Show => {
            if with_core(core, |core| core.show_terminal(row.id)) == Some(false) {
                refusal::refuse(core().as_ref(), TERMINAL_NOT_SHOWN);
            }
        }
        Mode::Kill => {
            with_core(core, |core| core.close_terminal(row.id));
        }
    }
    Activation::Close
}

/// One picker: its list, and the terminals its last open listed.
///
/// Like the buffer picker's snapshot, `listed` is not cleared on close: the next open
/// overwrites it before anything reads it.
struct Picker {
    /// The list the picker draws its rows in.
    list: OverlayList<Row>,
    /// The running terminals as the last open listed them, which the list's source filters.
    listed: Rc<RefCell<Vec<TerminalInfo>>>,
}

/// Builds the picker of `mode` as an overlay child of `overlay`, hidden.
fn build_picker(
    overlay: &gtk::Overlay,
    area: FocusTarget,
    core: &CoreSource,
    mode: Mode,
    home: &str,
) -> Picker {
    let listed: Rc<RefCell<Vec<TerminalInfo>>> = Rc::new(RefCell::new(Vec::new()));
    let source = {
        let listed = Rc::clone(&listed);
        let home = home.to_owned();
        Box::new(move |query: &str| rows(&listed.borrow(), query, &home))
    };
    let activate = {
        let core = core.clone();
        Box::new(move |row: Row| activate(&core, mode, &row))
    };
    let list = OverlayList::build(
        overlay,
        ListParts {
            area,
            height: ListHeight::Natural,
            open_selection: top_row,
            placeholder: Some(mode.placeholder()),
            source,
            label: |row: &Row| row.title.clone(),
            activate,
            on_close: None,
        },
    );
    Picker { list, listed }
}

/// The terminal pickers' shared state.
struct PickersInner {
    /// Show Terminal's picker.
    show: Picker,
    /// Kill Terminal's picker.
    kill: Picker,
    /// Resolves the SELECTED tab's core, whose terminals the pickers list and act on. The
    /// shell closes both pickers on every tab switch, so one open never spans two.
    core: CoreSource,
}

impl PickersInner {
    /// The picker of `mode`, then the other one.
    fn pickers(&self, mode: Mode) -> (&Picker, &Picker) {
        match mode {
            Mode::Show => (&self.show, &self.kill),
            Mode::Kill => (&self.kill, &self.show),
        }
    }
}

/// A handle to the built terminal pickers, used by the shell to drive them (the Show Terminal
/// and Kill Terminal commands, close-on-shutdown, the one-overlay-at-a-time rule) and to query
/// whether one currently owns the keyboard (so key forwarding to the core can be suppressed).
#[derive(Clone)]
pub struct TerminalPickersHandle {
    inner: Rc<PickersInner>,
}

impl TerminalPickersHandle {
    /// Opens the picker of `mode` over the selected tab's running terminals, closing the other.
    /// A no-op while that picker is open. A tab with no running terminal opens nothing: the
    /// refusal [`open_refusal`] names goes through [`refusal::refuse`], and no widget is touched.
    pub fn open(&self, mode: Mode) {
        let (picker, other) = self.inner.pickers(mode);
        if picker.list.is_open() {
            return;
        }
        other.list.close();
        let listed = with_core(&self.inner.core, |core| core.terminal_list()).unwrap_or_default();
        if let Some(message) = open_refusal(mode, &listed) {
            refusal::refuse((self.inner.core)().as_ref(), message);
            return;
        }
        *picker.listed.borrow_mut() = listed;
        picker.list.open();
    }

    /// Closes both pickers (idempotent), returning focus to the editor.
    pub fn close(&self) {
        self.inner.show.list.close();
        self.inner.kill.list.close();
    }

    /// Whether either picker is open. The app uses this to decide whether to forward keys to
    /// the core (it must not while a picker has focus).
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.inner.show.list.is_open() || self.inner.kill.list.is_open()
    }
}

/// Builds the Show Terminal and Kill Terminal pickers as overlay children of `overlay`, wires
/// their signals, and returns a [`TerminalPickersHandle`]. Both start hidden.
///
/// `area` resolves the focus-return widget at CLOSE time. See [`FocusTarget`] for why it is a
/// closure.
#[must_use]
pub fn build(overlay: &gtk::Overlay, area: FocusTarget, core: CoreSource) -> TerminalPickersHandle {
    let home = workspace::home_dir()
        .map(|home| home.to_string_lossy().into_owned())
        .unwrap_or_default();
    let show = build_picker(overlay, Rc::clone(&area), &core, Mode::Show, &home);
    let kill = build_picker(overlay, area, &core, Mode::Kill, &home);
    TerminalPickersHandle {
        inner: Rc::new(PickersInner { show, kill, core }),
    }
}
