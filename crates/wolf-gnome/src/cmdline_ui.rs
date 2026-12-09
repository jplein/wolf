//! The pure rulebook behind the command-line strip, the message toast and the
//! completion popup.
//!
//! No cairo, no pango, no widget: every decision is a function of values, so it runs
//! in the fast unit suite the way [`crate::scrollbar`] and [`crate::editor_inset`]
//! do. `pane_view` paints the rectangles these functions describe and decides
//! nothing itself.
//!
//! Its pure seams are `cmdline_columns` and `cmdline_view`, the `toast_*` rules with
//! `carried_scroll` and `prompt_answered`, the `pum_*` rules, and the cell rules `text_cells`,
//! `cell_clusters` and `clip_to_cells`.
//!
//! ## Three surfaces, one strip's worth of layout space
//!
//! `ext_messages` empties grid 1 and forces `cmdheight=0`, so the command line, the
//! messages and the completion menu all arrive as folded snapshot fields rather than
//! as cells. The strip at the window's bottom is one grid row and stays one grid row:
//! its height is subtracted from the pane area, so a strip that grew with its content
//! would issue a `resize_grid` on every message and reflow the buffer under the
//! reader. The toast and the popup are therefore overlay surfaces, which consume no
//! layout space at all.
//!
//! ## What "scrollable" means for a toast
//!
//! A height budget plus an offset. [`toast_budget_rows`] converts the space above the
//! strip into a line count, [`toast_view`] picks which lines that budget shows, and
//! the offset moves the window back through the older lines. Zero is pinned to the
//! newest line, which is the one a single-line message shows.
//!
//! **Key-driven paging is impossible here, not merely undesirable.**
//! `wolf_core::InputEvent::is_toast_dismissing` makes every `Key` dismiss a
//! non-prompt toast, so a key bound to page the toast would destroy the surface it
//! was paging. The offset is therefore driven by a scroll gesture over the toast, and
//! that gesture is consumed rather than forwarded — which is the front-end-owned
//! exemption `specs/architecture.md` already records under "Input: events".
//!
//! ## The answered-prompt rule belongs to core
//!
//! A `confirm` dialog is resolved inside Neovim, and `wolf_core::redraw::fold`'s `cmdline_hide`
//! moves the confirm toast's messages into `PendingConfirm` and hides the toast,
//! restoring them only when a matching re-prompt arrives in a later flush. So the
//! front-end owes no dismissal logic of its own: [`prompt_answered`] names the
//! observable that follows from core's rule, and the only thing it drives is
//! forgetting a scroll offset into messages that may be gone.
//!
//! ## Widths are cells
//!
//! Every width here is in grid cells by GLib's tables, the ones VTE uses: a wide
//! character is two cells and a zero-width one is none. `crate::render::draw_cells`
//! draws the command-line strip, the toast and the popup on those same cells, so a box
//! sized here holds what is drawn and a caret counted here sits on the glyph it marks; a
//! Pango run would advance by its own rounded glyph widths instead. GLib rather than a
//! width crate because this crate already links it, and a new crate would move
//! `Cargo.lock` and the Bazel lockfiles for a crate Bazel never builds.

use gtk::glib::Unichar;
use wolf_core::{PumItem, ToastChunk};

/// The fraction of the space above the strip a toast may occupy.
///
/// Half, so a long `:messages` dump never hides the buffer it is describing. The
/// budget is a line count derived from it rather than a pixel height, because a
/// partly drawn last line reads as a rendering fault.
pub const TOAST_MAX_HEIGHT_FRACTION: f64 = 0.5;

/// Inner padding around the toast's and the popup's text, in device pixels.
///
/// Device pixels rather than points, the unit this crate paints in — the same
/// reinterpretation `crate::statusbar_layout`'s constants carry.
pub const SURFACE_PADDING_PX: f64 = 6.0;

/// The most completion rows the popup shows at once.
///
/// Ten, matching Neovim's own `pumheight` idiom. A taller popup would cover most of
/// a pane for a list the user scrolls through one item at a time.
pub const PUM_MAX_ROWS: usize = 10;

