//! Render-state model: the toolkit-agnostic, in-memory description of what should
//! be drawn on screen.
//!
//! `wolf-core` folds Neovim's notifications into the redraw handler's own state and
//! publishes it at each `flush`, and each facet change, into a [`Snapshot`] held behind a single
//! [`SharedSnapshot`] lock. Front-ends read the snapshot on their UI thread (after
//! a wake) and paint it natively. Nothing here draws pixels or references any GUI
//! toolkit.
//!
//! ## Locking invariant
//!
//! There is exactly one [`parking_lot::RwLock`] guarding the snapshot. The redraw
//! handler takes the *write* lock only to swap a flushed screen update in or to apply an
//! out-of-band facet that changed, never holds it across an `.await`, and fires the wake
//! callback only *after* the lock is dropped. Every write guard advances
//! [`Snapshot::generation`] as it drops, so a writer that changes nothing takes none.
//! Readers take the *read* lock, and may clone the [`GridFrame`]s they need and drop it
//! before painting.

use std::collections::HashMap;
use std::ops::{Deref, DerefMut, Range};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use parking_lot::{ArcRwLockReadGuard, RawRwLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::session::protocol::Published;
use crate::session::Tap;

/// An owned read guard over the shared snapshot.
///
/// Unlike [`RwLockReadGuard`], this owns an `Arc` clone of the lock, so it does
/// not borrow the [`SharedSnapshot`] (or anything containing it). This lets the
/// front-end-facing [`crate::api::WolfCore::read_snapshot`] return a guard whose
/// lifetime is independent of `&self`.
pub type OwnedSnapshotReadGuard = ArcRwLockReadGuard<RawRwLock, Snapshot>;

/// Bit shift to extract the red channel from a packed `0xRRGGBB` color.
const RED_SHIFT: u32 = 16;
/// Bit shift to extract the green channel from a packed `0xRRGGBB` color.
const GREEN_SHIFT: u32 = 8;
/// Mask for a single 8-bit color channel.
const CHANNEL_MASK: u32 = 0xFF;

/// The outer/global grid id. Under `ext_multigrid` grid 1 always exists (Neovim
/// resizes it; the command line and messages live there), but editor window
/// content lives on grids `>= 2`. Grid 1 is never painted as window content and
/// is never the active grid while a window grid exists.
pub(crate) const OUTER_GRID_ID: u64 = 1;

/// An RGB color, unpacked from Neovim's packed `0xRRGGBB` integer form.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rgb {
    /// Red channel (0–255).
    pub r: u8,
    /// Green channel (0–255).
    pub g: u8,
    /// Blue channel (0–255).
    pub b: u8,
}

impl Rgb {
    /// Unpacks a Neovim `0xRRGGBB` integer into an [`Rgb`].
    #[must_use]
    pub fn from_packed(packed: u32) -> Self {
        Self {
            r: ((packed >> RED_SHIFT) & CHANNEL_MASK) as u8,
            g: ((packed >> GREEN_SHIFT) & CHANNEL_MASK) as u8,
            b: (packed & CHANNEL_MASK) as u8,
        }
    }
}

impl std::fmt::Debug for Rgb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

/// A single highlight attribute set, as defined by an `hl_attr_define` event.
///
/// Colors are `Option` because a group may leave fg/bg/special unset, in which
/// case the [`DefaultColors`] apply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HlAttr {
    /// Foreground color, if this group sets one.
    pub fg: Option<Rgb>,
    /// Background color, if this group sets one.
    pub bg: Option<Rgb>,
    /// Special color (used for underline/undercurl), if set.
    pub special: Option<Rgb>,
    /// Bold text.
    pub bold: bool,
    /// Italic text.
    pub italic: bool,
    /// Underlined text.
    pub underline: bool,
    /// Curly underline.
    pub undercurl: bool,
    /// Strikethrough text.
    pub strikethrough: bool,
    /// Reverse video (swap fg/bg).
    pub reverse: bool,
}

/// The editor's default foreground/background/special colors, from
/// `default_colors_set`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DefaultColors {
    /// Default foreground color.
    pub fg: Option<Rgb>,
    /// Default background color.
    pub bg: Option<Rgb>,
    /// Default special color.
    pub special: Option<Rgb>,
}

/// A highlight resolved against the defaults, ready to paint.
///
/// `reverse` is applied (fg/bg swapped) so front-ends paint `fg`/`bg` directly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ResolvedStyle {
    /// Effective foreground color.
    pub fg: Option<Rgb>,
    /// Effective background color.
    pub bg: Option<Rgb>,
    /// Effective special color.
    pub special: Option<Rgb>,
    /// Bold text.
    pub bold: bool,
    /// Italic text.
    pub italic: bool,
    /// Underlined text.
    pub underline: bool,
    /// Curly underline.
    pub undercurl: bool,
    /// Strikethrough text.
    pub strikethrough: bool,
}

/// The highlight table: the `hl_id -> attributes` map plus the editor defaults.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct HighlightTable {
    /// Default colors from `default_colors_set`.
    pub defaults: DefaultColors,
    /// Behind an `Arc`, so a clone copies no entry: each publish clones the table, and so does a
    /// reader that keeps it beside a grid frame.
    #[serde(with = "crate::session::wire::arc")]
    attrs: Arc<HashMap<u64, HlAttr>>,
    /// The highlights Neovim's `hl_group_set` last named for the search groups.
    #[serde(default)]
    search: SearchGroups,
}

/// A highlight group whose highlight `hl_group_set` names and core keeps
/// (specs/markdown-stylesheet.md#colours).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchGroup {
    /// `Search`, the search matches.
    Search,
    /// `CurSearch`, the current search match.
    CurSearch,
}

/// The highlight ids `hl_group_set` last named for [`SearchGroup::Search`] and
/// [`SearchGroup::CurSearch`], `0`, the default highlight, before it names one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SearchGroups {
    /// `Search`'s highlight id.
    pub search: u64,
    /// `CurSearch`'s highlight id.
    pub cur_search: u64,
}

impl HighlightTable {
    /// Creates an empty highlight table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Defines (or replaces) the attributes for `hl_id`.
    pub fn define(&mut self, hl_id: u64, attr: HlAttr) {
        Arc::make_mut(&mut self.attrs).insert(hl_id, attr);
    }

    /// Sets the default colors (from `default_colors_set`).
    pub fn set_defaults(&mut self, defaults: DefaultColors) {
        self.defaults = defaults;
    }

    /// Records that `group` draws in highlight `hl_id`, as `hl_group_set` names it.
    pub fn set_search_group(&mut self, group: SearchGroup, hl_id: u64) {
        match group {
            SearchGroup::Search => self.search.search = hl_id,
            SearchGroup::CurSearch => self.search.cur_search = hl_id,
        }
    }

    /// The highlight ids the search groups draw in.
    #[must_use]
    pub fn search_groups(&self) -> SearchGroups {
        self.search
    }

    /// Resolves `hl_id` into a paint-ready [`ResolvedStyle`], applying defaults
    /// for any unset color and honoring `reverse` by swapping fg/bg.
    ///
    /// `hl_id == 0` is the default highlight and resolves to the defaults.
    #[must_use]
    pub fn resolve(&self, hl_id: u64) -> ResolvedStyle {
        self.resolve_over(hl_id, ThemeGroup::default())
    }

    /// Resolves `hl_id` as [`resolve`](Self::resolve) does, over `base`: a colour the
    /// highlight leaves unset takes `base`'s where `base` sets it, else the default, as text
    /// in a floating window takes `NormalFloat`'s.
    ///
    /// `hl_id == 0` resolves to `base` over the defaults.
    #[must_use]
    pub fn resolve_over(&self, hl_id: u64, base: ThemeGroup) -> ResolvedStyle {
        let attr = self.attrs.get(&hl_id).copied().unwrap_or_default();

        let mut fg = attr.fg.or(base.fg).or(self.defaults.fg);
        let mut bg = attr.bg.or(base.bg).or(self.defaults.bg);
        let special = attr.special.or(self.defaults.special);

        if attr.reverse {
            std::mem::swap(&mut fg, &mut bg);
        }

        ResolvedStyle {
            fg,
            bg,
            special,
            bold: attr.bold,
            italic: attr.italic,
            underline: attr.underline,
            undercurl: attr.undercurl,
            strikethrough: attr.strikethrough,
        }
    }
}

/// A single grid cell: one grapheme cluster of text plus its highlight id.
///
/// For a double-width character, the leading cell carries the text and the
/// immediately following cell is a placeholder with empty `text`.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Cell {
    /// The displayed text (one grapheme cluster), or empty for the trailing
    /// placeholder cell of a double-width character.
    pub text: String,
    /// The highlight id resolved via [`HighlightTable`].
    pub hl_id: u64,
}

/// The cell grid: a `rows * cols` matrix in row-major order.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Grid {
    /// Number of columns.
    pub cols: usize,
    /// Number of rows.
    pub rows: usize,
    cells: Vec<Cell>,
}

impl Grid {
    /// Creates a blank grid of the given dimensions.
    #[must_use]
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            cells: vec![Cell::default(); cols * rows],
        }
    }

    /// Resizes the grid to `cols * rows`, PRESERVING the content of every cell that
    /// is within both the old and new bounds. Newly exposed cells are blank.
    ///
    /// This matches the Neovim `ui-linegrid` `grid_resize` contract: a resize is not
    /// a clear (there is a separate `grid_clear` event). Neovim does not re-send
    /// `grid_line` for rows it considers unchanged after a resize, so a UI that
    /// cleared on resize would blank surviving content (e.g. the still-open pane
    /// after a split or close). The overlapping region is therefore copied across.
    pub fn resize(&mut self, cols: usize, rows: usize) {
        let mut next = vec![Cell::default(); cols * rows];
        let copy_cols = cols.min(self.cols);
        let copy_rows = rows.min(self.rows);
        for row in 0..copy_rows {
            for col in 0..copy_cols {
                next[row * cols + col] = self.cells[row * self.cols + col].clone();
            }
        }
        self.cols = cols;
        self.rows = rows;
        self.cells = next;
    }

    /// Clears every cell to the default (empty text, hl_id 0).
    pub fn clear(&mut self) {
        for cell in &mut self.cells {
            *cell = Cell::default();
        }
    }

    /// Returns the cell at `(row, col)`, or `None` if out of bounds.
    #[must_use]
    pub fn cell(&self, row: usize, col: usize) -> Option<&Cell> {
        self.index(row, col).map(|i| &self.cells[i])
    }

    /// Sets the cell at `(row, col)`. Out-of-bounds writes are ignored.
    pub fn set_cell(&mut self, row: usize, col: usize, cell: Cell) {
        if let Some(i) = self.index(row, col) {
            self.cells[i] = cell;
        }
    }

    /// Scrolls a rectangular region by `rows` (positive = up, negative = down),
    /// per the `grid_scroll` event semantics.
    ///
    /// `top`/`bot` are the inclusive-exclusive row bounds and `left`/`right` the
    /// column bounds of the affected region. Rows that move in from outside the
    /// region are left untouched (Neovim repaints them with `grid_line`).
    pub fn scroll(&mut self, top: usize, bot: usize, left: usize, right: usize, rows: i64) {
        if rows == 0 {
            return;
        }
        let left = left.min(self.cols);
        let right = right.min(self.cols);
        let top = top.min(self.rows);
        let bot = bot.min(self.rows);
        if left >= right || top >= bot {
            return;
        }

        if rows > 0 {
            // Content moves up: dst row = src row - rows.
            let rows = rows as usize;
            let mut dst = top;
            while dst + rows < bot {
                self.copy_row_range(dst + rows, dst, left, right);
                dst += 1;
            }
        } else {
            // Content moves down: dst row = src row - rows (rows negative).
            let mag = (-rows) as usize;
            if bot < mag {
                return;
            }
            let mut dst = bot;
            while dst > top + mag {
                dst -= 1;
                self.copy_row_range(dst - mag, dst, left, right);
            }
        }
    }

    /// Returns the concatenated text of `row` (one column per grapheme; the
    /// trailing placeholder of a wide char contributes nothing). Trailing spaces
    /// for empty cells are rendered as a single space each so column alignment is
    /// preserved for callers that slice the string.
    #[must_use]
    pub fn row_text(&self, row: usize) -> String {
        let mut s = String::new();
        if row >= self.rows {
            return s;
        }
        for col in 0..self.cols {
            // Safe: row/col are in bounds here.
            let cell = &self.cells[row * self.cols + col];
            if cell.text.is_empty() {
                // A never-painted cell or a wide char's trailing placeholder: a space keeps
                // the columns aligned.
                s.push(' ');
            } else {
                s.push_str(&cell.text);
            }
        }
        s
    }

    fn index(&self, row: usize, col: usize) -> Option<usize> {
        if row < self.rows && col < self.cols {
            Some(row * self.cols + col)
        } else {
            None
        }
    }

    fn copy_row_range(&mut self, src_row: usize, dst_row: usize, left: usize, right: usize) {
        for col in left..right {
            let cell = self.cells[src_row * self.cols + col].clone();
            self.cells[dst_row * self.cols + col] = cell;
        }
    }
}

