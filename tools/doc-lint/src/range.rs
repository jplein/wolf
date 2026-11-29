//! The `registry-range` rule: two code spans joined as a range, such as "`0` … `30`".

use crate::count::EXEMPT_PREFIX;
use crate::lexer::Comment;
use crate::markdown::{code_spans, prose_lines};
use crate::{Finding, Rule};

/// What may join two token spans of any kind, after trimming spaces.
const SEPARATORS: [&str; 3] = ["…", "...", ".."];

/// What may join two spans only when both hold digits alone: between names it is a subtraction
/// or a pair.
const DIGIT_SEPARATORS: [&str; 2] = ["–", "-"];

/// One finding per comment line holding a range, quoting its leftmost one.
///
/// `text` is the normalized source the `comments` were lexed from, in source order. Doc
/// comments are scanned too; strings never are, since they are not comments.
pub(crate) fn comment_findings(path: &str, text: &str, comments: &[Comment]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for comment in comments {
        let body = &text[comment.byte_span.0..comment.byte_span.1];
        for (offset, line) in body.split('\n').enumerate() {
            push_range(path, comment.start_line + offset, line, &mut findings);
        }
    }
    findings
}

/// One finding per prose line of the Markdown file `rel` holding a range, fences excluded.
pub(crate) fn markdown_findings(rel: &str, text: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    if rel.starts_with(EXEMPT_PREFIX) {
        return findings;
    }
    for (index, line) in prose_lines(text) {
        push_range(rel, index + 1, line, &mut findings);
    }
    findings
}

/// Pushes a finding for the leftmost range in `line`, unless `line_no` already has one.
fn push_range(path: &str, line_no: usize, line: &str, findings: &mut Vec<Finding>) {
    if findings.last().is_some_and(|f| f.line == line_no) {
        return;
    }
    let Some(matched) = first_range(line) else {
        return;
    };
    findings.push(Finding {
        path: path.to_string(),
        line: line_no,
        rule: Rule::RegistryRange,
        message: format!(
            "range \"{matched}\": it goes false when the registry gains a member; name or link \
             the registry instead"
        ),
    });
}

/// The leftmost range of `line`, from the first span's opening backtick to the second's closing
/// one.
fn first_range(line: &str) -> Option<&str> {
    let spans = code_spans(line);
    let b = line.as_bytes();
    spans.windows(2).find_map(|pair| {
        let (first, second) = (&pair[0], &pair[1]);
        if !is_token(first.content) || !is_token(second.content) {
            return None;
        }
        let between = line[first.outer.1..second.outer.0].trim_matches(' ');
        let digits = is_digits(first.content) && is_digits(second.content);
        let joins =
            SEPARATORS.contains(&between) || (digits && DIGIT_SEPARATORS.contains(&between));
        let quoted = first.outer.0 > 0
            && b[first.outer.0 - 1] == b'"'
            && b.get(second.outer.1) == Some(&b'"');
        (joins && !quoted).then(|| &line[first.outer.0..second.outer.1])
    })
}

/// An identifier or integer, or several joined by `::`.
fn is_token(content: &str) -> bool {
    content.split("::").all(|part| {
        !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
    })
}

fn is_digits(content: &str) -> bool {
    !content.is_empty() && content.bytes().all(|c| c.is_ascii_digit())
}
