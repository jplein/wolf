//! Integration tests of the Edit in Place command and of Edit from a pane that edits in place, by
//! `specs/pane-model.md#the-edit-in-place-command`, against a real, hermetic Neovim: Edit in Place
//! from a plain Markdown pane and from a preview, the panes it leaves as they are, and Edit from a
//! pane in place and from a plain one.
//!
//! Every case but EC7 takes any `CoreApi` and runs twice: `<name>` on a `WolfCore` in process,
//! and `<name>_through_server` on a `SessionClient` through a session server. EC7 runs in process
//! alone, its doc saying why. A client takes the session state before the reply of the request it
//! sent, so a case reads the layout as soon as the command returns.
//!
//! | ID | Test |
//! | --- | --- |
//! | EC1 | [`edit_in_place_turns_a_plain_markdown_pane_in_place`] |
//! | EC2 | [`edit_in_place_edits_a_previews_source_in_place`] |
//! | EC3 | [`edit_in_place_does_nothing_over_a_pane_in_place`] |
//! | EC4 | [`edit_in_place_does_nothing_over_a_pane_that_is_not_markdown`] |
//! | EC5 | [`edit_in_place_does_nothing_with_the_drawer_active`] |
//! | EC6 | [`edit_in_place_does_nothing_over_a_terminal_pane`] |
//! | EC7 | [`edit_in_place_does_nothing_in_a_tab_with_no_pane`] |
//! | EC8 | [`edit_from_a_pane_in_place_makes_it_plain_where_it_stands`] |
//! | EC9 | [`edit_from_a_plain_pane_answers_zero`] |
//!
//! ## Premises about the components
//!
//! - Two messages echoed one after the other both stay in the toast, the later beside the
//!   earlier, not over it, as `crates/wolf-gnome/tests/edit_in_place_command.rs` relies on, and
//!   the toast keeps each message's lines apart. So a message Edit in Place echoed shows as a line
//!   of its own beside [`MARKER`], echoed after it.
//! - `open_preview` previews the active Markdown buffer in its own window, so the pane bound to
//!   that window becomes the preview pane, as `edit_in_place_modes.rs` E3 measures.

mod common;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::{
    edit_in, ex_command, fresh_cwd, pane_edit_mode, pane_window, poll_layout, poll_until,
    start_core_at, start_panes, start_served_panes, sync_settle, turn_in_place, wait_edit_mode,
    win_terminal, window_bufnr, window_file, FlushWaiter, Panes,
};
use wolf_core::app_state::Cursor;
use wolf_core::{CoreApi, EditMode, PaneId, PaneLayout, PaneOp};

/// What EC2 reads of the pane's window: the file it shows, whether it shows a preview, Neovim's
/// current window and the file its `Snapshot.in_place` entry names.
type Shown = (Option<String>, bool, Option<i64>, Option<String>);

/// How long a mode that must not change is given to change anyway.
const SETTLE: Duration = Duration::from_millis(1500);

/// The Markdown file a case edits.
const DOC: &str = "doc.md";

/// What a case echoes after the command, so that a message the command echoed has shown by the
/// time this does.
const MARKER: &str = "edit in place marker";

/// Starts a core from `start` and waits for its first pane's mode, asserting it is plain. Returns
/// the core, its waiter, its cwd, the first pane and its window.
fn start_plain<C: CoreApi>(start: fn() -> Panes<C>) -> (C, FlushWaiter, PathBuf, PaneId, i64) {
    let (core, waiter, cwd, layout) = start();
    let pane = layout
        .active
        .expect("the starter returned only with an active first pane");
    let win = pane_window(&layout, pane);
    let (mode, _) = wait_edit_mode(&core, &waiter, pane, "the first pane");
    assert_eq!(mode, EditMode::Plain, "premise: the first pane is plain");
    (core, waiter, cwd, pane, win)
}

/// Writes [`DOC`] into `cwd` and edits it in window `win`, Neovim's current one.
fn open_doc<C: CoreApi>(core: &C, waiter: &FlushWaiter, cwd: &Path, win: i64) {
    std::fs::write(cwd.join(DOC), "# Doc\n\nA paragraph.\n\nAnother.\n")
        .expect("failed to write doc.md");
    edit_in(core, waiter, win, DOC);
}