/// One grid as a flush published it: immutable once published, behind an `Arc` in
/// [`Snapshot::grids`], and dereferencing to its [`Grid`].
///
/// A painter compares `stamp` to skip a grid nothing changed in, and `row_versions` to repaint
/// only the rows that changed since it last painted.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct GridFrame {
    /// The cells.
    pub grid: Grid,
    /// Per row, the `seq` of the flush at which it last changed.
    pub row_versions: Vec<u64>,
    /// The `seq` of the flush at which anything in the grid last changed.
    pub stamp: u64,
}

impl GridFrame {
    /// A frame of `grid` whose every row and stamp read `version`.
    #[must_use]
    pub fn new(grid: Grid, version: u64) -> Self {
        let row_versions = vec![version; grid.rows];
        Self {
            grid,
            row_versions,
            stamp: version,
        }
    }

    /// Marks the rows in `rows`, clamped to the grid's height, and the grid as changed at
    /// `version`. A row the grid gained since the last mark reads `version` too.
    pub(crate) fn touch(&mut self, rows: Range<usize>, version: u64) {
        self.row_versions.resize(self.grid.rows, version);
        let end = rows.end.min(self.grid.rows);
        let start = rows.start.min(end);
        self.row_versions[start..end].fill(version);
        self.stamp = version;
    }
}

impl Deref for GridFrame {
    type Target = Grid;

    fn deref(&self) -> &Grid {
        &self.grid
    }
}

/// The shape of the cursor for a given mode, from `mode_info_set`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CursorShape {
    /// A full-cell block cursor (typically normal mode).
    #[default]
    Block,
    /// A horizontal bar cursor (typically replace mode).
    Horizontal,
    /// A vertical bar cursor (typically insert mode).
    Vertical,
}

/// Cached descriptor for one cursor mode, from `mode_info_set`.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct ModeInfo {
    /// The mode's short name (e.g. `"normal"`, `"insert"`).
    pub name: String,
    /// The cursor shape used in this mode.
    pub shape: CursorShape,
    /// Cell coverage percentage for bar cursors (1–100), if specified.
    pub cell_percentage: Option<u32>,
    /// Highlight attribute id used for the cursor in this mode, if specified.
    pub attr_id: Option<u64>,
}

/// The cursor's grid position and current mode index.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Cursor {
    /// The grid id the cursor currently lives on (the active window grid). Set by
    /// `grid_cursor_goto`; [`Snapshot::new`] points it at [`OUTER_GRID_ID`].
    pub grid: u64,
    /// Cursor row (grid coordinate).
    pub row: usize,
    /// Cursor column (grid coordinate).
    pub col: usize,
    /// Index into [`Snapshot::mode_infos`] for the current mode.
    pub mode_idx: usize,
}

/// Viewport info from `win_viewport`, for the cursor and top line a saved view captures.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Viewport {
    /// First buffer line visible in the window (0-based buffer line index, as
    /// `win_viewport` reports).
    pub topline: u64,
    /// One past the last visible buffer line (0-based, exclusive).
    pub botline: u64,
    /// The cursor's buffer line (0-based buffer line index).
    pub curline: u64,
    /// The cursor's 0-based byte column, as `win_viewport` reports it.
    pub curcol: u64,
    /// Total number of lines in the buffer.
    pub linecount: u64,
}

/// Per-window layout + viewport info, learned from `win_pos`/`win_viewport`.
///
/// Keyed in [`Snapshot::windows`] by the window's grid id. The window-handle
/// (`win`) is stored as an `i64` — the same form used for `nvim_set_current_win`
/// / `nvim_win_close` later — decoded from the redraw stream by
/// [`crate::redraw`] (a `win` arrives either as a plain integer or as a
/// msgpack-`Ext` wrapping an encoded integer).
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct WinInfo {
    /// The grid id this window draws into (`>= 2` for editor windows).
    pub grid: u64,
    /// The Neovim window handle, as an `i64` (see the struct docs).
    pub win: i64,
    /// Window top edge, in outer-grid rows (from `win_pos`).
    pub start_row: usize,
    /// Window left edge, in outer-grid columns (from `win_pos`).
    pub start_col: usize,
    /// Window width in columns (from `win_pos`).
    pub width: usize,
    /// Window height in rows (from `win_pos`).
    pub height: usize,
    /// This window's scroll viewport (from `win_viewport`).
    pub viewport: Viewport,
    /// Whether the window is hidden (from `win_hide`); always `false` in practice
    /// and unused. On a `win_hide` (most notably
    /// a tabpage switch, which hides every window of the leaving tabpage) the
    /// handler REMOVES the window from `Snapshot.windows` entirely rather than
    /// flagging it here, so `windows`/`grid_for_win` reflect only the current
    /// tabpage. The field is retained only to avoid churning the FFI + Swift
    /// surface (`FfiWinInfo::hidden()` / the `!w.hidden()` filters still compile
    /// and behave correctly, since a live window is never hidden).
    pub hidden: bool,
}

/// A window's document measured in screen rows, as `nvim_win_text_height` counts them, for a
/// scrollbar measured in rows: one entry of the `wolf_scroll_rows` notification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScrollRows {
    /// The document's rows: each line as the window wraps it, a closed fold as one row, and
    /// every virtual line.
    pub total: u64,
    /// The rows above the window's first visible row, a partly scrolled first line's included.
    pub above: u64,
    /// The window's height in rows, as `winheight()` reads it, which follows a grid resize.
    pub height: u64,
}

/// The effective colors of one highlight group the `wolf_theme` notification reports.
///
/// Both channels are `Option` because a colorscheme may leave either unset (or
/// define no group at all / clear it); [`ThemeColors`] says what each group's unset
/// channel falls back to. The all-`None` default means "group absent".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ThemeGroup {
    /// Foreground color, if the group sets one.
    pub fg: Option<Rgb>,
    /// Background color, if the group sets one.
    pub bg: Option<Rgb>,
}

/// How a highlight group underlines its text, as the underline attribute `nvim_get_hl` reports
/// names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum UnderlineStyle {
    /// `underline`: a solid line.
    #[default]
    Solid,
    /// `undercurl`: a wavy line.
    Wavy,
    /// `underdouble`: a double line.
    Double,
    /// `underdotted`: a dotted line.
    Dotted,
    /// `underdashed`: a dashed line.
    Dashed,
}

/// One highlight group the `wolf_theme` notification reports with the attributes a preview's link
/// takes from it, as well as its colours, links followed; [`Snapshot::preview_colours`] resolves
/// them into a [`LinkFace`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ThemeFace {
    /// Foreground color, if the group sets one.
    pub fg: Option<Rgb>,
    /// Background color, if the group sets one.
    pub bg: Option<Rgb>,
    /// Special color, `sp`, which colours an underline, if the group sets one.
    pub sp: Option<Rgb>,
    /// Bold text.
    pub bold: bool,
    /// Italic text.
    pub italic: bool,
    /// The group's underline, `None` when it sets none. Neovim reports at most one style.
    pub underline: Option<UnderlineStyle>,
    /// Strikethrough text.
    pub strikethrough: bool,
    /// Reverse video: the foreground and the background swapped.
    pub reverse: bool,
}

/// The highlight groups a preview page's colours and its links' face come from, each as Neovim
/// resolves it, links followed; [`Snapshot::preview_colours`] resolves the fallbacks between them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewGroups {
    /// `@markup.heading.N.markdown`, for levels 1 to 6 in order.
    pub headings: [ThemeGroup; 6],
    /// `@markup.link.label.markdown_inline`, the group the editor paints a link's label in.
    pub link_label: ThemeFace,
    /// `@markup.raw.markdown_inline`.
    pub inline_code: ThemeGroup,
    /// `OrlandoCodeBlock`, the background the editor paints behind a fenced code block.
    pub code_block: ThemeGroup,
    /// `@markup.raw.block.markdown`.
    pub raw_block: ThemeGroup,
    /// `@markup.quote.markdown`.
    pub quote: ThemeGroup,
    /// `WinSeparator`.
    pub separator: ThemeGroup,
    /// `StatusLine`.
    pub status_line: ThemeGroup,
}

/// A preview page's link, as `specs/markdown-stylesheet.md#colours` gives it from the link
/// label's group: always underlined, whether or not the pointer is over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkFace {
    /// The link's text colour.
    pub text: Rgb,
    /// Its background, `None` for none.
    pub background: Option<Rgb>,
    /// Whether it is bold.
    pub bold: bool,
    /// Whether it is italic.
    pub italic: bool,
    /// Its underline's style.
    pub underline: UnderlineStyle,
    /// Its underline's colour: the group's `sp`, else the link's text colour.
    pub underline_colour: Rgb,
    /// Whether it is struck through as well as underlined.
    pub strikethrough: bool,
}

/// A preview page's colours, each resolved down its fallback chain to `Normal`'s, and its links'
/// face, as `specs/markdown-stylesheet.md#colours` gives them; see [`Snapshot::preview_colours`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewColours {
    /// Body text.
    pub text: Rgb,
    /// The page background.
    pub background: Rgb,
    /// Heading text, for levels 1 to 6 in order.
    pub headings: [Rgb; 6],
    /// Every link's face.
    pub link: LinkFace,
    /// Inline code text.
    pub code_text: Rgb,
    /// Inline code background.
    pub code_background: Rgb,
    /// A fenced code block's background.
    pub block_background: Rgb,
    /// Block quote text.
    pub quote: Rgb,
    /// Table cell borders and the horizontal rule.
    pub rule: Rgb,
    /// A table header's background.
    pub header_background: Rgb,
    /// A search match's text.
    pub search_text: Rgb,
    /// A search match's background.
    pub search_background: Rgb,
    /// The current search match's text.
    pub current_text: Rgb,
    /// The current search match's background.
    pub current_background: Rgb,
    /// Whether Neovim's `&background` is `dark`, which gives the page's `color-scheme`.
    pub dark: bool,
}

/// The theme colors core learns outside the grid: the optional `WolfCursor` /
/// `WolfTitlebar` highlight groups, the standard `NormalFloat`, the preview's groups and
/// `&background` (see [`crate::redraw`]'s `wolf_theme` handling). All-`None` by default; a
/// front-end falls back to its existing behavior for an unset Wolf group's channel, and to
/// `Normal`'s for an unset `NormalFloat` channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ThemeColors {
    /// `WolfCursor`: bg drives the app cursor fill, fg the glyph color.
    pub cursor: ThemeGroup,
    /// `WolfTitlebar`: bg is the titlebar background on both front-ends when set,
    /// ahead of `Normal`'s, and on `wolf-gnome` the tab bar's too; fg is carried and
    /// applied by no front-end.
    pub titlebar: ThemeGroup,
    /// `NormalFloat`, read through its links: the message toast's colours, as Neovim draws
    /// a message window, a float, in them; see [`Snapshot::toast_style`].
    pub normal_float: ThemeGroup,
    /// The groups a preview page's colours and its links' face come from; see
    /// [`Snapshot::preview_colours`].
    pub preview: PreviewGroups,
    /// `&background`: `Some(true)` for `dark`, `Some(false)` for `light`, and `None` until a
    /// `wolf_theme` reports it.
    pub dark: Option<bool>,
}

/// Where a preview pane's source Markdown lives, learned from the `wolf_windows`
/// notification.
///
/// A preview pane is backed by a real Neovim scratch buffer named
/// `Preview: <basename>` carrying `b:wolf_preview_source`. The
/// `wolf_windows` autocmds scan windows for that buffer variable and report, per
/// preview window (keyed in [`Snapshot::previews`] by the preview WINDOW handle),
/// the SOURCE buffer's number and absolute path. Core renders each source's body
/// itself and pushes it into [`Snapshot::preview_bodies`].
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewInfo {
    /// The Neovim buffer number of the SOURCE Markdown buffer (NOT the scratch
    /// preview buffer). Keys into [`Snapshot::markdown_ticks`] for the live tick.
    pub source_bufnr: i64,
    /// Absolute path of the source Markdown file.
    pub source_path: PathBuf,
    /// Whether the SOURCE Markdown buffer is in full-width mode (it carries a
    /// truthy `b:wolf_full_width`). Updated out-of-band from the redraw stream via
    /// the `wolf_windows` notification (see [`crate::redraw`]). The front-end frames this
    /// preview pane's web view to the capped+centered rect when `false`, or the
    /// full inset pane when `true`. Defaults to `false`.
    pub source_full_width: bool,
    /// The preview scratch buffer the window shows, the `buf` the `wolf_windows` report names,
    /// whose search matches [`Snapshot::search_matches`] keeps
    /// (specs/preview-navigation.md#the-matches).
    pub scratch_bufnr: i64,
}

/// The page of a window of an edit pane that edits in place, while the window shows a named
/// Markdown buffer (`specs/preview.md#edit-in-place-pages`).
///
/// Keyed in [`Snapshot::in_place`] by the WINDOW handle. The `source_*` fields are read from the
/// buffer the window itself shows, as a [`PreviewInfo`]'s are from a preview's source, and
/// `cursor` is that window's own. Core renders the buffer's body into
/// [`Snapshot::preview_bodies`], shared with any preview of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InPlaceInfo {
    /// The Neovim buffer number of the Markdown buffer the window shows. Keys into
    /// [`Snapshot::preview_bodies`] and [`Snapshot::markdown_ticks`].
    pub source_bufnr: i64,
    /// Absolute, canonical path of the buffer's file.
    pub source_path: PathBuf,
    /// Whether the buffer is in full-width mode (it carries a truthy `b:wolf_full_width`), which
    /// decides whether the page renders capped or full-width.
    pub source_full_width: bool,
    /// The window's own cursor, with [`MarkdownCursor`]'s semantics, current after every cursor
    /// move in the window and from the window's first `wolf_windows` report.
    pub cursor: MarkdownCursor,
}

