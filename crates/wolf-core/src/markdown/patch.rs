//! The patch from one body of a source to a later one, which a page applies in place of a swap
//! of the whole body (specs/edit-in-place-page.md#the-patch): the runs of the older body's parts
//! that go, with the HTML of the newer body's parts that take their place, and the runs of the
//! parts it keeps whose lines moved.
//!
//! [`diff`] and [`patch`] are pure functions of the two bodies, so core keeps no state for them,
//! and they assume nothing of how many renders lie between the two.

use std::ops::Range;

use super::parts::PartTable;
use crate::PreviewBody;

/// The share of the newer body's HTML above which [`patch`] answers none, since replacing that
/// much of a page costs about what a swap of the whole body does
/// (notes/crates-wolf-core-src-markdown-decisions-parts.md#the-patch).
pub const SHARE: f64 = 0.75;

/// The most parts, on both sides together, that [`diff`] reads past the start of a change for
/// the next part it keeps; a change it finds none within is replaced to the end of the parts
/// that differ.
const LOOKAHEAD: usize = 32;

/// A position marker as `marker_span` writes it, up to its first line.
const MARKER: &[u8] = b"<span class=\"wolf-src\" id=\"wl-";

/// What follows a marker's column in its `id`, up to its second line.
const MARKER_LINE: &[u8] = b"\" data-line=\"";

/// What follows a marker's second line, up to its column.
const MARKER_COLUMN: &[u8] = b"\" data-col=\"";

/// What closes a marker after its column.
const MARKER_END: &[u8] = b"\"></span>";

/// The text before the first line of each form of a unit tag, with what follows its key.
const UNIT_FORMS: [(&[u8], &[u8]); 4] = [
    (b" data-wolf-unit=\"", b"\""),
    (b" data-wolf-unit-end=\"", b"\""),
    (b"<!--wolf-unit ", b"-->"),
    (b"<!--/wolf-unit ", b"-->"),
];

/// A run of the older body's parts that goes, and the HTML that takes its place.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Replace<'a> {
    /// The index of the run's first part in the older body, or the older body's count of parts
    /// for HTML that follows its last part.
    pub at: usize,
    /// The parts the run holds, `0` when [`Replace::html`] goes before part [`Replace::at`].
    pub count: usize,
    /// The HTML of the newer body's parts that take the run's place, `""` for none.
    pub html: &'a str,
}

/// A run of the older body's parts that the newer keeps, with every line in them moved by one
/// amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Move {
    /// The index of the run's first part in the older body.
    pub at: usize,
    /// The parts the run holds.
    pub count: usize,
    /// How far their lines moved, never `0`.
    pub by: i64,
}

/// The patch from an older body to a newer one, which [`patch`] writes as JSON.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Patch<'a> {
    /// The [`PreviewBody::version`] of the older body.
    pub from: u64,
    /// The [`PreviewBody::version`] of the newer body.
    pub to: u64,
    /// The older body's count of parts.
    pub parts: usize,
    /// Each run of the older body's parts that goes, in their order.
    pub replace: Vec<Replace<'a>>,
    /// Each run of the older body's kept parts whose lines moved, in their order.
    pub moves: Vec<Move>,
}

