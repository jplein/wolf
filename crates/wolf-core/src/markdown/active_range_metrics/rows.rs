//! The present steps of the active range's check: their grammar, the presentation each composes
//! from sample rows, and the rules of specs/edit-in-place-page.md#the-rows and
//! specs/edit-in-place-page.md#the-cell that `check` judges against it.

use serde::Deserialize;

use super::{eq, same_rect, InForce, Judge, Premise, Reading, Rect, Rule, SlotFor, TOLERANCE_PX};
use crate::markdown::active_range::OVERSCAN_ROWS;
use crate::markdown::presentation::{Presentation, PresentedCursor, PresentedFrame, Run};
use crate::render::{CursorShape, PageClick, PageLand, PageScroll, RowAt};

/// How far apart a run's x position or width, or any edge of the cursor's box, may read from the
/// cell's multiple and still be equal: the cell's width and a bar's share of it are fractional,
/// and a box is laid out in WebKit's 1/64 px units.
const RUN_TOLERANCE_PX: f64 = 0.1;

/// A present step's options, in the order a step must give them.
const OPTIONS: [&str; 14] = [
    "anchor",
    "lines",
    "cursor",
    "unfocused",
    "scrolled",
    "change",
    "commands",
    "click",
    "land",
    "whole",
    "search",
    "version",
    "columns",
    "waits",
];

/// The share of the cell a bar cursor takes when a step gives none, in percent.
const DEFAULT_PERCENT: u32 = 25;

/// The sample rows' text colour.
const TEXT: &str = "#d4d4d4";

/// The cursor's fill in every present step.
const CURSOR_FILL: &str = "#ffcc00";

/// The cursor's text colour in every present step.
const CURSOR_GLYPH: &str = "#1b1b1b";

/// What a computed background reads where nothing paints one.
pub(super) const TRANSPARENT: &str = "rgba(0, 0, 0, 0)";

/// A present step's parsed words: the presentation it composes, whose `act` the caller sets, the
/// line its `change` alters, whether it answers a scroll, whether its frame's columns are those
/// `metrics()` answers before it, whether it waits, and its premise.
pub(super) struct Present {
    pub(super) presentation: Presentation,
    pub(super) change: Option<usize>,
    pub(super) scrolled: bool,
    pub(super) grid: bool,
    pub(super) waits: bool,
    pub(super) premise: Option<Premise>,
}

