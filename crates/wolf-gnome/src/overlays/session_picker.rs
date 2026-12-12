//! The GNOME SESSION-PICKER overlay for `wolf-gnome`: Sessions….
//!
//! Trigger: Sessions… in the primary menu and the palette, and `:WolfSessions`, which
//! [`crate::shell`] dispatches as
//! [`UiAction::OpenSessionPicker`](crate::UiAction::OpenSessionPicker).
//!
//! The picker is a search entry over the running and saved sessions, as
//! `wolf_core::session::list_sessions` lists them off the main thread at open. Its rows are
//! [`session_ui::picker_rows`]. `Enter` (or a row click) hands the chosen row to the window's
//! `on_choose`, which raises the tab showing the session or opens one attached to it, and
//! closes. The rows are fixed at open.

use std::cell::RefCell;
use std::rc::Rc;

use wolf_core::session::SessionListing;

use crate::overlay_list::{top_row, Activation, FocusTarget, ListHeight, ListParts, OverlayList};
use crate::session_ui::{self, PickerRow};
use crate::workspace;

/// The text of the empty search entry.
pub const PLACEHOLDER: &str = "Open session…";

/// The picker's shared state.
struct PickerInner {
    /// The list the picker draws its rows in.
    list: OverlayList<PickerRow>,
    /// The sessions as the last open listed them, which the list's source filters. Not cleared
    /// on close: the next open overwrites it before anything reads it.
    listed: Rc<RefCell<Vec<SessionListing>>>,
}

/// A handle to the built session picker, used by the shell to open and close it and by the
/// window to ask whether it owns the keyboard.
#[derive(Clone)]
pub struct SessionPickerHandle {
    inner: Rc<PickerInner>,
}

impl SessionPickerHandle {
    /// Opens the picker over `sessions`. A no-op while it is open.
    pub fn open(&self, sessions: Vec<SessionListing>) {
        if self.inner.list.is_open() {
            return;
        }
        *self.inner.listed.borrow_mut() = sessions;
        self.inner.list.open();
    }

    /// Closes the picker (idempotent), returning focus to the editor.
    pub fn close(&self) {
        self.inner.list.close();
    }

    /// Whether the picker is open, so the window forwards no key to the core.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.inner.list.is_open()
    }
}

/// Builds the session picker as an overlay child of `overlay`, hidden. Choosing a row hands it
/// to `on_choose`, then closes the picker.
///
/// `area` resolves the focus-return widget at CLOSE time. See [`FocusTarget`] for why it is a
/// closure.
#[must_use]
pub fn build(
    overlay: &gtk::Overlay,
    area: FocusTarget,
    on_choose: Rc<dyn Fn(&PickerRow)>,
) -> SessionPickerHandle {
    let home = workspace::home_dir()
        .map(|home| home.to_string_lossy().into_owned())
        .unwrap_or_default();
    let listed: Rc<RefCell<Vec<SessionListing>>> = Rc::new(RefCell::new(Vec::new()));
    let source = {
        let listed = Rc::clone(&listed);
        Box::new(move |query: &str| session_ui::picker_rows(&listed.borrow(), query, &home))
    };
    let activate = Box::new(move |row: PickerRow| {
        on_choose(&row);
        Activation::Close
    });
    let list = OverlayList::build(
        overlay,
        ListParts {
            area,
            height: ListHeight::Natural,
            open_selection: top_row,
            placeholder: Some(PLACEHOLDER),
            source,
            label: |row: &PickerRow| row.title.clone(),
            activate,
            on_close: None,
        },
    );
    SessionPickerHandle {
        inner: Rc::new(PickerInner { list, listed }),
    }
}
