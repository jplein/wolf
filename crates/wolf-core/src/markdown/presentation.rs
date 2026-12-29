//! What the page of an edit pane that edits in place draws of its window's frame: [`build`] turns
//! one snapshot and a window into the [`Presentation`] that `ACTIVE_RANGE_SCRIPT`'s `present()`
//! takes, as specs/edit-in-place-page.md#the-presentation specifies.
//!
//! Neither front-end reads a cell to build it: each passes the string `build` answers to the
//! page unchanged.

use crate::render::{CursorShape, Grid, PageClick, PageLand, PageScroll, Rgb, Snapshot};

/// The share of the cell a bar cursor takes, in percent, when its mode gives none: the default
/// both front-ends' own cursors use.
const DEFAULT_BAR_PERCENTAGE: u32 = 25;

/// The cells at the start of the window's first row that Neovim's `<<<` covers while the view
/// starts inside a wrapped line.
const MARKER_CELLS: usize = 3;

/// What the page draws of one window's frame, which `present()` takes as JSON.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Presentation {
    /// The window's frame.
    pub frame: PresentedFrame,
    /// Row `k` of the window's grid for each `k` from `0` while `anchor + k` is below the frame's
    /// `rows` and the grid holds row `k`, each as its runs in column order. The window's first
    /// row has no runs while the frame's `skipcol` is above `0`, when Neovim draws `<<<` in its
    /// first [`MARKER_CELLS`] cells, unless the cursor is on it: it then has the runs from that
    /// column on. Its last row has none while rows of the range lie below the window and the
    /// frame's `cut` is set, when Neovim ends it with `@@@`. A row above the range, where
    /// `anchor + k` is below `0`, has no runs. A frame whose window is shown whole has every row
    /// as the grid holds it.
    pub lines: Vec<Vec<Run>>,
    /// The cursor, while `Snapshot.cursor` is on the window's grid and on a row of `lines` that
    /// lies in the range.
    pub cursor: Option<PresentedCursor>,
    /// Whether the window's pane is focused, as the caller gives it.
    pub focused: bool,
}

/// A window's [`InPlaceFrame`](crate::InPlaceFrame), as the page reads it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PresentedFrame {
    /// The [`PreviewBody::version`](crate::PreviewBody::version) of the body the frame names.
    pub version: u64,
    /// The range's first line in that body's unit table.
    pub first: u32,
    /// The range's last line in that body's unit table.
    pub last: u32,
    /// The screen rows the range takes.
    pub rows: u32,
    /// How many of those rows lie above the window's first row, below `0` while the range starts
    /// below it.
    pub anchor: i32,
    /// The frame's [`InPlaceFrame::act`](crate::InPlaceFrame::act), which `present()` compares
    /// with that of the presentation it drew before.
    pub act: u64,
    /// The frame's [`InPlaceFrame::scroll`](crate::InPlaceFrame::scroll), whose commands
    /// `present()` runs once each.
    pub scroll: PageScroll,
    /// The frame's [`InPlaceFrame::click`](crate::InPlaceFrame::click), whose retarget
    /// `present()` makes once.
    pub click: PageClick,
    /// The frame's [`InPlaceFrame::whole`](crate::InPlaceFrame::whole), whether `present()`
    /// draws the window whole.
    pub whole: bool,
    /// The frame's [`InPlaceFrame::land`](crate::InPlaceFrame::land), whose scroll `present()`
    /// makes once.
    pub land: PageLand,
    /// The frame's [`InPlaceFrame::search`](crate::InPlaceFrame::search), whether a `/` or `?`
    /// line holds the window.
    pub search: bool,
    /// The frame's [`InPlaceFrame::search_row`](crate::InPlaceFrame::search_row), the window row
    /// the cursor stands on while a search line holds the window, by which `present()` places it.
    pub search_row: Option<u32>,
    /// The columns of the window's grid, at which its rows wrap, or `0` when unknown. `present()`
    /// compares it with the columns that fit the range's slot.
    pub columns: u32,
}

