//! Terminal sessions owned by core: a pty, a shell, a libghostty-vt emulator and the frame
//! each publishes, named by [`TerminalId`] and shown in Neovim placeholder windows.
//!
//! `specs/terminal-panes.md` is authoritative for what a session is and does;
//! [`crate::api::WolfCore`] carries the session API this module backs.

mod pty;
mod router;
mod session;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use parking_lot::{Mutex, RwLock};

use crate::app_state::TerminalLabel;
use crate::files::SearchRegistry;
use crate::ids::SessionId;
use crate::input::{Key, KeyEvent, MouseButton, Nvim, ScrollDirection};
use crate::layout::{LayoutIntent, SplitOrientation};
use crate::nvim::NvimError;
use crate::pump::PumpTarget;
use crate::render::{Rgb, SharedSnapshot};
use crate::shared::{IntentQueue, TrackedCwd, WakeFn};

pub(crate) use pty::launch_env_undo;
use router::Route;
use session::Session;

pub use wolf_vt::{
    CellWidth as TerminalCellWidth, CursorStyle as TerminalCursorStyle,
    Underline as TerminalUnderline,
};

/// The shortest time between two publishes of one session's frame; the exit publish is
/// exempt.
pub const TERMINAL_PUBLISH_INTERVAL: Duration = Duration::from_millis(8);

/// The rows of scrollback a session keeps. libghostty-vt drops whole pages of it, so a full
/// scrollback holds between this less a page's rows and this.
pub const TERMINAL_SCROLLBACK_LINES: usize = 10_000;

/// The longest a synchronized update (mode 2026) defers publishing before the hold counts
/// as released.
pub const TERMINAL_RENDER_HOLD_MAX: Duration = Duration::from_secs(1);

/// The most bytes of replies to a program's queries a session holds for its pty; a reply past
/// it is dropped.
pub const TERMINAL_REPLY_QUEUE_MAX: usize = 64 * 1024;

/// How long a held `<C-w>` waits for the key after it before it is sent on its own, as
/// Neovim's `timeoutlen`.
pub const TERMINAL_PREFIX_TIMEOUT: Duration = Duration::from_secs(1);

/// How long a hung-up shell has between `SIGHUP` and `SIGKILL`.
pub const TERMINAL_HANGUP_GRACE: Duration = Duration::from_secs(1);

/// A session's size before the first `resize_terminal`.
const DEFAULT_SIZE: (u16, u16) = (80, 24);

/// The cell size in pixels before the first `resize_terminal`.
const DEFAULT_CELL_PX: (u32, u32) = (8, 16);

/// The variable a front-end reads Wolf's terminfo directory from; packaging sets it as a
/// default, so a developer's export wins.
pub const TERMINFO_DIR_ENV: &str = "WOLF_TERMINFO_DIR";

/// The non-empty value of [`TERMINFO_DIR_ENV`], for [`crate::CoreConfig::terminfo_dir`].
pub fn terminfo_dir_from_env() -> Option<PathBuf> {
    std::env::var_os(TERMINFO_DIR_ENV)
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

/// Names a terminal session: allocated from 1 per core, never reused, and stable across
/// Neovim restarts.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct TerminalId(pub u64);

/// Where a session's placeholder goes. A `win` of `0` is Neovim's current window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TerminalTarget {
    /// Show the session in `win`, replacing its buffer.
    Window(i64),
    /// Split `win` and show the session in the new window, reported as a `Split` intent.
    Split {
        win: i64,
        orientation: SplitOrientation,
    },
}

impl TerminalTarget {
    /// The `win` and `split` arguments of `wolf_terminal_bind`.
    pub(crate) fn bind_args(self) -> (i64, &'static str) {
        match self {
            TerminalTarget::Window(win) => (win, ""),
            TerminalTarget::Split { win, orientation } => (
                win,
                match orientation {
                    SplitOrientation::Horizontal => "h",
                    SplitOrientation::Vertical => "v",
                },
            ),
        }
    }
}

/// One live terminal, as [`crate::WolfCore::terminal_list`] reports it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TerminalInfo {
    /// The terminal's id, as [`crate::WolfCore::live_terminals`] lists it.
    pub id: TerminalId,
    /// The basename of the terminal's program, as [`TerminalFrame::shell`].
    pub program: String,
    /// The terminal's name, the one a person gave it else its default.
    pub name: String,
    /// The directory its shell is in, as [`crate::WolfCore::terminal_cwd`] answers.
    pub cwd: Option<PathBuf>,
    /// Whether a program other than the shell holds the pty's foreground.
    pub running: bool,
    /// The window showing it, `None` while it is hidden.
    pub win: Option<i64>,
    /// Whether that window is the drawer.
    pub in_drawer: bool,
}

