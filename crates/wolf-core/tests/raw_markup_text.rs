//! Tests of a raw-markup block's text as core holds it (specs/raw-markup-text.md): a body rendered
//! with the text a page read of a block lines each node up with the block's source by content
//! (specs/raw-markup-text.md#lining-up), so a match on lined-up text maps to the page and any
//! other match in the block to its point (specs/edit-in-place-page.md#mapping); a preview's text
//! gives the block one line for each line of its page (specs/raw-markup-text.md#a-previews-lines);
//! and the projection lists the blocks core asks a page about
//! (specs/raw-markup-text.md#the-question).
//!
//! Each test hands `render_body_with_raw` a [`RawTexts`] holding, under a block's source bytes as
//! pulldown-cmark ranges its `HtmlBlock` ([`held`]), the nodes a page answers for it: those a
//! WebKit page read off the same markup, as
//! notes/raw-markup-text-measurements.md#what-a-page-lays-out records. Every expected offset is
//! worked out from those node texts and the test's own source, and every unit from `unit_table`
//! of that source. A test that asserts what the text changes also renders the source with no
//! text, where the block has none, so the assertion cannot pass on the base render.
//!
//! Pure: no Neovim and no web view.
//!
//! | ID | Test |
//! | --- | --- |
//! | RY1 | [`a_lined_up_node_maps_byte_for_byte`] |
//! | RY2 | [`a_match_in_text_that_did_not_line_up_marks_its_units_start`] |
//! | RY3 | [`a_match_in_a_tag_marks_around_the_lined_up_text`] |
//! | RY4 | [`a_word_that_stands_earlier_lines_up_there`] |
//! | RY5 | [`a_raw_blocks_lines_are_the_lines_its_page_shows`] |
//! | RY6 | [`each_raw_line_covers_its_text_on_the_page`] |
//! | RY7 | [`a_comment_block_is_never_asked`] |
//! | RY8 | [`a_click_on_lined_up_text_lands_on_its_byte`] |
//! | RY9 | [`the_scratch_takes_raw_lines_in_unit_order`] |

use pulldown_cmark::{Event, Parser, Tag};
use wolf_core::markdown::preview_text::{line_change, LineChange, TextRange};
use wolf_core::markdown::projection::{PagePoint, PageRange, Side, SourcePosition, SourceRange};
use wolf_core::markdown::raw_text::{RawNode, RawTexts};
use wolf_core::markdown::{
    markdown_options, render_body_with_projection, render_body_with_raw, unit_table, RenderedBody,
    Unit,
};

/// A paragraph, the block `<div>foxtrot</div>` and a paragraph: units `1-2`, `3-4` and `5-5`.
const FOXTROT: &str = "Alpha.\n\n<div>foxtrot</div>\n\nBravo.\n";

/// [`FOXTROT`] with a character reference in its block, whose node `kilo & lima` stands nowhere
/// in the block's source.
const KILO: &str = "Alpha.\n\n<div>kilo &amp; lima</div>\n\nBravo.\n";

/// [`FOXTROT`] with a block whose text `note` also stands earlier, in its attribute.
const NOTE: &str = "Alpha.\n\n<div class=\"note\">note</div>\n\nBravo.\n";

/// [`FOXTROT`] with a block of one HTML comment after the `<div>`: units `1-2`, `3-4`, `5-6` and
/// `7-7`.
const COMMENTED: &str = "Alpha.\n\n<div>foxtrot</div>\n\n<!-- tango -->\n\nBravo.\n";

/// The raw-markup blocks of the active-range fixture `raw-text.markdown` whose page shows text, in
/// its order.
const BLOCKS: &str = "<div>foxtrot</div>\n\n<div><p>alpha</p><p>bravo</p></div>\n\n\
                      <div>charlie<br>delta</div>\n\n<pre>echo   golf\n  hotel</pre>\n\n\
                      <div>india\njuliet</div>\n\n<div>kilo &amp; lima</div>\n\n\
                      <div><script>var mike = 1;</script><style>.november{}</style>\
                      <span style=\"display:none\">oscar</span>papa</div>\n\n\
                      <div><details><summary>quebec</summary>romeo</details>sierra</div>\n";

