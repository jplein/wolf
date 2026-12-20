//! Pure, toolkit-free hierarchical projection of the picker's flat file list.
//!
//! The file picker (`wolf-core`'s `FileSearch`) produces a *flat* list of
//! [`crate::FileEntry`] values, each carrying a relative, `/`-separated
//! `display` path and an absolute `path`. The sidebar tree, however, is a
//! *hierarchy*: directories that contain (transitively) listed files, with files
//! as leaves. This module holds the pure projection from the flat list into the
//! per-directory children that a lazy outline/tree view needs, plus the "which
//! ancestor dirs must be expanded to reveal this file" helper used when the
//! current buffer changes.
//!
//! A file search keeps its projection as a [`TreeIndex`], which applies the list's changes
//! rather than being rebuilt: after [`TreeIndex::add`] of the entries a change adds and
//! [`TreeIndex::remove`] of those it removes, in either order, the index of a list equals
//! [`TreeIndex::build`] of the list after the change.
//!
//! Keeping this toolkit-free is what lets it be unit-tested headlessly, exactly
//! mirroring how `rank.rs` and `layout.rs` keep their decisions pure and
//! testable with no display server, no widget, and no live Neovim. The platform
//! tree views (`wolf-gnome`'s `tree_view.rs`, `wolf-macos`'s `FileTreeView`) are
//! the only places that wrap these results in widgets.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use crate::FileEntry;

/// One immediate child of a directory in the projected tree: either a
/// sub-directory (`Dir`) or a leaf file (`File`).
///
/// `rel_path` is the full relative, `/`-separated path from the cwd root to this
/// node (so a directory `b` under `a` has `name = "b"`, `rel_path = "a/b"`). A
/// `File`'s `rel_path` equals the originating [`crate::FileEntry::display`],
/// and its `abs_path` is that entry's absolute `path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeNode {
    /// A directory that (transitively) contains at least one listed file.
    Dir {
        /// The immediate component name (last segment of `rel_path`).
        name: String,
        /// The full relative path from the cwd root to this directory.
        rel_path: String,
    },
    /// A leaf file.
    File {
        /// The immediate component name (file name).
        name: String,
        /// The full relative path from the cwd root (== the entry's `display`).
        rel_path: String,
        /// The absolute filesystem path (== the entry's `path`).
        abs_path: std::path::PathBuf,
    },
}

/// Projects the flat file list into the IMMEDIATE children of `dir`.
///
/// `dir == ""` means the cwd root. Each [`crate::FileEntry::display`] is a
/// relative, `/`-separated path; an entry contributes a child of `dir` iff it
/// lives under `dir`. The component immediately after `dir` becomes either a
/// `File` (when it is the entry's final component) or a `Dir` (when more
/// components follow). Directory nodes are deduped by `rel_path` (many files may
/// imply one dir). A file and a directory of one path show as the file, and
/// entries of one display show as the one first in [`crate::files::entry_order`].
/// The result is sorted directories-first, then files, each group
/// case-insensitively by `name` with `rel_path` as a deterministic tie-break.
#[must_use]
pub fn children_of(entries: &[crate::FileEntry], dir: &str) -> Vec<TreeNode> {
    TreeIndex::build(entries).children_of(dir).to_vec()
}

/// The projection ordering for two sibling [`TreeNode`]s: directories first,
/// then case-insensitively by `name` (via `to_ascii_lowercase`), with `rel_path`
/// as a deterministic tie-break.
fn node_cmp(a: &TreeNode, b: &TreeNode) -> std::cmp::Ordering {
    key_cmp(node_key(a), node_key(b))
}

/// [`node_cmp`] over the `(is a directory, name, rel_path)` keys of two nodes.
fn key_cmp<'a>(a: (bool, &'a str, &'a str), b: (bool, &'a str, &'a str)) -> std::cmp::Ordering {
    let (a_is_dir, a_name, a_rel) = a;
    let (b_is_dir, b_name, b_rel) = b;
    let lower = |name: &'a str| name.bytes().map(|byte| byte.to_ascii_lowercase());
    // Directories first.
    b_is_dir.cmp(&a_is_dir).then_with(|| {
        lower(a_name)
            .cmp(lower(b_name))
            .then_with(|| a_rel.cmp(b_rel))
    })
}

/// The `(is a directory, name, rel_path)` key that [`node_cmp`] orders a node by.
fn node_key(node: &TreeNode) -> (bool, &str, &str) {
    let (name, rel_path) = node_name_rel(node);
    (matches!(node, TreeNode::Dir { .. }), name, rel_path)
}

