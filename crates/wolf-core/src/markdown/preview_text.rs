//! A preview's text: the lines a preview pane's scratch buffer holds, the rendered text of its
//! page, and the map from those lines to the page (specs/preview-navigation.md).
//!
//! [`super::render_body_with_projection`] builds a [`PreviewText`] from the same events and the
//! same lengths it records in the body's [`super::projection::Projection`], so a line's offset into
//! its unit's rendered text holds while the projection's do. [`TextMap::to_page`] maps ranges of
//! the text to [`PageRange`]s and [`TextMap::from_page`] a position of the page back to one of the
//! text, [`TextMap::line_of`] answers the line a unit's text starts at and [`TextMap::unit_of`]
//! the unit a line belongs to. [`line_change`] answers the run of lines a
//! write of a new text over an old one replaces. Every offset counts UTF-8 bytes.

use super::projection::PageRange;
use super::Unit;

/// A preview's text and its map, as specs/preview-navigation.md#the-text gives them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewText {
    /// The scratch's lines: one empty line for a text with no line, as Neovim holds an empty
    /// buffer.
    pub lines: Vec<String>,
    /// The map from [`lines`](Self::lines) to the page, which holds no line for a text with none.
    pub map: TextMap,
}

/// The map from a preview's text to its page, as specs/preview-navigation.md#the-map says: for
/// each line of the text, its unit, the run of that unit's rendered text the line shows, and
/// whether the line's end is the line feed of that text after the run.
///
/// The default map holds no line, so it maps every range to nothing: what a body read from a
/// field map with no text map carries.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TextMap {
    /// Each line of the text, in order.
    lines: Vec<TextLine>,
}

/// One line of a preview's text, as a run of its unit's rendered text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "TextLineWire", into = "TextLineWire")]
struct TextLine {
    /// The unit's index in the body's unit table.
    unit: u32,
    /// The offset of the line's first byte into the unit's rendered text, or of the line end an
    /// empty line of code stands at.
    at: u32,
    /// The line's length.
    len: u32,
    /// Whether the line's end is the line feed of the unit's rendered text after the run, as
    /// after a hard break and each line of a code block.
    feed: bool,
}

/// A [`TextLine`] on the wire, as `[unit, at, len, feed]`.
type TextLineWire = (u32, u32, u32, bool);

impl From<TextLineWire> for TextLine {
    fn from((unit, at, len, feed): TextLineWire) -> Self {
        TextLine {
            unit,
            at,
            len,
            feed,
        }
    }
}

impl From<TextLine> for TextLineWire {
    fn from(l: TextLine) -> Self {
        (l.unit, l.at, l.len, l.feed)
    }
}

/// A range of a preview's text: a 1-based line and a start and an end byte offset from that
/// line's first byte, the end past the line's end for a range that runs on into later lines,
/// each line end one byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRange {
    /// The 1-based line the offsets count from.
    pub line: u32,
    /// The offset of the range's first byte from the line's first byte.
    pub start: u32,
    /// The offset of the byte past the range's last from the line's first byte.
    pub end: u32,
}

