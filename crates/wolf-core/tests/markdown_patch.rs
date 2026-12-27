//! Tests of the patch core answers from one body of a source to a later one
//! (specs/edit-in-place-page.md#the-patch): [`apply`], a reference applier, rebuilds the newer
//! body from the older and the patch byte for byte, for edits of each kind to a document of
//! several kinds of block, to the generated long document and to the fixtures; each patch
//! replaces the parts that changed and no more, and moves the lines of the parts it keeps; a
//! patch across several versions applies as the patches between; a seeded run of random edits;
//! and the bodies core answers no patch for.
//!
//! Pure: no Neovim and no web view. The tests are of the parts, so they read each body as the
//! renderer writes it, and build each `PreviewBody` through `wire::from_value` from a field map
//! that names its parts table, as a body crosses the session protocol.
//!
//! ## Premises
//!
//! - A paragraph's classes name its neighbours (specs/markdown-stylesheet.md#paragraphs), so an
//!   edit beside a plain paragraph changes that paragraph's part too. The long document's edits
//!   stand where no neighbour's class changes: a paragraph whose neighbours are paragraphs, and a
//!   heading added before a heading. PA2 measures it: a class that moved shows as a run more.
//! - A part holds the position markers the render flushes before its block, which are not
//!   always its own block's lines: a thematic break's markers stand in the part after it, and a
//!   list's part holds the marker of the blank line after the list. So in [`KINDS`] deleting the
//!   break replaces the part after it too, and a block added after the list replaces the quote's
//!   part, whose markers then differ in count. PA2's runs for those edits measure it.
//!
//! | ID | Test |
//! | --- | --- |
//! | PA1 | [`each_patch_applied_to_its_older_body_gives_the_newer`] |
//! | PA2 | [`each_patch_replaces_what_changed_and_no_more`] |
//! | PA3 | [`a_patch_over_several_versions_applies_as_the_patches_between`] |
//! | PA4 | [`seeded_edits_to_the_generated_document_each_patch_applies`] |
//! | PA5 | [`core_answers_no_patch_across_keys_without_a_table_or_over_the_share`] |

use std::ops::Range;
use std::path::{Path, PathBuf};

use rmpv::Value;
use serde_json::Value as Json;
use wolf_core::markdown::long_document::{generate, Draws, DEFAULT_LINES};
use wolf_core::markdown::parts::{PartTable, ELEMENT, KEY_ATTRIBUTE};
use wolf_core::markdown::patch::{diff, patch, SHARE};
use wolf_core::markdown::render_body_with_projection;
use wolf_core::session::wire;
use wolf_core::PreviewBody;

/// A document of several kinds of block: headings, paragraphs, a list, a quote, a fence, a
/// thematic break, a `<details>` run that stands in one part, and two notes.
const KINDS: &str = "# Kinds\n\nAlpha one\nalpha two.\n\n## Section\n\nBravo with a note[^a].\n\n\
    - one\n- two\n\n> A quote.\n\n```text\ncode\n```\n\n***\n\n\
    <details>\n\nInside.\n\n</details>\n\n\
    Charlie with a note[^b].\n\n[^a]: Note a.\n\n[^b]: Note b.\n\nDelta last.\n";

/// The variable Bazel names the stylesheet fixtures' runfiles in, separated by spaces.
const STYLESHEET_ENV: &str = "WOLF_TEST_STYLESHEET_FIXTURES";

/// The variable Bazel names the parts fixtures' runfiles in, separated by spaces.
const PARTS_ENV: &str = "WOLF_TEST_PART_FIXTURES";

/// The lines of the document PA4 edits.
const SEEDED_LINES: usize = 2_000;

/// The edits PA4 makes, one after another.
const STEPS: usize = 40;

/// The seed of PA4's draws.
const SEED: u64 = 0x5041_5443_4845_5321;

/// A key no process draws, in place of the body's own.
const OTHER_KEY: &str = "0000000000000000";

/// A position marker as core writes it, up to its first line.
const MARKER_OPEN: &str = "<span class=\"wolf-src\" id=\"wl-";

/// The text before the first line of each form of a unit tag.
const UNIT_OPENS: [&str; 4] = [
    " data-wolf-unit=\"",
    " data-wolf-unit-end=\"",
    "<!--wolf-unit ",
    "<!--/wolf-unit ",
];

/// A run of `replace` as (at, count, the parts its HTML holds), and one of `moves` as (at, count,
/// by).
type Runs = (Vec<(usize, usize, usize)>, Vec<(usize, usize, i64)>);

/// One edit to a document: the older body, the newer source, and the runs PA2 expects of its
/// patch, `None` where it asserts none.
struct Case {
    doc: String,
    edit: &'static str,
    older: PreviewBody,
    newer: String,
    want: Option<Runs>,
}

/// A `PreviewBody` of version `version` holding `html` and, when given, `parts`, built through
/// `wire::from_value` from a field map, as the session protocol reads one.
fn built(version: u64, html: &str, parts: Option<&PartTable>) -> PreviewBody {
    let mut fields = vec![
        (Value::from("version"), Value::from(version)),
        (Value::from("tick"), Value::from(0)),
        (Value::from("body"), Value::from(html)),
        (Value::from("epoch"), Value::from(0)),
        (Value::from("units"), Value::Array(Vec::new())),
    ];
    if let Some(table) = parts {
        let value = wire::to_value(table)
            .unwrap_or_else(|e| panic!("a parts table did not convert to a value: {e:?}"));
        fields.push((Value::from("parts"), value));
    }
    let body: PreviewBody = wire::from_value(Value::Map(fields))
        .unwrap_or_else(|e| panic!("a preview body's field map did not convert: {e:?}"));
    assert!(
        body.version == version && &*body.body == html && body.parts.as_ref().as_ref() == parts,
        "premise: wire::from_value builds the body its field map names, its parts table \
         {parts:?} included; it read version {}, a body of {} bytes and the table {:?}",
        body.version,
        body.body.len(),
        body.parts
    );
    body
}