/// The toast's lines, each its chunks' text.
fn toast_lines<C: CoreApi>(core: &C) -> Vec<String> {
    core.read_snapshot()
        .toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|chunk| chunk.text.as_str()).collect())
        .collect()
}

/// Echoes [`MARKER`], waits for it in the toast and returns the toast's lines that `before` did
/// not hold.
fn lines_after_marker<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    before: &[String],
) -> Vec<String> {
    core.echo_error(MARKER);
    poll_until(
        waiter,
        &format!("the toast to show {MARKER:?}"),
        || toast_lines(core),
        |lines| lines.iter().any(|line| line == MARKER),
    )
    .into_iter()
    .filter(|line| !before.contains(line))
    .collect()
}

/// What says where a pane on window `win` stands: the window's buffer and cursor, `layout`'s
/// active pane and Neovim's current window.
fn where_it_stands<C: CoreApi>(
    core: &C,
    layout: &PaneLayout,
    win: i64,
) -> (Option<i64>, Option<Cursor>, Option<PaneId>, Option<i64>) {
    let (bufnr, cursor) = (
        window_bufnr(core, win),
        core.window_cursor(win).map(|c| c.cursor),
    );
    (
        bufnr,
        cursor,
        layout.active,
        core.read_snapshot().active_win,
    )
}

/// EC1.
#[test]
fn edit_in_place_turns_a_plain_markdown_pane_in_place() {
    plain_markdown_case(start_panes);
}

/// EC1 through a session server.
#[test]
fn edit_in_place_turns_a_plain_markdown_pane_in_place_through_server() {
    plain_markdown_case(start_served_panes);
}