/// The patch from `older` to `newer` whatever its size, or `None` when either body carries no
/// parts table, one whose starts do not fit its body, or a key the other's does not carry.
#[must_use]
pub fn diff<'a>(older: &'a PreviewBody, newer: &'a PreviewBody) -> Option<Patch<'a>> {
    let old_table = older.parts.as_ref().as_ref()?;
    let new_table = newer.parts.as_ref().as_ref()?;
    if old_table.key != new_table.key {
        return None;
    }
    let key = old_table.key.as_str();
    let old = Parted::new(&older.body, old_table)?;
    let new = Parted::new(&newer.body, new_table)?;
    let (m, n) = (old.len(), new.len());
    let mut prefix = 0;
    while prefix < m.min(n) && old.part(prefix) == new.part(prefix) {
        prefix += 1;
    }
    // How far the lines of each kept part after the last change moved, from the last part back.
    let mut tail = Vec::new();
    while tail.len() < (m - prefix).min(n - prefix) {
        let back = tail.len() + 1;
        match moved(old.part(m - back), new.part(n - back), key) {
            Some(by) => tail.push(by),
            None => break,
        }
    }
    let (old_end, new_end) = (m - tail.len(), n - tail.len());
    let mut runs = Runs::default();
    let (mut i, mut j) = (prefix, prefix);
    while i < old_end || j < new_end {
        if i < old_end && j < new_end {
            if let Some(by) = moved(old.part(i), new.part(j), key) {
                runs.keep(i, by);
                i += 1;
                j += 1;
                continue;
            }
        }
        let found = (1..=LOOKAHEAD).find_map(|ahead| {
            (0..=ahead).find_map(|a| {
                let (x, y) = (i + a, j + ahead - a);
                if x < old_end && y < new_end {
                    moved(old.part(x), new.part(y), key).map(|by| (x, y, by))
                } else {
                    None
                }
            })
        });
        let Some((x, y, by)) = found else {
            runs.replace(i..old_end, j..new_end);
            break;
        };
        runs.replace(i..x, j..y);
        runs.keep(x, by);
        i = x + 1;
        j = y + 1;
    }
    for (back, &by) in tail.iter().enumerate().rev() {
        runs.keep(m - 1 - back, by);
    }
    let replace = runs
        .replaced
        .into_iter()
        .map(|(gone, taking)| Replace {
            at: gone.start,
            count: gone.len(),
            html: &new.html[new.start(taking.start)..new.start(taking.end)],
        })
        .collect();
    Some(Patch {
        from: older.version,
        to: newer.version,
        parts: m,
        replace,
        moves: runs.moves,
    })
}

/// [`diff`]'s patch from `older` to `newer` as the JSON string a front-end hands the page, or
/// `None` where [`diff`] answers none and where the HTML of its runs is more than [`SHARE`] of
/// the newer body's.
#[must_use]
pub fn patch(older: &PreviewBody, newer: &PreviewBody) -> Option<String> {
    let patch = diff(older, newer)?;
    let held: usize = patch.replace.iter().map(|run| run.html.len()).sum();
    if held as f64 > SHARE * newer.body.len() as f64 {
        return None;
    }
    serde_json::to_string(&patch).ok()
}

/// A body's HTML read through its parts table.
struct Parted<'a> {
    html: &'a str,
    starts: &'a [usize],
}

impl<'a> Parted<'a> {
    /// `html` read through `table`, or `None` when its starts do not rise or one does not fall
    /// on a character of `html`.
    fn new(html: &'a str, table: &'a PartTable) -> Option<Self> {
        let rising = table.starts.windows(2).all(|pair| pair[0] < pair[1]);
        let inside = table.starts.iter().all(|&at| html.is_char_boundary(at));
        (rising && inside).then_some(Self {
            html,
            starts: &table.starts,
        })
    }

    /// The count of parts.
    fn len(&self) -> usize {
        self.starts.len()
    }

    /// Where part `index` starts, or the body's end past the last part.
    fn start(&self, index: usize) -> usize {
        self.starts.get(index).copied().unwrap_or(self.html.len())
    }

    /// Part `index`, from its start tag to the next part's, or to the body's end.
    fn part(&self, index: usize) -> &'a str {
        &self.html[self.start(index)..self.start(index + 1)]
    }
}

/// The runs [`diff`] finds, in the older body's order.
#[derive(Default)]
struct Runs {
    /// Each run of older parts that goes, with the run of newer parts that takes its place.
    replaced: Vec<(Range<usize>, Range<usize>)>,
    moves: Vec<Move>,
}

impl Runs {
    /// Keeps older part `at` with its lines moved `by`.
    fn keep(&mut self, at: usize, by: i64) {
        if by == 0 {
            return;
        }
        match self.moves.last_mut() {
            Some(last) if last.at + last.count == at && last.by == by => last.count += 1,
            _ => self.moves.push(Move { at, count: 1, by }),
        }
    }

    /// Replaces the older parts `gone` with the newer parts `taking`, unless both are empty.
    fn replace(&mut self, gone: Range<usize>, taking: Range<usize>) {
        if !gone.is_empty() || !taking.is_empty() {
            self.replaced.push((gone, taking));
        }
    }
}