/// What `init.lua`'s refit last reported of the active range of a window of
/// [`Snapshot::in_place`]: which units are raw, how many rows they take and where the window's
/// view starts (`specs/edit-in-place.md#the-refit`).
///
/// Keyed in [`Snapshot::in_place_frames`] by the WINDOW handle. Every line is 1-based.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InPlaceFrame {
    /// The buffer the window shows, its [`InPlaceInfo::source_bufnr`].
    pub source_bufnr: i64,
    /// The `changedtick` of the unit table the range's marks came from, a [`PreviewBody::tick`].
    pub tick: u64,
    /// The range's first line in that table, as the body's unit tags name it.
    pub table_first: u32,
    /// The range's last line in that table.
    pub table_last: u32,
    /// The range's first line as the buffer stands.
    pub first_line: u32,
    /// The range's last line as the buffer stands.
    pub last_line: u32,
    /// The screen rows the range takes in the window.
    pub rows: u32,
    /// How many of those rows lie above the window's first row: `0` while the view is pinned to
    /// the range's first line, and below `0` while the range starts below that row, at window
    /// row `-anchor`.
    pub anchor: i32,
    /// The view's first line, `winsaveview().topline`.
    pub top_line: u32,
    /// The screen columns of `top_line` the view skips, `winsaveview().skipcol`.
    pub skipcol: u32,
    /// Whether the window's last row shows a line below `top_line` that the window's end cuts,
    /// which Neovim ends with `@@@`.
    pub cut: bool,
    /// How many times the window's refit has found the user acting in it, as the refit counts
    /// (`specs/edit-in-place.md#the-refit`).
    pub act: u64,
    /// The [`PreviewBody::version`] of the body whose unit table `table_first` and `table_last`
    /// are lines of: the newest body of the buffer at `tick` core holds. A published frame's
    /// names a body [`Snapshot::in_place_body`] answers; it is `0` in the redraw fold's own state,
    /// which holds no body.
    pub body_version: u64,
    /// The window's running counts of Vim's scroll commands, which the page runs
    /// (`specs/edit-in-place.md#vims-scroll-commands`).
    pub scroll: PageScroll,
    /// The window's count of clicks on its page's rendered text, which the page scrolls for once
    /// (`specs/edit-in-place.md#clicks`).
    pub click: PageClick,
    /// Whether the window is shown whole for a `:` line entered from it, from the refit that
    /// turns it to the first refit after the line ran, so the page draws every row of its grid
    /// (`specs/page-search.md#the-window-shown-whole`).
    pub whole: bool,
    /// The window's count of search lines that ended, with where the last one landed, which the
    /// page scrolls for once (`specs/page-search.md#a-search-command-line`).
    pub land: PageLand,
    /// Whether a `/` or `?` line entered from the window holds it, so the frame names the units
    /// of the match its search would land on (`specs/page-search.md#the-landing-range`).
    pub search: bool,
    /// While [`InPlaceFrame::search`] is set, the window row the cursor stands on in Neovim's own
    /// view, `0` for the first, or `None` when it stands where it stood as the line opened; `None`
    /// while no such line holds the window (`specs/page-search.md#the-landing-range`).
    pub search_row: Option<u32>,
}

/// Where an alignment of the z family puts the cursor's row in the page's viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RowAt {
    /// At the viewport's top: `zt`, `z<CR>`.
    Top,
    /// At the viewport's middle: `zz`, `z.`.
    Middle,
    /// At the viewport's bottom: `zb`, `z-`.
    Bottom,
}

/// A window's running counts of the remapped scroll commands typed in it, which every refit
/// reports, so the page runs each command once though it skips a presentation
/// (`specs/edit-in-place.md#vims-scroll-commands`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PageScroll {
    /// How many remapped scroll commands have been typed in the window.
    pub seq: u64,
    /// The cells the scroll commands typed since the last alignment scroll the page by, down
    /// positive.
    pub cells: i64,
    /// The `seq` of the last alignment, `0` before any.
    pub align: u64,
    /// Where that alignment puts the cursor's row, `None` before any.
    pub to: Option<RowAt>,
}

/// What `init.lua` last reported of a window that shows a preview's scratch: the window's cursor
/// and its running counts of the pager keys typed in it, which the preview's page runs and
/// follows (`specs/preview-navigation.md#the-running-counts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Pager {
    /// The scratch buffer the window shows.
    pub scratch_bufnr: i64,
    /// The cursor's 1-based line.
    pub line: u32,
    /// The cursor's 0-based byte column.
    pub col: u32,
    /// The scratch's line count.
    pub lines: u32,
    /// How many of the window's cursor moves the page follows.
    pub follow: u64,
    /// The window's running counts of the scroll keys.
    pub scroll: PagerScroll,
    /// The search line that holds the window, `None` while none does
    /// (specs/preview-navigation.md#a-search-line).
    pub search: Option<PagerSearch>,
    /// The window's running count of search lines that held it and ended.
    pub land: PagerLand,
}

/// A `/` or `?` line that holds a preview's window, as its pager reports it
/// (specs/preview-navigation.md#a-search-line).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PagerSearch {
    /// Whether the cursor stands where it stood as the line opened.
    pub back: bool,
}

/// A preview window's running count of the search lines that held it and ended, which every
/// report carries, so the page takes each landing once though it skips a presentation
/// (specs/preview-navigation.md#a-search-line).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PagerLand {
    /// How many search lines that held the window have ended.
    pub seq: u64,
    /// Whether the cursor stood where it stood as the last of them opened, once it ended.
    pub back: bool,
}

/// A preview window's running counts of the pager's scroll keys, which every report carries, so
/// the page runs each key once though it skips a presentation
/// (`specs/preview-navigation.md#the-running-counts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PagerScroll {
    /// How many scroll keys have been typed in the window, `zt`, `zz` and `zb` among them.
    pub seq: u64,
    /// The cells the keys typed since the last alignment scroll the page by, down positive.
    pub cells: i64,
    /// The half viewports the keys typed since the last alignment scroll the page by.
    pub halves: i64,
    /// The viewports less two the keys typed since the last alignment scroll the page by.
    pub pages: i64,
    /// The `seq` of the last alignment, `0` before any.
    pub align: u64,
    /// Where that alignment puts the cursor's place, `None` before any.
    pub to: Option<RowAt>,
}

/// A window's running count of clicks on its page's rendered text that moved the cursor, which
/// every refit reports, so the page makes each click's retarget once
/// (`specs/edit-in-place.md#clicks`).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PageClick {
    /// How many clicks on the page's rendered text have moved the window's cursor.
    pub seq: u64,
    /// The top of the unit the last one landed on, in the viewport's CSS pixels, as the page
    /// answered it.
    pub top: f64,
}

/// A window's running count of search command lines that ended, which every refit reports, so
/// the page scrolls once for each (`specs/page-search.md#a-search-command-line`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PageLand {
    /// How many search lines in the window have ended.
    pub seq: u64,
    /// The window row the cursor stood on in Neovim's own view after the last one ran, `0` for
    /// the first, or `None` when the cursor stood where it stood as that line opened.
    pub row: Option<u32>,
}

/// The bodies core holds for one buffer an [`in_place`](Snapshot::in_place) window shows,
/// beside its newest in [`Snapshot::preview_bodies`], so that a frame's body stays readable
/// after newer bodies, whose unit tables Neovim dropped, replace it there.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InPlaceBodies {
    /// The [`PreviewBody::version`] of the body whose unit table Neovim took for the buffer, its
    /// marks' table, or `0` while core knows of none.
    pub marks: u64,
    /// Each body an [`InPlaceFrame`] of the buffer names and the `marks` body, each version once,
    /// in ascending version order.
    pub bodies: Vec<PreviewBody>,
}

/// One buffer's search matches as `init.lua` last sent them
/// (specs/page-search.md#search-matches).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SearchMatches {
    /// The buffer's `changedtick` when the matches were found.
    pub tick: u64,
    /// The matches, each within one line, in buffer order. Behind an `Arc`, so a clone copies no
    /// match.
    #[serde(with = "crate::session::wire::arc")]
    pub ranges: Arc<Vec<crate::markdown::projection::SourceRange>>,
}

/// Core's last write of a source's preview scratch, which tells the text the scratch held at
/// which `changedtick` (specs/preview-navigation.md#the-matches).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScratchWritten {
    /// The scratch buffer the write reached.
    pub scratch_bufnr: i64,
    /// The scratch's `changedtick` after the write.
    pub tick: u64,
    /// The [`PreviewBody::version`] of the body whose text the write left in the scratch.
    pub version: u64,
}

/// A previewed source's body as core last rendered it: the inner HTML of the preview page's
/// `<body>`, which [`crate::markdown::preview_page`] composes into a whole page.
///
/// Core's preview renderer writes it into [`Snapshot::preview_bodies`]. A front-end keys a
/// preview pane's reload on `(source bufnr, version)` and the pane's theme, never on `tick`,
/// because a colour change renders again at the same tick.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewBody {
    /// Rises with every body this core publishes, for any source; `0` is never published.
    pub version: u64,
    /// The `changedtick` of the text the body renders, read in the one request that read the
    /// source buffer's lines, so it is the text's own and can be ahead of
    /// [`Snapshot::markdown_ticks`].
    pub tick: u64,
    /// The body's HTML.
    #[serde(with = "crate::session::wire::arc_str")]
    pub body: Arc<str>,
    /// The code-highlight cache's epoch the body was rendered at, which a colour change
    /// advances.
    pub(crate) epoch: u64,
    /// The unit table of the text the body renders, whose units the body's unit tags name
    /// (specs/preview.md#unit-tags). Behind an `Arc`, so a clone copies no unit.
    #[serde(with = "crate::session::wire::arc")]
    pub units: Arc<Vec<crate::markdown::Unit>>,
    /// The map from ranges of the text the body renders to the rendered text of its units
    /// (specs/edit-in-place-page.md#the-projection). Behind an `Arc`, as `units` is; a field map
    /// without it reads as the default projection, which maps every range to nothing.
    #[serde(default, with = "crate::session::wire::arc")]
    pub projection: Arc<crate::markdown::projection::Projection>,
    /// Where each part of `body` starts, from which [`crate::markdown::patch::patch`] answers the
    /// patch between two bodies (specs/edit-in-place-page.md#the-patch). Behind an `Arc`, as
    /// `units` is; a field map without it reads as no table, and a body with none gets no patch.
    #[serde(default, with = "crate::session::wire::arc")]
    pub parts: Arc<Option<crate::markdown::parts::PartTable>>,
    /// The map from the text of the source's preview scratch to the rendered text of the body's
    /// units (specs/preview-navigation.md#the-map). Behind an `Arc`, as `units` is; a field map
    /// without it reads as the default map, which holds no line.
    #[serde(default, with = "crate::session::wire::arc")]
    pub text_map: Arc<crate::markdown::preview_text::TextMap>,
}

/// The cursor position in a SOURCE Markdown buffer, as reported by the
/// `wolf_markdown_cursor` notification.
///
/// Named `MarkdownCursor` (NOT `Cursor`) because this module already owns the grid
/// [`Cursor`] type and the two must never be confused: this one is a BUFFER
/// position in the Markdown source, not a screen-grid position.
///
/// The pair addresses the invisible position markers the Markdown renderer emits
/// (`<span class="wolf-src" id="wl-{L}-{C}">`, see [`crate::markdown`]): the
/// front-end rounds `col` down to a multiple of
/// `crate::markdown::MARKER_COLUMN_STRIDE` to build the anchor id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MarkdownCursor {
    /// 1-based hard buffer line (`line('.')`), matching the `wl-{L}-{C}` marker
    /// scheme's `L`. `0` means "never reported".
    pub line: u32,
    /// 0-based CHARACTER column (`charcol('.') - 1`), matching the marker scheme's
    /// `C` — a CHARACTER offset, NOT a byte offset. In insert mode past
    /// end-of-line this can equal the line's character LENGTH (one past the last
    /// character); the front-end's anchor lookup falls back, so that is benign.
    pub col: u32,
}

/// What ONE window is showing, from the `wolf_windows` notification.
///
/// The PARALLEL companion to [`Snapshot::buffers`] (which stays byte-identical for
/// its existing consumers): where `buffers` carries only a named window's path,
/// this carries everything the per-pane navigation history needs to derive a
/// [`crate::nav_history::NavTarget`] — the buffer number, the path (`None` for an
/// unnamed buffer), the drawer flag, and the terminal session the window shows. Every
/// terminal pane, the drawer included, is excluded from navigation history.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WinBuffer {
    /// The Neovim buffer number shown in the window (`0` when undecodable).
    pub bufnr: i64,
    /// The buffer's absolute, canonicalized path, or `None` for an UNNAMED buffer
    /// (unlike [`Snapshot::buffers`], which omits unnamed windows entirely).
    pub path: Option<PathBuf>,
    /// Whether the window is the terminal DRAWER (`w:wolf_drawer`), which the front-ends
    /// keep outside their pane trees.
    pub is_drawer: bool,
    /// The core terminal session the window shows, when its buffer is a session's
    /// placeholder (`b:wolf_terminal_id`). A pane is a terminal pane exactly when this is
    /// `Some`; the front-end paints it from [`crate::WolfCore::terminal_frame`].
    pub terminal: Option<crate::terminal::TerminalId>,
}