/// The program a session runs. `None` where one is taken means the user's shell.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TerminalCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// One cell of a [`TerminalFrame`].
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TerminalCell {
    /// The grapheme cluster, `""` for an empty cell or a wide character's spacer.
    pub text: String,
    /// The resolved foreground, `None` for the frame's default. Not swapped for `inverse`.
    pub fg: Option<Rgb>,
    /// The resolved background, as `fg`.
    pub bg: Option<Rgb>,
    pub bold: bool,
    pub faint: bool,
    pub italic: bool,
    #[serde(with = "crate::session::wire::UnderlineDef")]
    pub underline: TerminalUnderline,
    pub strikethrough: bool,
    /// The painter swaps the foreground and background.
    pub inverse: bool,
    /// The painter draws no glyph.
    pub invisible: bool,
    pub blink: bool,
    #[serde(with = "crate::session::wire::CellWidthDef")]
    pub width: TerminalCellWidth,
}

/// The cursor of a [`TerminalFrame`], in viewport cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TerminalCursor {
    pub col: u16,
    pub row: u16,
    pub visible: bool,
    pub blinking: bool,
    #[serde(with = "crate::session::wire::CursorStyleDef")]
    pub style: TerminalCursorStyle,
}

/// The scrollable area of a [`TerminalFrame`], in rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TerminalScrollbar {
    pub total: u64,
    /// The viewport's first row; `total - len` at the bottom.
    pub offset: u64,
    pub len: u64,
}

/// One published picture of a session, which [`crate::WolfCore::terminal_frame`] returns.
/// A front-end repaints the rows whose `row_versions` entry is newer than the version it
/// last painted.
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalFrame {
    /// Monotonic per session.
    pub version: u64,
    pub cols: u16,
    pub rows: u16,
    /// Per row, its `cols` cells. A row that did not change since the frame before shares that
    /// frame's allocation, unless this frame stamps every row, as a resize or a full redraw does.
    pub row_cells: Vec<Arc<[TerminalCell]>>,
    /// Per row, the frame version at which the row last changed.
    pub row_versions: Vec<u64>,
    /// `None` while the cursor is scrolled out of view.
    pub cursor: Option<TerminalCursor>,
    pub default_fg: Rgb,
    pub default_bg: Rgb,
    pub cursor_color: Option<Rgb>,
    /// Per row, the selected columns, inclusive.
    pub selection: Vec<Option<(u16, u16)>>,
    pub scrollbar: TerminalScrollbar,
    /// Whether the program tracks the mouse, so clicks go to it rather than selecting.
    pub mouse_tracking: bool,
    pub title: String,
    /// The directory of the shell's last local `OSC 7` report, decoded and not checked to exist.
    /// A report from another host leaves it as it was.
    pub pwd: Option<PathBuf>,
    /// The basename of the session's program, such as `zsh`.
    pub shell: String,
    /// The exit code, or 128 plus the signal for a signal death; `None` while running.
    pub exited: Option<i32>,
}

impl TerminalFrame {
    /// The cell at `col`, `row`, or `None` outside the frame.
    #[must_use]
    pub fn cell(&self, col: u16, row: u16) -> Option<&TerminalCell> {
        if col >= self.cols || row >= self.rows {
            return None;
        }
        self.row_cells.get(usize::from(row))?.get(usize::from(col))
    }

    /// Row `row`'s text, an empty cell or a spacer as one space, trailing spaces trimmed.
    #[must_use]
    pub fn row_text(&self, row: u16) -> String {
        if row >= self.rows {
            return String::new();
        }
        let mut text: String = (0..self.cols)
            .filter_map(|col| self.cell(col, row))
            .map(|cell| {
                if cell.text.is_empty() {
                    " "
                } else {
                    cell.text.as_str()
                }
            })
            .collect();
        text.truncate(text.trim_end_matches(' ').len());
        text
    }
}

/// What a mouse event does, for [`TerminalMouseEvent`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TerminalMouseKind {
    Press,
    Release,
    Motion,
}