/// Parses the words of a `present` or `swap-present` step after its range: `<rows> [anchor <a>]
/// [lines <n>] [cursor <row> <col> <shape> [<percent>]] [unfocused] [scrolled] [change <k>]
/// [commands <seq> <cells> [<align> <to>]] [click <seq>] [land <seq> [hold <row>]] [whole]
/// [search [row <r>]] [version <v>] [columns <n>|columns grid] [waits] [<premise>]`, the options in
/// that order. `<a>` is signed, and line `k` has no runs while `<a> + k` is below `0`. `click` sets
/// the frame's click count, whose `top` the scenario sets, `land` its landing count and `hold` the
/// landing's row, `whole` says the window is shown whole, `search` that a search line holds it,
/// with `row` the frame's `search_row`, and `columns` the frame's grid's columns, `0` without it,
/// or with `grid` what `metrics()` answers before the step, which the scenario sets. `waits` is the
/// premise that `present()` holds the presentation back, refused without `columns` or with `whole`.
/// `line` is the step's whole text, which an error quotes.
pub(super) fn parse_present(
    first: u32,
    last: u32,
    words: &[&str],
    line: &str,
) -> Result<Present, String> {
    let Some((rows, mut rest)) = words.split_first() else {
        return Err(format!("`{line}` gives no rows"));
    };
    let rows: u32 = match rows.parse() {
        Ok(rows) if rows >= 1 => rows,
        _ => {
            return Err(format!(
                "the rows `{rows}` of `{line}` are not a whole number of at least 1"
            ))
        }
    };
    let mut next = 0;
    let mut anchor: i64 = 0;
    let mut lines: Option<u32> = None;
    let mut cursor: Option<(usize, usize, CursorShape, u32)> = None;
    let mut focused = true;
    let mut scrolled = false;
    let mut change: Option<u32> = None;
    let mut scroll = PageScroll::default();
    let mut click = PageClick::default();
    let mut land = PageLand::default();
    let mut shown_whole = false;
    let mut search = false;
    let mut search_row: Option<u32> = None;
    let mut version: u64 = 1;
    let mut columns: usize = 0;
    let mut grid = false;
    let mut waits = false;
    let mut premise: Option<Premise> = None;
    while let Some((&word, after)) = rest.split_first() {
        rest = after;
        if premise.is_some() {
            return Err(format!("the word `{word}` after the premise of `{line}`"));
        }
        let Some(at) = OPTIONS.iter().position(|&option| option == word) else {
            premise =
                Some(Premise::parse(word).ok_or_else(|| {
                    format!("the unknown option or premise `{word}` in `{line}`")
                })?);
            continue;
        };
        if at < next {
            return Err(format!(
                "the option `{word}` out of order in `{line}`, which takes them as {OPTIONS:?}"
            ));
        }
        next = at + 1;
        match word {
            "anchor" => anchor = signed(&mut rest, word, line)?,
            "lines" => lines = Some(whole(&mut rest, word, line)?),
            "cursor" => {
                let row = whole(&mut rest, word, line)?;
                let col = whole(&mut rest, word, line)?;
                let shape = match rest.split_first() {
                    Some((&"block", after)) => (CursorShape::Block, after),
                    Some((&"vertical", after)) => (CursorShape::Vertical, after),
                    Some((&"horizontal", after)) => (CursorShape::Horizontal, after),
                    _ => {
                        return Err(format!(
                            "the cursor of `{line}` gives no shape `block`, `vertical` or \
                             `horizontal`"
                        ))
                    }
                };
                rest = shape.1;
                let mut percent = DEFAULT_PERCENT;
                if let Some((word, after)) = rest.split_first() {
                    if let Ok(read) = word.parse::<u32>() {
                        if !(1..=100).contains(&read) {
                            return Err(format!(
                                "the cursor's percentage `{word}` of `{line}` is not 1 to 100"
                            ));
                        }
                        percent = read;
                        rest = after;
                    }
                }
                cursor = Some((row as usize, col as usize, shape.0, percent));
            }
            "unfocused" => focused = false,
            "scrolled" => scrolled = true,
            "change" => change = Some(whole(&mut rest, word, line)?),
            "click" => click.seq = u64::from(whole(&mut rest, word, line)?),
            "land" => {
                land.seq = u64::from(whole(&mut rest, word, line)?);
                if let Some((&"hold", after)) = rest.split_first() {
                    rest = after;
                    land.row = Some(whole(&mut rest, "hold", line)?);
                }
            }
            "whole" => shown_whole = true,
            "search" => {
                search = true;
                if let Some((&"row", after)) = rest.split_first() {
                    rest = after;
                    search_row = Some(whole(&mut rest, "row", line)?);
                }
            }
            "version" => version = u64::from(whole(&mut rest, word, line)?),
            "columns" => {
                if let Some((&"grid", after)) = rest.split_first() {
                    rest = after;
                    grid = true;
                } else {
                    columns = whole(&mut rest, word, line)? as usize;
                }
            }
            "waits" => waits = true,
            _ => scroll = commands(&mut rest, line)?,
        }
    }
    if anchor >= i64::from(rows) {
        return Err(format!(
            "the anchor {anchor} of `{line}` is not below its rows, {rows}"
        ));
    }
    let anchor = i32::try_from(anchor)
        .map_err(|_| format!("the anchor of `{line}` is outside i32's bounds"))?;
    let below = u32::try_from(i64::from(rows) - i64::from(anchor))
        .map_err(|_| format!("the rows below the anchor of `{line}` are more than u32::MAX"))?;
    let lines = lines.unwrap_or(below);
    if lines > below {
        return Err(format!(
            "the lines {lines} of `{line}` are more than its rows below the anchor, {below}"
        ));
    }
    // Line `k` lies above the range, where the page draws no row, while this is below `0`.
    let in_range = |k: u32| i64::from(anchor) + i64::from(k) >= 0;
    if let Some((row, ..)) = cursor {
        if row >= lines as usize {
            return Err(format!(
                "the cursor's row {row} of `{line}` is not below its lines, {lines}"
            ));
        }
        if !in_range(row as u32) {
            return Err(format!(
                "the cursor's row {row} of `{line}` lies above the range, its anchor {anchor}"
            ));
        }
    }
    if let Some(k) = change {
        if k >= lines {
            return Err(format!(
                "the change {k} of `{line}` is not below its lines, {lines}"
            ));
        }
        if !in_range(k) {
            return Err(format!(
                "the change {k} of `{line}` lies above the range, its anchor {anchor}"
            ));
        }
    }
    if let Some(r) = search_row {
        let at = i64::from(anchor) + i64::from(r);
        if r >= lines || !(0..i64::from(rows)).contains(&at) {
            return Err(format!(
                "the search row {r} of `{line}` is not below its lines, {lines}, with the anchor \
                 {anchor} and it from 0 to below its rows, {rows}"
            ));
        }
    }
    if waits && columns == 0 && !grid {
        return Err(format!(
            "the option `waits` of `{line}` gives no `columns`, and `present()` holds back no \
             frame without them"
        ));
    }
    if waits && shown_whole {
        return Err(format!(
            "the option `waits` of `{line}` comes with `whole`, and `present()` holds back no \
             frame of the window shown whole"
        ));
    }
    if premise == Some(Premise::Moved) && click.seq == 0 {
        return Err(format!(
            "the premise `moved` of `{line}` is about a click, and it gives no `click`"
        ));
    }
    if premise.is_some_and(Premise::is_row) && cursor.is_none() {
        return Err(format!(
            "the premise of `{line}` is about the cursor's row, and it gives no cursor"
        ));
    }
    if let Some(premise) = premise.filter(|p| p.is_search()) {
        let landing = land.row.is_some() && matches!(premise, Premise::Stays | Premise::Moves);
        if !(search_row.is_some() || landing) {
            return Err(format!(
                "the premise `{}` of `{line}` is about a search line's row, and it gives no \
                 `search row`{}",
                premise.word(),
                if matches!(premise, Premise::Stays | Premise::Moves) {
                    " and no `land` with `hold`"
                } else {
                    ""
                }
            ));
        }
    }
    let change = change.map(|k| k as usize);
    let lines: Vec<Vec<Run>> = (0..lines)
        .map(|k| {
            if in_range(k) {
                sample_row(k as usize % 3, change == Some(k as usize))
            } else {
                Vec::new()
            }
        })
        .collect();
    let cursor = cursor.map(|(row, col, shape, percentage)| {
        let (text, bold, italic) = cell_at(&lines[row], col);
        PresentedCursor {
            row,
            col,
            shape,
            percentage,
            text,
            bold,
            italic,
            fill: Some(CURSOR_FILL.to_owned()),
            glyph: Some(CURSOR_GLYPH.to_owned()),
        }
    });
    Ok(Present {
        presentation: Presentation {
            frame: PresentedFrame {
                version,
                first,
                last,
                rows,
                anchor,
                act: 0,
                scroll,
                click,
                whole: shown_whole,
                land,
                search,
                search_row,
                columns,
            },
            lines,
            cursor,
            focused,
        },
        change,
        scrolled,
        grid,
        waits,
        premise,
    })
}