/// The tab's Tier-1 open-file mirror: its file-backed buffers, plus the current
/// window's buffer path.
///
/// Maintained out-of-band via the `wolf_open_files` notification (the
/// `WolfOpenFiles` autocmds in `runtime/nvim/init.lua`), replacing
/// [`Snapshot::open_files`]. Read by [`crate::api::WolfCore::restart_nvim`] BEFORE a
/// restart, so core reopens the files a crashed nvim had open. Paths
/// are canonicalized (raw fallback).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TabFiles {
    /// The current window's buffer's path, or `None` for an unnamed buffer.
    pub active: Option<PathBuf>,
    /// The file-backed (non-empty, non-preview) `buflisted` buffer paths.
    pub files: Vec<PathBuf>,
}

/// One styled run of command-line text, from a `cmdline_show` content tuple.
///
/// Neovim reports the command-line content as a list of `[attr, text]` tuples;
/// each becomes a `CmdlineChunk`. `attr_id` is the highlight id to resolve
/// against the [`HighlightTable`] (the front-ends flatten to plain text over the
/// FFI — see [`Cmdline::text`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CmdlineChunk {
    /// The chunk's text.
    pub text: String,
    /// The highlight id for this chunk (0 = default).
    pub attr_id: u64,
}

/// The native command line, folded from `cmdline_show` / `cmdline_pos` /
/// `cmdline_hide` (the `ext_cmdline` protocol).
///
/// `active` is `true` between a `cmdline_show` and its `cmdline_hide`. The
/// front-ends paint `firstc` + [`text`](Self::text) with the caret at `pos`
/// (a BYTE offset into the concatenated content).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Cmdline {
    /// Whether a command line is currently showing.
    pub active: bool,
    /// The first character of the command line (`:` / `/` / `?`), or empty.
    pub firstc: String,
    /// The prompt string for an input prompt (`input()`), or empty.
    pub prompt: String,
    /// The styled content of the command line.
    pub content: Vec<CmdlineChunk>,
    /// The cursor position, as a BYTE offset into [`text`](Self::text).
    pub pos: usize,
    /// The indent (from a continued `:function` block); usually 0.
    pub indent: usize,
    /// The command-line recursion level (1 for a top-level command line).
    pub level: u32,
}

impl Cmdline {
    /// Returns the concatenated text of every content chunk (the command-line
    /// text without the `firstc` prefix).
    #[must_use]
    pub fn text(&self) -> String {
        self.content.iter().map(|c| c.text.as_str()).collect()
    }
}

/// One completion-popup item, from a `popupmenu_show` item tuple
/// `[word, kind, menu, info]`.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PumItem {
    /// The completion word (the primary label shown + inserted).
    pub word: String,
    /// The single-letter kind hint (`f`, `v`, ...), or empty.
    pub kind: String,
    /// Extra menu text, or empty.
    pub menu: String,
    /// Documentation/preview text, or empty.
    pub info: String,
}

/// The completion popup, folded from `popupmenu_show` / `popupmenu_select` /
/// `popupmenu_hide` (the `ext_popupmenu` protocol).
///
/// When `grid == -1` the popup is anchored to the command line and `col` is a
/// BYTE offset into the cmdline text; otherwise `grid`/`row`/`col` locate it on
/// an editor window grid.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Pum {
    /// Whether the popup is currently showing.
    pub visible: bool,
    /// The completion items.
    pub items: Vec<PumItem>,
    /// The selected item index, or `-1` for none.
    pub selected: i64,
    /// The anchor row.
    pub row: i64,
    /// The anchor column (a BYTE offset into the cmdline text when
    /// `grid == -1`).
    pub col: i64,
    /// The anchor grid (`-1` = anchored to the command line).
    pub grid: i64,
}

/// One styled run of message text, from a `msg_show` / `msg_history_show`
/// content tuple `[attr_id, text, hl_id]`.
///
/// Unlike [`CmdlineChunk`], the toast keeps its styling across the FFI (message
/// color is load-bearing — error red, warnings, list highlights); `attr_id` is
/// resolved against the [`HighlightTable`] at pack time in Rust (like a cell).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ToastChunk {
    /// The chunk's text.
    pub text: String,
    /// The highlight id for this chunk (0 = default).
    pub attr_id: u64,
}

/// One message in the toast, folded from a single `msg_show` (or one
/// `msg_history_show` entry).
///
/// A message spans one or more visual `lines` (content split on `"\n"`); each
/// line is a run of [`ToastChunk`]s.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Message {
    /// The message kind (`emsg`, `echomsg`, `list_cmd`, ...), or empty.
    pub kind: String,
    /// The message id (0 when none / a non-integer id).
    pub id: i64,
    /// The message's lines; each is a run of styled chunks.
    pub lines: Vec<Vec<ToastChunk>>,
}

/// The message toast, folded from `msg_show` / `msg_clear` /
/// `msg_history_show` (the `ext_messages` protocol).
///
/// Multiple `messages` accumulate in order (e.g. `:messages` history); the
/// front-ends render them bottom-left, dismissing on the next input.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Toast {
    /// Whether the toast is currently showing.
    pub visible: bool,
    /// The messages, in arrival/history order.
    pub messages: Vec<Message>,
}

impl Toast {
    /// Returns every message's lines flattened in order (an owned copy).
    #[must_use]
    pub fn lines(&self) -> Vec<Vec<ToastChunk>> {
        self.messages
            .iter()
            .flat_map(|m| m.lines.iter().cloned())
            .collect()
    }

    /// Returns the last message's kind, or `""` when there are no messages.
    #[must_use]
    pub fn kind(&self) -> String {
        self.messages
            .last()
            .map_or_else(String::new, |m| m.kind.clone())
    }

    /// Returns `true` when the toast is a real prompt that must NOT be dismissed
    /// by a passing input (the last message's kind is `"confirm"`).
    #[must_use]
    pub fn is_prompt(&self) -> bool {
        self.messages.last().is_some_and(|m| m.kind == "confirm")
    }

    /// Whether a dismissing input would remove anything: the toast shows or holds a message,
    /// and it is not a prompt.
    pub(crate) fn is_dismissable(&self) -> bool {
        !self.is_prompt() && (self.visible || !self.messages.is_empty())
    }
}

/// A confirm() prompt's toast messages stashed across the one-flush window
/// between the dialog's `cmdline_hide` and a possible re-prompt `cmdline_show`.
///
/// A `confirm()` dialog resolving (a valid answer or `<Esc>`) and re-prompting
/// (an invalid key) produce BYTE-IDENTICAL `cmdline_hide` batches that differ
/// only temporally: on an invalid key Neovim re-emits a matching `cmdline_show`
/// in a LATER flush. To distinguish the two, `crate::redraw::fold`'s `cmdline_hide`
/// moves the confirm toast's messages here (hiding the toast so a genuine
/// resolve shows cleared immediately), and `crate::redraw::fold`'s `cmdline_show`
/// restores them IFF the re-prompt's prompt string matches the stashed one;
/// otherwise the stash is dropped.
///
/// This is purely internal render-fold bookkeeping: it is NEVER rendered and
/// NEVER crossed over the FFI (the FFI projects only named [`Snapshot`] fields).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PendingConfirm {
    /// The confirm toast's messages, moved out of [`Toast::messages`] on hide.
    pub(crate) messages: Vec<Message>,
    /// The options-line `cmdline` prompt captured at hide time, matched against
    /// a re-prompt's prompt to decide whether to restore.
    pub(crate) prompt: String,
}