/// EC1's body: over the first pane, plain on [`DOC`], Edit in Place answers `true` and the pane
/// comes to edit in place where it stands: its window, its buffer, its cursor, the layout's
/// active pane and Neovim's current window are as they were, and it showed no message.
fn plain_markdown_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, cwd, pane, win) = start_plain(start);
    open_doc(&core, &waiter, &cwd, win);
    ex_command(&core, "call cursor(3, 3)");
    poll_until(
        &waiter,
        &format!("premise: window {win} on {DOC}, Markdown, with its cursor on line 3"),
        || {
            (
                core.is_markdown_active(),
                core.window_cursor(win).map(|c| c.cursor.line),
            )
        },
        |(markdown, line)| *markdown && *line == Some(3),
    );
    let before = where_it_stands(&core, &core.pane_layout(), win);
    let toast_before = toast_lines(&core);

    let changed = core.edit_in_place();
    assert!(
        changed,
        "Edit in Place over the plain pane {pane} on {DOC} must answer true; false means it took \
         the pane for one it leaves as it is"
    );
    let layout = poll_layout(
        &core,
        &waiter,
        &format!("pane {pane} to edit in place after Edit in Place"),
        |l| pane_edit_mode(l, pane) == Some(EditMode::InPlace),
    );
    let after = where_it_stands(&core, &layout, win);
    let bound = layout.pane(pane).map(|p| p.win);
    assert_eq!(
        (bound, after),
        (Some(win), before),
        "pane {pane} must edit in place where it stands: bound to window {win}, with its buffer, \
         its cursor, the layout's active pane and Neovim's current window as they were; read \
         (window, (buffer, cursor, active pane, current window)) after and before"
    );
    let new_lines = lines_after_marker(&core, &waiter, &toast_before);
    assert_eq!(
        new_lines,
        [MARKER],
        "Edit in Place must show no message: the toast's lines that were not there before it are \
         the marker echoed after it alone; a line beside it is a message the command showed"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// EC2.
#[test]
fn edit_in_place_edits_a_previews_source_in_place() {
    preview_case(start_panes, true);
}

/// EC2 through a session server, with no check of every layout, which a client's replica may
/// skip.
#[test]
fn edit_in_place_edits_a_previews_source_in_place_through_server() {
    preview_case(start_served_panes, false);
}

/// EC2's body: over the first pane previewing [`DOC`], Edit in Place answers `true`, and the
/// pane's window comes to show [`DOC`] with no preview, the pane in place and active, Neovim's
/// current window its own, and `Snapshot.in_place` an entry for it on [`DOC`]. With `every`, no
/// layout read from the call until then holds the pane plain.
fn preview_case<C: CoreApi>(start: fn() -> Panes<C>, every: bool) {
    let (core, waiter, cwd, pane, win) = start_plain(start);
    open_doc(&core, &waiter, &cwd, win);
    let preview = core.open_preview();
    assert!(
        preview > 0,
        "premise: open_preview on {DOC} previews it, but it answered {preview}"
    );
    poll_layout(
        &core,
        &waiter,
        &format!("premise: pane {pane} to show a preview in window {win} with no mode"),
        |l| core.read_snapshot().previews.contains_key(&win) && pane_edit_mode(l, pane).is_none(),
    );

    let changed = core.edit_in_place();
    let mut seen: Vec<Arc<PaneLayout>> = vec![core.pane_layout()];
    assert!(
        changed,
        "Edit in Place over the preview pane {pane} must answer true; false means Edit did not \
         bind the preview's source"
    );
    let is_plain = |l: &PaneLayout| pane_edit_mode(l, pane) == Some(EditMode::Plain);
    let plain_seen = Cell::new(every && is_plain(&seen[0]));
    let arrived = |l: &PaneLayout, shown: &Shown| {
        let (file, previewed, active_win, entry) = shown;
        file.as_deref() == Some(DOC)
            && !*previewed
            && *active_win == Some(win)
            && entry.as_deref() == Some(DOC)
            && l.active == Some(pane)
            && l.pane(pane).is_some_and(|p| p.win == win)
            && pane_edit_mode(l, pane) == Some(EditMode::InPlace)
    };
    let (layout, shown) = poll_until(
        &waiter,
        &format!(
            "window {win} to show {DOC} with no preview, its pane {pane} in place and active, \
             Neovim's current window {win} and an in_place entry for it on {DOC}; the last \
             observation is the layout and (file, previewed, current window, entry's file)"
        ),
        || {
            core.sync_panes();
            let layout = core.pane_layout();
            if every {
                plain_seen.set(plain_seen.get() || is_plain(&layout));
                seen.push(layout.clone());
            }
            let shown = {
                let snap = core.read_snapshot();
                (
                    snap.previews.contains_key(&win),
                    snap.active_win,
                    snap.in_place
                        .get(&win)
                        .and_then(|e| e.source_path.file_name())
                        .map(|n| n.to_string_lossy().into_owned()),
                )
            };
            (layout, (window_file(&core, win), shown.0, shown.1, shown.2))
        },
        |(l, shown)| plain_seen.get() || arrived(l, shown),
    );
    let plain: Vec<u64> = seen
        .iter()
        .filter(|l| is_plain(l))
        .map(|l| l.version)
        .collect();
    assert!(
        plain.is_empty(),
        "no layout published from Edit in Place on may hold pane {pane} Plain, since it takes \
         InPlace the first time the model finds it an edit pane; read {} layouts, and these \
         versions held it Plain: {plain:?}",
        seen.len()
    );
    assert!(
        arrived(&layout, &shown),
        "the preview pane {pane} must come to edit {DOC} in place in window {win}, active; read \
         the layout {layout:?} and (file, previewed, current window, entry's file) {shown:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// EC3.
#[test]
fn edit_in_place_does_nothing_over_a_pane_in_place() {
    in_place_case(start_panes);
}

/// EC3 through a session server.
#[test]
fn edit_in_place_does_nothing_over_a_pane_in_place_through_server() {
    in_place_case(start_served_panes);
}

/// EC3's body: over the first pane, turned in place, Edit in Place answers `false` and the pane
/// stays in place.
fn in_place_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, _cwd, pane, _win) = start_plain(start);
    turn_in_place(&core, &waiter, pane, "the first pane");

    let changed = core.edit_in_place();
    let layout = sync_settle(&core, &waiter, SETTLE);
    let after = pane_edit_mode(&layout, pane);
    assert_eq!(
        (changed, after),
        (false, Some(EditMode::InPlace)),
        "Edit in Place over pane {pane}, which edits in place, must answer false and leave it \
         InPlace; read (answer, mode after a settle)"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// EC4.
#[test]
fn edit_in_place_does_nothing_over_a_pane_that_is_not_markdown() {
    not_markdown_case(start_panes);
}

/// EC4 through a session server.
#[test]
fn edit_in_place_does_nothing_over_a_pane_that_is_not_markdown_through_server() {
    not_markdown_case(start_served_panes);
}

/// EC4's body: over the first pane, plain on `notes.txt`, Edit in Place answers `false` and the
/// pane stays plain.
fn not_markdown_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, cwd, pane, win) = start_plain(start);
    std::fs::write(cwd.join("notes.txt"), "plain notes\n").expect("failed to write notes.txt");
    edit_in(&core, &waiter, win, "notes.txt");
    poll_until(
        &waiter,
        "premise: Neovim's current buffer, notes.txt, to be no Markdown buffer",
        || core.is_markdown_active(),
        |markdown| !*markdown,
    );

    let changed = core.edit_in_place();
    let layout = sync_settle(&core, &waiter, SETTLE);
    let after = pane_edit_mode(&layout, pane);
    assert_eq!(
        (changed, after),
        (false, Some(EditMode::Plain)),
        "Edit in Place over the plain pane {pane} on notes.txt must answer false and leave it \
         Plain; read (answer, mode after a settle)"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// EC5.
#[test]
fn edit_in_place_does_nothing_with_the_drawer_active() {
    drawer_case(start_panes);
}

/// EC5 through a session server.
#[test]
fn edit_in_place_does_nothing_with_the_drawer_active_through_server() {
    drawer_case(start_served_panes);
}

/// EC5's body: with the drawer active beside the plain first pane, on a Markdown buffer, Edit in
/// Place answers `false`; the drawer has no mode and the tree pane stays plain.
fn drawer_case<C: CoreApi>(start: fn() -> Panes<C>) {
    common::pin_default_shell();
    let (core, waiter, _cwd, pane, _win) = start_plain(start);
    core.pane_op(PaneOp::ToggleDrawer);
    let layout = poll_layout(
        &core,
        &waiter,
        "premise: the drawer to bind and be active",
        |l| l.drawer.is_some_and(|d| l.active == Some(d)),
    );
    let drawer = layout
        .drawer
        .expect("poll_layout returned only once the drawer bound");

    let changed = core.edit_in_place();
    let layout = sync_settle(&core, &waiter, SETTLE);
    let seen = (
        changed,
        pane_edit_mode(&layout, drawer),
        pane_edit_mode(&layout, pane),
    );
    assert_eq!(
        seen,
        (false, None, Some(EditMode::Plain)),
        "Edit in Place with the drawer {drawer} active must answer false, and leave the drawer \
         with no mode and the tree pane {pane} Plain; read (answer, drawer's mode, {pane}'s mode)"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// EC6.
#[test]
fn edit_in_place_does_nothing_over_a_terminal_pane() {
    terminal_case(start_panes);
}

/// EC6 through a session server.
#[test]
fn edit_in_place_does_nothing_over_a_terminal_pane_through_server() {
    terminal_case(start_served_panes);
}

/// EC6's body: over the first pane, showing a terminal, Edit in Place answers `false` and the pane
/// has no mode.
fn terminal_case<C: CoreApi>(start: fn() -> Panes<C>) {
    common::pin_default_shell();
    let (core, waiter, _cwd, pane, win) = start_plain(start);
    core.new_terminal();
    poll_layout(
        &core,
        &waiter,
        &format!("premise: pane {pane}'s window {win} to show a terminal, the pane with no mode"),
        |l| win_terminal(&core, win).is_some() && pane_edit_mode(l, pane).is_none(),
    );

    let changed = core.edit_in_place();
    let layout = sync_settle(&core, &waiter, SETTLE);
    let after = pane_edit_mode(&layout, pane);
    assert_eq!(
        (changed, after),
        (false, None),
        "Edit in Place over the terminal pane {pane} must answer false and leave it with no mode; \
         read (answer, mode after a settle)"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// EC7: Edit in Place in a tab with no pane, a core whose model has not synced, answers `false`,
/// and the first pane then binds plain. In process alone: a server syncs its model on its own
/// wakes, so a client never reaches a core before its first sync.
#[test]
fn edit_in_place_does_nothing_in_a_tab_with_no_pane() {
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd);
    let empty = core.pane_layout();
    assert!(
        empty.active.is_none() && empty.leaves().is_empty(),
        "premise: before any sync the model has no pane; it holds {empty:?}"
    );

    let changed = core.edit_in_place();
    assert!(
        !changed,
        "Edit in Place in a tab with no pane must answer false; true means it took a pane that \
         is not there"
    );
    let layout = common::wait_first_pane(&core, &waiter);
    let first = layout
        .active
        .expect("wait_first_pane returned only with an active pane");
    let (mode, _) = wait_edit_mode(&core, &waiter, first, "the first pane");
    assert_eq!(
        mode,
        EditMode::Plain,
        "the first pane, which bound after Edit in Place ran with no pane, must be Plain; it took \
         {mode:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// EC8.
#[test]
fn edit_from_a_pane_in_place_makes_it_plain_where_it_stands() {
    edit_from_in_place_case(start_panes);
}

/// EC8 through a session server.
#[test]
fn edit_from_a_pane_in_place_makes_it_plain_where_it_stands_through_server() {
    edit_from_in_place_case(start_served_panes);
}

/// EC8's body: over the first pane in place on [`DOC`], Edit answers the number of the buffer its
/// window shows, and the pane comes to be plain with its window, its buffer, the layout's active
/// pane and Neovim's current window as they were.
fn edit_from_in_place_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, cwd, pane, win) = start_plain(start);
    open_doc(&core, &waiter, &cwd, win);
    turn_in_place(&core, &waiter, pane, "the first pane on doc.md");
    let bufnr = window_bufnr(&core, win);
    let before = (
        bufnr,
        core.pane_layout().active,
        core.read_snapshot().active_win,
    );

    let answer = core.edit_source();
    assert_eq!(
        Some(answer),
        bufnr,
        "Edit from pane {pane}, in place on {DOC}, must answer the number of the buffer window \
         {win} shows; left is the answer, right the window's buffer. 0 means Edit took the pane \
         for one it does not run from"
    );
    let layout = poll_layout(
        &core,
        &waiter,
        &format!("pane {pane} to be plain after Edit"),
        |l| pane_edit_mode(l, pane) == Some(EditMode::Plain),
    );
    let after = (
        window_bufnr(&core, win),
        layout.active,
        core.read_snapshot().active_win,
    );
    assert_eq!(
        (layout.pane(pane).map(|p| p.win), after),
        (Some(win), before),
        "pane {pane} must be plain where it stands: bound to window {win}, with its buffer, the \
         layout's active pane and Neovim's current window as they were; read (window, (buffer, \
         active pane, current window)) after and before"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// EC9.
#[test]
fn edit_from_a_plain_pane_answers_zero() {
    edit_from_plain_case(start_panes);
}

/// EC9 through a session server.
#[test]
fn edit_from_a_plain_pane_answers_zero_through_server() {
    edit_from_plain_case(start_served_panes);
}

/// EC9's body: over the first pane, plain on [`DOC`], Edit answers `0` and the pane stays plain.
fn edit_from_plain_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, cwd, pane, win) = start_plain(start);
    open_doc(&core, &waiter, &cwd, win);

    let answer = core.edit_source();
    let layout = sync_settle(&core, &waiter, SETTLE);
    let after = pane_edit_mode(&layout, pane);
    assert_eq!(
        (answer, after),
        (0, Some(EditMode::Plain)),
        "Edit from the plain pane {pane} must answer 0 and leave it Plain; read (answer, mode \
         after a settle)"
    );
    core.shutdown().expect("shutdown should be Ok");
}
