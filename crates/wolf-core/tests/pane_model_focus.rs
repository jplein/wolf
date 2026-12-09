//! Integration tests of focus in core's pane model against a real, hermetic Neovim: a focused
//! pane is active before Neovim moves, a focus Neovim refuses gives the pane back, the drawer
//! binds outside the tree and the focus bridge crosses its edge, the drawer closes, and the
//! drawer's share.
//!
//! The drawer runs the default shell, so the drawer cases pin `SHELL=/bin/sh` first
//! ([`common::pin_default_shell`]).
//!
//! ## Premises about the components
//!
//! - A `vim.uv.sleep` typed through the input pump holds Neovim's main loop, so a `FocusWin`
//!   queued behind it is not applied until it ends. F1 waits a settle for the sleep to start, as
//!   `nvim_liveness.rs` does, and asserts that a sync began with Neovim still on the old window.
//!   F1's old pane shows a terminal session: core reads an edit pane's cursor when focus leaves
//!   it, behind queued input, so a `Focus` from an edit pane returns only once Neovim has moved,
//!   while a terminal pane's capture reads nothing from Neovim. That `:lua` typed with a
//!   session's window current runs in Neovim is what `terminal_lifecycle.rs`'s
//!   `a_session_survives_a_neovim_restart` relies on.
//! - `q:` opens the command-line window and makes it Neovim's current window, which no pane
//!   holds, and Neovim refuses `nvim_set_current_win` there with `E11`. Measured headless with
//!   no UI attached; under core's UI F2 asserts the first half before it acts. The test makes
//!   no blocking query while the window is open, which the pump would answer as waiting on the
//!   user.

mod common;

use std::time::{Duration, Instant};

use common::{
    ch, ctrl, ex_command, focus_pane_now, interactive_sh, key, open_session, pane_window,
    poll_layout, poll_until, split_by_op, start_panes, sync_settle, term_ctrl, term_key,
    win_terminal, FLUSH_TIMEOUT, POLL_INTERVAL,
};
use wolf_core::{Key, LayoutNode, PaneOp, SplitOrientation, TerminalTarget, DRAWER_SHARE};

/// How long the wedge F1 types holds Neovim's main loop, in milliseconds: long enough for
/// several syncs, well under the RPC timeout.
const WEDGE_MS: u64 = 1500;

/// How long F1 waits for the wedge to start before it acts, as `nvim_liveness.rs` does.
const WEDGE_SETTLE: Duration = Duration::from_millis(200);

/// How long a change that must not happen is given to happen anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(500);

/// Tolerance for the share comparisons.
const EPS: f64 = 1e-9;