/// `value` as a `u32`, saturated.
fn narrow(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

impl TextMap {
    /// Maps each of `ranges` against the body whose unit table is `units`, in order, to a page
    /// range for each line of the text whose bytes it covers, each line end one byte, in line
    /// order: the line's unit, and the line's offset into that unit's rendered text plus the
    /// offsets of the bytes it covers. A line's end covers the line feed after its run where the
    /// unit's rendered text holds one, and nothing elsewhere. A range on no line of the text, or
    /// that covers no byte of a line that the page holds, maps to nothing there.
    #[must_use]
    pub fn to_page(&self, units: &[Unit], ranges: &[TextRange]) -> Vec<PageRange> {
        let mut pages = Vec::new();
        for range in ranges {
            let Some(first) = range.line.checked_sub(1) else {
                continue;
            };
            let (a, b) = (u64::from(range.start), u64::from(range.end));
            // The offset of the line's first byte from the range's line's first byte.
            let mut base = 0u64;
            for line in self.lines.iter().skip(first as usize) {
                if base >= b {
                    break;
                }
                let span = u64::from(line.len) + 1;
                // The bytes of the line the page holds, its end only where that is a line feed.
                let held = u64::from(line.len) + u64::from(line.feed);
                let from = a.max(base) - base;
                let to = b.min(base + held) - base;
                if from < to {
                    if let Some(unit) = units.get(line.unit as usize) {
                        pages.push(PageRange {
                            first: unit.first_line,
                            last: unit.last_line,
                            start: line.at.saturating_add(narrow(from as usize)),
                            end: line.at.saturating_add(narrow(to as usize)),
                        });
                    }
                }
                base += span;
            }
        }
        pages
    }

    /// The 1-based first line of the text whose unit is the unit of `units` from source line
    /// `first` to `last`, or `None` for a unit with no line or no such unit.
    #[must_use]
    pub fn line_of(&self, units: &[Unit], first: u32, last: u32) -> Option<u32> {
        let unit = units
            .iter()
            .position(|u| u.first_line == first && u.last_line == last)?;
        let unit = narrow(unit);
        // Lines stand in unit order.
        let at = self.lines.partition_point(|line| line.unit < unit);
        let line = self.lines.get(at)?;
        (line.unit == unit).then(|| narrow(at + 1))
    }

    /// The position of the text, as a 1-based line and a byte offset from its first byte, that
    /// byte `offset` of the rendered text of the unit of `units` from source line `first` to
    /// `last` maps to, as specs/preview-navigation.md#the-view says: in a line's run, its end
    /// included, that line at the offset's distance from the run's start; else the start of the
    /// first line after it, or the end of the text's last line when none follows. `None` for a
    /// unit `units` lacks and for a map with no line.
    #[must_use]
    pub fn from_page(
        &self,
        units: &[Unit],
        first: u32,
        last: u32,
        offset: u32,
    ) -> Option<(u32, u32)> {
        let unit = units
            .iter()
            .position(|u| u.first_line == first && u.last_line == last)?;
        let unit = narrow(unit);
        let tail = self.lines.last()?;
        // Lines stand in unit order.
        let from = self.lines.partition_point(|line| line.unit < unit);
        for (i, line) in self.lines.iter().enumerate().skip(from) {
            let at = narrow(i + 1);
            if line.unit != unit || offset < line.at {
                return Some((at, 0));
            }
            if offset <= line.at.saturating_add(line.len) {
                return Some((at, offset - line.at));
            }
        }
        Some((narrow(self.lines.len()), tail.len))
    }

    /// The unit of `units` that 1-based `line` of the text belongs to, `None` past the text.
    #[must_use]
    pub fn unit_of(&self, units: &[Unit], line: u32) -> Option<Unit> {
        let index = line.checked_sub(1)?;
        let entry = self.lines.get(index as usize)?;
        units.get(entry.unit as usize).copied()
    }
}

/// A write of a new text over an old one: `old[first..last]` is replaced by `lines`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineChange {
    /// The 0-based first line the write replaces.
    pub first: usize,
    /// The 0-based line past the last the write replaces.
    pub last: usize,
    /// The lines written in their place.
    pub lines: Vec<String>,
}

/// The run of lines that takes `old` to `new`, from the first line that differs to the last, or
/// `None` for equal texts. The common suffix is bounded so it never overlaps the common prefix in
/// either text.
#[must_use]
pub fn line_change(old: &[String], new: &[String]) -> Option<LineChange> {
    if old == new {
        return None;
    }
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    Some(LineChange {
        first: prefix,
        last: old.len() - suffix,
        lines: new[prefix..new.len() - suffix].to_vec(),
    })
}

/// The line being built: its unit, its offset into that unit's rendered text and its text.
struct Pending {
    unit: usize,
    at: u32,
    text: String,
}

