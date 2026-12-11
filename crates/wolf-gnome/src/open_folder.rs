//! The pure, GTK-free Open Folder seam of `specs/application-state.md` §6: which
//! step opening a directory takes ([`step`]), the plan of the tab it fills or
//! opens ([`plan`], and Open Remote Folder's [`remote_plan`]), and the size a fill applies
//! ([`fill_size`]).
//!
//! The coordinator gathers the live windows and acts on the answer; nothing here
//! touches a widget, a Neovim or the store.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use wolf_core::app_state::{self, Frame, ProjectState, Tab, TabContent, Window, WindowState};
use wolf_core::SessionId;

use crate::coordinator::WindowId;
use crate::session_ui::TabSession;
use crate::stacking::{StackingOrder, TabRecency};
use crate::state_seam::{self, RestorePlan};
use crate::tabs_ui::TabId;

/// One live window, as [`step`] reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveWindow {
    pub id: WindowId,
    /// The tabs in page order, each with its live directory, `""` for an empty tab.
    pub tabs: Vec<(TabId, String)>,
    pub selected: Option<TabId>,
    pub recency: TabRecency,
    /// The machine of each tab on another machine's session, by the name given to `ssh`; a tab
    /// with none is this machine's.
    pub machines: HashMap<TabId, String>,
}

/// The step Open Folder takes for a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// A tab is open on the directory: select it and raise its window.
    Focus { window: WindowId, tab: TabId },
    /// The invoking tab is empty: replace it with a tab on the directory.
    FillCurrent,
    /// Open a new window on the directory.
    NewWindow,
}

/// The step for `directory` on `machine`, `None` for this machine, which is already canonical,
/// from a tab that is empty when `current_empty`. Only the tabs of that machine count.
///
/// The windows are put in `stacking` order, each with its selected tab as the active one
/// (its most recent tab when none is selected) and its tab recency, and handed,
/// directory-only, to [`app_state::project_tab`], so the tab focused is the one §4's rule
/// picks. Live directories, never a tab's saved one, which can name another directory while
/// its core cannot capture.
#[must_use]
pub fn step(
    directory: &str,
    machine: Option<&str>,
    windows: &[LiveWindow],
    stacking: &StackingOrder,
    current_empty: bool,
) -> Step {
    let ids: Vec<WindowId> = windows.iter().map(|w| w.id).collect();
    // A window with no tab names no directory.
    let ordered: Vec<&LiveWindow> = stacking
        .order(&ids)
        .into_iter()
        .filter_map(|id| windows.iter().find(|w| w.id == id && !w.tabs.is_empty()))
        .collect();
    let mut state = WindowState::default();
    let mut recency = Vec::new();
    for window in &ordered {
        let tab_ids: Vec<TabId> = window.tabs.iter().map(|(id, _)| *id).collect();
        let recent = window.recency.indices(&tab_ids);
        let active_tab = window
            .selected
            .and_then(|selected| tab_ids.iter().position(|&id| id == selected))
            .or_else(|| recent.first().copied())
            .unwrap_or(0);
        state.windows.push(Window {
            id: wolf_core::WindowId::random(),
            frame: Frame {
                x: None,
                y: None,
                width: 0.0,
                height: 0.0,
            },
            active_tab,
            tabs: window
                .tabs
                .iter()
                .map(|(id, directory)| Tab {
                    id: wolf_core::TabId::random(),
                    directory: if window.machines.get(id).map(String::as_str) == machine {
                        directory.clone()
                    } else {
                        String::new()
                    },
                    content: TabContent::default(),
                })
                .collect(),
            minimized: false,
        });
        recency.push(recent);
    }
    if let Some((w, t)) = app_state::project_tab(&state, &recency, directory) {
        if let Some((tab, _)) = ordered.get(w).and_then(|window| window.tabs.get(t)) {
            return Step::Focus {
                window: ordered[w].id,
                tab: *tab,
            };
        }
    }
    if current_empty {
        Step::FillCurrent
    } else {
        Step::NewWindow
    }
}

/// The plan of the one tab Open Folder opens on `directory`: a folder tab there
/// whatever [`crate::workspace::launch_decision`] would say of it, since opening a
/// folder is an explicit act.
///
/// From `project`, its saved tab at `directory` and, when the project state has a frame,
/// its stored size, so the stored sidebar setting wins. Without one, a fresh tab and no
/// size, whose sidebar shows by `new_tab_sidebar`, the visibility New Tab captured when it
/// made the tab being filled, and by default when that is `None`.
#[must_use]
pub fn plan(
    directory: &Path,
    project: Option<&ProjectState>,
    new_tab_sidebar: Option<bool>,
) -> RestorePlan {
    let cwd = directory.to_path_buf();
    let (tab, window_size) = match project {
        Some(project) => {
            let saved = Tab {
                id: wolf_core::TabId::random(),
                directory: directory.to_string_lossy().into_owned(),
                content: project.tab.clone(),
            };
            (
                state_seam::saved_tab_plan(&saved, cwd, false),
                project
                    .frame
                    .and_then(|frame| state_seam::restored_window_size(frame.width, frame.height)),
            )
        }
        None => {
            let mut tab = state_seam::fresh_tab_plan(cwd, false);
            if let Some(visible) = new_tab_sidebar {
                tab.sidebar_visible = visible;
            }
            (tab, None)
        }
    };
    RestorePlan {
        tabs: vec![tab],
        active_tab: 0,
        window_size,
        minimized: false,
        saved_id: None,
    }
}

/// Open Remote Folder's plan of the one tab it opens on `dir`, canonical on `machine`, attached
/// to `session`, which that machine's broker found or started: a fresh tab with no stored size,
/// since `dir`'s project state is that machine's.
#[must_use]
pub fn remote_plan(dir: &str, machine: &str, session: SessionId) -> RestorePlan {
    let mut tab = state_seam::fresh_tab_plan(PathBuf::from(dir), false);
    tab.machine = Some(machine.to_owned());
    tab.session = TabSession::Running(session);
    RestorePlan {
        tabs: vec![tab],
        active_tab: 0,
        window_size: None,
        minimized: false,
        saved_id: None,
    }
}

/// The size a fill applies to its window: `plan`'s, only when the filled tab is
/// the window's only one of `window_tabs`.
#[must_use]
pub fn fill_size(plan: &RestorePlan, window_tabs: usize) -> Option<(i32, i32)> {
    plan.window_size.filter(|_| window_tabs == 1)
}