/// A mouse event over a terminal pane, in pixels from the top-left of its content area.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TerminalMouseEvent {
    pub kind: TerminalMouseKind,
    /// `None` for motion with no button held.
    pub button: Option<MouseButton>,
    pub x: f32,
    pub y: f32,
    /// Bypasses the program's mouse tracking, so a drag selects.
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// A wheel scroll over a terminal pane, at a pixel position as [`TerminalMouseEvent`].
/// `Left` and `Right` are ignored.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TerminalScrollEvent {
    pub direction: ScrollDirection,
    pub lines: u16,
    pub x: f32,
    pub y: f32,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// The colours sessions take from the editor: its default foreground and background, the
/// `WolfCursor` background, and `g:terminal_color_0` to `_15`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TerminalColours {
    pub(crate) fg: Option<Rgb>,
    pub(crate) bg: Option<Rgb>,
    pub(crate) cursor: Option<Rgb>,
    pub(crate) ansi: [Option<Rgb>; 16],
}

/// Every session of one core, and what the sessions need from the rest of it.
pub(crate) struct TerminalRegistry {
    me: Weak<TerminalRegistry>,
    sessions: Mutex<BTreeMap<TerminalId, Arc<Session>>>,
    /// Each registered session's number and the name a person gave it.
    labels: Mutex<BTreeMap<TerminalId, TerminalLabel>>,
    /// How many terminals this core has started, which a restore raises.
    started: AtomicU64,
    /// The terminal the drawer shows or last showed, which may have exited or moved to a pane;
    /// see [`drawer`](Self::drawer).
    drawer: Mutex<Option<TerminalId>>,
    next_id: AtomicU64,
    colours: Mutex<TerminalColours>,
    shutting_down: AtomicBool,
    wake: WakeFn,
    runtime: tokio::runtime::Handle,
    snapshot: SharedSnapshot,
    intents: IntentQueue,
    search_registry: Arc<SearchRegistry>,
    tracked_cwd: TrackedCwd,
    fallback_cwd: PathBuf,
    terminfo_dir: Option<PathBuf>,
    /// The session every terminal started from here runs in; it outlives a Neovim restart.
    session: Mutex<Option<SessionId>>,
    /// The pump's current Neovim handle, which a restart swaps; set once after spawn.
    rpc: OnceLock<Arc<RwLock<PumpTarget>>>,
}

/// What [`TerminalRegistry::new`] takes from the core.
pub(crate) struct RegistryParts {
    pub(crate) wake: WakeFn,
    pub(crate) runtime: tokio::runtime::Handle,
    pub(crate) snapshot: SharedSnapshot,
    pub(crate) intents: IntentQueue,
    pub(crate) search_registry: Arc<SearchRegistry>,
    pub(crate) tracked_cwd: TrackedCwd,
    pub(crate) fallback_cwd: PathBuf,
    pub(crate) terminfo_dir: Option<PathBuf>,
}

impl TerminalRegistry {
    pub(crate) fn new(parts: RegistryParts) -> Arc<Self> {
        Arc::new_cyclic(|me| TerminalRegistry {
            me: me.clone(),
            sessions: Mutex::new(BTreeMap::new()),
            labels: Mutex::new(BTreeMap::new()),
            started: AtomicU64::new(0),
            drawer: Mutex::new(None),
            next_id: AtomicU64::new(1),
            colours: Mutex::new(TerminalColours::default()),
            shutting_down: AtomicBool::new(false),
            wake: parts.wake,
            runtime: parts.runtime,
            snapshot: parts.snapshot,
            intents: parts.intents,
            search_registry: parts.search_registry,
            tracked_cwd: parts.tracked_cwd,
            fallback_cwd: parts.fallback_cwd,
            terminfo_dir: parts.terminfo_dir,
            session: Mutex::new(None),
            rpc: OnceLock::new(),
        })
    }

    /// Gives the registry the pump's handle cell, which its tasks call Neovim through.
    pub(crate) fn attach_rpc(&self, target: Arc<RwLock<PumpTarget>>) {
        let _ = self.rpc.set(target);
    }

    /// The current Neovim handle, `None` before [`attach_rpc`](Self::attach_rpc).
    fn nvim(&self) -> Option<Nvim> {
        self.rpc.get().map(|target| target.read().nvim.clone())
    }

