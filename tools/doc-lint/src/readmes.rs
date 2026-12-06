//! README structure: the `readme-file-section` and `decisions-link` rules.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::markdown::{code_spans, has_scheme, headings, links, percent_decode};
use crate::refs::is_path_byte;
use crate::{read_lossy, Finding, Rule};

/// `readme-file-section` findings for the walked Markdown file `rel`: each heading of a README
/// below the root whose whole title is one code span holding a path.
pub(crate) fn section_findings(rel: &str, text: &str) -> Vec<Finding> {
    if !rel.ends_with("/README.md") {
        return Vec::new();
    }
    headings(text)
        .into_iter()
        .filter_map(|h| {
            let path = section_path(&h.text)?;
            let message = format!(
                "heading \"{}\" is a section for {path}; a README has no section per file",
                h.text
            );
            Some(Finding {
                path: rel.to_string(),
                line: h.line,
                rule: Rule::ReadmeFileSection,
                message,
            })
        })
        .collect()
}

/// The path a heading names when its whole title is one code span holding a path with a `.` or
/// a `/`; a title such as a function or a constant name names none.
fn section_path(title: &str) -> Option<&str> {
    let spans = code_spans(title);
    let [span] = spans.as_slice() else {
        return None;
    };
    let path = span.content.trim();
    let whole = span.outer == (0, title.len());
    let is_path = path.bytes().all(is_path_byte) && path.contains(['.', '/']);
    (whole && !path.is_empty() && is_path).then_some(path)
}

/// `decisions-link` findings over the walked `files`, each at line 1: a decisions file that links
/// no README linking it back, and a README's link to a decisions file that does not link back.
pub(crate) fn decisions_findings(root: &Path, files: &[String]) -> Vec<Finding> {
    let mut targets: HashMap<&str, HashSet<String>> = HashMap::new();
    for rel in files.iter().filter(|f| is_decisions(f) || is_readme(f)) {
        let text = read_lossy(&root.join(rel)).unwrap_or_default();
        targets.insert(rel, link_targets(rel, &text));
    }
    let links_to = |from: &str, to: &str| targets.get(from).is_some_and(|t| t.contains(to));
    let mut findings = Vec::new();
    for (&rel, linked) in &targets {
        if is_decisions(rel) {
            if !linked.iter().any(|r| is_readme(r) && links_to(r, rel)) {
                let message = format!("{rel} links no README.md that links back to it");
                findings.push(finding(rel, message));
            }
            continue;
        }
        for target in linked.iter().filter(|t| is_decisions(t)) {
            if targets.contains_key(target.as_str()) && !links_to(target, rel) {
                let message =
                    format!("{rel} links the decisions file {target}, which does not link back");
                findings.push(finding(rel, message));
            }
        }
    }
    findings
}

fn is_readme(rel: &str) -> bool {
    rel == "README.md" || rel.ends_with("/README.md")
}

/// Whether `rel` is a decisions file: at the root of `notes/`, named `<dir>-decisions.md` or,
/// with the collision suffix, `<dir>-decisions-<n>.md`.
fn is_decisions(rel: &str) -> bool {
    let Some(name) = rel
        .strip_prefix("notes/")
        .and_then(|n| n.strip_suffix(".md"))
    else {
        return false;
    };
    let base = match name.rsplit_once('-') {
        Some((base, n)) if !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()) => base,
        _ => name,
    };
    !name.contains('/') && base.ends_with("-decisions")
}

/// The root-relative paths the Markdown file `rel` links, fragments dropped and `.` and `..`
/// folded; a target with a URI scheme, or one that leaves the root, is left out.
fn link_targets(rel: &str, text: &str) -> HashSet<String> {
    let dir = rel.rsplit_once('/').map_or("", |(dir, _)| dir);
    links(text)
        .into_iter()
        .filter(|(_, target)| !has_scheme(target))
        .filter_map(|(_, target)| {
            let path = target.split('#').next().unwrap_or_default();
            let path = percent_decode(path);
            match path.strip_prefix('/') {
                Some(abs) => fold("", abs),
                None => fold(dir, &path),
            }
        })
        .collect()
}

/// `path` joined onto `dir` with `.` and `..` folded, or `None` when it leaves the root.
fn fold(dir: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn finding(rel: &str, message: String) -> Finding {
    Finding {
        path: rel.to_string(),
        line: 1,
        rule: Rule::DecisionsLink,
        message,
    }
}
