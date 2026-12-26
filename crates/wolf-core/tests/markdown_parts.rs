//! Tests of the parts `render_body` writes (specs/markdown-stylesheet.md#parts): the key's span
//! first and outside every part, a part for each top-level block with the markers flushed before
//! it, the parts of a source with no leaf, the blocks each part holds around a document's own
//! markup, on the fixtures under `testdata/parts/`, the parts the edge rules' classes go on,
//! `parts::without_parts`, which takes out only the tags core wrote, the parts table a render
//! records, and that no selector of the embedded sheets finds a part by its place.
//!
//! Pure: no Neovim and no web view. wolf-gnome's `preview_dom.rs` and wolf-macos's
//! `PreviewStylesheetDomTests.swift` parse these bodies in a real page, through
//! `part_metrics`' checks.
//!
//! | ID | Test |
//! | --- | --- |
//! | P1 | [`a_body_has_a_part_for_each_block_after_its_key`] |
//! | P2 | [`an_empty_source_and_one_with_no_leaf_have_one_part`] |
//! | P3 | [`each_fixture_of_a_documents_markup_has_its_parts`] |
//! | P4 | [`without_parts_takes_out_only_the_tags_core_wrote`] |
//! | P5 | [`the_edge_classes_go_on_the_first_and_last_part_that_holds_an_element`] |
//! | P6 | [`no_sheet_finds_a_part_by_its_place`] |
//! | P7 | [`the_table_holds_where_each_part_starts`] |

use std::path::{Path, PathBuf};

use wolf_core::markdown::parts::{without_parts, ELEMENT, FIRST_CLASS, KEY_ATTRIBUTE, LAST_CLASS};
use wolf_core::markdown::{
    preview_head, render_body, render_body_with_projection, render_html, unit_key, unit_table,
    PreviewTheme,
};

/// The variable Bazel names the parts fixtures' runfiles in, separated by spaces.
const FIXTURES_ENV: &str = "WOLF_TEST_PART_FIXTURES";

/// P1's source: a heading and two paragraphs, the last followed by blank lines.
const BLOCKS: &str = "# Title\n\nOne.\n\nTwo.\n\n\n";

/// Each parts fixture's stem, the units each of its parts holds, in order, and whether the body
/// ends with a part's end tag.
const FIXTURE_PARTS: &[(&str, &[&[&str]], bool)] = &[
    ("b-left-open-inline", &[&["1-2"], &["3-4", "5-5"]], false),
    ("br-inline", &[&["1-2"], &["3-3"]], true),
    ("comment-only", &[&["1-2"], &["3-4"], &["5-5"]], true),
    (
        "details-over-blocks",
        &[&["1-2", "3-4", "5-6", "7-8"], &["9-9"]],
        true,
    ),
    ("div-end-alone", &[&["1-2"], &["3-4", "5-6", "7-7"]], false),
    ("div-in-one-block", &[&["1-4"], &["5-5"]], true),
    ("div-inline", &[&["1-2"], &["3-4"], &["5-5"]], true),
    ("div-left-open", &[&["1-2"], &["3-4", "5-6", "7-7"]], false),
    ("div-left-open-inline", &[&["1-2"], &["3-4", "5-5"]], false),
    (
        "no-raw-markup",
        &[&["1-2"], &["3-4"], &["5-5", "6-7"], &["8-8"]],
        true,
    ),
    ("part-end-tag", &[&["1-2"], &["3-4", "5-5"]], false),
    ("part-start-tag", &[&["1-2"], &["3-4", "5-5"]], false),
    ("span-inline", &[&["1-2"], &["3-3"]], true),
    ("span-left-open", &[&["1-2"], &["3-4", "5-5"]], false),
    ("style-left-open", &[&["1-2"], &["3-6"]], false),
    ("sup-inline", &[&["1-2"], &["3-3"]], true),
    ("table-cell-left-open", &[&["1-2"], &["3-4", "5-5"]], false),
];