/// Takes the words of the option `commands` from `rest`: `<seq> <cells>`, then `<align> <to>`
/// when the next word is a whole number, `<cells>` signed and `<to>` `top`, `middle` or
/// `bottom`.
fn commands(rest: &mut &[&str], line: &str) -> Result<PageScroll, String> {
    let seq = whole(rest, "commands", line)?;
    let Some((word, after)) = rest.split_first() else {
        return Err(format!("the option `commands` of `{line}` gives no cells"));
    };
    let cells: i64 = word
        .parse()
        .map_err(|_| format!("the cells `{word}` of `{line}` are not a whole number"))?;
    *rest = after;
    let mut scroll = PageScroll {
        seq: u64::from(seq),
        cells,
        align: 0,
        to: None,
    };
    if let Some(align) = rest.first().and_then(|word| word.parse::<u32>().ok()) {
        *rest = &rest[1..];
        let to = match rest.split_first() {
            Some((&"top", after)) => (RowAt::Top, after),
            Some((&"middle", after)) => (RowAt::Middle, after),
            Some((&"bottom", after)) => (RowAt::Bottom, after),
            _ => {
                return Err(format!(
                    "the alignment of `{line}` gives no `top`, `middle` or `bottom`"
                ))
            }
        };
        *rest = to.1;
        scroll.align = u64::from(align);
        scroll.to = Some(to.0);
    }
    Ok(scroll)
}

/// Takes the whole number that follows the option `option` from `rest`.
fn whole(rest: &mut &[&str], option: &str, line: &str) -> Result<u32, String> {
    let Some((word, after)) = rest.split_first() else {
        return Err(format!("the option `{option}` of `{line}` gives no number"));
    };
    let read = word.parse().map_err(|_| {
        format!("the option `{option}` of `{line}` gives `{word}`, not a whole number")
    })?;
    *rest = after;
    Ok(read)
}

/// Takes the signed whole number that follows the option `option` from `rest`.
fn signed(rest: &mut &[&str], option: &str, line: &str) -> Result<i64, String> {
    let Some((word, after)) = rest.split_first() else {
        return Err(format!("the option `{option}` of `{line}` gives no number"));
    };
    let read = word.parse().map_err(|_| {
        format!("the option `{option}` of `{line}` gives `{word}`, not a signed whole number")
    })?;
    *rest = after;
    Ok(read)
}

/// The canonical text of a present step's words after its range, as [`parse_present`] takes
/// them, every option written out but `commands` and `click` with a `seq` of `0`, `land` with a
/// `seq` of `0` and no `hold`, `whole` and `search` while unset, `row` with no search row,
/// `version` `1`, `columns` `0` without `grid`, and `waits` while unset.
pub(super) fn present_text(
    p: &Presentation,
    change: Option<usize>,
    scrolled: bool,
    (grid, waits): (bool, bool),
    premise: Option<Premise>,
) -> String {
    let mut text = format!(
        "{} anchor {} lines {}",
        p.frame.rows,
        p.frame.anchor,
        p.lines.len()
    );
    if let Some(c) = &p.cursor {
        let shape = match c.shape {
            CursorShape::Block => "block",
            CursorShape::Vertical => "vertical",
            CursorShape::Horizontal => "horizontal",
        };
        text.push_str(&format!(
            " cursor {} {} {shape} {}",
            c.row, c.col, c.percentage
        ));
    }
    if !p.focused {
        text.push_str(" unfocused");
    }
    if scrolled {
        text.push_str(" scrolled");
    }
    if let Some(k) = change {
        text.push_str(&format!(" change {k}"));
    }
    let scroll = &p.frame.scroll;
    if scroll.seq > 0 {
        text.push_str(&format!(" commands {} {}", scroll.seq, scroll.cells));
        if let Some(to) = scroll.to {
            let to = match to {
                RowAt::Top => "top",
                RowAt::Middle => "middle",
                RowAt::Bottom => "bottom",
            };
            text.push_str(&format!(" {} {to}", scroll.align));
        }
    }
    if p.frame.click.seq > 0 {
        text.push_str(&format!(" click {}", p.frame.click.seq));
    }
    let land = &p.frame.land;
    if land.seq > 0 || land.row.is_some() {
        text.push_str(&format!(" land {}", land.seq));
    }
    if let Some(row) = land.row {
        text.push_str(&format!(" hold {row}"));
    }
    if p.frame.whole {
        text.push_str(" whole");
    }
    if p.frame.search {
        text.push_str(" search");
    }
    if let Some(row) = p.frame.search_row {
        text.push_str(&format!(" row {row}"));
    }
    if p.frame.version != 1 {
        text.push_str(&format!(" version {}", p.frame.version));
    }
    if grid {
        text.push_str(" columns grid");
    } else if p.frame.columns > 0 {
        text.push_str(&format!(" columns {}", p.frame.columns));
    }
    if waits {
        text.push_str(" waits");
    }
    if let Some(premise) = premise {
        text.push(' ');
        text.push_str(premise.word());
    }
    text
}

/// A sample run of `text` from column `col` in the foreground `fg`, a cell per character and no
/// attribute.
fn sample(col: usize, text: &str, fg: Option<&str>) -> Run {
    Run {
        col,
        cells: text.chars().count(),
        text: text.to_owned(),
        fg: fg.map(str::to_owned),
        bg: None,
        sp: None,
        bold: false,
        italic: false,
        underline: false,
        undercurl: false,
        strikethrough: false,
    }
}

