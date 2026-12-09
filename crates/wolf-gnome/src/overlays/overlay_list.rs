//! The one list every transient overlay is built on: the file picker
//! ([`crate::picker`]), the command palette ([`crate::palette`]), the buffer picker
//! ([`crate::buffer_picker`]) and the terminal pickers ([`crate::terminal_picker`]).
//!
//! An [`OverlayList`] owns the floating box, its search entry, the `ListBox` and its
//! scroller; the keys (`Esc` closes, Up/Down move the selection, `Enter` or a row click
//! activates); opening, closing and the focus return; the selection rules; and the
//! scrolling. An overlay gives it a row source, a label function and an activation
//! closure through [`ListParts`], and keeps its own session, whatever it does before it
//! opens, and its handle.
//!
//! One list means a rule of it is written once for every overlay, rather than once per
//! overlay with its bugs in each copy: `Enter` re-ranking a query GTK's search delay has
//! not yet ranked ([`query_changed`]), and the selected row kept in view.
//!
//! The scroll rule: moving the selection scrolls the list just far enough to show the
//! whole selected row ([`scroll_to_show`]), because the list never holds focus, so GTK's
//! own focus scrolling never runs for it. A refresh that resets the selection to the top
//! also scrolls the list to its top.
//!
//! [`Activation`] exists because each overlay's order of acting and closing is
//! load-bearing: the palette's dispatch can tear the window down, so the list closes
//! before it runs and touches nothing after it, and the buffer picker stays open when it
//! cannot switch.
//!
//! Its pure, display-free seams are [`next_selection`], [`restored_index`],
//! [`activation_index`], [`query_changed`] and [`scroll_to_show`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

/// Top margin (px) of the floating box within the overlay.
const PANEL_MARGIN: i32 = 24;

/// Width (px) of the floating box.
const PANEL_WIDTH: i32 = 600;

/// Height (px) of a [`ListHeight::Fixed`] box.
const PANEL_HEIGHT: i32 = 400;

/// Maximum height (px) of a [`ListHeight::Natural`] list. The list propagates its natural
/// height below this, so a short result is not a tall empty panel.
const LIST_MAX_HEIGHT: i32 = 400;

/// Where an overlay returns focus when it closes, resolved AT CLOSE TIME rather
/// than captured at build time.
///
/// The file picker, the command palette, the buffer picker and the terminal pickers — and the
/// file-tree sidebar and its search panel — park focus back on the persistent cmdline strip when
/// they close, because a toplevel left with no focus widget loses window-level key
/// dispatch entirely while Neovim stays alive and silent
/// (`notes/wolf-gnome/window-structure.md`, the focus regime). That strip belongs to
/// a [`crate::pane_view::PaneHandle`], and a pane view is PER TAB: an overlay
/// holding tab 0's strip would, after a tab switch, grab focus into a widget GTK
/// has unmapped.
///
/// Resolving from the live authority — the [`adw::TabView`]'s selected page —
/// cannot be forgotten, which is why this is a closure rather than a
/// `set_focus_area` setter called on every switch. A setter keeps the signatures
/// but makes "nobody called it for the tab that was just created" a silent wedge,
/// the same argument [`crate::shell`]'s one settle point makes for the sidebar's
/// root. `None` — no page selected at all — means grab nothing.
pub(crate) type FocusTarget = Rc<dyn Fn() -> Option<gtk::DrawingArea>>;

/// Computes the next list selection index after moving by `delta` rows from
/// `current`, clamped into `[0, n_rows - 1]` with NO wrap. Returns `None` when the
/// list is empty (`n_rows <= 0`).
///
/// The formula is exactly `clamp(current + delta, 0, n_rows - 1)`: an out-of-range
/// or negative `current` is handled by the same clamp on the sum (e.g.
/// `next_selection(-5, 1, 5) == Some(0)`, `next_selection(99, 1, 5) == Some(4)`).
/// Pure and display-free, unit-tested below.
#[must_use]
pub(crate) fn next_selection(current: i32, delta: i32, n_rows: i32) -> Option<usize> {
    if n_rows <= 0 {
        None
    } else {
        Some(usize::try_from((current + delta).clamp(0, n_rows - 1)).unwrap_or(0))
    }
}