/// A file search's projection: each directory's rel-path mapped to its IMMEDIATE children.
///
/// This is the O(children) counterpart of the free [`children_of`]: instead of
/// re-scanning the entire flat list on every per-directory query, the index keeps each
/// directory's children sorted with [`node_cmp`]. A lookup is a hash probe per path component
/// returning a borrowed slice, so AppKit's per-child callback storm hits memory, not a full
/// rescan.
///
/// The index applies a list's changes: after [`add`](Self::add) of the entries a change adds
/// and [`remove`](Self::remove) of those it removes, in either order, the index of a list L
/// equals [`TreeIndex::build`] of L less the removed entries plus the added ones. The file
/// search publishes it with each version as [`crate::files::FileSearchState::tree`].
///
/// A clone shares every directory with the original. A change copies only the directories it
/// touches and those on the path to them, and a version never changes once made, so a reader
/// holding one keeps it whole while later versions are made from it.
///
/// The projection semantics are IDENTICAL to the free `children_of`: directories
/// first, then files, each group case-insensitively by `name` with `rel_path` as a
/// tie-break; directory nodes deduped by `rel_path` (many files may imply one
/// dir); files as leaves; a file and a directory of one path show as the file;
/// entries of one display show as the one first in [`crate::files::entry_order`];
/// `dir == ""` == the cwd root.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeIndex {
    /// The node above every directory: a directory's node is the one its rel-path's
    /// `/`-separated components reach through [`Node::next`], so `""` is `root.next[""]`.
    root: Arc<Node>,
}

/// One directory of a [`TreeIndex`], and the trie below it.
///
/// No node but the index's root is empty, without children and `next`, so two indexes that
/// project alike are equal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Node {
    /// The directory's immediate children, in [`node_cmp`] order.
    children: Arc<Vec<TreeNode>>,
    /// The nodes one path component below, by component.
    next: HashMap<Arc<str>, Arc<Node>>,
}

impl Node {
    fn is_empty(&self) -> bool {
        self.children.is_empty() && self.next.is_empty()
    }
}

/// Which node one entry contributes to a path: a directory, or a file of that absolute path.
#[derive(Clone, Copy)]
enum Pick<'a> {
    Dir,
    File(&'a Path),
}

impl Pick<'_> {
    /// Of two contributions to one path, whether `self` shows rather than `other`: a file beats
    /// a directory, and of two files the one whose absolute path is lower in bytes, as
    /// [`crate::files::entry_order`] places it first.
    fn beats(self, other: Pick<'_>) -> bool {
        match (self, other) {
            (Pick::File(_), Pick::Dir) => true,
            (Pick::File(a), Pick::File(b)) => a.as_os_str() < b.as_os_str(),
            (Pick::Dir, _) => false,
        }
    }

    /// The pick that `node` shows.
    fn of(node: &TreeNode) -> Pick<'_> {
        match node {
            TreeNode::Dir { .. } => Pick::Dir,
            TreeNode::File { abs_path, .. } => Pick::File(abs_path),
        }
    }

    /// The node that shows the pick at `rel_path`.
    fn node(self, rel_path: &str) -> TreeNode {
        let name = last_component(rel_path).to_string();
        let rel_path = rel_path.to_string();
        match self {
            Pick::Dir => TreeNode::Dir { name, rel_path },
            Pick::File(abs_path) => TreeNode::File {
                name,
                rel_path,
                abs_path: abs_path.to_path_buf(),
            },
        }
    }
}

/// One step of an entry's display: a non-empty component's rel-path, `child`, under the
/// rel-path before it, `parent`, and whether it is the display's last component.
struct Step<'a> {
    parent: &'a str,
    child: &'a str,
    last: bool,
}

/// The steps of `display`, root first. Empty components contribute no node.
fn steps(display: &str) -> impl Iterator<Item = Step<'_>> {
    let mut start = 0;
    display.split('/').filter_map(move |component| {
        let begin = start;
        let end = begin + component.len();
        start = end + 1;
        (!component.is_empty()).then(|| Step {
            parent: &display[..begin.saturating_sub(1)],
            child: &display[..end],
            last: end == display.len(),
        })
    })
}

/// The last `/`-separated component of `rel_path`.
fn last_component(rel_path: &str) -> &str {
    rel_path.rsplit('/').next().unwrap_or(rel_path)
}

/// The position in `children`, sorted by [`node_cmp`], of the node whose rel-path is
/// `rel_path`.
fn position(children: &[TreeNode], rel_path: &str) -> Option<usize> {
    let name = last_component(rel_path);
    [true, false].into_iter().find_map(|is_dir| {
        children
            .binary_search_by(|node| key_cmp(node_key(node), (is_dir, name, rel_path)))
            .ok()
    })
}