/// The body of version `version` the renderer writes for `source`, with its parts table.
fn body(source: &str, version: u64) -> PreviewBody {
    let rendered = render_body_with_projection(source, &[]);
    built(version, &rendered.body, Some(&rendered.parts))
}

/// The key `body` declares in the span it opens with.
fn body_key(body: &str) -> String {
    let open = "data-wolf-key=\"";
    let at = body.find(open).unwrap_or_else(|| {
        panic!("a body must declare its key in a data-wolf-key span: {body:.160}")
    }) + open.len();
    body[at..at + 16].to_string()
}

/// The offset of each part's start tag in `body`, found by its text alone: each `<wolf-part`
/// whose tag ends with the key of the body's span.
fn part_starts(body: &str) -> Vec<usize> {
    let keyed = format!(" {KEY_ATTRIBUTE}=\"{}\">", body_key(body));
    let opening = format!("<{ELEMENT}");
    let mut starts = Vec::new();
    let mut from = 0;
    while let Some(found) = body[from..].find(&opening) {
        let at = from + found;
        let end = body[at..]
            .find('>')
            .map_or(body.len(), |close| at + close + 1);
        if body[at..end].ends_with(&keyed) {
            starts.push(at);
        }
        from = at + opening.len();
    }
    starts
}

/// `body`'s parts' text, each from its start tag to the next part's, the last to the body's end.
fn part_texts(body: &str) -> Vec<&str> {
    let starts = part_starts(body);
    (0..starts.len())
        .map(|i| &body[starts[i]..starts.get(i + 1).copied().unwrap_or(body.len())])
        .collect()
}

/// The index of the one part of `body` that holds `needle`.
fn part_holding(body: &str, needle: &str) -> usize {
    let holding: Vec<usize> = part_texts(body)
        .iter()
        .enumerate()
        .filter(|(_, text)| text.contains(needle))
        .map(|(index, _)| index)
        .collect();
    assert!(
        holding.len() == 1,
        "premise: one part of the older body must hold {needle:?}, the edited block's text: \
         parts {holding:?} hold it"
    );
    holding[0]
}

/// The digits at the start of `s`, as their number and their length.
fn digits(s: &str) -> Option<(i64, usize)> {
    let len = s.bytes().take_while(u8::is_ascii_digit).count();
    s[..len].parse().ok().map(|n| (n, len))
}

/// The rest of a marker after [`MARKER_OPEN`], `L-C" data-line="L" data-col="C"></span>`, with
/// `L` moved by `by`, and the length it read; `None` for any other text.
fn moved_marker(rest: &str, by: i64) -> Option<(String, usize)> {
    let (line, a) = digits(rest)?;
    let rest_col = rest[a..].strip_prefix('-')?;
    let (col, b) = digits(rest_col)?;
    let tail = format!("\" data-line=\"{line}\" data-col=\"{col}\"></span>");
    rest_col[b..].starts_with(&tail).then(|| {
        let moved = line + by;
        let text = format!("{moved}-{col}\" data-line=\"{moved}\" data-col=\"{col}\"></span>");
        (text, a + 1 + b + tail.len())
    })
}

/// The rest of a unit tag after its opening, `F-L K`, with `F` and `L` moved by `by`, and the
/// length it read; `None` unless `K` is `key`.
fn moved_unit(rest: &str, key: &str, by: i64) -> Option<(String, usize)> {
    let (first, a) = digits(rest)?;
    let rest_last = rest[a..].strip_prefix('-')?;
    let (last, b) = digits(rest_last)?;
    let keyed = format!(" {key}");
    rest_last[b..].starts_with(&keyed).then(|| {
        (
            format!("{}-{} {key}", first + by, last + by),
            a + 1 + b + keyed.len(),
        )
    })
}

/// `part` with every line core wrote in it moved by `by`: the line of each position marker, in
/// its `id` and its `data-line`, and both lines of each unit tag that carries `key`.
fn moved_lines(part: &str, key: &str, by: i64) -> String {
    let mut out = String::with_capacity(part.len());
    let mut rest = part;
    loop {
        let next = std::iter::once(MARKER_OPEN)
            .chain(UNIT_OPENS)
            .filter_map(|open| rest.find(open).map(|at| (at, open)))
            .min();
        let Some((at, open)) = next else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..at + open.len()]);
        rest = &rest[at + open.len()..];
        let moved = if open == MARKER_OPEN {
            moved_marker(rest, by)
        } else {
            moved_unit(rest, key, by)
        };
        if let Some((text, read)) = moved {
            out.push_str(&text);
            rest = &rest[read..];
        }
    }
}

