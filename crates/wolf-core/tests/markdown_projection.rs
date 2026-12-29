//! Tests of `wolf_core::markdown::projection`, the map a body carries from ranges of its source
//! to the rendered text of its page and back (specs/edit-in-place-page.md#the-projection), and of
//! `wolf_core::markdown::preview_text`, a preview scratch's text and its map to that page
//! (specs/preview-navigation.md).
//!
//! Each test reads a unit's rendered text from the body's HTML alone, through [`unit_texts`],
//! which applies the spec's definition, and never from the projection or the map under test, so
//! an offset either gives is judged against the characters the page counts.
//!
//! PJ1 runs over seeded documents beside `markdown_units.rs`'s partition test, with
//! pulldown-cmark's own events as the oracle; PJ2 maps named cases; PJ3 pins the string the page
//! takes, and IP3 that string with a scroll command; PJ4 maps a footnote reference; PJ5 maps
//! named carets back to the source, as a click on the page does; PJ6 maps named ranges that
//! cover no rendered text to their points, PJ7 a partly hidden range to none, and PJ8 two hidden
//! ranges at one point to it twice.
//!
//! PJ9 pins a preview's text for the fixtures under `testdata/preview-text/`, whose lines are
//! the rendered text a web view read off each block of their pages; PJ10 maps every line of
//! those fixtures and of PJ1's documents, each character of it, its end, the line with its end
//! and the range from it into the next line onto the page; PJ11 asks the map for each unit's
//! first line and each line's unit; PJ12 diffs two texts as a write does; PJ13 maps each
//! character's place on the page and each line feed back to its line and column.
//!
//! `paint.markdown`, the page's paint fixture, paints a range over a footnote reference on both
//! engines, on the grid specs/markdown-stylesheet.md#superscript-leading keeps.
//!
//! Pure: no Neovim and no web view.
//!
//! | ID | Test |
//! | --- | --- |
//! | PJ1 | [`generated_runs_project_onto_their_rendered_text`] |
//! | PJ2 | [`named_ranges_map_to_the_text_they_cover`] |
//! | PJ3 | [`the_paint_string_is_the_specs_json`] |
//! | PJ4 | [`a_footnote_reference_maps_as_its_whole_number`] |
//! | PJ5 | [`named_positions_map_beside_their_text`] |
//! | PJ6 | [`hidden_ranges_map_to_where_their_text_would_stand`] |
//! | PJ7 | [`a_partly_hidden_range_maps_to_no_point`] |
//! | PJ8 | [`hidden_ranges_at_one_point_each_map_to_it`] |
//! | PJ9 | [`a_previews_text_holds_each_block_as_its_page_shows_it`] |
//! | PJ10 | [`each_line_of_a_previews_text_covers_its_text_on_the_page`] |
//! | PJ11 | [`a_unit_answers_the_line_its_text_starts_at`] |
//! | PJ12 | [`a_line_change_spans_the_lines_from_the_first_that_differs_to_the_last`] |
//! | PJ13 | [`a_page_position_maps_back_to_its_line_and_column`] |

use std::collections::HashMap;
use std::io::Write as _;
use std::ops::Range;
use std::panic::{catch_unwind, AssertUnwindSafe};

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use wolf_core::markdown::preview_text::{line_change, TextRange};
use wolf_core::markdown::projection::{
    paint_string, PagePoint, PageRange, PaintSet, Side, SourcePosition, SourceRange, SEARCH_SET,
};
use wolf_core::markdown::{
    code_blocks, markdown_options, render_body_with_projection, BlockHighlight, HighlightSpan,
    HighlightStyle, RenderedBody, Unit,
};

/// The rendered text of one unit, as specs/edit-in-place-page.md#a-units-rendered-text defines
/// it, read from a body's HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
struct UnitText {
    first: u32,
    last: u32,
    text: String,
}

/// Elements whose start tag has no end tag in the HTML pulldown-cmark and core write.
const VOID: [&str; 5] = ["br", "hr", "img", "input", "wbr"];

/// Elements whose own text children are only the line ends pulldown-cmark writes between rows.
const TABLE_STRUCTURE: [&str; 5] = ["table", "thead", "tbody", "tfoot", "tr"];

/// The value of attribute `name` in the start tag `tag`, if it carries one.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!(" {name}=\"");
    let at = tag.find(&needle)? + needle.len();
    Some(&tag[at..at + tag[at..].find('"')?])
}

/// The `(first, last)` lines a tag's value `value` names when it reads `F-L K` with `key`.
fn keyed(value: &str, key: &str) -> Option<(u32, u32)> {
    let (unit, found) = value.split_once(' ')?;
    let (first, last) = unit.split_once('-')?;
    (found == key).then_some(())?;
    Some((first.parse().ok()?, last.parse().ok()?))
}

/// `text` with the character references a body's text holds decoded: the five
/// pulldown-cmark-escape writes, and any numeric one.
fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let Some(semi) = rest.find(';') else { break };
        let name = &rest[1..semi];
        let decoded = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "#39" | "apos" => Some('\''),
            _ => name
                .strip_prefix("#x")
                .or_else(|| name.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| name.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Each unit's rendered text in `body`, in document order, read as the page reads it: the text of
/// the text nodes under a leaf's keyed element, or between a run's keyed start and end spans, with
/// none for a raw-markup block, as `render_body_with_projection` renders it with no text core
/// holds for it, and no text under `math` or directly under a table's structure. Tags whose key
/// is not the one the body's first node declares are no tags.
fn unit_texts(body: &str) -> Vec<UnitText> {
    let key_attr = "data-wolf-key=\"";
    let key = body
        .find(key_attr)
        .map(|at| &body[at + key_attr.len()..])
        .and_then(|rest| rest.find('"').map(|end| &rest[..end]))
        .unwrap_or_else(|| panic!("premise: the body declares no key: {body:?}"));
    let mut units: Vec<UnitText> = Vec::new();
    // Open elements: name, and the index in `units` of the unit it carries.
    let mut stack: Vec<(String, Option<usize>)> = Vec::new();
    // The run in force: its unit's index, and the depth of the stack its spans stand at.
    let mut run: Option<(usize, usize)> = None;
    let mut at = 0;
    while at < body.len() {
        let Some(lt) = body[at..].find('<').map(|offset| at + offset) else {
            break;
        };
        if lt > at {
            let text = &body[at..lt];
            let excluded = stack.iter().any(|(name, _)| name == "math")
                || stack
                    .last()
                    .is_some_and(|(name, _)| TABLE_STRUCTURE.contains(&name.as_str()));
            let owner = run
                .map(|(index, _)| index)
                .or_else(|| stack.iter().rev().find_map(|(_, unit)| *unit));
            if let (false, Some(index)) = (excluded, owner) {
                units[index].text.push_str(&decode(text));
            }
        }
        if body[lt..].starts_with("<!--") {
            let end = body[lt..]
                .find("-->")
                .map_or(body.len(), |offset| lt + offset + 3);
            let comment = &body[lt + 4..end.saturating_sub(3).max(lt + 4)];
            if let Some(lines) = comment
                .strip_prefix("wolf-unit ")
                .and_then(|value| keyed(value, key))
            {
                run = None;
                units.push(UnitText {
                    first: lines.0,
                    last: lines.1,
                    text: String::new(),
                });
                let closing = format!("<!--/wolf-unit {}-{} {key}-->", lines.0, lines.1);
                at = body[end..]
                    .find(&closing)
                    .map_or(body.len(), |offset| end + offset + closing.len());
                continue;
            }
            at = end;
            continue;
        }
        let end = body[lt..]
            .find('>')
            .map_or(body.len(), |offset| lt + offset + 1);
        let tag = &body[lt..end];
        if let Some(name) = tag.strip_prefix("</") {
            let name = name.trim_end_matches('>').trim().to_ascii_lowercase();
            if let Some(open) = stack.iter().rposition(|(open, _)| *open == name) {
                stack.truncate(open);
            }
            if run.is_some_and(|(_, depth)| stack.len() < depth) {
                run = None;
            }
            at = end;
            continue;
        }
        let name: String = tag[1..]
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        let start = attr(tag, "data-wolf-unit").and_then(|value| keyed(value, key));
        let ends = attr(tag, "data-wolf-unit-end").and_then(|value| keyed(value, key));
        let mut carried = None;
        if let Some((first, last)) = start {
            run = None;
            units.push(UnitText {
                first,
                last,
                text: String::new(),
            });
            if name == "span" {
                run = Some((units.len() - 1, stack.len()));
            } else {
                carried = Some(units.len() - 1);
            }
        }
        if ends.is_some() {
            run = None;
        }
        if !(VOID.contains(&name.as_str()) || tag.ends_with("/>")) {
            stack.push((name, carried));
        }
        at = end;
    }
    units
}

/// The byte offset of each line's first byte, for the lines Neovim counts: a final newline ends
/// the last line and starts none.
fn line_starts(source: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (at, byte) in source.bytes().enumerate() {
        if byte == b'\n' && at + 1 < source.len() {
            starts.push(at + 1);
        }
    }
    starts
}

/// The 1-based line of byte `at`: the last line that starts at or before it.
fn line_of(starts: &[usize], at: usize) -> u32 {
    let index = starts.partition_point(|&start| start <= at).max(1) - 1;
    u32::try_from(index + 1).expect("a test source has few lines")
}

/// Byte `at` as the spec's 1-based line and 0-based byte column.
fn position(starts: &[usize], at: usize) -> SourcePosition {
    let line = line_of(starts, at);
    let col = at - starts[line as usize - 1];
    SourcePosition {
        line,
        col: u32::try_from(col).expect("a test line is short"),
    }
}

/// The absolute byte range `range` as a source range from its first byte's line.
fn source_range(starts: &[usize], range: &Range<usize>) -> SourceRange {
    let line = line_of(starts, range.start);
    let base = starts[line as usize - 1];
    let offset = |at: usize| u32::try_from(at - base).expect("a test range is short");
    SourceRange {
        line,
        start: offset(range.start),
        end: offset(range.end),
    }
}

/// The highlight a checker of `text`'s block draws: each maximal run of non-space bytes of each
/// line one span, in a colour of its own.
fn highlight_runs(text: &str) -> BlockHighlight {
    let mut spans = Vec::new();
    for (row, line) in text.split('\n').enumerate() {
        let mut col = 0;
        for word in line.split(' ') {
            if !word.is_empty() {
                spans.push(HighlightSpan {
                    row: u32::try_from(row).expect("a test block is short"),
                    start_col: u32::try_from(col).expect("a test line is short"),
                    end_col: u32::try_from(col + word.len()).expect("a test line is short"),
                    style: HighlightStyle {
                        color: Some(0x0010_2030 + u32::try_from(spans.len()).unwrap_or(0)),
                        bold: false,
                        italic: false,
                        underline: false,
                    },
                });
            }
            col += word.len() + 1;
        }
    }
    BlockHighlight { spans }
}

/// `source` rendered with each code block whose index `highlighted` accepts highlighted by
/// [`highlight_runs`], and the others plain.
fn render(source: &str, highlighted: impl Fn(usize) -> bool) -> RenderedBody {
    let highlights: Vec<Option<BlockHighlight>> = code_blocks(source)
        .iter()
        .enumerate()
        .map(|(index, block)| highlighted(index).then(|| highlight_runs(&block.text)))
        .collect();
    render_body_with_projection(source, &highlights)
}

/// The text of `page` in `texts`, the units' rendered texts, or why there is none.
fn page_text(texts: &[UnitText], page: &PageRange) -> Result<String, String> {
    let unit = texts
        .iter()
        .find(|unit| unit.first == page.first && unit.last == page.last)
        .ok_or_else(|| {
            format!(
                "it names unit {}-{}, which the body tags nowhere",
                page.first, page.last
            )
        })?;
    unit.text
        .get(page.start as usize..page.end as usize)
        .map(str::to_string)
        .ok_or_else(|| {
            format!(
                "its offsets {}..{} are no byte range on character boundaries of unit {}-{}'s \
                 rendered text {:?}",
                page.start, page.end, page.first, page.last, unit.text
            )
        })
}

/// The number of documents PJ1 generates, one per seed from 0.
const DOCUMENTS: u64 = 5_000;

/// PJ1's container levels, as `markdown_units.rs`'s U12 has them: each the prefix of a block's
/// first line and that of its later lines; `n` in a footnote label stands for one of [`LABELS`].
const CONTAINERS: [(&str, &str); 5] = [
    ("- ", "  "),
    ("1. ", "   "),
    ("> ", "> "),
    ("[^n]: ", "    "),
    ("* ", "\t"),
];

/// The labels `n` stands for in PJ1's footnotes: numbers past nine, so that a reference to the
/// tenth label a document numbers renders two digits, and a word.
const LABELS: [&str; 13] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "note",
];