/// Sample row form `form`, `0` to `2`, or with `changed` its variant whose first run's text is
/// upper-cased. Form 1 holds a wide character, one the code face lacks and a tab's spaces.
fn sample_row(form: usize, changed: bool) -> Vec<Run> {
    let mut row = match form {
        0 => vec![
            sample(0, "plain ", Some(TEXT)),
            Run {
                bold: true,
                ..sample(6, "bold", Some("#e06c75"))
            },
            sample(10, " ", Some(TEXT)),
            Run {
                italic: true,
                ..sample(11, "italic", Some("#98c379"))
            },
            sample(17, " ", Some(TEXT)),
            Run {
                underline: true,
                sp: Some("#c678dd".to_owned()),
                ..sample(18, "under", Some("#61afef"))
            },
            sample(23, " none", None),
        ],
        1 => vec![
            sample(0, "wide ", Some(TEXT)),
            Run {
                cells: 2,
                ..sample(5, "漢", Some(TEXT))
            },
            sample(7, " lacks ", Some(TEXT)),
            sample(14, "ა", Some(TEXT)),
            sample(15, "        tab", Some(TEXT)),
        ],
        _ => vec![
            Run {
                undercurl: true,
                sp: Some("#ff0000".to_owned()),
                ..sample(0, "curl", Some("#e5c07b"))
            },
            sample(4, " ", Some(TEXT)),
            Run {
                strikethrough: true,
                ..sample(5, "struck", Some("#56b6c2"))
            },
            sample(11, " ", Some(TEXT)),
            Run {
                bg: Some("#abb2bf".to_owned()),
                ..sample(12, "on bg", Some("#1b1b1b"))
            },
        ],
    };
    if changed {
        row[0].text = row[0].text.to_uppercase();
    }
    row
}

/// The text, bold and italic of the cell at `col` of a row of runs, a space and neither where no
/// run covers it or it is a wide character's second.
fn cell_at(runs: &[Run], col: usize) -> (String, bool, bool) {
    let found = runs
        .iter()
        .find(|run| run.col <= col && col < run.col + run.cells);
    let Some(run) = found else {
        return (" ".to_owned(), false, false);
    };
    let at = col - run.col;
    let text = if run.text.chars().count() == run.cells {
        run.text.chars().nth(at).map(String::from)
    } else {
        (at == 0).then(|| run.text.clone())
    };
    (text.unwrap_or_else(|| " ".to_owned()), run.bold, run.italic)
}

/// What `metrics()` answers.
#[derive(Clone, Copy, Debug, Deserialize)]
pub(super) struct Cell {
    width: f64,
    height: f64,
    columns: f64,
    rows: f64,
}

impl Cell {
    /// The grid's columns `metrics()` answers.
    pub(super) fn columns(&self) -> f64 {
        self.columns
    }

    /// The cell's width `metrics()` answers.
    pub(super) fn width(&self) -> f64 {
        self.width
    }
}

/// A cell the scenario asked `cell()` for, and what it answered.
#[derive(Deserialize)]
pub(super) struct Asked {
    row: usize,
    col: usize,
    #[serde(rename = "box", deserialize_with = "Option::deserialize")]
    answer: Option<CellBox>,
}

/// What `cell()` answers for a cell.
#[derive(Clone, Copy, Debug, Deserialize)]
struct CellBox {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

/// A code block's computed face, as the scenario's probe reads it.
#[derive(Debug, Deserialize)]
pub(super) struct Face {
    family: String,
    size: String,
}

/// The rows' container, as the scenario reads it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Rows {
    family: String,
    size: String,
    line_height: String,
    ligatures: String,
    kerning: String,
    white_space: String,
    user_select: String,
    lines: Vec<Line>,
    #[serde(deserialize_with = "Option::deserialize")]
    cursor: Option<CursorReading>,
}

#[derive(Deserialize)]
struct Line {
    row: f64,
    rect: Rect,
    runs: Vec<RunReading>,
    #[serde(default)]
    strips: Vec<StripReading>,
}

/// A row's strip, as the scenario reads it: its box in the document and its computed background.
#[derive(Deserialize)]
struct StripReading {
    rect: Rect,
    background: String,
}

/// Where the strip of each row of a slot whose first block paints a background stands: its left
/// edge in the document and its width.
#[derive(Clone, Copy, Debug)]
pub(super) struct Strip {
    pub(super) left: f64,
    pub(super) width: f64,
}

