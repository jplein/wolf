//! The projection of a body: which stretches of each unit's rendered text come from which bytes of
//! the source, so that a range of the source maps to the text of the page that shows it, and back
//! (specs/edit-in-place-page.md#the-projection).
//!
//! [`super::render_body_with_raw`] builds a [`Projection`] from the events of the render that
//! builds the body and its unit table, so the three never disagree, and from the text core holds
//! for each raw-markup block, lined up with the block's source by content, the rest mapping from
//! no byte (specs/raw-markup-text.md#lining-up). [`Projection::to_page`]
//! maps source ranges to [`PageRange`]s, [`Projection::to_points`] maps each that covers no
//! rendered text to a [`PagePoint`], [`Projection::to_source`] maps an offset of a unit's rendered
//! text back to a [`SourcePosition`], and [`paint_string`] writes the string the page logic's
//! `paint()` takes, which [`search_paint`] answers for a window's search matches: an `in_place`
//! window's through its frame's projection, and a preview window's, those of its scratch,
//! through its source's text map. Every offset into rendered text counts UTF-8 bytes.

use std::fmt::Write as _;
use std::ops::Range;

use super::preview_text::TextRange;
use super::Unit;
use crate::render::{PreviewBody, Snapshot};

/// The name of the set of search matches in a [`paint_string`], and of the highlight the page
/// paints them under.
pub const SEARCH_SET: &str = "wolf-search";

/// The name of the set of a preview's current match in a [`paint_string`], after
/// [`SEARCH_SET`], and of the highlight the page paints it under
/// (specs/preview-navigation.md#the-current-match).
pub const CUR_SEARCH_SET: &str = "wolf-cur-search";

/// A range of the source: a 1-based line and a start and an end byte offset from that line's
/// first byte, the end past the line's end for a range that runs on into later lines. On the
/// wire it is a `[line, start, end]` triple.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "SourceRangeWire", into = "SourceRangeWire")]
pub struct SourceRange {
    /// The 1-based line the offsets count from.
    pub line: u32,
    /// The offset of the range's first byte from the line's first byte.
    pub start: u32,
    /// The offset of the byte past the range's last from the line's first byte.
    pub end: u32,
}

/// A [`SourceRange`] on the wire, as `[line, start, end]`.
type SourceRangeWire = (u32, u32, u32);

impl From<SourceRangeWire> for SourceRange {
    fn from((line, start, end): SourceRangeWire) -> Self {
        SourceRange { line, start, end }
    }
}

impl From<SourceRange> for SourceRangeWire {
    fn from(r: SourceRange) -> Self {
        (r.line, r.start, r.end)
    }
}

/// A range of a unit's rendered text: the unit, by the first and last line its tags name, and the
/// offsets of its first byte and past its last into that unit's rendered text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRange {
    /// The unit's first line, 1-based.
    pub first: u32,
    /// The unit's last line, 1-based and inclusive.
    pub last: u32,
    /// The offset of the range's first byte into the unit's rendered text.
    pub start: u32,
    /// The offset past the range's last byte into the unit's rendered text.
    pub end: u32,
}

/// Where a source range that covers no rendered text stands in a unit's rendered text, as
/// specs/edit-in-place-page.md#mapping says: the unit and the offset, and the unit that holds the
/// range's source, which is another when that unit has no rendered text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PagePoint {
    /// The first line of the unit the point lies in, 1-based.
    pub first: u32,
    /// The last line of the unit the point lies in, 1-based and inclusive.
    pub last: u32,
    /// The offset of the point into that unit's rendered text.
    pub offset: u32,
    /// The first line of the unit that holds the range's source, 1-based.
    pub source_first: u32,
    /// The last line of the unit that holds the range's source, 1-based and inclusive.
    pub source_last: u32,
}

/// Which end of a range an offset given to [`Projection::to_source`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// A range's start: the offset maps to the byte of the character after it.
    Start,
    /// A range's end: the offset maps to the byte past the character before it.
    End,
}

/// A position in the source: a 1-based line and a 0-based byte column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourcePosition {
    /// The 1-based line.
    pub line: u32,
    /// The byte offset from the line's first byte.
    pub col: u32,
}