/// The reference applier: the text of the body that `patch`, as JSON, makes of `older`, the
/// text of body `from`. The page's `patch()` does in the DOM what each step does here:
///
/// 1. It finds the older body's parts by their start tags alone, each `<wolf-part` whose tag ends
///    with the key the body's span declares. In the page, the body's children that are parts.
/// 2. It panics unless the patch leads from `from` and names as many parts. In the page, the
///    refusal of a patch for another body.
/// 3. It keeps the text before the first part, the key's span, as the page keeps that node.
/// 4. It walks the older parts in order. A `replace` run at the current index writes its `html`
///    and skips its `count` parts: in the page, those parts are removed and the HTML, parsed as a
///    body's, takes their place, before part `at`, or after the last part when `at` is `parts`. A
///    part in a `moves` run is written with each line core wrote in it moved by `by`: in the page,
///    each marker's `id` and `data-line` and both lines of each keyed unit tag set again. Any
///    other part is written as it stands.
///
/// It also panics on a patch whose runs fall outside the older parts, overlap, stand out of
/// order or move by `0`, which no patch of the spec holds.
fn apply(older: &str, patch: &Json, from: u64) -> String {
    let key = body_key(older);
    let starts = part_starts(older);
    let n = starts.len();
    assert!(
        patch["from"].as_u64() == Some(from) && patch["parts"].as_u64() == Some(n as u64),
        "the patch must lead from body {from}, which has {n} parts by its start tags, and say \
         so: it reads from {} and parts {}",
        patch["from"],
        patch["parts"]
    );
    let field = |run: &Json, name: &str| {
        run[name]
            .as_u64()
            .unwrap_or_else(|| panic!("a run's {name:?} must be a count: {run}")) as usize
    };
    let runs = |name: &str| {
        patch[name]
            .as_array()
            .unwrap_or_else(|| panic!("the patch must hold a {name:?} list: {patch}"))
            .clone()
    };
    let replace: Vec<(usize, usize, String)> = runs("replace")
        .iter()
        .map(|run| {
            let html = run["html"]
                .as_str()
                .unwrap_or_else(|| panic!("a replace run's html must be a string: {run}"));
            (field(run, "at"), field(run, "count"), html.to_string())
        })
        .collect();
    let moves: Vec<(usize, usize, i64)> = runs("moves")
        .iter()
        .map(|run| {
            let by = run["by"]
                .as_i64()
                .unwrap_or_else(|| panic!("a move's by must be an integer: {run}"));
            (field(run, "at"), field(run, "count"), by)
        })
        .collect();
    let replace_spans: Vec<(usize, usize)> = replace.iter().map(|r| (r.0, r.1)).collect();
    let move_spans: Vec<(usize, usize)> = moves.iter().map(|m| (m.0, m.1)).collect();
    let in_order = |list: &[(usize, usize)]| {
        list.windows(2)
            .all(|p| p[0].0 + p[0].1 <= p[1].0 && p[0].0 < p[1].0)
    };
    assert!(
        in_order(&replace_spans) && in_order(&move_spans),
        "each list of runs must stand in the older body's order, no two runs of a list at one \
         place or sharing a part: {patch}"
    );
    let shared = replace_spans.iter().find_map(|&(a, c)| {
        move_spans
            .iter()
            .find(|&&(b, d)| c > 0 && a < b + d && b < a + c)
            .map(|&run| ((a, c), run))
    });
    assert!(
        shared.is_none(),
        "no part may stand in a replace run and a move, as (at, count) {shared:?} do: {patch}"
    );
    let spans: Vec<(usize, usize)> = replace_spans.iter().chain(&move_spans).copied().collect();
    assert!(
        spans.iter().all(|&(at, count)| at + count <= n)
            && moves.iter().all(|&(_, count, by)| by != 0 && count > 0),
        "every run must lie within the older body's {n} parts, and every move hold a part and \
         move it by other than 0: {patch}"
    );
    let part = |i: usize| &older[starts[i]..starts.get(i + 1).copied().unwrap_or(older.len())];
    let mut out = older[..starts.first().copied().unwrap_or(older.len())].to_string();
    let mut pending = replace.iter().peekable();
    let mut i = 0;
    loop {
        while let Some((_, count, html)) = pending.next_if(|run| run.0 == i) {
            out.push_str(html);
            i += count;
        }
        if i >= n {
            break;
        }
        match moves.iter().find(|m| (m.0..m.0 + m.1).contains(&i)) {
            Some(&(_, _, by)) => out.push_str(&moved_lines(part(i), &key, by)),
            None => out.push_str(part(i)),
        }
        i += 1;
    }
    out
}

/// Where `got` first differs from `want`, with some text of each around it, for a message.
fn first_difference(got: &str, want: &str) -> String {
    let at = got
        .bytes()
        .zip(want.bytes())
        .position(|(a, b)| a != b)
        .unwrap_or(got.len().min(want.len()));
    let around = |s: &str| {
        let start = (0..=at.saturating_sub(80))
            .rev()
            .find(|&i| s.is_char_boundary(i))
            .unwrap_or(0);
        s[start..].chars().take(200).collect::<String>()
    };
    format!(
        "{} bytes applied against the newer body's {}, first apart at byte {at}: applied {:?}, \
         newer {:?}",
        got.len(),
        want.len(),
        around(got),
        around(want)
    )
}

/// `diff(older, newer)` as JSON, as the page reads it.
fn diff_json(older: &PreviewBody, newer: &PreviewBody) -> Option<Json> {
    diff(older, newer).map(|found| {
        serde_json::to_value(&found)
            .unwrap_or_else(|e| panic!("a patch did not convert to JSON: {e}"))
    })
}

/// The runs `patch` holds, as [`Runs`], each replace run with the count of the keyed start tags
/// its HTML holds, which is the count of newer parts that take its place.
fn runs_of(patch: &Json, key: &str) -> Runs {
    let keyed = format!(" {KEY_ATTRIBUTE}=\"{key}\">");
    let count = |run: &Json, name: &str| run[name].as_u64().unwrap_or(u64::MAX) as usize;
    let replace = patch["replace"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|run| {
                    let parts = run["html"].as_str().unwrap_or("").matches(&keyed).count();
                    (count(run, "at"), count(run, "count"), parts)
                })
                .collect()
        })
        .unwrap_or_default();
    let moves = patch["moves"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|run| {
                    let by = run["by"].as_i64().unwrap_or(0);
                    (count(run, "at"), count(run, "count"), by)
                })
                .collect()
        })
        .unwrap_or_default();
    (replace, moves)
}

/// `older` and `newer` as one `Case`.
fn case(
    doc: &str,
    edit: &'static str,
    older: &PreviewBody,
    newer: String,
    want: Option<Runs>,
) -> Case {
    Case {
        doc: doc.to_string(),
        edit,
        older: older.clone(),
        newer,
        want,
    }
}

/// `source` with `from` replaced by `to` once, where `from` stands once.
fn replaced(source: &str, from: &str, to: &str) -> String {
    assert!(
        source.matches(from).count() == 1,
        "premise: the edit's text {from:?} must stand once in its document, so the edit is the \
         one its case names: it stands {} time(s)",
        source.matches(from).count()
    );
    source.replacen(from, to, 1)
}

/// `source` with ` x` after every line that is not blank, which changes every block.
fn every_line_changed(source: &str) -> String {
    source
        .lines()
        .map(|line| {
            if line.is_empty() {
                "\n".to_string()
            } else {
                format!("{line} x\n")
            }
        })
        .collect()
}