/// The lines PJ1 puts between blocks: blank, or holding only a quote marker or whitespace.
const BLANKS: [&str; 4] = ["", ">", "  ", "\t"];

/// The inline pieces of PJ1's paragraphs, each standing alone between spaces: `n` in a footnote
/// reference stands for one of [`LABELS`], and no definition names `none`.
const INLINES: [&str; 27] = [
    "alpha",
    "beta",
    "größe",
    "naïve",
    "日本",
    "**bold**",
    "*em*",
    "**a *b* c**",
    "`code`",
    "`` a`b ``",
    "[link](#frag)",
    "[a **b**](https://x.example/p)",
    "<https://auto.example/q>",
    "![alt *t*](i.png)",
    "&amp;",
    "&#65;",
    "&lt;x&gt;",
    "$x$",
    "$a^2$",
    "[^n]",
    "[^none]",
    "~~gone~~",
    "\\*lit\\*",
    "\\[a](b)",
    "a\\\\b",
    "\\q",
    "`c\\*d`",
];

/// The SplitMix64 generator, which PJ1 seeds once per document.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n`, which is not 0.
    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }

    /// True about once in `n` draws.
    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    /// One of `items`, which is not empty.
    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

/// One of [`INLINES`], with `n` in a footnote reference replaced by one of [`LABELS`].
fn piece(rng: &mut SplitMix64) -> String {
    match rng.pick(&INLINES) {
        "[^n]" => format!("[^{}]", rng.pick(&LABELS)),
        other => other.to_string(),
    }
}

/// One line of an inline-rich paragraph: one to five pieces, with inline code that runs on into
/// the next line in some.
fn inline_line(rng: &mut SplitMix64) -> String {
    let pieces: Vec<String> = (0..=rng.below(5)).map(|_| piece(rng)).collect();
    pieces.join(" ")
}

/// A run of footnote definitions, one a line: every label of [`LABELS`], in an order the draws
/// shuffle, defining an inline-rich line, so that a document holding the run numbers ten or more
/// footnotes.
fn definitions(rng: &mut SplitMix64) -> Vec<String> {
    let mut labels = LABELS;
    for i in (1..labels.len()).rev() {
        labels.swap(i, rng.below(i + 1));
    }
    labels
        .iter()
        .map(|label| format!("[^{label}]: {}", inline_line(rng)))
        .collect()
}

/// The lines of one block's body, with no container prefix: an inline-rich paragraph most often,
/// whose lines end in a soft break, two spaces, a backslash or an escaped one, and whose last line
/// ends in a backslash in some; or a block of another kind, a run of footnote definitions among
/// them.
fn body(rng: &mut SplitMix64) -> Vec<String> {
    match rng.below(15) {
        0..=6 => {
            let mut lines = Vec::new();
            for i in 0..=rng.below(3) {
                let mut line = inline_line(rng);
                if i > 0 && rng.one_in(4) {
                    line = format!("de` {line}");
                    if let Some(last) = lines.last_mut() {
                        *last = format!("{last} `co");
                    }
                }
                lines.push(line);
            }
            let count = lines.len();
            for line in lines.iter_mut().take(count - 1) {
                match rng.below(4) {
                    0 => line.push_str("  "),
                    1 => line.push('\\'),
                    2 => line.push_str("\\\\"),
                    _ => {}
                }
            }
            if rng.one_in(4) {
                lines[count - 1].push('\\');
            }
            lines
        }
        7 => vec![format!("# {}", inline_line(rng))],
        8 => vec![
            format!("| {} | b |", piece(rng)),
            "|---|---|".to_string(),
            format!("| {} | 2 |", piece(rng)),
        ],
        9 => vec![
            format!("- [ ] {}", inline_line(rng)),
            format!("- [x] {}", inline_line(rng)),
        ],
        10 => vec![
            "```text".to_string(),
            "golf hotel".to_string(),
            "  india & <j>".to_string(),
            "```".to_string(),
        ],
        11 => vec!["    kilo lima".to_string(), "\tmike".to_string()],
        12 => vec!["<div>".to_string(), "x".to_string(), "</div>".to_string()],
        13 => vec!["$$".to_string(), "x".to_string(), "$$".to_string()],
        _ => definitions(rng),
    }
}

/// The document of `seed`: blank lines, then blocks, each under a chain of containers, with lazy
/// lines and runs of blank lines after each, and in some documents no final newline.
fn document(seed: u64) -> String {
    let mut rng = SplitMix64(seed);
    let mut source = String::new();
    for _ in 0..rng.below(3) {
        source.push_str(rng.pick(&BLANKS));
        source.push('\n');
    }
    for _ in 0..rng.below(8) {
        let (mut first, mut rest) = (String::new(), String::new());
        for _ in 0..rng.below(3) {
            let (level_first, level_rest) = rng.pick(&CONTAINERS);
            let label = rng.pick(&LABELS);
            first.push_str(&level_first.replace('n', label));
            rest.push_str(level_rest);
        }
        for (i, line) in body(&mut rng).into_iter().enumerate() {
            if i == 0 {
                source.push_str(&first);
            } else if !rng.one_in(6) {
                source.push_str(&rest);
            }
            source.push_str(&line);
            source.push('\n');
        }
        for _ in 0..rng.below(3) {
            source.push_str(rng.pick(&BLANKS));
            source.push('\n');
        }
    }
    if rng.one_in(3) && source.ends_with('\n') {
        source.pop();
    }
    source
}

/// The backslash escapes PJ1's pieces and line ends write, each by what it stands before and the
/// source text that holds it.
const ESCAPES: [(&str, &str); 6] = [
    ("`*`, which it escapes", "\\*lit\\*"),
    ("`[`, which it escapes", "\\[a](b)"),
    ("a backslash, which it escapes", "a\\\\b"),
    ("a letter, which it does not escape", "\\q"),
    ("a `*` in inline code, where it is literal", "`c\\*d`"),
    ("a backslash at a line's end, which it escapes", "\\\\\n"),
];

/// The start of a footnote reference as `render_body` writes it, in pulldown-cmark's HTML writer's
/// form, up to its label.
const FOOTNOTE_REFERENCE: &str = "<sup class=\"footnote-reference\"><a href=\"#";

/// The label and the number of each footnote reference in `body`, as `render_body` wrote them.
fn footnote_numbers(body: &str) -> Vec<(&str, &str)> {
    let mut found = Vec::new();
    let mut rest = body;
    while let Some(at) = rest.find(FOOTNOTE_REFERENCE) {
        rest = &rest[at + FOOTNOTE_REFERENCE.len()..];
        let Some((label, after)) = rest.split_once("\">") else {
            break;
        };
        let Some((number, _)) = after.split_once("</a>") else {
            break;
        };
        found.push((label, number));
        rest = after;
    }
    found
}