/// A node that starts a line of the page and whose white space collapses.
fn line(text: &str) -> RawNode {
    RawNode {
        text: text.to_owned(),
        starts_line: true,
        kept: false,
    }
}

/// A node that starts a line of the page and keeps its white space, as in a `pre`.
fn kept_line(text: &str) -> RawNode {
    RawNode {
        text: text.to_owned(),
        starts_line: true,
        kept: true,
    }
}

/// A node that goes on the line of the node before it, its white space collapsing.
fn run(text: &str) -> RawNode {
    RawNode {
        text: text.to_owned(),
        starts_line: false,
        kept: false,
    }
}

/// The source bytes of each raw-markup block of `source`, in document order: the range of each
/// `Start(HtmlBlock)` event pulldown-cmark gives under core's options, which core keys a block's
/// text by.
fn block_bytes(source: &str) -> Vec<&str> {
    Parser::new_ext(source, markdown_options())
        .into_offset_iter()
        .filter(|(event, _)| matches!(event, Event::Start(Tag::HtmlBlock)))
        .map(|(_, range)| &source[range])
        .collect()
}

/// The texts of `answers`, each a word that stands in one raw-markup block of `source` and the
/// nodes that block's page answers, held under that block's bytes.
fn held(source: &str, answers: &[(&str, Vec<RawNode>)]) -> RawTexts {
    let blocks = block_bytes(source);
    let mut raw = RawTexts::default();
    for (word, nodes) in answers {
        let found: Vec<&&str> = blocks.iter().filter(|b| b.contains(word)).collect();
        let [block] = found[..] else {
            panic!("premise: {word:?} stands in one raw-markup block of {source:?}: {blocks:?}");
        };
        raw.insert(block, nodes.clone());
    }
    raw
}

/// `source` rendered with the texts of `answers`, as [`held`] holds them.
fn rendered(source: &str, answers: &[(&str, Vec<RawNode>)]) -> RenderedBody {
    render_body_with_raw(source, &[], &held(source, answers))
}

/// The unit of `source` that holds the one line `word` stands on.
fn unit_of(source: &str, word: &str) -> Unit {
    let lines: Vec<u32> = source
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(word))
        .map(|(i, _)| u32::try_from(i + 1).expect("a test's lines fit a u32"))
        .collect();
    let [line] = lines[..] else {
        panic!("premise: {word:?} stands on one line of {source:?}, not {lines:?}");
    };
    unit_table(source)
        .into_iter()
        .find(|u| u.first_line <= line && line <= u.last_line)
        .unwrap_or_else(|| panic!("premise: a unit of {source:?} holds line {line}"))
}

/// Every occurrence of `needle` in `source`, each as the source range of its own line.
fn ranges_of(source: &str, needle: &str) -> Vec<SourceRange> {
    let mut out = Vec::new();
    for (index, text) in source.lines().enumerate() {
        for (at, _) in text.match_indices(needle) {
            let start = u32::try_from(at).expect("a test's lines fit a u32");
            out.push(SourceRange {
                line: u32::try_from(index + 1).expect("a test's lines fit a u32"),
                start,
                end: start + u32::try_from(needle.len()).expect("a needle fits a u32"),
            });
        }
    }
    out
}

/// `pages` as `[first, last, start, end]`.
fn quads(pages: &[PageRange]) -> Vec<[u32; 4]> {
    pages
        .iter()
        .map(|p| [p.first, p.last, p.start, p.end])
        .collect()
}

/// The point at `offset` of `unit`, whose own source holds the range.
fn point(unit: Unit, offset: u32) -> PagePoint {
    PagePoint {
        first: unit.first_line,
        last: unit.last_line,
        offset,
        source_first: unit.first_line,
        source_last: unit.last_line,
    }
}

/// What `body` maps `ranges` to: the page ranges as [`quads`] and the points.
fn mapped(body: &RenderedBody, ranges: &[SourceRange]) -> (Vec<[u32; 4]>, Vec<PagePoint>) {
    (
        quads(&body.projection.to_page(&body.units, ranges)),
        body.projection.to_points(&body.units, ranges),
    )
}