    /// The cwd a session starts in when nothing names one: the tab's cwd, else Neovim's live
    /// cwd, else the core's configured one.
    pub(crate) fn tab_cwd(&self) -> PathBuf {
        let tab = self.snapshot.read().tab_cwd.clone();
        tab.or_else(|| self.tracked_cwd.read().clone())
            .unwrap_or_else(|| self.fallback_cwd.clone())
    }

    /// Gives every session started after the call `WOLF_SESSION_ID` set to `id`.
    pub(crate) fn set_session_id(&self, id: SessionId) {
        *self.session.lock() = Some(id);
    }

    /// The ID the sessions started from here carry, `None` before the first
    /// [`set_session_id`](Self::set_session_id).
    pub(crate) fn session_id(&self) -> Option<SessionId> {
        *self.session.lock()
    }

    /// Spawns `command` (the user's shell for `None`) in `cwd` and registers the session,
    /// its first frame published, with the terminfo directory and session ID the registry holds.
    /// It takes `saved`'s number and name, raising the count to that number, else the next
    /// number. Fails when the pty or the program cannot be started.
    pub(crate) fn spawn(
        &self,
        command: Option<TerminalCommand>,
        cwd: &Path,
        saved: Option<TerminalLabel>,
    ) -> std::io::Result<TerminalId> {
        let id = TerminalId(self.next_id.fetch_add(1, Ordering::SeqCst));
        let command = command.unwrap_or_else(pty::default_command);
        let colours = *self.colours.lock();
        let session = Session::start(
            id,
            command,
            cwd,
            pty::ShellEnv {
                terminfo: self.terminfo_dir.as_deref(),
                session: *self.session.lock(),
            },
            &colours,
            self.wake.clone(),
            self.me.clone(),
        )?;
        let label = match saved {
            Some(label) => {
                self.started.fetch_max(label.number, Ordering::SeqCst);
                label
            }
            None => TerminalLabel {
                number: self.started.fetch_add(1, Ordering::SeqCst) + 1,
                name: None,
            },
        };
        self.register(session, label, colours);
        Ok(id)
    }

    /// Inserts a started session's label, then the session, then gives it the current colours
    /// when they changed since `started`, under the colours lock, so a change made during the
    /// start is never lost.
    fn register(&self, session: Arc<Session>, label: TerminalLabel, started: TerminalColours) {
        self.labels.lock().insert(session.id, label);
        self.sessions.lock().insert(session.id, session.clone());
        let colours = self.colours.lock();
        if *colours != started {
            session.set_colours(&colours);
        }
    }

    /// The terminal Toggle Terminal shows: the drawer's, while it runs and no pane shows it,
    /// else a new one of the user's shell in the tab's cwd, which becomes the drawer's and takes
    /// `saved`'s number and name. Spawning opens a pty and forks and execs, never an RPC.
    pub(crate) fn drawer_pick(&self, saved: Option<TerminalLabel>) -> std::io::Result<TerminalId> {
        let mut drawer = self.drawer.lock();
        if let Some(id) = drawer.filter(|id| self.is_live(*id) && !self.in_pane(*id)) {
            return Ok(id);
        }
        let id = self.spawn(None, &self.tab_cwd(), saved)?;
        *drawer = Some(id);
        Ok(id)
    }

    /// Whether a window other than the drawer shows terminal `id`.
    fn in_pane(&self, id: TerminalId) -> bool {
        self.snapshot
            .read()
            .win_buffers
            .values()
            .any(|buffer| buffer.terminal == Some(id) && !buffer.is_drawer)
    }

    /// Records `id` as the terminal the drawer shows.
    pub(crate) fn note_drawer(&self, id: TerminalId) {
        *self.drawer.lock() = Some(id);
    }

    /// The terminal the drawer shows or last showed, while it runs.
    pub(crate) fn drawer(&self) -> Option<TerminalId> {
        let drawer = *self.drawer.lock();
        drawer.filter(|id| self.is_live(*id))
    }

    /// The directory session `id`'s shell is in: its last local `OSC 7` report once the
    /// session's reader found it to exist, else the operating system's view, unchecked. `None`
    /// for an unknown session or an unreadable cwd. No path is checked on the calling thread.
    pub(crate) fn shell_cwd(&self, id: TerminalId) -> Option<PathBuf> {
        self.get(id)?.shell_cwd()
    }

    fn get(&self, id: TerminalId) -> Option<Arc<Session>> {
        self.sessions.lock().get(&id).cloned()
    }