/// The map from a body's source to the rendered text of its units, as
/// specs/edit-in-place-page.md#mapping says.
///
/// The default projection holds no line, so it maps every range to nothing: what a body read
/// from a field map with no projection carries.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Projection {
    /// The byte offset of each line's first byte, for the lines Neovim counts.
    lines: Vec<u32>,
    /// The stretches of rendered text, in document order, so in source order and unit order.
    stretches: Vec<Stretch>,
    /// The units of the raw-markup blocks core asks a page about, in order
    /// (specs/raw-markup-text.md#the-question).
    #[serde(default)]
    pending: Vec<u32>,
    /// The runs of rendered text that map from no byte, in document order: a raw-markup block's
    /// text that did not line up with its source (specs/raw-markup-text.md#lining-up).
    #[serde(default)]
    unmapped: Vec<Unmapped>,
}

/// A run of a unit's rendered text that maps from no byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "UnmappedWire", into = "UnmappedWire")]
struct Unmapped {
    /// The unit's index in the body's unit table.
    unit: u32,
    /// The run's offset into the unit's rendered text.
    at: u32,
    /// The run's length.
    len: u32,
}

/// An [`Unmapped`] on the wire, as `[unit, at, len]`.
type UnmappedWire = (u32, u32, u32);

impl From<UnmappedWire> for Unmapped {
    fn from((unit, at, len): UnmappedWire) -> Self {
        Unmapped { unit, at, len }
    }
}

impl From<Unmapped> for UnmappedWire {
    fn from(u: Unmapped) -> Self {
        (u.unit, u.at, u.len)
    }
}

/// One stretch of a unit's rendered text and the source bytes it comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "StretchWire", into = "StretchWire")]
struct Stretch {
    /// The unit's index in the body's unit table.
    unit: u32,
    /// The stretch's offset into the unit's rendered text.
    at: u32,
    /// The stretch's length in the unit's rendered text.
    len: u32,
    /// The first source byte the stretch comes from.
    start: u32,
    /// The byte past the last source byte the stretch comes from; `start` for a stretch that
    /// renders from no byte.
    end: u32,
    /// Whether the stretch maps byte for byte, rather than as a whole.
    exact: bool,
}

/// A [`Stretch`] on the wire, as `[unit, at, len, start, end, exact]`, which keeps a long body's
/// projection a fraction of a map per stretch.
type StretchWire = (u32, u32, u32, u32, u32, bool);

impl From<StretchWire> for Stretch {
    fn from((unit, at, len, start, end, exact): StretchWire) -> Self {
        Stretch {
            unit,
            at,
            len,
            start,
            end,
            exact,
        }
    }
}

impl From<Stretch> for StretchWire {
    fn from(s: Stretch) -> Self {
        (s.unit, s.at, s.len, s.start, s.end, s.exact)
    }
}

