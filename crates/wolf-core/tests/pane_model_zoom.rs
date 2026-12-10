//! Integration tests of Zoom Pane in core's pane model against a real, hermetic Neovim: zoom,
//! and every unzoom path `specs/pane-model.md#zoom` lists, by an operation, a typed command, a
//! terminal pane's chord, Neovim's own focus move, a focus request and a placed file.
//!
//! Neovim's focus move also unzooms after most paths, so a path another rule also unzooms has a
//! case only its own rule decides: Neovim left on a window no pane holds or back on the zoomed
//! pane, or the layout read before Neovim moves.
//!
//! Most cases start from panes A | B with A active, zoomed by `PaneOp::ToggleZoom`
//! ([`zoomed_pair`]); the terminal cases zoom a terminal pane B instead
//! ([`zoomed_terminal_pair`]). Each path runs on a core of its own and asserts `zoomed` after
//! it. Sessions run `/bin/sh` ([`common::pin_default_shell`]).

mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::{
    ch, ctrl, ex_command, focus_pane_now, interactive_sh, open_session, pane_window, poll_layout,
    poll_until, run_line, split_by_op, start_panes, sync_settle, term_ctrl, term_key, win_terminal,
    window_file, FlushWaiter,
};
use wolf_core::{
    Key, PaneId, PaneLayout, PaneOp, SplitOrientation, TerminalId, TerminalTarget, WolfCore,
};

/// How long a change that must not happen is given to happen anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// Panes A | B of a fresh core, with A zoomed.
struct Zoomed {
    core: WolfCore,
    waiter: FlushWaiter,
    cwd: PathBuf,
    a: PaneId,
    b: PaneId,
}

/// Starts a core, splits its first pane A with B on the right, makes A active and Neovim's
/// current window, and zooms it.
fn zoomed_pair() -> Zoomed {
    common::pin_default_shell();
    let (core, waiter, cwd, layout) = start_panes();
    let a = layout.active.expect("an active first pane");
    let (b, _) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    focus_pane_now(&core, &waiter, a);
    core.pane_op(PaneOp::ToggleZoom);
    poll_layout(
        &core,
        &waiter,
        "premise: Zoom Pane to zoom the active pane A",
        |l| l.zoomed == Some(a),
    );
    Zoomed {
        core,
        waiter,
        cwd,
        a,
        b,
    }
}

/// Starts a core whose first pane A has a terminal pane B, running `/bin/sh`, on its right,
/// and zooms B with B active. Returns the panes and B's session.
fn zoomed_terminal_pair() -> (Zoomed, TerminalId) {
    common::pin_default_shell();
    let (core, waiter, cwd, layout) = start_panes();
    let a = layout.active.expect("an active first pane");
    let session = open_session(
        &core,
        TerminalTarget::Split {
            win: 0,
            orientation: SplitOrientation::Vertical,
        },
        interactive_sh(),
    );
    let layout = poll_layout(
        &core,
        &waiter,
        "the terminal split to bind as a second pane",
        |l| {
            l.leaves().len() == 2
                && l.panes
                    .iter()
                    .any(|p| p.id != a && win_terminal(&core, p.win) == Some(session))
        },
    );
    let b = *layout
        .leaves()
        .iter()
        .find(|&&p| p != a)
        .expect("a second leaf");
    focus_pane_now(&core, &waiter, b);
    core.pane_op(PaneOp::ToggleZoom);
    poll_layout(
        &core,
        &waiter,
        "premise: Zoom Pane to zoom the terminal pane B",
        |l| l.zoomed == Some(b),
    );
    (
        Zoomed {
            core,
            waiter,
            cwd,
            a,
            b,
        },
        session,
    )
}

/// Polls until the zoom is gone, naming `path` and what a timeout means.
fn wait_unzoomed(z: &Zoomed, path: &str) -> std::sync::Arc<PaneLayout> {
    poll_layout(
        &z.core,
        &z.waiter,
        &format!(
            "{path} to unzoom; a timeout with zoomed Some(..) means the pane area stays zoomed \
             while {path} shows or focuses a pane the zoom hides, or names a pane that closed"
        ),
        |l| l.zoomed.is_none(),
    )
}

