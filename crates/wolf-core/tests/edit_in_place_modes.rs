//! Integration tests of the mode an edit pane takes, by `specs/pane-model.md#edit-in-place`,
//! against a real, hermetic Neovim: the first pane, a split of an in-place and of a plain pane, a
//! preview made an edit pane by Edit and by Edit in Another Pane into a preview and into a split,
//! a placed file's whole-tab split, another file in an edit pane, a terminal pane whose shell
//! exits, a pane bound after a Neovim restart, the modes a session client reads, and a
//! `wolf.sqlite` that holds the `settings` table an older Wolf made.
//!
//! Edit in Another Pane from a pane in place, E12 to E14c: alone in its tab, where it splits;
//! into a preview, a plain pane and a pane in place, with the cursor carried; and its refusal from
//! a plain pane, a terminal pane and the drawer. E15 runs Preview in Another Pane from a pane in
//! place, and E16 Edit in Another Pane from a preview into a pane in place.
//!
//! A pane that becomes an edit pane with no split or restore to give it a mode is plain. So a case
//! that expects a plain pane first turns the pane it comes from in place by [`turn_in_place`], and
//! a pane that kept or inherited the wrong mode shows `InPlace`.
//!
//! A case whose assertions hold for any client takes any `CoreApi` and runs twice: `<name>` on a
//! `WolfCore` in process, and `<name>_through_server` on a `SessionClient` through a session
//! server. E9, E10 and E11 run once, each doc saying why.
//!
//! ## Premises about the components
//!
//! - `edit_in_other` on a preview pane with no other pane splits, leaves the preview in the new
//!   window and binds the source into the window it ran from, as `runtime/nvim/init.lua`'s
//!   `wolf_edit_in_other` says. E5 reads both panes after it.
//! - A shell exiting in its tabpage's last window leaves the window open on an empty buffer, as
//!   `terminal_lifecycle.rs` measures, so E8's pane stays bound to that window.
//! - A vertical split puts the new pane after the pane it split, on its right, as
//!   `crates/wolf-ffi/tests/other_pane.rs` measures, so E12's and E15's new pane is the second
//!   leaf.
//! - Binding a buffer into a window that already shows it leaves the window's cursor where it
//!   was, so E13b's and E13c's target has its own cursor until the command carries one there.
//!   Each case reads both cursors before the command and asserts, as a premise, that they differ.

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{
    edit_in, ex_command, first_pane, hermetic_state_dir, in_previews, interactive_sh, open_session,
    pane_edit_mode, pane_window, poll_layout, poll_until, probe_values, self_sigkill, sh_script,
    split_by_op, start_panes, start_served_panes, sync_settle, term_key, turn_in_place, turn_plain,
    wait_edit_mode, wait_for_text, win_terminal, window_file, FlushWaiter, Panes,
};
use wolf_core::{
    CoreApi, EditMode, Key, Liveness, OtherSide, PaneId, PaneLayout, SplitOrientation,
    TerminalTarget,
};

/// How long a mode that must not change is given to change anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// How long the pane model is given, as a front-end's wakes would give it, to find a pane what
/// the snapshot already shows it.
const FOUND_SETTLE: Duration = Duration::from_millis(500);

/// The Markdown file a case opens before it previews.
const DOC: &str = "doc.md";

/// Writes [`DOC`] into `cwd`, edits it in Neovim's current window and waits until `win` shows it.
fn edit_doc<C: CoreApi>(core: &C, waiter: &FlushWaiter, cwd: &Path, win: i64) {
    std::fs::write(cwd.join(DOC), "# Doc\n\nA paragraph.\n").expect("failed to write doc.md");
    ex_command(core, &format!("e {DOC}"));
    poll_until(
        waiter,
        &format!("premise: window {win} to show {DOC}"),
        || window_file(core, win),
        |file| file.as_deref() == Some(DOC),
    );
}

/// Polls until `pane`'s window `win` shows a preview and the pane has no mode.
fn wait_previewing<C: CoreApi>(core: &C, waiter: &FlushWaiter, pane: PaneId, win: i64) {
    poll_layout(
        core,
        waiter,
        &format!("pane {pane} to show a preview in window {win} with no mode"),
        |l| in_previews(core, win) && pane_edit_mode(l, pane).is_none(),
    );
}

/// The cursor of each of `wins` as `nvim_win_get_cursor` answers it, `<line>,<col>`, read through
/// one probe in `cwd` that runs behind every key sent before it.
fn cursors<C: CoreApi>(core: &C, cwd: &Path, wins: &[i64]) -> Vec<String> {
    let exprs: Vec<String> = wins
        .iter()
        .map(|win| format!("join(nvim_win_get_cursor({win}), ',')"))
        .collect();
    let exprs: Vec<&str> = exprs.iter().map(String::as_str).collect();
    probe_values(core, &exprs, &cwd.join("cursors.txt"))
}

/// The leaf of the two-leaf `layout` that is not `pane`. Panics naming the layout when it does
/// not hold two leaves, `pane` among them.
fn other_leaf(layout: &PaneLayout, pane: PaneId) -> PaneId {
    let leaves = layout.leaves();
    assert!(
        leaves.len() == 2 && leaves.contains(&pane),
        "premise: the layout holds two leaves, pane {pane} among them; it holds {leaves:?}"
    );
    *leaves
        .iter()
        .find(|&&p| p != pane)
        .expect("two leaves hold one other than pane")
}

/// How many windows the snapshot's `win_buffers` reports.
fn window_count<C: CoreApi>(core: &C) -> usize {
    core.read_snapshot().win_buffers.len()
}

/// Edits [`DOC`] in the first pane of a fresh core from `start` and turns the pane in place.
/// Returns the core, its waiter, the cwd, the pane and its window.
fn doc_in_place<C: CoreApi>(start: fn() -> Panes<C>) -> (C, FlushWaiter, PathBuf, PaneId, i64) {
    let (core, waiter, cwd, layout) = start();
    let pane = first_pane(&layout);
    let win = pane_window(&layout, pane);
    edit_doc(&core, &waiter, &cwd, win);
    turn_in_place(&core, &waiter, pane, "P1");
    (core, waiter, cwd, pane, win)
}

