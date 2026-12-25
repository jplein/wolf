//! Tests of the unit table `unit_table` gives a Markdown source, the lines each unit of an
//! edit-in-place pane covers (notes/edit-in-place-plan.md#units): each leaf kind alone and in
//! every container, list items tight, loose and empty, the lines no leaf owns, a source with no
//! leaf, how lines are counted, two leaves on one line, and a seeded property test that the table
//! partitions generated documents. One test pins what the pinned pulldown-cmark emits for a tight
//! list item, a premise of the table.
//!
//! The rest test the unit tags `render_body` writes into a page, which name each unit of that
//! table (specs/markdown-stylesheet.md#unit-tags), over the same sources and generated documents:
//! the start tags name the table's units in order, each once; each start span and start comment
//! is ended before the next start; each leaf's tag sits on what its kind puts it on; the nodes
//! between a pair are the unit's own; no tag carries a position marker's attributes; and the
//! markup is pulldown-cmark's but for the tags. [`unit_tags`] reads the tags of a body for all of
//! them, taking only those that carry the key the body declares
//! (specs/markdown-stylesheet.md#the-key). U22 and U23 test that key: no carrier a document's
//! own markup writes is a tag, and every body opens with the process's key.
//!
//! Pure: no Neovim.
//!
//! | ID | Test |
//! | --- | --- |
//! | U1 | [`each_leaf_is_one_unit_alone_and_in_every_container`] |
//! | U2 | [`containers_hold_one_unit_per_leaf`] |
//! | U3 | [`the_plans_list_example`] |
//! | U4 | [`tight_and_loose_items`] |
//! | U5 | [`empty_items_and_items_holding_only_a_container`] |
//! | U6 | [`blank_lines_and_lines_of_no_leaf_join_the_unit_before`] |
//! | U7 | [`a_source_with_no_leaf_is_one_unit`] |
//! | U8 | [`lines_are_counted_as_neovim_counts_them`] |
//! | U9 | [`a_tab_indented_empty_item_is_on_its_own_line`] |
//! | U10 | [`leaves_on_one_line_share_the_earlier_unit`] |
//! | U11 | [`pulldown_cmark_emits_tight_items_without_paragraphs`] |
//! | U12 | [`generated_documents_partition_into_units`] |
//! | U13 | [`each_leaf_is_tagged_with_its_unit_alone_and_in_every_container`] |
//! | U14 | [`container_and_item_sources_tag_every_unit`] |
//! | U15 | [`leaves_on_one_line_each_carry_their_shared_unit`] |
//! | U16 | [`a_source_with_no_leaf_has_its_two_comments_at_the_start`] |
//! | U17 | [`an_items_own_text_lies_between_its_spans`] |
//! | U18 | [`a_raw_markup_block_lies_between_its_comments`] |
//! | U19 | [`no_tag_carries_a_position_markers_attributes`] |
//! | U20 | [`generated_documents_tag_every_unit`] |
//! | U21 | [`stripping_the_tags_reproduces_a_vanilla_render`] |
//! | U22 | [`authored_carriers_are_no_tags`] |
//! | U23 | [`every_body_opens_with_the_processs_key`] |

use std::collections::HashMap;
use std::ops::Range;
use std::panic::catch_unwind;

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use wolf_core::markdown::parts::without_parts;
use wolf_core::markdown::{markdown_options, unit_key, unit_table, BlockHighlight};

/// [`wolf_core::markdown::render_body`] with the parts taken out: no test here is of the parts,
/// which `markdown_parts.rs` covers.
fn render_body(source: &str, code_highlights: &[Option<BlockHighlight>]) -> String {
    without_parts(&wolf_core::markdown::render_body(source, code_highlights))
}

/// `source`'s unit table as `(first_line, last_line)` pairs.
fn units(source: &str) -> Vec<(u32, u32)> {
    unit_table(source)
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect()
}

/// A source and the unit table it must give.
type Case<'a> = (&'a str, &'a [(u32, u32)]);