/// The most columns the popup is allowed to grow to.
///
/// A completion `info` field can be a whole paragraph; without a cap one item would
/// stretch the popup past the window edge.
pub const PUM_MAX_COLS: usize = 60;

/// The column a byte offset into the command line lands on, counting from the line's
/// first cell, the prompt's. It is the strip's column only until [`cmdline_view`]
/// scrolls the line; from then on the strip's column is this one less its `first`.
///
/// `Cmdline::pos` and a cmdline-anchored `Pum::col` are both BYTE offsets into
/// `Cmdline::text()`, while the strip is painted in whole cells from its left edge
/// with no indent. This is the one conversion between the two, and it is one
/// function because the caret and the popup anchor must not drift apart: a second
/// copy is exactly how a popup ends up one column from the caret it belongs to.
///
/// `prefix` is everything drawn ahead of the content — the `prompt` a `confirm()` or
/// `input()` dialog supplies, followed by `firstc`. Both are drawn, so both are paid
/// for here.
///
/// An offset inside a multi-byte character is snapped DOWN to a character boundary,
/// and one past the end is clamped, so no input panics the paint path. Columns are
/// cells, as [`text_cells`] counts them, so a wide character before the offset counts two.
#[must_use]
pub fn cmdline_columns(prefix: &str, text: &str, byte: usize) -> usize {
    let mut b = byte.min(text.len());
    while b > 0 && !text.is_char_boundary(b) {
        b -= 1;
    }
    text_cells(prefix) + text_cells(&text[..b])
}

/// What the one-row strip shows of a command line, and where its caret sits.
///
/// Every column is in grid cells, as [`text_cells`] counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CmdlineView<'a> {
    /// The line's column at the strip's left edge.
    pub first: usize,
    /// The whole clusters the strip draws, from `first` up to its right edge.
    pub shown: &'a str,
    /// The strip column `shown` starts at: one when a wide character straddles `first`, else zero.
    pub shown_col: usize,
    /// The strip column the caret is drawn at.
    pub caret_col: usize,
}

/// What a strip `cols` cells wide shows of `line`, the prompt, `firstc` and the text as one
/// string, with the caret at the line's column `caret`, as [`cmdline_columns`] gives it.
///
/// The strip shows the line from its start until the caret would pass its last cell, and from
/// then on scrolls so the caret sits on that cell, so a command longer than the strip keeps its
/// caret in view. A wide character `first` falls inside is dropped rather than drawn half off
/// the strip, and `shown` ends at the last whole cluster that fits, as [`clip_to_cells`] cuts.
#[must_use]
pub fn cmdline_view(line: &str, caret: usize, cols: usize) -> CmdlineView<'_> {
    let first = caret.saturating_sub(cols.saturating_sub(1));
    let mut byte = 0;
    let mut shown_col = 0;
    for (col, cluster) in cell_clusters(line) {
        if col >= first {
            shown_col = col - first;
            break;
        }
        byte += cluster.len();
    }
    CmdlineView {
        first,
        shown: clip_to_cells(&line[byte..], cols.saturating_sub(shown_col)),
        shown_col,
        caret_col: caret - first,
    }
}

/// The cells one character takes: none when zero-width, two when wide, else one.
fn char_cells(c: char) -> usize {
    if c.is_zero_width() {
        0
    } else if c.is_wide() {
        2
    } else {
        1
    }
}

/// The cells `text` draws over on the grid.
#[must_use]
pub fn text_cells(text: &str) -> usize {
    text.chars().map(char_cells).sum()
}

/// `text` split into clusters, each paired with the column it starts at.
///
/// A cluster is one character plus the zero-width characters after it, so a combining
/// mark is drawn with its base. A leading zero-width character is a cluster of its own
/// at column 0. The last cluster's column plus its cells is [`text_cells`] of `text`.
#[must_use]
pub fn cell_clusters(text: &str) -> Vec<(usize, &str)> {
    let mut clusters: Vec<(usize, &str)> = Vec::new();
    let mut start = 0;
    let mut col = 0;
    let mut start_col = 0;
    for (i, c) in text.char_indices() {
        if i > 0 && !c.is_zero_width() {
            clusters.push((start_col, &text[start..i]));
            start = i;
            start_col = col;
        }
        col += char_cells(c);
    }
    if !text.is_empty() {
        clusters.push((start_col, &text[start..]));
    }
    clusters
}