/// Splits the active pane `p1` with `PaneOp::Split`, polls until the split P2 has a mode, and
/// asserts, as a premise, that it took `mode`. Returns P2 and its window.
fn split_with_mode<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    p1: PaneId,
    mode: EditMode,
) -> (PaneId, i64) {
    let (p2, _) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let (p2_mode, layout) = wait_edit_mode(core, waiter, p2, "P2, the split");
    assert_eq!(
        p2_mode, mode,
        "premise: the split P2 of pane {p1} takes {mode:?}, as E2a and E2b measure; it took \
         {p2_mode:?}"
    );
    (p2, pane_window(&layout, p2))
}

/// E1: the first pane is plain.
#[test]
fn the_first_pane_is_plain() {
    the_first_pane_is_plain_case(start_panes);
}

/// E1 through a session server.
#[test]
fn the_first_pane_is_plain_through_server() {
    the_first_pane_is_plain_case(start_served_panes);
}

/// E1's body, on a core from `start`.
fn the_first_pane_is_plain_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, _cwd, layout) = start();
    let first = first_pane(&layout);
    let (mode, _) = wait_edit_mode(&core, &waiter, first, "the first pane");
    assert_eq!(
        mode,
        EditMode::Plain,
        "a tab's first pane must be Plain; it took {mode:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E2a: a split of an in-place pane is in place.
#[test]
fn a_split_of_an_in_place_pane_stays_in_place() {
    a_split_of_an_in_place_pane_case(start_panes);
}

/// E2a through a session server.
#[test]
fn a_split_of_an_in_place_pane_stays_in_place_through_server() {
    a_split_of_an_in_place_pane_case(start_served_panes);
}

/// E2a's body, on a core from `start`. A Plain split took the mode a new pane takes rather than
/// the mode of the pane it split.
fn a_split_of_an_in_place_pane_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, _cwd, layout) = start();
    let first = first_pane(&layout);
    turn_in_place(&core, &waiter, first, "the first pane");

    let (second, _) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let (split_mode, layout) = wait_edit_mode(&core, &waiter, second, "the split");
    let first_mode = pane_edit_mode(&layout, first);
    assert_eq!(
        (split_mode, first_mode),
        (EditMode::InPlace, Some(EditMode::InPlace)),
        "a split of the in-place pane {first} must be InPlace, and {first} must stay InPlace; the \
         split is {split_mode:?} and {first} is {first_mode:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E2b: a typed `:new` from a plain pane gives a plain pane.
#[test]
fn a_new_window_from_a_plain_pane_stays_plain() {
    a_new_window_from_a_plain_pane_case(start_panes);
}

/// E2b through a session server.
#[test]
fn a_new_window_from_a_plain_pane_stays_plain_through_server() {
    a_new_window_from_a_plain_pane_case(start_served_panes);
}

/// E2b's body, on a core from `start`. An InPlace pane took another mode than that of the pane it
/// split.
fn a_new_window_from_a_plain_pane_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, _cwd, layout) = start();
    let first = first_pane(&layout);
    let (mode, _) = wait_edit_mode(&core, &waiter, first, "the first pane");
    assert_eq!(mode, EditMode::Plain, "premise: the first pane is Plain");

    ex_command(&core, "new");
    let layout = poll_layout(
        &core,
        &waiter,
        "a typed :new to bind a new active pane with a mode",
        |l| {
            l.active.is_some_and(|a| {
                a != first && l.leaves().contains(&a) && pane_edit_mode(l, a).is_some()
            })
        },
    );
    let new = layout
        .active
        .expect("poll_layout returned only with a new active pane");
    let new_mode = pane_edit_mode(&layout, new);
    assert_eq!(
        new_mode,
        Some(EditMode::Plain),
        "the window :new makes from the plain pane {first} must be Plain; it is {new_mode:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E3: Edit on a preview pane that edited in place before it previewed makes a plain edit pane.
#[test]
fn edit_on_a_preview_makes_a_plain_pane() {
    edit_on_a_preview_case(start_panes);
}

/// E3 through a session server.
#[test]
fn edit_on_a_preview_makes_a_plain_pane_through_server() {
    edit_on_a_preview_case(start_served_panes);
}

/// E3's body: the pane is turned in place, previews, and is edited. A timeout while it previews,
/// with its window in the snapshot's previews, means a preview pane keeps a mode; InPlace after
/// the edit, that it was kept through the preview.
fn edit_on_a_preview_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, cwd, layout) = start();
    let first = first_pane(&layout);
    let win = pane_window(&layout, first);
    turn_in_place(&core, &waiter, first, "the first pane");
    edit_doc(&core, &waiter, &cwd, win);

    let preview = core.open_preview();
    assert!(
        preview > 0,
        "premise: open_preview on {DOC} previews it, but it answered {preview}"
    );
    wait_previewing(&core, &waiter, first, win);
    let source = core.edit_source();
    assert!(
        source > 0,
        "premise: edit_source on the preview edits {DOC}, but it answered {source}"
    );
    let (edited, _) = wait_edit_mode(&core, &waiter, first, "the pane Edit made an edit pane");
    assert_eq!(
        edited,
        EditMode::Plain,
        "the preview pane Edit made an edit pane must be Plain; it is {edited:?}, and it was \
         InPlace before the preview"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E4: Edit in Another Pane into a preview pane makes it a plain edit pane.
#[test]
fn edit_in_another_pane_into_a_preview_makes_it_plain() {
    edit_in_another_pane_into_a_preview_case(start_panes);
}

/// E4 through a session server.
#[test]
fn edit_in_another_pane_into_a_preview_makes_it_plain_through_server() {
    edit_in_another_pane_into_a_preview_case(start_served_panes);
}

/// E4's body: E is turned in place and previews into a split N; E then previews in place, and
/// Edit in Another Pane binds the source into N. N InPlace kept the mode it inherited from E's
/// split, or took one while its window showed E's buffer.
fn edit_in_another_pane_into_a_preview_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, cwd, layout) = start();
    let e = first_pane(&layout);
    let e_win = pane_window(&layout, e);
    turn_in_place(&core, &waiter, e, "E");
    edit_doc(&core, &waiter, &cwd, e_win);

    let previewed = core.preview_in_other(0);
    assert!(
        previewed > 0,
        "premise: preview_in_other(0) previews {DOC}, but it answered 0"
    );
    let layout = poll_layout(
        &core,
        &waiter,
        "premise: a second pane to show the preview with no mode, E still active",
        |l| {
            l.leaves().len() == 2
                && l.active == Some(e)
                && l.leaves().iter().any(|&p| {
                    p != e
                        && pane_edit_mode(l, p).is_none()
                        && l.pane(p).is_some_and(|b| in_previews(&core, b.win))
                })
        },
    );
    let n = *layout
        .leaves()
        .iter()
        .find(|&&p| p != e)
        .expect("poll_layout returned only with a second leaf");
    let n_win = pane_window(&layout, n);

    let preview = core.open_preview();
    assert!(
        preview > 0,
        "premise: open_preview on E previews {DOC}, but it answered {preview}"
    );
    poll_layout(
        &core,
        &waiter,
        "premise: E's window to show the preview",
        |_| in_previews(&core, e_win),
    );

    let bound = core.edit_in_other(n_win);
    assert!(
        bound > 0,
        "premise: edit_in_other into N's window {n_win} answered 0"
    );
    let (n_mode, layout) =
        wait_edit_mode(&core, &waiter, n, "N, which Edit in Another Pane edits in");
    let e_mode = pane_edit_mode(&layout, e);
    assert_eq!(
        (n_mode, e_mode),
        (EditMode::Plain, None),
        "the preview pane N that Edit in Another Pane made an edit pane must be Plain, and E, \
         still a preview, must have no mode; N is {n_mode:?} and E {e_mode:?}, and E was InPlace \
         before it split"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E5: Edit in Another Pane into a split edits in the pane it ran from, which is plain; the split
/// keeps the preview and has no mode.
#[test]
fn edit_in_another_pane_into_a_split_leaves_the_pane_it_ran_from_plain() {
    edit_in_another_pane_into_a_split_case(start_panes);
}

/// E5 through a session server.
#[test]
fn edit_in_another_pane_into_a_split_leaves_the_pane_it_ran_from_plain_through_server() {
    edit_in_another_pane_into_a_split_case(start_served_panes);
}

/// E5's body: E is turned in place and previews in place; Edit in Another Pane splits. A timeout
/// while E previews, with its window in the snapshot's previews, means a preview pane keeps a
/// mode.
fn edit_in_another_pane_into_a_split_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, cwd, layout) = start();
    let e = first_pane(&layout);
    let e_win = pane_window(&layout, e);
    turn_in_place(&core, &waiter, e, "E");
    edit_doc(&core, &waiter, &cwd, e_win);

    let preview = core.open_preview();
    assert!(
        preview > 0,
        "premise: open_preview on {DOC} previews it, but it answered {preview}"
    );
    wait_previewing(&core, &waiter, e, e_win);

    let bound = core.edit_in_other(0);
    assert!(
        bound > 0,
        "premise: edit_in_other(0) on the preview answered 0"
    );
    let layout = poll_layout(
        &core,
        &waiter,
        "the split to show the preview and E, which now edits, to have a mode",
        |l| {
            l.leaves().len() == 2
                && pane_edit_mode(l, e).is_some()
                && l.leaves()
                    .iter()
                    .any(|&p| p != e && l.pane(p).is_some_and(|b| in_previews(&core, b.win)))
        },
    );
    let n = *layout
        .leaves()
        .iter()
        .find(|&&p| p != e)
        .expect("poll_layout returned only with a second leaf");
    let (e_mode, n_mode) = (pane_edit_mode(&layout, e), pane_edit_mode(&layout, n));
    assert_eq!(
        (e_mode, n_mode),
        (Some(EditMode::Plain), None),
        "E, the preview pane Edit in Another Pane made an edit pane, must be Plain, and the split \
         N, showing the preview, must have no mode; E is {e_mode:?} and N {n_mode:?}, and E was \
         InPlace before the preview"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E6: the whole-tab split a file placed beside only a terminal makes is plain.
#[test]
fn the_whole_tab_split_is_plain() {
    the_whole_tab_split_case(start_panes);
}

/// E6 through a session server.
#[test]
fn the_whole_tab_split_is_plain_through_server() {
    the_whole_tab_split_case(start_served_panes);
}

/// E6's body: the only pane, turned in place, shows a terminal; a file is placed. InPlace means
/// the split took the mode the pane had before its terminal.
fn the_whole_tab_split_case<C: CoreApi>(start: fn() -> Panes<C>) {
    common::pin_default_shell();
    let (core, waiter, cwd, layout) = start();
    let first = first_pane(&layout);
    let first_win = pane_window(&layout, first);
    turn_in_place(&core, &waiter, first, "the only pane");
    let session = open_session(&core, TerminalTarget::Window(0), interactive_sh());
    poll_layout(
        &core,
        &waiter,
        "the only pane to show the session with no mode",
        |l| win_terminal(&core, first_win) == Some(session) && pane_edit_mode(l, first).is_none(),
    );
    std::fs::write(cwd.join("d.md"), "# d\n").expect("failed to write d.md");

    core.place_file(cwd.join("d.md"), None, None);
    let layout = poll_layout(
        &core,
        &waiter,
        "d.md to show in a new pane left of the terminal pane, with a mode",
        |l| {
            let leaves = l.leaves();
            leaves.len() == 2
                && leaves[1] == first
                && pane_edit_mode(l, leaves[0]).is_some()
                && l.pane(leaves[0])
                    .is_some_and(|b| window_file(&core, b.win).as_deref() == Some("d.md"))
        },
    );
    let new = layout.leaves()[0];
    let new_mode = pane_edit_mode(&layout, new);
    assert_eq!(
        new_mode,
        Some(EditMode::Plain),
        "the whole-tab split a placed file makes must be Plain; it is {new_mode:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E7i: an in-place pane stays in place as it opens another Markdown file and a file that is not
/// Markdown.
#[test]
fn another_file_keeps_an_in_place_pane_in_place() {
    another_file_keeps_the_mode_case(start_panes);
}

/// E7i through a session server.
#[test]
fn another_file_keeps_an_in_place_pane_in_place_through_server() {
    another_file_keeps_the_mode_case(start_served_panes);
}

/// E7i's body: the pane is turned in place, then opens each file. `None` after a file means the
/// file made the pane no edit pane; Plain, that it took the mode of a new pane again.
fn another_file_keeps_the_mode_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, cwd, layout) = start();
    let first = first_pane(&layout);
    let win = pane_window(&layout, first);
    turn_in_place(&core, &waiter, first, "the first pane");
    std::fs::write(cwd.join("other.md"), "# Other\n").expect("failed to write other.md");
    std::fs::write(cwd.join("notes.txt"), "plain notes\n").expect("failed to write notes.txt");

    for name in ["other.md", "notes.txt"] {
        ex_command(&core, &format!("e {name}"));
        poll_until(
            &waiter,
            &format!("premise: window {win} to show {name}"),
            || window_file(&core, win),
            |file| file.as_deref() == Some(name),
        );
        let layout = sync_settle(&core, &waiter, NEGATIVE_SETTLE);
        let after = pane_edit_mode(&layout, first);
        assert_eq!(
            after,
            Some(EditMode::InPlace),
            "the pane must stay InPlace as it opens {name}; it is {after:?}"
        );
    }
    core.shutdown().expect("shutdown should be Ok");
}

/// E8: a terminal pane whose shell exits, leaving its window on an empty buffer, is plain.
#[test]
fn a_terminal_pane_whose_shell_exits_is_plain() {
    a_terminal_pane_whose_shell_exits_case(start_panes);
}

/// E8 through a session server.
#[test]
fn a_terminal_pane_whose_shell_exits_is_plain_through_server() {
    a_terminal_pane_whose_shell_exits_case(start_served_panes);
}

/// E8's body: an in-place pane shows a shell, which exits. A timeout while the session shows,
/// with the pane's window on it, means a terminal pane keeps a mode; InPlace after the exit, that
/// the pane kept its mode through the terminal.
fn a_terminal_pane_whose_shell_exits_case<C: CoreApi>(start: fn() -> Panes<C>) {
    common::pin_default_shell();
    let (core, waiter, _cwd, layout) = start();
    let first = first_pane(&layout);
    let win = pane_window(&layout, first);
    turn_in_place(&core, &waiter, first, "the first pane");

    let id = open_session(
        &core,
        TerminalTarget::Window(0),
        sh_script("stty -echo; printf ready; read x; exit 0"),
    );
    wait_for_text(&core, &waiter, id, "ready");
    poll_layout(
        &core,
        &waiter,
        "the pane to show the session with no mode",
        |l| win_terminal(&core, win) == Some(id) && pane_edit_mode(l, first).is_none(),
    );

    core.terminal_key(id, term_key(Key::Enter));
    let layout = poll_layout(
        &core,
        &waiter,
        "the shell to exit, leaving the pane's window on a buffer with no terminal, and the pane \
         to have a mode",
        |l| {
            let shows_buffer = core
                .read_snapshot()
                .win_buffers
                .get(&win)
                .is_some_and(|b| b.terminal.is_none());
            shows_buffer
                && l.pane(first).is_some_and(|p| p.win == win)
                && pane_edit_mode(l, first).is_some()
        },
    );
    let after = pane_edit_mode(&layout, first);
    assert_eq!(
        after,
        Some(EditMode::Plain),
        "the terminal pane whose window comes to show a buffer must be Plain; it is {after:?}, \
         and it was InPlace before the terminal"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E9: after a Neovim restart, the pane that binds is plain, not in the mode of the in-place pane
/// before it. In process alone: no case measures a Neovim restart through a server's client.
#[test]
fn a_pane_bound_after_a_restart_is_plain() {
    let (core, waiter, _cwd, layout) = start_panes();
    let first = first_pane(&layout);
    turn_in_place(&core, &waiter, first, "the first pane");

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
    let layout = poll_layout(
        &core,
        &waiter,
        "a pane of the restarted Neovim to be active with a mode",
        |l| {
            l.active
                .is_some_and(|a| a != first && pane_edit_mode(l, a).is_some())
        },
    );
    let pane = layout
        .active
        .expect("poll_layout returned only with an active pane");
    let after = pane_edit_mode(&layout, pane);
    assert_eq!(
        after,
        Some(EditMode::Plain),
        "the pane bound after the restart must be Plain; it is {after:?}, and the pane before \
         the restart was InPlace"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E10: a session client reads each pane's mode from the state it takes: the first pane's, which
/// Edit in Place turned in place, and none for a preview beside it. Through a server alone, since
/// the client is its subject. A timeout on the first pane's mode means the session state carries
/// no mode.
#[test]
fn a_client_reads_each_panes_mode_from_its_state() {
    let (client, waiter, cwd, layout) = start_served_panes();
    let first = first_pane(&layout);
    let win = pane_window(&layout, first);
    let layout = turn_in_place(&client, &waiter, first, "the first pane");
    let mode = pane_edit_mode(&layout, first);
    assert_eq!(
        mode,
        Some(EditMode::InPlace),
        "the client must read the first pane InPlace after Edit in Place; it read {mode:?}"
    );
    edit_doc(&client, &waiter, &cwd, win);

    let previewed = client.preview_in_other(0);
    assert!(
        previewed > 0,
        "premise: preview_in_other(0) previews {DOC}, but it answered 0"
    );
    let layout = poll_layout(
        &client,
        &waiter,
        "the client's layout to show a second pane on the preview with no mode",
        |l| {
            l.leaves().len() == 2
                && l.leaves().iter().any(|&p| {
                    p != first
                        && pane_edit_mode(l, p).is_none()
                        && l.pane(p).is_some_and(|b| in_previews(&client, b.win))
                })
        },
    );
    let after = pane_edit_mode(&layout, first);
    assert_eq!(
        after,
        Some(EditMode::InPlace),
        "beside the preview, the client must still read the first pane InPlace; it read {after:?}"
    );
    client.shutdown().expect("shutdown should be Ok");
}

/// E12: Edit in Another Pane from a lone pane in place splits: the pane it ran from edits plain on
/// the left with the focus, and the split on its right edits in place.
#[test]
fn edit_in_another_pane_from_a_lone_pane_in_place_splits() {
    edit_in_another_pane_from_a_lone_pane_in_place_case(start_panes);
}

/// E12 through a session server.
#[test]
fn edit_in_another_pane_from_a_lone_pane_in_place_splits_through_server() {
    edit_in_another_pane_from_a_lone_pane_in_place_case(start_served_panes);
}

/// E12's body. It reads the first layout with two leaves it polls, so P1 `InPlace` there means
/// a layout held the pane in place beside its split, and the split P2 `Plain` means it took P1's
/// mode after P1 turned plain.
fn edit_in_another_pane_from_a_lone_pane_in_place_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, _cwd, p1, p1_win) = doc_in_place(start);
    let target = core.other_pane_window(OtherSide::Left);
    assert_eq!(
        target,
        Some(0),
        "premise: the lone pane asks for a split, other_pane_window answering Some(0); it answered \
         {target:?}"
    );

    let bound = core.edit_in_other(0);
    assert!(
        bound > 0,
        "Edit in Another Pane from the lone pane in place must edit {DOC} and answer its buffer; \
         it answered {bound}, and 0 means it was refused from a pane in place"
    );
    let layout = poll_layout(&core, &waiter, "the first layout with two leaves", |l| {
        l.leaves().len() == 2
    });
    let leaves = layout.leaves();
    let p1_mode = pane_edit_mode(&layout, p1);
    assert_eq!(
        (leaves[0], p1_mode),
        (p1, Some(EditMode::Plain)),
        "on the first layout with two leaves, {leaves:?}, P1 {p1}, the pane the command ran from, \
         must be the first leaf, on the left, and Plain; its mode is {p1_mode:?}"
    );
    let p2 = leaves[1];
    let (p2_mode, layout) = wait_edit_mode(&core, &waiter, p2, "P2, the split");
    let p2_win = pane_window(&layout, p2);
    let seen = (
        p2_mode,
        layout.active,
        window_file(&core, p1_win),
        window_file(&core, p2_win),
    );
    assert_eq!(
        seen,
        (
            EditMode::InPlace,
            Some(p1),
            Some(DOC.to_owned()),
            Some(DOC.to_owned())
        ),
        "after the split, P2 {p2} on the right must edit in place, P1 {p1} on the left must be \
         active, and both windows ({p1_win}, {p2_win}) must show {DOC}; read (P2's mode, the \
         active pane, P1's file, P2's file)"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E13a: Edit in Another Pane from a pane in place into a preview beside it edits the document
/// there, plain and active, and the pane it ran from stays in place.
#[test]
fn edit_in_another_pane_from_a_pane_in_place_into_a_preview_makes_it_plain() {
    edit_in_another_pane_from_in_place_into_a_preview_case(start_panes);
}

/// E13a through a session server.
#[test]
fn edit_in_another_pane_from_a_pane_in_place_into_a_preview_makes_it_plain_through_server() {
    edit_in_another_pane_from_in_place_into_a_preview_case(start_served_panes);
}

/// E13a's body: P1, in place on [`DOC`], previews into a split P2, then runs Edit in Another
/// Pane, whose target by the wrap is P2. P2 still previewing means the document was bound
/// elsewhere.
///
/// A split holds the mode of the pane it split until the model first finds its window, so the
/// case gives the model [`FOUND_SETTLE`] to find P2 a preview, as a front-end's wakes would,
/// before the command. Measured: with no settle, P2 took `InPlace` in some runs of both twins.
fn edit_in_another_pane_from_in_place_into_a_preview_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, _cwd, p1, p1_win) = doc_in_place(start);
    let previewed = core.preview_in_other(0);
    assert!(
        previewed > 0,
        "premise: preview_in_other(0) previews {DOC}, but it answered {previewed}"
    );
    let layout = poll_layout(
        &core,
        &waiter,
        "premise: a second pane to preview with no mode, P1 still active",
        |l| {
            l.leaves().len() == 2
                && l.active == Some(p1)
                && l.leaves().iter().any(|&p| {
                    p != p1
                        && pane_edit_mode(l, p).is_none()
                        && l.pane(p).is_some_and(|b| in_previews(&core, b.win))
                })
        },
    );
    let p2 = other_leaf(&layout, p1);
    let p2_win = pane_window(&layout, p2);
    let layout = sync_settle(&core, &waiter, FOUND_SETTLE);
    let found = (in_previews(&core, p2_win), pane_edit_mode(&layout, p2));
    assert_eq!(
        found,
        (true, None),
        "premise: P2 {p2} still previews with no mode after the settle; read (P2 previewing, P2's \
         mode)"
    );
    let target = core.other_pane_window(OtherSide::Left);
    assert_eq!(
        target,
        Some(p2_win),
        "premise: from P1, the left leaf, other_pane_window(Left) wraps to the preview P2's window \
         {p2_win}; it answered {target:?}"
    );

    let bound = core.edit_in_other(p2_win);
    assert!(
        bound > 0,
        "Edit in Another Pane from the pane in place into the preview must answer the buffer it \
         bound; it answered {bound}, and 0 means it was refused from a pane in place"
    );
    let layout = poll_layout(&core, &waiter, "P2 to be active", |l| l.active == Some(p2));
    let layout = if pane_edit_mode(&layout, p2).is_some() {
        layout
    } else {
        sync_settle(&core, &waiter, NEGATIVE_SETTLE)
    };
    let p2_mode = pane_edit_mode(&layout, p2);
    let seen = (
        p2_mode,
        layout.active,
        window_file(&core, p2_win),
        pane_edit_mode(&layout, p1),
        window_file(&core, p1_win),
        layout.leaves().len(),
    );
    assert_eq!(
        seen,
        (
            Some(EditMode::Plain),
            Some(p2),
            Some(DOC.to_owned()),
            Some(EditMode::InPlace),
            Some(DOC.to_owned()),
            2
        ),
        "the preview P2 must come to edit {DOC} plain and active, and P1 {p1} to stay in place on \
         {DOC}, in two leaves; read (P2's mode, the active pane, P2's file, P1's mode, P1's file, \
         the leaf count). P2 with no mode means it still previews"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E13b: Edit in Another Pane from a pane in place into a plain pane beside it carries the cursor
/// there and focuses it, and the pane it ran from stays in place.
#[test]
fn edit_in_another_pane_from_a_pane_in_place_into_a_plain_pane_carries_the_cursor() {
    edit_in_another_pane_into_an_edit_pane_case(start_panes, EditMode::Plain);
}

/// E13b through a session server.
#[test]
fn edit_in_another_pane_from_a_pane_in_place_into_a_plain_pane_carries_the_cursor_through_server() {
    edit_in_another_pane_into_an_edit_pane_case(start_served_panes, EditMode::Plain);
}

/// E13c: Edit in Another Pane from a pane in place into another pane in place makes it plain,
/// carries the cursor there and focuses it.
#[test]
fn edit_in_another_pane_from_a_pane_in_place_into_a_pane_in_place_makes_it_plain() {
    edit_in_another_pane_into_an_edit_pane_case(start_panes, EditMode::InPlace);
}

/// E13c through a session server.
#[test]
fn edit_in_another_pane_from_a_pane_in_place_into_a_pane_in_place_makes_it_plain_through_server() {
    edit_in_another_pane_into_an_edit_pane_case(start_served_panes, EditMode::InPlace);
}

/// E13b's and E13c's body: P1 on [`DOC`] in `target_mode` is split into P2, which is turned in
/// place where it did not inherit the mode, moves its cursor and runs Edit in Another Pane into
/// P1. P1's cursor still its own means none was carried; P1 `InPlace`, that it kept its mode.
fn edit_in_another_pane_into_an_edit_pane_case<C: CoreApi>(
    start: fn() -> Panes<C>,
    target_mode: EditMode,
) {
    let (core, waiter, cwd, layout) = start();
    let p1 = first_pane(&layout);
    let p1_win = pane_window(&layout, p1);
    edit_doc(&core, &waiter, &cwd, p1_win);
    if target_mode == EditMode::InPlace {
        turn_in_place(&core, &waiter, p1, "P1");
    }
    let (p2, p2_win) = split_with_mode(&core, &waiter, p1, target_mode);
    if target_mode == EditMode::Plain {
        turn_in_place(&core, &waiter, p2, "P2");
    }
    ex_command(&core, "call cursor(3, 3)");
    let before = cursors(&core, &cwd, &[p1_win, p2_win]);
    assert_ne!(
        before[0], before[1],
        "premise: P2's cursor moved off P1's, or no carried cursor can be told from P1's own; \
         read (P1's, P2's) {before:?}"
    );
    let target = core.other_pane_window(OtherSide::Left);
    assert_eq!(
        target,
        Some(p1_win),
        "premise: from P2, other_pane_window(Left) answers P1's window {p1_win}; it answered \
         {target:?}"
    );

    let bound = core.edit_in_other(p1_win);
    assert!(
        bound > 0,
        "Edit in Another Pane from the pane in place into P1 must answer the buffer it bound; it \
         answered {bound}, and 0 means it was refused from a pane in place"
    );
    let layout = poll_layout(&core, &waiter, "P1 to be active", |l| l.active == Some(p1));
    let after = cursors(&core, &cwd, &[p1_win]);
    let seen = (
        pane_edit_mode(&layout, p1),
        window_file(&core, p1_win),
        after[0].clone(),
        pane_edit_mode(&layout, p2),
        layout.leaves().len(),
    );
    assert_eq!(
        seen,
        (
            Some(EditMode::Plain),
            Some(DOC.to_owned()),
            before[1].clone(),
            Some(EditMode::InPlace),
            2
        ),
        "P1 {p1}, {target_mode:?} before the command, must be active and Plain on {DOC} at P2's \
         cursor {}, and P2 {p2} must stay in place, in two leaves; read (P1's mode, P1's file, \
         P1's cursor, P2's mode, the leaf count). P1's cursor {} is its own before the command",
        before[1],
        before[0]
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E14a: Edit in Another Pane from a plain pane is refused, though the pane beside it edits in
/// place, and nothing splits.
#[test]
fn edit_in_another_pane_from_a_plain_pane_beside_a_pane_in_place_is_refused() {
    edit_in_another_pane_from_a_plain_pane_case(start_panes);
}

/// E14a through a session server.
#[test]
fn edit_in_another_pane_from_a_plain_pane_beside_a_pane_in_place_is_refused_through_server() {
    edit_in_another_pane_from_a_plain_pane_case(start_served_panes);
}

/// E14a's body: P1 in place is split, and the split P2 is made plain by Edit, then runs the
/// command. A non-zero answer means the gate judged another window than the one the command ran
/// from.
fn edit_in_another_pane_from_a_plain_pane_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, _cwd, p1, _p1_win) = doc_in_place(start);
    let (p2, _) = split_with_mode(&core, &waiter, p1, EditMode::InPlace);
    let layout = turn_plain(&core, &waiter, p2, "P2");
    let (leaves, count) = (layout.leaves(), window_count(&core));

    let answer = core.edit_in_other(0);
    assert_eq!(
        answer, 0,
        "Edit in Another Pane from the plain pane P2 must be refused with 0, though P1 beside it \
         edits in place; it answered {answer}"
    );
    let layout = sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let seen = (
        layout.leaves(),
        window_count(&core),
        pane_edit_mode(&layout, p1),
        pane_edit_mode(&layout, p2),
    );
    assert_eq!(
        seen,
        (
            leaves.clone(),
            count,
            Some(EditMode::InPlace),
            Some(EditMode::Plain)
        ),
        "the refused command must leave the leaves {leaves:?}, the {count} windows, P1 {p1} in \
         place and P2 {p2} plain; read (the leaves, the window count, P1's mode, P2's mode)"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E14b: Edit in Another Pane from a terminal pane, which edited in place before its terminal, is
/// refused, and nothing splits.
#[test]
fn edit_in_another_pane_from_a_terminal_pane_is_refused() {
    edit_in_another_pane_from_a_terminal_pane_case(start_panes);
}

/// E14b through a session server.
#[test]
fn edit_in_another_pane_from_a_terminal_pane_is_refused_through_server() {
    edit_in_another_pane_from_a_terminal_pane_case(start_served_panes);
}

/// E14b's body: the lone pane in place shows a shell, then runs the command.
fn edit_in_another_pane_from_a_terminal_pane_case<C: CoreApi>(start: fn() -> Panes<C>) {
    common::pin_default_shell();
    let (core, waiter, _cwd, p1, p1_win) = doc_in_place(start);
    let session = open_session(&core, TerminalTarget::Window(0), interactive_sh());
    poll_layout(
        &core,
        &waiter,
        "premise: the lone pane to show the session with no mode",
        |l| win_terminal(&core, p1_win) == Some(session) && pane_edit_mode(l, p1).is_none(),
    );
    let count = window_count(&core);

    let answer = core.edit_in_other(0);
    assert_eq!(
        answer, 0,
        "Edit in Another Pane from the terminal pane must be refused with 0; it answered {answer}"
    );
    let layout = sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let seen = (layout.leaves(), window_count(&core));
    assert_eq!(
        seen,
        (vec![p1], count),
        "the refused command must leave the one leaf {p1} and the {count} windows; read (the \
         leaves, the window count)"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E14c: Edit in Another Pane from the drawer, beside a pane in place, is refused, and nothing
/// splits.
#[test]
fn edit_in_another_pane_from_the_drawer_is_refused() {
    edit_in_another_pane_from_the_drawer_case(start_panes);
}

/// E14c through a session server.
#[test]
fn edit_in_another_pane_from_the_drawer_is_refused_through_server() {
    edit_in_another_pane_from_the_drawer_case(start_served_panes);
}

/// E14c's body: the drawer opens over the lone pane in place, then runs the command.
fn edit_in_another_pane_from_the_drawer_case<C: CoreApi>(start: fn() -> Panes<C>) {
    common::pin_default_shell();
    let (core, waiter, _cwd, p1, _p1_win) = doc_in_place(start);
    let opened = core.toggle_terminal();
    assert!(opened, "premise: toggle_terminal opens the drawer");
    let layout = poll_layout(
        &core,
        &waiter,
        "premise: the drawer's pane to be bound and active",
        |l| {
            l.drawer
                .is_some_and(|d| l.active == Some(d) && l.pane(d).is_some())
        },
    );
    let (leaves, count) = (layout.leaves(), window_count(&core));

    let answer = core.edit_in_other(0);
    assert_eq!(
        answer, 0,
        "Edit in Another Pane from the drawer must be refused with 0; it answered {answer}"
    );
    let layout = sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let seen = (
        layout.leaves(),
        window_count(&core),
        pane_edit_mode(&layout, p1),
    );
    assert_eq!(
        seen,
        (leaves.clone(), count, Some(EditMode::InPlace)),
        "the refused command must leave the leaves {leaves:?}, the {count} windows and P1 {p1} in \
         place; read (the leaves, the window count, P1's mode)"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E15: Preview in Another Pane from a pane in place previews in a split on its right, then in
/// that pane, and the pane stays active and in place.
#[test]
fn preview_in_another_pane_from_a_pane_in_place_keeps_it_in_place() {
    preview_in_another_pane_from_a_pane_in_place_case(start_panes);
}

/// E15 through a session server.
#[test]
fn preview_in_another_pane_from_a_pane_in_place_keeps_it_in_place_through_server() {
    preview_in_another_pane_from_a_pane_in_place_case(start_served_panes);
}

/// E15's body: leg 1 from the lone P1, leg 2 after P1 opens `other.md`. A second leaf with a mode
/// in leg 1 means it edits rather than previews; three leaves in leg 2, that the command split
/// again rather than reusing P2.
fn preview_in_another_pane_from_a_pane_in_place_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, cwd, p1, p1_win) = doc_in_place(start);
    let previewed = core.preview_in_other(0);
    assert!(
        previewed > 0,
        "Preview in Another Pane from the lone pane in place must preview {DOC}; it answered \
         {previewed}"
    );
    let layout = poll_layout(
        &core,
        &waiter,
        "a second leaf that previews or has a mode",
        |l| {
            let leaves = l.leaves();
            leaves.len() == 2
                && l.pane(leaves[1]).is_some_and(|b| {
                    in_previews(&core, b.win) || pane_edit_mode(l, leaves[1]).is_some()
                })
        },
    );
    let leaves = layout.leaves();
    let p2 = leaves[1];
    let p2_win = pane_window(&layout, p2);
    let leg_1 = (
        leaves[0],
        in_previews(&core, p2_win),
        pane_edit_mode(&layout, p2),
        layout.active,
        pane_edit_mode(&layout, p1),
    );
    assert_eq!(
        leg_1,
        (p1, true, None, Some(p1), Some(EditMode::InPlace)),
        "leg 1: P1 {p1} must stay the first leaf, active and in place, and the second leaf P2 {p2} \
         must preview with no mode; read (the first leaf, P2 previewing, P2's mode, the active \
         pane, P1's mode)"
    );

    std::fs::write(cwd.join("other.md"), "# Other\n").expect("failed to write other.md");
    edit_in(&core, &waiter, p1_win, "other.md");
    let target = core.other_pane_window(OtherSide::Right);
    assert_eq!(
        target,
        Some(p2_win),
        "premise: from P1, other_pane_window(Right) answers P2's window {p2_win}; it answered \
         {target:?}"
    );
    let previewed = core.preview_in_other(p2_win);
    assert!(
        previewed > 0,
        "leg 2: Preview in Another Pane into P2 must preview other.md; it answered {previewed}"
    );
    let source_of = |win: i64| {
        core.read_snapshot().previews.get(&win).and_then(|p| {
            p.source_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
    };
    let layout = poll_layout(
        &core,
        &waiter,
        "P2 to preview other.md, or the leaves to change",
        |l| l.leaves() != vec![p1, p2] || source_of(p2_win).as_deref() == Some("other.md"),
    );
    let leg_2 = (
        layout.leaves(),
        source_of(p2_win),
        layout.active,
        pane_edit_mode(&layout, p1),
    );
    assert_eq!(
        leg_2,
        (
            vec![p1, p2],
            Some("other.md".to_owned()),
            Some(p1),
            Some(EditMode::InPlace)
        ),
        "leg 2: the leaves must stay [P1 {p1}, P2 {p2}], P2 must preview other.md, and P1 must \
         stay active and in place; read (the leaves, P2's preview source, the active pane, P1's \
         mode)"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E16: Edit in Another Pane from a preview into a pane in place makes it a plain edit pane, and
/// the preview stays.
#[test]
fn edit_in_another_pane_from_a_preview_into_a_pane_in_place_makes_it_plain() {
    edit_in_another_pane_from_a_preview_into_in_place_case(start_panes);
}

/// E16 through a session server.
#[test]
fn edit_in_another_pane_from_a_preview_into_a_pane_in_place_makes_it_plain_through_server() {
    edit_in_another_pane_from_a_preview_into_in_place_case(start_served_panes);
}

/// E16's body: P1 in place is split into P2, which inherits the mode and previews, then runs
/// the command into P1. P1 `InPlace` means the pane bound into kept its mode.
fn edit_in_another_pane_from_a_preview_into_in_place_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, _cwd, p1, p1_win) = doc_in_place(start);
    let (p2, p2_win) = split_with_mode(&core, &waiter, p1, EditMode::InPlace);
    let preview = core.open_preview();
    assert!(
        preview > 0,
        "premise: open_preview on P2 previews {DOC}, but it answered {preview}"
    );
    wait_previewing(&core, &waiter, p2, p2_win);
    let target = core.other_pane_window(OtherSide::Left);
    assert_eq!(
        target,
        Some(p1_win),
        "premise: from P2, other_pane_window(Left) answers P1's window {p1_win}; it answered \
         {target:?}"
    );

    let bound = core.edit_in_other(p1_win);
    assert!(
        bound > 0,
        "premise: Edit in Another Pane from the preview into P1 answers the buffer it bound; it \
         answered {bound}"
    );
    let layout = poll_layout(&core, &waiter, "P1 to be active", |l| l.active == Some(p1));
    let seen = (
        pane_edit_mode(&layout, p1),
        window_file(&core, p1_win),
        in_previews(&core, p2_win),
        pane_edit_mode(&layout, p2),
    );
    assert_eq!(
        seen,
        (Some(EditMode::Plain), Some(DOC.to_owned()), true, None),
        "P1 {p1}, in place before the command, must be Plain on {DOC}, and P2 {p2} must still \
         preview with no mode; read (P1's mode, P1's file, P2 previewing, P2's mode)"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// The `wolf.sqlite` every core of this binary opens.
fn hermetic_db() -> rusqlite::Connection {
    rusqlite::Connection::open(hermetic_state_dir().join("wolf.sqlite"))
        .expect("failed to open the binary's wolf.sqlite")
}

/// The `value` of the `edit_in_place` row of `settings` and the `version` of the `settings` row
/// of `schema`, each `None` when its row or table is gone.
fn older_settings(db: &rusqlite::Connection) -> (Option<i64>, Option<i64>) {
    let read = |sql: &str| db.query_row(sql, [], |row| row.get::<_, i64>(0)).ok();
    (
        read("SELECT value FROM settings WHERE name = 'edit_in_place'"),
        read("SELECT version FROM schema WHERE name = 'settings'"),
    )
}

/// E11: a `wolf.sqlite` that holds the `settings` table an older Wolf made, its `edit_in_place`
/// row on, opens: the core's stores read and write it, the first pane is plain, and the table and
/// its `schema` row are left as they were. In process alone, since its subject is the file the core
/// opens, not what a client relays.
///
/// The seed is the table as that Wolf's `TableSpec` made it: a `schema` row `('settings', 1)` and
/// the columns `name TEXT PRIMARY KEY, value INTEGER NOT NULL`. The seed reads back as a premise,
/// so a read of `None` after the core means the core dropped or rewrote it.
#[test]
fn an_older_settings_table_is_left_and_the_first_pane_is_plain() {
    let db = hermetic_db();
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema (name TEXT PRIMARY KEY, version INTEGER NOT NULL);
         INSERT OR REPLACE INTO schema (name, version) VALUES ('settings', 1);
         CREATE TABLE IF NOT EXISTS settings (name TEXT PRIMARY KEY, value INTEGER NOT NULL);
         INSERT OR REPLACE INTO settings (name, value) VALUES ('edit_in_place', 1);",
    )
    .expect("failed to seed the older settings table");
    let seeded = older_settings(&db);
    assert_eq!(
        seeded,
        (Some(1), Some(1)),
        "premise: the seeded settings row and its schema row read back; read (value, version)"
    );

    let (core, waiter, _cwd, layout) = start_panes();
    let first = first_pane(&layout);
    let (mode, _) = wait_edit_mode(&core, &waiter, first, "the first pane");
    let key = "e11_older_settings_table";
    let mru = core.command_mru();
    mru.record(key);
    let recent = mru.recent();
    assert!(
        recent.iter().any(|k| k == key),
        "premise: the core's stores open on the seeded wolf.sqlite, so a command recency recorded \
         through them reads back; recent() is {recent:?}"
    );
    assert_eq!(
        mode,
        EditMode::Plain,
        "over a wolf.sqlite whose older settings table holds edit_in_place on, the first pane must \
         be Plain; it took {mode:?}"
    );
    core.shutdown().expect("shutdown should be Ok");

    let after = older_settings(&db);
    assert_eq!(
        after,
        (Some(1), Some(1)),
        "the core must leave the older settings table and its schema row as they were; read \
         (value of edit_in_place, schema version), None for a row or table that is gone"
    );
}