/// Render state as of the last redraw `flush`, plus the out-of-band facets.
///
/// The redraw handler folds each notification into its own state, which only it reads, and at
/// `flush` swaps that state's redraw-borne fields in here under one write lock, so a read never
/// sees a screen update partly applied.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Snapshot {
    /// All live cell grids, keyed by grid id, each an immutable [`GridFrame`]. Always contains
    /// [`OUTER_GRID_ID`] (the global/outer grid); editor window content lives on grids `>= 2`.
    #[serde(with = "crate::session::wire::arc_values")]
    pub grids: HashMap<u64, Arc<GridFrame>>,
    /// Per-window layout + viewport info, keyed by the window's grid id.
    pub windows: HashMap<u64, WinInfo>,
    /// The highlight table (resolves `hl_id`s).
    pub highlights: HighlightTable,
    /// The cursor position and mode (including the grid it lives on).
    pub cursor: Cursor,
    /// Cached mode descriptors from `mode_info_set`.
    pub mode_infos: Vec<ModeInfo>,
    /// The currently active Neovim window handle, or `None` if not yet known.
    /// Updated out-of-band from the redraw stream via the `wolf_active_win`
    /// notification, emitted by the `WolfLayout` `WinEnter` autocmd in
    /// `runtime/nvim/init.lua` (see [`crate::redraw`]); the front-end uses it to
    /// mark the active pane.
    pub active_win: Option<i64>,
    /// Absolute, canonicalized path of the buffer currently being edited in
    /// nvim, or `None` for an unnamed buffer. Updated out-of-band from the
    /// redraw stream via the `wolf_current_file` notification (see
    /// [`crate::redraw`]); defaults to `None`.
    pub current_file: Option<PathBuf>,
    /// Per-window buffer paths, keyed by the Neovim WINDOW handle (`WinInfo.win`,
    /// an `i64`), each an absolute canonicalized buffer path. Unnamed windows are
    /// ABSENT from the map. Updated out-of-band from the redraw stream via the
    /// `wolf_windows` notification (see [`crate::redraw`]): the whole map is
    /// WHOLESALE-REPLACED on each emit, so stale/closed windows vanish. Because it
    /// is not a redraw frame, updating it does NOT bump `seq`; the front-end joins
    /// a grid → window → buffer path via [`crate::api::WolfCore::pane_status`].
    /// Defaults to empty.
    pub buffers: HashMap<i64, PathBuf>,
    /// The PARALLEL per-window buffer map, keyed by the Neovim WINDOW handle
    /// (`WinInfo.win`, an `i64`), each a [`WinBuffer`] carrying the bufnr, the
    /// canonicalized path (`None` for an UNNAMED buffer — unlike
    /// [`buffers`](Self::buffers), which OMITS unnamed windows), the drawer flag and
    /// the terminal session. Preview scratch panes are EXCLUDED (they are in
    /// [`previews`](Self::previews) instead). Updated out-of-band from the redraw
    /// stream via the same `wolf_windows` notification that fills
    /// [`buffers`](Self::buffers) (see [`crate::redraw`]): the whole map is
    /// WHOLESALE-REPLACED on each emit, so stale/closed windows vanish. Because it
    /// is not a redraw frame, updating it does NOT bump `seq`. Read by the
    /// navigation-history fold (see [`crate::nav_history::derive_target`]).
    /// Defaults to empty.
    pub win_buffers: HashMap<i64, WinBuffer>,
    /// The theme colors from the optional `WolfCursor` / `WolfTitlebar`
    /// highlight groups, from `NormalFloat`, from the preview's groups and from
    /// `&background`. Updated out-of-band from the redraw
    /// stream via the `wolf_theme` notification (`ColorScheme` and `OptionSet`
    /// autocmds plus an emit-once installed by `runtime/nvim/init.lua`; see
    /// [`crate::redraw`]); all-`None` by default and whenever a group is
    /// absent or cleared.
    pub theme: ThemeColors,
    /// The filetype (`vim.bo.filetype`) of the buffer currently being edited in
    /// nvim, or the empty string when unknown. Updated out-of-band from the redraw
    /// stream via the `wolf_current_file` notification (a 2nd argument added to the
    /// existing current-file autocmd, which now also fires on `FileType`; see
    /// [`crate::redraw`]). Because it is not a redraw frame, updating it does NOT
    /// bump `seq`. Drives [`Snapshot::is_markdown_active`], the Preview command's
    /// enable gate. Defaults to empty.
    pub current_filetype: String,
    /// Whether the buffer currently being edited in nvim is a PREVIEW buffer (it
    /// carries `b:wolf_preview_source`). Updated out-of-band from the redraw stream
    /// via the `wolf_current_file` notification (a 3rd boolean argument added to the
    /// existing current-file autocmd emit; see [`crate::redraw`]). Because it is not
    /// a redraw frame, updating it does NOT bump `seq`. Drives
    /// [`Snapshot::is_preview_active`], the Edit command's enable gate. Defaults to
    /// `false`.
    pub current_is_preview: bool,
    /// Whether the buffer currently being edited in nvim is in FULL-WIDTH mode (it
    /// carries a truthy `b:wolf_full_width`). Updated out-of-band from the redraw
    /// stream via the `wolf_current_file` notification (a 4th boolean argument of
    /// the current-file autocmd emit; see [`crate::redraw`]). For a
    /// preview scratch the reported flag is the SOURCE buffer's. Because it is
    /// not a redraw frame, updating it does NOT bump `seq`. Drives
    /// [`Snapshot::is_full_width_active`], the View-menu "Use full width for content"
    /// checkmark. Defaults to `false`.
    pub current_is_full_width: bool,
    /// Per-window full-width flags, keyed by the Neovim WINDOW handle
    /// (`WinInfo.win`, an `i64`). Updated out-of-band from the redraw stream via the
    /// `wolf_windows` notification (see [`crate::redraw`]): the whole map is
    /// WHOLESALE-REPLACED on each emit, so stale/closed windows vanish. A window
    /// ABSENT from the map defaults to `false`, the capped default. Because it is
    /// not a redraw frame, updating it does NOT bump `seq`; the front-end threads a
    /// pane's flag (via [`Snapshot::full_width_for_win`]) into its geometry, where
    /// `false` caps the grid at `PaneContainerView.maxGridCols` on macOS and
    /// `editor_inset::MAX_GRID_COLS` on GTK. Defaults to empty.
    pub full_width: HashMap<i64, bool>,
    /// Per-preview-window source info, keyed by the preview WINDOW handle (an
    /// `i64`). Updated out-of-band from the redraw stream via the `wolf_windows`
    /// notification (see [`crate::redraw`]): the whole map is WHOLESALE-REPLACED on
    /// each emit, so closed preview windows vanish. Because it is not a redraw
    /// frame, updating it does NOT bump `seq`. Defaults to empty.
    pub previews: HashMap<i64, PreviewInfo>,
    /// Per-edit-in-place-window page info, keyed by the WINDOW handle (an `i64`), for each
    /// window of an edit pane that edits in place while it shows a named Markdown buffer. Such a
    /// window stays in [`Snapshot::win_buffers`] and [`Snapshot::buffers`] and never enters
    /// [`Snapshot::previews`]. Updated out-of-band from the redraw stream via the `wolf_windows`
    /// notification (see [`crate::redraw`]): the whole map is WHOLESALE-REPLACED on each emit,
    /// so a closed window or one that no longer qualifies vanishes, and an entry's cursor moves
    /// on a `wolf_markdown_cursor` read from its window. Because it is not a redraw frame,
    /// updating it does NOT bump `seq`. Defaults to empty.
    ///
    /// It is not the list of windows core gives `wolf_set_in_place`, `PaneModel::in_place_wins`:
    /// the window of each bound pane whose mode is [`EditMode::InPlace`](crate::EditMode::InPlace),
    /// whatever buffer it shows, so a window in place on a file that is not Markdown is in that
    /// list and not here.
    pub in_place: HashMap<i64, InPlaceInfo>,
    /// Per-edit-in-place-window frame, keyed by the WINDOW handle: what the `wolf_refit`
    /// notification last reported of the window's active range. Folded from that notification
    /// but published with the redraw state, at the `flush` that carries the rows it describes.
    /// The fold takes a frame only for a window whose [`in_place`](Self::in_place) entry shows the
    /// buffer it names, so a window has none until its first refit, and loses it when its entry
    /// goes or shows another buffer. A flush publishes a frame only beside the body it names, and
    /// a window whose refit has no body at its tick keeps the frame it had. Defaults to empty.
    pub in_place_frames: HashMap<i64, InPlaceFrame>,
    /// Per buffer an [`in_place`](Self::in_place) entry shows, the bodies the buffer's frames
    /// name and the body whose unit table Neovim took, keyed by the SOURCE buffer number. A
    /// flush, a body publish, a table Neovim took and a `wolf_windows` report each write it, so
    /// that every frame's body stays readable through [`in_place_body`](Self::in_place_body). A
    /// buffer no `in_place` entry shows has no entry. Defaults to empty.
    pub in_place_bodies: HashMap<i64, InPlaceBodies>,
    /// Per-source-buffer `changedtick`, keyed by the SOURCE Markdown buffer number
    /// (an `i64`). Updated out-of-band from the redraw stream via the
    /// `wolf_markdown_dirty` notification (see [`crate::redraw`]): each emit upserts
    /// one `[bufnr, tick]` entry. Core's preview renderer compares a preview's source
    /// tick with its [`PreviewBody::tick`] to decide when to render it again. `init.lua` sends the
    /// notification only for a buffer a preview or an edit-in-place window shows, so any other
    /// buffer keeps a stale entry or none. Because it is not a redraw frame, updating it does
    /// NOT bump `seq`. Defaults to empty.
    pub markdown_ticks: HashMap<i64, u64>,
    /// Per-source-buffer editing CURSOR position, keyed by the SOURCE Markdown
    /// buffer number (an `i64`) — the SAME key space as [`Snapshot::markdown_ticks`]
    /// and [`PreviewInfo::source_bufnr`]. Updated out-of-band from the redraw stream
    /// via the `wolf_markdown_cursor` notification (see [`crate::redraw`]): each
    /// emit UPSERTS the cursor of one `[bufnr, line, char_col, win]` notification. A front-end
    /// reads a preview's cursor through [`Snapshot::followed_cursor`], never this map, to scroll
    /// the matching `wl-{line}-{col}` marker into view, and an edit-in-place window's through
    /// [`InPlaceInfo::cursor`]. `init.lua` sends the notification only for a buffer a preview
    /// or an edit-in-place window shows, so any other buffer keeps a stale entry or none.
    /// Because it is not a redraw frame, updating it does NOT bump `seq`. Defaults to
    /// empty.
    pub markdown_cursors: HashMap<i64, MarkdownCursor>,
    /// Per-buffer search matches, keyed by buffer number, for each SOURCE buffer an
    /// [`in_place`](Self::in_place) entry shows and each preview scratch a
    /// [`previews`](Self::previews) entry's [`PreviewInfo::scratch_bufnr`] names. Updated
    /// out-of-band from the redraw stream via the `wolf_search_matches` notification (see
    /// [`crate::redraw`]): each emit upserts one buffer's entry, and the entry goes with the last
    /// such entry that shows the buffer. Because it is not a redraw frame, updating it does NOT
    /// bump `seq`. Defaults to empty.
    pub search_matches: HashMap<i64, SearchMatches>,
    /// Per-preview-window pager, keyed by the preview WINDOW handle: the cursor and running
    /// counts `init.lua` last reported of the window. Updated out-of-band from the redraw stream
    /// via the `wolf_pager` notification (see [`crate::redraw`]): each emit upserts one window's
    /// entry, and a `wolf_windows` report drops the entry of each window that shows no preview.
    /// Because it is not a redraw frame, updating it does NOT bump `seq`. Defaults to empty.
    pub pagers: HashMap<i64, Pager>,
    /// Per-source-buffer rendered preview body, keyed by the SOURCE Markdown buffer number
    /// (the key space of [`Snapshot::markdown_ticks`]). Written by core's preview renderer, not
    /// by a notification: each publish advances `generation` and fires the wake. Each publish, and
    /// the publish of a `wolf_windows` report, drops the bodies of buffers that neither a preview
    /// nor an edit-in-place window shows. Not a redraw frame, so it does NOT bump `seq`.
    /// Defaults to empty.
    pub preview_bodies: HashMap<i64, PreviewBody>,
    /// Per-source-buffer record of core's last write of the source's preview scratch, keyed by
    /// the SOURCE Markdown buffer number (the key space of [`Snapshot::preview_bodies`]), which
    /// tells which body's text map a scratch's list maps through
    /// (specs/preview-navigation.md#the-matches). Written by core's preview renderer, not by a
    /// notification: a write that took sets the entry, and one refused or failed drops it. It is
    /// dropped with the source's body. Not a redraw frame, so it does NOT bump `seq`. Defaults to
    /// empty.
    pub scratch_writes: HashMap<i64, ScratchWritten>,
    /// The tab's working directory, absolute and canonicalized (`getcwd(-1, 0)`: the
    /// tab-local directory, else the global one), or `None` until nvim reports it.
    /// Updated out-of-band from the redraw stream via the `wolf_tab_cwd`
    /// notification (see [`crate::redraw`]). Because it is not a redraw frame,
    /// updating it does NOT bump `seq`. A terminal started with no directory of its
    /// own starts here.
    pub tab_cwd: Option<PathBuf>,
    /// The tab's Tier-1 open-file mirror, per [`TabFiles`], or `None` until nvim
    /// reports it. Updated out-of-band from the redraw stream via the
    /// `wolf_open_files` notification (see [`crate::redraw`]), which replaces it.
    /// Because it is not a redraw frame, updating it does NOT bump `seq`.
    /// [`crate::api::WolfCore::restart_nvim`] reads it before a restart and reopens the
    /// files.
    pub open_files: Option<TabFiles>,
    /// Each window's document in screen rows, keyed by the Neovim WINDOW handle, which
    /// `specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-asks-it-to-scroll`
    /// measures a scrollbar in. Updated out-of-band from the redraw stream via the
    /// `wolf_scroll_rows` notification (see [`crate::redraw`]), which replaces it whole, so a
    /// closed window vanishes. Because it is not a redraw frame, updating it does NOT bump
    /// `seq`. Defaults to empty.
    pub scroll_rows: HashMap<i64, ScrollRows>,
    /// The native command line (`ext_cmdline`), folded from `cmdline_show` /
    /// `cmdline_pos` / `cmdline_hide` (see [`crate::redraw`]). Inactive by
    /// default; the front-ends paint it at the bottom of the editor area.
    pub cmdline: Cmdline,
    /// The completion popup (`ext_popupmenu`), folded from `popupmenu_show` /
    /// `popupmenu_select` / `popupmenu_hide`. Hidden by default.
    pub pum: Pum,
    /// The message toast (`ext_messages`), folded from `msg_show` /
    /// `msg_clear` / `msg_history_show`. Empty by default; cleared on the next
    /// dismissing input unless it is a prompt (see
    /// [`InputEvent::is_toast_dismissing`](crate::input::InputEvent::is_toast_dismissing)).
    pub toast: Toast,
    /// A confirm() prompt's toast messages stashed across the one-flush window
    /// between the dialog's `cmdline_hide` and a possible re-prompt
    /// `cmdline_show` (see [`PendingConfirm`]). Internal render-fold bookkeeping:
    /// it lives in the redraw handler's fold and is never published, so the
    /// shared snapshot's is always `None`.
    pub pending_confirm: Option<PendingConfirm>,
    /// Monotonic frame sequence number, bumped on each `flush`.
    pub seq: u64,
    /// The change counter, advanced as each [`SnapshotWriteGuard`] drops, so every change to
    /// the snapshot advances it: a flush and each out-of-band facet alike. Only a flush
    /// advances [`seq`](Self::seq).
    pub generation: u64,
}

/// Returns a shared, empty `0x0` grid used as the [`Snapshot::active_grid`]
/// fallback when no grid is present (so callers never deref a missing grid).
fn empty_grid() -> &'static Grid {
    static EMPTY: OnceLock<Grid> = OnceLock::new();
    EMPTY.get_or_init(|| Grid::new(0, 0))
}

impl Snapshot {
    /// Creates an empty snapshot sized to `cols * rows`.
    ///
    /// Inserts the outer grid ([`OUTER_GRID_ID`]) at `cols * rows` and points the
    /// cursor at it. The `windows` map starts empty and `active_win` is `None`.
    #[must_use]
    pub fn new(cols: usize, rows: usize) -> Self {
        let mut grids = HashMap::new();
        grids.insert(
            OUTER_GRID_ID,
            Arc::new(GridFrame::new(Grid::new(cols, rows), 0)),
        );
        Self {
            grids,
            cursor: Cursor {
                grid: OUTER_GRID_ID,
                ..Cursor::default()
            },
            ..Self::default()
        }
    }

    /// Returns the id of the active grid (the cursor's window grid).
    ///
    /// Resolution order: the cursor's grid if it exists; else the highest
    /// non-outer grid id present; else the outer grid if present; else `0`.
    #[must_use]
    pub fn active_grid_id(&self) -> u64 {
        if self.grids.contains_key(&self.cursor.grid) {
            return self.cursor.grid;
        }
        if let Some(&id) = self.grids.keys().filter(|&&id| id != OUTER_GRID_ID).max() {
            return id;
        }
        if self.grids.contains_key(&OUTER_GRID_ID) {
            return OUTER_GRID_ID;
        }
        0
    }

    /// Returns `true` when the current cursor mode is Neovim visual mode.
    ///
    /// Resolves `mode_infos[cursor.mode_idx]` and matches `name == "visual"`.
    /// While `'selection'` is `inclusive`, as Wolf's runtime leaves it, Neovim
    /// reports that one cursor-mode-info for all of `v` / `V` / `<C-v>`
    /// (charwise/linewise/blockwise) and for Select mode. While it is
    /// `exclusive`, each of them reports `"visual_select"`, which this does not
    /// match.
    #[must_use]
    pub fn is_visual_mode(&self) -> bool {
        self.mode_infos
            .get(self.cursor.mode_idx)
            .is_some_and(|mode| mode.name == "visual")
    }

    /// Returns `true` when the buffer currently being edited is a Markdown file.
    ///
    /// Resolves `current_filetype == "markdown"` (mirrors [`is_visual_mode`]'s
    /// "resolve one field, match a string" shape). This is the enable gate for the
    /// Preview command (front-end `validateMenuItem` / the palette row).
    ///
    /// [`is_visual_mode`]: Snapshot::is_visual_mode
    #[must_use]
    pub fn is_markdown_active(&self) -> bool {
        self.current_filetype == "markdown"
    }