/// The strips a slot's rows want, by the slot's first block as laid out with nothing active.
#[derive(Clone, Copy, Debug)]
pub(super) enum Strips {
    /// No reading with nothing active laid the block out, so no strip is judged.
    Unjudged,
    /// The block is no element of its own, or paints no background: no row holds a strip.
    Unpainted,
    /// Each row whose last run has a `bg` holds one strip, standing here, and no other row does.
    At(Strip),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RunReading {
    rect: Rect,
    text: String,
    color: String,
    background: String,
    weight: String,
    style: String,
    decoration: String,
    decoration_style: String,
    decoration_color: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CursorReading {
    rect: Rect,
    background: String,
    border_color: String,
    border_width: String,
    text: String,
    color: String,
}

/// `#rrggbb` as a computed colour reads, `rgb(r, g, b)`, or `None` when it is no such colour.
fn css_rgb(hex: &str) -> Option<String> {
    let digits = hex.strip_prefix('#').filter(|d| d.len() == 6)?;
    let channel = |at: usize| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    Some(format!(
        "rgb({}, {}, {})",
        channel(0)?,
        channel(2)?,
        channel(4)?
    ))
}

/// A colour of the presentation as it reads computed, or `fallback` for `None`.
fn colour(hex: Option<&str>, fallback: &str) -> String {
    hex.and_then(css_rgb).unwrap_or_else(|| fallback.to_owned())
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= RUN_TOLERANCE_PX
}

/// Whether `columns` are the whole cells `width` px wide, at least one, in `span` px.
pub(super) fn fits(columns: f64, width: f64, span: f64) -> bool {
    let fits =
        columns * width <= span + TOLERANCE_PX && (columns + 1.0) * width > span - TOLERANCE_PX;
    let least = columns == 1.0 && width > span - TOLERANCE_PX;
    fits || least
}

/// `Cell`, at every reading: `metrics()` answers a cell as tall as the line height of the block
/// [`Reading::in_force`] names, the slot's first block or the body, or while `waiting` the first
/// block of the slot a presentation held back would take, as wide as the code face's advance at
/// its font size, the whole cells from the slot's left edge, or the content column's with no
/// slot, to the column's right edge, at least one, and the rows of the body's lines that cover the
/// viewport plus [`OVERSCAN_ROWS`]. The columns are not judged while `waiting` knows no left edge.
pub(super) fn check_cell(judge: &mut Judge, reading: &Reading, waiting: Option<&SlotFor>) {
    let rule = Rule::Cell;
    let Some(cell) = reading.cell else {
        judge.fail(
            rule,
            "metrics() reads null, wants the cell once the code face's load has settled"
                .to_string(),
        );
        return;
    };
    let force = match waiting {
        Some(slot) => InForce {
            head: Some(slot.head),
            size: slot.size,
            line: slot.line,
        },
        None => reading.in_force(),
    };
    let whose = match (waiting, force.head) {
        (Some(_), _) => "the held presentation's first block",
        (None, Some(_)) => "the slot's first block",
        (None, None) => "the body",
    };
    let line = force.line;
    if !eq(cell.height, line) {
        judge.fail(
            rule,
            format!(
                "the cell's height reads {}, wants the line height of {whose}, {line}",
                cell.height
            ),
        );
    }
    match force.size {
        Some(size) => match reading.advances.get(size) {
            Some(&advance) if !eq(cell.width, advance) => judge.fail(
                rule,
                format!(
                    "the cell's width reads {}, wants the code face's advance at {size}, {advance}",
                    cell.width
                ),
            ),
            Some(_) => {}
            None => judge.fail(
                rule,
                format!(
                    "the cell's width reads {}, and the reading measured no advance at {size}, \
                     the size of {whose}",
                    cell.width
                ),
            ),
        },
        None if !eq(cell.width, reading.advance) => judge.fail(
            rule,
            format!(
                "the cell's width reads {}, wants a code block's advance, {}",
                cell.width, reading.advance
            ),
        ),
        None => {}
    }
    let edge = match (waiting, reading.slots.as_slice()) {
        (Some(slot), _) => slot
            .left
            .map(|left| (left, "the held presentation's slot's")),
        (None, [slot]) => Some((slot.rect.left, "the slot's")),
        (None, _) => Some((reading.column.left, "the content column's")),
    };
    if let Some((left, from)) = edge {
        let span = reading.column.right - left;
        if !fits(cell.columns, cell.width, span) {
            judge.fail(
                rule,
                format!(
                    "the columns read {}, wants the whole cells {} px wide, at least one, in the \
                     {span} px from {from} left edge to the content column's right",
                    cell.columns, cell.width
                ),
            );
        }
    }
    let body = reading.body_line.unwrap_or(reading.baseline);
    if body > 0.0 {
        let rows = (reading.inner_height / body).ceil() + f64::from(OVERSCAN_ROWS);
        if cell.rows != rows {
            judge.fail(
                rule,
                format!(
                    "the rows read {}, wants the {} px viewport's rows of the body's {body} px \
                     lines plus {OVERSCAN_ROWS}, {rows}",
                    cell.rows, reading.inner_height
                ),
            );
        }
    }
    if cell.rows * cell.height < reading.inner_height - TOLERANCE_PX {
        judge.fail(
            rule,
            format!(
                "the rows read {} of {} px, which do not cover the {} px viewport",
                cell.rows, cell.height, reading.inner_height
            ),
        );
    }
}

/// `Cell`, at every reading: the reading asked `cell()` for the cells of `asked`, and each
/// answer, moved into the document's coordinates, is the box of the cell in the run element
/// drawn there while `presented` draws its row, and `null` everywhere else.
pub(super) fn check_cells(
    judge: &mut Judge,
    reading: &Reading,
    presented: Option<&Presentation>,
    asked: &[(usize, usize)],
) {
    let rule = Rule::Cell;
    let read: Vec<(usize, usize)> = reading.cells.iter().map(|c| (c.row, c.col)).collect();
    if read != asked {
        judge.fail(
            rule,
            format!("the reading asked cell() for {read:?}, wants {asked:?}"),
        );
    }
    for cell in &reading.cells {
        let (row, col) = (cell.row, cell.col);
        let runs = presented.and_then(|p| p.lines.get(row));
        let answer = cell.answer.map(|b| Rect {
            top: b.top - reading.origin.top,
            bottom: b.top + b.height - reading.origin.top,
            left: b.left - reading.origin.left,
            right: b.left + b.width - reading.origin.left,
        });
        let Some(runs) = runs else {
            if let Some(answer) = answer {
                judge.fail(
                    rule,
                    format!(
                        "cell({row}, {col}) reads {answer:?}, wants null, as the page draws no \
                         row {row}"
                    ),
                );
            }
            continue;
        };
        let Some(want) = drawn_cell(reading, runs, row, col) else {
            judge.fail(
                rule,
                format!(
                    "cell({row}, {col}) reads {answer:?}, and the page drew no run element \
                     covering it to compare"
                ),
            );
            continue;
        };
        let same = answer.is_some_and(|a| {
            near(a.top, want.top)
                && near(a.bottom, want.bottom)
                && near(a.left, want.left)
                && near(a.right, want.right)
        });
        if !same {
            judge.fail(
                rule,
                format!(
                    "cell({row}, {col}) reads {answer:?} in the document, wants the box of its \
                     cell in the run drawn there, {want:?}"
                ),
            );
        }
    }
}

/// The box, in the document's coordinates, of the cell at `col` of row `row` as the page drew
/// it: the run element covering it, cut to that cell, with its row element's top and height.
fn drawn_cell(reading: &Reading, runs: &[Run], row: usize, col: usize) -> Option<Rect> {
    let index = runs
        .iter()
        .position(|run| run.col <= col && col < run.col + run.cells)?;
    let run = &runs[index];
    let line = reading
        .rows
        .as_ref()?
        .lines
        .iter()
        .find(|line| line.row == row as f64)?;
    let element = line.runs.get(index)?.rect;
    let width = (element.right - element.left) / run.cells as f64;
    let left = element.left + (col - run.col) as f64 * width;
    Some(Rect {
        top: line.rect.top,
        bottom: line.rect.bottom,
        left,
        right: left + width,
    })
}

/// `Slot`, after a present step: every displayed element or item whose top is at or below the
/// slot's bottom sits on the baseline grid.
pub(super) fn check_grid_below(judge: &mut Judge, reading: &Reading, slot: Rect) {
    let base = reading.baseline;
    if base <= 0.0 {
        return;
    }
    for tag in &reading.units {
        let Some(rect) = tag.rect else { continue };
        if !tag.displayed || !(tag.kind == "element" || tag.kind == "item") {
            continue;
        }
        if rect.top < slot.bottom - TOLERANCE_PX {
            continue;
        }
        let off = (rect.top - reading.body_top).rem_euclid(base);
        if off > TOLERANCE_PX && base - off > TOLERANCE_PX {
            judge.fail(
                Rule::Slot,
                format!(
                    "{} below the slot reads its top {}, {off} px off the {base} px grid from the \
                     body's top {}",
                    tag.name(),
                    rect.top,
                    reading.body_top
                ),
            );
        }
    }
}

/// `Rows`, while a presentation is in force: the rows' container, a row per line in the range,
/// line `k` at `data-row` `k` and its cell, each run at its column in its colours and
/// attributes, each row's strip as `strips` wants it, and the cursor at its cell, `width` px
/// wide. With `change`, a present step's changed line, every mutation it made is that row's.
pub(super) fn check_rows(
    judge: &mut Judge,
    reading: &Reading,
    p: &Presentation,
    width: f64,
    strips: Strips,
    change: Option<usize>,
) {
    let rule = Rule::Rows;
    let Some(rows) = &reading.rows else {
        judge.fail(
            rule,
            "the page reads no rows container, wants the presentation's rows".to_string(),
        );
        return;
    };
    let base = reading.line();
    let line_height = format!("{base}px");
    let size = reading.in_force().size.unwrap_or(&reading.code_face.size);
    for (what, read, want) in [
        (
            "font-family",
            rows.family.as_str(),
            reading.code_face.family.as_str(),
        ),
        ("font-size", &rows.size, size),
        ("line-height", &rows.line_height, &line_height),
        ("font-variant-ligatures", &rows.ligatures, "none"),
        ("font-kerning", &rows.kerning, "none"),
        ("white-space", &rows.white_space, "pre"),
        ("user-select", &rows.user_select, "none"),
    ] {
        if read != want {
            judge.fail(
                rule,
                format!("the rows' {what} reads {read:?}, wants {want:?}"),
            );
        }
    }
    let [slot] = reading.slots.as_slice() else {
        judge.fail(
            rule,
            format!(
                "{} slot(s) read, wants one to place the rows in",
                reading.slots.len()
            ),
        );
        return;
    };
    let slot = slot.rect;
    let anchor = f64::from(p.frame.anchor);
    // The page draws no row above the range, where `anchor + k` is below `0`.
    let skip = usize::try_from(-i64::from(p.frame.anchor)).unwrap_or(0);
    let drawn = p.lines.len().saturating_sub(skip);
    if rows.lines.len() != drawn {
        judge.fail(
            rule,
            format!(
                "{} row(s) read, wants one per line of the presentation in the range, {drawn}",
                rows.lines.len(),
            ),
        );
    }
    let place = Place {
        slot,
        width,
        anchor,
        strips,
    };
    for (k, runs) in p.lines.iter().enumerate().skip(skip) {
        match rows.lines.iter().find(|line| line.row == k as f64) {
            Some(line) => check_line(judge, reading, place, k, line, runs),
            None => judge.fail(rule, format!("no row reads data-row {k}, wants line {k}")),
        }
    }
    if let Some(cursor) = &p.cursor {
        match &rows.cursor {
            None => judge.fail(
                rule,
                "the page reads no cursor, wants the presentation's".to_string(),
            ),
            Some(read) => {
                let cell = Rect {
                    top: slot.top + (anchor + cursor.row as f64) * base,
                    bottom: slot.top + (anchor + cursor.row as f64 + 1.0) * base,
                    left: slot.left + cursor.col as f64 * width,
                    right: slot.left + (cursor.col as f64 + 1.0) * width,
                };
                check_cursor(judge, reading, cursor, p.focused, cell, read);
            }
        }
    } else if rows.cursor.is_some() {
        judge.fail(
            rule,
            "the page reads a cursor, wants none, as the presentation has none".to_string(),
        );
    }
    if let Some(k) = change {
        let want = format!("row {k}");
        if reading.mutated.is_empty() || reading.mutated.iter().any(|m| *m != want) {
            judge.fail(
                rule,
                format!(
                    "presenting the range again with line {k} changed mutated {:?}, wants only \
                     and at least once {want:?}",
                    reading.mutated
                ),
            );
        }
    }
}

/// `Rows` and `Cell` while the window is shown whole by `p`: the slot fixed over the viewport
/// draws a row per line of `p`, line `k` `k` cells below the viewport's top at the content
/// column's left edge, its text the line's runs' text and no strip, and each cell the reading
/// asked of a drawn row answers the box `col` cells of `width` px right of that edge and `row`
/// cells below the viewport's top.
pub(super) fn check_whole_rows(judge: &mut Judge, reading: &Reading, p: &Presentation, width: f64) {
    // `check_whole` fails a reading with no fixed slot.
    let Some(whole) = &reading.whole else {
        return;
    };
    let base = reading.line();
    let left = reading.column.left + reading.origin.left;
    if whole.rows.len() != p.lines.len() {
        judge.fail(
            Rule::Rows,
            format!(
                "{} row(s) read in the fixed slot, wants one per line of the presentation, {}",
                whole.rows.len(),
                p.lines.len()
            ),
        );
    }
    for (k, (row, runs)) in whole.rows.iter().zip(&p.lines).enumerate() {
        let text: String = runs.iter().map(|run| run.text.as_str()).collect();
        let top = k as f64 * base;
        if row.row != k as f64 || !near(row.top, top) || !near(row.left, left) || row.text != text {
            judge.fail(
                Rule::Rows,
                format!(
                    "the fixed slot's row #{k} reads data-row {} at ({}, {}) in the viewport with \
                     the text {:?}, wants row {k} at ({left}, {top}) with {text:?}",
                    row.row, row.left, row.top, row.text
                ),
            );
        }
        if row.strips > 0 {
            judge.fail(
                Rule::Rows,
                format!(
                    "the fixed slot's row #{k} reads {} strip(s), wants none, as the window shown \
                     whole draws none",
                    row.strips
                ),
            );
        }
    }
    for cell in reading.cells.iter().filter(|cell| cell.row < p.lines.len()) {
        let want = (left + cell.col as f64 * width, cell.row as f64 * base);
        let same = cell
            .answer
            .is_some_and(|b| near(b.left, want.0) && near(b.top, want.1));
        if !same {
            judge.fail(
                Rule::Cell,
                format!(
                    "cell({}, {}) reads {:?} while the window is shown whole, wants the left and \
                     top {want:?} in the viewport",
                    cell.row, cell.col, cell.answer
                ),
            );
        }
    }
}

/// `PageRules`, at a present step `present()` holds back: the rows read as in `previous`, the
/// reading before the step, each line's row, box and text, and the cursor's box.
pub(super) fn check_rows_kept(judge: &mut Judge, reading: &Reading, previous: &Reading) {
    let rule = Rule::PageRules;
    let (now, was) = match (&reading.rows, &previous.rows) {
        (None, None) => return,
        (Some(now), Some(was)) => (now, was),
        (now, was) => {
            judge.fail(
                rule,
                format!(
                    "the rows' container reads {}, wants {} as before the presentation held back",
                    if now.is_some() { "one" } else { "none" },
                    if was.is_some() { "one" } else { "none" }
                ),
            );
            return;
        }
    };
    let text = |line: &Line| -> String { line.runs.iter().map(|run| run.text.as_str()).collect() };
    let kept = now.lines.len() == was.lines.len()
        && now.lines.iter().zip(&was.lines).all(|(a, b)| {
            a.row == b.row && same_rect(Some(a.rect), Some(b.rect)) && text(a) == text(b)
        });
    if !kept {
        let rows = |rows: &Rows| -> Vec<(f64, String)> {
            rows.lines
                .iter()
                .map(|line| (line.row, text(line)))
                .collect()
        };
        judge.fail(
            rule,
            format!(
                "the rows read {:?}, wants those before the presentation held back, {:?}, each \
                 at its box",
                rows(now),
                rows(was)
            ),
        );
    }
    let cursor = |rows: &Rows| rows.cursor.as_ref().map(|c| c.rect);
    if !same_rect(cursor(now), cursor(was)) {
        judge.fail(
            rule,
            format!(
                "the cursor reads the box {:?}, wants its box before the presentation held back, \
                 {:?}",
                cursor(now),
                cursor(was)
            ),
        );
    }
}

/// Where a presentation's rows stand: the slot's box, the cell's width, the frame's anchor and
/// the strips its rows want.
#[derive(Clone, Copy)]
struct Place {
    slot: Rect,
    width: f64,
    anchor: f64,
    strips: Strips,
}

/// `Rows` for line `k`: its row at its cell, its runs at their columns as the presentation
/// draws them and its strip.
fn check_line(
    judge: &mut Judge,
    reading: &Reading,
    place: Place,
    k: usize,
    line: &Line,
    runs: &[Run],
) {
    let rule = Rule::Rows;
    let Place {
        slot,
        width,
        anchor,
        strips,
    } = place;
    let base = reading.line();
    let top = slot.top + (anchor + k as f64) * base;
    let tail = runs.last().and_then(|run| run.bg.as_deref());
    match strips {
        Strips::Unjudged => {}
        Strips::Unpainted => check_strip(judge, k, &line.strips, None, top, base),
        Strips::At(strip) => {
            let want = tail.map(|bg| (strip, bg));
            check_strip(judge, k, &line.strips, want, top, base);
        }
    }
    if line.row != k as f64
        || !eq(line.rect.top, top)
        || !eq(line.rect.bottom - line.rect.top, base)
    {
        judge.fail(
            rule,
            format!(
                "row #{k} reads data-row {} from {} to {}, wants row {k} from {top}, {base} px \
                 tall",
                line.row, line.rect.top, line.rect.bottom
            ),
        );
    }
    if line.runs.len() != runs.len() {
        judge.fail(
            rule,
            format!(
                "row {k} reads {} run(s), wants the presentation's {}",
                line.runs.len(),
                runs.len()
            ),
        );
    }
    for (read, run) in line.runs.iter().zip(runs) {
        let name = format!("row {k}'s run {:?} at column {}", run.text, run.col);
        let left = slot.left + run.col as f64 * width;
        let span = run.cells as f64 * width;
        let mut wrong: Vec<String> = Vec::new();
        if read.text != run.text {
            wrong.push(format!("text {:?}, wants {:?}", read.text, run.text));
        }
        if !near(read.rect.left, left) {
            wrong.push(format!("left {}, wants {left}", read.rect.left));
        }
        if !near(read.rect.right - read.rect.left, span) {
            wrong.push(format!(
                "width {}, wants {span}",
                read.rect.right - read.rect.left
            ));
        }
        let color = colour(run.fg.as_deref(), &reading.body_color);
        let background = colour(run.bg.as_deref(), TRANSPARENT);
        let weight = if run.bold { "700" } else { "400" };
        let style = if run.italic { "italic" } else { "normal" };
        for (what, got, want) in [
            ("colour", &read.color, color.as_str()),
            ("background", &read.background, background.as_str()),
            ("weight", &read.weight, weight),
            ("style", &read.style, style),
        ] {
            if got != want {
                wrong.push(format!("{what} {got:?}, wants {want:?}"));
            }
        }
        let decorations: Vec<&str> = read.decoration.split_whitespace().collect();
        let underlined = run.underline || run.undercurl;
        if decorations.contains(&"underline") != underlined
            || decorations.contains(&"line-through") != run.strikethrough
        {
            wrong.push(format!(
                "decoration {:?}, wants underline {underlined} and line-through {}",
                read.decoration, run.strikethrough
            ));
        }
        if (read.decoration_style == "wavy") != run.undercurl {
            wrong.push(format!(
                "decoration style {:?}, wants wavy {}",
                read.decoration_style, run.undercurl
            ));
        }
        let decoration_color = match (&run.sp, underlined) {
            (Some(sp), true) => colour(Some(sp), &read.color),
            _ => read.color.clone(),
        };
        if read.decoration_color != decoration_color {
            wrong.push(format!(
                "decoration colour {:?}, wants {decoration_color:?}",
                read.decoration_color
            ));
        }
        if !wrong.is_empty() {
            judge.fail(rule, format!("{name} reads {}", wrong.join("; ")));
        }
    }
}

/// `Rows` for line `k`'s strips, `strips`: with `want`, where the slot's strip stands and the
/// line's last run's `bg`, one, from that left edge and as wide, as tall as the row, which starts
/// at `top` and is `base` px tall, and in that `bg`; without it, none.
fn check_strip(
    judge: &mut Judge,
    k: usize,
    strips: &[StripReading],
    want: Option<(Strip, &str)>,
    top: f64,
    base: f64,
) {
    let rule = Rule::Rows;
    let (read, (strip, bg)) = match (strips, want) {
        ([], None) => return,
        ([read], Some(want)) => (read, want),
        _ => {
            let wants = if want.is_some() {
                "one, as its last run has a bg and the slot's first block paints a background"
            } else {
                "none, as its last run has no bg or the slot's first block paints no background"
            };
            judge.fail(
                rule,
                format!("row {k} reads {} strip(s), wants {wants}", strips.len()),
            );
            return;
        }
    };
    let mut wrong: Vec<String> = Vec::new();
    if !near(read.rect.left, strip.left) {
        wrong.push(format!(
            "left {}, wants the block's left edge {}",
            read.rect.left, strip.left
        ));
    }
    let span = read.rect.right - read.rect.left;
    if !near(span, strip.width) {
        wrong.push(format!(
            "width {span}, wants the block's left border and padding, {}",
            strip.width
        ));
    }
    if !eq(read.rect.top, top) || !eq(read.rect.bottom - read.rect.top, base) {
        wrong.push(format!(
            "from {} to {}, wants the row's, from {top}, {base} px tall",
            read.rect.top, read.rect.bottom
        ));
    }
    let background = colour(Some(bg), TRANSPARENT);
    if read.background != background {
        wrong.push(format!(
            "background {:?}, wants the last run's {background:?}",
            read.background
        ));
    }
    if !wrong.is_empty() {
        judge.fail(rule, format!("row {k}'s strip reads {}", wrong.join("; ")));
    }
}

/// `Rows` for the cursor: its box against `cell`, the box of its cell, by its shape and the
/// pane's focus, and its colours and text.
fn check_cursor(
    judge: &mut Judge,
    reading: &Reading,
    cursor: &PresentedCursor,
    focused: bool,
    cell: Rect,
    read: &CursorReading,
) {
    let fill = colour(cursor.fill.as_deref(), &reading.body_color);
    let glyph = colour(cursor.glyph.as_deref(), &reading.background);
    let (cell_w, cell_h) = (cell.right - cell.left, cell.bottom - cell.top);
    let share = f64::from(cursor.percentage) / 100.0;
    // A focused cursor draws no border, so its border colour is not judged.
    let (want, background, border, width, text, color) = if focused {
        match cursor.shape {
            CursorShape::Block => (
                cell,
                fill.as_str(),
                None,
                "0px",
                cursor.text.as_str(),
                Some(glyph.as_str()),
            ),
            CursorShape::Vertical => (
                Rect {
                    right: cell.left + cell_w * share,
                    ..cell
                },
                fill.as_str(),
                None,
                "0px",
                "",
                None,
            ),
            CursorShape::Horizontal => (
                Rect {
                    top: cell.bottom - cell_h * share,
                    ..cell
                },
                fill.as_str(),
                None,
                "0px",
                "",
                None,
            ),
        }
    } else {
        (cell, TRANSPARENT, Some(fill.as_str()), "1px", "", None)
    };
    let mut wrong: Vec<String> = Vec::new();
    let r = read.rect;
    if !near(r.left, want.left)
        || !near(r.right - r.left, want.right - want.left)
        || !near(r.top, want.top)
        || !near(r.bottom - r.top, want.bottom - want.top)
    {
        wrong.push(format!(
            "the box {r:?}, wants {want:?}, of its cell {cell:?} by its shape"
        ));
    }
    for (what, got, wanted) in [
        ("background", read.background.as_str(), Some(background)),
        ("border colour", &read.border_color, border),
        ("border width", &read.border_width, Some(width)),
        ("text", &read.text, Some(text)),
        ("colour", &read.color, color),
    ] {
        if let Some(wanted) = wanted.filter(|&wanted| got != wanted) {
            wrong.push(format!("{what} {got:?}, wants {wanted:?}"));
        }
    }
    if !wrong.is_empty() {
        judge.fail(
            Rule::Rows,
            format!(
                "the {:?} cursor at row {}, column {}, {} reads {}",
                cursor.shape,
                cursor.row,
                cursor.col,
                if focused { "focused" } else { "unfocused" },
                wrong.join("; ")
            ),
        );
    }
}
