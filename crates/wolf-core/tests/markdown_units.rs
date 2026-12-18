//! Tests of the unit table `unit_table` gives a Markdown source, the lines each unit of an
//! edit-in-place pane covers (notes/edit-in-place-plan.md#units): each leaf kind alone and in
//! every container, list items tight, loose and empty, the lines no leaf owns, a source with no
//! leaf, how lines are counted, two leaves on one line, and a seeded property test that the table
//! partitions generated documents. One test pins what the pinned pulldown-cmark emits for a tight
//! list item, a premise of the table.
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

use std::collections::HashMap;
use std::ops::Range;
use std::panic::catch_unwind;

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use wolf_core::markdown::{markdown_options, unit_table};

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

/// U1. Every leaf kind is one unit, alone and in every container and pair of nested containers,
/// and between two paragraphs it is one unit that owns the blank line after it.
///
/// Indented code is left out of the containers whose first line ends in a footnote label: the
/// pinned pulldown-cmark reads `[^1]:     x` as a paragraph, not code. U2 has indented code in a
/// footnote definition.
#[test]
fn each_leaf_is_one_unit_alone_and_in_every_container() {
    let mut wrong = Vec::new();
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
            for (source, want) in [
                (leaf, vec![(1, n)]),
                (between, vec![(1, 2), (3, 3 + n), (4 + n, 4 + n)]),
            ] {
                let found = units(&source);
                if found != want {
                    wrong.push(format!(
                        "{leaf_name} in {wrapper_name}, {source:?}: expected {want:?}, found \
                         {found:?}"
                    ));
                }
            }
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

/// U2. A container holding two leaves gives a unit per leaf, the first owning the blank line
/// between them.
#[test]
fn containers_hold_one_unit_per_leaf() {
    assert_cases(
        &[
            ("> a\n>\n> b\n", &[(1, 2), (3, 3)]),
            ("- a\n\n  b\n", &[(1, 2), (3, 3)]),
            ("[^1]: a\n\n        x\n        y\n", &[(1, 2), (3, 4)]),
            ("> - a\n>\n>   b\n", &[(1, 2), (3, 3)]),
            ("- > a\n  >\n  > b\n", &[(1, 2), (3, 3)]),
            (
                "> [^1]: a\n>\n>         x\n>         y\n",
                &[(1, 2), (3, 4)],
            ),
        ],
        "each source is a container holding two leaves with a blank line between them, which \
         must give a unit per leaf. One unit over every line is the container taken for a leaf.",
    );
}

/// U3. The list of the plan's "Units" section: an item's own text over two lines, two nested
/// items and a second item.
#[test]
fn the_plans_list_example() {
    assert_cases(
        &[(
            "- item one\n  continued\n  - nested a\n  - nested b\n- item two\n",
            &[(1, 2), (3, 3), (4, 4), (5, 5)],
        )],
        "the example's units are lines 1-2, 3, 4 and 5. Fewer units is an item taken whole, \
         nested list included; a unit on line 2 alone is the item's text split at its line break.",
    );
}

/// U4. Each item of a tight list is a unit, as is each paragraph of a loose one; an item's own
/// text is a unit apart from its nested list; and an item's text that resumes after a nested
/// block is a unit of its own.
#[test]
fn tight_and_loose_items() {
    assert_cases(
        &[
            ("- a\n- b\n- c\n", &[(1, 1), (2, 2), (3, 3)]),
            ("- a\n\n- b\n\n- c\n", &[(1, 2), (3, 4), (5, 5)]),
            ("- [ ] a\n- [x] b\n", &[(1, 1), (2, 2)]),
            ("- a\n\n  - b\n\n- c\n", &[(1, 2), (3, 4), (5, 5)]),
            ("- a\n  ```\n  x\n  ```\n  b\n", &[(1, 1), (2, 4), (5, 5)]),
        ],
        "each list must give a unit per item's text and per nested block. Fewer units than \
         expected is text, tight or after a nested block, that no unit starts on.",
    );
}

/// U5. An item with no child block is a unit; an item that holds only a container is none, and
/// its line goes to the unit before it.
#[test]
fn empty_items_and_items_holding_only_a_container() {
    assert_cases(
        &[
            ("- a\n-\n- c\n", &[(1, 1), (2, 2), (3, 3)]),
            ("1. a\n2.\n3. c\n", &[(1, 1), (2, 2), (3, 3)]),
            ("- - a\n", &[(1, 1)]),
            ("p\n\n- >\n  > a\n", &[(1, 3), (4, 4)]),
        ],
        "an empty item must be a unit of its own, and an item holding only a container no unit. \
         A list of two units where three are expected is the empty item missed; a unit starting \
         on line 3 of the last case is the outer item taken for a leaf.",
    );
}

/// U6. Blank lines and a link reference definition belong to the unit before them, and those
/// before the first unit to the first unit.
#[test]
fn blank_lines_and_lines_of_no_leaf_join_the_unit_before() {
    assert_cases(
        &[
            ("\n\na\n\nb\n\n\n", &[(1, 4), (5, 7)]),
            ("a\n\n[r]: /url\n\nb\n", &[(1, 4), (5, 5)]),
            ("[r]: /url\nb\n", &[(1, 2)]),
        ],
        "lines of no leaf must join the unit before them, or the first unit. A first unit that \
         does not start on line 1, or a last that does not end on the last line, leaves lines in \
         no unit; a unit of their own is lines of no leaf taken for one.",
    );
}

/// U7. A source with no leaf, empty, of blank lines only, or of containers and definitions with
/// nothing in them, is one unit over every line, and an empty source is one line.
#[test]
fn a_source_with_no_leaf_is_one_unit() {
    assert_cases(
        &[
            ("", &[(1, 1)]),
            ("\n", &[(1, 1)]),
            (">\n", &[(1, 1)]),
            ("[r]: /url\n", &[(1, 1)]),
            ("\n\n\n", &[(1, 3)]),
            (" \n\t\n", &[(1, 2)]),
        ],
        "a source with no leaf must be one unit over all its lines. An empty table leaves the \
         buffer's lines in no unit; a unit ending past or before the last line miscounts them.",
    );
}

/// U8. A final newline ends the last line and starts no new one, as a Neovim buffer reads it.
#[test]
fn lines_are_counted_as_neovim_counts_them() {
    assert_cases(
        &[
            ("a", &[(1, 1)]),
            ("a\n", &[(1, 1)]),
            ("a\n\n", &[(1, 2)]),
            ("a\n\nb", &[(1, 2), (3, 3)]),
            ("a\n\nb\n", &[(1, 2), (3, 3)]),
        ],
        "each source's last unit must end on its last line as Neovim counts them. A last line \
         one past the expected one counts the final newline as starting a line.",
    );
}

/// U9. An empty nested item indented with a tab is a unit on its own line, though the pinned
/// pulldown-cmark starts its source range at the newline that ends the line before.
#[test]
fn a_tab_indented_empty_item_is_on_its_own_line() {
    assert_cases(
        &[("- a\n\t- b\n\t-\n", &[(1, 1), (2, 2), (3, 3)])],
        "the empty item on line 3 must be a unit on line 3. A table of two units, the second \
         over lines 2-3, is the empty item placed on line 2.",
    );
}

/// U10. A bare carriage return, which pulldown-cmark reads as a line ending and Neovim does not,
/// puts two paragraphs on one line; the later joins the earlier one's unit, and the table still
/// covers every line once. In the second case the later paragraph starts on the last line of an
/// earlier one of two lines.
#[test]
fn leaves_on_one_line_share_the_earlier_unit() {
    assert_cases(
        &[
            ("a\r\rb\n\nc\n", &[(1, 2), (3, 3)]),
            ("a\nb\r\rc\n\nd\n", &[(1, 3), (4, 4)]),
        ],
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