/// The node that `entries`, in [`crate::files::entry_order`], show at `rel_path`: a file for the
/// first entry that displays as it, else a directory when an entry lies under it.
fn shown(entries: &[FileEntry], rel_path: &str) -> Option<TreeNode> {
    let first = entries.partition_point(|entry| entry.display.as_str() < rel_path);
    if let Some(entry) = entries.get(first).filter(|entry| entry.display == rel_path) {
        return Some(Pick::File(&entry.path).node(rel_path));
    }
    let under = format!("{rel_path}/");
    let first = first + entries[first..].partition_point(|entry| entry.display < under);
    entries
        .get(first)
        .filter(|entry| entry.display.starts_with(&under))
        .map(|_| Pick::Dir.node(rel_path))
}

/// Edits the children of the directory that `path`'s components reach below `node`, copying
/// each node on the way that another version shares, and drops each node the edit empties.
fn edit<'a>(
    node: &mut Arc<Node>,
    mut path: impl Iterator<Item = &'a str>,
    change: impl FnOnce(&mut Vec<TreeNode>),
) {
    let node = Arc::make_mut(node);
    match path.next() {
        None => change(Arc::make_mut(&mut node.children)),
        Some(component) => {
            let below = node.next.entry(Arc::from(component)).or_default();
            edit(below, path, change);
            if below.is_empty() {
                node.next.remove(component);
            }
        }
    }
}

impl TreeIndex {
    /// Builds the index of `entries`, in any order.
    #[must_use]
    pub fn build(entries: &[crate::FileEntry]) -> TreeIndex {
        let mut index = TreeIndex::default();
        index.add(entries);
        index
    }

    /// The IMMEDIATE children of `dir` (`""` == the cwd root) as a borrowed slice,
    /// or the empty slice for an unknown directory.
    #[must_use]
    pub fn children_of(&self, dir: &str) -> &[TreeNode] {
        let mut node = &self.root;
        for component in dir.split('/') {
            match node.next.get(component) {
                Some(below) => node = below,
                None => return &[],
            }
        }
        node.children.as_slice()
    }

    /// The `rel_path` of the file node whose absolute path is exactly `abs`, or
    /// `None`. A scan of every node, as the free [`rel_path_for`] scans the
    /// entries.
    #[must_use]
    pub fn rel_path_for(&self, abs: &std::path::Path) -> Option<&str> {
        let mut nodes = vec![&self.root];
        while let Some(node) = nodes.pop() {
            let found = node.children.iter().find_map(|child| match child {
                TreeNode::File {
                    rel_path, abs_path, ..
                } if abs_path == abs => Some(rel_path.as_str()),
                _ => None,
            });
            if found.is_some() {
                return found;
            }
            nodes.extend(node.next.values());
        }
        None
    }

    /// Adds `added` to the index, each entry showing where it beats the node a path holds.
    pub(crate) fn add(&mut self, added: &[FileEntry]) {
        let mut dirs: HashMap<&str, HashMap<&str, Pick<'_>>> = HashMap::new();
        for entry in added {
            for step in steps(&entry.display) {
                let pick = if step.last {
                    Pick::File(&entry.path)
                } else {
                    Pick::Dir
                };
                dirs.entry(step.parent)
                    .or_default()
                    .entry(step.child)
                    .and_modify(|held| {
                        if pick.beats(*held) {
                            *held = pick;
                        }
                    })
                    .or_insert(pick);
            }
        }
        for (dir, picks) in dirs {
            let children = self.children_of(dir);
            let changes = picks
                .into_iter()
                .filter_map(|(rel_path, pick)| {
                    let held = position(children, rel_path);
                    let shows = held.is_none_or(|i| pick.beats(Pick::of(&children[i])));
                    shows.then(|| (held, Some(pick.node(rel_path))))
                })
                .collect();
            self.replace(dir, changes);
        }
    }

    /// Removes `removed` from the index, given `entries`, the list after the change, in
    /// [`crate::files::entry_order`]: each path a removed entry touched shows what `entries`
    /// show there.
    pub(crate) fn remove(&mut self, entries: &[FileEntry], removed: &[FileEntry]) {
        let mut dirs: HashMap<&str, HashSet<&str>> = HashMap::new();
        for entry in removed {
            for step in steps(&entry.display) {
                dirs.entry(step.parent).or_default().insert(step.child);
            }
        }
        for (dir, paths) in dirs {
            let children = self.children_of(dir);
            let changes = paths
                .into_iter()
                .filter_map(|rel_path| {
                    let held = position(children, rel_path);
                    let shows = shown(entries, rel_path);
                    (held.map(|i| &children[i]) != shows.as_ref()).then_some((held, shows))
                })
                .collect();
            self.replace(dir, changes);
        }
    }

    /// Replaces children of `dir`: each change drops the child at its position, when it has
    /// one, and puts its node in, when it has one. Touches nothing when there is no change.
    fn replace(&mut self, dir: &str, changes: Vec<(Option<usize>, Option<TreeNode>)>) {
        if changes.is_empty() {
            return;
        }
        let mut gone: Vec<usize> = changes.iter().filter_map(|(held, _)| *held).collect();
        gone.sort_unstable();
        edit(&mut self.root, dir.split('/'), |children| {
            let mut gone = gone.into_iter().peekable();
            let mut position = 0;
            children.retain(|_| {
                let keep = gone.peek() != Some(&position);
                if !keep {
                    gone.next();
                }
                position += 1;
                keep
            });
            children.extend(changes.into_iter().filter_map(|(_, node)| node));
            children.sort_by(node_cmp);
        });
    }
}