/// `value` as a `u32`, saturated.
fn narrow(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

impl Projection {
    /// Maps each of `ranges` against the body whose unit table is `units`, in order, to a page
    /// range for each unit whose rendered text it covers, in unit order: from the least offset it
    /// covers to the greatest. A range covers a stretch's bytes it overlaps, all of a stretch that
    /// maps as a whole, and a stretch that renders from no byte only when it runs across that
    /// stretch's point. A range on a line past the source, or one that covers no rendered text,
    /// maps to nothing.
    #[must_use]
    pub fn to_page(&self, units: &[Unit], ranges: &[SourceRange]) -> Vec<PageRange> {
        let mut pages = Vec::new();
        for range in ranges {
            let Some(&base) = range
                .line
                .checked_sub(1)
                .and_then(|index| self.lines.get(index as usize))
            else {
                continue;
            };
            let a = u64::from(base) + u64::from(range.start);
            let b = u64::from(base) + u64::from(range.end);
            // Stretches are disjoint and in source order, so those it covers are consecutive.
            let first = self.stretches.partition_point(|s| u64::from(s.end) <= a);
            let mut covered: Vec<(u32, u32, u32)> = Vec::new();
            for s in self.stretches[first..]
                .iter()
                .take_while(|s| u64::from(s.start) < b)
            {
                if !(a < u64::from(s.end) && b > u64::from(s.start)) {
                    continue;
                }
                let (lo, hi) = if s.exact {
                    let from = a.max(u64::from(s.start)) - u64::from(s.start);
                    let to = b.min(u64::from(s.end)) - u64::from(s.start);
                    (s.at + narrow(from as usize), s.at + narrow(to as usize))
                } else {
                    (s.at, s.at + s.len)
                };
                if lo >= hi {
                    continue;
                }
                match covered.last_mut() {
                    Some((unit, from, to)) if *unit == s.unit => {
                        *from = (*from).min(lo);
                        *to = (*to).max(hi);
                    }
                    _ => covered.push((s.unit, lo, hi)),
                }
            }
            for (unit, start, end) in covered {
                if let Some(u) = units.get(unit as usize) {
                    pages.push(PageRange {
                        first: u.first_line,
                        last: u.last_line,
                        start,
                        end,
                    });
                }
            }
        }
        pages
    }

    /// Maps each of `ranges` that covers no rendered text, as [`Projection::to_page`] judges it,
    /// to the point where its text would stand, in order: in the unit of `units` that holds its
    /// line, before the first rendered text after it, or after the last when none follows, by the
    /// text that maps from source bytes. A unit whose rendered text maps from no byte at all puts
    /// the point at its start. In a unit with no rendered text the point is the start of the next
    /// unit that has some, or the end of the last one when none follows. A range on a line past
    /// the source or past the unit table, one that covers rendered text, and every range of a body
    /// with none maps to nothing.
    #[must_use]
    pub fn to_points(&self, units: &[Unit], ranges: &[SourceRange]) -> Vec<PagePoint> {
        let mut points = Vec::new();
        for range in ranges {
            let Some(&base) = range
                .line
                .checked_sub(1)
                .and_then(|index| self.lines.get(index as usize))
            else {
                continue;
            };
            let a = u64::from(base) + u64::from(range.start);
            let b = u64::from(base) + u64::from(range.end);
            let first = self.stretches.partition_point(|s| u64::from(s.end) <= a);
            let covers = self.stretches[first..]
                .iter()
                .take_while(|s| u64::from(s.start) < b)
                .any(|s| a < u64::from(s.end) && b > u64::from(s.start));
            if covers {
                continue;
            }
            let held = units.partition_point(|u| u.last_line < range.line);
            let Some(holder) = units.get(held).filter(|u| u.first_line <= range.line) else {
                continue;
            };
            let unit = narrow(held);
            let from = self.stretches.partition_point(|s| s.unit < unit);
            let own = &self.stretches[from..];
            let own = &own[..own.partition_point(|s| s.unit == unit)];
            let runs = self.unmapped.partition_point(|r| r.unit < unit);
            let (at, offset) = if let Some(tail) = own.last() {
                let after = own.partition_point(|s| u64::from(s.end) <= a);
                (unit, own.get(after).map_or(tail.at + tail.len, |s| s.at))
            } else if self.unmapped.get(runs).is_some_and(|r| r.unit == unit) {
                (unit, 0)
            } else if let Some(next) = self.first_text(from, runs) {
                next
            } else if let Some(last) = self.last_text() {
                last
            } else {
                continue;
            };
            if let Some(point) = units.get(at as usize) {
                points.push(PagePoint {
                    first: point.first_line,
                    last: point.last_line,
                    offset,
                    source_first: holder.first_line,
                    source_last: holder.last_line,
                });
            }
        }
        points
    }

    /// The units of the raw-markup blocks core asks a page about, in order: those with no text
    /// core holds, but a block of HTML comments and white space alone
    /// (specs/raw-markup-text.md#the-question).
    #[must_use]
    pub fn pending(&self) -> &[u32] {
        &self.pending
    }

    /// The start of the first unit with rendered text from the stretch at `stretch` and the
    /// unmapped run at `run` on, as `(unit, offset)`, or `None` past both.
    fn first_text(&self, stretch: usize, run: usize) -> Option<(u32, u32)> {
        let s = self.stretches.get(stretch).map(|s| (s.unit, s.at));
        let r = self.unmapped.get(run).map(|r| (r.unit, r.at));
        match (s, r) {
            (Some(s), Some(r)) if s.0 == r.0 => Some((s.0, s.1.min(r.1))),
            (Some(s), Some(r)) => Some(s.min(r)),
            (s, r) => s.or(r),
        }
    }

    /// The end of the last unit with rendered text, as `(unit, offset)`: the greater of its last
    /// stretch's end and its unmapped runs' ends, or `None` for a body with no rendered text.
    fn last_text(&self) -> Option<(u32, u32)> {
        let s = self.stretches.last().map(|s| (s.unit, s.at + s.len));
        let r = self.unmapped.last().map(|r| r.unit).map(|unit| {
            let end = self
                .unmapped
                .iter()
                .filter(|run| run.unit == unit)
                .map(|run| run.at + run.len)
                .max()
                .unwrap_or(0);
            (unit, end)
        });
        match (s, r) {
            (Some(s), Some(r)) if s.0 == r.0 => Some((s.0, s.1.max(r.1))),
            (Some(s), Some(r)) => Some(s.max(r)),
            (s, r) => s.or(r),
        }
    }

    /// Maps `offset` into the rendered text of the unit of `units` whose lines are `first` to
    /// `last` back to a source position, as `side` of a range, or `None` when no unit has those
    /// lines.
    ///
    /// A range's start maps to the byte of the character after the offset and its end to the byte
    /// past the character before it; text that maps as a whole maps to its first byte and past its
    /// last. An offset with no character after it maps to the end of the unit's text, one with
    /// none before it to its start, and every offset of a unit with no rendered text to its first
    /// line's first byte.
    #[must_use]
    pub fn to_source(
        &self,
        units: &[Unit],
        first: u32,
        last: u32,
        offset: u32,
        side: Side,
    ) -> Option<SourcePosition> {
        let index = units
            .iter()
            .position(|u| u.first_line == first && u.last_line == last)?;
        let unit = narrow(index);
        let from = self.stretches.partition_point(|s| s.unit < unit);
        let to = from + self.stretches[from..].partition_point(|s| s.unit == unit);
        let own = &self.stretches[from..to];
        let (Some(head), Some(tail)) = (own.first(), own.last()) else {
            return Some(SourcePosition {
                line: first,
                col: 0,
            });
        };
        let byte = match side {
            Side::Start => match own.iter().find(|s| offset < s.at + s.len) {
                Some(s) if offset >= s.at && s.exact => s.start + (offset - s.at),
                Some(s) => s.start,
                None => tail.end,
            },
            Side::End => match own.iter().rev().find(|s| offset > s.at) {
                Some(s) if offset <= s.at + s.len && s.exact => s.start + (offset - s.at),
                Some(s) => s.end,
                None => head.start,
            },
        };
        Some(self.position(byte))
    }

    /// Byte `byte` of the source as the last line that starts at or before it and its offset from
    /// that line's first byte.
    fn position(&self, byte: u32) -> SourcePosition {
        let index = self
            .lines
            .partition_point(|&start| start <= byte)
            .saturating_sub(1);
        let start = self.lines.get(index).copied().unwrap_or(0);
        SourcePosition {
            line: narrow(index + 1),
            col: byte - start.min(byte),
        }
    }
}

/// One set of the string [`paint_string`] writes: the name the page paints it under, its page
/// ranges, and the points of its source ranges that cover no rendered text.
#[derive(Clone, Copy, Debug)]
pub struct PaintSet<'a> {
    /// The highlight's name.
    pub name: &'a str,
    /// The page ranges the page paints.
    pub ranges: &'a [PageRange],
    /// The points the page marks.
    pub points: &'a [PagePoint],
}

