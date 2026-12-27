//! Integration tests of restoring a saved tab into core's pane model against a real, hermetic
//! Neovim, and of rebinding the model after a Neovim restart: the tree and its weights, the
//! focus, the zoom and the drawer of a saved tab, and a saved drawer share out of range; a leaf
//! whose load raises and a split Neovim refuses, each failing that leaf alone; the restore's
//! failure exits, the caps on a saved tab's size among them; which lone leaf rebuilds; file opens
//! waiting for the restore; and the panes, terminals and drawer put back after a restart.
//!
//! The saved tabs hold Markdown files written into the core's canonical cwd. Each restore is
//! requested with `restore_panes` before or after the model's first sync, as its case says,
//! and read once its phase is `Restored` or `Failed`. Sessions run `/bin/sh`
//! ([`common::pin_default_shell`]).
//!
//! ## Premises about the components
//!
//! - A `BufReadPre` autocmd whose callback calls `error()` makes the load of a matching file
//!   raise, as `wolf_preview_file`'s `bufload` does. R4 counts the callback's runs and asserts
//!   it ran.
//! - Neovim refuses a split with `E36` once the window has no room for another, so a stack of
//!   40 leaves cannot be built in the core's 24-row grid with `laststatus=0`.
//! - A fresh Neovim numbers its first window and grid as the dead one did, so after a restart a
//!   pane id kept by mistake would bind again to the window of the same handle. S1 asserts it.

mod common;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{
    ex_command, focus_pane_now, interactive_sh, open_session, pane_window, poll_layout, poll_until,
    probe_values, self_sigkill, split_by_op, start_core_at, start_panes, win_terminal, window_file,
    FlushWaiter,
};
use wolf_core::app_state::{Drawer, Layout, Node, Pane, PaneOrientation, PaneRef, TabContent};
use wolf_core::{
    LayoutNode, Liveness, PaneId, PaneLayout, PaneOp, RestorePhase, SplitOrientation,
    TerminalTarget, WolfCore, DRAWER_SHARE, MAX_RESTORE_DEPTH, MAX_RESTORE_LEAVES,
};

/// Tolerance for the weight and share comparisons.
const EPS: f64 = 1e-9;

/// The leaves of R5's stack: far more than the core's 24-row grid has room for.
const STACK_LEAVES: usize = 40;

/// Writes `name` into `cwd` and returns its path as a saved tab holds it.
fn write_md(cwd: &Path, name: &str) -> String {
    let path = cwd.join(name);
    std::fs::write(&path, format!("# {name}\n")).unwrap_or_else(|e| panic!("writing {name}: {e}"));
    path.to_str().expect("a UTF-8 temp path").to_owned()
}

fn edit(path: &str) -> Node {
    Node::Pane(Pane::Edit {
        path: path.to_owned(),
        cursor: None,
        top_line: None,
        in_place: false,
        theme: wolf_core::PreviewTheme::Traditional,
    })
}

fn preview(path: &str) -> Node {
    Node::Pane(Pane::Preview {
        path: path.to_owned(),
        scroll: None,
        theme: wolf_core::PreviewTheme::Traditional,
    })
}

fn layout_node(orientation: PaneOrientation, weights: Vec<f64>, children: Vec<Node>) -> Node {
    Node::Layout(Layout {
        orientation,
        weights,
        children,
    })
}

fn tab(root: Node, focused: Option<PaneRef>, zoomed: Option<PaneRef>) -> TabContent {
    TabContent {
        root: Some(root),
        focused,
        zoomed,
        ..TabContent::default()
    }
}

/// Starts a core in a fresh canonical cwd without syncing its pane model.
fn start_unsynced() -> (WolfCore, FlushWaiter, PathBuf) {
    common::pin_default_shell();
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd.clone());
    (core, waiter, cwd)
}

/// Polls until the restore has ended, `Restored` or `Failed`.
fn restore_end(core: &WolfCore, waiter: &FlushWaiter) -> Arc<PaneLayout> {
    poll_layout(
        core,
        waiter,
        "the restore to end, Restored or Failed",
        |l| matches!(l.restore, RestorePhase::Restored | RestorePhase::Failed),
    )
}

