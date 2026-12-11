//! The pure, GTK-free routing of a path opened from outside Wolf
//! (`specs/cli-and-file-open.md` §3, §4 and §5): which tab is current (`current_tab`), whether
//! a request goes to Open Folder, to a named tab or to a file's project ([`route`]), and where a
//! path of another machine goes ([`remote_route`]). These are its pure seams.
//!
//! The coordinator gathers the live windows and acts on the answer; nothing here touches a
//! widget, a Neovim or the store.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use wolf_core::OpenTarget;

use crate::coordinator::WindowId;
use crate::open_folder::LiveWindow;
use crate::stacking::StackingOrder;
use crate::tabs_ui::TabId;

/// A tab of a live window.
pub type TabRef = (WindowId, TabId);

/// What the coordinator does with one request. `current` is §4's current tab, `None` with no
/// live window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// No path: select the current tab and raise its window.
    Activate { current: Option<TabRef> },
    /// Open Folder on `directory`, with `current` as the tab it fills when empty.
    OpenFolder {
        directory: PathBuf,
        current: Option<TabRef>,
    },
    /// §5.1 rule 1: open `file` in `tab`, a live tab that shows the request's session.
    OpenFile { file: PathBuf, tab: TabRef },
    /// Open Folder on `file`'s project from `current`, then open `file` in the tab that lands.
    OpenFileInProject {
        file: PathBuf,
        project: PathBuf,
        current: Option<TabRef>,
    },
}

/// The route for a request whose path names `target`, carrying `session`, its
/// `WOLF_SESSION_ID`.
///
/// `sessions` maps each tab to the session its terminals carry. §5.1's first rule takes the
/// frontmost window's active tab when it shows `session`, else the first tab that does by the
/// stacking order of windows and each window's tab-bar order. Only a tab `windows` holds counts,
/// so a tab that has closed or moved since `sessions` was read shows nothing, and a request
/// whose session no live tab shows is handled as if it had none (§3). A file's project is
/// [`wolf_core::project_directory`] over the non-empty directory of every live tab of this
/// machine, since a tab of another machine's directory is that machine's.
#[must_use]
pub fn route(
    target: &OpenTarget,
    session: Option<wolf_core::SessionId>,
    windows: &[LiveWindow],
    sessions: &HashMap<TabRef, wolf_core::SessionId>,
    stacking: &StackingOrder,
) -> Route {
    let shows = |tab: &TabRef| session.is_some() && sessions.get(tab) == session.as_ref();
    let front = current_tab(windows, stacking);
    let live = front
        .filter(shows)
        .or_else(|| first_showing(windows, stacking, &shows));
    let current = live.or(front);
    match target {
        OpenTarget::Activate => Route::Activate { current },
        OpenTarget::Directory(directory) => Route::OpenFolder {
            directory: directory.clone(),
            current,
        },
        OpenTarget::File(file) => match live {
            Some(tab) => Route::OpenFile {
                file: file.clone(),
                tab,
            },
            None => {
                let open: Vec<PathBuf> = windows
                    .iter()
                    .flat_map(|w| {
                        w.tabs
                            .iter()
                            .filter(|(tab, _)| !w.machines.contains_key(tab))
                    })
                    .filter(|(_, dir)| !dir.is_empty())
                    .map(|(_, dir)| PathBuf::from(dir))
                    .collect();
                Route::OpenFileInProject {
                    file: file.clone(),
                    project: wolf_core::project_directory(file, &open),
                    current,
                }
            }
        },
    }
}

/// What the coordinator does with a request whose path is of another machine, from `--host`.
/// `current` is §4's current tab, `None` with no live window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteRoute {
    /// Open Remote Folder on `directory` from `current`.
    OpenFolder {
        directory: PathBuf,
        current: Option<TabRef>,
    },
    /// Open Remote Folder on `folder` from `current`, then open `file` in the tab that lands.
    OpenFile {
        file: PathBuf,
        folder: PathBuf,
        current: Option<TabRef>,
    },
}

/// The route for a request whose path, `target`, is of `machine`, by the name given to `ssh`;
/// `None` for an activate, which names no path. A file's folder is the nearest directory of a
/// live tab of `machine` that contains it, else its own directory: no tab of another machine, or
/// of this one, counts, and no repository is looked for, since that disk is not this machine's.
#[must_use]
pub fn remote_route(
    target: &OpenTarget,
    machine: &str,
    windows: &[LiveWindow],
    stacking: &StackingOrder,
) -> Option<RemoteRoute> {
    let current = current_tab(windows, stacking);
    let file = match target {
        OpenTarget::Activate => return None,
        OpenTarget::Directory(directory) => {
            let directory = directory.clone();
            return Some(RemoteRoute::OpenFolder { directory, current });
        }
        OpenTarget::File(file) => file,
    };
    let of_machine = windows.iter().flat_map(|window| {
        let tabs = window.tabs.iter();
        tabs.filter(|(tab, _)| window.machines.get(tab).is_some_and(|m| m == machine))
    });
    let open = of_machine.map(|(_, dir)| Path::new(dir.as_str()));
    let containing = open.filter(|dir| !dir.as_os_str().is_empty() && file.starts_with(dir));
    let nearest = containing.max_by_key(|dir| dir.components().count());
    let own = file.parent().unwrap_or(file);
    let folder = nearest.unwrap_or(own).to_path_buf();
    Some(RemoteRoute::OpenFile {
        file: file.clone(),
        folder,
        current,
    })
}

/// The first tab `shows` holds of, by the stacking order of `windows` and each window's tab-bar
/// order.
fn first_showing(
    windows: &[LiveWindow],
    stacking: &StackingOrder,
    shows: &impl Fn(&TabRef) -> bool,
) -> Option<TabRef> {
    let ids: Vec<WindowId> = windows.iter().map(|w| w.id).collect();
    stacking.order(&ids).into_iter().find_map(|id| {
        let window = windows.iter().find(|w| w.id == id)?;
        window.tabs.iter().map(|(tab, _)| (id, *tab)).find(shows)
    })
}

/// The frontmost window's active tab, §4's current tab when no live tab shows the request's
/// session: the first window of `stacking`'s order, its selected tab, else its most recently
/// selected one. `None` with no window, or a frontmost window with no tab.
#[must_use]
pub fn current_tab(windows: &[LiveWindow], stacking: &StackingOrder) -> Option<TabRef> {
    let ids: Vec<WindowId> = windows.iter().map(|w| w.id).collect();
    let front = stacking.order(&ids).into_iter().next()?;
    let window = windows.iter().find(|w| w.id == front)?;
    let tabs: Vec<TabId> = window.tabs.iter().map(|(t, _)| *t).collect();
    let tab = window
        .selected
        .filter(|selected| tabs.contains(selected))
        .or_else(|| {
            window
                .recency
                .indices(&tabs)
                .first()
                .map(|&index| tabs[index])
        })?;
    Some((front, tab))
}