/// The string the page logic's `paint(s)` takes (specs/edit-in-place-page.md#painting): body
/// `version`'s sets, in order, as `{"version":v,"sets":[…]}` with no spaces, each set as
/// `{"name":n,"ranges":[…],"points":[…]}`, a range as `[first,last,start,end]` and a point as
/// `[first,last,offset,source_first,source_last]`, in the order [`PageRange`] and [`PagePoint`]
/// name their fields.
#[must_use]
pub fn paint_string(version: u64, sets: &[PaintSet<'_>]) -> String {
    let mut out = format!("{{\"version\":{version},\"sets\":[");
    for (index, set) in sets.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let name = serde_json::Value::from(set.name);
        let _ = write!(out, "{{\"name\":{name},\"ranges\":[");
        for (k, r) in set.ranges.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            let _ = write!(out, "[{},{},{},{}]", r.first, r.last, r.start, r.end);
        }
        out.push_str("],\"points\":[");
        for (k, p) in set.points.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            let (from, to) = (p.source_first, p.source_last);
            let _ = write!(out, "[{},{},{},{from},{to}]", p.first, p.last, p.offset);
        }
        out.push_str("]}");
    }
    out.push_str("]}");
    out
}

/// The string the page logic's `paint()` takes for window `win`'s page
/// (specs/page-search.md#search-matches).
///
/// For an `in_place` window, its buffer's search matches mapped through the projection of the
/// body its frame names, with the point of each that covers no rendered text, in [`SEARCH_SET`];
/// `None` while the window has no frame, and while its buffer's matches hold a match and are at
/// another tick than that body.
///
/// For a preview window, [`preview_matches`]' matches in [`SEARCH_SET`] and its current match
/// in [`CUR_SEARCH_SET`], neither with a point (specs/preview-navigation.md#the-matches); `None`
/// when [`preview_matches`] answers none.
#[must_use]
pub fn search_paint(snap: &Snapshot, win: i64) -> Option<String> {
    if snap.previews.contains_key(&win) {
        let found = preview_matches(snap, win)?;
        let sets = [
            PaintSet {
                name: SEARCH_SET,
                ranges: &found.pages,
                points: &[],
            },
            PaintSet {
                name: CUR_SEARCH_SET,
                ranges: found.current.as_slice(),
                points: &[],
            },
        ];
        return Some(paint_string(found.body.version, &sets));
    }
    let (frame, body) = snap.in_place_frame(win)?;
    let found = snap.search_matches.get(&frame.source_bufnr);
    let ranges: &[SourceRange] = found.map_or(&[], |m| &m.ranges);
    if let Some(found) = found {
        if !ranges.is_empty() && found.tick != body.tick {
            return None;
        }
    }
    let pages = body.projection.to_page(&body.units, ranges);
    let points = body.projection.to_points(&body.units, ranges);
    let set = PaintSet {
        name: SEARCH_SET,
        ranges: &pages,
        points: &points,
    };
    Some(paint_string(body.version, &[set]))
}