/// RY1. In [`FOXTROT`] rendered with the node `foxtrot`, the match of `foxtrot` in the block maps
/// to bytes 0 to 7 of the block's rendered text and to no point; rendered with no text it maps to
/// no range and to a point.
#[test]
fn a_lined_up_node_maps_byte_for_byte() {
    let block = unit_of(FOXTROT, "foxtrot");
    let ranges = ranges_of(FOXTROT, "foxtrot");
    let base = render_body_with_projection(FOXTROT, &[]);
    let (pages, points) = mapped(&base, &ranges);
    assert_eq!(
        (pages.len(), points.len()),
        (0, 1),
        "premise: rendered with no text, the block has none, so the match of foxtrot {ranges:?} \
         maps to no page range and one point; left is (page ranges, points)"
    );
    let body = rendered(FOXTROT, &[("foxtrot", vec![line("foxtrot")])]);
    let want = [block.first_line, block.last_line, 0, 7];
    assert_eq!(
        mapped(&body, &ranges),
        (vec![want], Vec::new()),
        "rendered with the node foxtrot, the match of foxtrot {ranges:?} must map to {want:?}, \
         the node's bytes in the block's text, and to no point; left is (page ranges, points). \
         No range and a point mean the node did not line up with the block's source"
    );
}

/// RY2. In [`KILO`] rendered with the node `kilo & lima`, which stands nowhere in the block's
/// source, the match of `lima` maps to no range and to a point at offset 0 of its own unit, the
/// block, which has rendered text though none of it lined up.
#[test]
fn a_match_in_text_that_did_not_line_up_marks_its_units_start() {
    let block = unit_of(KILO, "lima");
    let ranges = ranges_of(KILO, "lima");
    let body = rendered(KILO, &[("lima", vec![line("kilo & lima")])]);
    assert_eq!(
        mapped(&body, &ranges),
        (Vec::new(), vec![point(block, 0)]),
        "the match of lima {ranges:?} in a block whose one node did not line up must map to no \
         range and to the start of the block {block:?}; left is (page ranges, points). A point \
         in the unit after it means the block was read as having no rendered text"
    );
}

/// RY3. In [`FOXTROT`] rendered with the node `foxtrot`, the match of `div` in the opening tag
/// maps to the point before the lined-up text, offset 0, and the one in the closing tag to the
/// point after it, offset 7.
#[test]
fn a_match_in_a_tag_marks_around_the_lined_up_text() {
    let block = unit_of(FOXTROT, "foxtrot");
    let ranges = ranges_of(FOXTROT, "div");
    assert_eq!(
        ranges.len(),
        2,
        "premise: div stands twice in {FOXTROT:?}, in each tag; left is its ranges {ranges:?}"
    );
    let body = rendered(FOXTROT, &[("foxtrot", vec![line("foxtrot")])]);
    assert_eq!(
        mapped(&body, &ranges),
        (Vec::new(), vec![point(block, 0), point(block, 7)]),
        "the matches of div {ranges:?} must map to no range and to the points before and after \
         the lined-up foxtrot, offsets 0 and 7 of the block {block:?}; left is (page ranges, \
         points). A second point at 0 means the point after the text was taken from its start"
    );
}

/// RY4. In [`NOTE`] rendered with the node `note`, the node lines up with the first `note` of the
/// block's source, in the attribute, as specs/raw-markup-text.md#lining-up states: the match
/// there paints bytes 0 to 4 of the block's text, and the match of the text the page shows maps
/// to the point after it, offset 4.
#[test]
fn a_word_that_stands_earlier_lines_up_there() {
    let block = unit_of(NOTE, "note");
    let ranges = ranges_of(NOTE, "note");
    let [attribute, text] = ranges[..] else {
        panic!("premise: note stands twice in {NOTE:?}; left is its ranges {ranges:?}");
    };
    let body = rendered(NOTE, &[("note", vec![line("note")])]);
    let want = [block.first_line, block.last_line, 0, 4];
    assert_eq!(
        (mapped(&body, &[attribute]), mapped(&body, &[text])),
        (
            (vec![want], Vec::new()),
            (Vec::new(), vec![point(block, 4)])
        ),
        "the attribute's note {attribute:?} must paint {want:?}, and the shown note {text:?} map \
         to the point after it, offset 4 of the block {block:?}; left is (page ranges, points) \
         of each. The shown note painted and the attribute's a point means the node lined up \
         with its last place in the source, not its first"
    );
}