/// F1: a pane focused by an operation is active at once and stays active on every sync that
/// begins while Neovim still reports the window it was on, then once Neovim moves.
///
/// The pane focus leaves, A, shows a terminal session. Core reads an edit pane's cursor when
/// focus leaves it, behind queued input, so from an edit pane `pane_op` would return only once
/// Neovim had moved. A terminal pane's capture reads nothing from Neovim.
///
/// A sync counts by the window Neovim reported when it began, not when it returned: a sync that
/// takes the focus back to A leaves B, an edit pane, and so returns only once Neovim has moved.
#[test]
fn a_focused_pane_is_active_before_neovim_moves() {
    let (core, waiter, _cwd, layout) = start_panes();
    let a = layout.active.expect("an active first pane");
    let (b, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let (a_win, b_win) = (pane_window(&layout, a), pane_window(&layout, b));
    focus_pane_now(&core, &waiter, a);
    let session = open_session(&core, TerminalTarget::Window(a_win), interactive_sh());
    poll_until(
        &waiter,
        "premise: the session to show in A's window, so that focus leaving A reads nothing from \
         Neovim",
        || win_terminal(&core, a_win),
        |shown| *shown == Some(session),
    );

    ex_command(
        &core,
        &format!("lua (vim.uv or vim.loop).sleep({WEDGE_MS})"),
    );
    std::thread::sleep(WEDGE_SETTLE);
    core.pane_op(PaneOp::Focus(b));

    let mut held = 0;
    let mut wrong = Vec::new();
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let reported = core.read_snapshot().active_win;
        core.sync_panes();
        let active = core.pane_layout().active;
        if reported == Some(a_win) {
            held += 1;
            if active != Some(b) {
                wrong.push(active);
            }
        }
        let active_win = core.read_snapshot().active_win;
        if active_win == Some(b_win) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {FLUSH_TIMEOUT:?} waiting for Neovim to move to {b}'s window \
             {b_win}; it reads {active_win:?}"
        );
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
    assert!(
        held > 0,
        "premise: the wedge must keep Neovim on {a}'s window {a_win} as at least one sync after \
         the focus begins, or this case tests nothing; no sync began with Neovim there"
    );
    assert!(
        wrong.is_empty(),
        "every sync that began while Neovim still reported {a}'s window must keep the focused \
         pane {b} active; {} of {held} read {wrong:?}. Some({a}) means a wake that read Neovim's \
         old window took the focus back",
        wrong.len()
    );
    let after = sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    assert_eq!(
        after.active,
        Some(b),
        "once Neovim moved to {b}'s window, {b} must stay active, not {:?}",
        after.active
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// F2: a focus Neovim refuses gives the active pane back to the pane active before it (R3),
/// rather than keeping the requested pane until Neovim's window next moves.
#[test]
fn a_refused_focus_gives_the_pane_back() {
    let (core, waiter, _cwd, layout) = start_panes();
    let a = layout.active.expect("an active first pane");
    let (b, _) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    focus_pane_now(&core, &waiter, a);

    core.send_input(ch('q'));
    core.send_input(ch(':'));
    let (cmdwin, active) = poll_until(
        &waiter,
        "premise: q: to make the command-line window, a window no pane holds, Neovim's current \
         one",
        || {
            core.sync_panes();
            let layout = core.pane_layout();
            let active_win = core.read_snapshot().active_win;
            let held = active_win.and_then(|w| layout.pane_for_win(w));
            (active_win.filter(|_| held.is_none()), layout.active)
        },
        |(cmdwin, _)| cmdwin.is_some(),
    );
    assert_eq!(
        active,
        Some(a),
        "premise: {a} must still be active with the command-line window {cmdwin:?} current"
    );

    core.pane_op(PaneOp::Focus(b));
    let at_once = core.pane_layout().active;
    assert_eq!(
        at_once,
        Some(b),
        "Focus({b}) must make {b} active at once, before Neovim answers, not {at_once:?}"
    );
    poll_layout(
        &core,
        &waiter,
        "the refused FocusWin to give the active pane back to the pane active before it; a \
         timeout means a refused focus keeps the requested pane active on a window Neovim never \
         entered",
        |l| l.active == Some(a),
    );

    // Leaves the command-line window, then the command line it hands over.
    core.send_input(ctrl(Key::Char('c')));
    core.send_input(key(Key::Esc));
    core.shutdown().expect("shutdown should be Ok");
}

/// F3: the drawer binds outside the tree and becomes active; `<C-w>k` in it goes back to the
/// pane the user stepped in from, not the bottom-most pane; and `<C-w>j` from the bottom pane
/// enters it.
#[test]
fn the_drawer_binds_outside_the_tree_and_the_bridge_crosses_its_edge() {
    common::pin_default_shell();
    let (core, waiter, _cwd, layout) = start_panes();
    let top = layout.active.expect("an active first pane");
    let (bottom, layout) = split_by_op(&core, &waiter, SplitOrientation::Horizontal);
    let tree = layout.root.clone();
    let (top_win, bottom_win) = (pane_window(&layout, top), pane_window(&layout, bottom));
    focus_pane_now(&core, &waiter, top);

    core.pane_op(PaneOp::ToggleDrawer);
    let layout = poll_layout(&core, &waiter, "the drawer to bind and be active", |l| {
        l.drawer
            .is_some_and(|d| l.active == Some(d) && l.pane(d).is_some_and(|p| p.grid.is_some()))
    });
    let drawer = layout
        .drawer
        .expect("poll_layout returned only once the drawer bound");
    let drawer_win = pane_window(&layout, drawer);
    let is_drawer = core
        .read_snapshot()
        .win_buffers
        .get(&drawer_win)
        .is_some_and(|b| b.is_drawer);
    assert!(
        layout.root == tree && !layout.leaves().contains(&drawer) && is_drawer,
        "the drawer {drawer} must bind outside the tree, which stays {tree:?}, to Neovim's \
         drawer window {drawer_win} (is_drawer {is_drawer}); the layout is {layout:?}"
    );

    let session = win_terminal(&core, drawer_win).expect("the drawer's window shows a session");
    core.terminal_key(session, term_ctrl(Key::Char('w')));
    core.terminal_key(session, term_key(Key::Char('k')));
    poll_until(
        &waiter,
        "<C-w>k in the drawer to make the top pane, the one stepped in from, active, and move \
         Neovim there",
        || {
            core.sync_panes();
            (core.pane_layout().active, core.read_snapshot().active_win)
        },
        |seen| *seen == (Some(top), Some(top_win)) || *seen == (Some(bottom), Some(bottom_win)),
    );
    let landed = core.pane_layout().active;
    assert_eq!(
        landed,
        Some(top),
        "<C-w>k in the drawer must go back to {top}, the pane the user stepped in from, not \
         {landed:?}: Some({bottom}) is the bottom-most pane, which ignores where the user came from"
    );

    focus_pane_now(&core, &waiter, bottom);
    core.send_input(ctrl(Key::Char('w')));
    core.send_input(ch('j'));
    poll_until(
        &waiter,
        "<C-w>j from the bottom pane to enter the drawer and move Neovim there",
        || {
            core.sync_panes();
            (core.pane_layout().active, core.read_snapshot().active_win)
        },
        |seen| *seen == (Some(drawer), Some(drawer_win)),
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// F4: Toggle Drawer from inside the drawer closes it, and the tree is unchanged.
#[test]
fn toggling_the_drawer_from_inside_closes_it() {
    common::pin_default_shell();
    let (core, waiter, _cwd, layout) = start_panes();
    let pane = layout.active.expect("an active first pane");

    core.pane_op(PaneOp::ToggleDrawer);
    let open = poll_layout(&core, &waiter, "the drawer to bind and be active", |l| {
        l.drawer.is_some() && l.active == l.drawer
    });
    let drawer_win = pane_window(&open, open.drawer.expect("a bound drawer"));

    core.pane_op(PaneOp::ToggleDrawer);
    let closed = poll_layout(
        &core,
        &waiter,
        "Toggle Drawer in the drawer to unbind it; a timeout means the drawer stays bound to a \
         window Neovim closed",
        |l| l.drawer.is_none(),
    );
    assert!(
        closed.root == Some(LayoutNode::Leaf(pane))
            && closed.pane_for_win(drawer_win).is_none()
            && closed.panes.len() == 1,
        "the drawer's close must leave the tree as it was, the lone pane {pane}, and no pane on \
         its window {drawer_win}; the layout is {closed:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// F5: the drawer's share starts at `DRAWER_SHARE`, follows a resize, refuses a share that is not
/// finite, and keeps the smallest pane once the area is known.
#[test]
fn the_drawer_share_follows_a_resize() {
    common::pin_default_shell();
    let (core, waiter, _cwd, _layout) = start_panes();
    core.pane_op(PaneOp::ToggleDrawer);
    let open = poll_layout(&core, &waiter, "the drawer to bind", |l| l.drawer.is_some());

    core.pane_op(PaneOp::ResizeDrawer(0.5));
    let half = core.pane_layout().drawer_share;
    core.pane_op(PaneOp::ResizeDrawer(f64::NAN));
    let after_nan = core.pane_layout().drawer_share;
    core.pane_op(PaneOp::SetArea { cols: 80, rows: 24 });
    core.pane_op(PaneOp::ResizeDrawer(0.01));
    let clamped = core.pane_layout().drawer_share;
    let shares = [open.drawer_share, half, after_nan, clamped];
    let want = [DRAWER_SHARE, 0.5, 0.5, 0.125];
    assert!(
        shares
            .iter()
            .zip(want)
            .all(|(got, want)| (got - want).abs() < EPS),
        "the drawer share must read {want:?}: the default, 0.5 after a resize, 0.5 still after \
         a NaN, and 3 of 24 rows after a resize to 0.01; read {shares:?}. A first resize that \
         reads the default means the resize did nothing; NaN means it was taken; 0.01 that the \
         smallest pane was not kept"
    );
    core.shutdown().expect("shutdown should be Ok");
}