/// The footnote cases PJ1 counts, in the order [`footnote_cases`] answers them.
const FOOTNOTE_CASES: [&str; 5] = [
    "a reference to the word label `note`",
    "a defined label referenced twice or more",
    "a reference that starts before its label's definition",
    "a reference that starts after its label's definition",
    "an undefined reference outside code",
];

/// Which of [`FOOTNOTE_CASES`] `source` holds, read from pulldown-cmark's parse of it with
/// `markdown_options()`: each label's references and the start of its first definition, and the
/// ranges of code, math and HTML, where a `[^none]` is no reference. A label referenced twice
/// counts only when a definition names it.
fn footnote_cases(source: &str) -> [bool; FOOTNOTE_CASES.len()] {
    let mut references: Vec<(String, usize)> = Vec::new();
    let mut definitions: HashMap<String, usize> = HashMap::new();
    let mut code: Vec<Range<usize>> = Vec::new();
    for (event, range) in Parser::new_ext(source, markdown_options()).into_offset_iter() {
        match event {
            Event::FootnoteReference(label) => references.push((label.to_string(), range.start)),
            Event::Start(Tag::FootnoteDefinition(label)) => {
                definitions.entry(label.to_string()).or_insert(range.start);
            }
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock)
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::Html(_)
            | Event::InlineHtml(_) => code.push(range),
            _ => {}
        }
    }
    let defined = |label: &str| definitions.get(label).copied();
    let twice = references.iter().enumerate().any(|(i, (label, _))| {
        defined(label).is_some() && references[..i].iter().any(|(other, _)| other == label)
    });
    let undefined = defined("none").is_none()
        && source
            .match_indices("[^none]")
            .any(|(at, _)| !code.iter().any(|r| r.contains(&at)));
    [
        references.iter().any(|(label, _)| label == "note"),
        twice,
        references
            .iter()
            .any(|(label, at)| defined(label).is_some_and(|start| *at < start)),
        references
            .iter()
            .any(|(label, at)| defined(label).is_some_and(|start| *at > start)),
        undefined,
    ]
}

/// One run PJ1's oracle takes from pulldown-cmark: its source range, the text it renders, and the
/// source bytes its rendered text's first and last characters come from.
struct OracleRun {
    range: Range<usize>,
    payload: String,
    from: Range<usize>,
}

/// Every `Text` and `Code` event of `source` outside an image and an HTML block whose range is not
/// empty, as pulldown-cmark parses it with `markdown_options()`. A `Code`'s bytes are those of its
/// content within its range, or the whole range when its content is not a slice of it.
fn oracle_runs(source: &str) -> Vec<OracleRun> {
    let mut runs = Vec::new();
    let mut images = 0usize;
    let mut html = false;
    for (event, range) in Parser::new_ext(source, markdown_options()).into_offset_iter() {
        match &event {
            Event::Start(Tag::Image { .. }) => images += 1,
            Event::End(TagEnd::Image) => images = images.saturating_sub(1),
            Event::Start(Tag::HtmlBlock) => html = true,
            Event::End(TagEnd::HtmlBlock) => html = false,
            Event::Text(text) if images == 0 && !html && !range.is_empty() => {
                runs.push(OracleRun {
                    from: range.clone(),
                    range,
                    payload: text.to_string(),
                })
            }
            Event::Code(code) if images == 0 && !html && !range.is_empty() => {
                let from = source[range.clone()]
                    .find(&**code)
                    .map_or(range.clone(), |offset| {
                        range.start + offset..range.start + offset + code.len()
                    });
                runs.push(OracleRun {
                    range,
                    payload: code.to_string(),
                    from,
                });
            }
            _ => {}
        }
    }
    runs
}

/// What is wrong with how `rendered`, the body of `source`, projects `run`, or `None`.
fn run_problem(
    source: &str,
    rendered: &RenderedBody,
    texts: &[UnitText],
    run: &OracleRun,
) -> Option<String> {
    let starts = line_starts(source);
    let wanted = source_range(&starts, &run.range);
    let Some(unit) = rendered
        .units
        .iter()
        .find(|unit| unit.first_line <= wanted.line && wanted.line <= unit.last_line)
    else {
        return Some(format!(
            "premise: no unit of the body's table {:?} holds line {}",
            rendered.units, wanted.line
        ));
    };
    let pages = rendered
        .projection
        .to_page(&rendered.units, std::slice::from_ref(&wanted));
    let [page] = pages.as_slice() else {
        return Some(format!(
            "it projects to {} page ranges {pages:?}, where it must give one, in unit {}-{}",
            pages.len(),
            unit.first_line,
            unit.last_line
        ));
    };
    if (page.first, page.last) != (unit.first_line, unit.last_line) {
        return Some(format!(
            "it projects to {page:?}, in another unit than {}-{}, which holds its line",
            unit.first_line, unit.last_line
        ));
    }
    match page_text(texts, page) {
        Err(why) => return Some(format!("its page range {page:?} reads no text: {why}")),
        Ok(text) if text != run.payload => {
            return Some(format!(
                "its page range {page:?} reads {text:?} of the unit's rendered text, where the \
                 run renders {:?}",
                run.payload
            ))
        }
        Ok(_) => {}
    }
    let back = (
        rendered.projection.to_source(
            &rendered.units,
            page.first,
            page.last,
            page.start,
            Side::Start,
        ),
        rendered
            .projection
            .to_source(&rendered.units, page.first, page.last, page.end, Side::End),
    );
    let want = (
        Some(position(&starts, run.from.start)),
        Some(position(&starts, run.from.end)),
    );
    (back != want).then(|| {
        format!(
            "its page range {page:?} maps back to (start, end) {back:?}, where the run's rendered \
             text comes from {want:?}, bytes {:?}",
            run.from
        )
    })
}

/// PJ1. Over generated documents, every text run pulldown-cmark reports outside an image and an
/// HTML block, and every inline code's content, projects to exactly one page range, in the unit
/// holding its line, whose slice of that unit's rendered text is the text it renders; and that
/// range's start and end map back to the source bytes the text comes from.
///
/// Some documents highlight their code blocks, so text a highlight split into spans maps as plain
/// text does. A run of no source byte, the spaces a tab leaves in a code block's indentation,
/// renders from no byte and is no case.
///
/// Some documents number ten or more footnotes, so that some reference renders a number of two
/// digits other than its label, and a run after it in its unit lands where only that number's
/// length puts it. The pieces and line ends write each escape of [`ESCAPES`], and some paragraphs
/// end in a backslash, which renders itself. Some reference the word label, reference a defined
/// label twice, reference a label before its definition or after it, or hold an undefined
/// reference, each read from pulldown-cmark's parse ([`FOOTNOTE_CASES`]). It asserts as a premise
/// that some document holds each case, and writes how many do to stderr.
#[test]
fn generated_runs_project_onto_their_rendered_text() {
    let mut failures: Vec<(u64, String)> = Vec::new();
    let mut judged = 0usize;
    let mut escaped = [0usize; ESCAPES.len()];
    let mut ending = 0usize;
    let mut two_digit = 0usize;
    let mut footnotes = [0usize; FOOTNOTE_CASES.len()];
    for seed in 0..DOCUMENTS {
        let source = document(seed);
        for (count, held) in footnotes.iter_mut().zip(footnote_cases(&source)) {
            *count += usize::from(held);
        }
        for (count, (_, text)) in escaped.iter_mut().zip(ESCAPES) {
            *count += usize::from(source.contains(text));
        }
        let highlight_all = seed % 2 == 0;
        let Ok(rendered) =
            catch_unwind(|| render(&source, |index| highlight_all || index % 3 == 0))
        else {
            failures.push((
                seed,
                format!("seed {seed}, source {source:?}: the render panicked"),
            ));
            continue;
        };
        let texts = unit_texts(&rendered.body);
        two_digit += usize::from(
            footnote_numbers(&rendered.body)
                .iter()
                .any(|&(label, number)| number.len() == 2 && number != label),
        );
        let runs = oracle_runs(&source);
        ending += usize::from(runs.iter().any(|run| {
            let through = &source[..run.range.end];
            through.ends_with('\\')
                && !through.ends_with("\\\\")
                && source[run.range.end..].starts_with('\n')
        }));
        for run in runs {
            judged += 1;
            let problem = catch_unwind(AssertUnwindSafe(|| {
                run_problem(&source, &rendered, &texts, &run)
            }))
            .unwrap_or_else(|_| Some("the projection panicked".to_string()));
            if let Some(problem) = problem {
                failures.push((
                    seed,
                    format!(
                        "seed {seed}, source {source:?}: the run {:?} at bytes {:?}: {problem}. \
                         Units' rendered texts {texts:?}",
                        run.payload, run.range
                    ),
                ));
            }
        }
    }
    let cases: Vec<(&str, usize)> = ESCAPES
        .iter()
        .zip(escaped)
        .map(|(&(what, _), count)| (what, count))
        .chain([
            ("a backslash ending a paragraph", ending),
            ("a two-digit footnote number not its label", two_digit),
        ])
        .chain(FOOTNOTE_CASES.into_iter().zip(footnotes))
        .collect();
    // Straight to stderr, which libtest does not capture, so a passing run prints it too.
    let _ = writeln!(
        std::io::stderr(),
        "PJ1: of {DOCUMENTS} generated documents, these many hold each case: {cases:?}"
    );
    assert!(
        cases.iter().all(|&(_, count)| count > 0),
        "premise: some of the {DOCUMENTS} generated documents must hold each case, so that PJ1 \
         judges the runs around it; these many hold each: {cases:?}"
    );
    assert!(
        judged > DOCUMENTS as usize,
        "premise: the {DOCUMENTS} generated documents hold {judged} text runs, so PJ1 judges \
         almost none"
    );
    let mut seeds: Vec<u64> = failures.iter().map(|&(seed, _)| seed).collect();
    seeds.dedup();
    seeds.truncate(20);
    let shortest = failures
        .iter()
        .map(|(_, failure)| failure)
        .min_by_key(|failure| failure.len());
    assert!(
        failures.is_empty(),
        "{} of {judged} text runs of {DOCUMENTS} generated documents project wrong; failing seeds, \
         at most 20: {seeds:?}. The failure with the shortest report:\n{}",
        failures.len(),
        shortest.map_or("", String::as_str)
    );
}

