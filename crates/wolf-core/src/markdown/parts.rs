//! The parts of a rendered body: [`super::render_body`] writes each top-level block, with the
//! position markers flushed before it, into a part, an [`ELEMENT`] element whose start tag carries
//! [`unit_key`], so that a block that gets shorter, is hidden or is replaced lays out its own part
//! and not every block below it, as specs/markdown-stylesheet.md#parts specifies.
//!
//! [`cuts`] decides from a parse of its own where the parts start: at each top-level block whose
//! first leaf starts a unit after the first, while [`Markup`] reads nothing of the document's raw
//! markup before it as open. [`PartWriter`] writes the parts' tags into the render's events,
//! [`PartSink`] records in a [`PartTable`] where each lands in the body, and [`without_parts`]
//! takes them out of a rendered body again, for the tests and the checks.

use std::collections::VecDeque;
use std::fmt;
use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::{unit_key, LeafWalk, UnitWalk, WalkStep};

/// The element of a part.
pub const ELEMENT: &str = "wolf-part";

/// The attribute of a part's start tag that carries the page's [`unit_key`].
pub const KEY_ATTRIBUTE: &str = "data-wolf-part";

/// The class of the first part that holds an element, which the first-block edge rule selects.
pub const FIRST_CLASS: &str = "wolf-first-part";

/// The class of the last part that holds an element, which the last-block edge rules select.
pub const LAST_CLASS: &str = "wolf-last-part";

/// A part's end tag.
const END_TAG: &str = "</wolf-part>";

/// Elements whose tags the parser reads in ways of its own, and the part's own element: after a
/// tag of one, no part ends.
const DENIED: &[&str] = &[
    "body",
    "form",
    "frame",
    "frameset",
    "head",
    "html",
    "math",
    "noscript",
    "optgroup",
    "option",
    "plaintext",
    "script",
    "select",
    "svg",
    "template",
    ELEMENT,
];

/// Elements with no end tag.
const VOID: &[&str] = &[
    "area", "base", "basefont", "bgsound", "br", "col", "embed", "hr", "image", "img", "input",
    "keygen", "link", "meta", "param", "source", "track", "wbr",
];

/// Elements whose text runs to their end tag, which must follow in the same markup.
const RAW_TEXT: &[&str] = &[
    "iframe", "noembed", "noframes", "style", "textarea", "title", "xmp",
];

/// Elements whose end tag closes every element they hold.
const CLOSES_INNER: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "button",
    "caption",
    "center",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "header",
    "hgroup",
    "li",
    "listing",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "pre",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "ul",
];

/// Elements whose end tag the parser implies at the end tag of an element that holds them.
const IMPLIED: &[&str] = &[
    "dd", "dt", "li", "p", "rb", "rp", "rt", "rtc", "tbody", "td", "tfoot", "th", "thead", "tr",
];

/// The start tag of a part, with [`FIRST_CLASS`] when `first` and [`LAST_CLASS`] when `last`.
fn start_tag(first: bool, last: bool) -> String {
    let classes: Vec<&str> = [(first, FIRST_CLASS), (last, LAST_CLASS)]
        .into_iter()
        .filter_map(|(on, class)| on.then_some(class))
        .collect();
    let class = if classes.is_empty() {
        String::new()
    } else {
        format!(" class=\"{}\"", classes.join(" "))
    };
    format!("<{ELEMENT}{class} {KEY_ATTRIBUTE}=\"{}\">", unit_key())
}

/// `html`, a body or a page that core rendered, with its parts' tags taken out, which is how it
/// renders with no part: for the tests and the checks alone. It takes out each start tag of a
/// part, which carries [`unit_key`], the end tag before each, and the end tag that ends the body;
/// the part tags a document writes, which carry no key, stay.
#[must_use]
pub fn without_parts(html: &str) -> String {
    let starts = [(true, false), (true, true), (false, false), (false, true)]
        .map(|(first, last)| start_tag(first, last));
    let opening = format!("<{ELEMENT}");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(&opening) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(start) = starts.iter().find(|start| rest.starts_with(start.as_str())) else {
            out.push_str(&opening);
            rest = &rest[opening.len()..];
            continue;
        };
        if out.ends_with(END_TAG) {
            out.truncate(out.len() - END_TAG.len());
        }
        rest = &rest[start.len()..];
    }
    out.push_str(rest);
    for after in ["", "</body></html>"] {
        if let Some(kept) = out.strip_suffix(&format!("{END_TAG}{after}")) {
            return format!("{kept}{after}");
        }
    }
    out
}