/// A preview window's search matches on its page, as [`preview_matches`] answers them.
pub(crate) struct PreviewMatches<'a> {
    /// The newest body of the window's source, whose page the ranges are of.
    pub(crate) body: &'a PreviewBody,
    /// The page ranges of the scratch's matches, in the list's order.
    pub(crate) pages: Vec<PageRange>,
    /// The page range of the current match, `None` for none.
    pub(crate) current: Option<PageRange>,
}

/// Preview window `win`'s scratch's search matches mapped through the text map of its source's
/// newest body, with its current match (specs/preview-navigation.md#the-matches). `None` when
/// `snap` holds no preview in the window or no body of its source, and while the scratch's list
/// holds a match and core's last write of the scratch did not leave it at the list's tick with
/// that body's text. A scratch with no list has no match.
///
/// The current match is found only in the window [`Snapshot::active_win`] names, from its
/// [`Pager`](crate::render::Pager) of the same scratch: while a search line holds the window,
/// the match on the cursor's line that ends at its column, and otherwise the one that holds it
/// (specs/preview-navigation.md#the-current-match).
pub(crate) fn preview_matches(snap: &Snapshot, win: i64) -> Option<PreviewMatches<'_>> {
    let preview = snap.previews.get(&win)?;
    let body = snap.preview_bodies.get(&preview.source_bufnr)?;
    let scratch = preview.scratch_bufnr;
    let found = snap.search_matches.get(&scratch);
    let ranges: &[SourceRange] = found.map_or(&[], |m| &m.ranges);
    if let Some(found) = found.filter(|_| !ranges.is_empty()) {
        let written = snap.scratch_writes.get(&preview.source_bufnr)?;
        if written.scratch_bufnr != scratch
            || written.tick != found.tick
            || written.version != body.version
        {
            return None;
        }
    }
    let to_page = |range: &SourceRange| TextRange {
        line: range.line,
        start: range.start,
        end: range.end,
    };
    let texts: Vec<TextRange> = ranges.iter().map(to_page).collect();
    let pages = body.text_map.to_page(&body.units, &texts);
    let pager = snap
        .pagers
        .get(&win)
        .filter(|pager| snap.active_win == Some(win) && pager.scratch_bufnr == scratch);
    let current = pager
        .and_then(|pager| {
            ranges.iter().find(|range| {
                range.line == pager.line
                    && if pager.search.is_some() {
                        range.end == pager.col
                    } else {
                        range.start <= pager.col && pager.col < range.end
                    }
            })
        })
        .and_then(|range| {
            body.text_map
                .to_page(&body.units, &[to_page(range)])
                .first()
                .copied()
        });
    Some(PreviewMatches {
        body,
        pages,
        current,
    })
}