/// One named case of PJ2: a source, a range of it as the first occurrence of `needle`, the texts
/// its page ranges read, one per unit in order, and for each the unique substring of the source
/// whose first byte its start maps back to and whose end its end maps back to.
struct Named {
    name: &'static str,
    source: &'static str,
    needle: &'static str,
    texts: &'static [&'static str],
    back: &'static [&'static str],
    highlighted: bool,
}

/// The byte range of `needle` in `source`, which holds it exactly once.
fn unique(source: &str, needle: &str, name: &str) -> Range<usize> {
    let at = source
        .find(needle)
        .unwrap_or_else(|| panic!("premise: case {name}: {needle:?} is not in its source"));
    assert!(
        source[at + 1..].find(needle).is_none(),
        "premise: case {name}: {needle:?} occurs more than once in its source {source:?}"
    );
    at..at + needle.len()
}

/// The cases PJ2 maps, each named after what its range covers.
const NAMED: [Named; 16] = [
    Named {
        name: "a word inside bold",
        source: "Alpha **bravo** charlie.\n",
        needle: "bravo",
        texts: &["bravo"],
        back: &["bravo"],
        highlighted: false,
    },
    Named {
        name: "the word and the `**` around it",
        source: "Alpha **bravo** charlie.\n",
        needle: "**bravo**",
        texts: &["bravo"],
        back: &["bravo"],
        highlighted: false,
    },
    Named {
        name: "only the `**` before a word",
        source: "Alpha **bravo** charlie.\n",
        needle: "**",
        texts: &[],
        back: &[],
        highlighted: false,
    },
    Named {
        name: "inside a link's text",
        source: "See [delta echo](https://x.example/foxtrot) here.\n",
        needle: "echo",
        texts: &["echo"],
        back: &["echo"],
        highlighted: false,
    },
    Named {
        name: "inside a link's address",
        source: "See [delta echo](https://x.example/foxtrot) here.\n",
        needle: "foxtrot",
        texts: &[],
        back: &[],
        highlighted: false,
    },
    Named {
        name: "across a soft break",
        source: "Golf\nhotel india.\n",
        needle: "Golf\nhotel",
        texts: &["Golf\nhotel"],
        back: &["Golf\nhotel"],
        highlighted: false,
    },
    Named {
        name: "across two units",
        source: "Juliet kilo.\n\nLima mike.\n",
        needle: "kilo.\n\nLima",
        texts: &["kilo.", "Lima"],
        back: &["kilo.", "Lima"],
        highlighted: false,
    },
    Named {
        name: "in a list item",
        source: "- November oscar\n- papa\n",
        needle: "oscar",
        texts: &["oscar"],
        back: &["oscar"],
        highlighted: false,
    },
    Named {
        name: "in a table cell of the second row",
        source: "| quebec | romeo |\n| --- | --- |\n| sierra | tango |\n",
        needle: "tango",
        texts: &["tango"],
        back: &["tango"],
        highlighted: false,
    },
    Named {
        name: "in a block quote",
        source: "> Uniform victor\n",
        needle: "victor",
        texts: &["victor"],
        back: &["victor"],
        highlighted: false,
    },
    Named {
        name: "in a heading",
        source: "# Whiskey xray\n",
        needle: "xray",
        texts: &["xray"],
        back: &["xray"],
        highlighted: false,
    },
    Named {
        name: "inside one span of a highlighted code block",
        source: "```text\nyankee zulu\n```\n",
        needle: "anke",
        texts: &["anke"],
        back: &["anke"],
        highlighted: true,
    },
    Named {
        name: "across two spans of a highlighted code block",
        source: "```text\nyankee zulu\n```\n",
        needle: "kee zu",
        texts: &["kee zu"],
        back: &["kee zu"],
        highlighted: true,
    },
    Named {
        name: "inside a character reference",
        source: "Alpha &amp; bravo.\n",
        needle: "mp",
        texts: &["&"],
        back: &["&amp;"],
        highlighted: false,
    },
    Named {
        name: "in math",
        source: "Charlie $x^2$ delta.\n",
        needle: "x^2",
        texts: &[],
        back: &[],
        highlighted: false,
    },
    Named {
        name: "in an image's alt text",
        source: "Echo ![foxtrot alt](i.png) golf.\n",
        needle: "foxtrot",
        texts: &[],
        back: &[],
        highlighted: false,
    },
];

/// The case PJ2 maps after non-ASCII text in the same unit, so an offset counted in characters or
/// UTF-16 units lands elsewhere.
const AFTER_NON_ASCII: Named = Named {
    name: "after non-ASCII text in the same unit",
    source: "Größe naïve 日本 hotel.\n",
    needle: "hotel",
    texts: &["hotel"],
    back: &["hotel"],
    highlighted: false,
};

/// What is wrong with how `case` maps, or `None`.
fn named_problem(case: &Named) -> Option<String> {
    let rendered = render(case.source, |_| case.highlighted);
    let texts = unit_texts(&rendered.body);
    let starts = line_starts(case.source);
    let at = case.source.find(case.needle).unwrap_or_else(|| {
        panic!(
            "premise: case {}: {:?} is not in its source",
            case.name, case.needle
        )
    });
    let range = source_range(&starts, &(at..at + case.needle.len()));
    let pages = rendered
        .projection
        .to_page(&rendered.units, std::slice::from_ref(&range));
    let read: Vec<Result<String, String>> =
        pages.iter().map(|page| page_text(&texts, page)).collect();
    let want: Vec<Result<String, String>> = case
        .texts
        .iter()
        .map(|text| Ok((*text).to_string()))
        .collect();
    if read != want {
        return Some(format!(
            "{range:?} maps to {pages:?}, reading {read:?} where it must read {:?}; the units' \
             rendered texts are {texts:?}",
            case.texts
        ));
    }
    let back: Vec<(Option<SourcePosition>, Option<SourcePosition>)> = pages
        .iter()
        .map(|page| {
            (
                rendered.projection.to_source(
                    &rendered.units,
                    page.first,
                    page.last,
                    page.start,
                    Side::Start,
                ),
                rendered.projection.to_source(
                    &rendered.units,
                    page.first,
                    page.last,
                    page.end,
                    Side::End,
                ),
            )
        })
        .collect();
    let want_back: Vec<(Option<SourcePosition>, Option<SourcePosition>)> = case
        .back
        .iter()
        .map(|from| {
            let bytes = unique(case.source, from, case.name);
            (
                Some(position(&starts, bytes.start)),
                Some(position(&starts, bytes.end)),
            )
        })
        .collect();
    (back != want_back).then(|| {
        format!(
            "{range:?} maps to {pages:?}, whose (start, end) map back to {back:?}, where they must \
             map to {want_back:?}, the ends of {:?}",
            case.back
        )
    })
}