/// The longest prefix of `text` made of whole clusters that fit in `cols` cells.
///
/// A wide character that would straddle `cols` is dropped rather than drawn half
/// outside the box, and a combining mark stays with its base.
#[must_use]
pub fn clip_to_cells(text: &str, cols: usize) -> &str {
    let mut end = 0;
    for (col, cluster) in cell_clusters(text) {
        if col + text_cells(cluster) > cols {
            break;
        }
        end += cluster.len();
    }
    &text[..end]
}

/// How many toast lines fit in `available_px` of space above the strip.
///
/// At least one: a budget of zero would hide a message entirely, which is worse than
/// a cramped one. A non-finite input or a non-positive cell collapses to one line
/// rather than propagating, the same defensive shape
/// [`crate::editor_inset::grid_rect`] uses.
#[must_use]
pub fn toast_budget_rows(available_px: f64, cell_h: f64) -> usize {
    if !available_px.is_finite() || !cell_h.is_finite() || cell_h <= 0.0 {
        return 1;
    }
    let rows = (available_px.max(0.0) * TOAST_MAX_HEIGHT_FRACTION / cell_h).floor();
    if rows < 1.0 {
        return 1;
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "rows is finite, floored and >= 1.0 here"
    )]
    {
        (rows as usize).max(1)
    }
}

/// The slice of a toast's lines that is on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToastView {
    /// Index of the first visible line.
    pub first: usize,
    /// How many lines are visible.
    pub len: usize,
    /// Whether any line is off screen, so the surface is worth scrolling.
    pub scrollable: bool,
}

/// Which lines of a `total`-line toast a `budget`-line surface shows at `scroll`.
///
/// `scroll` counts lines BACK from the newest: zero pins the window to the end, so a
/// message that arrives while the user has scrolled back does not silently replace
/// the line being read — the caller decides that, through [`carried_scroll`].
#[must_use]
pub fn toast_view(total: usize, budget: usize, scroll: usize) -> ToastView {
    let budget = budget.max(1);
    let len = total.min(budget);
    let max_scroll = total.saturating_sub(len);
    let scroll = scroll.min(max_scroll);
    ToastView {
        first: max_scroll - scroll,
        len,
        scrollable: total > len,
    }
}

/// Clamps a requested scroll offset into what `total` and `budget` allow.
///
/// Takes an `i64` because a scroll gesture accumulates a signed delta, and returning
/// the clamp rather than refusing means a fast flick lands at the top instead of
/// being dropped.
#[must_use]
pub fn toast_scroll_clamp(total: usize, budget: usize, requested: i64) -> usize {
    let budget = budget.max(1);
    let max = total.saturating_sub(total.min(budget));
    if requested <= 0 {
        return 0;
    }
    #[allow(
        clippy::cast_sign_loss,
        reason = "requested is strictly positive on this arm"
    )]
    let requested = requested as usize;
    requested.min(max)
}

/// The offset a scroll gesture worth `steps` whole lines lands on.
///
/// A positive `steps` DECREASES the offset and a negative one increases it, the
/// inverse of the grid's sign convention: a positive GDK `dy` moves toward the end of
/// the buffer, which for a toast is its NEWEST line, while the offset counts lines
/// back from that newest line.
///
/// The negation is done in `i64` (`-i64::from(steps)`) and never in `i32`, because
/// `-i32::MIN` overflows and panics in a debug build.
///
/// The result is clamped rather than refused, which is what makes a fast flick land
/// at the oldest line instead of being dropped; see [`toast_scroll_clamp`].
#[must_use]
pub fn toast_scroll_next(current: usize, steps: i32, total: usize, budget: usize) -> usize {
    let requested = i64::try_from(current)
        .unwrap_or(i64::MAX)
        .saturating_add(-i64::from(steps));
    toast_scroll_clamp(total, budget, requested)
}