/// Chooses which row index to select after a refresh rebuild. Returns `None` for an
/// empty list (`new_len == 0`); otherwise `Some(0)` when resetting to the top (query
/// changed / first open), else the preserved `prev` index (defaulting to `0`)
/// clamped into the new range. Pure and display-free, unit-tested below.
#[must_use]
pub(crate) fn restored_index(
    reset_to_top: bool,
    prev: Option<usize>,
    new_len: usize,
) -> Option<usize> {
    if new_len == 0 {
        None
    } else if reset_to_top {
        Some(0)
    } else {
        Some(prev.unwrap_or(0).min(new_len - 1))
    }
}

/// The selection the first refresh after an open takes: the top row, or `None` for an
/// empty list. The file picker's and the command palette's [`ListParts::open_selection`].
#[must_use]
pub(crate) fn top_row(n_rows: usize) -> Option<usize> {
    restored_index(true, None, n_rows)
}

/// Whether `query` differs from the query of the last ranking, `None` before the first.
pub(crate) fn query_changed(last_query: Option<&str>, query: &str) -> bool {
    last_query != Some(query)
}

/// Which row `Enter` activates, given the `ListBox`'s reported selection and the
/// current row count.
///
/// With zero rows this is `None` — a true no-op, never a fallback to row 0. With
/// rows present, an absent, negative or out-of-range selection resolves to the TOP
/// row, which is what makes "type a query, press Enter" work with no arrow key.
/// `Option<i32>` is the shape because `gtk::ListBoxRow::index()` returns an `i32`
/// that is `-1` for a row not in a list.
///
/// The list resolves every overlay's activation through this one function: the file
/// picker's, the command palette's, the buffer picker's and the terminal pickers'.
#[must_use]
pub(crate) fn activation_index(selected: Option<i32>, n_rows: usize) -> Option<usize> {
    if n_rows == 0 {
        return None;
    }
    let index = selected
        .and_then(|index| usize::try_from(index).ok())
        .filter(|index| *index < n_rows)
        .unwrap_or(0);
    Some(index)
}

/// The scroll value that brings a row spanning `top..bottom` into a view `page` pixels tall
/// scrolled to `value`, moving as little as it can, or `None` when the whole row is in view.
#[must_use]
pub fn scroll_to_show(top: f64, bottom: f64, value: f64, page: f64) -> Option<f64> {
    if top < value {
        Some(top)
    } else if bottom > value + page {
        Some(bottom - page)
    } else {
        None
    }
}

/// How tall an overlay's box is.
#[derive(Clone, Copy)]
pub(crate) enum ListHeight {
    /// The box is [`PANEL_HEIGHT`] tall whatever its rows, and the list fills it.
    Fixed,
    /// The box grows with its rows, up to a list [`LIST_MAX_HEIGHT`] tall.
    Natural,
}

/// What an overlay's activation asks of its list once it has acted on the row.
pub(crate) enum Activation {
    /// Leave the list open: the row could not be acted on.
    Stay,
    /// Close the list.
    Close,
    /// Close the list, then run this, which may tear the window down.
    CloseThen(Box<dyn FnOnce()>),
}

/// An overlay's row source: the rows for a query, best first. A named alias because the
/// inline spelling trips `clippy::type_complexity`.
pub(crate) type RowSource<R> = Box<dyn Fn(&str) -> Vec<R>>;

/// What [`OverlayList::build`] needs from its overlay.
pub(crate) struct ListParts<R> {
    /// Where focus returns when the list closes. See [`FocusTarget`].
    pub(crate) area: FocusTarget,
    /// How tall the box is.
    pub(crate) height: ListHeight,
    /// The row the first refresh after an open selects, given the row count.
    pub(crate) open_selection: fn(usize) -> Option<usize>,
    /// The rows for a query, best first, as many as the list shows.
    pub(crate) source: RowSource<R>,
    /// The text one row draws.
    pub(crate) label: fn(&R) -> String,
    /// Acts on the activated row, and says what the list does next.
    pub(crate) activate: Box<dyn Fn(R) -> Activation>,
    /// Run as the list closes, before its box is hidden.
    pub(crate) on_close: Option<Box<dyn Fn()>>,
    /// The text the empty search entry shows, `None` for none.
    pub(crate) placeholder: Option<&'static str>,
}

/// One overlay's list. All access happens on the single GTK main thread, so
/// `Cell`/`RefCell` (not a `Mutex`) is sufficient.
pub(crate) struct OverlayList<R> {
    inner: Rc<ListInner<R>>,
}

impl<R> Clone for OverlayList<R> {
    fn clone(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }
}