/// The preview text [`super::render_body_with_projection`]'s render fills, one stretch at a time
/// in document order, from the same calls and lengths as its [`super::projection::Builder`].
pub(super) struct Builder {
    lines: Vec<String>,
    map: Vec<TextLine>,
    /// The length of each unit's rendered text so far.
    lens: Vec<u32>,
    /// Whether the walk is inside a code block, whose line ends end lines.
    code: bool,
    pending: Option<Pending>,
}

impl Builder {
    /// A builder for a source whose unit table holds `units` units.
    pub(super) fn new(units: usize) -> Self {
        Builder {
            lines: Vec::new(),
            map: Vec::new(),
            lens: vec![0; units],
            code: false,
            pending: None,
        }
    }

    /// Ends the current line, at the start of a block.
    pub(super) fn block(&mut self) {
        self.flush();
    }

    /// Ends the current line and enters a code block, or leaves one when `inside` is false.
    pub(super) fn code(&mut self, inside: bool) {
        self.flush();
        self.code = inside;
    }

    /// Records `text` as rendered text of `unit`: in a code block each `\n` ends a line, and
    /// elsewhere it reads as a space.
    pub(super) fn text(&mut self, unit: usize, text: &str) {
        if unit >= self.lens.len() || text.is_empty() {
            return;
        }
        let mut pieces = text.split('\n');
        if let Some(piece) = pieces.next() {
            self.append(unit, piece);
        }
        for piece in pieces {
            if self.code {
                self.end_code_line(unit);
            } else {
                self.append(unit, " ");
            }
            self.append(unit, piece);
        }
    }

    /// Records a soft break of `unit`, which reads as a space.
    pub(super) fn soft_break(&mut self, unit: usize) {
        if unit < self.lens.len() {
            self.append(unit, " ");
        }
    }

    /// Records a hard break of `unit`: its one byte of rendered text ends the line, as the line
    /// feed after the line's run when the line is `unit`'s.
    pub(super) fn hard_break(&mut self, unit: usize) {
        if unit >= self.lens.len() {
            return;
        }
        if let Some(line) = self.pending.take() {
            let feed = line.unit == unit;
            self.push(line, feed);
        }
        self.skip(unit, 1);
    }

    /// Records `len` bytes of rendered text of `unit` that no line shows.
    pub(super) fn skip(&mut self, unit: usize, len: usize) {
        if let Some(at) = self.lens.get_mut(unit) {
            *at = at.saturating_add(narrow(len));
        }
    }

    /// The text and map the recorded calls make.
    pub(super) fn finish(mut self) -> PreviewText {
        self.flush();
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        PreviewText {
            lines: self.lines,
            map: TextMap { lines: self.map },
        }
    }

    /// Appends `piece` of `unit`'s rendered text to the current line, which it starts, or which
    /// it ends first when the line is another unit's.
    fn append(&mut self, unit: usize, piece: &str) {
        if piece.is_empty() {
            return;
        }
        if self.pending.as_ref().is_some_and(|line| line.unit != unit) {
            self.flush();
        }
        let at = self.lens[unit];
        self.pending
            .get_or_insert_with(|| Pending {
                unit,
                at,
                text: String::new(),
            })
            .text
            .push_str(piece);
        self.lens[unit] = at.saturating_add(narrow(piece.len()));
    }

    /// Ends a line of code at a `\n` of `unit`, an empty line included, and passes over the `\n`.
    fn end_code_line(&mut self, unit: usize) {
        if self.pending.as_ref().is_some_and(|line| line.unit != unit) {
            self.flush();
        }
        let line = self.pending.take().unwrap_or(Pending {
            unit,
            at: self.lens[unit],
            text: String::new(),
        });
        self.push(line, true);
        self.skip(unit, 1);
    }

    /// Ends the current line, if it has a byte, at no line feed.
    fn flush(&mut self) {
        if let Some(line) = self.pending.take() {
            self.push(line, false);
        }
    }

    /// Ends `line`, whose end is the line feed after its run when `feed` holds.
    fn push(&mut self, line: Pending, feed: bool) {
        self.map.push(TextLine {
            unit: narrow(line.unit),
            at: line.at,
            len: narrow(line.text.len()),
            feed,
        });
        self.lines.push(line.text);
    }
}
