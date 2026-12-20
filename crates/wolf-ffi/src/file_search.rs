//! The methods of the file-picker search, [`FfiFileSearch`], its [`FfiFileEntry`] results and
//! the file tree's [`FfiTreeNode`]s.

use crate::{guarded, FfiFileEntry, FfiFileSearch, FfiTreeNode};
use wolf_core::rank_matches_top_n;

impl FfiFileSearch {
    /// The empty-backed search of a gone core, whose [`ranked`](Self::ranked) yields no entries.
    pub(crate) fn empty() -> Self {
        Self { search: None }
    }

    /// The top `max` ranked entries for `query` against the latest streamed
    /// search snapshot.
    ///
    /// An empty (or all-whitespace) `query` lists all known entries MRU-first; a
    /// non-empty `query` is tokenized on whitespace into terms and keeps only
    /// entries where EVERY term is a case-insensitive subsequence (order-
    /// independent), best-first (see [`rank_matches_top_n`]). The snapshot read
    /// guard is held only for the duration of the rank + clone and dropped before
    /// returning.
    #[must_use]
    pub fn ranked(&self, query: String, max: usize) -> Vec<FfiFileEntry> {
        guarded(None, Vec::new(), || {
            let Some(search) = &self.search else {
                return Vec::new();
            };
            let view = search.read();
            let entries: Vec<FfiFileEntry> =
                rank_matches_top_n(&query, &view.entries, &view.ranks, max)
                    .into_iter()
                    .map(|m| {
                        let entry = &view.entries[m.index];
                        FfiFileEntry {
                            path: entry.path.clone(),
                            display: entry.display.clone(),
                        }
                    })
                    .collect();
            entries
        })
    }

    /// The IMMEDIATE children of `dir` (`""` = the cwd root) projected from the
    /// latest streamed search snapshot.
    ///
    /// Served from the [`wolf_core::tree::TreeIndex`] the walk publishes with each
    /// snapshot version ([`wolf_core::files::FileSearchState::tree`]), so AppKit's
    /// per-child callback storm builds nothing: a per-directory lookup is an
    /// O(children) borrowed-slice probe. Projection
    /// semantics are unchanged: directories-first then files, each case-insensitive
    /// by name; the children are those of the list `specs/project-files.md`
    /// defines, which core's traversal streams. Yields an empty `Vec` when the session
    /// is absent.
    #[must_use]
    pub fn children_of(&self, dir: String) -> Vec<FfiTreeNode> {
        guarded(None, Vec::new(), || {
            let Some(search) = &self.search else {
                return Vec::new();
            };
            let view = search.read();
            view.tree
                .children_of(&dir)
                .iter()
                .cloned()
                .map(FfiTreeNode::from_node)
                .collect()
        })
    }

    /// The current file-search snapshot version, or 0 when no session is backing
    /// this handle. Live snapshots start at `version = 1`, so 0 uniquely marks an
    /// absent session; the front-end's refresh gate reloads only when this
    /// advances.
    #[must_use]
    pub fn version(&self) -> u64 {
        guarded(None, 0, || {
            self.search.as_ref().map_or(0, |s| s.read().version)
        })
    }

    /// Maps an absolute path to its tree-display rel-path via an EXACT entry-path
    /// match (see [`wolf_core::tree::rel_path_for`]), or the empty string when no
    /// streamed entry matches (or the session is absent).
    #[must_use]
    pub fn rel_path_for(&self, abs: String) -> String {
        guarded(None, String::new(), || {
            let Some(search) = &self.search else {
                return String::new();
            };
            let view = search.read();
            wolf_core::tree::rel_path_for(&view.entries, std::path::Path::new(&abs))
                .unwrap_or_default()
        })
    }
}

impl FfiTreeNode {
    /// The immediate component name (the last segment of `rel_path`).
    #[must_use]
    pub fn name(&self) -> String {
        guarded(None, String::new(), || self.name.clone())
    }

    /// The full relative, `/`-separated path from the cwd root to this node.
    #[must_use]
    pub fn rel_path(&self) -> String {
        guarded(None, String::new(), || self.rel_path.clone())
    }

    /// The absolute filesystem path for a File node; the empty string for a Dir
    /// node.
    #[must_use]
    pub fn abs_path(&self) -> String {
        guarded(None, String::new(), || {
            self.abs_path
                .as_ref()
                .map_or_else(String::new, |p| p.to_string_lossy().into_owned())
        })
    }

    /// Whether this node is a directory (vs. a leaf file).
    #[must_use]
    pub fn is_dir(&self) -> bool {
        guarded(None, false, || self.is_dir)
    }

    /// Flattens a [`wolf_core::tree::TreeNode`] into the bridge-friendly tagged
    /// struct.
    fn from_node(node: wolf_core::tree::TreeNode) -> Self {
        match node {
            wolf_core::tree::TreeNode::Dir { name, rel_path } => Self {
                name,
                rel_path,
                abs_path: None,
                is_dir: true,
            },
            wolf_core::tree::TreeNode::File {
                name,
                rel_path,
                abs_path,
            } => Self {
                name,
                rel_path,
                abs_path: Some(abs_path),
                is_dir: false,
            },
        }
    }
}

impl FfiFileEntry {
    /// The display string (the path relative to the search root) shown + ranked.
    #[must_use]
    pub fn display(&self) -> String {
        guarded(None, String::new(), || self.display.clone())
    }

    /// The absolute filesystem path, handed back to
    /// [`WolfCoreHandle::open`](crate::WolfCoreHandle::open).
    #[must_use]
    pub fn path(&self) -> String {
        guarded(None, String::new(), || {
            self.path.to_string_lossy().into_owned()
        })
    }
}