/// Every `.markdown` fixture of `testdata/parts/` as (file stem, text), sorted by stem: under
/// Bazel the runfiles [`FIXTURES_ENV`] lists, relative to the test's working directory, else the
/// directory beside `CARGO_MANIFEST_DIR`. Panics as a premise when it finds none, so that no test
/// over them passes on an empty read.
fn fixtures() -> Vec<(String, String)> {
    let paths: Vec<PathBuf> = match std::env::var(FIXTURES_ENV) {
        Ok(listed) if !listed.trim().is_empty() => {
            listed.split_whitespace().map(PathBuf::from).collect()
        }
        _ => {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata/parts");
            std::fs::read_dir(&dir)
                .unwrap_or_else(|e| panic!("premise: failed to list {}: {e}", dir.display()))
                .map(|entry| {
                    entry
                        .unwrap_or_else(|e| {
                            panic!("premise: failed to read {}: {e}", dir.display())
                        })
                        .path()
                })
                .collect()
        }
    };
    let mut found: Vec<(String, String)> = paths
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "markdown"))
        .map(|path| {
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_else(|| panic!("premise: {} has no UTF-8 stem", path.display()))
                .to_string();
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("premise: failed to read {}: {e}", path.display()));
            (stem, text)
        })
        .collect();
    found.sort();
    assert!(
        !found.is_empty(),
        "premise: no `.markdown` fixture was read, from {FIXTURES_ENV} under Bazel or from \
         testdata/parts/ under Cargo, so every test over the fixtures would pass on none"
    );
    found
}

/// The span every body opens with, which declares the key.
fn key_span() -> String {
    format!(
        "<span class=\"wolf-src\" data-wolf-key=\"{}\"><wbr /></span>",
        unit_key()
    )
}

/// A part's end tag.
fn end_tag() -> String {
    format!("</{ELEMENT}>")
}

/// Each start tag core may write for a part, beside the classes it carries: none, the first
/// part's, the last part's, and both for a part that is first and last.
fn start_tags() -> Vec<(Vec<String>, String)> {
    [
        vec![],
        vec![FIRST_CLASS],
        vec![LAST_CLASS],
        vec![FIRST_CLASS, LAST_CLASS],
    ]
    .into_iter()
    .map(|classes| {
        let class = if classes.is_empty() {
            String::new()
        } else {
            format!(" class=\"{}\"", classes.join(" "))
        };
        let tag = format!("<{ELEMENT}{class} {KEY_ATTRIBUTE}=\"{}\">", unit_key());
        (classes.into_iter().map(String::from).collect(), tag)
    })
    .collect()
}

/// The keyed start tag at the start of `s`, if any, as its classes and its length.
fn start_tag_at(s: &str) -> Option<(Vec<String>, usize)> {
    start_tags()
        .into_iter()
        .find(|(_, tag)| s.starts_with(tag.as_str()))
        .map(|(classes, tag)| (classes, tag.len()))
}

/// `body`'s parts, each as its classes and its content, and whether the body ends with a part's
/// end tag, which the last content then leaves out. Asserts that the body opens with the key's
/// span and then a part's start tag, and that every other keyed start tag follows a part's end
/// tag, which is where a part ends.
fn body_parts(body: &str) -> (Vec<(Vec<String>, String)>, bool) {
    let key = key_span();
    let rest = body.strip_prefix(key.as_str()).unwrap_or_else(|| {
        panic!(
            "the body must open with the key's span, {key:?}, outside every part: it opens {:?}",
            body.chars().take(160).collect::<String>()
        )
    });
    let (mut classes, len) = start_tag_at(rest).unwrap_or_else(|| {
        panic!(
            "the key's span must be followed by a part's start tag carrying the key, one of \
             {:?}: the body goes on {:?}",
            start_tags()
                .into_iter()
                .map(|(_, tag)| tag)
                .collect::<Vec<_>>(),
            rest.chars().take(160).collect::<String>()
        )
    });
    let end = end_tag();
    let opening = format!("<{ELEMENT}");
    let mut parts = Vec::new();
    let mut content = String::new();
    let mut rest = &rest[len..];
    while let Some(at) = rest.find(&opening) {
        content.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some((next, len)) = start_tag_at(rest) else {
            content.push_str(&opening);
            rest = &rest[opening.len()..];
            continue;
        };
        let ended = content.strip_suffix(end.as_str()).unwrap_or_else(|| {
            panic!(
                "a part's start tag carrying the key must follow a part's end tag, which ends the \
                 part before: part {} reads {content:?} before it",
                parts.len() + 1
            )
        });
        parts.push((std::mem::take(&mut classes), ended.to_string()));
        content.clear();
        classes = next;
        rest = &rest[len..];
    }
    content.push_str(rest);
    let closed = content.ends_with(end.as_str());
    if closed {
        content.truncate(content.len() - end.len());
    }
    parts.push((classes, content));
    (parts, closed)
}