/// Cells of one row that the page draws as one element, pinned to the column it starts at.
///
/// A run is cells of one highlight, each holding one printable-ASCII grapheme, an empty cell
/// among them drawn as a space. A cell holding any other grapheme is a run of its own, which
/// also covers the cell after it when that cell is empty, as a wide character's second is.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Run {
    /// The grid column the run starts at.
    pub col: usize,
    /// The grid cells the run covers.
    pub cells: usize,
    /// The run's text.
    pub text: String,
    /// The foreground as `#rrggbb`, or `None` when unknown.
    pub fg: Option<String>,
    /// The background as `#rrggbb`, or `None` when it is the editor's default or unknown.
    pub bg: Option<String>,
    /// The special colour, which underlines take, as `#rrggbb`, or `None` when unknown.
    pub sp: Option<String>,
    /// Bold text.
    pub bold: bool,
    /// Italic text.
    pub italic: bool,
    /// Underlined text.
    pub underline: bool,
    /// Curly underline.
    pub undercurl: bool,
    /// Struck-through text.
    pub strikethrough: bool,
}

/// The cursor as the page draws it, at a cell of [`Presentation::lines`].
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PresentedCursor {
    /// The grid row, an index into [`Presentation::lines`].
    pub row: usize,
    /// The grid column.
    pub col: usize,
    /// The current mode's shape, [`CursorShape::Block`] when the mode is unknown.
    pub shape: CursorShape,
    /// The share of the cell a bar takes, in percent.
    pub percentage: u32,
    /// The cell's text, or a space when it is empty.
    pub text: String,
    /// Whether the cell's text is bold.
    pub bold: bool,
    /// Whether the cell's text is italic.
    pub italic: bool,
    /// The cursor's fill as `#rrggbb`, or `None` where a front-end's own cursor falls back to a
    /// colour of its own.
    pub fill: Option<String>,
    /// The colour of the text on the fill, as `#rrggbb`, or `None` as for `fill`.
    pub glyph: Option<String>,
}

/// The presentation of window `win` of `snapshot`, with `focused` the focus of its pane, as JSON,
/// or `None` while the window has no frame, no grid or no published grid frame.
#[must_use]
pub fn build(snapshot: &Snapshot, win: i64, focused: bool) -> Option<String> {
    let presentation = presentation(snapshot, win, focused)?;
    serde_json::to_string(&presentation).ok()
}

/// The [`Presentation`] [`build`] serializes.
fn presentation(snapshot: &Snapshot, win: i64, focused: bool) -> Option<Presentation> {
    let (frame, _) = snapshot.in_place_frame(win)?;
    let grid_id = snapshot.grid_for_win(win)?;
    let grid = snapshot.grid(grid_id)?;
    let anchor = i64::from(frame.anchor);
    let below = usize::try_from(i64::from(frame.rows) - anchor).unwrap_or(0);
    let count = below.min(grid.rows);
    // The window's rows above the range's first, which hold no row of it.
    let above = usize::try_from(-anchor).unwrap_or(0);
    let on_grid = snapshot.cursor.grid == grid_id && (above..count).contains(&snapshot.cursor.row);
    // No refit says where Neovim marks the rows of a window shown whole while its `:` line is open.
    let marked_above = frame.skipcol > 0 && !frame.whole;
    let marked_below = frame.cut && count < below && !frame.whole;
    let lines: Vec<Vec<Run>> = (0..count)
        .map(|row| {
            let cursor_row = on_grid && snapshot.cursor.row == row;
            if row < above {
                Vec::new()
            } else if row == 0 && marked_above && cursor_row {
                runs(snapshot, grid, row, MARKER_CELLS)
            } else if (row == 0 && marked_above) || (row + 1 == count && marked_below) {
                Vec::new()
            } else {
                runs(snapshot, grid, row, 0)
            }
        })
        .collect();
    Some(Presentation {
        frame: PresentedFrame {
            version: frame.body_version,
            first: frame.table_first,
            last: frame.table_last,
            rows: frame.rows,
            anchor: frame.anchor,
            act: frame.act,
            scroll: frame.scroll,
            click: frame.click,
            whole: frame.whole,
            land: frame.land,
            search: frame.search,
            search_row: frame.search_row,
            columns: u32::try_from(grid.cols).unwrap_or(0),
        },
        lines,
        cursor: on_grid.then(|| cursor(snapshot, grid)),
        focused,
    })
}

/// Whether `text` is one printable-ASCII grapheme, which an ASCII run may hold.
fn is_ascii_cell(text: &str) -> bool {
    matches!(text.as_bytes(), [b' '..=b'~'])
}