/// How far the lines of `new` stand from those of `old`, two parts' text, when `new` is `old`
/// with every line [`Sites`] finds in it moved by that one amount and written as core writes
/// it, or `None`.
fn moved(old: &str, new: &str, key: &str) -> Option<i64> {
    if old == new {
        return Some(0);
    }
    let mut by = None;
    let (mut at_old, mut at_new) = (0, 0);
    for site in Sites::new(old, key) {
        let (old, new) = (old.as_bytes(), new.as_bytes());
        let literal = &old[at_old..site.start];
        if !new.get(at_new..)?.starts_with(literal) {
            return None;
        }
        at_new += literal.len();
        let line = run(new, at_new).filter(|line| new[line.start] != b'0')?;
        let step = number(&new[line.clone()])? - number(&old[site.clone()])?;
        if *by.get_or_insert(step) != step {
            return None;
        }
        at_new = line.end;
        at_old = site.end;
    }
    (old.as_bytes()[at_old..] == new.as_bytes()[at_new..]).then(|| by.unwrap_or(0))
}

/// The non-empty run of ASCII digits at byte `at` of `s`.
fn run(s: &[u8], at: usize) -> Option<Range<usize>> {
    let count = s
        .get(at..)?
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    (count > 0).then_some(at..at + count)
}

/// Where `text` ends when it stands at byte `at` of `s`.
fn past(s: &[u8], at: usize, text: &[u8]) -> Option<usize> {
    s.get(at..)?.starts_with(text).then_some(at + text.len())
}

/// The number `digits` writes in decimal, or `None` past an `i64`.
fn number(digits: &[u8]) -> Option<i64> {
    std::str::from_utf8(digits).ok()?.parse().ok()
}

/// Each line core writes in a body's text, as the byte range of its digits, in order: the line
/// of a position marker's `id` and its `data-line`, and the first and the last line of each unit
/// tag that carries the body's key (specs/markdown-stylesheet.md#unit-tags).
struct Sites<'a> {
    text: &'a str,
    html: &'a [u8],
    key: &'a [u8],
    at: usize,
    /// The second line of the marker or the tag whose first line was yielded last.
    pending: Option<Range<usize>>,
}

impl<'a> Sites<'a> {
    fn new(text: &'a str, key: &'a str) -> Self {
        Self {
            text,
            html: text.as_bytes(),
            key: key.as_bytes(),
            at: 0,
            pending: None,
        }
    }

    /// The lines of the marker whose `wl-` starts at byte `w`, and where the marker ends.
    fn marker(&self, w: usize) -> Option<(Range<usize>, Range<usize>, usize)> {
        let html = self.html;
        past(html, w, b"wl-")?;
        let open = (w + 3).checked_sub(MARKER.len())?;
        let line = run(html, past(html, open, MARKER)?)?;
        let col = run(html, past(html, line.end, b"-")?)?;
        let again = run(html, past(html, col.end, MARKER_LINE)?)?;
        let end_col = run(html, past(html, again.end, MARKER_COLUMN)?)?;
        let end = past(html, end_col.end, MARKER_END)?;
        Some((line, again, end))
    }

    /// The first and the last line of the unit tag whose `wolf-unit` starts at byte `w`.
    fn unit(&self, w: usize) -> Option<(Range<usize>, Range<usize>)> {
        let html = self.html;
        past(html, w, b"wolf-unit")?;
        UNIT_FORMS.iter().find_map(|&(head, tail)| {
            let open = w.checked_sub(head.iter().position(|&b| b == b'w')?)?;
            let first = run(html, past(html, open, head)?)?;
            let last = run(html, past(html, first.end, b"-")?)?;
            let key = past(html, past(html, last.end, b" ")?, self.key)?;
            past(html, key, tail)?;
            Some((first, last))
        })
    }
}

impl Iterator for Sites<'_> {
    type Item = Range<usize>;

    fn next(&mut self) -> Option<Range<usize>> {
        if let Some(site) = self.pending.take() {
            return Some(site);
        }
        // Every form holds a `w` just before its first line: the `wl-` of a marker's `id`, or the
        // `wolf-unit` of a tag.
        while let Some(found) = self.text.get(self.at..)?.find('w') {
            let w = self.at + found;
            self.at = w + 1;
            if let Some((line, again, end)) = self.marker(w) {
                self.at = end;
                self.pending = Some(again);
                return Some(line);
            }
            if let Some((first, last)) = self.unit(w) {
                self.at = last.end;
                self.pending = Some(last);
                return Some(first);
            }
        }
        None
    }
}
