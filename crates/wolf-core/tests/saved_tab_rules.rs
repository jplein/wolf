//! Headless tests of the pure rules in `wolf_core::saved_tab`, by which a core captures its tab
//! for `specs/application-state.md` §4:
//!
//! - `captured_tab` refuses the whole capture when a leaf of the tree has no content, while an
//!   edit pane on an unnamed buffer, whose content is the path `""`, is a resolved leaf. A
//!   refused capture leaves the last good tab standing, where a leaf written as `""` would save
//!   a well-formed tree of blank panes over the user's files.
//! - `restored_views` seeds the views of a restored tab's leaves from its saved panes only when
//!   the rebuilt leaves number the saved panes, since a leaf Neovim could not make would shift
//!   every later view onto the wrong pane.
//! - `captured_tab` writes each preview leaf in the theme its binding carries, and in Traditional
//!   while it carries none.
//! - `captured_tab` writes an edit leaf that edits in place in the theme its binding carries, and
//!   every other edit leaf in Traditional, whatever theme its binding carries.
//! - `may_capture`, the gate on a capture: Neovim `Alive`, a restore neither waiting nor failed,
//!   and a folder or no saved tab with a directory.
//!
//! Layouts and saved trees are built in code, and no path is read from disk.

use std::collections::HashMap;

use wolf_core::app_state::{Cursor, Layout, Node, Pane, PaneOrientation, Sidebar, Tab, TabContent};
use wolf_core::saved_tab::{captured_tab, may_capture, restored_views, LeafContent, PaneView};
use wolf_core::{
    EditMode, LayoutNode, PaneBinding, PaneId, PaneLayout, PreviewTheme, RestorePhase,
    SplitOrientation, TabId,
};

/// The tab directory each capture is given.
const DIRECTORY: &str = "/work/tab";

/// The two leaves of [`two_leaves`], depth-first.
const LEFT: PaneId = 10;
const RIGHT: PaneId = 11;

/// A published layout of two side-by-side leaves, [`LEFT`] active.
fn two_leaves() -> PaneLayout {
    let binding = |id: PaneId, win: i64| PaneBinding {
        id,
        win,
        grid: Some(win as u64),
        terminal: None,
        theme: None,
        edit_mode: None,
    };
    PaneLayout {
        version: 1,
        root: Some(LayoutNode::Split {
            orientation: SplitOrientation::Vertical,
            weights: vec![0.5, 0.5],
            children: vec![LayoutNode::Leaf(LEFT), LayoutNode::Leaf(RIGHT)],
        }),
        panes: vec![binding(LEFT, 1000), binding(RIGHT, 1001)],
        active: Some(LEFT),
        ..PaneLayout::default()
    }
}

fn empty_edit() -> Node {
    Node::Pane(Pane::Edit {
        path: String::new(),
        cursor: None,
        top_line: None,
        in_place: false,
        theme: PreviewTheme::Traditional,
    })
}

/// SV12: a leaf with no content refuses the whole capture, and an unnamed buffer's `""` is a
/// resolved leaf.
#[test]
fn an_unreported_leaf_refuses_the_whole_capture() {
    let layout = two_leaves();
    let views = HashMap::new();

    let one_reported = HashMap::from([(LEFT, LeafContent::Edit("/work/tab/a.md".to_owned()))]);
    let refused = captured_tab(
        TabId::random(),
        DIRECTORY.to_owned(),
        Sidebar::default(),
        &layout,
        &one_reported,
        &views,
    );
    assert_eq!(
        refused, None,
        "a two-leaf tree with content for leaf {LEFT} alone must refuse the capture; a tab means \
         the leaf {RIGHT} with no content was written as something, which saves a tree the user \
         never had over the last good tab"
    );

    let unnamed = HashMap::from([
        (LEFT, LeafContent::Edit(String::new())),
        (RIGHT, LeafContent::Edit(String::new())),
    ]);
    let captured = captured_tab(
        TabId::random(),
        DIRECTORY.to_owned(),
        Sidebar::default(),
        &layout,
        &unnamed,
        &views,
    );
    let expected_root = Node::Layout(Layout {
        orientation: PaneOrientation::Vertical,
        weights: vec![0.5, 0.5],
        children: vec![empty_edit(), empty_edit()],
    });
    assert_eq!(
        captured.as_ref().and_then(|tab| tab.content.root.as_ref()),
        Some(&expected_root),
        "two leaves on unnamed buffers must capture as two empty-path edit panes; read \
         {captured:?}. None means an unnamed buffer's \"\" was taken for a leaf with no content"
    );
}