/// The scroll offset to carry into the next frame.
///
/// A changed line count is a different message, so the surface re-pins to the newest
/// line rather than keeping an offset into lines the message does not have. Otherwise
/// the offset survives, re-clamped against the current budget so a window resize
/// cannot strand it past the end.
#[must_use]
pub fn carried_scroll(prev_lines: usize, next_lines: usize, budget: usize, scroll: usize) -> usize {
    if prev_lines == next_lines {
        toast_scroll_clamp(
            next_lines,
            budget,
            i64::try_from(scroll).unwrap_or(i64::MAX),
        )
    } else {
        0
    }
}

/// Whether the toast surface is on screen this frame.
///
/// A visible toast with no lines is an empty box, not a message, and Neovim does emit
/// one: a `msg_show` whose content is a single empty chunk.
#[must_use]
pub fn toast_is_shown(visible: bool, lines: usize) -> bool {
    visible && lines > 0
}

/// Whether a `confirm` prompt that was on screen has stopped being shown.
///
/// Core owns the decision and this is only its observable: `wolf_core::redraw::fold`'s `cmdline_hide`
/// stashes a confirm toast's messages and hides the toast on EVERY hide, restoring
/// them when a matching re-prompt arrives in a later flush. So the predicate is
/// exactly "a prompt was showing and the toast is hidden this frame", which is a
/// resolved dialog most of the time and a transient the rest: an invalid keypress
/// produces a wake in which the toast is hidden while the dialog is still open, the
/// front-end forgets the scroll offset, and the surface blinks for one frame until
/// the re-prompt restores it. Benign, and the whole of what this predicate drives
/// is that forgotten offset.
///
/// Nothing in this crate may dismiss a prompt on its own. The re-prompt is core's,
/// and a front-end that hid the toast on the keypress would leave the user answering
/// a question it had already erased.
#[must_use]
pub fn prompt_answered(was_prompt: bool, now_visible: bool) -> bool {
    was_prompt && !now_visible
}

/// The selected completion item, or `None`.
///
/// `Pum::selected` is an `i64` carrying `-1` for "nothing selected", which is the
/// state `:` completion starts in and returns to when the user types past every
/// match. An index past the end is refused rather than clamped: a selection the item
/// list cannot explain is a fold error, and highlighting the last row would hide it.
#[must_use]
pub fn pum_selection(items: usize, selected: i64) -> Option<usize> {
    let idx = usize::try_from(selected).ok()?;
    (idx < items).then_some(idx)
}

/// The slice of a completion list that is on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PumView {
    /// Index of the first visible item.
    pub first: usize,
    /// How many items are visible.
    pub len: usize,
}

/// Which completion items a `budget`-row popup shows, given the selection.
///
/// The window scrolls only as far as the selection forces it, so moving down through
/// a long list keeps the popup still until the selection reaches the last visible
/// row. With nothing selected the list is shown from its start, which is what a
/// freshly opened `:` completion looks like.
#[must_use]
pub fn pum_view(items: usize, selected: Option<usize>, budget: usize) -> PumView {
    let budget = budget.max(1);
    let len = items.min(budget);
    let first = match selected {
        Some(sel) if sel >= len => (sel + 1 - len).min(items.saturating_sub(len)),
        _ => 0,
    };
    PumView { first, len }
}

/// The text one completion row draws.
///
/// `word` is what gets inserted and is always present; `kind` and `menu` are hints
/// Neovim may leave empty, and an empty one contributes no separator, so a row never
/// ends in trailing space that a width measurement would then pay for.
#[must_use]
pub fn pum_item_label(item: &PumItem) -> String {
    let mut label = item.word.clone();
    for extra in [&item.kind, &item.menu] {
        if !extra.is_empty() {
            label.push(' ');
            label.push_str(extra);
        }
    }
    label
}

/// The popup's width in grid cells ([`text_cells`]): its widest visible row, capped at
/// [`PUM_MAX_COLS`].
///
/// Measured over the VISIBLE rows only. Measuring the whole list would make the popup
/// jump wider the moment a long item scrolled into range, and narrower again when it
/// left.
#[must_use]
pub fn pum_width_cols(items: &[PumItem], view: PumView) -> usize {
    items
        .iter()
        .skip(view.first)
        .take(view.len)
        .map(|i| text_cells(&pum_item_label(i)))
        .max()
        .unwrap_or(0)
        .min(PUM_MAX_COLS)
}