/// Returns the ancestor directory rel-paths of `rel_path`, from the cwd root
/// down to the node's parent.
///
/// `"a/b/c.md"` => `["a", "a/b"]`; `"c.md"` (no `/`) => `[]`; `""` => `[]`.
#[must_use]
pub fn ancestors_to_reveal(rel_path: &str) -> Vec<String> {
    if rel_path.is_empty() {
        return Vec::new();
    }

    let components: Vec<&str> = rel_path.split('/').collect();
    // Drop the final component (the node itself); accumulate prefixes of the
    // rest.
    let mut result = Vec::new();
    let mut prefix = String::new();
    for component in &components[..components.len().saturating_sub(1)] {
        if prefix.is_empty() {
            prefix.push_str(component);
        } else {
            prefix.push('/');
            prefix.push_str(component);
        }
        result.push(prefix.clone());
    }
    result
}

/// Returns the `rel_path` of either [`TreeNode`] variant.
#[must_use]
pub fn node_rel_path(node: &TreeNode) -> &str {
    match node {
        TreeNode::Dir { rel_path, .. } | TreeNode::File { rel_path, .. } => rel_path,
    }
}

/// Helper: the `(name, rel_path)` pair of either variant, for sorting.
fn node_name_rel(node: &TreeNode) -> (&str, &str) {
    match node {
        TreeNode::Dir { name, rel_path } | TreeNode::File { name, rel_path, .. } => {
            (name, rel_path)
        }
    }
}

