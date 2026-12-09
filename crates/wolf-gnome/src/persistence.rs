//! The tab's record of what its core is told about the tab it saves: whether the tab is
//! empty, the sidebar preference, page and fields, and the launch cwd.
//!
//! Each tab's core captures and posts its own tab to the `wolf_core::AppStateStore`
//! (`wolf_core::saved_tab`); what only this front-end holds, it hands core here, at
//! [`build`] and on every change. [`build`] hands it before the tab's first wake, so an
//! empty tab never writes its Neovim's home directory as a folder, and a restored tab
//! writes its saved tab until its core captures its own.
//!
//! It follows the same conventions as `shell.rs` and `crash_overlay.rs`: an `Rc` of shared
//! inner state, interior mutability via `Cell`, and short borrows.
//!
//! ## Borrow discipline (load-bearing)
//!
//! A setter can run inside `window::wire_close`'s `close-request` handler, which goes on
//! to take every tab's core out with a `borrow_mut()`. Every `core.borrow()` below is
//! therefore taken and dropped in its OWN statement, and none is live when a method
//! returns. An outstanding `borrow()` there is a `RefCell` panic, not a warning.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use wolf_core::app_state::Tab;
use wolf_core::WolfCore;

use crate::search_panel::SearchFields;
use crate::sidebar::SidebarPage;
use crate::state_seam;

/// The live handles [`build`] needs, as one struct rather than positional
/// parameters (the `ShellParts` precedent).
pub struct StateParts<'a> {
    /// The live core, shared with the rest of the app.
    pub core: &'a Rc<RefCell<Option<WolfCore>>>,
    /// The cwd the core was launched with, the tab's directory until nvim reports a live
    /// one.
    pub launch_cwd: PathBuf,
    /// Whether the tab opened in the empty state.
    pub empty: bool,
    /// The tab's sidebar PREFERENCE ([`crate::state_seam::TabPlan::sidebar_visible`]),
    /// which is what is saved — never what is on screen.
    pub sidebar_shown: bool,
    /// The tab as it was SAVED, or `None` for a tab the user opened: the seed its core
    /// writes until it captures its own. The rebuild is the pane view's, and it has already
    /// been asked for it.
    pub saved: Option<Tab>,
    /// The sidebar page the tab records ([`crate::state_seam::TabPlan::sidebar_page`]).
    pub sidebar_page: SidebarPage,
    /// The search panel's fields the tab records ([`crate::state_seam::TabPlan::search`]).
    pub search: SearchFields,
}

/// The record's shared state. Single GTK main thread, so `Cell` / `RefCell` suffice.
struct PersistInner {
    /// This tab's own core.
    core: Rc<RefCell<Option<WolfCore>>>,
    /// The launch cwd.
    launch_cwd: PathBuf,
    /// The LIVE empty-state flag, kept in step by [`StateHandle::set_empty`].
    empty: Cell<bool>,
    /// The user's LIVE sidebar preference, kept in step by
    /// [`StateHandle::set_sidebar_shown`].
    sidebar_shown: Cell<bool>,
    /// The tab's record of the window's sidebar page, kept by
    /// [`StateHandle::record_sidebar`].
    sidebar_page: Cell<SidebarPage>,
    /// The tab's record of the window's search panel fields, kept with `sidebar_page`.
    search: RefCell<SearchFields>,
}

/// A cloneable handle to the tab's record.
#[derive(Clone)]
pub struct StateHandle {
    inner: Rc<PersistInner>,
}

/// Builds the record and hands the tab's core its folder flag, its sidebar and, for a
/// restored tab, its seed.
#[must_use]
pub fn build(parts: StateParts<'_>) -> StateHandle {
    let handle = StateHandle {
        inner: Rc::new(PersistInner {
            core: parts.core.clone(),
            launch_cwd: parts.launch_cwd,
            empty: Cell::new(parts.empty),
            sidebar_shown: Cell::new(parts.sidebar_shown),
            sidebar_page: Cell::new(parts.sidebar_page),
            search: RefCell::new(parts.search),
        }),
    };
    handle.push_folder();
    handle.push_sidebar();
    if let Some(saved) = parts.saved {
        let core_ref = handle.inner.core.borrow();
        if let Some(core) = core_ref.as_ref() {
            core.seed_tab(saved);
        }
    }
    handle
}