/// PJ2. Each named range maps to the text it covers, one page range per unit it covers and none
/// where it covers no rendered text, and each page range's ends map back to the bytes that render
/// its first and last characters: text, a highlighted block's text and a link's text byte for
/// byte, a character reference as a whole, and markup, a link's address, math and an image's alt
/// text not at all.
#[test]
fn named_ranges_map_to_the_text_they_cover() {
    let failures: Vec<String> = NAMED
        .iter()
        .chain(std::iter::once(&AFTER_NON_ASCII))
        .filter_map(|case| {
            catch_unwind(AssertUnwindSafe(|| named_problem(case)))
                .unwrap_or_else(|_| Some("the render or the projection panicked".to_string()))
                .map(|problem| format!("{} ({:?}): {problem}", case.name, case.source))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of the named cases map wrong, each line a case, its source, and what it read against \
         what it must:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// PJ3. The string the page's `paint()` takes is the JSON the spec writes: the version, then the
/// set by its name, each range as `[first, last, start, end]`, then its points, each as
/// `[first, last, offset, source_first, source_last]`, with no spaces and nothing after the sets.
#[test]
fn the_paint_string_is_the_specs_json() {
    let search = [
        PageRange {
            first: 3,
            last: 4,
            start: 0,
            end: 5,
        },
        PageRange {
            first: 9,
            last: 12,
            start: 6,
            end: 10,
        },
    ];
    let points = [PagePoint {
        first: 5,
        last: 6,
        offset: 4,
        source_first: 5,
        source_last: 6,
    }];
    let set = PaintSet {
        name: SEARCH_SET,
        ranges: &search,
        points: &points,
    };
    let written = paint_string(7, &[set]);
    assert_eq!(
        written,
        r#"{"version":7,"sets":[{"name":"wolf-search","ranges":[[3,4,0,5],[9,12,6,10]],"points":[[5,6,4,5,6]]}]}"#,
        "paint_string must write specs/edit-in-place-page.md#painting's JSON; left is what it \
         wrote. Another key or order is a string the page's paint() reads no set or no point \
         from, and another set name one the theme's ::highlight() rules do not colour"
    );
}

/// PJ4. A footnote reference renders its number, which comes from none of its bytes alone, so a
/// range over its label, or inside it, maps to the whole number, and the number's ends map back
/// to the reference's ends.
#[test]
fn a_footnote_reference_maps_as_its_whole_number() {
    let source = "Papa cites[^note] here.\n\n[^note]: The note.\n";
    let rendered = render(source, |_| false);
    let texts = unit_texts(&rendered.body);
    let starts = line_starts(source);
    let reference = 10..17;
    assert_eq!(
        &source[reference.clone()],
        "[^note]",
        "premise: bytes 10..17 of the case's source are its reference"
    );
    for (what, range) in [("the label", reference.clone()), ("inside it", 12..15)] {
        let wanted = source_range(&starts, &range);
        let pages = rendered
            .projection
            .to_page(&rendered.units, std::slice::from_ref(&wanted));
        let read: Vec<Result<String, String>> =
            pages.iter().map(|page| page_text(&texts, page)).collect();
        assert_eq!(
            read,
            vec![Ok("1".to_string())],
            "a range over {what} of the footnote reference, {wanted:?}, maps to {pages:?}, and \
             must read the reference's number `1` alone: none means the reference renders from no \
             byte, a longer text that its stretch is wrong. The units' rendered texts are {texts:?}"
        );
        let page = &pages[0];
        let back = (
            rendered.projection.to_source(
                &rendered.units,
                page.first,
                page.last,
                page.start,
                Side::Start,
            ),
            rendered.projection.to_source(
                &rendered.units,
                page.first,
                page.last,
                page.end,
                Side::End,
            ),
        );
        assert_eq!(
            back,
            (
                Some(position(&starts, reference.start)),
                Some(position(&starts, reference.end))
            ),
            "the number's page range {page:?} must map back to the reference's first byte and the \
             byte past its last, as text that maps as a whole does; left is (start, end)"
        );
    }
}

/// One named case of PJ5: a caret in a unit's rendered text, given by the rendered text before
/// it, which occurs once among the units' texts, and the unique substring of the source the caret
/// maps beside, to its first byte or past its last.
struct Beside {
    name: &'static str,
    source: &'static str,
    before: &'static str,
    at: &'static str,
    past: bool,
    highlighted: bool,
}

/// The carets PJ5 maps, each named after where it stands.
const BESIDE: [Beside; 7] = [
    Beside {
        name: "before a bold word",
        source: "Alpha **bravo** charlie.\n",
        before: "Alpha ",
        at: "bravo",
        past: false,
        highlighted: false,
    },
    Beside {
        name: "after a bold word",
        source: "Alpha **bravo** charlie.\n",
        before: "Alpha bravo",
        at: " charlie.",
        past: false,
        highlighted: false,
    },
    Beside {
        name: "at the end of a soft-broken line",
        source: "Golf hotel.\nIndia juliet.\n",
        before: "Golf hotel.",
        at: "\nIndia",
        past: false,
        highlighted: false,
    },
    Beside {
        name: "at the end of a unit's last line",
        source: "Golf hotel.\nIndia juliet.\n",
        before: "Golf hotel.\nIndia juliet.",
        at: "juliet.",
        past: true,
        highlighted: false,
    },
    Beside {
        name: "inside a link's text",
        source: "See [delta echo](https://x.example/foxtrot) here.\n",
        before: "See delta ec",
        at: "ho]",
        past: false,
        highlighted: false,
    },
    Beside {
        name: "inside a table cell of the second row",
        source: "| quebec | romeo |\n| --- | --- |\n| sierra | tango |\n",
        before: "tan",
        at: "go |",
        past: false,
        highlighted: false,
    },
    Beside {
        name: "inside a span of a highlighted code block",
        source: "```text\nyankee zulu\n```\n",
        before: "yankee zu",
        at: "lu",
        past: false,
        highlighted: true,
    },
];

/// What is wrong with where `case`'s caret maps, or `None`.
fn beside_problem(case: &Beside) -> Option<String> {
    let rendered = render(case.source, |_| case.highlighted);
    let texts = unit_texts(&rendered.body);
    let found: Vec<(&UnitText, usize)> = texts
        .iter()
        .flat_map(|unit| {
            unit.text
                .match_indices(case.before)
                .map(move |(at, _)| (unit, at))
        })
        .collect();
    let [(unit, at)] = found[..] else {
        panic!(
            "premise: case {}: {:?} occurs {} times among the units' rendered texts {texts:?}, \
             where it must occur once",
            case.name,
            case.before,
            found.len()
        );
    };
    let offset = u32::try_from(at + case.before.len()).expect("a test unit's text is short");
    let starts = line_starts(case.source);
    let bytes = unique(case.source, case.at, case.name);
    let want = position(&starts, if case.past { bytes.end } else { bytes.start });
    let got =
        rendered
            .projection
            .to_source(&rendered.units, unit.first, unit.last, offset, Side::Start);
    (got != Some(want)).then(|| {
        format!(
            "offset {offset} of unit {}-{}'s rendered text {:?}, after {:?}, maps to {got:?}, \
             where it must map to {want:?}, {} {:?}",
            unit.first,
            unit.last,
            unit.text,
            case.before,
            if case.past {
                "past the last byte of"
            } else {
                "the first byte of"
            },
            case.at
        )
    })
}

/// PJ5. A caret in a unit's rendered text maps with [`Side::Start`] beside the text it stands
/// at: before a bold word to the word's first byte, inside its `**`, and after it to the byte
/// after the closing `**`; at a soft-broken line's end to the line feed, and at the unit's end
/// past its last character; and inside a link's text, a table cell and a highlighted code block
/// to the byte the caret stands before.
#[test]
fn named_positions_map_beside_their_text() {
    let failures: Vec<String> = BESIDE
        .iter()
        .filter_map(|case| {
            beside_problem(case)
                .map(|problem| format!("{} ({:?}): {problem}", case.name, case.source))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of the named carets map wrong, each line a case, its source, and where its caret \
         mapped against where it must:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The unit of `units` that holds 1-based line `line` of a case's source, as `(first, last)`.
fn holding(units: &[Unit], line: u32, name: &str) -> (u32, u32) {
    units
        .iter()
        .find(|unit| unit.first_line <= line && line <= unit.last_line)
        .map(|unit| (unit.first_line, unit.last_line))
        .unwrap_or_else(|| panic!("premise: case {name}: no unit holds line {line}: {units:?}"))
}

/// The source range of occurrence `nth`, from 0, of `needle` in `source`.
fn occurrence(source: &str, needle: &str, nth: usize, name: &str) -> SourceRange {
    let at = source
        .match_indices(needle)
        .nth(nth)
        .map(|(at, _)| at)
        .unwrap_or_else(|| {
            panic!(
                "premise: case {name}: {needle:?} occurs fewer than {} times",
                nth + 1
            )
        });
    source_range(&line_starts(source), &(at..at + needle.len()))
}

/// One named case of PJ6: a source, a range of it as occurrence `nth` of `needle`, and where its
/// point must stand: in the unit holding line `point_line`, after `before`, that unit's rendered
/// text up to the point, with the range held by the unit holding line `holder_line`.
struct Hidden {
    name: &'static str,
    source: &'static str,
    needle: &'static str,
    nth: usize,
    point_line: u32,
    before: &'static str,
    holder_line: u32,
}

/// The source PJ6's last cases and the front-ends' marker tests search: two links in different
/// blocks whose addresses hold the same word, which neither block renders.
const TWO_LINKS: &str =
    "# Marks\n\nSee [the first](#quebec) link.\n\nAnd [the second](#quebec) link.\n";

/// The cases PJ6 maps, each named after the text its range lies in.
const HIDDEN: [Hidden; 12] = [
    Hidden {
        name: "a link's address mid-paragraph",
        source: "See [delta echo](https://x.example/foxtrot) here.\n",
        needle: "foxtrot",
        nth: 0,
        point_line: 1,
        before: "See delta echo",
        holder_line: 1,
    },
    Hidden {
        name: "a link's address ending its paragraph",
        source: "See [delta echo](https://x.example/foxtrot)\n",
        needle: "foxtrot",
        nth: 0,
        point_line: 1,
        before: "See delta echo",
        holder_line: 1,
    },
    Hidden {
        name: "an inline HTML comment",
        source: "Golf <!-- foxtrot --> hotel.\n",
        needle: "foxtrot",
        nth: 0,
        point_line: 1,
        before: "Golf ",
        holder_line: 1,
    },
    Hidden {
        name: "a block that is one comment between paragraphs",
        source: "Alpha one.\n\n<!-- foxtrot -->\n\nBravo two.\n",
        needle: "foxtrot",
        nth: 0,
        point_line: 5,
        before: "",
        holder_line: 3,
    },
    Hidden {
        name: "a comment block after the last paragraph",
        source: "Alpha one.\n\n<!-- foxtrot -->\n",
        needle: "foxtrot",
        nth: 0,
        point_line: 1,
        before: "Alpha one.",
        holder_line: 3,
    },
    Hidden {
        name: "an opening `**`",
        source: "Alpha **bravo** charlie.\n",
        needle: "**",
        nth: 0,
        point_line: 1,
        before: "Alpha ",
        holder_line: 1,
    },
    Hidden {
        name: "a closing `**`",
        source: "Alpha **bravo** charlie.\n",
        needle: "**",
        nth: 1,
        point_line: 1,
        before: "Alpha bravo",
        holder_line: 1,
    },
    Hidden {
        name: "an image's alt text",
        source: "Echo ![foxtrot alt](i.png) golf.\n",
        needle: "foxtrot",
        nth: 0,
        point_line: 1,
        before: "Echo ",
        holder_line: 1,
    },
    Hidden {
        name: "math",
        source: "Charlie $x^2$ delta.\n",
        needle: "x^2",
        nth: 0,
        point_line: 1,
        before: "Charlie ",
        holder_line: 1,
    },
    Hidden {
        name: "a checkbox",
        source: "- [ ] task item\n",
        needle: "[ ]",
        nth: 0,
        point_line: 1,
        before: "",
        holder_line: 1,
    },
    Hidden {
        name: "the first of two links' addresses",
        source: TWO_LINKS,
        needle: "quebec",
        nth: 0,
        point_line: 3,
        before: "See the first",
        holder_line: 3,
    },
    Hidden {
        name: "the second of two links' addresses",
        source: TWO_LINKS,
        needle: "quebec",
        nth: 1,
        point_line: 5,
        before: "And the second",
        holder_line: 5,
    },
];

/// What is wrong with where `case`'s range maps, or `None`.
fn hidden_problem(case: &Hidden) -> Option<String> {
    let rendered = render(case.source, |_| false);
    let texts = unit_texts(&rendered.body);
    let range = occurrence(case.source, case.needle, case.nth, case.name);
    let ranges = std::slice::from_ref(&range);
    let pages = rendered.projection.to_page(&rendered.units, ranges);
    assert!(
        pages.is_empty(),
        "premise: case {}: {range:?} must cover no rendered text, and maps to {pages:?}",
        case.name
    );
    let (first, last) = holding(&rendered.units, case.point_line, case.name);
    let (source_first, source_last) = holding(&rendered.units, case.holder_line, case.name);
    let text = texts
        .iter()
        .find(|unit| (unit.first, unit.last) == (first, last))
        .map(|unit| unit.text.as_str())
        .unwrap_or_else(|| {
            panic!(
                "premise: case {}: the body tags no unit {first}-{last}: {texts:?}",
                case.name
            )
        });
    assert!(
        text.starts_with(case.before),
        "premise: case {}: unit {first}-{last}'s rendered text {text:?} must open with {:?}",
        case.name,
        case.before
    );
    let want = PagePoint {
        first,
        last,
        offset: u32::try_from(case.before.len()).expect("a test unit's text is short"),
        source_first,
        source_last,
    };
    let points = rendered.projection.to_points(&rendered.units, ranges);
    (points != [want]).then(|| {
        let read: Vec<Option<&str>> = points
            .iter()
            .map(|p| {
                texts
                    .iter()
                    .find(|unit| (unit.first, unit.last) == (p.first, p.last))
                    .and_then(|unit| unit.text.get(..p.offset as usize))
            })
            .collect();
        format!(
            "{range:?} maps to the points {points:?}, with {read:?} before each, where it must \
             map to {want:?} alone, after {:?}; the units' rendered texts are {texts:?}",
            case.before
        )
    })
}

/// PJ6. A range that covers no rendered text maps to one point, where its text would stand: in a
/// link's address just after the link's text, in a comment, an image's alt text or math where it
/// stands between the text around it, on `**` beside the bold word, on a checkbox at its item's
/// start, and in a block that is one comment at the start of the next unit, or at the end of the
/// last one when none follows, with the comment's own unit as the point's holder.
#[test]
fn hidden_ranges_map_to_where_their_text_would_stand() {
    let failures: Vec<String> = HIDDEN
        .iter()
        .filter_map(|case| {
            catch_unwind(AssertUnwindSafe(|| hidden_problem(case)))
                .unwrap_or_else(|_| Some("a premise, the render or the projection panicked".into()))
                .map(|problem| format!("{} ({:?}): {problem}", case.name, case.source))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of the hidden cases map wrong, each line a case, its source, and the points it read \
         against the one it must. No point means the marker is never drawn; another unit or \
         offset draws it away from the hidden text; another holder hides it while the wrong unit \
         is active:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// PJ7. A range that covers some rendered text maps to its page range and to no point, so the page
/// paints its visible part and draws no marker beside it.
#[test]
fn a_partly_hidden_range_maps_to_no_point() {
    let source = "Alpha **bravo** charlie.\n";
    let rendered = render(source, |_| false);
    for needle in ["**bravo**", "o**"] {
        let range = occurrence(source, needle, 0, needle);
        let ranges = std::slice::from_ref(&range);
        let pages = rendered.projection.to_page(&rendered.units, ranges);
        assert_eq!(
            pages.len(),
            1,
            "premise: {needle:?} of {source:?}, {range:?}, covers rendered text in one unit, and \
             maps to {pages:?}"
        );
        let points = rendered.projection.to_points(&rendered.units, ranges);
        assert!(
            points.is_empty(),
            "{needle:?} of {source:?}, {range:?}, covers the rendered text {pages:?}, so it must \
             map to no point, and maps to {points:?}: a marker would stand beside text the page \
             already paints"
        );
    }
}

/// PJ8. Two hidden ranges at one point each map to it, so the string carries both and the page,
/// which draws one marker at a point, draws one there.
#[test]
fn hidden_ranges_at_one_point_each_map_to_it() {
    let source = "See [x](foxtrot-foxtrot) here.\n";
    let rendered = render(source, |_| false);
    let ranges = [0, 1].map(|nth| occurrence(source, "foxtrot", nth, "foxtrot"));
    let pages = rendered.projection.to_page(&rendered.units, &ranges);
    assert!(
        pages.is_empty(),
        "premise: both foxtrots of {source:?}, {ranges:?}, lie in the link's address, which \
         renders no text, and they map to {pages:?}"
    );
    let (first, last) = holding(&rendered.units, 1, "foxtrot");
    let want = PagePoint {
        first,
        last,
        offset: u32::try_from("See x".len()).expect("a short text"),
        source_first: first,
        source_last: last,
    };
    let points = rendered.projection.to_points(&rendered.units, &ranges);
    assert_eq!(
        points,
        [want, want],
        "both foxtrots of {source:?}, {ranges:?}, must map to the point after `See x` in unit \
         {first}-{last}, one point each; left is the points they map to. One point drops a \
         match; two different points draw two markers where the text stands once"
    );
}

/// A fixture of every block kind a preview's text holds or leaves out: front matter in `---`, a
/// link, inline markup, a soft break, hard breaks of both kinds, a quote, lists with a task item,
/// a table with an empty cell, a code block with an empty line, a footnote, a raw-markup block,
/// an image, comments, math and a rule.
const BLOCKS: &str = include_str!("testdata/preview-text/blocks.markdown");

/// A fixture of front matter in `+++` and a paragraph.
const TOML_FRONT_MATTER: &str = include_str!("testdata/preview-text/toml-front-matter.markdown");

/// A source whose one block is raw markup, which has no line with no text core holds for it.
const RAW_ONLY: &str = "<div>x</div>\n";

/// [`BLOCKS`]'s text: the rendered text a web view read off each block of its page, split into
/// lines by specs/preview-navigation.md#the-text.
const BLOCKS_LINES: [&str; 30] = [
    "---",
    "title: Front",
    "tags: [a, b]",
    "---",
    "Heading one",
    "click this link and more",
    "press x now",
    "soft break here",
    "hard",
    "break",
    "twice",
    "quoted para",
    "item one",
    "item two",
    "nested",
    "task item",
    "first",
    "second",
    "a",
    "b",
    "c",
    "d",
    "f",
    "fn main() {",
    "",
    "}",
    "Text with a note1 and & entity.",
    "The footnote text.",
    "an inline  comment",
    "Math  inline.",
];

/// [`TOML_FRONT_MATTER`]'s text, read as [`BLOCKS_LINES`] is.
const TOML_LINES: [&str; 4] = ["+++", "title = \"Front\"", "+++", "Body."];

/// PJ9. A preview's text is one line per block of rendered text, as the page shows that block: a
/// soft break a space, each hard break and each line end of a code block, front matter's among
/// them, ending a line, each table cell a line of its own, the checkbox's line feed and every
/// block with no rendered text left out. A text with no line is one empty line.
#[test]
fn a_previews_text_holds_each_block_as_its_page_shows_it() {
    let cases: [(&str, &str, &[&str]); 3] = [
        ("blocks.markdown", BLOCKS, &BLOCKS_LINES),
        ("toml-front-matter.markdown", TOML_FRONT_MATTER, &TOML_LINES),
        ("a raw-markup block alone", RAW_ONLY, &[""]),
    ];
    for (name, source, want) in cases {
        let lines = render_body_with_projection(source, &[]).text.lines;
        assert_eq!(
            lines, want,
            "{name}'s preview text, left, must be the lines its page shows, right. `soft` and \
             `break here` apart mean a soft break ended a line; `hard break twice` as one line \
             that a hard break did not; the cells run together that a cell started no line; no \
             empty line between `fn main() {{` and `}}` that the code block's empty line was \
             dropped; a space or a line feed before `task item` that the checkbox's line feed \
             was kept; no line at all for the raw-markup block, with no text core holds for it, \
             that a text with no line holds no line"
        );
    }
}

/// What [`text_problems`] found of one line of a preview's text, which the range from it into
/// the next line is judged by.
struct JudgedLine {
    /// The page range the whole line maps to, `None` for an empty line.
    whole: Option<PageRange>,
    /// The page ranges the line with its end must map to.
    with_end: Vec<PageRange>,
}

/// What each of `pages` reads on the page whose units' rendered texts are `texts`, or why it
/// reads nothing.
fn readings(texts: &[UnitText], pages: &[PageRange]) -> Vec<String> {
    pages
        .iter()
        .map(|page| page_text(texts, page).unwrap_or_else(|why| format!("nothing: {why}")))
        .collect()
}

/// What is wrong with how `rendered`'s preview text maps onto its page, a line each.
///
/// Every whole line and every character of it, as a range of the text, must map to one page
/// range in the unit the map gives the line, whose text, with each line feed read as a space, is
/// the bytes the range covers; an empty line's bytes map to none.
///
/// Whether the page holds a line feed after a line is read from the page: after a line with
/// bytes, where its unit's rendered text holds `\n` at the end of the range the whole line maps
/// to; after an empty line that has a unit, which only a code block's empty line is; and after no
/// line of a text with no line. The line end alone must then map to one range of the line's unit
/// that reads `"\n"`: at that end for a line with bytes, and for an empty line just after what the
/// previous line of its unit maps to with its end, or at the unit's start for its first line.
/// Where the page holds no line feed after the line, its end maps to nothing. The line with its
/// end must map to the whole line's range, one byte longer when the page holds a line feed after
/// it, which reads the line and then that line feed; an empty line with its end maps as its end
/// alone. A range from a line into the next must map to what the line with its end maps to,
/// followed by the range the next line's whole line maps to, or by nothing when that line is
/// empty. A line whose whole line maps wrong is judged no further.
fn text_problems(rendered: &RenderedBody) -> Vec<String> {
    let texts = unit_texts(&rendered.body);
    let (units, map) = (&rendered.units, &rendered.text.map);
    let offset = |at: usize| u32::try_from(at).expect("a test line is short");
    let maps = |number: u32, span: Range<usize>| {
        let range = TextRange {
            line: number,
            start: offset(span.start),
            end: offset(span.end),
        };
        map.to_page(units, std::slice::from_ref(&range))
    };
    let mut problems = Vec::new();
    // Each line's findings, `None` for a line judged no further.
    let mut judged: Vec<Option<JudgedLine>> = Vec::new();
    // The previous line's unit, and where what it maps to with its end ends, `None` unjudged.
    let mut previous: Option<(Option<Unit>, Option<u32>)> = None;
    for (index, line) in rendered.text.lines.iter().enumerate() {
        let number = u32::try_from(index + 1).expect("a test text has few lines");
        let owner = map.unit_of(units, number);
        let mut whole = None;
        let chars = line.char_indices().map(|(at, c)| at..at + c.len_utf8());
        for span in std::iter::once(0..line.len()).chain(chars) {
            let is_whole = span == (0..line.len());
            let pages = maps(number, span.clone());
            let what = format!("line {number} {line:?}, bytes {span:?}");
            if span.is_empty() {
                if !pages.is_empty() {
                    problems.push(format!("{what} covers no byte and maps to {pages:?}"));
                }
                continue;
            }
            let Some(unit) = owner else {
                problems.push(format!(
                    "{what}: the line has no unit, and maps to {pages:?}"
                ));
                break;
            };
            let [page] = pages.as_slice() else {
                problems.push(format!(
                    "{what} maps to {} page ranges {pages:?}, where it must give one",
                    pages.len()
                ));
                continue;
            };
            if (page.first, page.last) != (unit.first_line, unit.last_line) {
                problems.push(format!(
                    "{what} maps to {page:?}, outside unit {}-{}, which the map gives the line",
                    unit.first_line, unit.last_line
                ));
                continue;
            }
            match page_text(&texts, page) {
                Err(why) => problems.push(format!("{what} maps to {page:?}, which reads {why}")),
                Ok(shown) if shown.replace('\n', " ") != line[span.clone()] => {
                    problems.push(format!(
                        "{what} maps to {page:?}, which reads {shown:?} on the page"
                    ));
                }
                Ok(_) if is_whole => whole = Some(*page),
                Ok(_) => {}
            }
        }
        if !line.is_empty() && whole.is_none() {
            judged.push(None);
            previous = Some((owner, None));
            continue;
        }
        let len = line.len();
        let feed = match whole {
            Some(page) => texts
                .iter()
                .find(|unit| (unit.first, unit.last) == (page.first, page.last))
                .is_some_and(|unit| unit.text.as_bytes().get(page.end as usize) == Some(&b'\n')),
            None => owner.is_some(),
        };
        let held = if feed { "holds" } else { "holds no" };

        let alone = maps(number, len..len + 1);
        let what = format!(
            "line {number} {line:?}'s end alone, bytes {len}..{}, where the page {held} line \
             feed after the line",
            len + 1
        );
        let shown = readings(&texts, &alone);
        if feed {
            // An empty line's end stands just after the line feed its unit's previous line maps
            // to, or at the unit's start for its first line.
            let empty_at = match previous {
                Some((before, end)) if before == owner => end,
                _ => Some(0),
            };
            let right = match (alone.as_slice(), owner) {
                ([page], Some(unit)) => {
                    (page.first, page.last) == (unit.first_line, unit.last_line)
                        && match whole {
                            Some(whole) => page.start == whole.end,
                            None => empty_at.is_none_or(|at| page.start == at),
                        }
                        && shown == ["\n"]
                }
                _ => false,
            };
            if !right {
                let at = match (whole, empty_at) {
                    (Some(w), _) => w.end.to_string(),
                    (None, Some(at)) => at.to_string(),
                    (None, None) => "the line's place".to_string(),
                };
                problems.push(format!(
                    "{what}, maps to {alone:?}, which reads {shown:?}, where it must give one \
                     range of unit {:?} at {at} that reads \"\\n\"",
                    owner.map(|unit| (unit.first_line, unit.last_line))
                ));
            }
        } else if !alone.is_empty() {
            problems.push(format!(
                "{what}, maps to {alone:?}, which reads {shown:?}, where it must map to nothing"
            ));
        }

        let with_end = maps(number, 0..len + 1);
        let what = format!(
            "line {number} {line:?} with its end, bytes 0..{}, where the page {held} line feed \
             after the line",
            len + 1
        );
        let want = match whole {
            Some(page) => vec![PageRange {
                end: page.end + u32::from(feed),
                ..page
            }],
            None => alone,
        };
        if with_end != want {
            problems.push(format!(
                "{what}, maps to {with_end:?}, which reads {:?}, where it must map to {want:?}",
                readings(&texts, &with_end)
            ));
        } else if let [page] = want.as_slice() {
            let tail = if feed { "\n" } else { "" };
            let shown = page_text(&texts, page);
            let body = shown
                .as_deref()
                .ok()
                .and_then(|shown| shown.strip_suffix(tail))
                .map(|body| body.replace('\n', " "));
            if len > 0 && body.as_deref() != Some(line.as_str()) {
                problems.push(format!(
                    "{what}, maps to {page:?}, which reads {shown:?}, where it must read the \
                     line, each line feed a space, followed by {tail:?}"
                ));
            }
        }
        previous = Some((owner, want.last().map(|page| page.end)));
        judged.push(Some(JudgedLine {
            whole,
            with_end: want,
        }));
    }
    let lines = &rendered.text.lines;
    for (index, pair) in judged.windows(2).enumerate() {
        let [Some(this), Some(next)] = pair else {
            continue;
        };
        let number = u32::try_from(index + 1).expect("a test text has few lines");
        let (line, after) = (&lines[index], &lines[index + 1]);
        let end = line.len() + 1 + after.len();
        let pages = maps(number, 0..end);
        let want: Vec<PageRange> = this.with_end.iter().copied().chain(next.whole).collect();
        if pages != want {
            problems.push(format!(
                "line {number} {line:?} into line {} {after:?}, bytes 0..{end}, maps to \
                 {pages:?}, which reads {:?}, where it must map to {want:?}: what line {number} \
                 with its end maps to, then line {}'s whole line",
                number + 1,
                readings(&texts, &pages),
                number + 1
            ));
        }
    }
    problems
}

/// PJ10. Every line of a preview's text, and every character of it, maps through the text's map
/// to one page range of the line's unit that reads, on the page, exactly the text the line shows
/// there, a soft break's line feed where the line shows a space; an empty line's bytes map to
/// none. A line's end maps to the line feed the page holds after the line, as after a hard break
/// and each line of a code block, an empty line of code's just after the line feed of the line
/// before it in its block, and to nothing where the page holds none, as at the end of a table
/// cell or a heading. So the line with its end, and a range from it into the next line,
/// read on the page what the scratch shows, as [`text_problems`] says.
///
/// It runs over the fixtures and over PJ1's generated documents, highlighted as PJ1 highlights
/// them, and writes how many lines it judged to stderr.
#[test]
fn each_line_of_a_previews_text_covers_its_text_on_the_page() {
    for (name, source) in [
        ("blocks.markdown", BLOCKS),
        ("toml-front-matter.markdown", TOML_FRONT_MATTER),
        ("a raw-markup block alone", RAW_ONLY),
    ] {
        let rendered = render_body_with_projection(source, &[]);
        let problems = text_problems(&rendered);
        assert!(
            problems.is_empty(),
            "{name}'s preview text must map each line and each of its characters onto the text \
             the page shows for it; {} ranges map wrong, a line each, with the page range each \
             gives and what that reads. Units' rendered texts {:?}:\n{}",
            problems.len(),
            unit_texts(&rendered.body),
            problems.join("\n")
        );
    }
    let mut failures: Vec<(u64, String)> = Vec::new();
    let mut judged = 0usize;
    for seed in 0..DOCUMENTS {
        let source = document(seed);
        let highlight_all = seed % 2 == 0;
        let outcome = catch_unwind(|| {
            let rendered = render(&source, |index| highlight_all || index % 3 == 0);
            let problems = text_problems(&rendered);
            (rendered.text.lines.len(), problems)
        });
        let Ok((lines, problems)) = outcome else {
            failures.push((
                seed,
                format!("seed {seed}, source {source:?}: the render or the map panicked"),
            ));
            continue;
        };
        judged += lines;
        failures.extend(
            problems
                .into_iter()
                .map(|problem| (seed, format!("seed {seed}, source {source:?}: {problem}"))),
        );
    }
    // Straight to stderr, which libtest does not capture, so a passing run prints it too.
    let _ = writeln!(
        std::io::stderr(),
        "PJ10: {DOCUMENTS} generated documents give {judged} lines of preview text"
    );
    assert!(
        judged > DOCUMENTS as usize,
        "premise: the {DOCUMENTS} generated documents give {judged} lines of preview text, so \
         PJ10 judges almost none"
    );
    let mut seeds: Vec<u64> = failures.iter().map(|&(seed, _)| seed).collect();
    seeds.dedup();
    seeds.truncate(20);
    let shortest = failures
        .iter()
        .map(|(_, failure)| failure)
        .min_by_key(|failure| failure.len());
    assert!(
        failures.is_empty(),
        "{} ranges of the preview texts of {DOCUMENTS} generated documents map wrong; failing \
         seeds, at most 20: {seeds:?}. The failure with the shortest report:\n{}",
        failures.len(),
        shortest.map_or("", String::as_str)
    );
}

/// PJ11. The map answers each unit's first line, the first line it gives that unit, and none for
/// a unit whose rendered text is empty or that has none; and it gives every line of a text a unit
/// but the empty line of a text with no line.
#[test]
fn a_unit_answers_the_line_its_text_starts_at() {
    let rendered = render_body_with_projection(BLOCKS, &[]);
    let (units, map) = (&rendered.units, &rendered.text.map);
    let count = u32::try_from(rendered.text.lines.len()).expect("a test text has few lines");
    let owners: Vec<Option<Unit>> = (1..=count).map(|line| map.unit_of(units, line)).collect();
    let orphans: Vec<u32> = (1..=count)
        .filter(|&line| owners[line as usize - 1].is_none())
        .collect();
    assert!(
        orphans.is_empty(),
        "every line of blocks.markdown's preview text must have a unit; these lines have none: \
         {orphans:?}, of the units {owners:?}"
    );
    let texts = unit_texts(&rendered.body);
    let mut wrong = Vec::new();
    for unit in units {
        let first = owners
            .iter()
            .position(|owner| *owner == Some(*unit))
            .map(|index| u32::try_from(index + 1).expect("a test text has few lines"));
        let answered = map.line_of(units, unit.first_line, unit.last_line);
        let has_text = texts.iter().any(|text| {
            (text.first, text.last) == (unit.first_line, unit.last_line) && !text.text.is_empty()
        });
        if answered != first || answered.is_some() != has_text {
            wrong.push(format!(
                "unit {}-{} answers line {answered:?}, where the first line the map gives it is \
                 {first:?} and its rendered text is {}",
                unit.first_line,
                unit.last_line,
                if has_text {
                    "not empty"
                } else {
                    "empty or none"
                }
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "each unit of blocks.markdown must answer the first line of the preview text the map \
         gives it, and none exactly when its rendered text is empty or absent; these do not:\n{}",
        wrong.join("\n")
    );
    let source_lines: Vec<&str> = BLOCKS.lines().collect();
    let lineless: Vec<&str> = units
        .iter()
        .filter(|unit| {
            map.line_of(units, unit.first_line, unit.last_line)
                .is_none()
        })
        .map(|unit| source_lines[unit.first_line as usize - 1])
        .collect();
    assert_eq!(
        lineless,
        [
            "<div>foxtrot</div>",
            "![alt text](img.png)",
            "<!-- comment -->",
            "***"
        ],
        "the units of blocks.markdown with no line, left by their first source line, must be the \
         raw-markup block, the image's paragraph, the comment and the rule, right"
    );
    for (what, source_line, want) in [
        ("the front matter", 1, 1),
        ("the hard-break paragraph", 15, 9),
        ("the table", 29, 19),
        ("the code block", 34, 24),
    ] {
        let (first, last) = holding(units, source_line, what);
        assert_eq!(
            map.line_of(units, first, last),
            Some(want),
            "{what}, unit {first}-{last} of blocks.markdown, must answer the line its text starts \
             at, right; left is the line it answers"
        );
    }
    let raw = render_body_with_projection(RAW_ONLY, &[]);
    assert_eq!(
        raw.text.map.unit_of(&raw.units, 1),
        None,
        "the one empty line of {RAW_ONLY:?}'s preview text, which holds no unit's text, must have \
         no unit; left is the unit the map gives it"
    );
}

/// [`line_change`] from `old` to `new`, as `(first, last, lines)`.
fn change(old: &[&str], new: &[&str]) -> Option<(usize, usize, Vec<String>)> {
    let owned = |lines: &[&str]| {
        lines
            .iter()
            .map(|line| (*line).to_string())
            .collect::<Vec<_>>()
    };
    line_change(&owned(old), &owned(new)).map(|change| (change.first, change.last, change.lines))
}

/// The change PJ12 wants of a case, as `(first, last, lines)`, or none.
type WantedChange = Option<(usize, usize, &'static [&'static str])>;

/// PJ12. The change between two texts is the run of lines from the first that differs to the
/// last, which replaces `old[first..last]`, and none for equal texts; a common suffix never runs
/// into the common prefix in either text.
#[test]
fn a_line_change_spans_the_lines_from_the_first_that_differs_to_the_last() {
    let cases: [(&str, &[&str], &[&str], WantedChange); 7] = [
        ("equal texts", &["a", "b"], &["a", "b"], None),
        (
            "one line replaced",
            &["a", "b", "c"],
            &["a", "B", "c"],
            Some((1, 2, &["B"])),
        ),
        (
            "one line inserted",
            &["a", "b"],
            &["a", "x", "b"],
            Some((1, 1, &["x"])),
        ),
        (
            "one line removed",
            &["a", "b", "c"],
            &["a", "c"],
            Some((1, 2, &[])),
        ),
        (
            "a repeated line added",
            &["a", "a"],
            &["a", "a", "a"],
            Some((2, 2, &["a"])),
        ),
        (
            "a line between repeats removed",
            &["a", "b", "a"],
            &["a", "a"],
            Some((1, 2, &[])),
        ),
        (
            "the only line replaced",
            &["a"],
            &["b"],
            Some((0, 1, &["b"])),
        ),
    ];
    for (name, old, new, want) in cases {
        let want = want.map(|(first, last, lines)| {
            let lines: Vec<String> = lines.iter().map(|line| (*line).to_string()).collect();
            (first, last, lines)
        });
        assert_eq!(
            change(old, new),
            want,
            "{name}: the change from {old:?} to {new:?}, left as (first, last, lines), must be \
             right. Some for equal texts writes when nothing changed; a run past the changed \
             lines rewrites lines that did not change; a first past last for a repeated line \
             means the suffix ran into the prefix"
        );
    }
}

/// What is wrong with how positions of `rendered`'s page map back to its preview text, a line
/// each.
///
/// The start of the page range each character of a line maps to must map back to that line at
/// the character's byte offset, and the start of what a line's end maps to, where the page holds
/// a line feed after the line, to that line at its length. A position two lines share, the end
/// of a line with no line feed after it and the start of the next line of its unit, as between
/// two table cells, must map to the first of them, at its end.
fn back_problems(rendered: &RenderedBody) -> Vec<String> {
    let (units, map) = (&rendered.units, &rendered.text.map);
    let offset = |at: usize| u32::try_from(at).expect("a test line is short");
    let maps = |line: u32, start: u32, end: u32| {
        map.to_page(units, &[TextRange { line, start, end }])
            .first()
            .copied()
    };
    let mut problems = Vec::new();
    // The previous line's unit, where its whole line's page range ends, and its length.
    let mut previous: Option<((u32, u32), u32, u32)> = None;
    for (index, line) in rendered.text.lines.iter().enumerate() {
        let number = u32::try_from(index + 1).expect("a test text has few lines");
        let len = offset(line.len());
        for (at, c) in line.char_indices() {
            let at = offset(at);
            let Some(page) = maps(number, at, at + 1) else {
                problems.push(format!(
                    "line {number} {line:?}, character {c:?} at {at}: it maps to no page range"
                ));
                continue;
            };
            let shared = at == 0
                && previous.is_some_and(|(unit, end, _)| {
                    unit == (page.first, page.last) && end == page.start
                });
            let want = match previous {
                Some((_, _, before)) if shared => (number - 1, before),
                _ => (number, at),
            };
            let got = map.from_page(units, page.first, page.last, page.start);
            if got != Some(want) {
                problems.push(format!(
                    "line {number} {line:?}, character {c:?} at {at}, maps to {page:?}, whose \
                     start maps back to {got:?}, where it must give {want:?}"
                ));
            }
        }
        if let Some(page) = maps(number, len, len + 1) {
            let got = map.from_page(units, page.first, page.last, page.start);
            if got != Some((number, len)) {
                problems.push(format!(
                    "line {number} {line:?}'s end, the line feed at {page:?}, maps back to \
                     {got:?}, where it must give {:?}",
                    (number, len)
                ));
            }
        }
        previous = maps(number, 0, len).map(|whole| ((whole.first, whole.last), whole.end, len));
    }
    problems
}

/// PJ13. A position on the page maps back through a preview text's map to the line and the
/// byte column that show it: each character of each line, and each line's end where the page
/// holds a line feed after it, as [`back_problems`] says.
///
/// It runs over the fixtures and over PJ1's generated documents, highlighted as PJ1 highlights
/// them.
#[test]
fn a_page_position_maps_back_to_its_line_and_column() {
    for (name, source) in [
        ("blocks.markdown", BLOCKS),
        ("toml-front-matter.markdown", TOML_FRONT_MATTER),
        ("a raw-markup block alone", RAW_ONLY),
    ] {
        let rendered = render_body_with_projection(source, &[]);
        let problems = back_problems(&rendered);
        assert!(
            problems.is_empty(),
            "{name}'s page positions must map back to the line and the column of the preview \
             text that shows them; {} map wrong, a line each, with what each maps back to:\n{}",
            problems.len(),
            problems.join("\n")
        );
    }
    let mut failures: Vec<(u64, String)> = Vec::new();
    for seed in 0..DOCUMENTS {
        let source = document(seed);
        let highlight_all = seed % 2 == 0;
        let rendered = render(&source, |index| highlight_all || index % 3 == 0);
        failures.extend(
            back_problems(&rendered)
                .into_iter()
                .map(|problem| (seed, format!("seed {seed}, source {source:?}: {problem}"))),
        );
    }
    let mut seeds: Vec<u64> = failures.iter().map(|&(seed, _)| seed).collect();
    seeds.dedup();
    seeds.truncate(20);
    let shortest = failures
        .iter()
        .map(|(_, failure)| failure)
        .min_by_key(|failure| failure.len());
    assert!(
        failures.is_empty(),
        "{} page positions of the preview texts of {DOCUMENTS} generated documents map back \
         wrong; failing seeds, at most 20: {seeds:?}. The failure with the shortest report:\n{}",
        failures.len(),
        shortest.map_or("", String::as_str)
    );
}