/// The edits to [`KINDS`], each with the runs PA2 expects, `k` the edited block's part.
fn kinds_cases() -> Vec<Case> {
    let older = body(KINDS, 1);
    let m = part_starts(&older.body).len();
    let at = |needle: &str| part_holding(&older.body, needle);
    let doc = "KINDS";
    let mut cases = vec![case(
        doc,
        "E0 no edit",
        &older,
        KINDS.to_string(),
        Some((vec![], vec![])),
    )];
    let k = at("Bravo with");
    cases.push(case(
        doc,
        "E1 a character typed",
        &older,
        replaced(KINDS, "Bravo with", "Bravox with"),
        Some((vec![(k, 1, 1)], vec![])),
    ));
    cases.push(case(
        doc,
        "E2 the first block",
        &older,
        replaced(KINDS, "# Kinds", "# Kindsx"),
        Some((vec![(0, 1, 1)], vec![])),
    ));
    cases.push(case(
        doc,
        "E3 the last block",
        &older,
        replaced(KINDS, "Delta last.", "Delta last.x"),
        Some((vec![(m - 1, 1, 1)], vec![])),
    ));
    let k = at("Alpha one");
    cases.push(case(
        doc,
        "E4 a paragraph split",
        &older,
        replaced(KINDS, "Alpha one\nalpha two.", "Alpha one\n\nalpha two."),
        Some((vec![(k, 1, 2)], vec![(k + 1, m - k - 1, 1)])),
    ));
    cases.push(case(
        doc,
        "E5 two lines joined",
        &older,
        replaced(KINDS, "Alpha one\nalpha two.", "Alpha one alpha two."),
        Some((vec![(k, 1, 1)], vec![(k + 1, m - k - 1, -1)])),
    ));
    let k = at("<hr ");
    cases.push(case(
        doc,
        "E6 a block deleted",
        &older,
        replaced(KINDS, "***\n\n", ""),
        Some((vec![(k, 2, 1)], vec![(k + 2, m - k - 2, -2)])),
    ));
    let k = at("A quote.");
    cases.push(case(
        doc,
        "E7 a block added between two",
        &older,
        replaced(KINDS, "> A quote.", "Echo.\n\n> A quote."),
        Some((vec![(k, 1, 2)], vec![(k + 1, m - k - 1, 2)])),
    ));
    let k = at("Charlie with");
    cases.push(case(
        doc,
        "E8a a heading of an earlier one's text",
        &older,
        replaced(KINDS, "Charlie with", "## Section\n\nCharlie with"),
        Some((vec![(k, 0, 1)], vec![(k, m - k, 2)])),
    ));
    let (a, h) = (at("Alpha one"), at(">Section</h2>"));
    cases.push(case(
        doc,
        "E8b a heading of a later one's text",
        &older,
        replaced(KINDS, "Alpha one", "## Section\n\nAlpha one"),
        Some((
            vec![(a, 0, 1), (h, 1, 1)],
            vec![(a, h - a, 2), (h + 1, m - h - 1, 2)],
        )),
    ));
    let renumbered = [
        at("Alpha one"),
        at("Bravo with"),
        at("Charlie with"),
        at("Note a."),
        at("Note b."),
    ];
    cases.push(case(
        doc,
        "E9 a note reference before another",
        &older,
        replaced(KINDS, "Alpha one", "Alpha one[^b]"),
        Some((single_runs(&renumbered), vec![])),
    ));
    let k = at("<ul>");
    cases.push(case(
        doc,
        "E10 a list item added",
        &older,
        replaced(KINDS, "- two", "- two\n- three"),
        Some((vec![(k, 1, 1)], vec![(k + 1, m - k - 1, 1)])),
    ));
    let k = at("Inside.");
    cases.push(case(
        doc,
        "E11 an edit inside a run of one part",
        &older,
        replaced(KINDS, "Inside.", "Insidex."),
        Some((vec![(k, 1, 1)], vec![])),
    ));
    let k = at("Charlie with");
    cases.push(case(
        doc,
        "E12 a run opened to the end",
        &older,
        replaced(KINDS, "Charlie with", "<div>\n\nCharlie with"),
        Some((vec![(k, m - k, 1)], vec![])),
    ));
    cases.push(case(
        doc,
        "E13 a block added after the last",
        &older,
        format!("{KINDS}\nEcho last.\n"),
        Some((vec![(m - 1, 1, 2)], vec![])),
    ));
    cases.push(case(
        doc,
        "E14 a block added before the first",
        &older,
        format!("Intro.\n\n{KINDS}"),
        Some((vec![(0, 1, 2)], vec![(1, m - 1, 2)])),
    ));
    cases.push(case(
        doc,
        "E15 the last block deleted",
        &older,
        replaced(KINDS, "\nDelta last.\n", ""),
        Some((vec![(m - 2, 2, 1)], vec![])),
    ));
    cases.push(case(
        doc,
        "E16 every block changed",
        &older,
        every_line_changed(KINDS),
        None,
    ));
    cases
}

/// A replace run of each run of consecutive parts in `indices`, each part given way to one.
fn single_runs(indices: &[usize]) -> Vec<(usize, usize, usize)> {
    let mut sorted = indices.to_vec();
    sorted.sort_unstable();
    let mut runs: Vec<(usize, usize, usize)> = Vec::new();
    for index in sorted {
        match runs.last_mut() {
            Some(run) if run.0 + run.1 == index => {
                run.1 += 1;
                run.2 += 1;
            }
            _ => runs.push((index, 1, 1)),
        }
    }
    runs
}