/// RY5. A raw-markup block's lines in a preview's text are the lines its page shows: each node
/// that starts a line starts one, a kept node's line feed ends its line and its spaces stand, and
/// collapsed white space is one space between text and none at a line's ends, across nodes.
#[test]
fn a_raw_blocks_lines_are_the_lines_its_page_shows() {
    let base = render_body_with_projection(BLOCKS, &[]).text.lines;
    assert_eq!(
        base,
        [""],
        "premise: rendered with no text, blocks of raw markup alone give no line, which Neovim \
         holds as one empty line; left is the lines"
    );
    let answers = [
        ("foxtrot", vec![line("foxtrot")]),
        ("alpha", vec![line("alpha"), line("bravo")]),
        ("charlie", vec![line("charlie"), line("delta")]),
        ("echo", vec![kept_line("echo   golf\n  hotel")]),
        ("india", vec![line("india\njuliet")]),
        ("kilo", vec![line("kilo & lima")]),
        ("papa", vec![line("papa")]),
        ("quebec", vec![line("quebec"), line("sierra")]),
    ];
    let want = [
        "foxtrot",
        "alpha",
        "bravo",
        "charlie",
        "delta",
        "echo   golf",
        "  hotel",
        "india juliet",
        "kilo & lima",
        "papa",
        "quebec",
        "sierra",
    ];
    assert_eq!(
        rendered(BLOCKS, &answers).text.lines,
        want,
        "the preview's text of the blocks, left, must be the lines their pages show, right. \
         `alphabravo` means a node that starts a line started none; `echo   golf   hotel` that \
         a kept line feed read as a space; `india\\njuliet` or a line feed kept in `india juliet` \
         that collapsed white space kept its bytes"
    );

    let split = "<div>lima <span> mike</span></div>\n";
    let lines = rendered(split, &[("lima", vec![line("lima "), run(" mike")])])
        .text
        .lines;
    assert_eq!(
        lines,
        ["lima mike"],
        "the nodes `lima ` and ` mike` on one line must give one line with one space between, \
         right; left is the lines. Two spaces mean the run across the nodes did not collapse, \
         and a space at an end that it was not dropped there"
    );
}

/// RY6. The block `<div>romeo   sierra</div>`, whose line is `romeo sierra`, maps `sierra`, bytes
/// 6 to 12 of the line, to bytes 8 to 14 of its node's text on the page, past the run of three
/// spaces its one space stands for, and byte 8 of the page back to line 1, column 6.
#[test]
fn each_raw_line_covers_its_text_on_the_page() {
    let source = "<div>romeo   sierra</div>\n";
    let block = unit_of(source, "romeo");
    let body = rendered(source, &[("romeo", vec![line("romeo   sierra")])]);
    assert_eq!(
        body.text.lines,
        ["romeo sierra"],
        "premise: the node `romeo   sierra` collapses to one line with one space; left is the \
         lines"
    );
    let sierra = TextRange {
        line: 1,
        start: 6,
        end: 12,
    };
    let pages = quads(&body.text.map.to_page(&body.units, &[sierra]));
    let back = body
        .text
        .map
        .from_page(&body.units, block.first_line, block.last_line, 8);
    let want = [block.first_line, block.last_line, 8, 14];
    assert_eq!(
        (pages, back),
        (vec![want], Some((1, 6))),
        "sierra, {sierra:?}, must map to {want:?}, its bytes in the node `romeo   sierra`, and \
         page offset 8 back to line 1, column 6; left is (page ranges, the position offset 8 maps \
         back to). A range from 6 means the space was mapped as one byte, not the run it stands \
         for"
    );
}