    pub(crate) fn frame(&self, id: TerminalId) -> Option<Arc<TerminalFrame>> {
        self.get(id).map(|session| session.frame())
    }

    /// Every session's latest frame, ascending by id.
    pub(crate) fn frames(&self) -> Vec<(TerminalId, Arc<TerminalFrame>)> {
        let sessions: Vec<(TerminalId, Arc<Session>)> = self
            .sessions
            .lock()
            .iter()
            .map(|(id, session)| (*id, session.clone()))
            .collect();
        sessions
            .into_iter()
            .map(|(id, session)| (id, session.frame()))
            .collect()
    }

    /// Whether `id` names a running session.
    pub(crate) fn is_live(&self, id: TerminalId) -> bool {
        self.get(id).is_some_and(|session| !session.has_exited())
    }

    /// The running sessions, ascending.
    pub(crate) fn live(&self) -> Vec<TerminalId> {
        let sessions: Vec<Arc<Session>> = self.sessions.lock().values().cloned().collect();
        sessions
            .into_iter()
            .filter(|session| !session.has_exited())
            .map(|session| session.id)
            .collect()
    }

    /// Every live terminal, ascending, with where it shows.
    pub(crate) fn list(&self) -> Vec<TerminalInfo> {
        let sessions: Vec<Arc<Session>> = self.sessions.lock().values().cloned().collect();
        sessions
            .into_iter()
            .filter(|session| !session.has_exited())
            .map(|session| {
                let win = self.placeholder_win(session.id);
                let in_drawer = win.is_some_and(|win| self.is_drawer_win(win));
                let name = self.session_name(&session);
                TerminalInfo {
                    id: session.id,
                    program: session.shell.clone(),
                    name,
                    cwd: session.shell_cwd(),
                    running: session.runs_program(),
                    win,
                    in_drawer,
                }
            })
            .collect()
    }

    /// The program each live terminal runs in its foreground other than its shell, ascending by
    /// id, as [`Session::foreground_program`] names it.
    pub(crate) fn running_programs(&self) -> Vec<String> {
        let sessions: Vec<Arc<Session>> = self.sessions.lock().values().cloned().collect();
        sessions
            .into_iter()
            .filter(|session| !session.has_exited())
            .filter_map(|session| session.foreground_program())
            .collect()
    }

    /// Whether window `win` is the drawer, by the snapshot.
    fn is_drawer_win(&self, win: i64) -> bool {
        self.snapshot
            .read()
            .win_buffers
            .get(&win)
            .is_some_and(|buffer| buffer.is_drawer)
    }

    /// Terminal `id`'s name, for a terminal pane's status bar; `None` for an unknown session.
    pub(crate) fn name(&self, id: TerminalId) -> Option<String> {
        let session = self.get(id)?;
        Some(self.session_name(&session))
    }

    /// `session`'s name, its default while it has no label.
    fn session_name(&self, session: &Session) -> String {
        let label = self.labels.lock().get(&session.id).cloned();
        match label {
            Some(label) => display_name(&session.shell, &label),
            None => session.shell.clone(),
        }
    }

    /// Each running terminal's name, ascending by id. Brief locks and no syscall, since a
    /// server reads it on every wake.
    pub(crate) fn names(&self) -> Vec<(TerminalId, String)> {
        let sessions: Vec<Arc<Session>> = self.sessions.lock().values().cloned().collect();
        let labels = self.labels.lock().clone();
        sessions
            .into_iter()
            .filter(|session| !session.has_exited())
            .map(|session| {
                let name = match labels.get(&session.id) {
                    Some(label) => display_name(&session.shell, label),
                    None => session.shell.clone(),
                };
                (session.id, name)
            })
            .collect()
    }

    /// Terminal `id`'s number and the name a person gave it, `None` for an unknown session.
    pub(crate) fn label(&self, id: TerminalId) -> Option<TerminalLabel> {
        self.labels.lock().get(&id).cloned()
    }

    /// How many terminals this core has started, a restore's saved count included.
    pub(crate) fn started(&self) -> u64 {
        self.started.load(Ordering::SeqCst)
    }

    /// Raises the count of started terminals to `started`, never lowering it, so a restore
    /// hands out no number its saved tab's terminals took.
    pub(crate) fn restore_started(&self, started: u64) {
        self.started.fetch_max(started, Ordering::SeqCst);
    }

