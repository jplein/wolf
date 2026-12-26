//! `lost-sentences`: the sentences that a change of Markdown takes from every file, and those it
//! leaves in more files than before, read from a tree of Markdown files before it and one after.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::fs;
use std::path::Path;

use crate::markdown::prose_lines;
use crate::{walk, WalkConfig};

/// A sentence that a changed file held before the change and that the change lost or doubled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentenceChange {
    /// The changed file that held the sentence before, relative to the trees.
    pub path: String,
    /// The sentence as [`sentence_units`] gives it.
    pub unit: String,
    /// How many files hold it after the change: 0 when it is lost.
    pub holders: usize,
}

impl SentenceChange {
    /// Whether no file holds the sentence after the change.
    pub fn is_lost(&self) -> bool {
        self.holders == 0
    }
}

impl fmt::Display for SentenceChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_lost() {
            write!(f, "lost {}: {}", self.path, self.unit)
        } else {
            write!(
                f,
                "doubled {} ({} files): {}",
                self.path, self.holders, self.unit
            )
        }
    }
}

/// The units of a Markdown text: each table row whole, and each sentence of every other line.
///
/// Fenced code, a table's rule row and the `Last verified at` line are no unit. A link or an image
/// is written `[]`, its text and target dropped, and a line drops its heading or list marker and
/// every `**`, with each run of whitespace made one space. A sentence ends at `.`, `!` or `?`
/// before a space and an ASCII capital, a backtick, `[`, `(` or `"`.
pub fn sentence_units(text: &str) -> BTreeSet<String> {
    let mut units = BTreeSet::new();
    for (_, raw) in prose_lines(text) {
        let linked = strip_link_targets(raw);
        let line = strip_marker(&linked).replace("**", "");
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        let rule_row = line.chars().all(|c| matches!(c, '|' | ':' | '-' | ' '));
        if rule_row || line.starts_with("Last verified at") {
            continue;
        }
        if line.starts_with('|') {
            units.insert(line);
            continue;
        }
        units.extend(split_sentences(&line).into_iter().map(str::to_string));
    }
    units
}

/// Every sentence that a Markdown file under `before` held and that the file under `after`
/// differs from, as a sentence no Markdown file under `after` holds, or one that more files hold
/// there than under `before`, and more than one.
///
/// The files are every `*.md` under each tree, read as UTF-8 with invalid bytes replaced. A
/// non-empty `filters` lists only the changed files each names, as a file or a directory of
/// either tree, while whether a sentence is held is still read from every file. The changes are
/// sorted by path, then sentence. The error names a tree that is not a directory, a file that
/// cannot be read, or a filter that names no Markdown file of either tree.
pub fn lost_sentences(
    before: &Path,
    after: &Path,
    filters: &[&str],
) -> Result<Vec<SentenceChange>, String> {
    let old = markdown_tree(before)?;
    let new = markdown_tree(after)?;
    if let Some(filter) = filters
        .iter()
        .find(|f| !old.keys().chain(new.keys()).any(|p| covers(f, p)))
    {
        return Err(format!("{filter}: no Markdown file of either tree"));
    }
    let old_units: BTreeMap<&str, BTreeSet<String>> = old
        .iter()
        .map(|(path, text)| (path.as_str(), sentence_units(text)))
        .collect();
    let new_units: Vec<BTreeSet<String>> = new.values().map(|t| sentence_units(t)).collect();
    let old_holders = holders(old_units.values());
    let new_holders = holders(new_units.iter());
    let changed: BTreeSet<&str> = old
        .keys()
        .chain(new.keys())
        .map(String::as_str)
        .filter(|p| old.get(*p) != new.get(*p))
        .filter(|p| filters.is_empty() || filters.iter().any(|f| covers(f, p)))
        .collect();
    let mut changes = Vec::new();
    for path in changed {
        let Some(units) = old_units.get(path) else {
            continue;
        };
        for unit in units {
            let after_count = new_holders.get(unit.as_str()).copied().unwrap_or(0);
            let before_count = old_holders.get(unit.as_str()).copied().unwrap_or(0);
            if after_count == 0 || after_count > before_count.max(1) {
                changes.push(SentenceChange {
                    path: path.to_string(),
                    unit: unit.clone(),
                    holders: after_count,
                });
            }
        }
    }
    Ok(changes)
}

