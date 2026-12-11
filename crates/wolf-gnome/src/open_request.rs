//! The pure, GTK-free routing of a path opened from outside Wolf
//! (`specs/cli-and-file-open.md` §3, §4 and §5): which tab is current (`current_tab`), whether
//! a request goes to Open Folder, to a named tab or to a file's project ([`route`]). These are its
//! pure seams.
//!
//! The coordinator gathers the live windows and acts on the answer; nothing here touches a
//! widget, a Neovim or the store.

use std::collections::HashMap;
use std::path::PathBuf;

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