/// Row `row` of `grid` from column `from` as its runs, every cell from there on in one.
fn runs(snapshot: &Snapshot, grid: &Grid, row: usize, from: usize) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut col = from;
    while let Some(cell) = grid.cell(row, col) {
        let ascii = cell.text.is_empty() || is_ascii_cell(&cell.text);
        let mut cells = 1;
        let mut text = if cell.text.is_empty() {
            " ".to_owned()
        } else {
            cell.text.clone()
        };
        if ascii {
            while let Some(next) = grid.cell(row, col + cells) {
                if next.hl_id != cell.hl_id || !(next.text.is_empty() || is_ascii_cell(&next.text))
                {
                    break;
                }
                text.push_str(if next.text.is_empty() {
                    " "
                } else {
                    &next.text
                });
                cells += 1;
            }
        } else if grid
            .cell(row, col + 1)
            .is_some_and(|next| next.text.is_empty())
        {
            cells = 2;
        }
        runs.push(run(snapshot, cell.hl_id, col, cells, text));
        col += cells;
    }
    runs
}

/// The run of `cells` cells of highlight `hl_id` from column `col`, holding `text`.
fn run(snapshot: &Snapshot, hl_id: u64, col: usize, cells: usize, text: String) -> Run {
    let style = snapshot.highlights.resolve(hl_id);
    let bg = style
        .bg
        .filter(|&bg| Some(bg) != snapshot.highlights.defaults.bg);
    Run {
        col,
        cells,
        text,
        fg: style.fg.map(hex),
        bg: bg.map(hex),
        sp: style.special.map(hex),
        bold: style.bold,
        italic: style.italic,
        underline: style.underline,
        undercurl: style.undercurl,
        strikethrough: style.strikethrough,
    }
}

/// `rgb` as `#rrggbb`, lowercase.
fn hex(rgb: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b)
}

/// The snapshot's cursor on `grid`, which holds it.
fn cursor(snapshot: &Snapshot, grid: &Grid) -> PresentedCursor {
    let at = snapshot.cursor;
    let mode = snapshot.mode_infos.get(at.mode_idx);
    let cell = grid.cell(at.row, at.col);
    let style = cell.map(|cell| snapshot.highlights.resolve(cell.hl_id));
    let (fill, glyph) = cursor_colors(snapshot, style.map(|s| (s.fg, s.bg)));
    PresentedCursor {
        row: at.row,
        col: at.col,
        shape: mode.map_or(CursorShape::Block, |mode| mode.shape),
        percentage: mode
            .and_then(|mode| mode.cell_percentage)
            .filter(|&percentage| percentage > 0)
            .unwrap_or(DEFAULT_BAR_PERCENTAGE),
        text: cell
            .filter(|cell| !cell.text.is_empty())
            .map_or_else(|| " ".to_owned(), |cell| cell.text.clone()),
        bold: style.is_some_and(|s| s.bold),
        italic: style.is_some_and(|s| s.italic),
        fill: fill.map(hex),
        glyph: glyph.map(hex),
    }
}

/// The cursor's `(fill, glyph)` over the cell whose resolved `(fg, bg)` is `cell`, or `None`
/// when the cursor's cell is outside the grid: the rule of wolf-gnome's `cursor::cursor_colors`,
/// with `None` where that rule falls back to a front-end's own colour.
fn cursor_colors(
    snapshot: &Snapshot,
    cell: Option<(Option<Rgb>, Option<Rgb>)>,
) -> (Option<Rgb>, Option<Rgb>) {
    let defaults = &snapshot.highlights.defaults;
    let (cell_fg, cell_bg) = cell.unwrap_or((defaults.fg, defaults.bg));
    if let Some(bg) = snapshot.theme.cursor.bg {
        return (Some(bg), snapshot.theme.cursor.fg.or(cell_bg));
    }
    if let Some(attr_id) = snapshot
        .mode_infos
        .get(snapshot.cursor.mode_idx)
        .and_then(|mode| mode.attr_id)
    {
        let style = snapshot.highlights.resolve(attr_id);
        if let (Some(f), Some(b)) = (style.fg, style.bg) {
            if Some(b) != cell_bg && b != f {
                return (Some(b), Some(f));
            }
        }
    }
    (cell_fg, cell_bg)
}