/// Each case whose source does not give exactly its table, as `source: expected …, found …`.
fn wrong_cases(cases: &[Case<'_>]) -> Vec<String> {
    cases
        .iter()
        .filter_map(|&(source, want)| {
            let found = units(source);
            (found != want).then(|| format!("{source:?}: expected {want:?}, found {found:?}"))
        })
        .collect()
}

/// Asserts that every case gives its table, `what` saying what the cases have in common and what
/// a wrong table of theirs means.
fn assert_cases(cases: &[Case<'_>], what: &str) {
    let wrong = wrong_cases(cases);
    assert!(
        wrong.is_empty(),
        "{what} Each pair is a unit's (first line, last line), 1-based and inclusive. Wrong \
         cases:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// U1's leaf blocks, each a name and its source lines with no container prefix. A one-item list
/// is tight, so in a list item the paragraph is the item's own text.
const LEAVES: [(&str, &[&str]); 8] = [
    ("paragraph", &["a", "b"]),
    ("ATX heading", &["# h"]),
    ("setext heading", &["h", "==="]),
    ("fenced code", &["```", "x", "```"]),
    ("indented code", &["    x", "    y"]),
    ("HTML block", &["<div>", "x", "</div>"]),
    ("thematic break", &["***"]),
    ("table", &["| a | b |", "|---|---|", "| 1 | 2 |"]),
];

/// U1's containers, each a name, the prefix of a leaf's first line and that of its later lines.
const WRAPPERS: [(&str, &str, &str); 10] = [
    ("none", "", ""),
    ("list item", "- ", "  "),
    ("ordered item", "1. ", "   "),
    ("block quote", "> ", "> "),
    ("footnote definition", "[^1]: ", "    "),
    ("item in quote", "> - ", ">   "),
    ("quote in item", "- > ", "  > "),
    ("item in item", "- - ", "    "),
    ("footnote in quote", "> [^1]: ", ">     "),
    ("quote in footnote", "[^1]: > ", "    > "),
];

/// One of U1's sources: a leaf of [`LEAVES`] under a container of [`WRAPPERS`], alone or between
/// two paragraphs.
struct LeafCase {
    leaf: &'static str,
    wrapper: &'static str,
    source: String,
    /// The unit table the source must give.
    want: Vec<(u32, u32)>,
    /// The leaf's own unit in that table.
    unit: (u32, u32),
}

/// U1's sources: every leaf of [`LEAVES`] under every container of [`WRAPPERS`], alone and
/// between two paragraphs.
///
/// Indented code is left out of the containers whose first line ends in a footnote label: the
/// pinned pulldown-cmark reads `[^1]:     x` as a paragraph, not code. U2 has indented code in a
/// footnote definition.
fn leaf_cases() -> Vec<LeafCase> {
    let mut cases = Vec::new();
    for (leaf_name, lines) in LEAVES {
        for (wrapper_name, first, rest) in WRAPPERS {
            if leaf_name == "indented code" && first.ends_with("[^1]: ") {
                continue;
            }
            let leaf: String = lines
                .iter()
                .enumerate()
                .map(|(i, line)| format!("{}{line}\n", if i == 0 { first } else { rest }))
                .collect();
            let n = u32::try_from(lines.len()).expect("a leaf has few lines");
            let between = format!("before\n\n{leaf}\nafter\n");
            for (source, want, unit) in [
                (leaf, vec![(1, n)], (1, n)),
                (
                    between,
                    vec![(1, 2), (3, 3 + n), (4 + n, 4 + n)],
                    (3, 3 + n),
                ),
            ] {
                cases.push(LeafCase {
                    leaf: leaf_name,
                    wrapper: wrapper_name,
                    source,
                    want,
                    unit,
                });
            }
        }
    }
    cases
}

/// U1. Every leaf kind is one unit, alone and in every container and pair of nested containers,
/// and between two paragraphs it is one unit that owns the blank line after it.
#[test]
fn each_leaf_is_one_unit_alone_and_in_every_container() {
    let mut wrong = Vec::new();
    for case in leaf_cases() {
        let found = units(&case.source);
        if found != case.want {
            wrong.push(format!(
                "{} in {}, {:?}: expected {:?}, found {found:?}",
                case.leaf, case.wrapper, case.source, case.want
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "each leaf, alone, must be one unit over all its lines, and between two paragraphs the \
         middle unit of three, owning the blank line after it. More units than expected is the \
         leaf split; fewer is the leaf merged into a neighbour; the right count with other \
         bounds is lines given to the wrong unit. Wrong cases, each pair a unit's (first line, \
         last line):\n  - {}",
        wrong.join("\n  - ")
    );
}

/// U2's cases: containers holding two leaves.
const U2_CASES: [Case<'static>; 6] = [
    ("> a\n>\n> b\n", &[(1, 2), (3, 3)]),
    ("- a\n\n  b\n", &[(1, 2), (3, 3)]),
    ("[^1]: a\n\n        x\n        y\n", &[(1, 2), (3, 4)]),
    ("> - a\n>\n>   b\n", &[(1, 2), (3, 3)]),
    ("- > a\n  >\n  > b\n", &[(1, 2), (3, 3)]),
    (
        "> [^1]: a\n>\n>         x\n>         y\n",
        &[(1, 2), (3, 4)],
    ),
];

/// U2. A container holding two leaves gives a unit per leaf, the first owning the blank line
/// between them.
#[test]
fn containers_hold_one_unit_per_leaf() {
    assert_cases(
        &U2_CASES,
        "each source is a container holding two leaves with a blank line between them, which \
         must give a unit per leaf. One unit over every line is the container taken for a leaf.",
    );
}

/// U3's case: the list of the plan's "Units" section.
const U3_CASES: [Case<'static>; 1] = [(
    "- item one\n  continued\n  - nested a\n  - nested b\n- item two\n",
    &[(1, 2), (3, 3), (4, 4), (5, 5)],
)];

/// U3. The list of the plan's "Units" section: an item's own text over two lines, two nested
/// items and a second item.
#[test]
fn the_plans_list_example() {
    assert_cases(
        &U3_CASES,
        "the example's units are lines 1-2, 3, 4 and 5. Fewer units is an item taken whole, \
         nested list included; a unit on line 2 alone is the item's text split at its line break.",
    );
}

/// U4's cases: tight and loose lists.
const U4_CASES: [Case<'static>; 5] = [
    ("- a\n- b\n- c\n", &[(1, 1), (2, 2), (3, 3)]),
    ("- a\n\n- b\n\n- c\n", &[(1, 2), (3, 4), (5, 5)]),
    ("- [ ] a\n- [x] b\n", &[(1, 1), (2, 2)]),
    ("- a\n\n  - b\n\n- c\n", &[(1, 2), (3, 4), (5, 5)]),
    ("- a\n  ```\n  x\n  ```\n  b\n", &[(1, 1), (2, 4), (5, 5)]),
];

/// U4. Each item of a tight list is a unit, as is each paragraph of a loose one; an item's own
/// text is a unit apart from its nested list; and an item's text that resumes after a nested
/// block is a unit of its own.
#[test]
fn tight_and_loose_items() {
    assert_cases(
        &U4_CASES,
        "each list must give a unit per item's text and per nested block. Fewer units than \
         expected is text, tight or after a nested block, that no unit starts on.",
    );
}

/// U5's cases: empty items, each on line 2, and items holding only a container.
const U5_CASES: [Case<'static>; 4] = [
    ("- a\n-\n- c\n", &[(1, 1), (2, 2), (3, 3)]),
    ("1. a\n2.\n3. c\n", &[(1, 1), (2, 2), (3, 3)]),
    ("- - a\n", &[(1, 1)]),
    ("p\n\n- >\n  > a\n", &[(1, 3), (4, 4)]),
];

/// U5. An item with no child block is a unit; an item that holds only a container is none, and
/// its line goes to the unit before it.
#[test]
fn empty_items_and_items_holding_only_a_container() {
    assert_cases(
        &U5_CASES,
        "an empty item must be a unit of its own, and an item holding only a container no unit. \
         A list of two units where three are expected is the empty item missed; a unit starting \
         on line 3 of the last case is the outer item taken for a leaf.",
    );
}

/// U6's cases: blank lines and link reference definitions around leaves.
const U6_CASES: [Case<'static>; 3] = [
    ("\n\na\n\nb\n\n\n", &[(1, 4), (5, 7)]),
    ("a\n\n[r]: /url\n\nb\n", &[(1, 4), (5, 5)]),
    ("[r]: /url\nb\n", &[(1, 2)]),
];

/// U6. Blank lines and a link reference definition belong to the unit before them, and those
/// before the first unit to the first unit.
#[test]
fn blank_lines_and_lines_of_no_leaf_join_the_unit_before() {
    assert_cases(
        &U6_CASES,
        "lines of no leaf must join the unit before them, or the first unit. A first unit that \
         does not start on line 1, or a last that does not end on the last line, leaves lines in \
         no unit; a unit of their own is lines of no leaf taken for one.",
    );
}

/// U7's cases: sources with no leaf.
const U7_CASES: [Case<'static>; 6] = [
    ("", &[(1, 1)]),
    ("\n", &[(1, 1)]),
    (">\n", &[(1, 1)]),
    ("[r]: /url\n", &[(1, 1)]),
    ("\n\n\n", &[(1, 3)]),
    (" \n\t\n", &[(1, 2)]),
];

/// U7. A source with no leaf, empty, of blank lines only, or of containers and definitions with
/// nothing in them, is one unit over every line, and an empty source is one line.
#[test]
fn a_source_with_no_leaf_is_one_unit() {
    assert_cases(
        &U7_CASES,
        "a source with no leaf must be one unit over all its lines. An empty table leaves the \
         buffer's lines in no unit; a unit ending past or before the last line miscounts them.",
    );
}

/// U8's cases: sources with and without a final newline.
const U8_CASES: [Case<'static>; 5] = [
    ("a", &[(1, 1)]),
    ("a\n", &[(1, 1)]),
    ("a\n\n", &[(1, 2)]),
    ("a\n\nb", &[(1, 2), (3, 3)]),
    ("a\n\nb\n", &[(1, 2), (3, 3)]),
];

/// U8. A final newline ends the last line and starts no new one, as a Neovim buffer reads it.
#[test]
fn lines_are_counted_as_neovim_counts_them() {
    assert_cases(
        &U8_CASES,
        "each source's last unit must end on its last line as Neovim counts them. A last line \
         one past the expected one counts the final newline as starting a line.",
    );
}

/// U9's case: an empty item on line 3, indented with a tab.
const U9_CASES: [Case<'static>; 1] = [("- a\n\t- b\n\t-\n", &[(1, 1), (2, 2), (3, 3)])];

/// U9. An empty nested item indented with a tab is a unit on its own line, though the pinned
/// pulldown-cmark starts its source range at the newline that ends the line before.
#[test]
fn a_tab_indented_empty_item_is_on_its_own_line() {
    assert_cases(
        &U9_CASES,
        "the empty item on line 3 must be a unit on line 3. A table of two units, the second \
         over lines 2-3, is the empty item placed on line 2.",
    );
}

/// U10's cases: two paragraphs on one line, which a bare carriage return separates.
const U10_CASES: [Case<'static>; 2] = [
    ("a\r\rb\n\nc\n", &[(1, 2), (3, 3)]),
    ("a\nb\r\rc\n\nd\n", &[(1, 3), (4, 4)]),
];

/// U10. A bare carriage return, which pulldown-cmark reads as a line ending and Neovim does not,
/// puts two paragraphs on one line; the later joins the earlier one's unit, and the table still
/// covers every line once. In the second case the later paragraph starts on the last line of an
/// earlier one of two lines.
#[test]
fn leaves_on_one_line_share_the_earlier_unit() {
    assert_cases(
        &U10_CASES,
        "two leaves on one line must share the earlier leaf's unit. Two units starting on one \
         line, or a unit ending before it starts, is the later leaf given a unit of its own.",
    );
}

/// U11. The pinned pulldown-cmark emits a tight list item's text, task marker included, directly
/// inside the item, with no paragraph around it. `unit_table` rests on this, so an upgrade that
/// changes it fails here rather than in a caller of the table.
#[test]
fn pulldown_cmark_emits_tight_items_without_paragraphs() {
    let source = "- [ ] a\n- b\n";
    let found: Vec<Event<'_>> = Parser::new_ext(source, markdown_options()).collect();
    let want = vec![
        Event::Start(Tag::List(None)),
        Event::Start(Tag::Item),
        Event::TaskListMarker(false),
        Event::Text("a".into()),
        Event::End(TagEnd::Item),
        Event::Start(Tag::Item),
        Event::Text("b".into()),
        Event::End(TagEnd::Item),
        Event::End(TagEnd::List(false)),
    ];
    assert_eq!(
        found, want,
        "{source:?} must parse to a tight list whose items hold their text with no paragraph, \
         the first with a task marker. A Paragraph event is pulldown-cmark wrapping tight text; \
         Text(\"[\") in place of TaskListMarker is task lists not enabled."
    );
}

/// The number of documents U12 generates, one per seed from 0.
const DOCUMENTS: u64 = 5_000;

/// U12's container levels, each the prefix of a block's first line and that of its later lines;
/// `n` in a footnote label stands for a number the generator picks.
const CONTAINERS: [(&str, &str); 5] = [
    ("- ", "  "),
    ("1. ", "   "),
    ("> ", "> "),
    ("[^n]: ", "    "),
    ("* ", "\t"),
];

/// The lines U12 puts between blocks: blank, or holding only a quote marker or whitespace.
const BLANKS: [&str; 4] = ["", ">", "  ", "\t"];

/// The SplitMix64 generator, which U12 seeds once per document.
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

/// The lines of one block's body, with no container prefix.
fn body(rng: &mut SplitMix64) -> Vec<&'static str> {
    match rng.below(16) {
        0 if rng.one_in(2) => vec!["alpha"],
        0 => vec!["alpha", "beta gamma"],
        1 => vec!["# h"],
        2 => vec!["h", rng.pick(&["===", "---"])],
        3 => vec!["```", "x", "```"],
        4 => vec!["```", "x"],
        5 => vec!["    x", "    y"],
        6 => vec!["<div>", "x", "</div>"],
        7 => vec![rng.pick(&["***", "---", "___"])],
        8 => vec!["| a | b |", "|---|---|", "| 1 | 2 |"],
        9 => vec!["-"],
        10 => vec!["- [ ] a", "- [x] b"],
        11 => vec!["- - a", "  - b"],
        12 => vec![">"],
        13 => vec!["[r]: /url"],
        14 => vec!["a\tb", "\tc"],
        _ => vec!["$$", "x", "$$"],
    }
}

/// The document of `seed`: blank lines, then blocks, each under a chain of containers, with
/// lazy lines, runs of blank lines after each, and in some documents no final newline.
fn document(seed: u64) -> String {
    let mut rng = SplitMix64(seed);
    let mut source = String::new();
    for _ in 0..rng.below(3) {
        source.push_str(rng.pick(&BLANKS));
        source.push('\n');
    }
    for _ in 0..rng.below(11) {
        let (mut first, mut rest) = (String::new(), String::new());
        for _ in 0..rng.below(4) {
            let (level_first, level_rest) = rng.pick(&CONTAINERS);
            let label = (rng.below(3) + 1).to_string();
            first.push_str(&level_first.replace('n', &label));
            rest.push_str(level_rest);
        }
        for (i, line) in body(&mut rng).into_iter().enumerate() {
            if i == 0 {
                source.push_str(&first);
            } else if !rng.one_in(6) {
                source.push_str(&rest);
            }
            source.push_str(line);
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

/// `source`'s line count as Neovim reads it, an empty source having one line.
fn line_count(source: &str) -> u32 {
    let lines = source.split_inclusive('\n').count().max(1);
    u32::try_from(lines).expect("a generated document has few lines")
}

/// The line of the first byte in `range` that is not ASCII whitespace, or of its start when it
/// has none.
fn first_line(source: &str, range: &Range<usize>) -> u32 {
    let bytes = source.as_bytes();
    let end = range.end.min(bytes.len());
    let start = range.start.min(end);
    let at = bytes[start..end]
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .map_or(start, |offset| start + offset);
    let newlines = bytes[..at].iter().filter(|&&byte| byte == b'\n').count();
    u32::try_from(newlines + 1)
        .expect("a generated document has few lines")
        .min(line_count(source))
}

/// Whether `event` starts a block, so that an item it follows holds no text of its own before it.
fn starts_block(event: &Event<'_>) -> bool {
    matches!(
        event,
        Event::Rule
            | Event::Start(
                Tag::Paragraph
                    | Tag::Heading { .. }
                    | Tag::CodeBlock(_)
                    | Tag::HtmlBlock
                    | Tag::Table(_)
                    | Tag::BlockQuote(_)
                    | Tag::List(_)
                    | Tag::Item
                    | Tag::FootnoteDefinition(_)
            )
    )
}

/// The first line of each leaf U12's oracle finds in `source`, in document order: every
/// paragraph, heading, code block, HTML block, table and thematic break; every empty item; and
/// the text that opens a tight item, which the pinned pulldown-cmark emits directly after the
/// item's start, as U11 pins.
///
/// It finds a subset of the leaves: text that resumes after an item's nested block is a leaf it
/// misses.
fn oracle_leaves(source: &str) -> Vec<u32> {
    let events: Vec<(Event<'_>, Range<usize>)> = Parser::new_ext(source, markdown_options())
        .into_offset_iter()
        .collect();
    let mut leaves = Vec::new();
    for (i, (event, range)) in events.iter().enumerate() {
        let leaf = match event {
            Event::Rule
            | Event::Start(
                Tag::Paragraph
                | Tag::Heading { .. }
                | Tag::CodeBlock(_)
                | Tag::HtmlBlock
                | Tag::Table(_),
            ) => Some(range),
            Event::Start(Tag::Item) => match events.get(i + 1) {
                Some((Event::End(TagEnd::Item), _)) => Some(range),
                Some((next, next_range)) if !starts_block(next) => Some(next_range),
                _ => None,
            },
            _ => None,
        };
        if let Some(range) = leaf {
            leaves.push(first_line(source, range));
        }
    }
    leaves
}

/// What is wrong with `table` as the unit table of `source`, whose oracle leaves start on
/// `leaves`, or `None` when nothing is.
fn table_problem(source: &str, table: &[(u32, u32)], leaves: &[u32]) -> Option<String> {
    let lines = line_count(source);
    let (Some(&(first, _)), Some(&(_, last))) = (table.first(), table.last()) else {
        return Some(format!(
            "(a) the table is empty, where it must cover all {lines} lines"
        ));
    };
    if first != 1 {
        return Some(format!("(a) the first unit starts on line {first}, not 1"));
    }
    for pair in table.windows(2) {
        if pair[1].0 != pair[0].1 + 1 {
            return Some(format!(
                "(a) unit {:?} does not start on the line after unit {:?}: a gap or an overlap",
                pair[1], pair[0]
            ));
        }
    }
    if last != lines {
        return Some(format!(
            "(a) the last unit ends on line {last}, where the source has {lines} lines"
        ));
    }
    if let Some(unit) = table.iter().find(|unit| unit.0 > unit.1) {
        return Some(format!("(b) unit {unit:?} starts after its last line"));
    }
    let mut owner: HashMap<usize, u32> = HashMap::new();
    for &leaf in leaves {
        let Some(index) = table.iter().position(|&(f, l)| f <= leaf && leaf <= l) else {
            return Some(format!(
                "(c) the leaf on line {leaf} lies in no unit, the source having {lines} lines"
            ));
        };
        if index != 0 && table[index].0 != leaf {
            return Some(format!(
                "(c) the leaf on line {leaf} lies inside unit {:?}, which starts on another line",
                table[index]
            ));
        }
        if let Some(earlier) = owner.insert(index, leaf) {
            return Some(format!(
                "(c) the leaves on lines {earlier} and {leaf} both lie in unit {:?}",
                table[index]
            ));
        }
    }
    None
}

/// U12. Over generated documents, the table is a partition of the source's lines (a), each unit's
/// first line is not after its last (b), and every leaf the oracle finds starts a unit, or lies in
/// the first, with no unit holding two (c). Without (c), one unit over the whole document would
/// pass.
///
/// The generator writes no carriage return: U10 puts two leaves on one line with one, which (c)
/// fails by design. The oracle misses some leaves, so a unit that starts on no leaf it found is no
/// failure.
#[test]
fn generated_documents_partition_into_units() {
    let mut failures: Vec<(u64, String)> = Vec::new();
    for seed in 0..DOCUMENTS {
        let source = document(seed);
        let found = catch_unwind(|| units(&source));
        let leaves = oracle_leaves(&source);
        let (problem, table) = match found {
            Ok(table) => (table_problem(&source, &table, &leaves), table),
            Err(_) => (Some("unit_table panicked".to_string()), Vec::new()),
        };
        if let Some(problem) = problem {
            failures.push((
                seed,
                format!(
                    "seed {seed}, source {source:?}: {problem}. Table {table:?}; first lines of \
                     the oracle's leaves {leaves:?}"
                ),
            ));
        }
    }
    let seeds: Vec<u64> = failures.iter().map(|&(seed, _)| seed).take(20).collect();
    let shortest = failures
        .iter()
        .map(|(_, failure)| failure)
        .min_by_key(|failure| failure.len());
    assert!(
        failures.is_empty(),
        "{} of {DOCUMENTS} generated documents gave a wrong unit table; failing seeds, at most 20: \
         {seeds:?}. The failure with the shortest report, each unit a (first line, last line):\n\
         {}",
        failures.len(),
        shortest.map_or("", String::as_str)
    );
}

/// The attribute that opens a unit's nodes, on a leaf's own element or on a start span.
const START_ATTR: &str = "data-wolf-unit=\"";

/// The attribute that closes a unit's nodes, on an end span.
const END_ATTR: &str = "data-wolf-unit-end=\"";

/// The text of a start comment before its unit.
const START_COMMENT: &str = "<!--wolf-unit ";

/// The text of an end comment before its unit.
const END_COMMENT: &str = "<!--/wolf-unit ";

/// What carries a [`UnitTag`] that is a comment rather than an element.
const COMMENT: &str = "comment";

/// The span that declares a body's key, up to the key.
const KEY_OPEN: &str = "<span class=\"wolf-src\" data-wolf-key=\"";

/// The rest of the span that declares a body's key, after the key: the `wbr` it holds, then its
/// end tag.
const KEY_CLOSE: &str = "\"><wbr /></span>";

/// The span that declares `key`, which a body opens with (specs/markdown-stylesheet.md#the-key).
fn key_span(key: &str) -> String {
    format!("{KEY_OPEN}{key}{KEY_CLOSE}")
}

/// The key `body` declares by the span it opens with at byte 0, or `None` when it opens with
/// anything else.
fn declared_key(body: &str) -> Option<&str> {
    let rest = body.strip_prefix(KEY_OPEN)?;
    let key = &rest[..rest.find('"')?];
    rest[key.len()..].starts_with(KEY_CLOSE).then_some(key)
}

/// The `F-L` of a tag's value `value` when it reads `F-L K` with `key` as `K`, or `None`.
fn keyed_unit<'a>(value: &'a str, key: &str) -> Option<&'a str> {
    let (unit, found) = value.split_once(' ')?;
    let (first, last) = unit.split_once('-')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (found == key && digits(first) && digits(last)).then_some(unit)
}

/// One unit tag of a rendered body (specs/markdown-stylesheet.md#unit-tags).
#[derive(Debug, Clone, PartialEq, Eq)]
struct UnitTag {
    /// Whether it opens its unit: an element's attribute, a start span or a start comment.
    start: bool,
    /// The name of the element that carries it, `span` for a marker span, or [`COMMENT`].
    carrier: String,
    /// The unit it names, `F-L` as written before the key.
    unit: String,
    /// The byte range of its start tag or comment in the body.
    at: Range<usize>,
}

impl UnitTag {
    /// The tag for a failure message, as `start p 3-5`.
    fn describe(&self) -> String {
        let side = if self.start { "start" } else { "end" };
        format!("{side} {} {}", self.carrier, self.unit)
    }
}

/// The value of the first `attr` in the start tag `tag`, up to its closing quote.
fn attr_value<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let value = &tag[tag.find(attr)? + attr.len()..];
    Some(&value[..value.find('"')?])
}

/// Every unit tag of `body`, in document order: each start tag holding [`START_ATTR`], read at its
/// first occurrence, or [`END_ATTR`], and each start or end comment, whose value or text reads
/// `F-L K` with the key [`declared_key`] reads as `K`. Every other comment is skipped whole, and
/// a body that declares no key has no tag.
fn unit_tags(body: &str) -> Vec<UnitTag> {
    let Some(key) = declared_key(body) else {
        return Vec::new();
    };
    let mut tags = Vec::new();
    let mut from = 0;
    while let Some(lt) = body[from..].find('<').map(|offset| from + offset) {
        let close = if body[lt..].starts_with("<!--") {
            "-->"
        } else {
            ">"
        };
        let end = body[lt..]
            .find(close)
            .map_or(body.len(), |offset| lt + offset + close.len());
        let text = &body[lt..end];
        let found: Vec<(bool, String, &str)> = if close == "-->" {
            [(true, START_COMMENT), (false, END_COMMENT)]
                .into_iter()
                .filter_map(|(start, prefix)| {
                    let value = text.strip_prefix(prefix)?.strip_suffix("-->")?;
                    Some((start, COMMENT.to_owned(), keyed_unit(value, key)?))
                })
                .collect()
        } else {
            let name: String = text[1..]
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            [(true, START_ATTR), (false, END_ATTR)]
                .into_iter()
                .filter(|_| !name.is_empty())
                .filter_map(|(start, attr)| {
                    let unit = keyed_unit(attr_value(text, attr)?, key)?;
                    Some((start, name.clone(), unit))
                })
                .collect()
        };
        for (start, carrier, unit) in found {
            tags.push(UnitTag {
                start,
                carrier,
                unit: unit.to_owned(),
                at: lt..end,
            });
        }
        from = end;
    }
    tags
}

/// `table` as the `F-L` names its tags must carry.
fn unit_names(table: &[(u32, u32)]) -> Vec<String> {
    table
        .iter()
        .map(|(first, last)| format!("{first}-{last}"))
        .collect()
}

/// What is wrong with `tags` as the tags of a body whose unit table is `table`, or `None`: the
/// start tags must name the table's units in order, each once, and each start span and start
/// comment must be followed by its end, of its kind and unit, before the next start tag.
fn tags_problem(tags: &[UnitTag], table: &[(u32, u32)]) -> Option<String> {
    let starts: Vec<&str> = tags
        .iter()
        .filter(|tag| tag.start)
        .map(|tag| tag.unit.as_str())
        .collect();
    let want = unit_names(table);
    if starts != want {
        return Some(format!(
            "(a) the start tags name {starts:?}, where the table is {want:?}"
        ));
    }
    let mut open: Option<&UnitTag> = None;
    for tag in tags {
        match open {
            Some(opened) if tag.start => {
                return Some(format!(
                    "(b) {} comes before the end of {}",
                    tag.describe(),
                    opened.describe()
                ));
            }
            Some(opened) if opened.carrier == tag.carrier && opened.unit == tag.unit => {
                open = None;
            }
            None if tag.start => {
                if tag.carrier == "span" || tag.carrier == COMMENT {
                    open = Some(tag);
                }
            }
            _ => {
                return Some(format!(
                    "(b) {} ends what no start before it opened; the open start is {}",
                    tag.describe(),
                    open.map_or_else(|| "none".to_owned(), UnitTag::describe)
                ));
            }
        }
    }
    open.map(|opened| format!("(b) {} is never ended", opened.describe()))
}

/// What is wrong with the tags of `source`'s body, rendered plain, against its unit table, or
/// `None`. The body is returned with it.
fn source_tags_problem(source: &str) -> (Option<String>, String) {
    let body = render_body(source, &[]);
    (tags_problem(&unit_tags(&body), &units(source)), body)
}

/// The start tag of `unit` in `tags`, the first when there are several.
fn start_of<'a>(tags: &'a [UnitTag], unit: &str) -> Option<&'a UnitTag> {
    tags.iter().find(|tag| tag.start && tag.unit == unit)
}

/// The end tag of `unit` in `tags`, the first when there are several.
fn end_of<'a>(tags: &'a [UnitTag], unit: &str) -> Option<&'a UnitTag> {
    tags.iter().find(|tag| !tag.start && tag.unit == unit)
}

/// `body` with every `.wolf-src` span that `strip` accepts removed, each span's start tag
/// through its `</span>`.
fn without_wolf_spans(body: &str, strip: impl Fn(&str) -> bool) -> String {
    const OPEN: &str = "<span class=\"wolf-src\"";
    const CLOSE: &str = "</span>";
    let mut kept = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(at) = rest.find(OPEN) {
        let Some(len) = rest[at..].find(CLOSE) else {
            break;
        };
        let span = &rest[at..at + len + CLOSE.len()];
        kept.push_str(&rest[..at]);
        if !strip(span) {
            kept.push_str(span);
        }
        rest = &rest[at + span.len()..];
    }
    kept.push_str(rest);
    kept
}

/// `body` without its position markers, the `.wolf-src` spans with a `wl-` id, so that what a
/// case reads beside a unit tag does not depend on where the position markers sit.
fn without_position_markers(body: &str) -> String {
    without_wolf_spans(body, |span| span.contains("id=\"wl-"))
}

/// U1's containers whose innermost container is a list item, where a paragraph is the item's own
/// text and has no element.
const ITEM_WRAPPERS: [&str; 4] = ["list item", "ordered item", "item in quote", "item in item"];

/// What carries the tag of `leaf`, a leaf of [`LEAVES`], under `wrapper`, one of [`WRAPPERS`].
fn leaf_carrier(leaf: &str, wrapper: &str) -> &'static str {
    match leaf {
        "paragraph" if ITEM_WRAPPERS.contains(&wrapper) => "span",
        "paragraph" => "p",
        "ATX heading" | "setext heading" => "h1",
        "fenced code" | "indented code" => "pre",
        "HTML block" => COMMENT,
        "thematic break" => "hr",
        "table" => "table",
        _ => panic!("the leaf {leaf:?} of LEAVES has no carrier here"),
    }
}

/// U13. Every leaf kind's body, alone and between two paragraphs in every container, tags
/// exactly the units of its table, each on what the leaf's kind puts it on.
#[test]
fn each_leaf_is_tagged_with_its_unit_alone_and_in_every_container() {
    let mut wrong = Vec::new();
    for case in leaf_cases() {
        let body = render_body(&case.source, &[]);
        let tags = unit_tags(&body);
        let unit = format!("{}-{}", case.unit.0, case.unit.1);
        let want = leaf_carrier(case.leaf, case.wrapper);
        let problem = tags_problem(&tags, &units(&case.source)).or_else(|| {
            let carrier = start_of(&tags, &unit).map(|tag| tag.carrier.as_str());
            (carrier != Some(want)).then(|| {
                format!(
                    "(c) the start tag of the leaf's unit {unit} is on {carrier:?}, not {want:?}"
                )
            })
        });
        if let Some(problem) = problem {
            wrong.push(format!(
                "{} in {}, {:?}: {problem}. Body {body:?}",
                case.leaf, case.wrapper, case.source
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "each body must tag exactly the units of its source's table, in order, each once (a), \
         end each span and comment it starts before the next start (b), and put the leaf's tag on \
         its element, or a span for an item's own text, or a comment for an HTML block (c). Wrong \
         cases, {} of them:\n  - {}",
        wrong.len(),
        wrong.join("\n  - ")
    );
}

/// U14. The bodies of U2's to U6's, U8's and U9's sources tag exactly the units of their tables;
/// an empty item is tagged on its `li`; and a heading that declares its own `data-wolf-unit`
/// carries the renderer's first.
#[test]
fn container_and_item_sources_tag_every_unit() {
    let heading = "# h {data-wolf-unit=x}\n";
    let mut wrong = Vec::new();
    for (source, _) in container_and_item_cases()
        .into_iter()
        .chain([(heading, &[][..])])
    {
        if let (Some(problem), body) = source_tags_problem(source) {
            wrong.push(format!("{source:?}: {problem}. Body {body:?}"));
        }
    }
    for (source, unit) in [
        (U5_CASES[0].0, "2-2"),
        (U5_CASES[1].0, "2-2"),
        (U9_CASES[0].0, "3-3"),
    ] {
        let body = render_body(source, &[]);
        let tags = unit_tags(&body);
        let carrier = start_of(&tags, unit).map(|tag| tag.carrier.as_str());
        if carrier != Some("li") {
            wrong.push(format!(
                "{source:?}: (c) the empty item's unit {unit} starts on {carrier:?}, not \"li\". \
                 Body {body:?}"
            ));
        }
    }
    let body = render_body(heading, &[]);
    let first = unit_tags(&body).first().map(|tag| tag.unit.clone());
    if first.as_deref() != Some("1-1") {
        wrong.push(format!(
            "{heading:?}: (d) the heading's first data-wolf-unit is {first:?}, not \"1-1\". Body \
             {body:?}"
        ));
    }
    assert!(
        wrong.is_empty(),
        "each body must tag exactly the units of its source's table, in order, each once (a), \
         end each span and comment it starts before the next start (b), tag an empty item on its \
         li (c), and give a heading's own data-wolf-unit after its unit's (d). Wrong cases:\n  \
         - {}",
        wrong.join("\n  - ")
    );
}

/// U14's sources, those of U2 to U6, U8 and U9.
fn container_and_item_cases() -> Vec<Case<'static>> {
    [
        &U2_CASES[..],
        &U3_CASES,
        &U4_CASES,
        &U5_CASES,
        &U6_CASES,
        &U8_CASES,
        &U9_CASES,
    ]
    .concat()
}

/// U15. Two paragraphs on one line each carry the unit they share.
#[test]
fn leaves_on_one_line_each_carry_their_shared_unit() {
    let mut wrong = Vec::new();
    for ((source, _), want) in U10_CASES
        .into_iter()
        .zip([["1-2", "1-2", "3-3"], ["1-3", "1-3", "4-4"]])
    {
        let body = render_body(source, &[]);
        let found: Vec<String> = unit_tags(&body).iter().map(UnitTag::describe).collect();
        let want: Vec<String> = want.iter().map(|unit| format!("start p {unit}")).collect();
        if found != want {
            wrong.push(format!(
                "{source:?}: expected {want:?}, found {found:?}. Body {body:?}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "each paragraph must carry the unit of its line, a paragraph that starts on a line the \
         one before covers carrying that one's unit. A tag missing is a leaf untagged; a unit \
         of its own is the later paragraph given one the table lacks. Wrong cases:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// U16. The body of a source with no leaf opens with the span that declares its key and then the
/// start and end comment of its one unit, together, and holds no other tag. Position markers are
/// left out of what it opens with.
#[test]
fn a_source_with_no_leaf_has_its_two_comments_at_the_start() {
    let key = unit_key();
    let mut wrong = Vec::new();
    for (source, table) in U7_CASES {
        let [(first, last)] = table else {
            panic!("premise: U7's {source:?} lists one unit, but lists {table:?}");
        };
        let unit = format!("{first}-{last}");
        let pair = format!(
            "{}{START_COMMENT}{unit} {key}-->{END_COMMENT}{unit} {key}-->",
            key_span(key)
        );
        let body = render_body(source, &[]);
        let opens = without_position_markers(&body).starts_with(&pair);
        let found: Vec<String> = unit_tags(&body).iter().map(UnitTag::describe).collect();
        let want = [
            format!("start comment {unit}"),
            format!("end comment {unit}"),
        ];
        if !opens || found != want {
            wrong.push(format!(
                "{source:?}: opens with {pair:?}: {opens}; its tags {found:?}, where they must \
                 be {want:?}. Body {body:?}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "each body of a source with no leaf must open, but for position markers, with the span \
         declaring the key {key:?} and then the two comments of its one unit carrying that key, \
         and hold no other tag. Wrong cases:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// U17. The nodes between a tight item's spans are its own text: the plan's list example keeps
/// its nested list outside them, text that resumes after a nested code block has spans of its
/// own after the block, and a task item's start span opens its item, before the checkbox. Each
/// body is read without its position markers.
#[test]
fn an_items_own_text_lies_between_its_spans() {
    let mut wrong = Vec::new();

    let source = U3_CASES[0].0;
    let body = without_position_markers(&render_body(source, &[]));
    let tags = unit_tags(&body);
    match (start_of(&tags, "1-2"), end_of(&tags, "1-2")) {
        (Some(start), Some(end)) if start.carrier == "span" && end.carrier == "span" => {
            let inside = body.get(start.at.end..end.at.start).unwrap_or_default();
            if !inside.contains("item one")
                || !inside.contains("continued")
                || inside.contains("<ul")
            {
                wrong.push(format!(
                    "{source:?}: between the spans of 1-2 lies {inside:?}, which must hold \
                     \"item one\" and \"continued\" and no \"<ul\""
                ));
            }
        }
        (start, end) => wrong.push(format!(
            "{source:?}: unit 1-2 must open and close with a span; its start is {:?} and its end \
             {:?}. Body without position markers {body:?}",
            start.map(UnitTag::describe),
            end.map(UnitTag::describe)
        )),
    }

    let source = U4_CASES[4].0;
    let body = without_position_markers(&render_body(source, &[]));
    let tags = unit_tags(&body);
    let pre_end = body.find("</pre>");
    match (start_of(&tags, "5-5"), end_of(&tags, "5-5"), pre_end) {
        (Some(start), Some(end), Some(pre_end))
            if start.carrier == "span" && end.carrier == "span" && pre_end < start.at.start =>
        {
            let inside = body.get(start.at.end..end.at.start).unwrap_or_default();
            if inside.strip_prefix("</span>").map(str::trim) != Some("b") {
                wrong.push(format!(
                    "{source:?}: between the spans of 5-5 lies {inside:?}, where it must be the \
                     start span's own `</span>` and then the resumed text \"b\""
                ));
            }
        }
        (start, end, pre_end) => wrong.push(format!(
            "{source:?}: the resumed text's unit 5-5 must open with a span after the code block's \
             `</pre>` at {pre_end:?} and close with a span; its start is {:?} at {:?} and its \
             end {:?}. Body without position markers {body:?}",
            start.map(UnitTag::describe),
            start.map(|tag| tag.at.start),
            end.map(UnitTag::describe)
        )),
    }

    let source = U4_CASES[2].0;
    let body = without_position_markers(&render_body(source, &[]));
    let tags = unit_tags(&body);
    for unit in ["1-1", "2-2"] {
        let placed = start_of(&tags, unit).is_some_and(|start| {
            start.carrier == "span"
                && body[..start.at.start].ends_with("<li>")
                && body[start.at.end..].starts_with("</span><input")
        });
        if !placed {
            wrong.push(format!(
                "{source:?}: the start span of {unit} must come right after its `<li>` and before \
                 the checkbox's `<input`; its start is {:?}. Body without position markers \
                 {body:?}",
                start_of(&tags, unit).map(|tag| (tag.describe(), tag.at.clone()))
            ));
        }
    }

    assert!(
        wrong.is_empty(),
        "a tight item's spans must bound its own text and nothing else. Wrong cases:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// U18's sources, each holding the raw-markup block [`U18_BLOCK`] once, and the block's unit.
const U18_CASES: [(&str, &str); 5] = [
    ("before\n\n<div>\nx\n</div>\n\nafter\n", "3-6"),
    ("<div>\nx\n</div>\n", "1-3"),
    ("> a\n>\n> <div>\n> x\n> </div>\n", "3-5"),
    ("> <div>\n> x\n> </div>\n>\n> a\n", "1-4"),
    ("- <div>\n  x\n  </div>\n", "1-3"),
];

/// The raw-markup block of [`U18_CASES`], as its lines read with no container prefix.
const U18_BLOCK: &str = "<div>\nx\n</div>\n";

/// U18. The text between a raw-markup block's comments is the block's lines exactly, between two
/// paragraphs, alone, last and first in a block quote, and in a list item, and for a block of a
/// comment alone.
#[test]
fn a_raw_markup_block_lies_between_its_comments() {
    let cases = U18_CASES
        .into_iter()
        .map(|(source, unit)| (source, unit, U18_BLOCK))
        .chain([("<!-- note -->\n", "1-1", "<!-- note -->\n")]);
    let mut wrong = Vec::new();
    for (source, unit, block) in cases {
        let body = render_body(source, &[]);
        let tags = unit_tags(&body);
        let (start, end) = (start_of(&tags, unit), end_of(&tags, unit));
        let inside = match (start, end) {
            (Some(start), Some(end))
                if start.carrier == COMMENT
                    && end.carrier == COMMENT
                    && start.at.end <= end.at.start =>
            {
                Some(&body[start.at.end..end.at.start])
            }
            _ => None,
        };
        if inside != Some(block) {
            wrong.push(format!(
                "{source:?}: between the comments of {unit} lies {inside:?}, where it must be \
                 {block:?}; the start is {:?} and the end {:?}. Body {body:?}",
                start.map(UnitTag::describe),
                end.map(UnitTag::describe)
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "a raw-markup block's comments must bound its lines exactly. None between them is a \
         comment missing or out of order; text more or less than the block is a comment placed \
         outside or inside it. Wrong cases:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// What is wrong with the attributes of `body`'s unit tags, or `None`: no start tag holding a
/// unit attribute may hold `data-line` or `data-col`, and no unit span an `id`.
fn attributes_problem(body: &str) -> Option<String> {
    let wrong: Vec<&str> = unit_tags(body)
        .into_iter()
        .filter(|tag| tag.carrier != COMMENT)
        .map(|tag| &body[tag.at])
        .filter(|text| {
            text.contains("data-line")
                || text.contains("data-col")
                || (text.starts_with("<span") && text.contains(" id="))
        })
        .collect();
    (!wrong.is_empty()).then(|| format!("unit tags with a position marker's attributes {wrong:?}"))
}

/// U19. No unit tag carries what a lookup of a position marker reads: over U13's and U14's
/// sources, no start tag holding a unit attribute holds `data-line` or `data-col`, and no unit
/// span an `id`.
#[test]
fn no_tag_carries_a_position_markers_attributes() {
    let sources: Vec<String> = leaf_cases()
        .into_iter()
        .map(|case| case.source)
        .chain(
            container_and_item_cases()
                .into_iter()
                .map(|(source, _)| source.to_owned()),
        )
        .collect();
    let spans = sources
        .iter()
        .map(|source| unit_tags(&render_body(source, &[])))
        .filter(|tags| tags.iter().any(|tag| tag.carrier == "span"))
        .count();
    assert!(
        spans > 0,
        "premise: some of the sources' bodies hold a unit span; none of {} does",
        sources.len()
    );
    let wrong: Vec<String> = sources
        .iter()
        .filter_map(|source| {
            let body = render_body(source, &[]);
            attributes_problem(&body).map(|problem| format!("{source:?}: {problem}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "no unit tag may carry `data-line` or `data-col`, and no unit span an `id`, which a \
         lookup of a `wl-` marker would read. Wrong cases:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// U20. Over U12's generated documents, each body tags exactly the units of its table, ending
/// each span and comment it starts before the next start, and no unit tag carries a position
/// marker's attributes.
#[test]
fn generated_documents_tag_every_unit() {
    let mut failures: Vec<(u64, String)> = Vec::new();
    for seed in 0..DOCUMENTS {
        let source = document(seed);
        let found = catch_unwind(|| {
            let (problem, body) = source_tags_problem(&source);
            problem.or_else(|| attributes_problem(&body).map(|p| format!("(c) {p}")))
        });
        let problem = match found {
            Ok(problem) => problem,
            Err(_) => Some("render_body or unit_table panicked".to_string()),
        };
        if let Some(problem) = problem {
            failures.push((
                seed,
                format!(
                    "seed {seed}, source {source:?}: {problem}. Table {:?}",
                    catch_unwind(|| units(&source)).unwrap_or_default()
                ),
            ));
        }
    }
    let seeds: Vec<u64> = failures.iter().map(|&(seed, _)| seed).take(20).collect();
    let shortest = failures
        .iter()
        .map(|(_, failure)| failure)
        .min_by_key(|failure| failure.len());
    assert!(
        failures.is_empty(),
        "{} of {DOCUMENTS} generated documents were tagged wrong: (a) start tags other than the \
         table's units, (b) a span or comment not ended before the next start, (c) a unit tag \
         with a position marker's attributes. Failing seeds, at most 20: {seeds:?}. The failure \
         with the shortest report, each unit a (first line, last line):\n{}",
        failures.len(),
        shortest.map_or("", String::as_str)
    );
}

/// U21's source: a paragraph with a footnote reference, an aligned table, a rule, a fence whose
/// info string holds both quotes, indented code, a raw-markup block in a block quote, a tight
/// list with a task item, a nested list and an empty item, a loose list and the footnote's
/// definition, which opens with a paragraph, so its label takes the class the renderer floats it
/// by. It holds no heading, whose slug a vanilla render lacks, no math and no two sibling
/// paragraphs, which the renderer classes.
const U21_SOURCE: &str = "alpha bravo[^n] charlie

| left | centre | right |
|:-----|:------:|------:|
| one  | two    | three |

***

```a\"b'c
fenced code
```

    indented code

> <div>
> raw
> </div>

- [ ] task
- item
  - nested
-
- last

+ loose one

+ loose two

[^n]: the note
";

/// `body` with its unit tags and position markers removed: every `.wolf-src` span, every unit
/// comment and every `data-wolf-unit` attribute, and with them a footnote label's
/// `wolf-beside-p`.
fn without_tags(body: &str) -> String {
    let mut rest = without_wolf_spans(body, |_| true);
    for (open, close) in [
        (START_COMMENT, "-->"),
        (END_COMMENT, "-->"),
        (" data-wolf-unit=\"", "\""),
        (" wolf-beside-p", ""),
    ] {
        let mut kept = String::with_capacity(rest.len());
        let mut from = rest.as_str();
        while let Some(at) = from.find(open) {
            let after = &from[at + open.len()..];
            let Some(len) = after.find(close) else {
                break;
            };
            kept.push_str(&from[..at]);
            from = &after[len + close.len()..];
        }
        kept.push_str(from);
        rest = kept;
    }
    rest
}

/// U21. The renderer's markup is pulldown-cmark's but for the tags: [`U21_SOURCE`]'s body, with
/// every position marker, unit span, unit comment, `data-wolf-unit` attribute and footnote label
/// `wolf-beside-p` removed, is pulldown-cmark's own render of it, newlines aside.
///
/// Newlines are compared away because the renderer writes the start tags it tags with none
/// before them.
#[test]
fn stripping_the_tags_reproduces_a_vanilla_render() {
    let body = render_body(U21_SOURCE, &[]);
    assert_eq!(
        tags_problem(&unit_tags(&body), &units(U21_SOURCE)),
        None,
        "premise: the body tags exactly the units of its table, so there is something to strip. \
         Body {body:?}"
    );
    let mut vanilla = String::new();
    pulldown_cmark::html::push_html(
        &mut vanilla,
        Parser::new_ext(U21_SOURCE, markdown_options()),
    );
    let stripped = without_tags(&body).replace('\n', "");
    let vanilla = vanilla.replace('\n', "");
    let at = stripped
        .bytes()
        .zip(vanilla.bytes())
        .position(|(a, b)| a != b)
        .unwrap_or_else(|| stripped.len().min(vanilla.len()));
    let around = |s: &str| -> String {
        let from = at.saturating_sub(60);
        String::from_utf8_lossy(&s.as_bytes()[from..(at + 60).min(s.len())]).into_owned()
    };
    assert!(
        stripped == vanilla,
        "the body without its tags and position markers must be pulldown-cmark's render, \
         newlines removed from both; they first differ at byte {at} of {} and {}. Stripped \
         body there: {:?}; pulldown-cmark's there: {:?}",
        stripped.len(),
        vanilla.len(),
        around(&stripped),
        around(&vanilla)
    );
}

/// U22's and U23's documents, each a name, its source and the authored carriers its body must
/// hold verbatim. Each source's first unit is lines 1 to 2, and the unit after it, lines 3 to 4,
/// writes a carrier that names unit `1-2` in the form a tag of its kind takes: an attribute on a
/// raw-markup block's element, a `.wolf-src` span in a paragraph's inline HTML, and the two
/// comments in a raw-markup block. The active-range and stylesheet fixtures named `authored-*`
/// open with the same documents.
const AUTHORED: [(&str, &str, &[&str]); 3] = [
    (
        "an authored attribute",
        "Alpha paragraph.\n\n<div data-wolf-unit=\"1-2\">Bravo authored</div>\n\nCharlie \
         paragraph.\n",
        &["<div data-wolf-unit=\"1-2\">"],
    ),
    (
        "an authored span",
        "Alpha paragraph.\n\nBravo <span class=\"wolf-src\" data-wolf-unit=\"1-2\"></span>delta \
         follows the span.\n\nCharlie paragraph.\n",
        &["<span class=\"wolf-src\" data-wolf-unit=\"1-2\"></span>"],
    ),
    (
        "authored comments",
        "Alpha paragraph.\n\n<!--wolf-unit 1-2-->Bravo between the comments<!--/wolf-unit \
         1-2-->\n\nCharlie paragraph.\n",
        &["<!--wolf-unit 1-2-->", "<!--/wolf-unit 1-2-->"],
    ),
];

/// U22. No carrier a document's own markup writes is a tag: for each of [`AUTHORED`]'s
/// documents, whose body holds its authored carriers verbatim, the tags that carry the body's key
/// name exactly the units of its table, and unit `1-2`'s start tag is its paragraph's `p`.
#[test]
fn authored_carriers_are_no_tags() {
    let mut wrong = Vec::new();
    for (name, source, carriers) in AUTHORED {
        let body = render_body(source, &[]);
        let missing: Vec<&str> = carriers
            .iter()
            .copied()
            .filter(|carrier| !body.contains(carrier))
            .collect();
        assert!(
            missing.is_empty(),
            "premise: the body of {name} must hold its authored carriers verbatim, so that a \
             reader meets them; it lacks {missing:?}. Body {body:?}"
        );
        let tags = unit_tags(&body);
        let problem = tags_problem(&tags, &units(source)).or_else(|| {
            let carrier = start_of(&tags, "1-2").map(|tag| tag.carrier.as_str());
            (carrier != Some("p"))
                .then(|| format!("(c) the start tag of unit 1-2 is on {carrier:?}, not \"p\""))
        });
        if let Some(problem) = problem {
            wrong.push(format!("{name}, {source:?}: {problem}. Body {body:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "the keyed tags of each body must name exactly the units of its table, in order, each \
         once (a), end each span and comment they start before the next start (b), and open unit \
         1-2 on its paragraph's p (c). Under (a), a table's unit missing is the renderer's tags \
         lacking the key the body declares, and 1-2 listed twice an authored carrier read as a \
         tag. Wrong cases:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// U23. Every body opens, at byte 0, with the span that declares [`unit_key`], 16 lowercase
/// hexadecimal digits, the same key in every body: over U7's sources, [`AUTHORED`]'s and
/// [`U21_SOURCE`].
#[test]
fn every_body_opens_with_the_processs_key() {
    let key = unit_key();
    assert!(
        key.len() == 16
            && key
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "unit_key() must be 16 lowercase hexadecimal digits; it is {key:?}"
    );
    let sources = U7_CASES
        .iter()
        .map(|&(source, _)| source)
        .chain(AUTHORED.iter().map(|&(_, source, _)| source))
        .chain([U21_SOURCE]);
    let want = key_span(key);
    let mut wrong = Vec::new();
    for source in sources {
        let body = render_body(source, &[]);
        if !body.starts_with(&want) {
            let head: String = body.chars().take(want.len() + 40).collect();
            wrong.push(format!(
                "{source:?}: declares {:?}; the body opens {head:?}",
                declared_key(&body)
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "every body must open with exactly {want:?}, unit_key() being {key:?}. A declared key of \
         None is a body that opens with anything else; another key is a key drawn per body. \
         Wrong cases:\n  - {}",
        wrong.join("\n  - ")
    );
}