/// SV13: a restored tab's views are seeded from its saved panes onto the rebuilt leaves only
/// when the leaves number the saved panes.
#[test]
fn restored_views_need_a_tree_of_the_saved_size() {
    let cursor = Cursor { line: 42, col: 3 };
    let root = Node::Layout(Layout {
        orientation: PaneOrientation::Horizontal,
        weights: vec![0.5, 0.5],
        children: vec![
            Node::Pane(Pane::Edit {
                path: "/work/tab/a.md".to_owned(),
                cursor: Some(cursor),
                top_line: Some(30),
                in_place: false,
                theme: PreviewTheme::Traditional,
            }),
            Node::Pane(Pane::Preview {
                path: "/work/tab/a.md".to_owned(),
                scroll: Some(0.75),
                theme: PreviewTheme::Traditional,
            }),
        ],
    });

    let seeded = restored_views(&root, &[LEFT, RIGHT]);
    let expected = HashMap::from([
        (
            LEFT,
            PaneView::Edit {
                cursor,
                top_line: 30,
            },
        ),
        (RIGHT, PaneView::Preview { scroll: 0.75 }),
    ]);
    assert_eq!(
        seeded, expected,
        "a saved edit pane with a cursor and a top line, and a saved preview with a scroll, \
         must seed leaves {LEFT} and {RIGHT} in depth-first order"
    );

    let short = restored_views(&root, &[LEFT]);
    assert!(
        short.is_empty(),
        "a rebuild with one leaf for two saved panes must seed nothing; read {short:?}, which \
         would put the saved views on leaves they were not captured from"
    );
}

/// A saved tab in `directory`.
fn seed(directory: &str) -> Tab {
    Tab {
        id: TabId::random(),
        directory: directory.to_owned(),
        content: TabContent::default(),
    }
}