/// The `F-L` of each unit tag in `content` that carries the key, a `data-wolf-unit` or a unit's
/// opening comment, in order, each unit once.
fn units(content: &str) -> Vec<String> {
    let key = unit_key();
    let mut found: Vec<(usize, String)> = Vec::new();
    for (open, close) in [(" data-wolf-unit=\"", "\""), ("<!--wolf-unit ", "-->")] {
        let mut from = 0;
        while let Some(at) = content[from..].find(open) {
            let start = from + at + open.len();
            let Some(len) = content[start..].find(close) else {
                break;
            };
            if let Some((lines, tagged)) = content[start..start + len].split_once(' ') {
                if tagged == key {
                    found.push((start, lines.to_string()));
                }
            }
            from = start + len;
        }
    }
    found.sort();
    let mut named: Vec<String> = Vec::new();
    for (_, lines) in found {
        if !named.contains(&lines) {
            named.push(lines);
        }
    }
    named
}

/// The position marker core writes for `line` and `col`.
fn marker(line: u32, col: u32) -> String {
    format!(
        "<span class=\"wolf-src\" id=\"wl-{line}-{col}\" data-line=\"{line}\" \
         data-col=\"{col}\"></span>"
    )
}

/// How many times `needle` stands in `haystack`.
fn count(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

/// P1. A body of several blocks opens with the key's span and has a part for each block, in
/// source order, each opening with the markers flushed before its block, the first and the last
/// classed, and the markers after the last block in the last part, which ends the body.
#[test]
fn a_body_has_a_part_for_each_block_after_its_key() {
    let body = render_body(BLOCKS, &[]);
    let (parts, closed) = body_parts(&body);
    let named: Vec<Vec<String>> = parts.iter().map(|(_, content)| units(content)).collect();
    assert_eq!(
        named,
        vec![vec!["1-2"], vec!["3-4"], vec!["5-7"]],
        "the parts of {BLOCKS:?}, left, must hold one unit each, the heading's, then each \
         paragraph's, right. Fewer parts means blocks share one; more, a block split over parts \
         or an empty part. Body: {body}"
    );
    let classes: Vec<Vec<String>> = parts.iter().map(|(classes, _)| classes.clone()).collect();
    assert_eq!(
        classes,
        vec![
            vec![FIRST_CLASS.to_string()],
            vec![],
            vec![LAST_CLASS.to_string()]
        ],
        "the parts' classes, left, must be the first part's on the first and the last part's on \
         the last alone, right. Body: {body}"
    );
    let openings = [
        marker(1, 0),
        marker(2, 0) + &marker(3, 0),
        marker(4, 0) + &marker(5, 0),
    ];
    for (index, ((_, content), opening)) in parts.iter().zip(&openings).enumerate() {
        assert!(
            content.starts_with(opening.as_str()),
            "part {} must open with the markers flushed before its block, {opening:?}: it opens \
             {:?}. Markers in the part before mean the part starts after them; a block's own \
             tag first means they stand elsewhere",
            index + 1,
            content.chars().take(opening.len() + 40).collect::<String>()
        );
    }
    let trailing = marker(6, 0) + &marker(7, 0) + &marker(8, 0) + &end_tag();
    assert!(
        closed && body.ends_with(trailing.as_str()),
        "the body must end with the markers after the last block, then the last part's end tag, \
         {trailing:?}, so those markers stand in the last part: it ends {:?}, and a part's end \
         tag ends it: {closed}",
        &body[body.len().saturating_sub(trailing.len() + 40)..]
    );
}

/// P2. An empty source, one of blank lines, one with a link reference definition alone and one
/// with an empty quote, none with a leaf, each render one part, first and last, closed, opening
/// with the two comments of their one unit.
#[test]
fn an_empty_source_and_one_with_no_leaf_have_one_part() {
    for source in ["", "\n\n", "[a]: https://example.com\n", ">\n"] {
        let table = unit_table(source);
        assert!(
            table.len() == 1 && table[0].first_line == 1,
            "premise: {source:?} must have one unit from line 1, a source with no leaf: its unit \
             table holds {} unit(s), the first from line {:?}",
            table.len(),
            table.first().map(|unit| unit.first_line)
        );
        let unit = format!("1-{} {}", table[0].last_line, unit_key());
        let comments = format!("<!--wolf-unit {unit}--><!--/wolf-unit {unit}-->");
        let body = render_body(source, &[]);
        let (parts, closed) = body_parts(&body);
        assert!(
            parts.len() == 1 && closed,
            "{source:?} must render one part, which ends the body with its end tag: it renders \
             {} part(s), closed: {closed}. Body: {body}",
            parts.len()
        );
        assert_eq!(
            parts[0].0,
            vec![FIRST_CLASS.to_string(), LAST_CLASS.to_string()],
            "{source:?}'s one part, left, must carry the first part's class and the last's, \
             right. Body: {body}"
        );
        assert!(
            parts[0].1.starts_with(comments.as_str()),
            "{source:?}'s one part must open with its unit's two comments, {comments:?}, so they \
             stand in the first part after the key's span: it opens {:?}",
            parts[0]
                .1
                .chars()
                .take(comments.len() + 40)
                .collect::<String>()
        );
    }
}

/// P3. Each fixture of a document's own markup renders the parts its row of [`FIXTURE_PARTS`]
/// gives: a part for each block where nothing of the markup is open, one part for a run inside
/// an open element, and one part from markup core cannot prove closed to the body's end, whose
/// end tag the body then leaves out.
#[test]
fn each_fixture_of_a_documents_markup_has_its_parts() {
    let files = fixtures();
    let stems: Vec<&str> = files.iter().map(|(stem, _)| stem.as_str()).collect();
    let listed: Vec<&str> = FIXTURE_PARTS.iter().map(|&(stem, _, _)| stem).collect();
    assert_eq!(
        stems, listed,
        "the stems of testdata/parts/, left, must be the rows of FIXTURE_PARTS, right, sorted: a \
         stem only on the left is a fixture with no expected parts, one only on the right a row \
         with no fixture"
    );
    let tables: Vec<String> = files
        .iter()
        .zip(FIXTURE_PARTS)
        .filter_map(|((stem, text), &(_, parts, _))| {
            let table: Vec<String> = unit_table(text)
                .iter()
                .map(|unit| format!("{}-{}", unit.first_line, unit.last_line))
                .collect();
            let flat: Vec<String> = parts.concat().into_iter().map(String::from).collect();
            (table != flat).then(|| format!("{stem}: the unit table {table:?}, the row {flat:?}"))
        })
        .collect();
    assert!(
        tables.is_empty(),
        "premise: each fixture's unit table must be the units its row lists, in order, or a \
         wrong row reads as the parts:\n{}",
        tables.join("\n")
    );
    let wrong: Vec<String> = files
        .iter()
        .zip(FIXTURE_PARTS)
        .filter_map(|((stem, text), &(_, expected, closes))| {
            let body = render_body(text, &[]);
            let (parts, closed) = body_parts(&body);
            let named: Vec<Vec<String>> = parts.iter().map(|(_, content)| units(content)).collect();
            let wanted: Vec<Vec<String>> = expected
                .iter()
                .map(|part| part.iter().map(|&unit| unit.to_string()).collect())
                .collect();
            (named != wanted || closed != closes).then(|| {
                format!(
                    "{stem}: parts {named:?}, closed {closed}; the row: parts {wanted:?}, closed \
                     {closes}. Body: {body}"
                )
            })
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of the {} fixture(s) render other parts than their rows give, each line a fixture's \
         units per part and whether a part's end tag ends its body, against its row. More parts \
         than the row is a part ending where the markup is open; fewer, a part kept where it is \
         closed:\n{}",
        wrong.len(),
        files.len(),
        wrong.join("\n")
    );
}

/// P4. `without_parts` of a body, and of a page, takes out every tag that carries the key and
/// every part's end tag core wrote, and keeps the part tags a document writes, so the body and
/// the page hold exactly the source's own.
#[test]
fn without_parts_takes_out_only_the_tags_core_wrote() {
    let keyed = format!("{KEY_ATTRIBUTE}=\"{}\"", unit_key());
    let (opening, end) = (format!("<{ELEMENT}"), end_tag());
    let mut sources: Vec<(String, String)> = fixtures();
    sources.push(("P1's source".to_string(), BLOCKS.to_string()));
    let mut wrong: Vec<String> = Vec::new();
    for (name, source) in &sources {
        let body = render_body(source, &[]);
        assert!(
            body.contains(keyed.as_str()),
            "premise: {name}'s body must hold a part's start tag carrying {keyed:?}, so its \
             removal is what is judged: it holds none. Body: {body}"
        );
        let own = (count(source, &opening), count(source, &end));
        let page = without_parts(&render_html(source, PreviewTheme::Traditional));
        for (what, taken) in [("body", without_parts(&body)), ("page", page)] {
            let left = (count(&taken, &opening), count(&taken, &end));
            if taken.contains(keyed.as_str()) || left != own {
                wrong.push(format!(
                    "{name}'s {what}: holds {keyed:?}: {}; {} start and {} end tag(s) of {ELEMENT} \
                     against the source's {} and {}",
                    taken.contains(keyed.as_str()),
                    left.0,
                    left.1,
                    own.0,
                    own.1
                ));
            }
            if what == "page" && !taken.ends_with("</body></html>") {
                wrong.push(format!(
                    "{name}'s page must end with </body></html>: it ends {:?}",
                    &taken[taken.len().saturating_sub(40)..]
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "without_parts must take out every keyed start tag and every end tag core wrote, and \
         keep a document's own: each line is a body or page that holds a keyed tag, or more or \
         fewer part tags than its source:\n{}",
        wrong.join("\n")
    );
}

/// P5. The first part's class goes on the first part that holds an element and the last part's
/// on the last, past a part whose raw markup holds no start tag, a comment, an end tag or an
/// unterminated comment alone, and on the first part and the last when none holds one.
#[test]
fn the_edge_classes_go_on_the_first_and_last_part_that_holds_an_element() {
    let first = || vec![FIRST_CLASS.to_string()];
    let last = || vec![LAST_CLASS.to_string()];
    let both = || vec![FIRST_CLASS.to_string(), LAST_CLASS.to_string()];
    let cases = [
        (
            "<!-- a note -->\n\nOne.\n\nTwo.\n\n<!-- end -->\n",
            vec![vec![], first(), last(), vec![]],
        ),
        (
            "<!-- a -->\n\nOne.\n\n<!-- b -->\n",
            vec![vec![], both(), vec![]],
        ),
        ("<!-- a -->\n\n<!-- b -->\n", vec![first(), last()]),
        (
            "One.\n\n<div>x</div>\n\n<!-- c -->\n",
            vec![first(), last(), vec![]],
        ),
        ("One.\n\n</div>\n", vec![both(), vec![]]),
        ("One.\n\n<!-- open\n", vec![both(), vec![]]),
        ("One.\n\n<div class=\"x\n", vec![first(), last()]),
    ];
    let mut wrong: Vec<String> = Vec::new();
    for (source, want) in cases {
        let body = render_body(source, &[]);
        let (parts, _) = body_parts(&body);
        let classes: Vec<Vec<String>> = parts.into_iter().map(|(classes, _)| classes).collect();
        if classes != want {
            wrong.push(format!(
                "{source:?}: {classes:?}, against {want:?}. Body: {body}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "each part's classes must be the first part's on the first part that holds an element \
         and the last part's on the last, a part whose raw markup holds no start tag taking \
         none, or the first part's and the last's on the first part and the last when none holds \
         one: each line is a source, its parts' classes and the classes it wants:\n{}",
        wrong.join("\n")
    );
}

/// The pseudo-classes that find an element by its place among its siblings.
const PLACE_PSEUDO_CLASSES: &[&str] = &[
    "first-child",
    "last-child",
    "only-child",
    "nth-child",
    "nth-last-child",
    "first-of-type",
    "last-of-type",
    "only-of-type",
    "nth-of-type",
    "nth-last-of-type",
];

/// The pseudo-classes whose arguments are selectors.
const SELECTOR_PSEUDO_CLASSES: &[&str] = &["is", "not", "has", "where"];

/// `css` with its comments taken out.
fn uncommented(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(open) = rest.find("/*") {
        out.push_str(&rest[..open]);
        rest = rest[open + 2..]
            .find("*/")
            .map_or("", |close| &rest[open + 2 + close + 2..]);
    }
    out.push_str(rest);
    out
}

/// The index of what closes the bracket that opens at byte `open` of `text`, past any quoted
/// string, or the text's end.
fn closing(text: &str, open: usize) -> usize {
    let (up, down) = match text.as_bytes()[open] {
        b'{' => (b'{', b'}'),
        b'(' => (b'(', b')'),
        _ => (b'[', b']'),
    };
    let mut depth = 0;
    let mut quote = None;
    for (at, &byte) in text.as_bytes().iter().enumerate().skip(open) {
        match quote {
            Some(q) if byte == q => quote = None,
            Some(_) => {}
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None if byte == up => depth += 1,
            None if byte == down => {
                depth -= 1;
                if depth == 0 {
                    return at;
                }
            }
            None => {}
        }
    }
    text.len()
}

/// The selector list of every style rule of `css`, a sheet with no comments, inside `@media`
/// and `@supports` blocks too.
fn selector_lists(css: &str) -> Vec<String> {
    let mut lists = Vec::new();
    let mut at = 0;
    while let Some(brace) = css[at..].find('{') {
        let prelude = css[at..at + brace].trim();
        let statement = css[at..at + brace].find(';');
        if let Some(semi) = statement.filter(|_| prelude.starts_with('@')) {
            at += semi + 1;
            continue;
        }
        let open = at + brace;
        let close = closing(css, open);
        if prelude.starts_with("@media") || prelude.starts_with("@supports") {
            lists.extend(selector_lists(&css[open + 1..close.min(css.len())]));
        } else if !prelude.starts_with('@') {
            lists.push(prelude.to_string());
        }
        at = (close + 1).min(css.len());
    }
    lists
}

/// One compound selector: its text, its type, `*` or empty for none, and the pseudo-classes it
/// carries.
#[derive(Debug)]
struct Compound {
    text: String,
    pseudo_classes: Vec<String>,
}

impl Compound {
    /// The element type the compound names, `*` or `""` for none.
    fn element(&self) -> &str {
        let len = self
            .text
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '*'))
            .unwrap_or(self.text.len());
        &self.text[..len]
    }
}

/// Each compound selector of the selector list `list`, and of the selector lists in the
/// arguments of its `:is()`, `:not()`, `:has()` and `:where()`, a relative one included.
fn compounds(list: &str, out: &mut Vec<Compound>) {
    let mut current = Compound {
        text: String::new(),
        pseudo_classes: Vec::new(),
    };
    let mut at = 0;
    while at < list.len() {
        let c = list[at..]
            .chars()
            .next()
            .expect("at stands before the list's end");
        match c {
            ' ' | '\n' | '\t' | '>' | '+' | '~' | ',' => {
                if !current.text.is_empty() {
                    out.push(std::mem::replace(
                        &mut current,
                        Compound {
                            text: String::new(),
                            pseudo_classes: Vec::new(),
                        },
                    ));
                }
                at += 1;
            }
            '[' => {
                let close = closing(list, at);
                current
                    .text
                    .push_str(&list[at..(close + 1).min(list.len())]);
                at = close + 1;
            }
            ':' => {
                let element = list[at + 1..].starts_with(':');
                let start = at + if element { 2 } else { 1 };
                let end = list[start..]
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                    .map_or(list.len(), |len| start + len);
                let name = &list[start..end];
                current.text.push_str(&list[at..end]);
                if !element {
                    current.pseudo_classes.push(name.to_string());
                }
                at = end;
                if list[at..].starts_with('(') {
                    let close = closing(list, at);
                    let argument = &list[at + 1..close.min(list.len())];
                    current
                        .text
                        .push_str(&list[at..(close + 1).min(list.len())]);
                    if SELECTOR_PSEUDO_CLASSES.contains(&name) {
                        compounds(argument, out);
                    }
                    at = close + 1;
                }
            }
            _ => {
                current.text.push(c);
                at += c.len_utf8();
            }
        }
    }
    if !current.text.is_empty() {
        out.push(current);
    }
}

/// P6. No selector of any theme's embedded sheets finds a part by its place: no compound whose
/// type is `wolf-part` carries a pseudo-class of place, in a rule inside `@media` and in the
/// argument of `:is()`, `:not()`, `:has()` and `:where()` too (specs/markdown-stylesheet.md#tests).
#[test]
fn no_sheet_finds_a_part_by_its_place() {
    for theme in PreviewTheme::ALL {
        let name = theme.name();
        let sheet = preview_head(theme)
            .split_once("<style>")
            .and_then(|(_, rest)| rest.split_once("</style>"))
            .map(|(sheet, _)| uncommented(sheet))
            .unwrap_or_else(|| panic!("premise: {name}'s preview head holds no <style> element"));
        let mut found = Vec::new();
        let lists = selector_lists(&sheet);
        for list in &lists {
            compounds(list, &mut found);
        }
        let parts: Vec<&Compound> = found
            .iter()
            .filter(|compound| compound.element() == ELEMENT)
            .collect();
        assert!(
            !parts.is_empty(),
            "premise: {name}'s sheets' {} selector list(s) must hold a compound of type \
             {ELEMENT}, as the rule of a part and the edge rules of `base.css` do, so the check \
             below reads them: it read {} compound(s), none of that type",
            lists.len(),
            found.len()
        );
        let by_place: Vec<&str> = parts
            .iter()
            .filter(|compound| {
                compound
                    .pseudo_classes
                    .iter()
                    .any(|name| PLACE_PSEUDO_CLASSES.contains(&name.as_str()))
            })
            .map(|compound| compound.text.as_str())
            .collect();
        assert!(
            by_place.is_empty(),
            "of {name}'s sheets' {} compound(s) of type {ELEMENT}, these carry a pseudo-class of \
             place, one of {PLACE_PSEUDO_CLASSES:?}, which finds a part by its place among the \
             body's children: {by_place:?}",
            parts.len()
        );
    }
}

/// The offset of each keyed start tag of a part in `body`, one of [`start_tags`], in order.
fn scanned_starts(body: &str) -> Vec<usize> {
    let opening = format!("<{ELEMENT}");
    body.match_indices(&opening)
        .map(|(at, _)| at)
        .filter(|&at| start_tag_at(&body[at..]).is_some())
        .collect()
}

/// P7. The parts table a render records holds the key of the process and where each keyed
/// start tag stands in the body, in order, for [`BLOCKS`] and each parts fixture, whose count is
/// its row's in [`FIXTURE_PARTS`].
#[test]
fn the_table_holds_where_each_part_starts() {
    let mut sources: Vec<(String, String, Option<usize>)> = fixtures()
        .into_iter()
        .map(|(stem, text)| {
            let row = FIXTURE_PARTS
                .iter()
                .find(|&&(listed, _, _)| listed == stem)
                .map(|&(_, parts, _)| parts.len());
            (stem, text, row)
        })
        .collect();
    sources.push(("P1's source".to_string(), BLOCKS.to_string(), Some(3)));
    let mut wrong = Vec::new();
    for (name, source, row) in &sources {
        let rendered = render_body_with_projection(source, &[]);
        let scanned = scanned_starts(&rendered.body);
        let table = &rendered.parts;
        if table.key != unit_key() || table.starts != scanned || Some(scanned.len()) != *row {
            wrong.push(format!(
                "{name}: the table's key {:?} and starts {:?}; the process's key {:?}, the \
                 keyed start tags at {scanned:?}, and the row's {row:?} part(s)",
                table.key,
                table.starts,
                unit_key()
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "the parts table a render records must carry the process's key and, in order, the offset \
         of each keyed start tag a scan of its body finds, as many as the source's row of parts; \
         each line is a source whose table differs. Fewer starts than tags is a tag the render \
         wrote unrecorded; other offsets, starts that miss their tags:\n{}",
        wrong.join("\n")
    );
}