/// Every `*.md` file under `dir`, root-relative, with its text.
fn markdown_tree(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    if !dir.is_dir() {
        return Err(format!("{}: not a directory", dir.display()));
    }
    let every_file = WalkConfig {
        skip_dir_names: Vec::new(),
        skip_prefixes: Vec::new(),
        walk_prefixes: Vec::new(),
        string_skip_prefixes: Vec::new(),
    };
    let mut files = BTreeMap::new();
    for rel in walk::walk(dir, &every_file) {
        if !rel.ends_with(".md") {
            continue;
        }
        let bytes = fs::read(dir.join(&rel)).map_err(|e| format!("{rel}: {e}"))?;
        files.insert(rel, String::from_utf8_lossy(&bytes).into_owned());
    }
    Ok(files)
}

/// How many of `sets` hold each unit.
fn holders<'a>(sets: impl Iterator<Item = &'a BTreeSet<String>>) -> HashMap<&'a str, usize> {
    let mut counts = HashMap::new();
    for set in sets {
        for unit in set {
            *counts.entry(unit.as_str()).or_insert(0) += 1;
        }
    }
    counts
}

/// Whether `filter` names `path` or a directory holding it.
fn covers(filter: &str, path: &str) -> bool {
    let filter = filter.trim_start_matches("./").trim_end_matches('/');
    path == filter
        || path
            .strip_prefix(filter)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// `line` with each `[text](target)`, a leading `!` included, written `[]`.
fn strip_link_targets(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::new();
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(end) = link_end(line, i) {
                let start = if i > copied && bytes[i - 1] == b'!' {
                    i - 1
                } else {
                    i
                };
                out.push_str(&line[copied..start]);
                out.push_str("[]");
                copied = end;
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&line[copied..]);
    out
}

/// The end of the link whose `[` is at `open`: its text runs to the next `]`, which `(` follows,
/// and its target to the next `)`.
fn link_end(line: &str, open: usize) -> Option<usize> {
    let close = open + 1 + line[open + 1..].find(']')?;
    if line.as_bytes().get(close + 1) != Some(&b'(') {
        return None;
    }
    let paren = close + 2 + line[close + 2..].find(')')?;
    Some(paren + 1)
}

/// `line` less a heading's `#`s, a `-` or `*` bullet or a `1.` number, and the whitespace before
/// and after it, when whitespace follows it.
fn strip_marker(line: &str) -> &str {
    let rest = line.trim_start();
    let marker = if rest.starts_with('#') {
        rest.len() - rest.trim_start_matches('#').len()
    } else if rest.starts_with('-') || rest.starts_with('*') {
        1
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || !rest[digits..].starts_with('.') {
            return line;
        }
        digits + 1
    };
    let after = &rest[marker..];
    if after.starts_with(char::is_whitespace) {
        after.trim_start()
    } else {
        line
    }
}

/// The sentences of a line whose whitespace runs are single spaces.
fn split_sentences(line: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut sentences = Vec::new();
    let mut start = 0;
    for k in 1..chars.len().saturating_sub(1) {
        let (at, c) = chars[k];
        let ends = matches!(chars[k - 1].1, '.' | '!' | '?');
        let opens = matches!(chars[k + 1].1, 'A'..='Z' | '`' | '[' | '(' | '"');
        if c == ' ' && ends && opens {
            sentences.push(&line[start..at]);
            start = at + 1;
        }
    }
    sentences.push(&line[start..]);
    sentences.retain(|s| !s.is_empty());
    sentences
}