    /// Returns `true` when the buffer currently being edited is a PREVIEW buffer.
    ///
    /// Resolves `current_is_preview` (mirrors [`is_markdown_active`]'s "resolve one
    /// field" shape). This is the enable gate for the Edit command (front-end
    /// `validateMenuItem`).
    ///
    /// [`is_markdown_active`]: Snapshot::is_markdown_active
    #[must_use]
    pub fn is_preview_active(&self) -> bool {
        self.current_is_preview
    }

    /// Returns `true` when the buffer currently being edited is in FULL-WIDTH mode.
    ///
    /// Resolves `current_is_full_width` (mirrors [`is_preview_active`]'s "resolve one
    /// field" shape). This drives the View-menu "Use full width for content"
    /// checkmark (front-end `validateMenuItem`).
    ///
    /// [`is_preview_active`]: Snapshot::is_preview_active
    #[must_use]
    pub fn is_full_width_active(&self) -> bool {
        self.current_is_full_width
    }

    /// Returns whether the window with handle `win` is in FULL-WIDTH mode.
    ///
    /// Looks up `win` in [`Snapshot::full_width`], defaulting to `false`, the capped
    /// default, for a window ABSENT from the wholesale-replaced map. The front-end
    /// threads this into a pane's geometry, where `false` caps the grid at
    /// `PaneContainerView.maxGridCols` on macOS and `editor_inset::MAX_GRID_COLS` on GTK.
    /// Mirrors the `buffers`-map lookup shape.
    #[must_use]
    pub fn full_width_for_win(&self, win: i64) -> bool {
        self.full_width.get(&win).copied().unwrap_or(false)
    }

    /// The source buffers a page shows, each once, in ascending order: every
    /// [`previews`](Self::previews) source and every [`in_place`](Self::in_place) buffer.
    pub(crate) fn page_sources(&self) -> Vec<i64> {
        let mut sources: Vec<i64> = self
            .previews
            .values()
            .map(|p| p.source_bufnr)
            .chain(self.in_place.values().map(|p| p.source_bufnr))
            .collect();
        sources.sort_unstable();
        sources.dedup();
        sources
    }

    /// Drops each [`in_place_frames`](Self::in_place_frames) entry whose window's
    /// [`in_place`](Self::in_place) entry is gone or shows another buffer, the held bodies of
    /// each buffer no `in_place` entry shows, and the search matches of each buffer that neither
    /// an `in_place` entry nor a [`previews`](Self::previews) entry's scratch shows.
    pub(crate) fn drop_stale_frames(&mut self) {
        let in_place = &self.in_place;
        self.in_place_frames.retain(|win, frame| {
            in_place
                .get(win)
                .is_some_and(|entry| entry.source_bufnr == frame.source_bufnr)
        });
        let kept: Vec<i64> = self.matched_buffers().collect();
        self.search_matches.retain(|bufnr, _| kept.contains(bufnr));
        self.hold_in_place_bodies();
    }