/// Where a body's parts stand in it, which the render records as it writes them and
/// [`super::patch::diff`] reads (specs/edit-in-place-page.md#the-patch).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PartTable {
    /// The key the body's tags carry, [`unit_key`] of the process that rendered it.
    pub key: String,
    /// The byte offset in the body of each part's start tag, in order. A part runs to the next
    /// part's start tag, and the last to the body's end.
    pub starts: Vec<usize>,
}

/// The writer the render's HTML goes through, which records where each start tag of a part
/// lands. `pulldown_cmark::html` writes an `Event::Html` in one call, so each tag [`PartWriter`]
/// writes arrives whole, alone or after the end tag of the part before.
pub(super) struct PartSink<'b> {
    out: &'b mut String,
    /// The end of every start tag of a part, which carries the key.
    keyed: String,
    starts: Vec<usize>,
}

impl<'b> PartSink<'b> {
    /// A writer that appends to `out`.
    pub(super) fn new(out: &'b mut String) -> Self {
        Self {
            out,
            keyed: format!(" {KEY_ATTRIBUTE}=\"{}\">", unit_key()),
            starts: Vec::new(),
        }
    }

    /// The table of the parts written so far.
    pub(super) fn table(self) -> PartTable {
        PartTable {
            key: unit_key().to_owned(),
            starts: self.starts,
        }
    }
}

impl fmt::Write for PartSink<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let tag = s.strip_prefix(END_TAG).unwrap_or(s);
        if tag.starts_with('<') && tag[1..].starts_with(ELEMENT) && tag.ends_with(&self.keyed) {
            self.starts.push(self.out.len() + s.len() - tag.len());
        }
        self.out.push_str(s);
        Ok(())
    }
}

/// Where a body's parts start and which take the edge rules' classes, which [`cuts`] decides
/// before the render and [`PartWriter`] writes.
pub(super) struct Cuts {
    /// For each top-level block, in document order, whether a part starts at it. The first part
    /// starts before the first block, which never starts one.
    starts: Vec<bool>,
    /// The index of the first part that holds an element, or 0 when none does.
    first: usize,
    /// The index of the last part that holds an element, or of the last part when none does.
    last: usize,
    /// Whether nothing of the document's markup is open at the body's end, so that the last part
    /// takes its end tag.
    closes: bool,
}

impl Cuts {
    /// The start tag of the part at `index`, in the body's order, with [`FIRST_CLASS`] when it is
    /// the first part that holds an element and [`LAST_CLASS`] when it is the last.
    fn start_tag(&self, index: usize) -> String {
        start_tag(index == self.first, index == self.last)
    }

    /// What follows the render's markup: the last part's end tag, or nothing when the body's end
    /// is the part's.
    pub(super) fn closing(&self) -> &'static str {
        if self.closes {
            END_TAG
        } else {
            ""
        }
    }
}