/// The blocks of `lines`, each the range of its lines, between blank lines.
fn blocks(lines: &[String]) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = None;
    for (index, line) in lines.iter().enumerate() {
        match (line.is_empty(), start) {
            (false, None) => start = Some(index),
            (true, Some(first)) => {
                found.push(first..index);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(first) = start {
        found.push(first..lines.len());
    }
    found
}

/// Whether the block that opens with `line` is a paragraph of the generated document.
fn is_paragraph(line: &str) -> bool {
    !["#", "- ", "> ", "[^"]
        .iter()
        .any(|open| line.starts_with(open))
}

/// `lines` as a source, every line ending with a newline.
fn joined(lines: &[String]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// `lines` with `added` before line `at`.
fn inserted(lines: &[String], at: usize, added: &[&str]) -> String {
    let mut out = lines.to_vec();
    out.splice(at..at, added.iter().map(|line| line.to_string()));
    joined(&out)
}

/// The text of a source line as its body writes it: past a list's or a quote's mark and an
/// opening quotation mark, up to the first character the render escapes or reads as markup.
fn text_of(line: &str) -> &str {
    let rest = line.trim_start_matches(['-', '>', ' ', '"']);
    &rest[..rest
        .find(['"', '[', '*', '`', '_', '&', '<', '>'])
        .unwrap_or(rest.len())]
}

/// The line of `lines` that is `text`.
fn line_of(lines: &[String], text: &str) -> usize {
    lines
        .iter()
        .position(|line| line == text)
        .unwrap_or_else(|| panic!("premise: the generated document must hold the line {text:?}"))
}

/// The edits to the generated long document, at the first paragraph from its middle line on
/// with two lines or more and a paragraph on either side, each with the runs PA2 expects.
fn long_cases() -> Vec<Case> {
    let source = generate(DEFAULT_LINES);
    let lines: Vec<String> = source.lines().map(String::from).collect();
    let older = body(&source, 1);
    let m = part_starts(&older.body).len();
    let at = |needle: &str| part_holding(&older.body, needle);
    let found = blocks(&lines);
    let index = (1..found.len() - 1)
        .find(|&b| {
            found[b].start >= lines.len() / 2
                && found[b].len() >= 2
                && [b - 1, b, b + 1]
                    .iter()
                    .all(|&n| is_paragraph(&lines[found[n].start]))
        })
        .expect("premise: the generated document holds a paragraph of two lines past its middle");
    let p = found[index].clone();
    let first = &lines[p.start];
    let k = at(text_of(first));
    let doc = format!("the long document, the paragraph of line {}", p.start + 1);
    let doc = doc.as_str();
    let with = |line: usize, text: String| {
        let mut out = lines.clone();
        out[line] = text;
        joined(&out)
    };
    let mut cases = vec![case(
        doc,
        "E0 no edit",
        &older,
        source.clone(),
        Some((vec![], vec![])),
    )];
    cases.push(case(
        doc,
        "E1 a character typed",
        &older,
        with(p.start, first.replacen(' ', "x ", 1)),
        Some((vec![(k, 1, 1)], vec![])),
    ));
    cases.push(case(
        doc,
        "E2 the first block",
        &older,
        with(0, format!("{}x", lines[0])),
        Some((vec![(0, 1, 1)], vec![])),
    ));
    let last = lines.len() - 1;
    cases.push(case(
        doc,
        "E3 the last block",
        &older,
        with(last, format!("{}x", lines[last])),
        Some((vec![(m - 1, 1, 1)], vec![])),
    ));
    cases.push(case(
        doc,
        "E4 a paragraph split",
        &older,
        inserted(&lines, p.start + 1, &[""]),
        Some((vec![(k, 1, 2)], vec![(k + 1, m - k - 1, 1)])),
    ));
    let mut joined_lines = lines.clone();
    let next = joined_lines.remove(p.start + 1);
    joined_lines[p.start] = format!("{first} {next}");
    cases.push(case(
        doc,
        "E5 two lines joined",
        &older,
        joined(&joined_lines),
        Some((vec![(k, 1, 1)], vec![(k + 1, m - k - 1, -1)])),
    ));
    let mut deleted = lines.clone();
    deleted.drain(p.start..=p.end);
    let gone = i64::try_from(p.len() + 1).expect("a block's lines fit an i64");
    cases.push(case(
        doc,
        "E6 a block deleted",
        &older,
        joined(&deleted),
        Some((vec![(k, 1, 0)], vec![(k + 1, m - k - 1, -gone)])),
    ));
    cases.push(case(
        doc,
        "E7 a block added between two",
        &older,
        inserted(&lines, p.start, &["Echo.", ""]),
        Some((vec![(k, 0, 1)], vec![(k, m - k, 2)])),
    ));
    let heading = (lines.len() / 2..lines.len())
        .find(|&n| lines[n].starts_with("## "))
        .expect("premise: the generated document holds a heading past its middle");
    let h = at(&format!(">{}</h2>", &lines[heading][3..]));
    cases.push(case(
        doc,
        "E8a a heading of an earlier one's text",
        &older,
        inserted(&lines, heading, &["## Chapter 2", ""]),
        Some((vec![(h, 0, 1)], vec![(h, m - h, 2)])),
    ));
    let (one, two) = (
        line_of(&lines, "## Chapter 1"),
        line_of(&lines, "## Chapter 2"),
    );
    let (a, h) = (at(">Chapter 1</h2>"), at(">Chapter 2</h2>"));
    cases.push(case(
        doc,
        "E8b a heading of a later one's text",
        &older,
        inserted(&lines, one, &["## Chapter 2", ""]),
        Some((
            vec![(a, 0, 1), (h, 1, 1)],
            vec![(a, h - a, 2), (h + 1, m - h - 1, 2)],
        )),
    ));
    let opening = two + 2;
    let refs = |n: usize| {
        let reference = format!("[^{n}]");
        let line = (0..lines.len())
            .find(|&l| lines[l].contains(&reference) && !lines[l].starts_with(&reference))
            .unwrap_or_else(|| panic!("premise: the generated document references {reference}"));
        let definition = line_of_prefix(&lines, &format!("{reference}: "));
        (
            at(text_of(&lines[found[block_of(&found, line)].start])),
            at(text_of(&lines[definition][reference.len() + 2..])),
        )
    };
    let (ref2, def2) = refs(2);
    let (ref3, def3) = refs(3);
    let renumbered = [at(text_of(&lines[opening])), ref2, def2, ref3, def3];
    cases.push(case(
        doc,
        "E9 a note reference before another",
        &older,
        with(opening, format!("{}[^3]", lines[opening])),
        Some((single_runs(&renumbered), vec![])),
    ));
    let item = (two..lines.len())
        .find(|&n| lines[n].starts_with("- ") && lines[n + 1].is_empty())
        .expect("premise: chapter 2 holds a list");
    let k = at(text_of(&lines[item]));
    cases.push(case(
        doc,
        "E10 a list item added",
        &older,
        inserted(&lines, item + 1, &["- three"]),
        Some((vec![(k, 1, 1)], vec![(k + 1, m - k - 1, 1)])),
    ));
    cases.push(case(
        doc,
        "E13 a block added after the last",
        &older,
        format!("{source}\nEcho last.\n"),
        Some((vec![(m - 1, 1, 2)], vec![])),
    ));
    cases.push(case(
        doc,
        "E14 a block added before the first",
        &older,
        format!("Intro.\n\n{source}"),
        Some((vec![(0, 1, 2)], vec![(1, m - 1, 2)])),
    ));
    let final_block = found.last().expect("the document has blocks").start;
    cases.push(case(
        doc,
        "E15 the last block deleted",
        &older,
        joined(&lines[..final_block - 1]),
        Some((vec![(m - 2, 2, 1)], vec![])),
    ));
    cases.push(case(
        doc,
        "E16 every block changed",
        &older,
        every_line_changed(&source),
        None,
    ));
    cases
}

/// The line of `lines` that starts with `prefix`.
fn line_of_prefix(lines: &[String], prefix: &str) -> usize {
    lines
        .iter()
        .position(|line| line.starts_with(prefix))
        .unwrap_or_else(|| panic!("premise: the generated document must hold a line {prefix:?}…"))
}

/// The index of the block of `found` that holds line `line`.
fn block_of(found: &[Range<usize>], line: usize) -> usize {
    found
        .iter()
        .position(|block| block.contains(&line))
        .unwrap_or_else(|| panic!("premise: line {line} stands in a block"))
}

/// Every `.markdown` fixture of `testdata/<dir>/` as (file stem, text), sorted by stem: under
/// Bazel the runfiles `env` lists, else the directory beside `CARGO_MANIFEST_DIR`. Panics as a
/// premise when it finds none.
fn fixtures(env: &str, dir: &str) -> Vec<(String, String)> {
    let paths: Vec<PathBuf> = match std::env::var(env) {
        Ok(listed) if !listed.trim().is_empty() => {
            listed.split_whitespace().map(PathBuf::from).collect()
        }
        _ => {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/testdata")
                .join(dir);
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
        "premise: no `.markdown` fixture was read, from {env} under Bazel or from testdata/{dir}/ \
         under Cargo, so the cases over them would be none"
    );
    found
}

/// `source` with `x` after its line `line`, counted from 0.
fn with_x_after(source: &str, line: usize) -> String {
    source
        .lines()
        .enumerate()
        .map(|(index, text)| {
            if index == line {
                format!("{text}x\n")
            } else {
                format!("{text}\n")
            }
        })
        .collect()
}

/// Whether `line` opens a link reference definition, `[label]: destination`, which renders no
/// part of its own; a footnote's `[^label]:` renders one.
fn is_link_definition(line: &str) -> bool {
    line.starts_with('[') && !line.starts_with("[^") && line.contains("]:")
}

/// The edits to the fixtures: for each of `testdata/stylesheet/`, its last block before its
/// expectation's comment block but a link reference definition; for each of `testdata/parts/`
/// whose last part the markup leaves open, that part's last line and its first line.
fn fixture_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for (stem, text) in fixtures(STYLESHEET_ENV, "stylesheet") {
        let older = body(&text, 1);
        let m = part_starts(&older.body).len();
        let lines: Vec<&str> = text.lines().collect();
        let expect = lines
            .iter()
            .position(|line| line.starts_with("<!-- expect"))
            .unwrap_or_else(|| panic!("premise: {stem} holds an expectation block"));
        let mut line = (0..expect)
            .rev()
            .find(|&n| !lines[n].is_empty() && !is_link_definition(lines[n]))
            .unwrap_or_else(|| panic!("premise: {stem} holds a block before its expectation"));
        if lines[line].starts_with("~~~") || lines[line].starts_with("```") {
            line -= 1;
        }
        let doc = format!("the stylesheet fixture {stem}, line {}", line + 1);
        cases.push(case(
            &doc,
            "F1 the block before the expectation",
            &older,
            with_x_after(&text, line),
            Some((vec![(m - 2, 1, 1)], vec![])),
        ));
    }
    let mut open = 0;
    for (stem, text) in fixtures(PARTS_ENV, "parts") {
        let older = body(&text, 1);
        if older.body.ends_with(&format!("</{ELEMENT}>")) {
            continue;
        }
        open += 1;
        let m = part_starts(&older.body).len();
        let lines: Vec<&str> = text.lines().collect();
        let last = (0..lines.len())
            .rev()
            .find(|&n| !lines[n].is_empty())
            .unwrap_or_else(|| panic!("premise: {stem} holds a line"));
        let doc = format!("the parts fixture {stem}");
        cases.push(case(
            &doc,
            "F2a the last part left open",
            &older,
            with_x_after(&text, last),
            Some((vec![(m - 1, 1, 1)], vec![])),
        ));
        cases.push(case(
            &doc,
            "F2b the first line, before the open part",
            &older,
            with_x_after(&text, 0),
            Some((vec![(0, 1, 1)], vec![])),
        ));
    }
    assert!(
        open > 0,
        "premise: a fixture of testdata/parts/ must leave its last part open, which F2 edits: \
         every body read ends with a part's end tag"
    );
    cases
}

/// Every case PA1 and PA2 read.
fn all_cases() -> Vec<Case> {
    let mut cases = kinds_cases();
    cases.extend(long_cases());
    cases.extend(fixture_cases());
    cases
}

/// PA1. For each edit, the patch from the older body to the newer, applied to the older body's
/// text by [`apply`], gives the newer body's text byte for byte.
#[test]
fn each_patch_applied_to_its_older_body_gives_the_newer() {
    let mut wrong = Vec::new();
    let cases = all_cases();
    for case in &cases {
        let newer = body(&case.newer, 2);
        let Some(found) = diff_json(&case.older, &newer) else {
            wrong.push(format!(
                "{}, {}: diff answered none for two bodies of one key, each with its table",
                case.doc, case.edit
            ));
            continue;
        };
        let applied = apply(&case.older.body, &found, 1);
        if applied != *newer.body {
            wrong.push(format!(
                "{}, {}: {}; the patch's runs {:?}",
                case.doc,
                case.edit,
                first_difference(&applied, &newer.body),
                runs_of(&found, &body_key(&newer.body))
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} edit(s) give a patch that, applied to the older body, is not the newer body; \
         each line names the document, the edit and where the two first stand apart, with the \
         patch's runs as ((at, count, parts in its html), (at, count, by)):\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
}

/// PA2. Each edit's patch replaces the runs of parts its case gives and moves the lines of the
/// runs it gives, and the patch for no edit holds no run.
#[test]
fn each_patch_replaces_what_changed_and_no_more() {
    let mut wrong = Vec::new();
    let cases = all_cases();
    let mut judged = 0;
    for case in &cases {
        let Some(want) = &case.want else {
            continue;
        };
        judged += 1;
        let newer = body(&case.newer, 2);
        let got =
            diff_json(&case.older, &newer).map(|found| runs_of(&found, &body_key(&newer.body)));
        if got.as_ref() != Some(want) {
            wrong.push(format!(
                "{}, {}: {got:?}, against {want:?}",
                case.doc, case.edit
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {judged} edit(s) give a patch of other runs than the edit changed; each line names \
         the document and the edit, then the patch's runs and the expected, each as ((at, count, \
         parts in its html), (at, count, by)), None for no patch. A run wider than expected \
         replaces parts that only moved; a replace in place of a move, a part kept as changed:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// PA3. From a body to one three edits later, the patch gives the latest body, and so do the
/// three patches between applied in turn: a paragraph split, a heading added after it, next to
/// a run of parts whose lines the split moved, and a character typed between the two.
#[test]
fn a_patch_over_several_versions_applies_as_the_patches_between() {
    let v2 = replaced(KINDS, "Alpha one\nalpha two.", "Alpha one\n\nalpha two.");
    let v3 = replaced(&v2, "Charlie with", "## Section\n\nCharlie with");
    let v4 = replaced(&v3, "Bravo with", "Bravox with");
    let bodies: Vec<PreviewBody> = [KINDS, &v2, &v3, &v4]
        .iter()
        .zip(1..)
        .map(|(source, version)| body(source, version))
        .collect();
    let patch_of = |from: usize, to: usize| {
        diff_json(&bodies[from], &bodies[to]).unwrap_or_else(|| {
            panic!(
                "diff from v{} to v{} answered none for two bodies of one key",
                from + 1,
                to + 1
            )
        })
    };
    let whole = patch_of(0, 3);
    let applied = apply(&bodies[0].body, &whole, 1);
    assert!(
        applied == *bodies[3].body,
        "the patch from v1 to v4, three edits apart, applied to v1 must give v4: {}; its runs \
         {:?}",
        first_difference(&applied, &bodies[3].body),
        runs_of(&whole, &body_key(&bodies[3].body))
    );
    let mut text = bodies[0].body.to_string();
    for step in 0..3 {
        let between = patch_of(step, step + 1);
        text = apply(&text, &between, step as u64 + 1);
        assert!(
            text == *bodies[step + 1].body,
            "the patch from v{} to v{}, applied to what the patches before gave, must give v{}: \
             {}",
            step + 1,
            step + 2,
            step + 2,
            first_difference(&text, &bodies[step + 1].body)
        );
    }
}

/// One random edit of PA4 to `lines`, of the kind `step` names, at places `draws` gives, and
/// what it was, for a message.
fn seeded_edit(lines: &mut Vec<String>, step: usize, draws: &mut Draws) -> String {
    let filled: Vec<usize> = (0..lines.len()).filter(|&n| !lines[n].is_empty()).collect();
    let pick = |draws: &mut Draws| filled[draws.below(filled.len())];
    let block_starts: Vec<usize> = (0..lines.len())
        .filter(|&n| !lines[n].is_empty() && (n == 0 || lines[n - 1].is_empty()))
        .collect();
    match step % 8 {
        0 => {
            let line = pick(draws);
            let col = draws.below(lines[line].len() + 1);
            let typed = ['x', ' ', '*', '`', '.'][draws.below(5)];
            lines[line].insert(col, typed);
            format!("{typed:?} typed at line {}, column {col}", line + 1)
        }
        1 => {
            let line = pick(draws);
            lines.insert(line + 1, String::new());
            format!("a blank line added after line {}", line + 1)
        }
        2 => {
            let joinable: Vec<usize> = (0..lines.len().saturating_sub(1))
                .filter(|&n| !lines[n].is_empty() && !lines[n + 1].is_empty())
                .collect();
            if joinable.is_empty() {
                return "no two lines to join".to_string();
            }
            let line = joinable[draws.below(joinable.len())];
            let next = lines.remove(line + 1);
            lines[line] = format!("{} {next}", lines[line]);
            format!("lines {} and {} joined", line + 1, line + 2)
        }
        3 => {
            let first = block_starts[draws.below(block_starts.len())];
            let end = (first..lines.len())
                .find(|&n| lines[n].is_empty())
                .map_or(lines.len(), |n| n + 1);
            lines.drain(first..end);
            format!("the block of lines {} to {end} deleted", first + 1)
        }
        4 => {
            let first = block_starts[draws.below(block_starts.len())];
            lines.splice(first..first, ["Added between.".to_string(), String::new()]);
            format!("a paragraph added before line {}", first + 1)
        }
        5 => {
            let headings: Vec<usize> = (0..lines.len())
                .filter(|&n| lines[n].starts_with('#'))
                .collect();
            let heading = lines[headings[draws.below(headings.len())]].clone();
            let after: Vec<usize> = block_starts
                .iter()
                .copied()
                .filter(|&n| lines[n] != heading)
                .collect();
            let first = after[draws.below(after.len())];
            lines.splice(first..first, [heading.clone(), String::new()]);
            format!("{heading:?} added before line {}", first + 1)
        }
        6 => {
            let line = pick(draws);
            let note = 1 + draws.below(3);
            lines[line].push_str(&format!("[^{note}]"));
            format!("[^{note}] added to line {}", line + 1)
        }
        _ => {
            let items: Vec<usize> = (0..lines.len())
                .filter(|&n| lines[n].starts_with("- "))
                .collect();
            if items.is_empty() {
                return "no list to add an item to".to_string();
            }
            let item = items[draws.below(items.len())];
            lines.insert(item + 1, "- added".to_string());
            format!("an item added after line {}", item + 1)
        }
    }
}

/// PA4. A fixed-seed run of random edits to the generated document, of each kind PA1 makes in
/// turn: each edited source's body, from the body before it and their patch, is what [`apply`]
/// gives.
#[test]
fn seeded_edits_to_the_generated_document_each_patch_applies() {
    let mut draws = Draws::new(SEED);
    let mut lines: Vec<String> = generate(SEEDED_LINES).lines().map(String::from).collect();
    let mut older = body(&joined(&lines), 1);
    for step in 0..STEPS {
        let edit = seeded_edit(&mut lines, step, &mut draws);
        let version = step as u64 + 2;
        let newer = body(&joined(&lines), version);
        let found = diff_json(&older, &newer).unwrap_or_else(|| {
            panic!(
                "seed {SEED:#x}, step {step}, {edit}: diff answered none for two bodies of one key"
            )
        });
        let applied = apply(&older.body, &found, version - 1);
        assert!(
            applied == *newer.body,
            "seed {SEED:#x}, step {step}, {edit}: the patch applied to the body before must give \
             the edited source's body: {}; the patch's runs {:?}",
            first_difference(&applied, &newer.body),
            runs_of(&found, &body_key(&newer.body))
        );
        older = newer;
    }
}

/// PA5. `diff` answers none for a newer body of another key, for an older or a newer body with
/// no parts table, and for a table whose starts fall or stand inside a character; `patch`
/// answers none for every block changed, over [`SHARE`], and `diff`'s JSON for one character.
#[test]
fn core_answers_no_patch_across_keys_without_a_table_or_over_the_share() {
    let rendered = render_body_with_projection(KINDS, &[]);
    let older = built(1, &rendered.body, Some(&rendered.parts));
    let same = built(2, &rendered.body, Some(&rendered.parts));
    assert!(
        rendered.parts.key != OTHER_KEY && diff(&older, &same).is_some(),
        "premise: the render's key, {:?}, must not be {OTHER_KEY:?}, and diff must answer a patch \
         between two bodies of it, each with its table, so each none below comes from what it \
         changes",
        rendered.parts.key
    );
    let other = PartTable {
        key: OTHER_KEY.to_string(),
        starts: rendered.parts.starts.clone(),
    };
    let tableless = built(2, &rendered.body, None);
    let mut falling = rendered.parts.clone();
    falling.starts.swap(0, 1);
    let accented = render_body_with_projection("# T\n\nCafé one.\n", &[]);
    let mut inside = accented.parts.clone();
    let e = accented
        .body
        .find('é')
        .expect("premise: the body holds its source's é");
    let last = inside
        .starts
        .last_mut()
        .expect("premise: the accented body has parts");
    assert!(
        *last < e,
        "premise: é stands in the last part, after its start {last}, at {e}"
    );
    *last = e + 1;
    let accented_older = built(1, &accented.body, Some(&accented.parts));
    let nones = [
        (
            "a newer body of another key",
            diff(&older, &built(2, &rendered.body, Some(&other))).is_none(),
        ),
        (
            "an older body with no table",
            diff(&tableless, &same).is_none(),
        ),
        (
            "a newer body with no table",
            diff(&older, &tableless).is_none(),
        ),
        (
            "a newer table whose starts fall",
            diff(&older, &built(2, &rendered.body, Some(&falling))).is_none(),
        ),
        (
            "a newer table with a start inside é",
            diff(&accented_older, &built(2, &accented.body, Some(&inside))).is_none(),
        ),
    ];
    let answered: Vec<&str> = nones
        .iter()
        .filter(|(_, none)| !none)
        .map(|(what, _)| *what)
        .collect();
    assert!(
        answered.is_empty(),
        "diff must answer none for each of these, which a page cannot apply a patch between; it \
         answered a patch for {answered:?}"
    );

    let every = body(&every_line_changed(KINDS), 2);
    let whole = diff(&older, &every).expect("diff answers a patch for every block changed");
    let held: usize = whole.replace.iter().map(|run| run.html.len()).sum();
    let bound = SHARE * every.body.len() as f64;
    assert!(
        held as f64 > bound,
        "premise: the patch for every block changed must hold more HTML than SHARE of the newer \
         body's, {bound}: it holds {held} bytes"
    );
    let over = patch(&older, &every);
    assert!(
        over.is_none(),
        "patch must answer none for every block changed, whose runs hold {held} bytes of HTML, \
         over SHARE of the newer body's, {bound}; it answered {over:?}"
    );

    let typed = body(&replaced(KINDS, "Bravo with", "Bravox with"), 2);
    let small = diff(&older, &typed).expect("diff answers a patch for a character typed");
    let held: usize = small.replace.iter().map(|run| run.html.len()).sum();
    let bound = SHARE * typed.body.len() as f64;
    assert!(
        (held as f64) <= bound,
        "premise: the patch for a character typed must hold no more HTML than SHARE of the newer \
         body's, {bound}: it holds {held} bytes"
    );
    let string = serde_json::to_string(&small).expect("a patch converts to JSON");
    let answered = patch(&older, &typed);
    assert!(
        answered.as_deref() == Some(string.as_str()),
        "patch for a character typed, {held} bytes of HTML under SHARE of the newer body's \
         {bound}, must answer diff's patch as JSON, {string:?}; it answered {answered:?}"
    );
}