    /// Each buffer whose search matches the snapshot keeps: the buffer of each
    /// [`in_place`](Self::in_place) entry and the scratch of each [`previews`](Self::previews)
    /// entry, possibly twice.
    pub(crate) fn matched_buffers(&self) -> impl Iterator<Item = i64> + '_ {
        self.in_place
            .values()
            .map(|entry| entry.source_bufnr)
            .chain(self.previews.values().map(|preview| preview.scratch_bufnr))
    }

    /// Returns source buffer `source_bufnr`'s body of `version`: one
    /// [`in_place_bodies`](Self::in_place_bodies) holds, or the newest in
    /// [`preview_bodies`](Self::preview_bodies). It answers for every version an
    /// [`InPlaceFrame::body_version`] of the snapshot names.
    #[must_use]
    pub fn in_place_body(&self, source_bufnr: i64, version: u64) -> Option<&PreviewBody> {
        self.in_place_bodies
            .get(&source_bufnr)
            .and_then(|held| held.bodies.iter().find(|body| body.version == version))
            .or_else(|| {
                self.preview_bodies
                    .get(&source_bufnr)
                    .filter(|body| body.version == version)
            })
    }

    /// Returns window `win`'s [`in_place_frames`](Self::in_place_frames) entry and the body it
    /// names, read together, or `None` while the window has no frame.
    #[must_use]
    pub fn in_place_frame(&self, win: i64) -> Option<(&InPlaceFrame, &PreviewBody)> {
        let frame = self.in_place_frames.get(&win)?;
        let body = self.in_place_body(frame.source_bufnr, frame.body_version)?;
        Some((frame, body))
    }

    /// The highest-version body of `source_bufnr` at `tick` among its newest and the bodies held
    /// for it.
    fn body_at(&self, source_bufnr: i64, tick: u64) -> Option<&PreviewBody> {
        let held = self
            .in_place_bodies
            .get(&source_bufnr)
            .map(|held| held.bodies.as_slice())
            .unwrap_or_default();
        held.iter()
            .chain(self.preview_bodies.get(&source_bufnr))
            .filter(|body| body.tick == tick)
            .max_by_key(|body| body.version)
    }

    /// Rebuilds [`in_place_bodies`](Self::in_place_bodies): for each buffer an
    /// [`in_place`](Self::in_place) entry shows, the `marks` body and each body its frames name,
    /// taken from the bodies held before or the newest. A `marks` whose body is gone becomes `0`,
    /// and a buffer left with no body has no entry.
    fn hold_in_place_bodies(&mut self) {
        let mut shown: Vec<i64> = self.in_place.values().map(|e| e.source_bufnr).collect();
        shown.sort_unstable();
        shown.dedup();
        let mut held = HashMap::new();
        for bufnr in shown {
            let old = self.in_place_bodies.get(&bufnr);
            let find = |version: u64| {
                old.and_then(|old| old.bodies.iter().find(|body| body.version == version))
                    .or_else(|| {
                        self.preview_bodies
                            .get(&bufnr)
                            .filter(|body| body.version == version)
                    })
            };
            let mut versions: Vec<u64> = self
                .in_place_frames
                .values()
                .filter(|frame| frame.source_bufnr == bufnr)
                .map(|frame| frame.body_version)
                .collect();
            let mut marks = old.map_or(0, |old| old.marks);
            if find(marks).is_some() {
                versions.push(marks);
            } else {
                marks = 0;
            }
            versions.sort_unstable();
            versions.dedup();
            let bodies: Vec<PreviewBody> = versions
                .into_iter()
                .filter_map(|version| find(version).cloned())
                .collect();
            if !bodies.is_empty() {
                held.insert(bufnr, InPlaceBodies { marks, bodies });
            }
        }
        self.in_place_bodies = held;
    }

    /// Publishes the redraw fold's `frames`, each naming the newest body of its buffer at its
    /// tick. A frame with no body at its tick is not published: its window keeps the frame
    /// published before when that one shows the same buffer, and otherwise has none.
    pub(crate) fn publish_frames(&mut self, frames: HashMap<i64, InPlaceFrame>) {
        let mut published = HashMap::with_capacity(frames.len());
        for (win, mut frame) in frames {
            if let Some(body) = self.body_at(frame.source_bufnr, frame.tick) {
                frame.body_version = body.version;
                published.insert(win, frame);
            } else if let Some(before) = self
                .in_place_frames
                .get(&win)
                .filter(|before| before.source_bufnr == frame.source_bufnr)
            {
                published.insert(win, *before);
            }
        }
        self.in_place_frames = published;
        self.hold_in_place_bodies();
    }

    /// Publishes `body` as `source_bufnr`'s newest, keeping only the newest bodies of `kept`.
    /// Every frame of the buffer at the body's tick comes to name it, as does `marks` when its
    /// body is at that tick, since a body rendered again at one tick has the same unit table.
    pub(crate) fn push_body(&mut self, source_bufnr: i64, body: PreviewBody, kept: &[i64]) {
        let (version, tick) = (body.version, body.tick);
        self.preview_bodies.insert(source_bufnr, body);
        self.preview_bodies.retain(|bufnr, _| kept.contains(bufnr));
        self.scratch_writes.retain(|bufnr, _| kept.contains(bufnr));
        for frame in self.in_place_frames.values_mut() {
            if frame.source_bufnr == source_bufnr && frame.tick == tick {
                frame.body_version = version;
            }
        }
        let marks_tick = self.in_place_bodies.get(&source_bufnr).and_then(|held| {
            held.bodies
                .iter()
                .find(|body| body.version == held.marks)
                .map(|body| body.tick)
        });
        if marks_tick == Some(tick) {
            if let Some(held) = self.in_place_bodies.get_mut(&source_bufnr) {
                held.marks = version;
            }
        }
        self.hold_in_place_bodies();
    }

    /// Sets or, for `None`, drops `source_bufnr`'s [`scratch_writes`](Self::scratch_writes)
    /// entry, answering whether that changed it.
    pub(crate) fn set_scratch_written(
        &mut self,
        source_bufnr: i64,
        written: Option<ScratchWritten>,
    ) -> bool {
        let before = match written {
            Some(written) => self.scratch_writes.insert(source_bufnr, written),
            None => self.scratch_writes.remove(&source_bufnr),
        };
        before != written
    }

    /// Records that Neovim took the unit table of `source_bufnr`'s body `version`, when an
    /// [`in_place`](Self::in_place) entry shows the buffer and the body is still readable;
    /// otherwise changes nothing.
    pub(crate) fn take_unit_table(&mut self, source_bufnr: i64, version: u64) {
        if !self.takes_unit_table(source_bufnr, version) {
            return;
        }
        let held = self.in_place_bodies.entry(source_bufnr).or_default();
        held.marks = version;
        self.hold_in_place_bodies();
    }

    /// Whether [`take_unit_table`](Self::take_unit_table) of `source_bufnr`'s body `version`
    /// would change the snapshot.
    pub(crate) fn takes_unit_table(&self, source_bufnr: i64, version: u64) -> bool {
        self.in_place
            .values()
            .any(|entry| entry.source_bufnr == source_bufnr)
            && self.in_place_body(source_bufnr, version).is_some()
            && self
                .in_place_bodies
                .get(&source_bufnr)
                .is_none_or(|held| held.marks != version)
    }

    /// Returns the editor cursor a preview of source buffer `source_bufnr` follows: its
    /// [`markdown_cursors`](Self::markdown_cursors) entry while a window of
    /// [`win_buffers`](Self::win_buffers) shows the source, which makes that window an editor
    /// pane, since a preview window is in neither buffer map. Otherwise the default, whose `line`
    /// of `0` is the cursor-unknown sentinel, so a preview whose source no editor pane shows keeps
    /// its own scroll (`specs/preview.md#cursor-position`).
    #[must_use]
    pub fn followed_cursor(&self, source_bufnr: i64) -> MarkdownCursor {
        let shown = self.win_buffers.values().any(|w| w.bufnr == source_bufnr);
        if !shown {
            return MarkdownCursor::default();
        }
        self.markdown_cursors
            .get(&source_bufnr)
            .copied()
            .unwrap_or_default()
    }

    /// Returns the active grid (see [`Snapshot::active_grid_id`]), or a shared
    /// empty `0x0` grid if no grid is present.
    #[must_use]
    pub fn active_grid(&self) -> &Grid {
        self.grid(self.active_grid_id())
            .unwrap_or_else(|| empty_grid())
    }

    /// Returns the grid with id `id`, if present.
    #[must_use]
    pub fn grid(&self, id: u64) -> Option<&Grid> {
        self.grids.get(&id).map(|frame| &frame.grid)
    }

    /// Returns the frame of grid `id` to change, creating an empty `0x0` one if it is absent.
    /// A frame a reader may hold is copied first, so a published frame never changes.
    pub(crate) fn frame_mut(&mut self, id: u64) -> &mut GridFrame {
        Arc::make_mut(self.grids.entry(id).or_default())
    }

    /// Returns a mutable reference to the grid with id `id`, creating an empty
    /// `0x0` grid if it is absent.
    ///
    /// It copies a shared frame first and stamps no row, so it is for building a snapshot by
    /// hand; the redraw fold marks what it changes through the frame instead.
    pub fn grid_mut(&mut self, id: u64) -> &mut Grid {
        &mut self.frame_mut(id).grid
    }

    /// Returns the active grid's viewport (the active window's scroll state), or
    /// the default viewport if the active grid has no associated window.
    #[must_use]
    pub fn active_viewport(&self) -> Viewport {
        self.windows
            .get(&self.active_grid_id())
            .map_or_else(Viewport::default, |w| w.viewport)
    }

    /// Clears the message toast (empties its messages and hides it), and also
    /// drops any stashed confirm ([`Snapshot::pending_confirm`]) — a
    /// dismiss/clear supersedes a confirm that was mid-resolve.
    ///
    /// Called, through [`SharedSnapshot::clear_dismissable_toast`], on a dismissing input
    /// (Key/Mouse/Scroll) while a toast that is not a prompt shows, and from `msg_clear`. This
    /// is NOT a redraw frame, so callers do not bump `seq`.
    pub fn clear_toast(&mut self) {
        self.toast.messages.clear();
        self.toast.visible = false;
        self.pending_confirm = None;
    }

    /// Clears the toast with [`clear_toast`](Self::clear_toast) unless it is a prompt: what
    /// the next dismissing input does to it.
    pub(crate) fn clear_dismissable_toast(&mut self) {
        if !self.toast.is_prompt() {
            self.clear_toast();
        }
    }

    /// Hides a toast that is not a `confirm` prompt and empties its messages, returning whether
    /// it hid anything. Unlike [`clear_toast`](Self::clear_toast) it keeps
    /// [`pending_confirm`](Self::pending_confirm): its callers are a terminal pane's input, the
    /// drawer toggle and focus, none of which can answer a `confirm()`, so an invalid answer's
    /// re-prompt must still find its stash. It does not bump `seq`.
    pub(crate) fn dismiss_toast(&mut self) -> bool {
        if !self.toast.is_dismissable() {
            return false;
        }
        self.toast.messages.clear();
        self.toast.visible = false;
        true
    }

    /// The style the message toast draws highlight `attr_id` in: resolved over
    /// [`ThemeColors::normal_float`], so a colour the highlight leaves unset is
    /// `NormalFloat`'s, else `Normal`'s. `attr_id == 0` gives the toast's own background
    /// and foreground.
    #[must_use]
    pub fn toast_style(&self, attr_id: u64) -> ResolvedStyle {
        self.highlights
            .resolve_over(attr_id, self.theme.normal_float)
    }

    /// A preview page's colours, each resolved down its fallback chain to `Normal`'s, and its
    /// links' face, as `specs/markdown-stylesheet.md#colours` gives them: `None` until Neovim has
    /// reported `Normal`'s foreground and background and a `wolf_theme`. A `reverse` label swaps
    /// its colours over `Normal`'s, as the grid paints it.
    ///
    /// The search colours are the highlights the grid draws `Search` and `CurSearch` in,
    /// resolved as [`HighlightTable::resolve`] resolves a cell's: `Normal`'s fill what a group
    /// leaves unset, and a `reverse` group's two are swapped.
    #[must_use]
    pub fn preview_colours(&self) -> Option<PreviewColours> {
        let text = self.highlights.defaults.fg?;
        let background = self.highlights.defaults.bg?;
        let dark = self.theme.dark?;
        let groups = &self.theme.preview;
        let label = groups.link_label;
        let (link_fg, link_bg) = if label.reverse {
            (label.bg.or(Some(background)), label.fg.or(Some(text)))
        } else {
            (label.fg, label.bg)
        };
        let link = link_fg.unwrap_or(text);
        let code_block = groups.code_block.bg.or(groups.raw_block.bg);
        let block_background = code_block.unwrap_or(background);
        let ids = self.highlights.search_groups();
        let search = self.highlights.resolve(ids.search);
        let current = self.highlights.resolve(ids.cur_search);
        Some(PreviewColours {
            text,
            background,
            headings: groups.headings.map(|heading| heading.fg.unwrap_or(text)),
            link: LinkFace {
                text: link,
                background: link_bg,
                bold: label.bold,
                italic: label.italic,
                underline: label.underline.unwrap_or_default(),
                underline_colour: label.sp.unwrap_or(link),
                strikethrough: label.strikethrough,
            },
            code_text: groups.inline_code.fg.unwrap_or(text),
            code_background: groups.inline_code.bg.unwrap_or(block_background),
            block_background,
            quote: groups.quote.fg.unwrap_or(text),
            rule: groups.separator.fg.unwrap_or(text),
            header_background: groups.status_line.bg.unwrap_or(background),
            search_text: search.fg.unwrap_or(text),
            search_background: search.bg.unwrap_or(background),
            current_text: current.fg.unwrap_or(text),
            current_background: current.bg.unwrap_or(background),
            dark,
        })
    }

    /// Returns the grid id bound to window handle `win`, if any window maps to it.
    #[must_use]
    pub fn grid_for_win(&self, win: i64) -> Option<u64> {
        self.windows.values().find(|w| w.win == win).map(|w| w.grid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid width used to construct a fresh [`Snapshot`] under test. Any positive
    /// size works; `is_markdown_active` does not depend on grid dimensions.
    const TEST_COLS: usize = 80;
    /// A grid height used to construct a fresh [`Snapshot`] under test.
    const TEST_ROWS: usize = 24;

    /// `is_markdown_active()` is `true` IFF `current_filetype == "markdown"`
    /// (mirrors `is_visual_mode`'s "resolve one field, match a string" shape). A
    /// fresh snapshot has an empty filetype (not markdown); setting it to
    /// `"markdown"` flips it on; any other filetype flips it off again.
    #[test]
    fn is_markdown_active_true_only_for_markdown_filetype() {
        let mut snap = Snapshot::new(TEST_COLS, TEST_ROWS);
        assert!(
            !snap.is_markdown_active(),
            "a fresh snapshot has an empty filetype and is not markdown"
        );

        snap.current_filetype = "markdown".to_string();
        assert!(
            snap.is_markdown_active(),
            "current_filetype == \"markdown\" must report markdown active"
        );

        snap.current_filetype = "rust".to_string();
        assert!(
            !snap.is_markdown_active(),
            "a non-markdown filetype must report markdown inactive"
        );
    }

    /// `is_preview_active()` is `true` IFF `current_is_preview` is set (mirrors
    /// `is_markdown_active`'s "resolve one field" shape). A fresh snapshot has
    /// `current_is_preview == false` (not a preview); setting it flips it on.
    #[test]
    fn is_preview_active_true_only_when_current_is_preview_set() {
        let mut snap = Snapshot::new(TEST_COLS, TEST_ROWS);
        assert!(
            !snap.is_preview_active(),
            "a fresh snapshot has current_is_preview == false and is not a preview"
        );

        snap.current_is_preview = true;
        assert!(
            snap.is_preview_active(),
            "current_is_preview == true must report a preview active"
        );
    }

    /// `is_full_width_active()` is `true` IFF `current_is_full_width` is set
    /// (mirrors `is_preview_active`'s "resolve one field" shape). A fresh snapshot
    /// has `current_is_full_width == false`; setting it flips it on.
    #[test]
    fn is_full_width_active_true_only_when_current_is_full_width_set() {
        let mut snap = Snapshot::new(TEST_COLS, TEST_ROWS);
        assert!(
            !snap.is_full_width_active(),
            "a fresh snapshot has current_is_full_width == false and is not full width"
        );

        snap.current_is_full_width = true;
        assert!(
            snap.is_full_width_active(),
            "current_is_full_width == true must report full width active"
        );
    }

    /// A window handle used to key the `full_width` per-window map under test.
    const TEST_WIN: i64 = 1001;
    /// A DIFFERENT window handle, absent from the map, so it defaults to false.
    const OTHER_WIN: i64 = 2002;

    /// `full_width_for_win(win)` defaults to `false` for a fresh snapshot (empty
    /// map), reflects a `true` entry after one is inserted, and stays `false` for a
    /// window not present in the map (mirrors the wholesale-replaced `buffers` map).
    #[test]
    fn full_width_for_win_defaults_false_and_reflects_map() {
        let mut snap = Snapshot::new(TEST_COLS, TEST_ROWS);
        assert!(
            !snap.full_width_for_win(TEST_WIN),
            "a fresh snapshot has an empty full_width map, so any window is not full width"
        );

        snap.full_width.insert(TEST_WIN, true);
        assert!(
            snap.full_width_for_win(TEST_WIN),
            "an inserted full_width[win] == true must report that window full width"
        );
        assert!(
            !snap.full_width_for_win(OTHER_WIN),
            "a window absent from the full_width map must default to not full width"
        );
    }

    /// A window grid id seeded into a snapshot before a respawn reset.
    const SEED_GRID: u64 = 4;
    /// The `seq` seeded before a respawn reset, which the reset must keep.
    const SEED_SEQ: u64 = 42;
    /// The `generation` seeded before a respawn reset, which the reset must carry and advance.
    const SEED_GENERATION: u64 = 1000;
    /// A grid size other than the initial one, so a reset that keeps the live outer
    /// grid is told apart from one that starts it over.
    const LIVE_COLS: usize = 120;
    /// See [`LIVE_COLS`].
    const LIVE_ROWS: usize = 40;

    /// Fills `snap` with what a dead nvim leaves behind: a window and its grid, a
    /// resized outer grid, an open command line, a `seq`, a `generation`, `open_files`
    /// and `tab_cwd`.
    fn seed_dead_nvim_state(snap: &mut Snapshot) {
        *snap.grid_mut(SEED_GRID) = Grid::new(TEST_COLS, TEST_ROWS);
        snap.grid_mut(OUTER_GRID_ID).resize(LIVE_COLS, LIVE_ROWS);
        snap.windows.insert(
            SEED_GRID,
            WinInfo {
                grid: SEED_GRID,
                win: TEST_WIN,
                ..WinInfo::default()
            },
        );
        snap.active_win = Some(TEST_WIN);
        snap.cmdline.active = true;
        snap.seq = SEED_SEQ;
        snap.generation = SEED_GENERATION;
        snap.open_files = Some(TabFiles {
            active: Some(PathBuf::from("/p/a.md")),
            files: vec![PathBuf::from("/p/a.md")],
        });
        snap.tab_cwd = Some(PathBuf::from("/p"));
    }

    /// Asserts that `snap` is a fresh snapshot that kept `seq`, `generation`, `open_files` and
    /// `tab_cwd`.
    fn assert_reset(snap: &Snapshot, how: &str) {
        assert!(
            snap.windows.is_empty() && snap.active_win.is_none(),
            "{how}: the dead nvim's windows must be gone, since a fresh nvim reuses their \
             handles; got {:?} active {:?}",
            snap.windows.keys().collect::<Vec<_>>(),
            snap.active_win
        );
        assert!(
            !snap.cmdline.active,
            "{how}: the command line must be closed"
        );
        let grids: Vec<u64> = snap.grids.keys().copied().collect();
        assert_eq!(
            grids,
            vec![OUTER_GRID_ID],
            "{how}: only the outer grid may be left"
        );
        let outer = &snap.grids[&OUTER_GRID_ID];
        assert_eq!(
            (outer.cols, outer.rows),
            (TEST_COLS, TEST_ROWS),
            "{how}: the outer grid must start over at the initial size"
        );
        assert_eq!(
            snap.seq, SEED_SEQ,
            "{how}: seq is monotonic and must be carried"
        );
        assert!(
            snap.generation > SEED_GENERATION,
            "{how}: generation is monotonic and must be carried, never reset; got {}",
            snap.generation
        );
        assert!(
            snap.open_files.is_some(),
            "{how}: open_files must be carried for a capture after a failed respawn"
        );
        assert!(
            snap.tab_cwd.is_some(),
            "{how}: tab_cwd must be carried for a terminal started after a failed respawn"
        );
    }

    /// A respawn reset starts the snapshot over at its initial size, keeping only `seq`,
    /// `generation`, `open_files` and `tab_cwd`.
    #[test]
    fn reset_for_respawn_starts_over_and_keeps_seq_and_capture_fields() {
        let shared = SharedSnapshot::new(TEST_COLS, TEST_ROWS);
        seed_dead_nvim_state(&mut shared.write());

        shared.reset_for_respawn();

        assert_reset(&shared.read(), "reset with the lock free");
    }

    /// With a reader holding the lock, the reset returns at once and the next
    /// writer applies it, through `write()` and through `write_async()`.
    #[test]
    fn reset_for_respawn_under_a_reader_is_applied_by_the_next_write() {
        let shared = SharedSnapshot::new(TEST_COLS, TEST_ROWS);
        seed_dead_nvim_state(&mut shared.write());
        {
            let _reader = shared.read();
            shared.reset_for_respawn();
        }
        assert_reset(&shared.write(), "pending reset applied by write()");

        seed_dead_nvim_state(&mut shared.write());
        {
            let _reader = shared.read_arc();
            shared.reset_for_respawn();
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("current-thread runtime");
        rt.block_on(async {
            let guard = shared.write_async().await;
            assert_reset(&guard, "pending reset applied by write_async()");
        });
    }

    /// A message of `kind` holding one line of `text`.
    fn message(kind: &str, text: &str) -> Message {
        Message {
            kind: kind.to_string(),
            id: 0,
            lines: vec![vec![ToastChunk {
                text: text.to_string(),
                ..ToastChunk::default()
            }]],
        }
    }

    /// `dismiss_toast` keeps a stashed confirm, whether or not a toast shows, and leaves a
    /// showing `confirm` prompt alone.
    #[test]
    fn dismiss_toast_keeps_a_stashed_confirm() {
        let stash = PendingConfirm {
            messages: vec![message("confirm", "Keep it?")],
            prompt: "[y]es, (n)o: ".to_string(),
        };

        let mut snap = Snapshot::new(TEST_COLS, TEST_ROWS);
        snap.pending_confirm = Some(stash.clone());
        assert!(
            !snap.dismiss_toast(),
            "a hidden, empty toast has nothing to dismiss"
        );
        assert_eq!(
            snap.pending_confirm.as_ref(),
            Some(&stash),
            "dismissing a hidden toast must keep the stashed confirm"
        );

        snap.toast.visible = true;
        snap.toast.messages.push(message("echo", "written"));
        assert!(snap.dismiss_toast(), "a showing echo toast is dismissed");
        assert!(!snap.toast.visible && snap.toast.messages.is_empty());
        assert_eq!(
            snap.pending_confirm.as_ref(),
            Some(&stash),
            "dismissing a showing toast must keep the stashed confirm"
        );

        let mut prompt = Snapshot::new(TEST_COLS, TEST_ROWS);
        prompt.toast.visible = true;
        prompt.toast.messages.push(message("confirm", "Keep it?"));
        let before = prompt.toast.clone();
        assert!(!prompt.dismiss_toast(), "a confirm prompt is not dismissed");
        assert_eq!(prompt.toast, before, "a confirm prompt must stay as it was");
    }
}

/// How long [`SharedSnapshot::reset_for_respawn`] waits for the write lock before it
/// leaves the reset to the next writer.
const RESET_LOCK_WAIT: Duration = Duration::from_millis(50);

/// How long [`SharedSnapshot::write_async`] sleeps after finding the lock held before it tries
/// again. tokio's timer counts whole milliseconds, so a shorter interval would sleep as long.
const WRITE_RETRY_INTERVAL: Duration = Duration::from_millis(1);

/// No toast dismissal is waiting for the redraw fold.
const NO_TOAST_DISMISSAL: u8 = 0;
/// A [`Snapshot::dismiss_toast`] is waiting for the redraw fold.
const TOAST_HIDDEN: u8 = 1;
/// A [`Snapshot::clear_dismissable_toast`] is waiting for the redraw fold. It ranks above
/// [`TOAST_HIDDEN`], because a clear includes a hide.
const TOAST_CLEARED: u8 = 2;

/// A toast dismissal made in the published snapshot, which the redraw fold applies to its own
/// state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ToastDismissal {
    /// A [`Snapshot::dismiss_toast`].
    Hidden,
    /// A [`Snapshot::clear_dismissable_toast`], which includes a hide.
    Cleared,
}

/// A shared, lock-guarded [`Snapshot`].
///
/// Cloning shares the same underlying lock (it is an `Arc`), the same initial size
/// and the same pending flags.
#[derive(Clone)]
pub struct SharedSnapshot {
    inner: Arc<RwLock<Snapshot>>,
    /// The size the snapshot was created at, which a respawn reset starts over from.
    cols: usize,
    /// See [`cols`](Self::cols).
    rows: usize,
    /// Set by [`reset_for_respawn`](Self::reset_for_respawn) when a reader held the lock;
    /// the next [`write`](Self::write) or [`write_async`](Self::write_async) applies it.
    reset_pending: Arc<AtomicBool>,
    /// Set by [`reset_for_respawn`](Self::reset_for_respawn); the redraw handler takes it, by
    /// [`take_fold_reset`](Self::take_fold_reset), and resets its fold.
    fold_reset: Arc<AtomicBool>,
    /// The strongest toast dismissal made in the published snapshot since the redraw handler last
    /// took one for its fold, by [`take_toast_dismissal`](Self::take_toast_dismissal).
    toast_dismissal: Arc<AtomicU8>,
    /// Whether the published toast holds anything a dismissal would remove, as the last
    /// [`SnapshotWriteGuard`] to drop left it. Input reads it without the lock.
    dismissable_toast: Arc<AtomicBool>,
    /// The session server's tap, which every change to the snapshot made outside the redraw
    /// fold reaches under the write guard that makes it, once a server fills the cell.
    tap: Arc<OnceLock<Arc<Tap>>>,
}

/// A write guard over a [`SharedSnapshot`]. Dropping it advances [`Snapshot::generation`] and
/// records, under the lock, whether the toast it leaves holds anything a dismissal would
/// remove. Taking one is a change, so a writer that would change nothing takes none.
#[must_use = "if unused the write lock is released at once"]
pub struct SnapshotWriteGuard<'a> {
    guard: RwLockWriteGuard<'a, Snapshot>,
    dismissable_toast: &'a AtomicBool,
}