/// The list's shared, interior-mutable state.
struct ListInner<R> {
    /// Whether the list is open (its box visible and its entry focused).
    open: Cell<bool>,
    /// Whether the next refresh is the first one after an open, and so takes
    /// `open_selection` rather than [`restored_index`].
    opening: Cell<bool>,
    /// The rows currently materialized into the `ListBox`, parallel to it.
    rows: RefCell<Vec<R>>,
    /// The overlay child holding the search entry and the list.
    panel: gtk::Box,
    /// The search entry whose text the source ranks.
    entry: gtk::SearchEntry,
    /// The results list, rebuilt on each refresh.
    list: gtk::ListBox,
    /// The scroller around the list, whose adjustment keeps the selection in view.
    scroller: gtk::ScrolledWindow,
    /// See [`ListParts::area`].
    area: FocusTarget,
    /// See [`ListParts::open_selection`].
    open_selection: fn(usize) -> Option<usize>,
    /// See [`ListParts::source`].
    source: RowSource<R>,
    /// See [`ListParts::label`].
    label: fn(&R) -> String,
    /// See [`ListParts::activate`].
    activate: Box<dyn Fn(R) -> Activation>,
    /// See [`ListParts::on_close`].
    on_close: Option<Box<dyn Fn()>>,
    /// The query the previous refresh ranked. It decides whether the next refresh
    /// resets the selection to the top (query changed) or PRESERVES the user's
    /// selection across a rebuild for the same query. `None` forces a reset and is set
    /// on open.
    last_query: RefCell<Option<String>>,
}

impl<R: Clone + 'static> OverlayList<R> {
    /// Builds the list's box as an overlay child of `overlay`, hidden, and wires its
    /// signals. Every signal holds the list weakly: the widgets that own the closures
    /// are the list's own.
    #[must_use]
    pub(crate) fn build(overlay: &gtk::Overlay, parts: ListParts<R>) -> Self {
        let entry = gtk::SearchEntry::new();
        entry.set_hexpand(true);
        entry.set_placeholder_text(parts.placeholder);

        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::Single);

        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .build();

        let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
        crate::overlay_style::apply(&panel);
        panel.set_halign(gtk::Align::Center);
        panel.set_valign(gtk::Align::Start);
        panel.set_margin_top(PANEL_MARGIN);
        panel.set_width_request(PANEL_WIDTH);
        match parts.height {
            ListHeight::Fixed => {
                scroller.set_vexpand(true);
                panel.set_height_request(PANEL_HEIGHT);
            }
            ListHeight::Natural => {
                scroller.set_propagate_natural_height(true);
                scroller.set_max_content_height(LIST_MAX_HEIGHT);
            }
        }
        panel.append(&entry);
        panel.append(&scroller);
        panel.set_visible(false);

        overlay.add_overlay(&panel);

        let inner = Rc::new(ListInner {
            open: Cell::new(false),
            opening: Cell::new(false),
            rows: RefCell::new(Vec::new()),
            panel,
            entry: entry.clone(),
            list: list.clone(),
            scroller,
            area: parts.area,
            open_selection: parts.open_selection,
            source: parts.source,
            label: parts.label,
            activate: parts.activate,
            on_close: parts.on_close,
            last_query: RefCell::new(None),
        });

        {
            let inner_weak = Rc::downgrade(&inner);
            entry.connect_search_changed(move |_entry| {
                if let Some(inner) = inner_weak.upgrade() {
                    inner.refresh();
                }
            });
        }

        {
            let inner_weak = Rc::downgrade(&inner);
            entry.connect_activate(move |_entry| {
                if let Some(inner) = inner_weak.upgrade() {
                    inner.activate_current_query();
                }
            });
        }

        {
            let inner_weak = Rc::downgrade(&inner);
            list.connect_row_activated(move |_list, _row| {
                if let Some(inner) = inner_weak.upgrade() {
                    inner.activate_selection();
                }
            });
        }

        // Capture phase so the SearchEntry does not swallow these: Esc closes; Up/Down move the list
        // selection, not the caret, and are consumed; every other key proceeds to the entry.
        {
            let inner_weak = Rc::downgrade(&inner);
            let key = gtk::EventControllerKey::new();
            key.set_propagation_phase(gtk::PropagationPhase::Capture);
            key.connect_key_pressed(move |_controller, keyval, _keycode, _state| {
                let Some(inner) = inner_weak.upgrade() else {
                    return glib::Propagation::Proceed;
                };
                match keyval {
                    gdk::Key::Escape => {
                        inner.close();
                        glib::Propagation::Stop
                    }
                    gdk::Key::Down => {
                        inner.move_selection(1);
                        glib::Propagation::Stop
                    }
                    gdk::Key::Up => {
                        inner.move_selection(-1);
                        glib::Propagation::Stop
                    }
                    _ => glib::Propagation::Proceed,
                }
            });
            inner.panel.add_controller(key);
        }

        Self { inner }
    }

    /// Shows the box with an empty query, focuses the entry, and ranks the first rows,
    /// selecting [`ListParts::open_selection`]'s row. No-op when open.
    pub(crate) fn open(&self) {
        self.inner.open();
    }

    /// Runs [`ListParts::on_close`], hides the box and returns focus to
    /// [`ListParts::area`]. No-op when closed.
    pub(crate) fn close(&self) {
        self.inner.close();
    }

    /// Whether the list is open. The shell uses this to decide whether to forward keys
    /// to the core (it must not while an overlay has focus).
    #[must_use]
    pub(crate) fn is_open(&self) -> bool {
        self.inner.open.get()
    }

    /// Re-ranks the current query through the source. No-op when closed.
    pub(crate) fn refresh(&self) {
        self.inner.refresh();
    }
}