    /// Names running terminal `id` `name`, trimmed, or gives it its default name when that
    /// leaves nothing; `false` and nothing renamed when no running terminal is `id`.
    pub(crate) fn rename(&self, id: TerminalId, name: &str) -> bool {
        let name = name.trim();
        let live = self.is_live(id);
        let mut labels = self.labels.lock();
        match labels.get_mut(&id).filter(|_| live) {
            Some(label) => {
                label.name = (!name.is_empty()).then(|| name.to_owned());
                true
            }
            None => false,
        }
    }

    pub(crate) fn key(&self, id: TerminalId, key: KeyEvent) {
        let Some(session) = self.get(id) else { return };
        self.dismiss_toast();
        match session.key(key) {
            Some(Route::Split(orientation)) => self.router_split(session, orientation),
            Some(Route::Close) => self.router_close(id),
            Some(Route::Focus(dir)) => {
                if let Some(from) = self.placeholder_win(id) {
                    self.intents
                        .lock()
                        .push(LayoutIntent::FocusDir { dir, from });
                    (self.wake)();
                }
            }
            _ => {}
        }
    }

    /// Sends `text` to session `id`. Exactly one printable ASCII character goes through
    /// [`key`](Self::key) as a key with no modifier, so the `<C-w>` router sees a typed letter
    /// whichever path delivered it; anything else goes to the session as it is.
    pub(crate) fn text(&self, id: TerminalId, text: &str) {
        let mut chars = text.chars();
        if let (Some(c @ ' '..='~'), None) = (chars.next(), chars.next()) {
            self.key(
                id,
                KeyEvent {
                    key: Key::Char(c),
                    ctrl: false,
                    shift: false,
                    alt: false,
                    meta: false,
                },
            );
            return;
        }
        if let Some(session) = self.get(id) {
            self.dismiss_toast();
            session.text(text);
        }
    }

    pub(crate) fn paste(&self, id: TerminalId, text: &str) {
        if let Some(session) = self.get(id) {
            self.dismiss_toast();
            session.paste(text);
        }
    }

    /// `event` at cells of `cell_px` pixels, which the session reads at its own cell size.
    pub(crate) fn mouse(&self, id: TerminalId, event: TerminalMouseEvent, cell_px: (u32, u32)) {
        if let Some(session) = self.get(id) {
            if event.kind == TerminalMouseKind::Press {
                self.dismiss_toast();
            }
            session.mouse(event, cell_px);
        }
    }

    /// `event` at cells of `cell_px` pixels, which the session reads at its own cell size.
    pub(crate) fn scroll(&self, id: TerminalId, event: TerminalScrollEvent, cell_px: (u32, u32)) {
        if let Some(session) = self.get(id) {
            self.dismiss_toast();
            session.scroll(event, cell_px);
        }
    }

    /// Moves session `id`'s viewport to row `offset` of its scrollback and dismisses a showing
    /// toast, as a wheel scroll does; an unknown id is ignored.
    pub(crate) fn scroll_to(&self, id: TerminalId, offset: u64) {
        if let Some(session) = self.get(id) {
            session.scroll_to(offset);
            self.dismiss_toast()
        }
    }

    /// Reports focus to the program, and on a loss forces a path-less file-tree rescan:
    /// every exit from a terminal pane passes a focus loss, and its shell may have
    /// changed files.
    pub(crate) fn focus(&self, id: TerminalId, gained: bool) {
        if let Some(session) = self.get(id) {
            session.focus(gained);
        }
        if !gained {
            self.search_registry.notify_fs_changed(PathBuf::new(), true);
        }
    }

    /// Marks session `id` shown or not; an unknown id is ignored.
    pub(crate) fn set_shown(&self, id: TerminalId, shown: bool) {
        if let Some(session) = self.get(id) {
            session.set_shown(shown);
        }
    }

    pub(crate) fn resize(&self, id: TerminalId, size: (u16, u16), cell_px: (u32, u32)) {
        if let Some(session) = self.get(id) {
            session.resize(size, cell_px);
        }
    }

    pub(crate) fn selection_text(&self, id: TerminalId) -> Option<String> {
        self.get(id)?.selection_text()
    }

    /// Hangs a running session up, shown or hidden, after which its exit closes its panes;
    /// removes an exited one.
    pub(crate) fn close(&self, id: TerminalId) {
        let Some(session) = self.get(id) else { return };
        if session.has_exited() {
            self.remove(id);
        } else {
            session.request_hangup();
        }
    }

