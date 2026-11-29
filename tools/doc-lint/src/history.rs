//! The `history-word` rule: comment phrases that say how the code changed.

use crate::count::words;
use crate::lexer::Comment;
use crate::{Finding, Rule};

/// The banned phrases, their words separated by one space. The README's History words section
/// lists them.
const PHRASES: [&str; 7] = [
    "this change",
    "pre-change",
    "this increment",
    "earlier decision",
    "used to be",
    "until now",
    "previously",
];

/// The phrase that names a runtime state, not a change, when one of `ARTICLES` precedes it.
const ADJECTIVE: &str = "previously";

/// Words before `ADJECTIVE` that make it describe a state, as in a cached value.
const ARTICLES: [&str; 4] = ["the", "a", "an", "no"];

/// One finding per comment line holding a phrase, quoting its leftmost match.
///
/// `text` is the normalized source the `comments` were lexed from, in source order. Doc
/// comments are scanned too; strings never are, since they are not comments.
pub(crate) fn history_findings(path: &str, text: &str, comments: &[Comment]) -> Vec<Finding> {
    let mut findings: Vec<Finding> = Vec::new();
    for comment in comments {
        let body = &text[comment.byte_span.0..comment.byte_span.1];
        for (offset, line) in body.split('\n').enumerate() {
            let line_no = comment.start_line + offset;
            for matched in phrases(line) {
                if findings.last().is_some_and(|f| f.line == line_no) {
                    continue;
                }
                findings.push(Finding {
                    path: path.to_string(),
                    line: line_no,
                    rule: Rule::HistoryWord,
                    message: format!(
                        "history word \"{matched}\": it tells how the code changed, which git \
                         records; state what it does in present tense or delete it"
                    ),
                });
            }
        }
    }
    findings
}

/// Every phrase in `line`, leftmost first, each as the original slice of the line.
fn phrases(line: &str) -> Vec<&str> {
    let words = words(line);
    // Words join into a phrase only across exactly one space.
    let joined = |i: usize| &line[words[i].1..words[i + 1].0] == " ";
    let word = |i: usize| &line[words[i].0..words[i].1];
    let mut out = Vec::new();
    for i in 0..words.len() {
        for phrase in PHRASES {
            let parts: Vec<&str> = phrase.split(' ').collect();
            let last = i + parts.len() - 1;
            if last >= words.len() {
                continue;
            }
            let matches = parts
                .iter()
                .enumerate()
                .all(|(k, part)| part.eq_ignore_ascii_case(word(i + k)))
                && (i..last).all(joined);
            let after_article = i > 0
                && joined(i - 1)
                && ARTICLES.iter().any(|a| a.eq_ignore_ascii_case(word(i - 1)));
            if !matches || (phrase == ADJECTIVE && after_article) {
                continue;
            }
            out.push(&line[words[i].0..words[last].1]);
            break;
        }
    }
    out
}
