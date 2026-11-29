//! The `readme-entry` rule: each source file has one `####` entry in the README.md of the
//! nearest directory above it that has one, and each entry names a path in that directory.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use crate::markdown::{code_spans, headings};
use crate::refs::is_path_byte;
use crate::{language_for, read_lossy, Finding, Rule};

/// Files with a language that get no entry: the build manifests.
const NO_ENTRY: [&str; 2] = ["Cargo.toml", "BUILD.bazel"];

/// The `readme-entry` findings over the walked `files`, root-relative. Every finding is reported
/// against a README: an unlisted source file at its line 1, a bad entry at its heading's line.
pub(crate) fn entry_findings(root: &Path, files: &[String]) -> Vec<Finding> {
    let readmes: Vec<&str> = files
        .iter()
        .map(String::as_str)
        .filter(|f| is_readme(f))
        .collect();
    let dirs: BTreeSet<&str> = readmes.iter().map(|&r| readme_dir(r)).collect();
    let mut findings = Vec::new();
    for &readme in &readmes {
        let dir = readme_dir(readme);
        let text = read_lossy(&root.join(readme)).unwrap_or_default();
        let listed = check_entries(root, readme, &text, &dirs, &mut findings);
        for rel in files.iter().filter(|f| is_source(f)) {
            if owner(rel, &dirs) != Some(dir) {
                continue;
            }
            if !listed.contains_key(rel.as_str()) {
                let name = &rel[dir.len() + 1..];
                findings.push(finding(readme, 1, format!("{name} has no #### entry")));
            }
        }
    }
    findings
}

/// A README in a subdirectory; the root's own `README.md` holds no entries.
fn is_readme(rel: &str) -> bool {
    rel.ends_with("/README.md")
}

fn readme_dir(readme: &str) -> &str {
    readme
        .strip_suffix("README.md")
        .unwrap_or(readme)
        .trim_end_matches('/')
}

/// A file with a doc-lint language, less the build manifests; data files need no entry.
fn is_source(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    language_for(Path::new(rel)).is_some() && !NO_ENTRY.contains(&name)
}

/// The nearest directory above `rel` that has a README, which describes `rel` under its path
/// relative to that directory.
fn owner<'a>(rel: &str, dirs: &BTreeSet<&'a str>) -> Option<&'a str> {
    let mut dir = rel;
    while let Some((parent, _)) = dir.rsplit_once('/') {
        if let Some(found) = dirs.get(parent) {
            return Some(*found);
        }
        dir = parent;
    }
    None
}

/// Reports `readme`'s bad entries into `findings`, and returns each entry's resolved path with
/// the line of its first heading.
fn check_entries(
    root: &Path,
    readme: &str,
    text: &str,
    dirs: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) -> HashMap<String, usize> {
    let dir = readme_dir(readme);
    let mut listed = HashMap::new();
    for heading in headings(text) {
        if heading.level != 4 {
            continue;
        }
        let Some(path) = entry_path(&heading.text) else {
            continue;
        };
        let line = heading.line;
        let Some(resolved) = resolve(dir, path) else {
            findings.push(finding(readme, line, format!("{path} is outside {dir}/")));
            continue;
        };
        if let Some(first) = listed.get(&resolved) {
            let message = format!("{path} has a second entry; its first is at line {first}");
            findings.push(finding(readme, line, message));
            continue;
        }
        let is_dir = path.ends_with('/');
        let target = root.join(&resolved);
        let exists = if is_dir {
            target.is_dir()
        } else {
            target.is_file()
        };
        let home = owner(&resolved, dirs).unwrap_or(dir);
        if !exists {
            findings.push(finding(readme, line, format!("{path} does not exist")));
        } else if !is_dir && home != dir {
            findings.push(finding(
                readme,
                line,
                format!("{path} belongs to {home}/README.md"),
            ));
        }
        listed.insert(resolved, line);
    }
    listed
}

/// The path a heading names when its whole title is one code span holding a path with a `.` or
/// a `/`; a title such as a Lua function or a constant name is no entry.
fn entry_path(title: &str) -> Option<&str> {
    let spans = code_spans(title);
    let [span] = spans.as_slice() else {
        return None;
    };
    let path = span.content.trim();
    let whole = span.outer == (0, title.len());
    let is_path = path.bytes().all(is_path_byte) && path.contains(['.', '/']);
    (whole && !path.is_empty() && is_path).then_some(path)
}

/// `path` joined onto `dir` with `.` and `..` folded, or `None` when it leaves `dir`.
fn resolve(dir: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    let resolved = parts.join("/");
    resolved.starts_with(&format!("{dir}/")).then_some(resolved)
}

fn finding(readme: &str, line: usize, message: String) -> Finding {
    Finding {
        path: readme.to_string(),
        line,
        rule: Rule::ReadmeEntry,
        message,
    }
}