/// The toast's width in grid cells: its widest VISIBLE line, where a line's width is
/// the sum of its chunks' [`text_cells`].
///
/// Measured over the visible slice only, which is what makes the surface's size a
/// function of the scroll offset — the reason `pane_view` re-places the box on a
/// scroll gesture rather than only repainting it. There is no column cap here: the
/// toast's only cap is a pixel clamp against the live container width, which the
/// widget layer owns.
#[must_use]
pub fn toast_width_cols(lines: &[Vec<ToastChunk>], view: ToastView) -> usize {
    lines
        .iter()
        .skip(view.first)
        .take(view.len)
        .map(|l| l.iter().map(|c| text_cells(&c.text)).sum::<usize>())
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(word: &str, kind: &str, menu: &str) -> PumItem {
        PumItem {
            word: word.to_string(),
            kind: kind.to_string(),
            menu: menu.to_string(),
            info: String::new(),
        }
    }

    // `attr_id` is fixed at 0 rather than varied: width is a function of text alone,
    // and a varying id would read as if the highlight mattered here.
    fn chunk(text: &str) -> ToastChunk {
        ToastChunk {
            text: text.to_string(),
            attr_id: 0,
        }
    }

    fn line(texts: &[&str]) -> Vec<ToastChunk> {
        texts.iter().copied().map(chunk).collect()
    }

    #[test]
    fn cmdline_columns_counts_the_prefix_and_the_bytes_before_the_offset() {
        // (firstc, text, byte, expected columns)
        let table: &[(&str, &str, usize, usize)] = &[
            (":", "", 0, 1),
            (":", "set", 0, 1),
            (":", "set", 3, 4),
            (":", "set", 1, 2),
            ("/", "abc", 2, 3),
            ("", "abc", 3, 3),
        ];
        for (firstc, text, byte, want) in table {
            assert_eq!(
                cmdline_columns(firstc, text, *byte),
                *want,
                "firstc {firstc:?} text {text:?} byte {byte}"
            );
        }
    }

    #[test]
    fn cmdline_columns_snaps_a_mid_character_offset_down_and_clamps_past_the_end() {
        // "é" is two bytes; byte 1 is inside it.
        assert_eq!(cmdline_columns(":", "é", 1), 1, "mid-character snaps down");
        assert_eq!(
            cmdline_columns(":", "é", 2),
            2,
            "the boundary counts one char"
        );
        assert_eq!(cmdline_columns(":", "é", 99), 2, "past the end clamps");
        assert_eq!(
            cmdline_columns(":", "", 99),
            1,
            "empty text clamps to firstc"
        );
    }

    #[test]
    fn toast_budget_rows_is_half_the_space_and_never_zero() {
        assert_eq!(
            toast_budget_rows(400.0, 20.0),
            10,
            "400 px, half, 20 px cells"
        );
        assert_eq!(toast_budget_rows(41.0, 20.0), 1, "one whole line fits");
        assert_eq!(
            toast_budget_rows(20.0, 20.0),
            1,
            "a partial line still gives one"
        );
        assert_eq!(toast_budget_rows(0.0, 20.0), 1, "no space still gives one");
        assert_eq!(
            toast_budget_rows(-100.0, 20.0),
            1,
            "a negative extent gives one"
        );
        assert_eq!(toast_budget_rows(f64::NAN, 20.0), 1, "NaN collapses");
        assert_eq!(toast_budget_rows(400.0, 0.0), 1, "a zero cell collapses");
        assert_eq!(
            toast_budget_rows(400.0, f64::INFINITY),
            1,
            "an infinite cell collapses"
        );
    }

    #[test]
    fn toast_view_pins_to_the_newest_line_and_scrolls_back_through_the_older_ones() {
        // (total, budget, scroll, first, len, scrollable)
        let table: &[(usize, usize, usize, usize, usize, bool)] = &[
            (1, 5, 0, 0, 1, false),
            (5, 5, 0, 0, 5, false),
            (5, 2, 0, 3, 2, true),
            (5, 2, 1, 2, 2, true),
            (5, 2, 3, 0, 2, true),
            (5, 2, 99, 0, 2, true),
            (0, 3, 0, 0, 0, false),
            (5, 0, 0, 4, 1, true),
        ];
        for (total, budget, scroll, first, len, scrollable) in table {
            assert_eq!(
                toast_view(*total, *budget, *scroll),
                ToastView {
                    first: *first,
                    len: *len,
                    scrollable: *scrollable
                },
                "total {total} budget {budget} scroll {scroll}"
            );
        }
    }

    #[test]
    fn toast_scroll_clamp_refuses_a_negative_and_stops_at_the_oldest_line() {
        assert_eq!(
            toast_scroll_clamp(5, 2, -3),
            0,
            "negative clamps to the newest"
        );
        assert_eq!(toast_scroll_clamp(5, 2, 0), 0);
        assert_eq!(toast_scroll_clamp(5, 2, 2), 2);
        assert_eq!(
            toast_scroll_clamp(5, 2, 3),
            3,
            "the oldest line is reachable"
        );
        assert_eq!(toast_scroll_clamp(5, 2, 400), 3, "past the oldest clamps");
        assert_eq!(toast_scroll_clamp(2, 5, 4), 0, "nothing to scroll");
    }

    // The grid's sign is pinned against real Neovim in crates/wolf-ffi/tests/mouse_scroll.rs. A
    // toast's offset counts back from its end, so this seam inverts that sign; only that is pinned.
    #[test]
    fn toast_scroll_next_inverts_the_grids_sign_and_moves_by_the_earned_magnitude() {
        // 10 lines in a 2-line budget (offsets 0..=8): six interior rows catch a flipped sign; two clamp.
        // (current, steps, total, budget, expected)
        let table: &[(usize, i32, usize, usize, usize)] = &[
            (5, 1, 10, 2, 4),
            (5, -1, 10, 2, 6),
            (5, 2, 10, 2, 3),
            (5, -2, 10, 2, 7),
            (4, 3, 10, 2, 1),
            (1, -3, 10, 2, 4),
            (8, 50, 10, 2, 0),
            (0, -50, 10, 2, 8),
        ];
        for (current, steps, total, budget, want) in table {
            assert_eq!(
                toast_scroll_next(*current, *steps, *total, *budget),
                *want,
                "current {current} steps {steps} total {total} budget {budget}: a \
                 positive step count moves toward the newest line and DECREASES the \
                 offset, a negative one moves back through the older lines and \
                 increases it, and either moves by the whole magnitude the gesture \
                 earned. Three distinguishable failures: the mirrored offset means \
                 the sign was not inverted, an offset one away from `current` means a \
                 flick was reduced to a single line, and an unmoved `current` means \
                 the steps were dropped"
            );
        }

        assert_eq!(
            toast_scroll_next(0, i32::MIN, 10, 2),
            8,
            "i32::MIN must invert without panicking and land on the oldest line. The \
             production expression is `-i64::from(steps)` precisely because \
             `i64::from(-steps)` would negate in i32, where `-i32::MIN` overflows and \
             PANICS in a debug build — so a panic here rather than a wrong number is \
             the outcome this case exists to catch. A 0 instead would mean the sign \
             was not inverted at all"
        );
    }

    #[test]
    fn carried_scroll_forgets_the_offset_when_the_message_changes() {
        assert_eq!(
            carried_scroll(5, 5, 2, 3),
            3,
            "the same message keeps its offset"
        );
        assert_eq!(carried_scroll(5, 6, 2, 3), 0, "a longer message re-pins");
        assert_eq!(carried_scroll(5, 1, 2, 3), 0, "a shorter message re-pins");
        assert_eq!(
            carried_scroll(9, 9, 8, 7),
            1,
            "a grown budget re-clamps a surviving offset"
        );
    }

    #[test]
    fn toast_is_shown_needs_both_a_visible_flag_and_a_line() {
        assert!(toast_is_shown(true, 1));
        assert!(
            !toast_is_shown(true, 0),
            "an empty message is not a surface"
        );
        assert!(!toast_is_shown(false, 3));
        assert!(!toast_is_shown(false, 0));
    }

    #[test]
    fn prompt_answered_is_a_prompt_that_stopped_being_visible() {
        assert!(prompt_answered(true, false), "the dialog closed");
        assert!(!prompt_answered(true, true), "still waiting for an answer");
        assert!(!prompt_answered(false, false), "no prompt was showing");
        assert!(!prompt_answered(false, true));
    }

    #[test]
    fn pum_selection_maps_minus_one_and_out_of_range_to_none() {
        assert_eq!(pum_selection(3, -1), None, "nothing selected");
        assert_eq!(pum_selection(3, 0), Some(0));
        assert_eq!(pum_selection(3, 2), Some(2));
        assert_eq!(pum_selection(3, 3), None, "one past the end is refused");
        assert_eq!(pum_selection(0, 0), None, "an empty list selects nothing");
        assert_eq!(pum_selection(3, -7), None);
        assert_eq!(pum_selection(3, i64::MAX), None);
    }

    #[test]
    fn pum_view_holds_still_until_the_selection_leaves_the_window() {
        // (items, selected, budget, first, len)
        let table: &[(usize, Option<usize>, usize, usize, usize)] = &[
            (10, None, 3, 0, 3),
            (10, Some(0), 3, 0, 3),
            (10, Some(2), 3, 0, 3),
            (10, Some(3), 3, 1, 3),
            (10, Some(9), 3, 7, 3),
            (2, Some(1), 5, 0, 2),
            (0, None, 5, 0, 0),
            (10, Some(9), 0, 9, 1),
        ];
        for (items, selected, budget, first, len) in table {
            assert_eq!(
                pum_view(*items, *selected, *budget),
                PumView {
                    first: *first,
                    len: *len
                },
                "items {items} selected {selected:?} budget {budget}"
            );
        }
    }

    #[test]
    fn pum_item_label_appends_only_the_hints_neovim_filled_in() {
        assert_eq!(pum_item_label(&item("set", "", "")), "set");
        assert_eq!(pum_item_label(&item("set", "f", "")), "set f");
        assert_eq!(pum_item_label(&item("set", "", "opt")), "set opt");
        assert_eq!(pum_item_label(&item("set", "f", "opt")), "set f opt");
    }

    #[test]
    fn pum_width_cols_measures_the_visible_rows_only_and_caps() {
        let items = vec![
            item("a", "", ""),
            item("bbbb", "", ""),
            item("cc", "", ""),
            item(&"z".repeat(200), "", ""),
        ];
        assert_eq!(
            pum_width_cols(&items, PumView { first: 0, len: 3 }),
            4,
            "the long item is off screen and is not paid for"
        );
        assert_eq!(
            pum_width_cols(&items, PumView { first: 3, len: 1 }),
            PUM_MAX_COLS,
            "a very long visible item is capped"
        );
        assert_eq!(
            pum_width_cols(&items, PumView { first: 0, len: 0 }),
            0,
            "nothing visible is zero wide"
        );
    }

    #[test]
    fn toast_width_cols_measures_the_visible_lines_only() {
        // Line 0 is the oldest and line 3 the newest; only the newest is 10 wide.
        let lines = vec![
            line(&["a"]),
            line(&["bbbb"]),
            line(&["cc"]),
            line(&["zzzzzzzzzz"]),
        ];
        let scrolled_back = ToastView {
            first: 0,
            len: 3,
            scrollable: true,
        };
        let at_the_newest = ToastView {
            first: 3,
            len: 1,
            scrollable: true,
        };
        let nothing_visible = ToastView {
            first: 0,
            len: 0,
            scrollable: true,
        };
        let one_whole_line = ToastView {
            first: 0,
            len: 1,
            scrollable: false,
        };

        assert_eq!(
            toast_width_cols(&lines, scrolled_back),
            4,
            "the newest line is off screen and is not paid for; a 10 would mean the \
             whole list was measured instead of the visible slice"
        );
        assert_eq!(
            toast_width_cols(&lines, at_the_newest),
            10,
            "the same message at two offsets has two widths, which is why a scroll \
             gesture must re-place the surface and not only repaint it; a 4 here \
             would mean the offset was ignored and this line would be clipped"
        );
        assert_eq!(
            toast_width_cols(&[line(&["ab", "cde"])], one_whole_line),
            5,
            "a line's chunks sum; a 3 would mean the widest chunk was taken rather \
             than the whole line, and the row would overrun the box by two cells"
        );
        assert_eq!(
            toast_width_cols(&lines, nothing_visible),
            0,
            "nothing visible is zero wide; any other value sizes a box for lines \
             that are not drawn"
        );
        assert_eq!(
            toast_width_cols(&[line(&["éé"])], one_whole_line),
            2,
            "counting is by cell: \"éé\" is 4 bytes and 2 cells, so a 4 would mean \
             len() was measured instead of cells"
        );
    }

    #[test]
    fn text_cells_counts_a_wide_character_as_two_and_a_combining_mark_as_none() {
        // (text, expected cells, why)
        let table: &[(&str, usize, &str)] = &[
            ("", 0, "empty"),
            ("abc", 3, "narrow"),
            ("中", 2, "U+4E2D is East Asian Wide"),
            ("♈", 2, "U+2648 is East Asian Wide"),
            ("a中b", 4, "a wide character among narrow ones"),
            ("e\u{301}", 1, "a combining acute takes no cell of its own"),
            ("é", 1, "precomposed U+00E9 is one narrow character"),
        ];
        for (text, want, why) in table {
            assert_eq!(text_cells(text), *want, "{text:?}: {why}");
        }
    }

    #[test]
    fn cell_clusters_keeps_a_combining_mark_with_its_base_at_the_column_it_starts() {
        assert_eq!(
            cell_clusters("a中e\u{301}b"),
            vec![(0, "a"), (1, "中"), (3, "e\u{301}"), (4, "b")],
            "the wide character spans columns 1 and 2, and the acute rides on its e"
        );
        assert!(cell_clusters("").is_empty(), "empty text has no clusters");
    }

    #[test]
    fn clip_to_cells_cuts_only_between_whole_clusters() {
        // (text, cols, expected prefix, why)
        let table: &[(&str, usize, &str, &str)] = &[
            (
                "ab中c",
                3,
                "ab",
                "the wide character would straddle the edge",
            ),
            ("ab中c", 4, "ab中", "the wide character ends on the edge"),
            ("ab中c", 99, "ab中c", "everything fits"),
            (
                "e\u{301}x",
                1,
                "e\u{301}",
                "the combining mark stays with its base",
            ),
            ("abc", 0, "", "no cells, no text"),
        ];
        for (text, cols, want, why) in table {
            assert_eq!(
                clip_to_cells(text, *cols),
                *want,
                "{text:?} in {cols}: {why}"
            );
        }
    }

    #[test]
    fn toast_width_cols_pays_two_cells_for_a_wide_character() {
        let one_line = ToastView {
            first: 0,
            len: 1,
            scrollable: false,
        };
        let both_lines = ToastView {
            first: 0,
            len: 2,
            scrollable: false,
        };
        assert_eq!(
            toast_width_cols(
                &[line(&["victorlima"]), line(&["中中中中中中"])],
                both_lines
            ),
            12,
            "six wide characters draw over 12 cells; a 10 sizes the box for the ASCII \
             line and leaves the wide line's last character outside it"
        );
        assert_eq!(
            toast_width_cols(&[line(&["ab", "中"])], one_line),
            4,
            "a wide character in the last chunk is 2 cells; a 3 clips the line's last cell"
        );
    }

    #[test]
    fn pum_width_cols_pays_two_cells_for_a_wide_character_and_caps_in_cells() {
        let one_row = PumView { first: 0, len: 1 };
        assert_eq!(
            pum_width_cols(&[item("中中中", "", "")], one_row),
            6,
            "three wide characters are 6 cells; a 3 clips the label's last half"
        );
        assert_eq!(
            pum_width_cols(&[item(&"中".repeat(40), "", "")], one_row),
            PUM_MAX_COLS,
            "40 wide characters are 80 cells, capped; a 40 means characters were counted"
        );
    }
}