    /// Takes a session out of the registry, hanging it up if it still runs.
    pub(crate) fn remove(&self, id: TerminalId) {
        let removed = self.sessions.lock().remove(&id);
        self.labels.lock().remove(&id);
        if let Some(session) = removed {
            session.mark_removed();
            if !session.has_exited() {
                session.request_hangup();
            }
        }
    }

    /// The editor's default colours changed; every session and every later one takes them.
    pub(crate) fn set_default_colours(&self, fg: Option<Rgb>, bg: Option<Rgb>) {
        let colours = {
            let mut colours = self.colours.lock();
            if (colours.fg, colours.bg) == (fg, bg) {
                return;
            }
            colours.fg = fg;
            colours.bg = bg;
            *colours
        };
        self.push_colours(&colours);
    }

    /// The theme's cursor and `ANSI` colours changed.
    pub(crate) fn set_theme_colours(&self, cursor: Option<Rgb>, ansi: [Option<Rgb>; 16]) {
        let colours = {
            let mut colours = self.colours.lock();
            if (colours.cursor, colours.ansi) == (cursor, ansi) {
                return;
            }
            colours.cursor = cursor;
            colours.ansi = ansi;
            *colours
        };
        self.push_colours(&colours);
    }

    fn push_colours(&self, colours: &TerminalColours) {
        let sessions: Vec<Arc<Session>> = self.sessions.lock().values().cloned().collect();
        for session in sessions {
            session.set_colours(colours);
        }
    }

    /// Hangs every session up and returns once every shell is reaped.
    pub(crate) fn shutdown(&self) {
        self.shutting_down.store(true, Ordering::SeqCst);
        let sessions: Vec<Arc<Session>> = std::mem::take(&mut *self.sessions.lock())
            .into_values()
            .collect();
        self.labels.lock().clear();
        for session in &sessions {
            session.mark_removed();
            session.request_hangup();
        }
        for session in &sessions {
            session.join_reader();
        }
    }

    /// The window showing session `id`: the active window if it does, else one on screen,
    /// else any. `None` when no window shows it.
    fn placeholder_win(&self, id: TerminalId) -> Option<i64> {
        let snap = self.snapshot.read();
        let mut wins: Vec<i64> = snap
            .win_buffers
            .iter()
            .filter(|(_, buffer)| buffer.terminal == Some(id))
            .map(|(win, _)| *win)
            .collect();
        wins.sort_unstable();
        if let Some(active) = snap.active_win.filter(|active| wins.contains(active)) {
            return Some(active);
        }
        let on_screen = wins.iter().copied().find(|win| {
            snap.windows
                .values()
                .any(|info| info.win == *win && !info.hidden)
        });
        on_screen.or_else(|| wins.first().copied())
    }

    /// A typed `:terminal`: a new session of the user's shell in the tab's cwd, shown in
    /// `win` in place of its buffer. Runs on the runtime, as
    /// [`router_split`](Self::router_split) does.
    pub(crate) fn open_in_window(&self, win: i64) {
        let (Some(registry), Some(nvim)) = (self.me.upgrade(), self.nvim()) else {
            return;
        };
        self.runtime.spawn(async move {
            let target = TerminalTarget::Window(win);
            if let Err(e) = spawn_and_bind(registry, nvim, None, None, target, None).await {
                tracing::warn!("`:terminal` could not show its terminal: {e}");
            }
        });
    }

    /// Dismisses a showing toast that is not a prompt, on the runtime: the calling front-end
    /// thread may hold a snapshot read guard, which a blocking write here would deadlock on.
    fn dismiss_toast(&self) {
        let snapshot = self.snapshot.clone_handle();
        let wake = self.wake.clone();
        self.runtime.spawn(async move {
            crate::pump::dismiss_toast_and_wake(&snapshot, &wake).await;
        });
    }

    /// A split command in session `id`'s pane, sent back by `wolf_split_pane` as the
    /// `wolf_terminal_split` notification: the split [`router_split`](Self::router_split)
    /// makes. An unknown session is ignored.
    pub(crate) fn split_session(&self, id: TerminalId, orientation: SplitOrientation) {
        if let Some(session) = self.get(id) {
            self.router_split(session, orientation);
        }
    }

