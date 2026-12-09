//! The pure, GTK-free save CODEC from core's published pane tree to the persisted one.
//!
//! It bridges [`wolf_core::LayoutNode`] (whose leaves are pane IDS) and
//! [`wolf_core::app_state::Node`] (whose leaves are panes with paths, the saved window
//! state's shape). No GTK, no serde, no IO — so every rule here is unit-testable
//! headlessly, exactly like [`crate::layout`] and [`crate::geometry`].
//!
//! Its pure seams are `resolve_leaves`, `encode_with_views`, `saved_views`, `pane_ref`,
//! `leaf_index`, `encode`, `leaf_count`, `WinContent`, `PaneView` and `LayoutGather`.
//!
//! ## The single-pane persistence rule (read this before touching anything)
//!
//! A tab's open buffer paths have NO persistence channel of their own: they ride
//! only inside its root's panes. A save side that suppressed the root by ARITY
//! (`leaf_count(..) > 1`) would persist the single most common shape (one window,
//! one tab, one pane, one file) as its directory and nothing else, and the file
//! would not be reopened on relaunch.
//!
//! So the save side writes every folder tab's root, a lone empty edit pane
//! included, and only an empty tab writes none
//! ([`crate::state_seam::tab_entry`]). The restore side is core's
//! (`specs/pane-model.md`), which skips the rebuild of a lone empty edit pane, a
//! CONTENT rule, and rebuilds any other root with no arity guard at all. **Never gate
//! persistence on [`leaf_count`]** — it exists solely to guard the seeding of a
//! restore's views.
//!
//! ## The all-or-nothing resolution rule
//!
//! [`resolve_leaves`] sits one step ahead of [`encode`] and answers the other
//! half of the same question: an empty PATH is a resolved answer (a genuinely
//! unnamed buffer), while an absent WINDOW is not, so a single unresolvable leaf
//! refuses the whole tab's gather rather than being written as `""`. That refusal
//! is what makes the silent-loss shape — a well-formed multi-leaf tree whose paths
//! are all empty, which core's restore rebuilds as it is — unreachable.
//!
//! ## Orientation, in one place
//!
//! [`SplitOrientation::Vertical`] → [`PaneOrientation::Vertical`] (side by side,
//! divides WIDTH) and `Horizontal` → `Horizontal` (stacked, divides HEIGHT), in
//! `to_core_orientation` alone, so an inversion is one edit to make and one test to
//! catch.

use std::collections::HashMap;

use wolf_core::app_state::{Cursor, Drawer, Layout, Node, Pane, PaneOrientation, PaneRef};
use wolf_core::{LayoutNode, SplitOrientation};

use crate::layout::PaneId;

/// What one live pane contributes to a persisted pane: the path it holds and
/// whether it is a Markdown PREVIEW or a terminal rather than an editable file.
///
/// They travel together because [`encode`] picks the pane's kind from the flags,
/// and a caller that carried only the path would have to re-derive them at the
/// encode site — where the pane it belongs to is no longer in hand.
///
/// [`Default`] is the "no such pane" value, which is what makes a leaf id missing
/// from [`encode`]'s map an empty edit pane without a second lookup.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeafContent {
    /// The pane's RAW absolute buffer path (`""` for an unbound or unnamed pane).
    pub path: String,
    /// Whether the pane shows a Markdown preview.
    pub preview: bool,
    /// Whether the pane is a terminal pane, whose `path` is its shell's cwd.
    pub terminal: bool,
}

/// What ONE leaf's Neovim window resolves to in the live snapshot.
///
/// The input half of [`resolve_leaves`]: every variant is read from a map keyed by
/// the pane's own `PaneWidgets::win`, in the snapshot of the tab's own Neovim, so a
/// background tab answers exactly what a foreground one would.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WinContent {
    /// The window is a Markdown PREVIEW of the carried source path
    /// (`Snapshot::previews[win]`).
    Preview(String),
    /// The window holds an ordinary buffer at the carried path
    /// (`Snapshot::win_buffers[win]`), `""` for a genuinely unnamed one.
    Buffer(String),
    /// The window is a terminal pane (`Snapshot::win_buffers[win].terminal`) whose shell
    /// is in the carried directory, `""` when core cannot read it.
    Terminal(String),
    /// The window is in NEITHER map, or the leaf has no live pane at all.
    Unknown,
}

/// The last captured view of one tree leaf, which [`encode_with_views`] writes into its
/// saved pane.
///
/// Captured only at `specs/application-state.md` §4's moments, never continuously, so a
/// saved pane carries the view of its last capture rather than of the save.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaneView {
    /// An edit pane's cursor and 1-based first visible line.
    Edit {
        /// The cursor, as `nvim_win_get_cursor` reports it.
        cursor: Cursor,
        /// The 1-based first visible line.
        top_line: u32,
    },
    /// A preview pane's scroll, the fraction of the page's scrollable height above the
    /// viewport.
    Preview {
        /// From `0` to `1`.
        scroll: f64,
    },
}