/// Maps an absolute path to its tree-display string by finding the FIRST
/// [`crate::FileEntry`] whose `path` equals `abs` exactly, returning a clone of
/// that entry's `display`. Returns `None` if no entry matches.
///
/// The match is EXACT: a prefix of an entry's path (e.g. a parent directory) does
/// not match. This is the current-file -> tree-display projection used by the
/// sidebar's reveal logic.
#[must_use]
pub fn rel_path_for(entries: &[crate::FileEntry], abs: &std::path::Path) -> Option<String> {
    entries
        .iter()
        .find(|entry| entry.path == abs)
        .map(|entry| entry.display.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use crate::FileEntry;

    // Builds a `FileEntry` whose `path` is `/root/{display}`.
    fn fe(display: &str) -> FileEntry {
        FileEntry {
            path: PathBuf::from(format!("/root/{display}")),
            display: display.into(),
        }
    }

    /// Convenience: the synthesized absolute path for a `display`, matching the
    /// `fe()` convention, so File-node `abs_path` assertions read clearly.
    fn abs(display: &str) -> PathBuf {
        PathBuf::from(format!("/root/{display}"))
    }

    /// Builds the expected Dir node for `rel_path` (its `name` is the final
    /// component of `rel_path`).
    fn dir(rel_path: &str) -> TreeNode {
        let name = rel_path.rsplit('/').next().unwrap_or(rel_path).to_string();
        TreeNode::Dir {
            name,
            rel_path: rel_path.to_string(),
        }
    }

    /// Builds the expected File node for `rel_path` (== display), with `name` the
    /// final component and `abs_path` per the `fe()` convention.
    fn file(rel_path: &str) -> TreeNode {
        let name = rel_path.rsplit('/').next().unwrap_or(rel_path).to_string();
        TreeNode::File {
            name,
            rel_path: rel_path.to_string(),
            abs_path: abs(rel_path),
        }
    }

    // children_of

    #[test]
    fn children_of_root_lists_top_level_dirs_first_then_files() {
        let entries = [
            fe("readme.md"),
            fe("src/main.rs"),
            fe("src/lib.rs"),
            fe("Cargo.toml"),
            fe("docs/intro.md"),
        ];

        let got = children_of(&entries, "");

        // Dirs FIRST (case-insensitive name: "docs" < "src"), then files
        // (case-insensitive: "Cargo.toml" -> 'c' < 'r' <- "readme.md").
        let want = vec![
            dir("docs"),
            dir("src"),
            file("Cargo.toml"),
            file("readme.md"),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn children_of_nested_dir() {
        let entries = [
            fe("readme.md"),
            fe("src/main.rs"),
            fe("src/lib.rs"),
            fe("Cargo.toml"),
            fe("docs/intro.md"),
        ];

        let got = children_of(&entries, "src");

        // Both are leaves under "src", ordered case-insensitively by name:
        // "lib.rs" < "main.rs".
        let want = vec![file("src/lib.rs"), file("src/main.rs")];
        assert_eq!(got, want);

        // Pin the abs_path convention explicitly on a File node.
        match &got[0] {
            TreeNode::File { abs_path, .. } => {
                assert_eq!(
                    *abs_path,
                    abs("src/lib.rs"),
                    "File abs_path == /root/{{display}}"
                );
            }
            other => panic!("expected a File node, got {other:?}"),
        }
    }

    #[test]
    fn children_of_deep_surfaces_intermediate_dir() {
        let entries = [fe("a/b/c.md")];

        // Root surfaces only the top intermediate dir "a".
        assert_eq!(children_of(&entries, ""), vec![dir("a")]);
        // Under "a", the next intermediate dir "b" (rel_path "a/b").
        assert_eq!(children_of(&entries, "a"), vec![dir("a/b")]);
        // Under "a/b", the leaf file "c.md" (rel_path "a/b/c.md").
        assert_eq!(children_of(&entries, "a/b"), vec![file("a/b/c.md")]);
    }

    #[test]
    fn children_of_dedupes_dirs() {
        let entries = [fe("a/x.md"), fe("a/y.md"), fe("a/z.md")];

        // The dir "a" appears exactly once at root despite three files under it.
        assert_eq!(children_of(&entries, ""), vec![dir("a")]);

        // Under "a", all three files, sorted (already case-insensitive ascending).
        let want = vec![file("a/x.md"), file("a/y.md"), file("a/z.md")];
        assert_eq!(children_of(&entries, "a"), want);
    }

    #[test]
    fn only_dirs_with_files_appear() {
        // "a/f.md" yields dir "a"; "b.md" is a top-level FILE, not a dir. There
        // must be no dir named "b" and no phantom/empty dirs.
        let entries = [fe("a/f.md"), fe("b.md")];

        let got = children_of(&entries, "");
        // Dir "a" first, then file "b.md".
        assert_eq!(got, vec![dir("a"), file("b.md")]);

        // Defensive: there is no Dir node whose rel_path is "b".
        assert!(
            !got.iter()
                .any(|n| matches!(n, TreeNode::Dir { rel_path, .. } if rel_path == "b")),
            "a top-level file must not surface a same-named dir"
        );
    }

    #[test]
    fn dirs_sort_before_files_case_insensitive() {
        let entries = [
            fe("Zeta.md"),
            fe("alpha/x.md"),
            fe("Beta.md"),
            fe("gamma/y.md"),
        ];

        let got = children_of(&entries, "");

        // Dirs FIRST, case-insensitive ("alpha" < "gamma"), then files
        // case-insensitive ("Beta" < "Zeta") — case must NOT reorder these.
        let want = vec![dir("alpha"), dir("gamma"), file("Beta.md"), file("Zeta.md")];
        assert_eq!(got, want);
    }

    // ancestors_to_reveal

    #[test]
    fn ancestors_to_reveal_cases() {
        struct Case {
            rel_path: &'static str,
            expected: Vec<String>,
        }

        let cases = [
            Case {
                rel_path: "a/b/c.md",
                expected: vec!["a".to_string(), "a/b".to_string()],
            },
            Case {
                rel_path: "c.md",
                expected: Vec::new(),
            },
            Case {
                rel_path: "a/c.md",
                expected: vec!["a".to_string()],
            },
            Case {
                rel_path: "x/y/z/f.md",
                expected: vec!["x".to_string(), "x/y".to_string(), "x/y/z".to_string()],
            },
        ];

        for case in &cases {
            assert_eq!(
                ancestors_to_reveal(case.rel_path),
                case.expected,
                "rel_path: {}",
                case.rel_path
            );
        }
    }

    // node_rel_path

    #[test]
    fn node_rel_path_both_variants() {
        let d = dir("a/b");
        assert_eq!(node_rel_path(&d), "a/b", "Dir rel_path");

        let f = file("a/b/c.md");
        assert_eq!(node_rel_path(&f), "a/b/c.md", "File rel_path");
    }

    // rel_path_for

    #[test]
    fn rel_path_for_returns_display_of_matching_entry() {
        let entries = [fe("a/b.md"), fe("c.md")];

        // Exact abs-path match returns that entry's `display`.
        assert_eq!(
            rel_path_for(&entries, Path::new("/root/a/b.md")),
            Some("a/b.md".to_string())
        );
        assert_eq!(
            rel_path_for(&entries, Path::new("/root/c.md")),
            Some("c.md".to_string())
        );
    }

    #[test]
    fn rel_path_for_absent_path_is_none() {
        let entries = [fe("a/b.md"), fe("c.md")];
        assert_eq!(rel_path_for(&entries, Path::new("/root/nope.md")), None);
    }

    #[test]
    fn rel_path_for_empty_entries_is_none() {
        let entries: [FileEntry; 0] = [];
        assert_eq!(rel_path_for(&entries, Path::new("/root/a/b.md")), None);
    }

    #[test]
    fn rel_path_for_requires_exact_path_not_prefix() {
        // Only "/root/a/b.md" exists; the parent dir path "/root/a" is a prefix
        // but NOT an entry path, so it must not match.
        let entries = [fe("a/b.md")];
        assert_eq!(rel_path_for(&entries, Path::new("/root/a")), None);
    }

    // edge cases

    #[test]
    fn empty_entries_yield_empty() {
        let entries: [FileEntry; 0] = [];
        assert_eq!(children_of(&entries, ""), Vec::new());
        assert_eq!(children_of(&entries, "a"), Vec::new());
        assert_eq!(ancestors_to_reveal(""), Vec::<String>::new());
    }

    // TreeIndex: the index's `children_of` must return the same vecs as the free `children_of`,
    // however many changes made it.

    #[test]
    fn tree_index_equivalence_all_cases() {
        // The `children_of_root_lists_top_level_dirs_first_then_files` entries plus a deep
        // nested chain, so intermediate dirs can be probed too.
        let entries = [
            fe("readme.md"),
            fe("src/main.rs"),
            fe("src/lib.rs"),
            fe("Cargo.toml"),
            fe("docs/intro.md"),
            fe("a/b/c.md"),
        ];

        let index = TreeIndex::build(&entries);

        // Root: dirs first (case-insensitive: "a" < "docs" < "src"), then files
        // ("Cargo.toml" -> 'c' < 'r' <- "readme.md").
        assert_eq!(
            index.children_of(""),
            &[
                dir("a"),
                dir("docs"),
                dir("src"),
                file("Cargo.toml"),
                file("readme.md"),
            ][..]
        );

        // "src": two leaf files, case-insensitive ("lib.rs" < "main.rs").
        assert_eq!(
            index.children_of("src"),
            &[file("src/lib.rs"), file("src/main.rs")][..]
        );

        // "docs": a single leaf file.
        assert_eq!(index.children_of("docs"), &[file("docs/intro.md")][..]);

        // Deep chain: "a" -> dir "a/b"; "a/b" -> file "a/b/c.md".
        assert_eq!(index.children_of("a"), &[dir("a/b")][..]);
        assert_eq!(index.children_of("a/b"), &[file("a/b/c.md")][..]);
    }

    #[test]
    fn tree_index_dedupes_dirs() {
        let entries = [fe("a/x.md"), fe("a/y.md"), fe("a/z.md")];

        let index = TreeIndex::build(&entries);

        // The dir "a" appears exactly once at root despite three files under it.
        assert_eq!(index.children_of(""), &[dir("a")][..]);

        // Under "a", all three files, sorted (already case-insensitive ascending).
        assert_eq!(
            index.children_of("a"),
            &[file("a/x.md"), file("a/y.md"), file("a/z.md")][..]
        );
    }

    #[test]
    fn tree_index_dirs_first_case_insensitive_tiebreak() {
        // Mirrors `dirs_sort_before_files_case_insensitive` against the index.
        let entries = [
            fe("Zeta.md"),
            fe("alpha/x.md"),
            fe("Beta.md"),
            fe("gamma/y.md"),
        ];

        let index = TreeIndex::build(&entries);

        // Dirs FIRST, case-insensitive ("alpha" < "gamma"), then files
        // case-insensitive ("Beta" < "Zeta") — case must NOT reorder these.
        assert_eq!(
            index.children_of(""),
            &[dir("alpha"), dir("gamma"), file("Beta.md"), file("Zeta.md"),][..]
        );
    }

    #[test]
    fn tree_index_deep_surfaces_intermediate_dir() {
        // Mirrors `children_of_deep_surfaces_intermediate_dir`.
        let entries = [fe("a/b/c.md")];

        let index = TreeIndex::build(&entries);

        assert_eq!(index.children_of(""), &[dir("a")][..]);
        assert_eq!(index.children_of("a"), &[dir("a/b")][..]);
        assert_eq!(index.children_of("a/b"), &[file("a/b/c.md")][..]);
    }

    #[test]
    fn tree_index_root_and_unknown_dir_empty() {
        let entries: [FileEntry; 0] = [];

        let index = TreeIndex::build(&entries);

        // Empty entries: root and any unknown dir both yield empty slices.
        assert_eq!(index.children_of(""), &[][..]);
        assert_eq!(index.children_of("a"), &[][..]);
    }

    #[test]
    fn tree_index_large_shape() {
        // DIR_COUNT * FILE_COUNT entries, indexed once; asserts correctness only, never timing.
        const DIR_COUNT: usize = 50;
        const FILE_COUNT: usize = 50;
        const SAMPLE_DIR: usize = 7;

        let mut entries: Vec<FileEntry> = Vec::with_capacity(DIR_COUNT * FILE_COUNT);
        for i in 0..DIR_COUNT {
            for j in 0..FILE_COUNT {
                entries.push(fe(&format!("dir{i}/file{j}.rs")));
            }
        }

        let index = TreeIndex::build(&entries);

        // Root has exactly DIR_COUNT dir nodes (one per `dir{i}`), all dirs.
        let root = index.children_of("");
        assert_eq!(
            root.len(),
            DIR_COUNT,
            "root should surface exactly {DIR_COUNT} deduped dirs"
        );
        assert!(
            root.iter().all(|n| matches!(n, TreeNode::Dir { .. })),
            "every root child is an intermediate dir"
        );

        // Each `dir{i}` has exactly FILE_COUNT leaf files.
        for i in 0..DIR_COUNT {
            let children = index.children_of(&format!("dir{i}"));
            assert_eq!(
                children.len(),
                FILE_COUNT,
                "dir{i} should have exactly {FILE_COUNT} files"
            );
        }

        // A sampled dir's children are all files, sorted case-insensitively by name with a
        // rel_path tie-break, matching `node_cmp`.
        let mut expected: Vec<TreeNode> = (0..FILE_COUNT)
            .map(|j| file(&format!("dir{SAMPLE_DIR}/file{j}.rs")))
            .collect();
        expected.sort_by(|a, b| {
            let (a_name, a_rel) = match a {
                TreeNode::Dir { name, rel_path } | TreeNode::File { name, rel_path, .. } => {
                    (name, rel_path)
                }
            };
            let (b_name, b_rel) = match b {
                TreeNode::Dir { name, rel_path } | TreeNode::File { name, rel_path, .. } => {
                    (name, rel_path)
                }
            };
            a_name
                .to_ascii_lowercase()
                .cmp(&b_name.to_ascii_lowercase())
                .then_with(|| a_rel.cmp(b_rel))
        });
        assert_eq!(
            index.children_of(&format!("dir{SAMPLE_DIR}")),
            &expected[..],
            "sampled dir's children must be dirs-first (none here) then \
             case-insensitively sorted"
        );
    }

    #[test]
    fn add_extends_across_batches_in_projection_order() {
        let mut index = TreeIndex::default();
        index.add(&[fe("src/b.rs"), fe("z.md")]);
        index.add(&[fe("src/a.rs"), fe("docs/x.md"), fe("a.md")]);

        assert_eq!(
            index.children_of(""),
            &[dir("docs"), dir("src"), file("a.md"), file("z.md")][..],
            "a later batch's children must be merged into projection order"
        );
        assert_eq!(
            index.children_of("src"),
            &[file("src/a.rs"), file("src/b.rs")][..],
            "a directory extended by two batches must hold both, sorted"
        );
    }

    #[test]
    fn removing_a_nested_dirs_last_file_removes_each_dir_it_empties_and_no_other() {
        let mut entries = vec![
            fe("a/b/c/only.md"),
            fe("a/keep.md"),
            fe("x.md"),
            fe("y/z.md"),
        ];
        let mut index = TreeIndex::build(&entries);

        entries.retain(|entry| entry.display != "a/b/c/only.md");
        index.remove(&entries, &[fe("a/b/c/only.md")]);
        assert_eq!(
            index.children_of(""),
            &[dir("a"), dir("y"), file("x.md")][..],
            "removing a/b/c/only.md must keep a, which still holds a file, and y"
        );
        assert_eq!(
            index.children_of("a"),
            &[file("a/keep.md")][..],
            "a/b held only a/b/c/only.md, so it must leave a"
        );
        assert_eq!(index.children_of("a/b"), &[][..], "a/b must be empty");
        assert_eq!(index.children_of("a/b/c"), &[][..], "a/b/c must be empty");
        assert_eq!(
            index,
            TreeIndex::build(&entries),
            "after removing a/b/c/only.md"
        );

        entries.retain(|entry| entry.display != "a/keep.md");
        index.remove(&entries, &[fe("a/keep.md")]);
        assert_eq!(
            index.children_of(""),
            &[dir("y"), file("x.md")][..],
            "a held only a/keep.md, so it must leave the root"
        );
        assert_eq!(index.children_of("a"), &[][..], "a must be empty");
        assert_eq!(
            index,
            TreeIndex::build(&entries),
            "after removing a/keep.md"
        );
    }

    // The components a generated display joins, and the odds of each choice
    // `random_changes_keep_the_index_of_the_list` makes.
    const COMPONENTS: [&str; 6] = ["a", "A", "b", "B", "c.md", "x"];
    const SEEDS: u64 = 200;
    const STEPS: usize = 30;
    const MAX_COMPONENTS: usize = 3;
    const ABSOLUTE_ONE_IN: usize = 8;
    const OTHER_ROOT_ONE_IN: usize = 6;
    const REMOVED_ONE_IN: usize = 4;
    const MAX_ADDED: usize = 5;

    /// splitmix64, so each seed replays the same changes.
    struct SplitMix64(u64);

    impl SplitMix64 {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        /// A number in `0..n`.
        fn below(&mut self, n: usize) -> usize {
            usize::try_from(self.next() % n as u64).expect("below n")
        }
    }

    /// A `FileEntry` whose `path` is `{root}/{display}`.
    fn fe_in(root: &str, display: &str) -> FileEntry {
        FileEntry {
            path: PathBuf::from(format!("{root}/{display}")),
            display: display.into(),
        }
    }

    /// An entry of 1 to `MAX_COMPONENTS` components, now and then absolute or under another root.
    fn generated(rng: &mut SplitMix64) -> FileEntry {
        let count = 1 + rng.below(MAX_COMPONENTS);
        let components: Vec<&str> = (0..count)
            .map(|_| COMPONENTS[rng.below(COMPONENTS.len())])
            .collect();
        let mut display = components.join("/");
        if rng.below(ABSOLUTE_ONE_IN) == 0 {
            display = format!("/abs/{display}");
        }
        let root = if rng.below(OTHER_ROOT_ONE_IN) == 0 {
            "/other"
        } else {
            "/root"
        };
        fe_in(root, &display)
    }

    /// The index as a map from each directory's rel-path to its children.
    fn flattened(index: &TreeIndex) -> BTreeMap<String, Vec<TreeNode>> {
        let mut flat = BTreeMap::new();
        let mut nodes: Vec<(String, &Node)> = index
            .root
            .next
            .iter()
            .map(|(component, node)| (component.to_string(), &**node))
            .collect();
        while let Some((dir, node)) = nodes.pop() {
            if !node.children.is_empty() {
                flat.insert(dir.clone(), node.children.to_vec());
            }
            nodes.extend(
                node.next
                    .iter()
                    .map(|(component, below)| (format!("{dir}/{component}"), &**below)),
            );
        }
        flat
    }

    /// The projection of `entries`, in `entry_order`, made apart from `TreeIndex`: the first entry
    /// to reach a directory's child gives its node, and each directory is sorted by `node_cmp`.
    fn reference(entries: &[FileEntry]) -> BTreeMap<String, Vec<TreeNode>> {
        let mut flat: BTreeMap<String, Vec<TreeNode>> = BTreeMap::new();
        let mut seen: HashSet<(String, String)> = HashSet::new();
        for entry in entries {
            let components: Vec<&str> = entry.display.split('/').collect();
            let last = components.len() - 1;
            for (i, component) in components.iter().enumerate() {
                if component.is_empty() {
                    continue;
                }
                let parent = components[..i].join("/");
                let rel_path = components[..=i].join("/");
                if !seen.insert((parent.clone(), rel_path.clone())) {
                    continue;
                }
                let name = (*component).to_string();
                let node = if i == last {
                    TreeNode::File {
                        name,
                        rel_path,
                        abs_path: entry.path.clone(),
                    }
                } else {
                    TreeNode::Dir { name, rel_path }
                };
                flat.entry(parent).or_default().push(node);
            }
        }
        for children in flat.values_mut() {
            children.sort_by(node_cmp);
        }
        flat
    }

    #[test]
    fn random_changes_keep_the_index_of_the_list() {
        for seed in 0..SEEDS {
            let mut rng = SplitMix64(seed);
            let mut entries: Vec<FileEntry> = Vec::new();
            let mut index = TreeIndex::default();
            for step in 0..STEPS {
                let mut removed = Vec::new();
                entries.retain(|entry| {
                    let keep = rng.below(REMOVED_ONE_IN) != 0;
                    if !keep {
                        removed.push(entry.clone());
                    }
                    keep
                });
                let mut added: Vec<FileEntry> = Vec::new();
                for _ in 0..rng.below(MAX_ADDED + 1) {
                    let entry = generated(&mut rng);
                    if ![&entries, &removed, &added]
                        .iter()
                        .any(|list| list.contains(&entry))
                    {
                        added.push(entry);
                    }
                }
                entries.extend(added.iter().cloned());
                entries.sort_by(crate::files::entry_order);
                added.sort_by(crate::files::entry_order);

                let adds_first = rng.below(2) == 0;
                if adds_first {
                    index.add(&added);
                    index.remove(&entries, &removed);
                } else {
                    index.remove(&entries, &removed);
                    index.add(&added);
                }
                assert_eq!(
                    index,
                    TreeIndex::build(&entries),
                    "seed {seed}, step {step}, adds first: {adds_first}: the index after the \
                     change must equal the index built from the list after it"
                );
                assert_eq!(
                    flattened(&index),
                    reference(&entries),
                    "seed {seed}, step {step}, adds first: {adds_first}: the index must project \
                     as the first entry in entry_order to reach each path"
                );
            }
        }
    }
}
