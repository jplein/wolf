//! The `code-count` rule: a count word directly before a noun naming a set of code.

use crate::lexer::Comment;
use crate::markdown::{blank_inline_code, prose_lines};
use crate::{Finding, Rule};

/// Number words, each a count before a plural noun. The README's Counts section lists them.
const NUMBERS: [&str; 12] = [
    "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
    "both",
];

/// Ordinals, each a count before a singular noun.
const ORDINALS: [&str; 11] = [
    "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
    "eleventh", "twelfth",
];

const PLURALS: [&str; 6] = [
    "smokes",
    "guards",
    "exemptions",
    "callers",
    "routes",
    "tests",
];

const SINGULARS: [&str; 6] = ["smoke", "guard", "exemption", "caller", "route", "test"];

/// Words before an ordinal that make it mean "another", which is no count.
const ANOTHER: [&str; 3] = ["a", "an", "no"];

/// The Markdown `code-count`, `registry-range` and `item-ref` never scan: a retrospective
/// reports a fixed past, and cites the tree at its own commit.
pub(crate) const EXEMPT_PREFIX: &str = "notes/retrospectives/";

/// One finding per comment line holding a count, quoting its leftmost match.
///
/// `text` is the normalized source the `comments` were lexed from, in source order. Doc
/// comments are scanned too; strings never are, since they are not comments.
pub(crate) fn comment_findings(path: &str, text: &str, comments: &[Comment]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for comment in comments {
        let body = &text[comment.byte_span.0..comment.byte_span.1];
        for (offset, line) in body.split('\n').enumerate() {
            push_counts(path, comment.start_line + offset, line, &mut findings);
        }
    }
    findings
}

/// One finding per prose line of the `notes/` Markdown file `rel` holding a count outside code.
pub(crate) fn markdown_findings(rel: &str, text: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    if !rel.starts_with("notes/") || rel.starts_with(EXEMPT_PREFIX) {
        return findings;
    }
    for (index, line) in prose_lines(text) {
        push_counts(rel, index + 1, &blank_inline_code(line), &mut findings);
    }
    findings
}

/// Pushes a finding for the leftmost count in `line`, unless `line_no` already has one.
fn push_counts(path: &str, line_no: usize, line: &str, findings: &mut Vec<Finding>) {
    for matched in counts(line) {
        if findings.last().is_some_and(|f| f.line == line_no) {
            continue;
        }
        findings.push(Finding {
            path: path.to_string(),
            line: line_no,
            rule: Rule::CodeCount,
            message: format!(
                "count \"{matched}\": it goes false when the next one is added; name the members \
                 or drop the count"
            ),
        });
    }
}

/// Every count in `line`, leftmost first, each as the original slice of the line.
fn counts(line: &str) -> Vec<&str> {
    let words = words(line);
    // Words join into a count only across exactly one space.
    let joined = |i: usize| &line[words[i].1..words[i + 1].0] == " ";
    let word = |i: usize| &line[words[i].0..words[i].1];
    let is = |i: usize, table: &[&str]| table.iter().any(|t| t.eq_ignore_ascii_case(word(i)));
    let mut out = Vec::new();
    for i in 0..words.len().saturating_sub(1) {
        if !joined(i) {
            continue;
        }
        let after_another = i > 0 && joined(i - 1) && is(i - 1, &ANOTHER);
        let after_the = i > 0 && joined(i - 1) && word(i - 1).eq_ignore_ascii_case("the");
        let number = is(i, &NUMBERS) && is(i + 1, &PLURALS);
        let ordinal = is(i, &ORDINALS) && !after_another && is(i + 1, &SINGULARS);
        let start = if number || ordinal {
            words[i].0
        } else if word(i).eq_ignore_ascii_case("one") && after_the && is(i + 1, &SINGULARS) {
            words[i - 1].0
        } else {
            continue;
        };
        out.push(&line[start..words[i + 1].1]);
    }
    out
}

/// The byte spans of `line`'s words: maximal runs of ASCII alphanumerics, `_` and `-`.
pub(crate) fn words(line: &str) -> Vec<(usize, usize)> {
    let is_word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'-';
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !is_word(b[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && is_word(b[i]) {
            i += 1;
        }
        out.push((start, i));
    }
    out
}