/// One tab's live layout, as a gather reads it: everything a saved tab holds but its
/// directory and sidebar.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveLayout {
    /// The tab's root, as [`encode_with_views`] wrote it.
    pub root: Node,
    /// The zoomed pane, as [`pane_ref`] names it.
    pub zoomed: Option<PaneRef>,
    /// The focused pane, as [`pane_ref`] names it.
    pub focused: Option<PaneRef>,
    /// Whether the drawer is open, and the tab's share.
    pub drawer: Drawer,
}

/// One tab's gather answer, as [`crate::pane_view::PaneHandle::layout_snapshot`]
/// reports it.
///
/// [`LayoutGather::Refuse`] says the tab could not be read at all and its caller
/// must contribute the CACHE.
#[derive(Clone, Debug, PartialEq)]
pub enum LayoutGather {
    /// The tab was read.
    Ready(LiveLayout),
    /// At least one leaf was unresolvable, so the whole tab's gather is refused and
    /// the caller contributes its last good tab instead.
    Refuse,
}

/// Resolves every leaf's [`WinContent`] into the [`LeafContent`] [`encode`] reads,
/// or `None` if ANY leaf is unresolvable.
///
/// Pure, and the whole of the all-or-nothing rule:
///
/// - [`WinContent::Preview`]`(p)` → `{path: p, preview: true}`;
/// - [`WinContent::Buffer`]`(p)` → `{path: p, preview: false}`;
/// - [`WinContent::Terminal`]`(cwd)` → `{path: cwd, terminal: true}`;
/// - **any** [`WinContent::Unknown`] collapses the WHOLE answer to `None`.
///
/// **An empty path is a RESOLVED answer and an absent window is not.** A `""` from
/// the buffer arm is a real unnamed buffer — `:enew`, the empty-state pane — and
/// refusing on it would stop persisting every tab holding a scratch buffer.
/// Mapping the absent window onto that same `""` is the opposite error and a far
/// worse one: it is the exact shape that writes a well-formed saved tab over the
/// user's files, because core's restore skips only a LONE empty pane, so a
/// multi-leaf tree of empty panes is persisted verbatim and read back on the next
/// launch as a genuine topology of blank panes. No arity guard anywhere can catch
/// that; the refusal here, at the only point where "empty" and "absent" are still
/// distinguishable, is what makes it unreachable.
///
/// An empty `leaves` slice resolves to an empty map: nothing is unresolvable, so
/// there is nothing to refuse. [`encode`] then answers its missing-id fallback for
/// every leaf.
#[must_use]
pub fn resolve_leaves(leaves: &[(PaneId, WinContent)]) -> Option<HashMap<PaneId, LeafContent>> {
    leaves
        .iter()
        .map(|(id, content)| {
            let content = match content {
                WinContent::Preview(path) => LeafContent {
                    path: path.clone(),
                    preview: true,
                    terminal: false,
                },
                WinContent::Buffer(path) => LeafContent {
                    path: path.clone(),
                    preview: false,
                    terminal: false,
                },
                WinContent::Terminal(cwd) => LeafContent {
                    path: cwd.clone(),
                    preview: false,
                    terminal: true,
                },
                WinContent::Unknown => return None,
            };
            Some((*id, content))
        })
        .collect()
}

/// [`encode_with_views`] with no views: the cursor, top line and scroll are left unset.
#[must_use]
pub fn encode(layout: &LayoutNode, contents: &HashMap<PaneId, LeafContent>) -> Node {
    encode_with_views(layout, contents, &HashMap::new())
}

