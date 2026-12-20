//! The GNOME file-picker UI for `wolf-gnome`.
//!
//! Trigger: the **`win.go-to-file`** action — bound to **Ctrl+Shift+O**, listed in
//! the primary menu as "Go to File…".
//! The picker has no trigger predicate of its own: the chord is resolved from
//! [`crate::actions::ACTION_TABLE`] by a CAPTURE-phase controller
//! ([`crate::shell`]), so it is guaranteed not to also be forwarded to Neovim (see
//! `notes/wolf-gnome/the-accelerator-namespace.md`).
//!
//! What that chord costs, precisely: only the terminal-style Ctrl+Shift ALIAS for
//! `<C-o>`. `wolf-gnome`'s encoder forces `shift: false` on printables, so
//! Ctrl+Shift+O would have encoded to `<C-O>`, which `nvim_replace_termcodes`
//! makes byte-identical to `<C-o>` — and `<C-o>` itself is still typed as plain
//! Ctrl+O, which Wolf never binds. No Neovim key becomes unreachable.
//!
//! While the picker is open, all keys are routed to the picker widget (forwarding
//! to nvim/core is suppressed); `Esc` closes it; `Enter` / row-activation sends
//! `InputEvent::Open { path }` (MRU is auto-recorded by the core input pump), or
//! hands the path to the tabs' drawer opener when the drawer is the active pane, and
//! closes.
//!
//! The widget is a [`crate::overlay_list::OverlayList`] fed by
//! `wolf_core::start_file_search`, whose streaming batches re-rank the open list
//! through a wake bridge. Its pure, display-free seam is [`picker_rows`].

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gtk::glib;

use wolf_core::{rank_matches_top_n, FileEntry, FileSearch, InputEvent, MruRanks, WakeFn};

use crate::overlay_list::{top_row, Activation, FocusTarget, ListHeight, ListParts, OverlayList};
use crate::tab_view::{with_core, CoreSource, FileOpener};

/// The maximum number of ranked rows shown in the picker list. The streaming
/// traversal can collect far more entries than are useful to display, so only the
/// top results (after ranking) are materialized into `ListBox` rows on each
/// refresh.
pub const PICKER_MAX_ROWS: usize = 200;

/// Capacity of the picker's wake channel. One slot is enough: it coalesces a burst
/// of traversal-batch wakes into a single queued refresh (a dropped "full" send
/// just means a refresh is already pending), mirroring the app's main wake channel.
const PICKER_WAKE_CHANNEL_CAP: usize = 1;

/// The file picker's rows for `query`: the best [`PICKER_MAX_ROWS`] of `entries`, best first,
/// ranked with the recently-opened entries' `ranks`.
///
/// The bounded ranker keeps only those rows as it ranks, so a keystroke over a large
/// listing sorts and clones no other match.
#[must_use]
pub fn picker_rows(query: &str, entries: &[FileEntry], ranks: &MruRanks) -> Vec<FileEntry> {
    rank_matches_top_n(query, entries, ranks, PICKER_MAX_ROWS)
        .into_iter()
        .map(|found| entries[found.index].clone())
        .collect()
}

/// The picker's shared state. All access happens on the single GTK main thread, so
/// `RefCell` (not a `Mutex`) is sufficient.
struct PickerInner {
    /// The list the picker draws its rows in.
    list: OverlayList<FileEntry>,
    /// The live file-search session while open; `None` when closed. Dropping it
    /// cancels the background traversal.
    search: Rc<RefCell<Option<FileSearch>>>,
    /// Resolves the SELECTED tab's core, which the search runs on and a row opens
    /// in. The picker closes on every tab switch, so one open never spans two.
    core: CoreSource,
    /// The wake closure handed to `start_file_search`; firing it queues a refresh.
    wake: WakeFn,
}