impl<R: Clone + 'static> ListInner<R> {
    fn open(&self) {
        if self.open.get() {
            return;
        }
        self.open.set(true);
        self.panel.set_visible(true);
        self.entry.set_text("");
        self.entry.grab_focus();
        // Whatever query and selection a previous open left, the first refresh takes the
        // overlay's opening row.
        *self.last_query.borrow_mut() = None;
        self.opening.set(true);
        self.refresh();
    }

    fn close(&self) {
        if !self.open.get() {
            return;
        }
        self.open.set(false);
        if let Some(on_close) = &self.on_close {
            on_close();
        }
        self.panel.set_visible(false);
        if let Some(area) = (self.area)() {
            area.grab_focus();
        }
    }

    /// Rebuilds the rows for the current query. A changed query, or the first refresh
    /// after an open, resets the selection to the top (or to the opening row) and scrolls
    /// to the top; an unchanged query preserves the user's index, clamped, so a streaming
    /// rebuild does not yank the selection back.
    fn refresh(&self) {
        if !self.open.get() {
            return;
        }
        let query = self.entry.text().to_string();

        // Bound to a local so the read borrow is gone before the write below.
        let reset_to_top = query_changed(self.last_query.borrow().as_deref(), query.as_str());
        *self.last_query.borrow_mut() = Some(query.clone());

        let prev_selected = self.list.selected_row().map(|row| row.index());

        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }

        let rows = (self.source)(&query);
        for row in &rows {
            // A path can be wider than the box: Pango ellipsizes the tail rather than the string
            // being rewritten, which would come apart from the one the source ranked.
            let label = gtk::Label::builder()
                .label((self.label)(row))
                .halign(gtk::Align::Start)
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::End)
                .build();
            let list_row = gtk::ListBoxRow::new();
            list_row.set_child(Some(&label));
            self.list.append(&list_row);
        }
        let new_len = rows.len();
        *self.rows.borrow_mut() = rows;

        let chosen = if self.opening.replace(false) {
            (self.open_selection)(new_len)
        } else {
            let prev_index = prev_selected.and_then(|index| usize::try_from(index).ok());
            restored_index(reset_to_top, prev_index, new_len)
        };
        if let Some(index) = chosen {
            if let Some(row) = self.list.row_at_index(i32::try_from(index).unwrap_or(0)) {
                self.list.select_row(Some(&row));
            }
        }
        if reset_to_top {
            self.scroller.vadjustment().set_value(0.0);
        }
    }

    /// Moves the selection by `delta` rows (clamped, no wrap) and scrolls it into view,
    /// leaving keyboard focus on the entry so typing continues to work.
    fn move_selection(&self, delta: i32) {
        let n_rows = i32::try_from(self.rows.borrow().len()).unwrap_or(0);
        let current = self.list.selected_row().map_or(0, |row| row.index());
        let Some(next) = next_selection(current, delta, n_rows) else {
            return;
        };
        if let Some(row) = self.list.row_at_index(i32::try_from(next).unwrap_or(0)) {
            self.list.select_row(Some(&row));
            self.reveal(&row);
        }
    }

    /// Scrolls the list just far enough to show the whole of `row`.
    fn reveal(&self, row: &gtk::ListBoxRow) {
        let Some(bounds) = row.compute_bounds(&self.list) else {
            return;
        };
        let adjustment = self.scroller.vadjustment();
        let top = f64::from(bounds.y());
        let bottom = top + f64::from(bounds.height());
        let shown = scroll_to_show(top, bottom, adjustment.value(), adjustment.page_size());
        if let Some(value) = shown {
            adjustment.set_value(value);
        }
    }

    /// Enter's activation: re-ranks first when the entry's query differs from the last
    /// ranking's, since GTK delays `search-changed` and an Enter inside that delay would
    /// otherwise act on the previous query's rows.
    fn activate_current_query(&self) {
        let query = self.entry.text();
        if query_changed(self.last_query.borrow().as_deref(), query.as_str()) {
            self.refresh();
        }
        self.activate_selection();
    }

    /// Hands the selected row (or the top row when nothing is selected) to the overlay's
    /// activation, then does what it returns. With ZERO rows it is a true no-op.
    ///
    /// No borrow is held across the activation, and nothing of the list is touched after
    /// a [`Activation::CloseThen`] continuation, which may tear the window down.
    fn activate_selection(&self) {
        let selected = self.list.selected_row().map(|row| row.index());
        let row = {
            let rows = self.rows.borrow();
            activation_index(selected, rows.len()).and_then(|index| rows.get(index).cloned())
        };
        let Some(row) = row else {
            return;
        };
        match (self.activate)(row) {
            Activation::Stay => {}
            Activation::Close => self.close(),
            Activation::CloseThen(after) => {
                self.close();
                after();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `next_selection` table row:
    /// (description, current, delta, n_rows, expected).
    struct NextCase {
        desc: &'static str,
        current: i32,
        delta: i32,
        n_rows: i32,
        expected: Option<usize>,
    }

    // `next_selection` clamps `current + delta` into [0, n_rows - 1] with no wrap, None for
    // n_rows <= 0; so (-5, 1, 5) -> Some(0) and (99, 1, 5) -> Some(4).
    #[test]
    fn next_selection_table() {
        let n: i32 = 5;
        let cases = [
            // --- move down within range ---------------------------------------
            NextCase {
                desc: "down from top stays in range",
                current: 0,
                delta: 1,
                n_rows: n,
                expected: Some(1),
            },
            NextCase {
                desc: "down to last row",
                current: 3,
                delta: 1,
                n_rows: n,
                expected: Some(4),
            },
            // --- move up within range -----------------------------------------
            NextCase {
                desc: "up within range",
                current: 3,
                delta: -1,
                n_rows: n,
                expected: Some(2),
            },
            // --- clamp at the ends (NO wrap) ----------------------------------
            NextCase {
                desc: "down at bottom clamps (no wrap)",
                current: 4,
                delta: 1,
                n_rows: n,
                expected: Some(4),
            },
            NextCase {
                desc: "up at top clamps (no wrap)",
                current: 0,
                delta: -1,
                n_rows: n,
                expected: Some(0),
            },
            // --- empty list ---------------------------------------------------
            NextCase {
                desc: "empty list, down => None",
                current: 0,
                delta: 1,
                n_rows: 0,
                expected: None,
            },
            NextCase {
                desc: "empty list, up => None",
                current: 0,
                delta: -1,
                n_rows: 0,
                expected: None,
            },
            // --- single row ---------------------------------------------------
            NextCase {
                desc: "single row, down clamps to 0",
                current: 0,
                delta: 1,
                n_rows: 1,
                expected: Some(0),
            },
            NextCase {
                desc: "single row, up clamps to 0",
                current: 0,
                delta: -1,
                n_rows: 1,
                expected: Some(0),
            },
            // --- current out of range / negative ------------------------------
            NextCase {
                desc: "current above range clamps to last (sum clamped)",
                current: 99,
                delta: 1,
                n_rows: n,
                expected: Some(4),
            },
            NextCase {
                desc: "current negative clamps to 0 (sum clamped)",
                current: -5,
                delta: 1,
                n_rows: n,
                expected: Some(0),
            },
        ];

        for case in &cases {
            let got = next_selection(case.current, case.delta, case.n_rows);
            assert_eq!(got, case.expected, "case: {}", case.desc);
        }
    }

    /// One `restored_index` table row:
    /// (description, reset_to_top, prev, new_len, expected).
    struct RestoredCase {
        desc: &'static str,
        reset_to_top: bool,
        prev: Option<usize>,
        new_len: usize,
        expected: Option<usize>,
    }

    #[test]
    fn restored_index_table() {
        const LEN: usize = 5;
        let cases = [
            // --- empty list always None, regardless of reset/prev -------------
            RestoredCase {
                desc: "empty list with reset => None",
                reset_to_top: true,
                prev: Some(3),
                new_len: 0,
                expected: None,
            },
            RestoredCase {
                desc: "empty list, preserve => None",
                reset_to_top: false,
                prev: Some(3),
                new_len: 0,
                expected: None,
            },
            // --- reset to top -------------------------------------------------
            RestoredCase {
                desc: "reset with prev set => Some(0)",
                reset_to_top: true,
                prev: Some(3),
                new_len: LEN,
                expected: Some(0),
            },
            RestoredCase {
                desc: "reset with no prev => Some(0)",
                reset_to_top: true,
                prev: None,
                new_len: LEN,
                expected: Some(0),
            },
            // --- preserve previous selection ----------------------------------
            RestoredCase {
                desc: "preserve in range",
                reset_to_top: false,
                prev: Some(3),
                new_len: LEN,
                expected: Some(3),
            },
            RestoredCase {
                desc: "preserve clamped when prev beyond new len",
                reset_to_top: false,
                prev: Some(9),
                new_len: LEN,
                expected: Some(4),
            },
            RestoredCase {
                desc: "preserve with no prev defaults to 0",
                reset_to_top: false,
                prev: None,
                new_len: LEN,
                expected: Some(0),
            },
        ];

        for case in &cases {
            let got = restored_index(case.reset_to_top, case.prev, case.new_len);
            assert_eq!(got, case.expected, "case: {}", case.desc);
        }
    }

    /// One `activation_index` table row.
    struct ActivationCase {
        desc: &'static str,
        selected: Option<i32>,
        n_rows: usize,
        expected: Option<usize>,
    }

    /// Which row Enter activates, given the `ListBox`'s reported selection.
    ///
    /// Two behaviours are load-bearing. Zero rows is a TRUE no-op — Enter on an
    /// empty list must activate nothing rather than falling back to row 0, which
    /// with no rows would panic or act on an arbitrary entry. And Enter with nothing
    /// selected activates the TOP row, which is what makes "type a query, press
    /// Enter" work without an arrow key. `Option<i32>` is the shape because
    /// `gtk::ListBoxRow::index()` returns an `i32` that is `-1` for a row not in a
    /// list.
    ///
    /// The list resolves every overlay's activation through this one function — the
    /// file picker's, the command palette's, the buffer picker's and the terminal pickers' —
    /// so a row of this table is a user-visible behaviour in each of them at once.
    #[test]
    fn activation_index_table() {
        const LEN: usize = 5;
        let cases = [
            ActivationCase {
                desc: "no rows, nothing selected => no activation at all",
                selected: None,
                n_rows: 0,
                expected: None,
            },
            ActivationCase {
                desc: "no rows, but a stale selection index => still no activation",
                selected: Some(0),
                n_rows: 0,
                expected: None,
            },
            ActivationCase {
                desc: "rows but no selection => the top row (type-then-Enter)",
                selected: None,
                n_rows: LEN,
                expected: Some(0),
            },
            ActivationCase {
                desc: "GTK's -1 'row not in a list' index => the top row",
                selected: Some(-1),
                n_rows: LEN,
                expected: Some(0),
            },
            ActivationCase {
                desc: "a selection in range => that row",
                selected: Some(2),
                n_rows: LEN,
                expected: Some(2),
            },
            ActivationCase {
                desc: "a selection past the end => the top row, never out of bounds",
                selected: Some(9),
                n_rows: LEN,
                expected: Some(0),
            },
        ];

        for case in &cases {
            assert_eq!(
                activation_index(case.selected, case.n_rows),
                case.expected,
                "case: {} — activation_index({:?}, {}) must be {:?}. With zero rows a Some here \
                 makes Enter index into an empty list; with rows present a None makes Enter do \
                 nothing at all, which is the whole purpose of every overlay that calls this.",
                case.desc,
                case.selected,
                case.n_rows,
                case.expected
            );
        }
    }
}