/// Maps a published [`LayoutNode`] (leaf IDs) into a persistable [`Node`] (panes
/// with paths), looking each leaf id up in `contents` and `views`.
///
/// A leaf maps to [`Pane::Terminal`] when its content is a terminal, else to
/// [`Pane::Preview`] when it is a preview, else to [`Pane::Edit`]. An edit leaf takes
/// a [`PaneView::Edit`]'s cursor and top line, and a preview leaf a
/// [`PaneView::Preview`]'s scroll. A view of the other kind applies nothing: the
/// pane's kind changed since its capture.
///
/// A leaf id MISSING from `contents` becomes an empty edit pane (an unbound or
/// unnamed pane persists as one) rather than being dropped, because dropping it
/// would change the topology and desynchronise the DFS zip the restore path
/// depends on. That fallback is DEFENSIVE: the gather path builds `contents` from
/// [`resolve_leaves`], which answers one entry per leaf or refuses outright, so a
/// missing id cannot reach here from it.
///
/// Weights and orientation are copied VERBATIM.
#[must_use]
pub fn encode_with_views(
    layout: &LayoutNode,
    contents: &HashMap<PaneId, LeafContent>,
    views: &HashMap<PaneId, PaneView>,
) -> Node {
    match layout {
        LayoutNode::Leaf(id) => {
            // `LeafContent::default()` IS the "no such pane" value, which is why a
            // missing id needs no second branch.
            let content = contents.get(id).cloned().unwrap_or_default();
            let view = views.get(id).copied();
            let pane = if content.terminal {
                Pane::Terminal { path: content.path }
            } else if content.preview {
                let scroll = match view {
                    Some(PaneView::Preview { scroll }) => Some(scroll),
                    _ => None,
                };
                Pane::Preview {
                    path: content.path,
                    scroll,
                }
            } else {
                let (cursor, top_line) = match view {
                    Some(PaneView::Edit { cursor, top_line }) => (Some(cursor), Some(top_line)),
                    _ => (None, None),
                };
                Pane::Edit {
                    path: content.path,
                    cursor,
                    top_line,
                }
            };
            Node::Pane(pane)
        }
        LayoutNode::Split {
            orientation,
            children,
            weights,
        } => Node::Layout(Layout {
            orientation: to_core_orientation(*orientation),
            children: children
                .iter()
                .map(|c| encode_with_views(c, contents, views))
                .collect(),
            // VERBATIM. Equalizing here would silently re-centre every dragged
            // divider on the next launch while the restore side looked correct.
            weights: weights.clone(),
        }),
    }
}

/// The depth-first index of the leaf `id` under `layout`: the index a saved tab's
/// `zoomed` names. `None` when `id` is no leaf of `layout`, as the drawer's is not.
#[must_use]
pub fn leaf_index(layout: &LayoutNode, id: PaneId) -> Option<usize> {
    fn walk(layout: &LayoutNode, id: PaneId, index: &mut usize) -> Option<usize> {
        match layout {
            LayoutNode::Leaf(leaf) => {
                let here = *index;
                *index += 1;
                (*leaf == id).then_some(here)
            }
            LayoutNode::Split { children, .. } => children.iter().find_map(|c| walk(c, id, index)),
        }
    }
    walk(layout, id, &mut 0)
}

/// The views a restored tab's leaves start with: `node`'s depth-first panes zipped with
/// `leaf_ids`, the restored layout's leaves depth-first.
///
/// An edit pane with both a cursor and a top line seeds [`PaneView::Edit`], a preview
/// with a scroll seeds [`PaneView::Preview`], and anything else seeds nothing. Seeding
/// is what keeps a restored pane's saved view when no capture runs before the next save.
#[must_use]
pub fn saved_views(node: &Node, leaf_ids: &[PaneId]) -> HashMap<PaneId, PaneView> {
    node.panes()
        .into_iter()
        .zip(leaf_ids)
        .filter_map(|(pane, &id)| {
            let view = match pane {
                Pane::Edit {
                    cursor: Some(cursor),
                    top_line: Some(top_line),
                    ..
                } => PaneView::Edit {
                    cursor: *cursor,
                    top_line: *top_line,
                },
                Pane::Preview {
                    scroll: Some(scroll),
                    ..
                } => PaneView::Preview { scroll: *scroll },
                _ => return None,
            };
            Some((id, view))
        })
        .collect()
}

/// The saved reference to `pane`: [`PaneRef::Drawer`] when it is the bound `drawer`,
/// its [`leaf_index`] when it is a leaf of `layout`, and `None` otherwise.
#[must_use]
pub fn pane_ref(
    layout: &LayoutNode,
    drawer: Option<PaneId>,
    pane: Option<PaneId>,
) -> Option<PaneRef> {
    let pane = pane?;
    if drawer == Some(pane) {
        return Some(PaneRef::Drawer);
    }
    leaf_index(layout, pane).map(PaneRef::Pane)
}

/// The number of panes under `node` (`1` for a pane).
///
/// Used ONLY to guard the seeding of a restore's views: a restored tab whose leaves do not
/// number its saved root's gets none, since a leaf Neovim could not make would shift the
/// views onto the wrong panes. Never a persistence gate.
#[must_use]
pub fn leaf_count(node: &Node) -> usize {
    match node {
        Node::Pane(_) => 1,
        Node::Layout(layout) => layout.children.iter().map(leaf_count).sum(),
    }
}