/// The file each leaf's window shows, in leaf order.
fn leaf_files(core: &WolfCore, layout: &PaneLayout) -> Vec<Option<String>> {
    layout
        .leaves()
        .iter()
        .map(|&p| window_file(core, pane_window(layout, p)))
        .collect()
}

/// The windows Neovim reported last.
fn reported_windows(core: &WolfCore) -> HashSet<i64> {
    core.read_snapshot().full_width.keys().copied().collect()
}

/// `Vertical[a.md 0.3, Horizontal[b.md, c.md] 0.7]`, the tree R1 and R2 restore.
fn saved_tree(cwd: &Path) -> Node {
    let (a, b, c) = (
        write_md(cwd, "a.md"),
        write_md(cwd, "b.md"),
        write_md(cwd, "c.md"),
    );
    layout_node(
        PaneOrientation::Vertical,
        vec![0.3, 0.7],
        vec![
            edit(&a),
            layout_node(
                PaneOrientation::Horizontal,
                vec![0.5, 0.5],
                vec![edit(&b), edit(&c)],
            ),
        ],
    )
}

/// R1: a saved tree restores with its shape and weights verbatim, each leaf showing its file,
/// and its focused pane active.
#[test]
fn a_saved_tree_restores_with_its_weights_and_focus() {
    let (core, waiter, cwd) = start_unsynced();
    core.restore_panes(&tab(saved_tree(&cwd), Some(PaneRef::Pane(1)), None));
    let layout = restore_end(&core, &waiter);
    let leaves = layout.leaves();
    assert_eq!(
        (layout.restore, leaves.len()),
        (RestorePhase::Restored, 3),
        "the restore of a three-leaf tree must end Restored with three leaves: {layout:?}"
    );
    let shape_and_weights = match &layout.root {
        Some(LayoutNode::Split {
            orientation: SplitOrientation::Vertical,
            weights,
            children,
        }) if children.len() == 2 => {
            let inner = match &children[1] {
                LayoutNode::Split {
                    orientation: SplitOrientation::Horizontal,
                    weights,
                    children,
                } if children.len() == 2 => Some(weights.clone()),
                _ => None,
            };
            Some((weights.clone(), inner))
        }
        _ => None,
    };
    let near = |got: &[f64], want: &[f64]| {
        got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (g - w).abs() < EPS)
    };
    assert!(
        shape_and_weights
            .as_ref()
            .is_some_and(|(outer, inner)| near(outer, &[0.3, 0.7])
                && inner.as_ref().is_some_and(|w| near(w, &[0.5, 0.5]))),
        "the restored root must mirror Vertical[a 0.3, Horizontal[b, c] 0.7] with the saved \
         weights verbatim; read {shape_and_weights:?}. [0.5, 0.5] at the root means the weights \
         were equalized rather than copied"
    );
    let files = poll_until(
        &waiter,
        "each restored leaf's window to show its file",
        || leaf_files(&core, &layout),
        |files| files.iter().all(Option::is_some),
    );
    assert_eq!(
        files,
        ["a.md", "b.md", "c.md"]
            .map(|n| Some(n.to_owned()))
            .to_vec(),
        "the leaves, in depth-first order, must show a.md, b.md and c.md"
    );
    assert_eq!(
        layout.active,
        Some(leaves[1]),
        "the saved focus, pane 1, must be the active pane {}, not {:?}: another leaf means the \
         focus was mapped onto the wrong index",
        leaves[1],
        layout.active
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// R2: a saved zoom restores on its leaf.
#[test]
fn a_saved_zoom_restores() {
    let (core, waiter, cwd) = start_unsynced();
    core.restore_panes(&tab(
        saved_tree(&cwd),
        Some(PaneRef::Pane(0)),
        Some(PaneRef::Pane(2)),
    ));
    let layout = restore_end(&core, &waiter);
    let leaves = layout.leaves();
    assert!(
        layout.restore == RestorePhase::Restored && leaves.len() == 3,
        "the restore must end Restored with three leaves: {layout:?}"
    );
    assert_eq!(
        layout.zoomed,
        Some(leaves[2]),
        "the saved zoom on pane 2 must zoom leaf {}, not {:?}: None means the saved zoom was \
         never applied",
        leaves[2],
        layout.zoomed
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// R3: a drawer saved open reopens with its share, and the saved focus on a leaf is active once
/// it has.
#[test]
fn a_saved_drawer_reopens_with_its_share() {
    let (core, waiter, cwd) = start_unsynced();
    let (a, b) = (write_md(&cwd, "a.md"), write_md(&cwd, "b.md"));
    let mut content = tab(
        layout_node(
            PaneOrientation::Vertical,
            vec![0.5, 0.5],
            vec![edit(&a), edit(&b)],
        ),
        Some(PaneRef::Pane(0)),
        None,
    );
    content.drawer = Some(Drawer {
        open: true,
        share: 0.4,
    });
    core.restore_panes(&content);
    let layout = restore_end(&core, &waiter);
    let leaves = layout.leaves();
    assert!(
        layout.restore == RestorePhase::Restored
            && layout.drawer.is_some()
            && (layout.drawer_share - 0.4).abs() < EPS
            && leaves.len() == 2
            && layout.active == Some(leaves[0]),
        "a drawer saved open at 0.4 with pane 0 focused must restore: Restored, the drawer bound \
         at a share of 0.4, and leaf 0 active; the layout is {layout:?}. A drawer of None means \
         the restore never reopened it; the drawer active means the saved focus was dropped"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// R8: a saved drawer share outside the unit interval is ignored, and the share stays the
/// opening one.
#[test]
fn a_saved_share_outside_the_unit_interval_is_ignored() {
    let (core, waiter, cwd) = start_unsynced();
    let (a, b) = (write_md(&cwd, "a.md"), write_md(&cwd, "b.md"));
    let mut content = tab(
        layout_node(
            PaneOrientation::Vertical,
            vec![0.5, 0.5],
            vec![edit(&a), edit(&b)],
        ),
        Some(PaneRef::Pane(0)),
        None,
    );
    content.drawer = Some(Drawer {
        open: false,
        share: 1.5,
    });
    core.restore_panes(&content);
    let layout = restore_end(&core, &waiter);
    assert!(
        layout.restore == RestorePhase::Restored && layout.leaves().len() == 2,
        "premise: the two-leaf tab must restore, or its drawer share is never read: {layout:?}"
    );
    assert!(
        (layout.drawer_share - DRAWER_SHARE).abs() < EPS,
        "a saved share of 1.5 must leave the drawer's share at DRAWER_SHARE {DRAWER_SHARE}; read \
         {}. 1.5 means the saved share was taken unchecked",
        layout.drawer_share
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// R4: a leaf whose load raises keeps its window, and the other leaves theirs (C7).
#[test]
fn a_leaf_whose_load_raises_fails_alone() {
    let (core, waiter, cwd) = start_unsynced();
    let probe = cwd.join("probe.txt");
    ex_command(
        &core,
        "lua vim.api.nvim_create_autocmd('BufReadPre', { pattern = '*/boom.md', callback = \
         function() vim.g.boom_hits = (vim.g.boom_hits or 0) + 1 error('boom') end }) \
         vim.g.boom_ready = 1",
    );
    assert_eq!(
        probe_values(&core, &["g:boom_ready"], &probe),
        vec!["1".to_owned()],
        "premise: the raising BufReadPre autocmd must be installed"
    );
    let (a, boom, c) = (
        write_md(&cwd, "a.md"),
        write_md(&cwd, "boom.md"),
        write_md(&cwd, "c.md"),
    );
    core.restore_panes(&tab(
        layout_node(
            PaneOrientation::Vertical,
            vec![1.0 / 3.0; 3],
            vec![edit(&a), preview(&boom), edit(&c)],
        ),
        None,
        None,
    ));
    let layout = restore_end(&core, &waiter);
    let hits: u64 = probe_values(&core, &["get(g:, 'boom_hits', 0)"], &probe)[0]
        .parse()
        .expect("a count");
    assert!(
        hits > 0,
        "premise: the preview of boom.md must have run the raising autocmd; it ran {hits} times"
    );
    let reported = reported_windows(&core);
    let windows: HashSet<i64> = layout.panes.iter().map(|p| p.win).collect();
    assert!(
        layout.restore == RestorePhase::Restored
            && layout.leaves().len() == 3
            && windows.len() == 3
            && windows.iter().all(|w| reported.contains(w)),
        "a leaf whose load raises must fail alone: Restored with three leaves on three windows \
         Neovim has; the layout is {layout:?}, reported {reported:?}. Failed with one leaf means \
         the raise aborted the whole rebuild"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// R5: a split Neovim refuses for want of room ends that split's leaves, and the restore binds
/// every window it did make and no other (C7).
#[test]
fn a_split_neovim_refuses_drops_its_leaves() {
    let (core, waiter, _cwd) = start_unsynced();
    let stack = layout_node(
        PaneOrientation::Horizontal,
        vec![1.0 / STACK_LEAVES as f64; STACK_LEAVES],
        (0..STACK_LEAVES).map(|_| edit("")).collect(),
    );
    core.restore_panes(&tab(stack, None, None));
    let layout = restore_end(&core, &waiter);
    let reported = reported_windows(&core);
    let windows: Vec<i64> = layout.panes.iter().map(|p| p.win).collect();
    let distinct: HashSet<i64> = windows.iter().copied().collect();
    let unbound: Vec<i64> = reported
        .iter()
        .copied()
        .filter(|w| layout.pane_for_win(*w).is_none())
        .collect();
    assert!(
        layout.restore == RestorePhase::Restored
            && layout.leaves().len() < STACK_LEAVES
            && distinct.len() == windows.len()
            && windows.iter().all(|w| reported.contains(w))
            && unbound.is_empty(),
        "a {STACK_LEAVES}-leaf stack in a 24-row grid must restore what Neovim made: Restored, \
         fewer than {STACK_LEAVES} leaves, each on a distinct window Neovim has, and every window \
         Neovim has bound to a pane. Read {:?} with {} leaves on {windows:?}; reported \
         {reported:?}, unbound {unbound:?}. Failed means the refusal aborted the rebuild; a \
         window 0 means a leaf Neovim never made was bound",
        layout.restore,
        layout.leaves().len()
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// R6: a restore requested while more than one pane is bound fails and keeps them; a saved
/// split with one child fails and keeps the one pane.
#[test]
fn a_restore_fails_on_more_than_one_pane_or_an_unusable_tree() {
    common::pin_default_shell();
    let (core, waiter, cwd, layout) = start_panes();
    let first = layout.active.expect("an active first pane");
    let (second, _) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let (a, b) = (write_md(&cwd, "a.md"), write_md(&cwd, "b.md"));
    core.restore_panes(&tab(
        layout_node(
            PaneOrientation::Vertical,
            vec![0.5, 0.5],
            vec![edit(&a), edit(&b)],
        ),
        None,
        None,
    ));
    let layout = restore_end(&core, &waiter);
    assert!(
        layout.restore == RestorePhase::Failed && layout.leaves() == vec![first, second],
        "a restore over two bound panes must fail and keep both, [{first}, {second}]; the layout \
         is {layout:?}. Restored means the tree was replaced under panes the user made"
    );
    core.shutdown().expect("shutdown should be Ok");

    let (core, waiter, cwd) = start_unsynced();
    let a = write_md(&cwd, "a.md");
    core.restore_panes(&tab(
        layout_node(PaneOrientation::Vertical, vec![1.0], vec![edit(&a)]),
        None,
        None,
    ));
    let layout = restore_end(&core, &waiter);
    assert!(
        layout.restore == RestorePhase::Failed
            && matches!(&layout.root, Some(LayoutNode::Leaf(p)) if layout.active == Some(*p)),
        "a saved Vertical split with one child must fail and keep the lone first pane; the \
         layout is {layout:?}. Restored means an invalid tree was rebuilt"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// R7: a file placed while a saved tab waits to be rebuilt waits for the rebuild, then goes
/// where §5.2 puts it in the restored tab.
#[test]
fn a_file_placed_during_the_restore_waits_for_it() {
    common::pin_default_shell();
    let (core, waiter, cwd, _layout) = start_panes();
    let (a, b) = (write_md(&cwd, "a.md"), write_md(&cwd, "b.md"));
    core.restore_panes(&tab(
        layout_node(
            PaneOrientation::Vertical,
            vec![0.5, 0.5],
            vec![edit(&b), edit(&a)],
        ),
        Some(PaneRef::Pane(0)),
        None,
    ));
    core.place_file(PathBuf::from(&a), None, None);
    let layout = restore_end(&core, &waiter);
    assert_eq!(
        layout.restore,
        RestorePhase::Restored,
        "the restore must end Restored"
    );
    let leaves = layout.leaves();
    poll_until(
        &waiter,
        "the placed a.md to focus leaf 1, which shows it, with leaf 0 still on b.md; a timeout \
         with leaf 0 on a.md means the open was placed in the startup pane before the rebuild",
        || {
            core.sync_panes();
            let layout = core.pane_layout();
            let files = leaf_files(&core, &layout);
            (layout, files)
        },
        |(l, files)| {
            l.leaves() == leaves
                && l.active == Some(leaves[1])
                && files == &vec![Some("b.md".to_owned()), Some("a.md".to_owned())]
        },
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// R9: a saved tab whose root is one pane rebuilds when that pane holds something, a terminal
/// included, and not when it is an edit pane with no file, which the first pane already is.
#[test]
fn a_lone_leaf_rebuilds_only_when_it_holds_something() {
    common::pin_default_shell();
    let (core, waiter, cwd, layout) = start_panes();
    let first = layout.active.expect("an active first pane");
    let path = cwd.to_str().expect("a UTF-8 temp path").to_owned();
    core.restore_panes(&tab(
        Node::Pane(Pane::Terminal {
            path,
            number: None,
            name: None,
        }),
        None,
        None,
    ));
    let layout = restore_end(&core, &waiter);
    let leaves = layout.leaves();
    assert!(
        layout.restore == RestorePhase::Restored && leaves.len() == 1 && leaves[0] != first,
        "a lone terminal leaf must be rebuilt: Restored, with one leaf that is not the first pane \
         {first}; the layout is {layout:?}. The first pane kept means the terminal was taken for \
         an empty pane and nothing was rebuilt"
    );
    let win = pane_window(&layout, leaves[0]);
    poll_until(
        &waiter,
        "the rebuilt lone leaf's window to show a terminal session",
        || win_terminal(&core, win),
        Option::is_some,
    );
    core.shutdown().expect("shutdown should be Ok");

    let (core, waiter, _cwd, layout) = start_panes();
    let first = layout.active.expect("an active first pane");
    core.restore_panes(&tab(edit(""), None, None));
    let layout = restore_end(&core, &waiter);
    assert!(
        layout.restore == RestorePhase::Restored && layout.leaves() == vec![first],
        "a lone edit leaf with no file must restore onto the first pane {first} without a \
         rebuild: Restored, with that pane alone; the layout is {layout:?}. Another pane id \
         means the empty leaf was rebuilt into a new pane; Failed means its rebuild was refused"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// A chain of `splits` nested two-child splits of empty edit panes, alternating orientations:
/// each split's second child is the next split, so its `depth` is `splits + 1`.
fn nested_chain(splits: usize) -> Node {
    let mut node = edit("");
    for i in 0..splits {
        let orientation = if i % 2 == 0 {
            PaneOrientation::Vertical
        } else {
            PaneOrientation::Horizontal
        };
        node = layout_node(orientation, vec![0.5, 0.5], vec![edit(""), node]);
    }
    node
}

/// R10: a saved tab past `MAX_RESTORE_LEAVES` leaves or `MAX_RESTORE_DEPTH` levels fails before
/// Neovim is asked for a window, and keeps the first pane alone.
#[test]
fn a_saved_tab_past_the_caps_fails_before_neovim_is_asked() {
    let wide = MAX_RESTORE_LEAVES + 1;
    let cases = [
        (
            format!("a Vertical split of {wide} leaves"),
            layout_node(
                PaneOrientation::Vertical,
                vec![1.0 / wide as f64; wide],
                (0..wide).map(|_| edit("")).collect(),
            ),
        ),
        (
            format!("a chain {} deep", MAX_RESTORE_DEPTH + 1),
            nested_chain(MAX_RESTORE_DEPTH),
        ),
    ];
    for (what, root) in cases {
        let (core, waiter, _cwd, layout) = start_panes();
        let first = layout.active.expect("an active first pane");
        core.restore_panes(&tab(root, None, None));
        let layout = restore_end(&core, &waiter);
        let reported = reported_windows(&core);
        assert!(
            layout.restore == RestorePhase::Failed
                && layout.leaves() == vec![first]
                && reported.len() == 1,
            "{what}, past the caps, must fail with the first pane {first} alone and Neovim on one \
             window; read {:?} with leaves {:?}, and Neovim reported windows {reported:?}. \
             Restored, or more than one window, means the cap let the rebuild ask Neovim for \
             windows",
            layout.restore,
            layout.leaves()
        );
        core.shutdown().expect("shutdown should be Ok");
    }
}

/// S1: after Neovim is killed and restarted, the model drops every pane of the dead Neovim and
/// puts the tab back: a fresh first pane, the terminal split's session in a new split, and the
/// drawer, unzoomed.
#[test]
fn a_restart_rebinds_the_panes_terminals_and_drawer() {
    common::pin_default_shell();
    let (core, waiter, _cwd, layout) = start_panes();
    let a = layout.active.expect("an active first pane");
    let a_win = pane_window(&layout, a);
    let a_grid = layout.pane(a).and_then(|p| p.grid);
    let session = open_session(
        &core,
        TerminalTarget::Split {
            win: 0,
            orientation: SplitOrientation::Vertical,
        },
        interactive_sh(),
    );
    let shows_session = |l: &PaneLayout| {
        l.leaves().iter().any(|&p| {
            l.pane(p)
                .is_some_and(|b| win_terminal(&core, b.win) == Some(session))
        })
    };
    poll_layout(&core, &waiter, "the terminal split to bind beside A", |l| {
        l.leaves().len() == 2 && shows_session(l)
    });
    core.pane_op(PaneOp::ToggleDrawer);
    poll_layout(&core, &waiter, "the drawer to bind", |l| l.drawer.is_some());
    focus_pane_now(&core, &waiter, a);
    core.pane_op(PaneOp::ToggleZoom);
    let before = poll_layout(&core, &waiter, "A to be zoomed", |l| l.zoomed == Some(a));
    let old_ids: Vec<PaneId> = before.panes.iter().map(|p| p.id).collect();

    self_sigkill(&core);
    poll_until(
        &waiter,
        "liveness() to become Dead after the SIGKILL",
        || core.liveness(),
        |l| *l == Liveness::Dead,
    );
    assert!(
        matches!(core.restart_nvim(), Ok(true)),
        "premise: restart_nvim from Dead must respawn Neovim"
    );
    poll_until(
        &waiter,
        "premise: the fresh Neovim's first window to take A's handle and grid id, so a pane kept \
         from the dead Neovim would bind again",
        || {
            let snapshot = core.read_snapshot();
            (snapshot.active_win, snapshot.grid_for_win(a_win))
        },
        |seen| *seen == (Some(a_win), a_grid),
    );

    poll_layout(
        &core,
        &waiter,
        "the tab to come back after the restart: two leaves, one showing the terminal split's \
         session, the drawer bound, no zoom, and no pane id of the dead Neovim",
        |l| {
            l.leaves().len() == 2
                && shows_session(l)
                && l.drawer.is_some()
                && l.zoomed.is_none()
                && l.panes.iter().all(|p| !old_ids.contains(&p.id))
        },
    );
    core.shutdown().expect("shutdown should be Ok");
}