/// SV14: the capture gate over liveness, every restore phase, the folder flag and the seed.
#[test]
fn the_capture_gate() {
    // Whether each phase lets a capture run: a restore waiting to rebuild has no tree of its
    // own yet, and a failed one keeps panes the saved tab does not hold.
    let phases = [
        (RestorePhase::None, true),
        (RestorePhase::Waiting, false),
        (RestorePhase::AwaitingDrawer, true),
        (RestorePhase::AwaitingZoom, true),
        (RestorePhase::Restored, true),
        (RestorePhase::Failed, false),
    ];
    let empty_seed = seed("");
    let folder_seed = seed(DIRECTORY);
    // Each seed, and whether it is a saved tab with a directory.
    let seeds = [
        (None, false),
        (Some(&empty_seed), false),
        (Some(&folder_seed), true),
    ];

    let mut wrong = Vec::new();
    for alive in [true, false] {
        for (phase, phase_permits) in phases {
            for has_folder in [true, false] {
                for (seed, seed_has_directory) in seeds {
                    let expected = alive && phase_permits && (has_folder || !seed_has_directory);
                    let got = may_capture(alive, phase, has_folder, seed);
                    if got != expected {
                        wrong.push(format!(
                            "alive {alive}, {phase:?}, has_folder {has_folder}, seed directory \
                             {:?}: {got}, expected {expected}",
                            seed.map(|s| s.directory.as_str())
                        ));
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "may_capture must allow a capture exactly when Neovim is alive, the restore is neither \
         Waiting nor Failed, and the tab has a folder or no saved tab with a directory. These \
         rows answer otherwise:\n{}",
        wrong.join("\n")
    );
}

/// ST1: a preview leaf is captured in its binding's theme, and in Traditional while it has none.
#[test]
fn a_preview_leaf_is_captured_in_its_panes_theme() {
    let mut layout = two_leaves();
    layout.panes[0].theme = Some(PreviewTheme::Modern);
    let contents = HashMap::from([
        (LEFT, LeafContent::Preview("/work/tab/a.md".to_owned())),
        (RIGHT, LeafContent::Preview("/work/tab/b.md".to_owned())),
    ]);
    let captured = captured_tab(
        TabId::random(),
        DIRECTORY.to_owned(),
        Sidebar::default(),
        &layout,
        &contents,
        &HashMap::new(),
    );
    let themes: Option<Vec<PreviewTheme>> = captured
        .as_ref()
        .and_then(|tab| tab.content.root.as_ref())
        .and_then(|root| match root {
            Node::Layout(split) => Some(split.children.iter().filter_map(preview_theme).collect()),
            Node::Pane(_) => None,
        });
    assert_eq!(
        themes,
        Some(vec![PreviewTheme::Modern, PreviewTheme::Traditional]),
        "leaf {LEFT}, bound in Modern, and leaf {RIGHT}, bound with no theme, must capture as \
         previews in Modern and in Traditional; the tab captured is {captured:?}"
    );
}

/// The theme of a saved preview leaf, `None` for any other node.
fn preview_theme(node: &Node) -> Option<PreviewTheme> {
    match node {
        Node::Pane(Pane::Preview { theme, .. }) => Some(*theme),
        _ => None,
    }
}

/// ST2: an edit leaf that edits in place is captured in its binding's theme, and a plain edit
/// leaf in Traditional whatever theme its binding carries.
#[test]
fn an_in_place_edit_leaf_is_captured_in_its_panes_theme() {
    let mut layout = two_leaves();
    layout.panes[0].edit_mode = Some(EditMode::InPlace);
    layout.panes[0].theme = Some(PreviewTheme::Modern);
    layout.panes[1].edit_mode = Some(EditMode::Plain);
    layout.panes[1].theme = Some(PreviewTheme::Manuscript);
    let contents = HashMap::from([
        (LEFT, LeafContent::Edit("/work/tab/a.md".to_owned())),
        (RIGHT, LeafContent::Edit("/work/tab/b.md".to_owned())),
    ]);
    let captured = captured_tab(
        TabId::random(),
        DIRECTORY.to_owned(),
        Sidebar::default(),
        &layout,
        &contents,
        &HashMap::new(),
    );
    let edits: Option<Vec<(bool, PreviewTheme)>> = captured
        .as_ref()
        .and_then(|tab| tab.content.root.as_ref())
        .and_then(|root| match root {
            Node::Layout(split) => Some(split.children.iter().filter_map(edit_theme).collect()),
            Node::Pane(_) => None,
        });
    assert_eq!(
        edits,
        Some(vec![
            (true, PreviewTheme::Modern),
            (false, PreviewTheme::Traditional)
        ]),
        "leaf {LEFT}, bound in place in Modern, must capture in place in Modern, and leaf \
         {RIGHT}, bound plain with Manuscript, plain in Traditional; each pair is (in_place, \
         theme), and the tab captured is {captured:?}"
    );
}

/// A saved edit leaf's `in_place` and theme, `None` for any other node.
fn edit_theme(node: &Node) -> Option<(bool, PreviewTheme)> {
    match node {
        Node::Pane(Pane::Edit {
            in_place, theme, ..
        }) => Some((*in_place, *theme)),
        _ => None,
    }
}