    /// `<C-w>s`, `<C-w>v` or a split command: a new session running the origin's program
    /// again, in the origin shell's directory, shown in a split of the origin's pane. Ignored
    /// for the terminal the drawer shows, since the front-ends keep the drawer outside their
    /// pane trees.
    fn router_split(&self, origin: Arc<Session>, orientation: SplitOrientation) {
        let (Some(registry), Some(win), Some(nvim)) = (
            self.me.upgrade(),
            self.placeholder_win(origin.id),
            self.nvim(),
        ) else {
            return;
        };
        if self.is_drawer_win(win) {
            return;
        }
        self.runtime.spawn(async move {
            let cwd = origin.shell_cwd().filter(|dir| dir.is_dir());
            let command = Some(origin.command.clone());
            let target = TerminalTarget::Split { win, orientation };
            if let Err(e) = spawn_and_bind(registry, nvim, command, cwd, target, None).await {
                tracing::warn!("a terminal split could not show its terminal: {e}");
            }
        });
    }

    /// `<C-w>c` or `<C-w>q`: closes the session's pane unless it is its tabpage's last.
    fn router_close(&self, id: TerminalId) {
        let (Some(win), Some(nvim)) = (self.placeholder_win(id), self.nvim()) else {
            return;
        };
        self.runtime.spawn(async move {
            if let Err(e) = crate::nvim::terminal_close(nvim, win).await {
                tracing::warn!("closing terminal pane {win} failed: {e}");
            }
        });
    }

    /// A session's shell exited: closes every window showing it and deletes its placeholder,
    /// then removes the session, whatever Neovim answered.
    fn session_exited(&self, id: TerminalId) {
        if self.shutting_down.load(Ordering::SeqCst) {
            return;
        }
        let (Some(registry), Some(nvim)) = (self.me.upgrade(), self.nvim()) else {
            self.remove(id);
            return;
        };
        self.runtime.spawn(async move {
            if let Err(e) = crate::nvim::terminal_exited(nvim, id.0).await {
                tracing::warn!("closing exited terminal {}'s windows failed: {e}", id.0);
            }
            registry.remove(id);
        });
    }
}

/// Starts `command` (the user's shell for `None`) and shows it in `target`, returning its id.
/// It starts in `cwd`, else in the tab's cwd, and takes `saved`'s number and name when given.
/// `Ok(None)` when it could not start, which is logged, or Neovim bound nothing; the terminal is
/// removed then and on an error. Spawning is a pty and a fork on the calling task, never an RPC.
pub(crate) async fn spawn_and_bind(
    registry: Arc<TerminalRegistry>,
    nvim: Nvim,
    command: Option<TerminalCommand>,
    cwd: Option<PathBuf>,
    target: TerminalTarget,
    saved: Option<TerminalLabel>,
) -> Result<Option<TerminalId>, NvimError> {
    let cwd = cwd.unwrap_or_else(|| registry.tab_cwd());
    let id = match registry.spawn(command, &cwd, saved) {
        Ok(id) => id,
        Err(e) => {
            tracing::warn!("a terminal could not start: {e}");
            return Ok(None);
        }
    };
    match bind(nvim, id, target).await {
        Ok(true) => Ok(Some(id)),
        Ok(false) => {
            registry.remove(id);
            Ok(None)
        }
        Err(e) => {
            registry.remove(id);
            Err(e)
        }
    }
}

/// A terminal's default name: its program's basename `shell` for number 1, else `shell` with
/// its number in parentheses (`specs/terminal-panes.md#terminal-names`).
fn default_name(shell: &str, number: u64) -> String {
    if number == 1 {
        shell.to_owned()
    } else {
        format!("{shell} ({number})")
    }
}

/// A terminal's name: the one a person gave it, else its default name.
fn display_name(shell: &str, label: &TerminalLabel) -> String {
    label
        .name
        .clone()
        .unwrap_or_else(|| default_name(shell, label.number))
}

/// Shows terminal `id` in `target` through `wolf_terminal_bind`, which moves it from any
/// other window; whether Neovim bound it.
pub(crate) async fn bind(
    nvim: Nvim,
    id: TerminalId,
    target: TerminalTarget,
) -> Result<bool, NvimError> {
    let (win, split) = target.bind_args();
    Ok(crate::nvim::terminal_bind(nvim, id.0, win, split).await? != 0)
}

impl Drop for TerminalRegistry {
    fn drop(&mut self) {
        for session in self.sessions.get_mut().values() {
            session.mark_removed();
            session.request_hangup();
        }
    }
}