/// Where the parts of `source`'s body start, from a parse of `source` with `options` and the
/// leaves of `walk`, its [`super::unit_walk`]: at each top-level block whose first leaf starts a
/// unit after the first, while [`Markup`] reads nothing of the raw markup before it as open.
///
/// A part holds an element unless each top-level block in it is a raw-markup block whose markup
/// holds no start tag, such as one of comments alone (specs/markdown-stylesheet.md#parts).
pub(super) fn cuts(source: &str, options: Options, walk: &UnitWalk) -> Cuts {
    let mut units = walk.leaves.iter().map(|&(_, unit)| unit);
    let mut leaves = LeafWalk::default();
    let mut markup = Markup::default();
    let mut starts: Vec<bool> = Vec::new();
    let mut depth = 0_usize;
    // The unit of the latest leaf, whether the block being read has had a leaf yet, and whether
    // the markup before that block is closed.
    let mut latest: Option<usize> = None;
    let mut led = false;
    let mut closed = false;
    // For each top-level block, whether it holds an element, and the text of the top-level
    // raw-markup block being read, which decides that at the block's end.
    let mut elements: Vec<bool> = Vec::new();
    let mut html: Option<String> = None;
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        if depth == 0 && matches!(event, Event::Start(_) | Event::Rule) {
            starts.push(false);
            elements.push(!matches!(event, Event::Start(Tag::HtmlBlock)));
            led = false;
            closed = markup.is_closed();
        }
        match &event {
            Event::Start(Tag::HtmlBlock) if depth == 0 => html = Some(String::new()),
            Event::Html(text) => {
                if let Some(open) = html.as_mut() {
                    open.push_str(text);
                }
            }
            Event::End(TagEnd::HtmlBlock) if depth == 1 => {
                if let (Some(element), Some(text)) = (elements.last_mut(), html.take()) {
                    *element = holds_start_tag(&text);
                }
            }
            _ => {}
        }
        if let WalkStep::Leaf(..) = leaves.step(&event, &range) {
            let unit = units.next();
            if !led {
                led = true;
                if let (Some(start), Some(unit), Some(before)) = (starts.last_mut(), unit, latest) {
                    *start = closed && unit > before;
                }
            }
            latest = unit.or(latest);
        }
        markup.read(&event);
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    // The part each top-level block stands in, and the parts of those that hold an element.
    let parts: Vec<usize> = starts
        .iter()
        .scan(0, |part, &start| {
            *part += usize::from(start);
            Some(*part)
        })
        .collect();
    let holding: Vec<usize> = parts
        .iter()
        .zip(&elements)
        .filter_map(|(&part, &element)| element.then_some(part))
        .collect();
    Cuts {
        first: holding.first().copied().unwrap_or(0),
        last: holding.last().or(parts.last()).copied().unwrap_or(0),
        starts,
        closes: markup.is_closed(),
    }
}

/// Whether `html`, the text of a raw-markup block, holds a start tag, one left unterminated
/// included.
fn holds_start_tag(html: &str) -> bool {
    let mut at = 0;
    while let Some(lt) = html.get(at..).and_then(|rest| rest.find('<')) {
        let start = at + lt;
        let Some((token, len)) = token(&html[start..]) else {
            return html[start + 1..].starts_with(|c: char| c.is_ascii_alphabetic());
        };
        if matches!(token, Token::Start(_)) {
            return true;
        }
        at = start + len;
    }
    false
}

/// An iterator adapter over [`super::UnitBounds`]' events that writes the first part's start tag
/// before the first event, and before each top-level block at which its [`Cuts`] starts a part
/// the end tag of the part before and the start tag of the next, each as an `Event::Html`.
///
/// It runs before [`super::MarkerInjector`], which flushes a block's markers at the block's
/// `Start`, so that they follow the part's start tag, and after [`super::UnitBounds`], whose
/// [`LeafWalk`] would read the tags as a run of inline content.
pub(super) struct PartWriter<'p, 'a, I> {
    inner: I,
    cuts: &'p Cuts,
    /// Whether the first part's start tag is written.
    opened: bool,
    /// The depth of the tags the events are inside, 0 between top-level blocks.
    depth: usize,
    /// The index of the next top-level block.
    block: usize,
    /// The index of the part being written.
    part: usize,
    /// Buffered events to yield before pulling the next inner event.
    pending: VecDeque<(Event<'a>, Range<usize>)>,
}

impl<'p, 'a, I> PartWriter<'p, 'a, I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    pub(super) fn new(inner: I, cuts: &'p Cuts) -> Self {
        Self {
            inner,
            cuts,
            opened: false,
            depth: 0,
            block: 0,
            part: 0,
            pending: VecDeque::new(),
        }
    }
}

impl<'a, I> Iterator for PartWriter<'_, 'a, I>
where
    I: Iterator<Item = (Event<'a>, Range<usize>)>,
{
    type Item = (Event<'a>, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(buffered) = self.pending.pop_front() {
            return Some(buffered);
        }
        let (event, range) = self.inner.next()?;
        let at = range.start..range.start;
        if !self.opened {
            self.opened = true;
            let first = self.cuts.start_tag(0);
            self.pending
                .push_back((Event::Html(first.into()), at.clone()));
        }
        if self.depth == 0 && matches!(event, Event::Start(_) | Event::Rule) {
            if self
                .cuts
                .starts
                .get(self.block)
                .copied()
                .unwrap_or_default()
            {
                self.part += 1;
                let boundary = format!("{END_TAG}{}", self.cuts.start_tag(self.part));
                self.pending.push_back((Event::Html(boundary.into()), at));
            }
            self.block += 1;
        }
        match event {
            Event::Start(_) => self.depth += 1,
            Event::End(_) => self.depth = self.depth.saturating_sub(1),
            _ => {}
        }
        self.pending.push_back((event, range));
        self.pending.pop_front()
    }
}