impl Deref for SnapshotWriteGuard<'_> {
    type Target = Snapshot;

    fn deref(&self) -> &Snapshot {
        &self.guard
    }
}

impl DerefMut for SnapshotWriteGuard<'_> {
    fn deref_mut(&mut self) -> &mut Snapshot {
        &mut self.guard
    }
}

impl Drop for SnapshotWriteGuard<'_> {
    fn drop(&mut self) {
        self.guard.generation = self.guard.generation.wrapping_add(1);
        self.dismissable_toast
            .store(self.guard.toast.is_dismissable(), Ordering::SeqCst);
    }
}

impl SharedSnapshot {
    /// Creates a shared snapshot sized to `cols * rows`.
    #[must_use]
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            inner: Arc::new(RwLock::new(Snapshot::new(cols, rows))),
            cols,
            rows,
            reset_pending: Arc::new(AtomicBool::new(false)),
            fold_reset: Arc::new(AtomicBool::new(false)),
            toast_dismissal: Arc::new(AtomicU8::new(NO_TOAST_DISMISSAL)),
            dismissable_toast: Arc::new(AtomicBool::new(false)),
            tap: Arc::default(),
        }
    }

    /// Fills the tap cell every clone shares with `tap`; a second call changes nothing.
    pub(crate) fn set_tap(&self, tap: Arc<Tap>) {
        let _ = self.tap.set(tap);
    }

    /// The tap, while a session client is attached to it.
    pub(crate) fn attached_tap(&self) -> Option<&Arc<Tap>> {
        self.tap.get().filter(|tap| tap.attached())
    }

    /// Hands the change `change` makes, made under a write guard the caller holds, to an attached
    /// tap.
    pub(crate) fn tap_published(&self, change: impl FnOnce() -> Published) {
        if let Some(tap) = self.attached_tap() {
            tap.published(change());
        }
    }

    /// Starts the snapshot over, as at [`new`](Self::new), for a respawned nvim.
    ///
    /// A fresh nvim numbers its windows from 1000 again, so anything the dead one left
    /// would be read as the fresh one's. `seq` and `generation` carry over, because they
    /// are monotonic and flush waiters and front-ends key on them, the reset's own guard
    /// advancing `generation`. So do `open_files` and `tab_cwd`, which describe the tab
    /// rather than the dead process: a later restart's reopen and a terminal started after a
    /// failed respawn still find them. The fresh nvim replaces both during its setup.
    ///
    /// Never blocks on the lock: a caller may hold a read guard across a restart on this
    /// very thread. When a reader keeps the lock past [`RESET_LOCK_WAIT`], the reset is
    /// left pending and the next writer applies it before anything else. The redraw
    /// handler's fold is reset before its next notification, which it takes by
    /// [`take_fold_reset`](Self::take_fold_reset).
    pub(crate) fn reset_for_respawn(&self) {
        self.fold_reset.store(true, Ordering::SeqCst);
        if let Some(guard) = self.inner.try_write_for(RESET_LOCK_WAIT) {
            let mut guard = self.guard(guard);
            self.reset_pending.store(false, Ordering::SeqCst);
            reset_snapshot(&mut guard, self.cols, self.rows);
            self.tap_published(|| Published::Reset);
        } else {
            self.reset_pending.store(true, Ordering::SeqCst);
        }
    }

    /// Applies a reset that [`reset_for_respawn`](Self::reset_for_respawn) left pending.
    fn apply_pending_reset(&self, snap: &mut Snapshot) {
        if self.reset_pending.swap(false, Ordering::SeqCst) {
            reset_snapshot(snap, self.cols, self.rows);
            self.tap_published(|| Published::Reset);
        }
    }

    /// Clears the published toast unless it is a prompt, and records the clear for the redraw
    /// fold, so the next flush cannot bring the toast back.
    ///
    /// The input pump calls it before dismissing input applies, so a `msg_show` that input
    /// produces repopulates the toast. While the published toast holds nothing a dismissal
    /// would remove, it returns at once, taking no lock and recording nothing, so such input
    /// never waits on a reader.
    pub(crate) async fn clear_dismissable_toast(&self) {
        if self.dismissable_toast_showing() {
            let mut snap = self.write_async().await;
            snap.clear_dismissable_toast();
            // Recorded under the guard: a publish between the clear and this line would show the
            // stale toast again.
            self.toast_dismissal
                .fetch_max(TOAST_CLEARED, Ordering::SeqCst);
            self.tap_published(|| Published::Dismissal(ToastDismissal::Cleared));
        }
    }

    /// Dismisses the published toast as [`Snapshot::dismiss_toast`] does, returning whether it
    /// hid anything, and records the dismissal for the redraw fold. While the published toast
    /// holds nothing to dismiss, it returns `false` at once, taking no lock.
    pub(crate) async fn dismiss_toast(&self) -> bool {
        if !self.dismissable_toast_showing() {
            return false;
        }
        let mut snap = self.write_async().await;
        self.toast_dismissal
            .fetch_max(TOAST_HIDDEN, Ordering::SeqCst);
        let hid = snap.dismiss_toast();
        if hid {
            self.tap_published(|| Published::Dismissal(ToastDismissal::Hidden));
        }
        hid
    }

    /// Takes the reset [`reset_for_respawn`](Self::reset_for_respawn) recorded for the redraw fold,
    /// returning whether there was one.
    pub(crate) fn take_fold_reset(&self) -> bool {
        self.fold_reset.swap(false, Ordering::SeqCst)
    }

    /// Takes the strongest toast dismissal made in the published snapshot since the redraw fold
    /// last took one.
    pub(crate) fn take_toast_dismissal(&self) -> Option<ToastDismissal> {
        match self
            .toast_dismissal
            .swap(NO_TOAST_DISMISSAL, Ordering::SeqCst)
        {
            TOAST_CLEARED => Some(ToastDismissal::Cleared),
            TOAST_HIDDEN => Some(ToastDismissal::Hidden),
            _ => None,
        }
    }

    /// The size the snapshot was created at, `(cols, rows)`, which a respawn reset starts over
    /// from.
    pub(crate) fn size(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    /// Whether a respawn reset is left for the next writer.
    #[cfg(test)]
    pub(crate) fn reset_is_pending(&self) -> bool {
        self.reset_pending.load(Ordering::SeqCst)
    }

    /// Whether the published toast holds anything a dismissal would remove, read without the
    /// lock.
    pub(crate) fn dismissable_toast_showing(&self) -> bool {
        self.dismissable_toast.load(Ordering::SeqCst)
    }

    /// Wraps a write guard over [`inner`](Self::inner) so its drop records the toast it leaves.
    fn guard<'a>(&'a self, guard: RwLockWriteGuard<'a, Snapshot>) -> SnapshotWriteGuard<'a> {
        SnapshotWriteGuard {
            guard,
            dismissable_toast: &self.dismissable_toast,
        }
    }

    /// Acquires the read lock. A painter may clone the [`GridFrame`]s it needs and drop the
    /// guard before painting.
    pub fn read(&self) -> RwLockReadGuard<'_, Snapshot> {
        self.inner.read()
    }

    /// Acquires an owned read guard (owning an `Arc` clone of the lock), so the
    /// guard's lifetime is independent of `&self`.
    pub fn read_arc(&self) -> OwnedSnapshotReadGuard {
        self.inner.read_arc()
    }

    /// Acquires the write lock. Per the locking invariant, callers must NOT hold
    /// this across an `.await`.
    pub fn write(&self) -> SnapshotWriteGuard<'_> {
        let mut guard = self.guard(self.inner.write());
        self.apply_pending_reset(&mut guard);
        guard
    }

    /// Acquires the write lock from async code without blocking the tokio worker while a reader
    /// holds it.
    ///
    /// A front-end holds a read guard across a paint, and may across a shutdown. While the lock
    /// is held, the task sleeps [`WRITE_RETRY_INTERVAL`] on the runtime's timer and tries again,
    /// so its worker runs other tasks meanwhile. It never gives up, since a publish, a
    /// notification's field or a dismissal it dropped would have no later chance to land.
    ///
    /// It never parks as a waiting writer: parking_lot then turns away every new reader until the
    /// writer gets in, so a second read on the thread that holds the guard would wait on a writer
    /// that waits on it, and the input pump's reads would wait out a paint. Once acquired, the
    /// guard must still not be held across an `.await`.
    pub async fn write_async(&self) -> SnapshotWriteGuard<'_> {
        loop {
            if let Some(guard) = self.try_write() {
                return guard;
            }
            tokio::time::sleep(WRITE_RETRY_INTERVAL).await;
        }
    }

    /// Acquires the write lock from a thread outside any runtime without parking as a waiting
    /// writer, sleeping between tries as [`write_async`](Self::write_async) does, for the reason
    /// it gives.
    pub(crate) fn write_unparked(&self) -> SnapshotWriteGuard<'_> {
        loop {
            if let Some(guard) = self.try_write() {
                return guard;
            }
            std::thread::sleep(WRITE_RETRY_INTERVAL);
        }
    }

    /// The write lock when it is free, with a pending reset applied.
    fn try_write(&self) -> Option<SnapshotWriteGuard<'_>> {
        let mut guard = self.guard(self.inner.try_write()?);
        self.apply_pending_reset(&mut guard);
        Some(guard)
    }

    /// Clones the handle (shares the same underlying lock).
    #[must_use]
    pub fn clone_handle(&self) -> Self {
        self.clone()
    }
}

/// Replaces `snap` with a fresh `cols * rows` snapshot, keeping `seq`, `generation`,
/// `open_files` and `tab_cwd`; see [`SharedSnapshot::reset_for_respawn`].
pub(crate) fn reset_snapshot(snap: &mut Snapshot, cols: usize, rows: usize) {
    let mut fresh = Snapshot::new(cols, rows);
    fresh.seq = snap.seq;
    fresh.generation = snap.generation;
    fresh.open_files = snap.open_files.take();
    fresh.tab_cwd = snap.tab_cwd.take();
    *snap = fresh;
}