/// [`SplitOrientation`] → [`PaneOrientation`] (the persisted twin).
fn to_core_orientation(orientation: SplitOrientation) -> PaneOrientation {
    match orientation {
        SplitOrientation::Horizontal => PaneOrientation::Horizontal,
        SplitOrientation::Vertical => PaneOrientation::Vertical,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- Pane ids ---------------------------------------------------------------
    /// First leaf id, DFS order.
    const P0: PaneId = 10;
    /// Second leaf id, DFS order.
    const P1: PaneId = 11;
    /// Third leaf id, DFS order.
    const P2: PaneId = 12;

    // --- Buffer paths -----------------------------------------------------------
    /// The DFS-first leaf's buffer path.
    const PATH_A: &str = "/proj/a.md";
    /// The DFS-second leaf's buffer path.
    const PATH_B: &str = "/proj/b.md";
    /// The DFS-third leaf's buffer path.
    const PATH_C: &str = "/proj/c.md";

    // --- Weights: non-equal literals, since `split`/`remove` equalize and an equal round trip cannot
    // tell preserved from recomputed; dragged vectors are the `*_dragged_weight_vector` tests' job.
    /// The DFS-first child's share in the non-equal round-trip tree.
    const WEIGHT_SMALL: f64 = 0.25;
    /// The DFS-second child's share in the non-equal round-trip tree.
    const WEIGHT_LARGE: f64 = 0.75;
    /// An equal share, for the nested split whose weights are not the subject.
    const WEIGHT_HALF: f64 = 0.5;

    /// An edit pane bound to `path`.
    fn leaf(path: &str) -> Node {
        Node::Pane(Pane::Edit {
            path: path.to_string(),
            cursor: None,
            top_line: None,
        })
    }

    /// A PREVIEW pane bound to `path`.
    fn preview_leaf(path: &str) -> Node {
        Node::Pane(Pane::Preview {
            path: path.to_string(),
            scroll: None,
        })
    }

    /// One live pane holding an ordinary editable buffer at `path`.
    fn editor_pane(path: &str) -> LeafContent {
        LeafContent {
            path: path.to_string(),
            preview: false,
            terminal: false,
        }
    }

    /// One live pane showing a Markdown PREVIEW of `path`.
    fn preview_pane(path: &str) -> LeafContent {
        LeafContent {
            path: path.to_string(),
            preview: true,
            terminal: false,
        }
    }

    /// A [`Node::Layout`] along `orientation`.
    fn split(orientation: PaneOrientation, weights: &[f64], children: Vec<Node>) -> Node {
        Node::Layout(Layout {
            orientation,
            weights: weights.to_vec(),
            children,
        })
    }

    /// The exact tree the S1 relaunch smoke builds, as core publishes it:
    /// `Vertical[ Horizontal[P0, P1], P2 ]` — a left COLUMN of two beside a full-height
    /// right pane.
    fn asymmetric_layout() -> LayoutNode {
        LayoutNode::Split {
            orientation: SplitOrientation::Vertical,
            children: vec![
                LayoutNode::Split {
                    orientation: SplitOrientation::Horizontal,
                    children: vec![LayoutNode::Leaf(P0), LayoutNode::Leaf(P1)],
                    weights: vec![WEIGHT_HALF, WEIGHT_HALF],
                },
                LayoutNode::Leaf(P2),
            ],
            weights: vec![WEIGHT_SMALL, WEIGHT_LARGE],
        }
    }

    /// The weights of a split node, or a panic naming what was found instead.
    fn weights_of(node: &LayoutNode) -> Vec<f64> {
        match node {
            LayoutNode::Split { weights, .. } => weights.clone(),
            LayoutNode::Leaf(id) => panic!("expected a split, found leaf {id}"),
        }
    }

    // === encode ===

    /// `encode` carries each leaf id's [`LeafContent`] — path AND preview flag —
    /// onto the persisted node, and an id it has no entry for becomes the empty,
    /// non-preview leaf.
    ///
    /// The three leaves are deliberately three DIFFERENT shapes, so one comparison
    /// discriminates all of them: an editor pane, a pane with no entry at all, and a
    /// PREVIEW pane. A seam that wrote `preview: false` unconditionally reddens on
    /// the third alone, and one that wrote `preview: true` unconditionally reddens
    /// on the first two — neither could be mistaken for a topology or weight
    /// failure, since those are pinned by the same value.
    ///
    /// A preview pane persisted as an ordinary editor leaf would make the next launch
    /// reopen the source file in what was the preview pane — and, worse,
    /// core's `is_empty_leaf` would match an unnamed preview pane, which restore would then
    /// not rebuild.
    #[test]
    fn encode_maps_ids_to_paths() {
        let mut contents = HashMap::new();
        contents.insert(P0, editor_pane(PATH_A));
        // P1 is deliberately absent: an unnamed pane encodes as an empty leaf, not dropped,
        // since dropping it changes the topology and desynchronises the DFS zip.
        contents.insert(P2, preview_pane(PATH_C));

        let got = encode(&asymmetric_layout(), &contents);

        // One whole-value comparison: editor, unmapped and preview ids, both orientations and both
        // weight vectors verbatim.
        assert_eq!(
            got,
            split(
                PaneOrientation::Vertical,
                &[WEIGHT_SMALL, WEIGHT_LARGE],
                vec![
                    split(
                        PaneOrientation::Horizontal,
                        &[WEIGHT_HALF, WEIGHT_HALF],
                        vec![leaf(PATH_A), leaf("")],
                    ),
                    preview_leaf(PATH_C),
                ],
            ),
            "encode must map each leaf id through `contents` — carrying the pane's PREVIEW flag as \
             well as its path, and turning an ABSENT id into `Leaf {{ path: \"\", preview: false }}` \
             rather than dropping it — and copy both orientations and both weight vectors verbatim"
        );

        // The two rules the whole-value comparison above could be read past, stated
        // where a failure names them.
        let Node::Layout(Layout { children, .. }) = &got else {
            panic!("encode turned the asymmetric layout into {got:?}, which is not a split at all");
        };
        assert_eq!(
            children[1],
            preview_leaf(PATH_C),
            "the leaf for the PREVIEW pane must carry `preview: true`. The flag is the only thing \
             that tells a restored preview pane from a restored editor pane, and core's \
             `is_empty_leaf` reads it too: a preview leaf that lost its flag and its path becomes \
             the one shape restore does not rebuild."
        );
        assert_eq!(
            encode(&LayoutNode::Leaf(P1), &contents),
            leaf(""),
            "a leaf id with NO entry in `contents` must encode as `Leaf {{ path: \"\", \
             preview: false }}`. `LeafContent::default()` is that value, which is why the lookup \
             needs no second branch — but a missing id that came back as a PREVIEW leaf would \
             survive core's `is_empty_leaf` and persist an empty pane the restore path then \
             rebuilds."
        );
    }

    // === resolve_leaves: the all-or-nothing rule the whole gather rests on ===

    /// One [`resolve_leaves`] table row.
    ///
    /// `want` is an association LIST so a row can be written without building a
    /// `HashMap` at the site; the comparison itself is against a MAP built from it,
    /// which is what puts the KEYS inside the expectation — a seam that resolved the
    /// right contents under the wrong pane ids would paint each pane with another
    /// pane's file after a restore.
    struct ResolveCase {
        desc: &'static str,
        leaves: Vec<(PaneId, WinContent)>,
        want: Option<Vec<(PaneId, LeafContent)>>,
    }

    /// The variant NAME of one leaf's answer, matched TOTALLY with no `_` arm.
    ///
    /// A new [`WinContent`] variant is an `E0004` here rather than an input the table
    /// below silently stops covering — the `may_snapshot_table` convention, applied
    /// to an enum this module owns.
    fn win_content_kind(content: &WinContent) -> &'static str {
        match content {
            WinContent::Preview(_) => "Preview",
            WinContent::Buffer(_) => "Buffer",
            WinContent::Terminal(_) => "Terminal",
            WinContent::Unknown => "Unknown",
        }
    }

    /// Every shape [`resolve_leaves`] is total over, as LITERALS.
    ///
    /// Deliberately not derived from the enum (Rust offers no such derivation) and
    /// deliberately not derived from the table, which would make the coverage sweep a
    /// tautology: a table that lost its `Unknown` rows would shrink both sides
    /// together. [`win_content_kind`]'s total match is what ties these strings back to
    /// the enum.
    const ALL_WIN_CONTENT_KINDS: [&str; 4] = ["Preview", "Buffer", "Terminal", "Unknown"];

    /// A leaf whose Neovim window resolves to an ordinary editable buffer at `path`.
    fn buffer_win(path: &str) -> WinContent {
        WinContent::Buffer(path.to_string())
    }

    /// A leaf whose Neovim window resolves to a Markdown PREVIEW of `path`.
    fn preview_win(path: &str) -> WinContent {
        WinContent::Preview(path.to_string())
    }

    /// The association list a row expects, as the map [`resolve_leaves`] returns.
    fn contents_map(entries: &[(PaneId, LeafContent)]) -> HashMap<PaneId, LeafContent> {
        entries.iter().cloned().collect()
    }

    /// The rows of the resolution rule, in one place so the coverage sweep in
    /// [`resolve_leaves_table`] can walk the same data the assertions do.
    fn resolve_cases() -> Vec<ResolveCase> {
        vec![
            ResolveCase {
                // The key row: two leaves of different kinds and paths, so one comparison checks the preview
                // flag, the per-id mapping and the path pass-through at once.
                desc: "a preview leaf and a buffer leaf resolve side by side, each keeping its \
                       OWN path and its own preview flag",
                leaves: vec![(P0, preview_win(PATH_A)), (P1, buffer_win(PATH_B))],
                want: Some(vec![(P0, preview_pane(PATH_A)), (P1, editor_pane(PATH_B))]),
            },
            ResolveCase {
                // Same kind, different paths: otherwise a seam answering `leaves[0]`'s content for every id fails
                // the row above only via the kinds, reading as a preview-flag bug.
                desc: "two buffer leaves keep their own paths — each id is resolved from its own \
                       window, never from the first leaf's",
                leaves: vec![(P0, buffer_win(PATH_A)), (P1, buffer_win(PATH_B))],
                want: Some(vec![(P0, editor_pane(PATH_A)), (P1, editor_pane(PATH_B))]),
            },
            ResolveCase {
                // T3's row. An UNNAMED buffer is a resolved answer, not an absent one.
                desc: "an unnamed buffer resolves to an EMPTY path beside a named leaf, rather \
                       than refusing",
                leaves: vec![(P0, buffer_win("")), (P1, buffer_win(PATH_B))],
                want: Some(vec![(P0, editor_pane("")), (P1, editor_pane(PATH_B))]),
            },
            ResolveCase {
                // The preview twin of the row above, the only place the empty-path rule is stated for a preview:
                // core's `is_empty_leaf` reads the flag too, so an empty-sourced preview is still persistable.
                desc: "a preview whose source path is empty resolves too, and keeps `preview: \
                       true`",
                leaves: vec![(P0, preview_win("")), (P1, buffer_win(PATH_B))],
                want: Some(vec![(P0, preview_pane("")), (P1, editor_pane(PATH_B))]),
            },
            ResolveCase {
                desc: "a terminal pane resolves to a terminal leaf whose path is its shell's \
                       cwd, beside a buffer leaf",
                leaves: vec![
                    (P0, WinContent::Terminal(PATH_A.to_string())),
                    (P1, buffer_win(PATH_B)),
                ],
                want: Some(vec![
                    (
                        P0,
                        LeafContent {
                            path: PATH_A.to_string(),
                            preview: false,
                            terminal: true,
                        },
                    ),
                    (P1, editor_pane(PATH_B)),
                ]),
            },
            ResolveCase {
                // T2's row, and the keystone of the whole design.
                desc: "ONE Unknown among two resolved leaves refuses the WHOLE gather",
                leaves: vec![
                    (P0, buffer_win(PATH_A)),
                    (P1, WinContent::Unknown),
                    (P2, buffer_win(PATH_C)),
                ],
                want: None,
            },
            ResolveCase {
                desc: "an Unknown beside a PREVIEW refuses too — the refusal is a property of the \
                       unresolvable leaf, not of what the others hold",
                leaves: vec![(P0, preview_win(PATH_A)), (P1, WinContent::Unknown)],
                want: None,
            },
            ResolveCase {
                desc: "an Unknown ALONE refuses: a one-pane tab whose window is in neither map is \
                       exactly the shape a naive gather would write as an empty leaf",
                leaves: vec![(P0, WinContent::Unknown)],
                want: None,
            },
        ]
    }

    /// Every leaf's content is carried onto its own [`LeafContent`], and any
    /// unresolvable leaf collapses the whole answer.
    ///
    /// Rows 1 and 4 pin the `preview` flag of each resolved arm: a preview pane
    /// persisted as an ordinary editor leaf makes the next launch `:edit` the source
    /// file into what was a preview, and an unnamed preview leaf would be matched by
    /// core's `is_empty_leaf`, so restore skips it. The refusal rows pin the collapse on
    /// `Unknown`; [`an_unresolved_leaf_refuses_the_whole_gather`] is where that cost
    /// is spelled out.
    #[test]
    fn resolve_leaves_table() {
        let cases = resolve_cases();

        for case in &cases {
            let got = resolve_leaves(&case.leaves);
            let want = case.want.as_deref().map(contents_map);
            assert_eq!(
                got, want,
                "case: {} — resolve_leaves({:?}) must be {want:?}, got {got:?}. Each wrong answer \
                 is its own data loss. A leaf carrying ANOTHER leaf's path binds the wrong file to \
                 the wrong pane on the next launch. A lost `preview: true` reopens the source in \
                 an editor pane and makes an unnamed preview leaf one restore skips. A `Some` where a \
                 `None` is due is the silent-loss shape this seam exists to make unreachable — see \
                 `an_unresolved_leaf_refuses_the_whole_gather`. A `None` where a `Some` is due \
                 refuses every gather, so the tab contributes only its cache and the user's edits \
                 stop being persisted at all.",
                case.desc, case.leaves
            );
        }

        // --- The table covers the domain: every WinContent kind appears as an input, crossed against
        // `win_content_kind`'s total match, so a new variant fails to compile there.
        for kind in ALL_WIN_CONTENT_KINDS {
            assert!(
                cases.iter().any(|case| case
                    .leaves
                    .iter()
                    .any(|(_, content)| win_content_kind(content) == kind)),
                "no resolve_leaves row carries a {kind} leaf, so that arm's answer is untested. \
                 Every one of the four is reachable from a real snapshot: a converted pane is a \
                 Preview, an ordinary pane is a Buffer, a pane showing a session is a Terminal, \
                 and a pane whose Neovim window is in neither `previews` nor `win_buffers` is \
                 Unknown."
            );
        }

        // --- Non-vacuity, in both directions ----------------------------------
        assert!(
            cases.iter().any(|case| case.want.is_some()),
            "no resolve_leaves row expects a resolved map, so a seam that answered None for \
             everything would satisfy every row above while NO tab ever gathered a layout again — \
             every window would persist only its cache, forever."
        );
        assert!(
            cases.iter().any(|case| case.want.is_none()),
            "no resolve_leaves row expects a refusal, so the all-or-nothing rule is unstated and a \
             seam that resolved everything would pass. That seam is the one that writes a \
             well-formed saved tab whose leaf paths are all empty."
        );
    }

    /// **THE KEYSTONE.** One leaf whose Neovim window is in neither snapshot map
    /// refuses the WHOLE tab's gather, and an unnamed buffer beside it does not.
    ///
    /// The pair is the point. `""` and "absent" are the two answers a naive gather
    /// cannot tell apart, and mapping the second onto the first is precisely what
    /// writes a well-formed layout over the user's files: core's `is_empty_leaf` matches
    /// only a LONE empty pane, so a multi-leaf tree of empty panes is persisted
    /// verbatim, the store reads it back as a real topology, and the next launch
    /// rebuilds a tab of blank panes where the files were. Nothing on screen says so
    /// and no arity guard can catch it — which is why the refusal lives here, at the
    /// only point where the difference is still visible.
    #[test]
    fn an_unresolved_leaf_refuses_the_whole_gather() {
        let with_unknown = [
            (P0, buffer_win(PATH_A)),
            (P1, WinContent::Unknown),
            (P2, buffer_win(PATH_C)),
        ];
        let got = resolve_leaves(&with_unknown);
        assert_eq!(
            got, None,
            "one leaf whose window is in NEITHER `Snapshot::previews` nor \
             `Snapshot::win_buffers` must refuse the whole tab's gather, got {got:?}. The `Some` \
             here is the SILENT-LOSS SHAPE: two real files and one `\"\"`, encoded into a \
             well-formed `Node::Layout` that core's `is_empty_leaf` never matches (it matches \
             only a LONE empty pane), committed over the saved tree, and read back on the next \
             launch as a genuine three-pane topology with one pane blank. There is no arity guard \
             anywhere that could catch it and nothing on screen that could report it. The refusal \
             means `contribute the CACHE`, which is last-known-good rather than wrong."
        );

        // The discriminating negative: the refusal is about the absent window, never the empty path.
        // Same leaves and ids, `Unknown` swapped for a genuinely unnamed buffer.
        let with_unnamed = [
            (P0, buffer_win(PATH_A)),
            (P1, buffer_win("")),
            (P2, buffer_win(PATH_C)),
        ];
        let resolved = resolve_leaves(&with_unnamed);
        assert_eq!(
            resolved,
            Some(contents_map(&[
                (P0, editor_pane(PATH_A)),
                (P1, editor_pane("")),
                (P2, editor_pane(PATH_C)),
            ])),
            "the SAME three leaves with the unresolvable one replaced by a genuinely UNNAMED \
             buffer must RESOLVE, got {resolved:?}. Without this the refusal above is satisfied by \
             a seam that refuses whenever any path is empty — which would refuse every gather of \
             every tab holding an unnamed buffer, so a user who opened a scratch buffer beside a \
             file would silently stop persisting that tab. An empty path is an ANSWER; an absent \
             window is not."
        );

        // A lone Unknown refuses too: there the wrong answer looks harmless, since restore skips a
        // lone empty pane and the tab would silently forget its file.
        let alone = [(P0, WinContent::Unknown)];
        assert_eq!(
            resolve_leaves(&alone),
            None,
            "a LONE unresolvable leaf must refuse as well. Mapped to an empty leaf it would take \
             the other route to the same loss: restore skips the rebuild of a lone empty edit \
             pane, and a tab's open buffer paths ride ONLY inside its root's panes — the file \
             would not be reopened at all. \
             That is the arity guard's failure arriving by a new road."
        );
    }

    /// An unnamed buffer is a RESOLVED answer whose path is `""`.
    ///
    /// The positive half of the rule above, on the smallest input there is, so a
    /// failure names the confusion directly rather than through a three-leaf fixture.
    #[test]
    fn an_unnamed_buffer_resolves_rather_than_refusing() {
        let Some(contents) = resolve_leaves(&[(P0, WinContent::Buffer(String::new()))]) else {
            panic!(
                "resolve_leaves REFUSED a single unnamed buffer. A `[No Name]` buffer is a real \
                 thing a user opens — the empty-state pane is one, and so is every `:enew` — so a \
                 seam that treats `\"\"` as unresolvable refuses the gather for the whole tab \
                 holding it, and that tab silently stops persisting anything but its cache. The \
                 refusal exists for a window that is in NEITHER snapshot map, which is a different \
                 fact about a different thing."
            );
        };

        let content = contents.get(&P0).unwrap_or_else(|| {
            panic!(
                "resolve_leaves resolved, but produced no entry for pane {P0} — the only id it was \
                 given. `encode` looks each leaf id up in this map and turns a MISSING id into \
                 `Leaf {{ path: \"\", preview: false }}`, so a dropped key reaches the same empty \
                 leaf by a route no assertion downstream can distinguish. Map was {contents:?}"
            )
        });
        assert_eq!(
            content,
            &LeafContent {
                path: String::new(),
                preview: false,
                terminal: false,
            },
            "an unnamed buffer must resolve to an EMPTY, non-preview leaf — the value \
             core's `is_empty_leaf` matches when it is alone, so restore does not rebuild it. A \
             `preview: true` here would make an unnamed pane persist as a preview pane that \
             restore then rebuilds, a preview of no file."
        );

        // Non-vacuity: a seam answering the empty leaf for everything satisfies the assertions above.
        assert_eq!(
            resolve_leaves(&[(P0, WinContent::Buffer(PATH_A.to_string()))]),
            Some(contents_map(&[(P0, editor_pane(PATH_A))])),
            "a NAMED buffer must resolve to its own path. Without this the empty-path assertions \
             above would hold for a seam that wrote `LeafContent::default()` for every leaf — the \
             exact silent-loss shape, passing a test written to forbid it."
        );
    }

    // === A dragged weight vector, through the codec both ways ===
    // Weights as a divider drag leaves them in core's tree; the relaunch smoke's twins.

    /// The head weight the drag tests carry. Not an equal share, and not a value a split
    /// produces, so seeing it survive a codec hop proves the weights were CARRIED rather
    /// than recomputed.
    const DRAGGED_HEAD_FRACTION: f64 = 0.7;

    /// The smallest gap between the two dragged weights that no equal-share vector
    /// could show. `[0.5, 0.5]` has a gap of exactly zero.
    const MIN_DRAGGED_WEIGHT_GAP: f64 = 0.1;

    /// A two-leaf vertical split whose divider a drag has left at [`DRAGGED_HEAD_FRACTION`],
    /// as core publishes it.
    fn dragged_two_leaf_tree() -> LayoutNode {
        LayoutNode::Split {
            orientation: SplitOrientation::Vertical,
            children: vec![LayoutNode::Leaf(P0), LayoutNode::Leaf(P1)],
            weights: vec![DRAGGED_HEAD_FRACTION, 1.0 - DRAGGED_HEAD_FRACTION],
        }
    }

    /// The `PaneId` -> [`LeafContent`] map the drag tests encode with. Both panes
    /// are ordinary editors: the subject here is the WEIGHT vector, not the leaves.
    fn dragged_contents() -> HashMap<PaneId, LeafContent> {
        let mut contents = HashMap::new();
        contents.insert(P0, editor_pane(PATH_A));
        contents.insert(P1, editor_pane(PATH_B));
        contents
    }

    /// [`encode`] carries a DRAGGED weight vector onto the persisted node verbatim.
    ///
    /// The pure twin of the divider-relaunch smoke's save-side assertion. That smoke
    /// reads the same property off a real saved window state; this one is what says WHERE
    /// to look when it goes red.
    ///
    /// The comparison is exact because the expected vector is the layout's own.
    #[test]
    #[allow(
        clippy::float_cmp,
        reason = "the expected weights are the layout's own weights, which `encode` is required \
                  to copy through unmodified — an epsilon comparison would weaken the assertion \
                  without making it more correct, since its whole point is that the two vectors are \
                  the SAME numbers"
    )]
    fn encode_carries_a_dragged_weight_vector() {
        let tree = dragged_two_leaf_tree();
        let live = weights_of(&tree);

        // Non-vacuity: an equal-share vector would round-trip through an `encode`
        // that ignored its input entirely.
        assert!(
            (live[0] - live[1]).abs() > MIN_DRAGGED_WEIGHT_GAP,
            "precondition: the drag must leave a visibly NON-EQUAL pair, got {live:?}"
        );

        let node = encode(&tree, &dragged_contents());

        let Node::Layout(Layout {
            orientation,
            weights,
            children,
        }) = &node
        else {
            panic!("encode turned a two-leaf split into {node:?}, which is not a split at all");
        };
        assert_eq!(
            *orientation,
            PaneOrientation::Vertical,
            "a side-by-side split must persist as PaneOrientation::Vertical"
        );
        assert_eq!(
            weights.as_slice(),
            live.as_slice(),
            "encode must copy the DRAGGED weights onto the persisted node verbatim. Equal shares \
             are what every other code path in this crate produces, so a `[0.5, 0.5]` here is \
             indistinguishable from `the weights were recomputed` — which is precisely the \
             confusion these two tests exist to remove."
        );
        assert_eq!(
            children.len(),
            2,
            "the topology must survive alongside the weights: {node:?}"
        );
    }
}