/// What [`cuts`] reads of the HTML parser's open elements from a source's events: those the
/// render writes and those a document's raw markup opens, in a raw-markup block or inline, and
/// whether that markup did what this cannot follow, after which no part ends
/// (specs/markdown-stylesheet.md#a-documents-own-markup).
#[derive(Default)]
struct Markup {
    /// The open elements, innermost last: `None` for one the render writes, and the lowercase
    /// name of one the document's markup opened.
    open: Vec<Option<String>>,
    /// Whether the markup did what this cannot follow.
    lost: bool,
    /// The depth of images the events are inside, whose text the writer turns into an attribute.
    images: usize,
    /// The text of the raw-markup block being read, which is read whole at its end.
    block: Option<String>,
}

impl Markup {
    /// Whether nothing of the document's markup is open or lost, so that a part may end.
    fn is_closed(&self) -> bool {
        !self.lost && self.open.is_empty()
    }

    /// Reads the next event of the source's parse.
    fn read(&mut self, event: &Event<'_>) {
        if self.lost {
            return;
        }
        match event {
            Event::Start(Tag::Image { .. }) => self.images += 1,
            Event::End(TagEnd::Image) => self.images = self.images.saturating_sub(1),
            _ if self.images > 0 => {}
            Event::Start(Tag::HtmlBlock) => self.block = Some(String::new()),
            Event::Html(html) => match self.block.as_mut() {
                Some(block) => block.push_str(html),
                None => self.markup(html),
            },
            Event::End(TagEnd::HtmlBlock) => {
                let block = self.block.take().unwrap_or_default();
                self.markup(&block);
            }
            Event::InlineHtml(html) => self.markup(html),
            Event::Start(_) => self.open.push(None),
            Event::End(_) => self.end(),
            _ => {}
        }
    }

    /// Closes the element the render wrote last. An element of the document's markup left open
    /// inside it is closed by an end tag the parser implies, or rebuilt after it, which this
    /// cannot follow.
    fn end(&mut self) {
        if self.open.pop() != Some(None) {
            self.lost = true;
        }
    }

    /// Reads `html`, one raw-markup block or one inline tag of the document's, which must leave
    /// the tokenizer between tags.
    fn markup(&mut self, html: &str) {
        let mut at = 0;
        while let Some(lt) = html.get(at..).and_then(|rest| rest.find('<')) {
            let start = at + lt;
            let Some((token, len)) = token(&html[start..]) else {
                self.lost = true;
                return;
            };
            at = start + len;
            match token {
                Token::Text | Token::Comment => {}
                Token::Start(name) if DENIED.contains(&name.as_str()) => self.lost = true,
                Token::Start(name) if VOID.contains(&name.as_str()) => {}
                Token::Start(name) if RAW_TEXT.contains(&name.as_str()) => {
                    match raw_text_end(&html[at..], &name) {
                        Some(len) => at += len,
                        None => self.lost = true,
                    }
                }
                Token::Start(name) => self.open.push(Some(name)),
                Token::End(name) => self.close(&name),
            }
            if self.lost {
                return;
            }
        }
    }

    /// Closes the element `name` that an end tag of the document's markup names: the innermost
    /// open element when its markup opened it, or, for an element whose end tag closes what it
    /// holds, one that holds no element but those whose end tag the parser implies.
    fn close(&mut self, name: &str) {
        let Some(at) = self
            .open
            .iter()
            .rposition(|open| open.as_deref() == Some(name))
        else {
            self.lost = true;
            return;
        };
        let implied = self.open[at + 1..].iter().all(|open| {
            open.as_deref()
                .is_some_and(|inner| IMPLIED.contains(&inner))
        });
        if at + 1 == self.open.len() || (CLOSES_INNER.contains(&name) && implied) {
            self.open.truncate(at);
        } else {
            self.lost = true;
        }
    }
}