impl PickerInner {
    /// Opens the picker: starts a file search, then opens the list, whose first
    /// refresh shows what the search holds, its recent files once the server sends
    /// them. No-op if already open or if the core is gone.
    fn open(&self) {
        if self.list.is_open() {
            return;
        }
        let Some(search) = with_core(&self.core, |core| core.start_file_search(self.wake.clone()))
        else {
            return;
        };
        *self.search.borrow_mut() = Some(search);
        self.list.open();
    }
}

/// A handle to the built picker, used by the shell to drive it (the
/// `win.go-to-file` action, close-on-shutdown) and to query whether it currently
/// owns the keyboard (so key forwarding to the core can be suppressed).
#[derive(Clone)]
pub struct PickerHandle {
    inner: Rc<PickerInner>,
}

impl PickerHandle {
    /// Opens the picker (idempotent).
    pub fn open(&self) {
        self.inner.open();
    }

    /// Closes the picker (idempotent), cancelling any in-flight traversal.
    pub fn close(&self) {
        self.inner.list.close();
    }

    /// Whether the picker is currently open. The app uses this to decide whether to
    /// forward keys to the core (it must not while the picker has focus).
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.inner.list.is_open()
    }
}

/// Builds the picker widgets as an overlay child of `overlay`, wires all signals,
/// and returns a [`PickerHandle`]. The picker starts hidden; call
/// [`PickerHandle::open`] (which the `win.go-to-file` action does) to show it.
///
/// `area` resolves the focus-return widget at CLOSE time — the SELECTED tab's
/// cmdline strip, never a pane drawing area (`notes/wolf-gnome/window-structure.md`).
/// See [`FocusTarget`] for why it is a closure. `opener` takes a chosen file first.
#[must_use]
pub fn build(
    overlay: &gtk::Overlay,
    area: FocusTarget,
    core: CoreSource,
    opener: FileOpener,
) -> PickerHandle {
    let search: Rc<RefCell<Option<FileSearch>>> = Rc::new(RefCell::new(None));

    let source = {
        let search = Rc::clone(&search);
        Box::new(move |query: &str| {
            let search = search.borrow();
            search
                .as_ref()
                .map(|fs| {
                    let view = fs.read();
                    picker_rows(query, &view.entries, &view.ranks)
                })
                .unwrap_or_default()
        })
    };
    let activate = {
        let core = core.clone();
        Box::new(move |entry: FileEntry| {
            if !opener(&entry.path, None) {
                with_core(&core, |core| {
                    core.send_input(InputEvent::Open { path: entry.path })
                });
            }
            Activation::Close
        })
    };
    // Dropping the session cancels the background traversal.
    let on_close = {
        let search = Rc::clone(&search);
        Box::new(move || {
            let _ = search.borrow_mut().take();
        })
    };
    let list = OverlayList::build(
        overlay,
        ListParts {
            area,
            height: ListHeight::Fixed,
            open_selection: top_row,
            source,
            label: |entry: &FileEntry| entry.display.clone(),
            activate,
            on_close: Some(on_close),
            placeholder: None,
        },
    );

    // Batches fire `picker_wake` from a tokio worker and it only pushes; a full or closed channel
    // means a refresh is pending or the picker is gone, so `try_send` errors are ignored.
    let (wake_tx, wake_rx) = async_channel::bounded::<()>(PICKER_WAKE_CHANNEL_CAP);
    let wake: WakeFn = Arc::new(move || {
        let _ = wake_tx.try_send(());
    });

    let inner = Rc::new(PickerInner {
        list,
        search,
        core,
        wake,
    });

    // Drained on the main thread. The task holds only a `Weak`, so dropping the handle ends it
    // instead of leaking a cycle (inner owns the wake's sender).
    {
        let inner_weak = Rc::downgrade(&inner);
        glib::spawn_future_local(async move {
            while wake_rx.recv().await.is_ok() {
                if let Some(inner) = inner_weak.upgrade() {
                    inner.list.refresh();
                }
            }
        });
    }

    PickerHandle { inner }
}