/// The projection [`super::render_body_with_raw`]'s render fills, one stretch at a time in
/// document order.
pub(super) struct Builder {
    lines: Vec<u32>,
    stretches: Vec<Stretch>,
    unmapped: Vec<Unmapped>,
    /// The length of each unit's rendered text so far.
    lens: Vec<u32>,
}

impl Builder {
    /// A builder for `source`, whose unit table holds `units` units.
    pub(super) fn new(source: &str, units: usize) -> Self {
        let mut lines = vec![0];
        let bytes = source.as_bytes();
        for (at, &byte) in bytes.iter().enumerate() {
            if byte == b'\n' && at + 1 < bytes.len() {
                lines.push(narrow(at + 1));
            }
        }
        Builder {
            lines,
            stretches: Vec::new(),
            unmapped: Vec::new(),
            lens: vec![0; units],
        }
    }

    /// Records rendered text of unit `unit` that is the source's bytes `source`, byte for byte.
    pub(super) fn exact(&mut self, unit: usize, source: Range<usize>) {
        let len = source.len();
        self.push(unit, source, len, true);
    }

    /// Records `len` bytes of rendered text of unit `unit` that the source's bytes `source` render
    /// as a whole, or from no byte when `source` is empty.
    pub(super) fn whole(&mut self, unit: usize, source: Range<usize>, len: usize) {
        self.push(unit, source, len, false);
    }

    /// Records `len` bytes of rendered text of unit `unit` that map from no byte, so that no
    /// source range covers them: a raw-markup block's text that did not line up.
    pub(super) fn unmapped(&mut self, unit: usize, len: usize) {
        let Some(at) = self.lens.get_mut(unit) else {
            return;
        };
        if len == 0 {
            return;
        }
        let run = Unmapped {
            unit: narrow(unit),
            at: *at,
            len: narrow(len),
        };
        *at = at.saturating_add(run.len);
        match self.unmapped.last_mut() {
            Some(last) if last.unit == run.unit && last.at + last.len == run.at => {
                last.len += run.len;
            }
            _ => self.unmapped.push(run),
        }
    }

    fn push(&mut self, unit: usize, source: Range<usize>, len: usize, exact: bool) {
        let Some(at) = self.lens.get_mut(unit) else {
            return;
        };
        if len == 0 {
            return;
        }
        let stretch = Stretch {
            unit: narrow(unit),
            at: *at,
            len: narrow(len),
            start: narrow(source.start),
            end: narrow(source.end),
            exact,
        };
        *at = at.saturating_add(stretch.len);
        if let Some(last) = self.stretches.last_mut() {
            let follows = last.exact
                && exact
                && last.unit == stretch.unit
                && last.end == stretch.start
                && last.at + last.len == stretch.at;
            if follows {
                last.len += stretch.len;
                last.end = stretch.end;
                return;
            }
        }
        self.stretches.push(stretch);
    }

    /// The projection the recorded stretches and runs make, with `pending` the units of the
    /// raw-markup blocks core asks a page about.
    pub(super) fn finish(self, pending: Vec<u32>) -> Projection {
        Projection {
            lines: self.lines,
            stretches: self.stretches,
            pending,
            unmapped: self.unmapped,
        }
    }
}
