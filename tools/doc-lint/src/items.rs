//! The `item-ref` rule: a `<file>.rs::<item>` code span whose item no matching file declares.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::count::EXEMPT_PREFIX;
use crate::lexer::{self, Comment};
use crate::markdown::{code_spans, prose_lines};
use crate::{read_lossy, Finding, Language, Rule, WalkConfig};

/// The keywords whose next word is the name they declare. `static mut` is handled on its own.
const DECLARING: [&str; 10] = [
    "fn",
    "struct",
    "enum",
    "union",
    "trait",
    "type",
    "const",
    "static",
    "mod",
    "macro_rules!",
];

/// The `.rs` files of a walk and, read on first use, the names each declares.
pub(crate) struct ItemIndex {
    root: PathBuf,
    /// Root-relative, sorted.
    files: Vec<String>,
    declared: HashMap<String, HashSet<String>>,
}

impl ItemIndex {
    /// The index over the `.rs` files among `files`, the walk of `root`.
    pub(crate) fn new(root: &Path, files: &[String]) -> ItemIndex {
        ItemIndex {
            root: root.to_path_buf(),
            files: files
                .iter()
                .filter(|f| f.ends_with(".rs"))
                .cloned()
                .collect(),
            declared: HashMap::new(),
        }
    }

    /// The files whose root-relative path is `path` or ends in `/` and `path`.
    fn candidates(&self, path: &str) -> Vec<String> {
        self.files
            .iter()
            .filter(|f| {
                f.as_str() == path || f.strip_suffix(path).is_some_and(|head| head.ends_with('/'))
            })
            .cloned()
            .collect()
    }

    fn declares(&mut self, file: &str, ident: &str) -> bool {
        let root = &self.root;
        self.declared
            .entry(file.to_string())
            .or_insert_with(|| declarations(&read_lossy(&root.join(file)).unwrap_or_default()))
            .contains(ident)
    }
}

/// One finding per broken reference in the comment lines of the source `path`, doc comments
/// included.
pub(crate) fn comment_findings(
    path: &str,
    text: &str,
    comments: &[Comment],
    index: &mut ItemIndex,
    cfg: &WalkConfig,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    for comment in comments {
        let body = &text[comment.byte_span.0..comment.byte_span.1];
        for (offset, line) in body.split('\n').enumerate() {
            let line_no = comment.start_line + offset;
            push_broken(path, line_no, line, index, cfg, &mut findings);
        }
    }
    findings
}

/// One finding per broken reference in the prose lines of the Markdown file `rel`, fences
/// excluded.
pub(crate) fn markdown_findings(
    rel: &str,
    text: &str,
    index: &mut ItemIndex,
    cfg: &WalkConfig,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    if rel.starts_with(EXEMPT_PREFIX) {
        return findings;
    }
    for (i, line) in prose_lines(text) {
        push_broken(rel, i + 1, line, index, cfg, &mut findings);
    }
    findings
}

fn push_broken(
    path: &str,
    line_no: usize,
    line: &str,
    index: &mut ItemIndex,
    cfg: &WalkConfig,
    findings: &mut Vec<Finding>,
) {
    for span in code_spans(line) {
        let Some((file, ident)) = reference(span.content) else {
            continue;
        };
        if cfg.skips_prefix(file) {
            continue;
        }
        let candidates = index.candidates(file);
        let content = span.content;
        let message = if candidates.is_empty() {
            format!("\"{content}\": no .rs file in the tree ends in {file}")
        } else if candidates.iter().any(|c| index.declares(c, ident)) {
            continue;
        } else {
            format!("\"{content}\": no {file} in the tree declares {ident}")
        };
        findings.push(Finding {
            path: path.to_string(),
            line: line_no,
            rule: Rule::ItemRef,
            message,
        });
    }
}

/// The path and item of a span that is a reference in full, with an optional trailing `()`.
fn reference(content: &str) -> Option<(&str, &str)> {
    let content = content.strip_suffix("()").unwrap_or(content);
    let (file, ident) = content.split_once("::")?;
    let stem = file.strip_suffix(".rs")?;
    let path_byte =
        |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'@' | b'+' | b'/' | b'-');
    let path_ok = !stem.is_empty() && !file.starts_with('/') && file.bytes().all(path_byte);
    (path_ok && is_ident(ident)).then_some((file, ident))
}

fn is_ident(s: &str) -> bool {
    s.bytes()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

/// The names `text`, lexed as Rust, declares in code: its comments and strings are blanked first.
fn declarations(text: &str) -> HashSet<String> {
    let text = lexer::normalize(text);
    let lexed = lexer::lex(&text, Language::Rust);
    let mut code = text.into_bytes();
    let spans = lexed.comments.iter().map(|c| c.byte_span);
    for (start, end) in spans.chain(lexed.strings.iter().copied()) {
        code[start..end].fill(b' ');
    }
    let code = String::from_utf8_lossy(&code);
    let tokens = tokens(&code);
    let mut out = HashSet::new();
    for (i, token) in tokens.iter().enumerate() {
        if !DECLARING.contains(token) {
            continue;
        }
        let next = match tokens.get(i + 1) {
            Some(&"mut") if *token == "static" => tokens.get(i + 2),
            next => next,
        };
        if let Some(name) = next.filter(|n| is_ident(n)) {
            out.insert(name.to_string());
        }
    }
    out
}

/// The words of `code`, `!` included so that `macro_rules!` is one; a lifetime such as `'a` is
/// left out, so that the word after `'static` is not read as a declared name.
fn tokens(code: &str) -> Vec<&str> {
    let is_word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'!';
    let b = code.as_bytes();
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
        if start == 0 || b[start - 1] != b'\'' {
            out.push(&code[start..i]);
        }
    }
    out
}