/// Polls until the zoom is gone and `survivor` is the only leaf, naming `path` and what a timeout
/// means. The zoom can go while the closed pane is still bound, so the poll waits for both.
fn wait_closed_unzoomed(z: &Zoomed, path: &str, survivor: PaneId) -> std::sync::Arc<PaneLayout> {
    poll_layout(
        &z.core,
        &z.waiter,
        &format!(
            "{path} to close the zoomed pane and unzoom, leaving {survivor} alone; a timeout with \
             zoomed Some(..) means the pane area stays zoomed on a pane that closed, and one with \
             other leaves that the close did not take the zoomed pane alone"
        ),
        |l| l.zoomed.is_none() && l.leaves() == vec![survivor],
    )
}

/// Types `<C-w>` then `c` into Neovim.
fn chord(core: &WolfCore, c: char) {
    core.send_input(ctrl(Key::Char('w')));
    core.send_input(ch(c));
}

/// Z1: Zoom Pane zooms the active pane and puts Neovim on it, again unzooms, and does nothing
/// to a lone pane with no drawer.
#[test]
fn zoom_pane_zooms_the_active_pane_and_toggles_back() {
    let z = zoomed_pair();
    let a_win = pane_window(&z.core.pane_layout(), z.a);
    poll_until(
        &z.waiter,
        "Neovim's current window to be the zoomed pane's",
        || z.core.read_snapshot().active_win,
        |w| *w == Some(a_win),
    );
    z.core.pane_op(PaneOp::ToggleZoom);
    let again = z.core.pane_layout().zoomed;
    assert_eq!(
        again, None,
        "Zoom Pane while A is zoomed must unzoom, not leave {again:?}: Zoom Pane could not be \
         undone by Zoom Pane"
    );
    z.core.shutdown().expect("shutdown should be Ok");

    let (core, waiter, _cwd, layout) = start_panes();
    let lone = layout.active.expect("an active first pane");
    core.pane_op(PaneOp::ToggleZoom);
    let after = sync_settle(&core, &waiter, Duration::ZERO).zoomed;
    assert_eq!(
        after, None,
        "Zoom Pane on the lone pane {lone} with no drawer must do nothing, not zoom {after:?}: a \
         pane with nothing to hide reported zoomed"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// Z2: closing the zoomed pane unzooms, by Close Pane, a typed `:close`, a terminal pane's shell
/// exiting and a close from a floating window, which no pane holds, so no focus move unzooms;
/// closing a pane the zoom hides keeps the zoom.
#[test]
fn closing_the_zoomed_pane_unzooms() {
    let z = zoomed_pair();
    z.core.pane_op(PaneOp::Close);
    wait_closed_unzoomed(&z, "Close Pane on the zoomed pane A", z.b);
    z.core.shutdown().expect("shutdown should be Ok");

    let z = zoomed_pair();
    ex_command(&z.core, "close");
    wait_closed_unzoomed(&z, "a typed :close in the zoomed pane A", z.b);
    z.core.shutdown().expect("shutdown should be Ok");

    let (z, session) = zoomed_terminal_pair();
    run_line(&z.core, session, "exit");
    wait_closed_unzoomed(&z, "the zoomed terminal pane B's shell exiting", z.a);
    z.core.shutdown().expect("shutdown should be Ok");

    let (core, waiter, _cwd, layout) = start_panes();
    let a = layout.active.expect("an active first pane");
    let (b, _) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let (c, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let c_win = pane_window(&layout, c);
    focus_pane_now(&core, &waiter, a);
    core.pane_op(PaneOp::ToggleZoom);
    ex_command(
        &core,
        &format!("lua vim.api.nvim_win_close({c_win}, false)"),
    );
    let layout = poll_layout(&core, &waiter, "the hidden pane C to close", |l| {
        l.leaves() == vec![a, b]
    });
    assert_eq!(
        layout.zoomed,
        Some(a),
        "closing C, which the zoom on A hides, while B is still hidden must keep A zoomed, not \
         {:?}: any close unzooms",
        layout.zoomed
    );
    core.shutdown().expect("shutdown should be Ok");

    let z = zoomed_pair();
    let a_win = pane_window(&z.core.pane_layout(), z.a);
    ex_command(
        &z.core,
        &format!(
            "lua vim.api.nvim_open_win(vim.api.nvim_create_buf(false, true), true, {{ relative = \
             'editor', row = 1, col = 1, width = 10, height = 3 }}) \
             vim.api.nvim_win_close({a_win}, false)"
        ),
    );
    let layout = wait_closed_unzoomed(&z, "closing the zoomed pane A's window from a float", z.b);
    let current = z.core.read_snapshot().active_win;
    assert!(
        current.is_some_and(|w| layout.pane_for_win(w).is_none()),
        "premise: Neovim's current window must be the float, which no pane holds, so no focus \
         move decides the zoom; it is {current:?} in {layout:?}"
    );
    z.core.shutdown().expect("shutdown should be Ok");
}

/// Z3: a split unzooms, by Split Pane, a typed `<C-w>v`, a typed `:vsplit` and Preview in
/// Another Pane splitting for its preview.
#[test]
fn a_split_unzooms() {
    let z = zoomed_pair();
    z.core.pane_op(PaneOp::Split(SplitOrientation::Vertical));
    let layout = wait_unzoomed(&z, "Split Pane");
    assert_eq!(
        layout.leaves().len(),
        3,
        "Split Pane must add one pane: {layout:?}"
    );
    z.core.shutdown().expect("shutdown should be Ok");

    let z = zoomed_pair();
    chord(&z.core, 'v');
    let layout = wait_unzoomed(&z, "a typed <C-w>v");
    assert_eq!(
        layout.leaves().len(),
        3,
        "<C-w>v must add one pane: {layout:?}"
    );
    z.core.shutdown().expect("shutdown should be Ok");

    let z = zoomed_pair();
    ex_command(&z.core, "vsplit");
    let layout = wait_unzoomed(&z, "a typed :vsplit");
    assert_eq!(
        layout.leaves().len(),
        3,
        ":vsplit must add one pane: {layout:?}"
    );
    z.core.shutdown().expect("shutdown should be Ok");

    let z = zoomed_pair();
    let note = z.cwd.join("note.md");
    std::fs::write(&note, "# Note\n").expect("failed to write note.md");
    ex_command(&z.core, &format!("e {}", note.display()));
    let a_win = pane_window(&z.core.pane_layout(), z.a);
    poll_until(
        &z.waiter,
        "premise: the zoomed pane A to show note.md",
        || window_file(&z.core, a_win),
        |name| name.as_deref() == Some("note.md"),
    );
    let source = z.core.preview_in_other(0);
    assert_ne!(
        source, 0,
        "premise: Preview in Another Pane must preview note.md, a Markdown buffer"
    );
    let layout = wait_unzoomed(&z, "Preview in Another Pane's split");
    assert_eq!(
        layout.leaves().len(),
        3,
        "the preview must add one pane: {layout:?}"
    );
    z.core.shutdown().expect("shutdown should be Ok");
}

/// Z4: the drawer opening unzooms, by core's Toggle Terminal called directly, and also when
/// Neovim is back on the zoomed pane by the time the drawer binds, so no focus move unzooms.
#[test]
fn the_drawer_opening_unzooms() {
    let z = zoomed_pair();
    assert!(
        z.core.toggle_terminal(),
        "premise: toggle_terminal must start the drawer's shell"
    );
    let layout = wait_unzoomed(&z, "the drawer opening");
    assert!(
        layout.drawer.is_some(),
        "the drawer must be bound once it opened: {layout:?}"
    );
    z.core.shutdown().expect("shutdown should be Ok");

    let z = zoomed_pair();
    let a_win = pane_window(&z.core.pane_layout(), z.a);
    assert!(
        z.core.toggle_terminal(),
        "premise: toggle_terminal must start the drawer's shell"
    );
    z.core.focus_win(a_win);
    poll_until(
        &z.waiter,
        "premise: the drawer's window reported and its intent waiting, with Neovim back on A",
        || {
            let (drawer_shown, active_win) = {
                let snapshot = z.core.read_snapshot();
                let drawer_shown = snapshot.win_buffers.values().any(|b| b.is_drawer);
                (drawer_shown, snapshot.active_win)
            };
            (drawer_shown, z.core.has_pending_intents(), active_win)
        },
        |seen| *seen == (true, true, Some(a_win)),
    );
    let layout = poll_layout(&z.core, &z.waiter, "the drawer to bind", |l| {
        l.drawer.is_some()
    });
    assert_eq!(
        layout.zoomed, None,
        "the drawer opening must unzoom though Neovim was back on the zoomed pane A when it \
         bound; a zoom of Some(A) means only a focus move unzooms: {layout:?}"
    );
    z.core.shutdown().expect("shutdown should be Ok");
}

/// Z5: a focus move with a target unzooms and focuses it, by a typed `<C-w>l`, a typed
/// `<C-w>w` that Neovim performs itself, and a terminal pane's `<C-w>h`; a move with no target
/// keeps the zoom and the focus. The sync that resolves a typed `<C-w>l` unzooms before Neovim
/// reaches its target.
#[test]
fn a_focus_move_unzooms_unless_it_has_no_target() {
    for (keys, name) in [('l', "a typed <C-w>l"), ('w', "a typed <C-w>w")] {
        let z = zoomed_pair();
        let b_win = pane_window(&z.core.pane_layout(), z.b);
        chord(&z.core, keys);
        wait_unzoomed(&z, name);
        let active_win = poll_until(
            &z.waiter,
            &format!("Neovim to move to B's window after {name}"),
            || z.core.read_snapshot().active_win,
            |w| *w == Some(b_win),
        );
        let layout = poll_layout(
            &z.core,
            &z.waiter,
            &format!("B to be active after {name}"),
            |l| l.active == Some(z.b),
        );
        assert!(
            layout.zoomed.is_none() && active_win == Some(b_win),
            "{name} from zoomed A must unzoom and focus B: {layout:?}"
        );
        z.core.shutdown().expect("shutdown should be Ok");
    }

    let (z, session) = zoomed_terminal_pair();
    let a_win = pane_window(&z.core.pane_layout(), z.a);
    z.core.terminal_key(session, term_ctrl(Key::Char('w')));
    z.core.terminal_key(session, term_key(Key::Char('h')));
    wait_unzoomed(&z, "<C-w>h sent to the zoomed terminal pane B");
    poll_until(
        &z.waiter,
        "<C-w>h from terminal B to make A active and move Neovim there",
        || {
            z.core.sync_panes();
            (
                z.core.pane_layout().active,
                z.core.read_snapshot().active_win,
            )
        },
        |seen| *seen == (Some(z.a), Some(a_win)),
    );
    z.core.shutdown().expect("shutdown should be Ok");

    let z = zoomed_pair();
    chord(&z.core, 'h');
    let layout = sync_settle(&z.core, &z.waiter, NEGATIVE_SETTLE);
    assert_eq!(
        (layout.zoomed, layout.active),
        (Some(z.a), Some(z.a)),
        "<C-w>h from zoomed A, the leftmost pane, has no target, so A must stay zoomed and active; \
         a zoom of None means a chord at the edge unzooms though focus stays where it is"
    );
    z.core.shutdown().expect("shutdown should be Ok");

    let z = zoomed_pair();
    chord(&z.core, 'l');
    poll_until(
        &z.waiter,
        "premise: the typed <C-w>l's focus intent to wait for a sync",
        || z.core.has_pending_intents(),
        |pending| *pending,
    );
    z.core.sync_panes();
    let layout = z.core.pane_layout();
    assert_eq!(
        layout.active,
        Some(z.a),
        "premise: Neovim must still be on A when the sync that resolves <C-w>l reads it, since \
         that sync queues the move: {layout:?}"
    );
    assert_eq!(
        layout.zoomed, None,
        "the sync that resolves a typed <C-w>l from zoomed A must unzoom before Neovim reaches \
         B; a zoom of Some(A) means only Neovim's arrival unzooms: {layout:?}"
    );
    z.core.shutdown().expect("shutdown should be Ok");
}

/// Z6: Toggle Terminal unzooms when it returns, before the drawer it opens binds; with the
/// drawer zoomed, Toggle Terminal closes it and the close unzooms.
#[test]
fn toggle_terminal_unzooms_and_a_zoomed_drawer_closing_unzooms() {
    let z = zoomed_pair();
    z.core.pane_op(PaneOp::ToggleDrawer);
    let at_once = z.core.pane_layout().zoomed;
    assert_eq!(
        at_once, None,
        "Toggle Terminal over zoomed A must unzoom by the time it returns, before any sync, not \
         leave {at_once:?}"
    );
    let layout = wait_unzoomed(&z, "Toggle Terminal over zoomed A");
    let layout = if layout.drawer.is_some() && layout.active == layout.drawer {
        layout
    } else {
        poll_layout(
            &z.core,
            &z.waiter,
            "the drawer to bind and be active",
            |l| l.drawer.is_some() && l.active == l.drawer,
        )
    };
    let drawer = layout.drawer.expect("a bound drawer");

    z.core.pane_op(PaneOp::ToggleZoom);
    let zoomed = z.core.pane_layout().zoomed;
    assert_eq!(
        zoomed,
        Some(drawer),
        "premise: Zoom Pane with the drawer active must zoom the drawer, not {zoomed:?}"
    );
    z.core.pane_op(PaneOp::ToggleDrawer);
    let layout = poll_layout(
        &z.core,
        &z.waiter,
        "Toggle Terminal on the zoomed drawer to close it and the close to unzoom",
        |l| l.drawer.is_none() && l.zoomed.is_none(),
    );
    assert_eq!(
        layout.leaves(),
        vec![z.a, z.b],
        "the tree must be as it was: {layout:?}"
    );
    z.core.shutdown().expect("shutdown should be Ok");
}

/// Z8: Focus of a pane the zoom hides unzooms in the layout it publishes, the first after the
/// zoomed one, with that pane active before Neovim moves; Neovim's move to its window follows,
/// and every layout until then keeps it active and unzoomed.
#[test]
fn focus_of_a_hidden_pane_unzooms_at_once() {
    let z = zoomed_pair();
    let b_win = pane_window(&z.core.pane_layout(), z.b);
    let before = z.core.pane_layout();
    assert_eq!(
        (before.zoomed, before.active),
        (Some(z.a), Some(z.a)),
        "premise: A must be zoomed and active, with B hidden: {before:?}"
    );
    z.core.pane_op(PaneOp::Focus(z.b));
    let after = z.core.pane_layout();
    assert_eq!(
        (after.version, after.zoomed, after.active),
        (before.version + 1, None, Some(z.b)),
        "Focus of B, which the zoom on A hides, must publish one layout, unzoomed with B active, \
         not {after:?}: a zoom of Some(A) means B was published active while hidden"
    );
    let mut seen = Vec::new();
    poll_until(
        &z.waiter,
        &format!(
            "Neovim to move to B's window {b_win} after Focus of B; a timeout means Focus queued \
             no move"
        ),
        || {
            z.core.sync_panes();
            let layout = z.core.pane_layout();
            seen.push((layout.version, layout.zoomed, layout.active));
            z.core.read_snapshot().active_win
        },
        |w| *w == Some(b_win),
    );
    assert!(
        seen.iter()
            .all(|&(_, zoomed, active)| zoomed.is_none() && active == Some(z.b)),
        "every layout until Neovim reached B's window must keep B active and unzoomed, as \
         (version, zoomed, active): {seen:?}"
    );
    z.core.shutdown().expect("shutdown should be Ok");
}

/// Z9: Focus of the zoomed pane keeps the zoom, as a click on it sends.
#[test]
fn focus_of_the_zoomed_pane_keeps_the_zoom() {
    let z = zoomed_pair();
    z.core.pane_op(PaneOp::Focus(z.a));
    let at_once = z.core.pane_layout();
    assert_eq!(
        (at_once.zoomed, at_once.active),
        (Some(z.a), Some(z.a)),
        "Focus of the zoomed pane A must keep A zoomed and active, not {at_once:?}: a zoom of \
         None means every Focus unzooms, a click on the zoomed pane's own included"
    );
    let layout = sync_settle(&z.core, &z.waiter, NEGATIVE_SETTLE);
    assert_eq!(
        (layout.zoomed, layout.active),
        (Some(z.a), Some(z.a)),
        "A must stay zoomed and active through the syncs after Focus of A, not {layout:?}"
    );
    z.core.shutdown().expect("shutdown should be Ok");
}

/// Z7: a file placed from outside Wolf unzooms, so the pane it lands in shows.
#[test]
fn a_placed_file_unzooms() {
    let z = zoomed_pair();
    let path = z.cwd.join("placed.md");
    std::fs::write(&path, "# Placed\n").expect("failed to write placed.md");
    z.core.place_file(path, None, None);
    wait_unzoomed(&z, "a file placed from outside Wolf");
    z.core.shutdown().expect("shutdown should be Ok");
}