/// RY7. Core asks about a raw-markup block with no text it holds, never about a block of HTML
/// comments alone, and not about one whose text it holds: in [`COMMENTED`], rendered with no
/// text, the projection lists the `<div>`'s unit and not the comment's, and rendered with the
/// `<div>`'s text, neither.
#[test]
fn a_comment_block_is_never_asked() {
    let units = unit_table(COMMENTED);
    let index = |word: &str| {
        let unit = unit_of(COMMENTED, word);
        u32::try_from(
            units
                .iter()
                .position(|u| *u == unit)
                .expect("unit_of gives a unit"),
        )
        .expect("a test's units fit a u32")
    };
    let (div, comment) = (index("foxtrot"), index("tango"));
    let base = render_body_with_projection(COMMENTED, &[]);
    assert_eq!(
        base.projection.pending(),
        [div],
        "with no text held, the units core asks about must be the <div>'s, {div}, and not the \
         comment's, {comment}; left is the projection's pending units"
    );
    let body = rendered(COMMENTED, &[("foxtrot", vec![line("foxtrot")])]);
    assert_eq!(
        body.projection.pending(),
        [] as [u32; 0],
        "with the <div>'s text held, no unit is left to ask about; left is the projection's \
         pending units. {div} means a block whose text core holds is asked again"
    );
}

/// RY8. A click on lined-up text lands on its byte: offset 2 of `foxtrot` in [`FOXTROT`] maps to
/// column 7 of the block's line, and offset 2 of `kilo & lima` in [`KILO`], which did not line
/// up, to column 0, the block's first byte, since no text in it lined up.
#[test]
fn a_click_on_lined_up_text_lands_on_its_byte() {
    let block = unit_of(FOXTROT, "foxtrot");
    let body = rendered(FOXTROT, &[("foxtrot", vec![line("foxtrot")])]);
    let lined = body.projection.to_source(
        &body.units,
        block.first_line,
        block.last_line,
        2,
        Side::Start,
    );
    let kilo = unit_of(KILO, "kilo");
    let body = rendered(KILO, &[("kilo", vec![line("kilo & lima")])]);
    let unlined =
        body.projection
            .to_source(&body.units, kilo.first_line, kilo.last_line, 2, Side::Start);
    let at = |line: u32, col: u32| Some(SourcePosition { line, col });
    assert_eq!(
        (lined, unlined),
        (at(block.first_line, 7), at(kilo.first_line, 0)),
        "a click at offset 2 of lined-up foxtrot must land on its byte, column 7 of line {}, and \
         one at offset 2 of `kilo & lima`, which did not line up, on the block's first byte; \
         left is where each lands. Column 0 for foxtrot means its node did not line up",
        block.first_line
    );
}

/// RY9. The scratch takes a raw-markup block's line in its unit's place: [`FOXTROT`]'s text,
/// `Alpha.` and `Bravo.` with no text held, is `Alpha.`, `foxtrot` and `Bravo.` with it, and the
/// write from the one to the other replaces no line and puts `foxtrot` at line 1.
#[test]
fn the_scratch_takes_raw_lines_in_unit_order() {
    let base = render_body_with_projection(FOXTROT, &[]).text.lines;
    let with = rendered(FOXTROT, &[("foxtrot", vec![line("foxtrot")])])
        .text
        .lines;
    let want = LineChange {
        first: 1,
        last: 1,
        lines: vec!["foxtrot".to_owned()],
    };
    assert_eq!(
        (base.as_slice(), with.as_slice(), line_change(&base, &with)),
        (
            &["Alpha.".to_owned(), "Bravo.".to_owned()][..],
            &[
                "Alpha.".to_owned(),
                "foxtrot".to_owned(),
                "Bravo.".to_owned()
            ][..],
            Some(want)
        ),
        "the text with no block text, the text with it, and the write between them must be \
         `Alpha.` and `Bravo.`, then foxtrot between them, then foxtrot put at 0-based line 1 \
         replacing nothing; left is each. foxtrot last means the block's line was not put in its \
         unit's place"
    );
}