impl StateHandle {
    /// Records the live empty-state flag, and hands core whether the tab has a folder.
    ///
    /// Called when the shell moves this tab out of the empty state, so the saved
    /// directory follows the empty state rather than being frozen at whatever launch
    /// decided — a typed `:cd` out of an empty tab must start saving that folder.
    pub fn set_empty(&self, empty: bool) {
        self.inner.empty.set(empty);
        self.push_folder();
    }

    /// Records the user's sidebar PREFERENCE, mirroring [`StateHandle::set_empty`], and
    /// hands core the tab's sidebar.
    ///
    /// Called from [`crate::shell::AppShell::set_sidebar_preference`] for the selected
    /// tab. The preference is what is saved, deliberately not what is on screen: an
    /// empty-state session shows no sidebar, and saving that would hand the next launch
    /// into a real project a hidden tree the user never asked for.
    pub fn set_sidebar_shown(&self, shown: bool) {
        self.inner.sidebar_shown.set(shown);
        self.push_sidebar();
    }

    /// Whether this tab is in the empty state.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inner.empty.get()
    }

    /// The user's sidebar preference for this tab.
    #[must_use]
    pub fn sidebar_shown(&self) -> bool {
        self.inner.sidebar_shown.get()
    }

    /// Records the window's sidebar page and search panel fields as this tab's, and hands
    /// core the tab's sidebar.
    ///
    /// The window has one sidebar and one panel, so the selected tab's record follows the
    /// widgets: the shell records it before every commit of the window and into the tab a
    /// switch leaves.
    pub fn record_sidebar(&self, page: SidebarPage, search: SearchFields) {
        self.inner.sidebar_page.set(page);
        *self.inner.search.borrow_mut() = search;
        self.push_sidebar();
    }

    /// The sidebar page this tab records.
    #[must_use]
    pub fn sidebar_page(&self) -> SidebarPage {
        self.inner.sidebar_page.get()
    }

    /// The search panel fields this tab records.
    #[must_use]
    pub fn search_fields(&self) -> SearchFields {
        self.inner.search.borrow().clone()
    }

    /// The cwd this tab's core was launched with.
    #[must_use]
    pub fn launch_cwd(&self) -> &Path {
        &self.inner.launch_cwd
    }

    /// This tab's live directory, by [`state_seam::snapshot_cwd`]'s rule: `""` while
    /// the tab is empty, else its Neovim's live cwd, the launch cwd until one is
    /// reported.
    #[must_use]
    pub fn live_directory(&self) -> String {
        let live = {
            let core_ref = self.inner.core.borrow();
            core_ref.as_ref().and_then(WolfCore::live_cwd)
        };
        state_seam::snapshot_cwd(
            self.inner.empty.get(),
            &self.inner.launch_cwd,
            live.as_deref(),
        )
    }

    /// Hands core whether the tab has a folder.
    fn push_folder(&self) {
        let has_folder = !self.inner.empty.get();
        let core_ref = self.inner.core.borrow();
        if let Some(core) = core_ref.as_ref() {
            core.set_has_folder(has_folder);
        }
    }

    /// Hands core the tab's sidebar: the preference, the recorded page and fields. The
    /// preference, never the live empty-state flag: `restore_plans` reads it back, and
    /// `!empty` would make a tab ending empty hide the sidebar in the next real project.
    fn push_sidebar(&self) {
        let sidebar = state_seam::sidebar_entry(
            self.inner.sidebar_shown.get(),
            self.inner.sidebar_page.get(),
            &self.inner.search.borrow(),
        );
        let core_ref = self.inner.core.borrow();
        if let Some(core) = core_ref.as_ref() {
            core.set_sidebar(sidebar);
        }
    }
}