/// A token of the HTML tokenizer that starts at a `<`.
enum Token {
    /// A `<` that starts no tag, which is text.
    Text,
    /// A comment, a doctype or a bogus comment.
    Comment,
    /// A start tag, by its element's lowercase name.
    Start(String),
    /// An end tag, by its element's lowercase name.
    End(String),
}

/// The token at the start of `s`, which starts with `<`, and its length in bytes, as the HTML
/// tokenizer reads it in its data state, or `None` when `s` ends inside it.
fn token(s: &str) -> Option<(Token, usize)> {
    let after = |from: usize, needle: &str| {
        s.get(from..)
            .and_then(|rest| rest.find(needle))
            .map(|at| from + at + needle.len())
    };
    let bytes = s.as_bytes();
    match bytes.get(1).copied() {
        Some(b'!') if s[2..].starts_with("--") => {
            // `<!-->` and `<!--->` are whole comments; any other ends at `-->` or `--!>`.
            if s[4..].starts_with('>') {
                Some((Token::Comment, 5))
            } else if s[4..].starts_with("->") {
                Some((Token::Comment, 6))
            } else {
                let end = [after(4, "-->"), after(4, "--!>")]
                    .into_iter()
                    .flatten()
                    .min()?;
                Some((Token::Comment, end))
            }
        }
        Some(b'!' | b'?') => Some((Token::Comment, after(2, ">")?)),
        Some(b'/') => match bytes.get(2).copied() {
            Some(c) if c.is_ascii_alphabetic() => {
                let (name, len) = tag(s, 2)?;
                Some((Token::End(name), len))
            }
            Some(b'>') => Some((Token::Comment, 3)),
            Some(_) => Some((Token::Comment, after(2, ">")?)),
            None => None,
        },
        Some(c) if c.is_ascii_alphabetic() => {
            let (name, len) = tag(s, 1)?;
            Some((Token::Start(name), len))
        }
        _ => Some((Token::Text, 1)),
    }
}

/// The lowercase name of the tag whose name starts at byte `from` of `s`, and the tag's length
/// through its `>`, its attributes read as the tokenizer reads them, a quoted value whole, or
/// `None` when `s` ends inside it.
fn tag(s: &str, from: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    let space = |at: usize| matches!(bytes.get(at), Some(b'\t' | b'\n' | b'\x0c' | b'\r' | b' '));
    let ends_name = |at: usize| space(at) || matches!(bytes.get(at), Some(b'/' | b'>'));
    let mut at = from;
    while at < bytes.len() && !ends_name(at) {
        at += 1;
    }
    let name = s[from..at].to_ascii_lowercase();
    loop {
        while space(at) || bytes.get(at) == Some(&b'/') {
            at += 1;
        }
        if *bytes.get(at)? == b'>' {
            return Some((name, at + 1));
        }
        // An attribute's name, and its value when an `=` follows it.
        at += 1;
        while at < bytes.len() && !ends_name(at) && bytes[at] != b'=' {
            at += 1;
        }
        while space(at) {
            at += 1;
        }
        if bytes.get(at) != Some(&b'=') {
            continue;
        }
        at += 1;
        while space(at) {
            at += 1;
        }
        match *bytes.get(at)? {
            quote @ (b'"' | b'\'') => at += s[at + 1..].find(char::from(quote))? + 2,
            b'>' => {}
            _ => {
                while at < bytes.len() && !space(at) && bytes[at] != b'>' {
                    at += 1;
                }
            }
        }
    }
}

/// The length of the text of a raw-text element `name` at the start of `s`, through its end
/// tag's `>`, or `None` when `s` holds no end tag of it.
fn raw_text_end(s: &str, name: &str) -> Option<usize> {
    let lower = s.to_ascii_lowercase();
    let needle = format!("</{name}");
    let mut from = 0;
    loop {
        let at = from + lower.get(from..)?.find(&needle)?;
        let next = lower.as_bytes().get(at + needle.len());
        if matches!(
            next,
            Some(b'\t' | b'\n' | b'\x0c' | b'\r' | b' ' | b'/' | b'>')
        ) {
            let (_, len) = tag(&s[at..], 2)?;
            return Some(at + len);
        }
        from = at + 1;
    }
}
