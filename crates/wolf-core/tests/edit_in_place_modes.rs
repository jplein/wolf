//! Integration tests of the mode an edit pane takes, by `specs/pane-model.md#edit-in-place`,
//! against a real, hermetic Neovim: the first pane, a split of an in-place and of a plain pane, a
//! preview made an edit pane by Edit and by Edit in Another Pane into a preview and into a split,
//! a placed file's whole-tab split, another file in an edit pane, a terminal pane whose shell
//! exits, a pane bound after a Neovim restart, and the modes a session client reads.
//!
//! Every core of the binary reads the edit-in-place setting from the binary's hermetic
//! `wolf.sqlite`, so each case holds [`SETTING_LOCK`] for its whole run and writes the setting it
//! starts from before it starts its core. A case flips the setting mid-run, to the value opposite
//! the mode it expects, so a pane that took the setting at the wrong moment shows the wrong mode.
//! An expected mode is computed by [`mode_for`], never by the `EditMode::from_setting` under test.
//!
//! A case whose assertions hold for any client takes any `CoreApi` and runs twice: `<name>` on a
//! `WolfCore` in process, and `<name>_through_server` on a `SessionClient` through a session
//! server. E9 and E10 run once, each doc saying why.
//!
//! ## Premises about the components
//!
//! - `edit_in_other` on a preview pane with no other pane splits, leaves the preview in the new
//!   window and binds the source into the window it ran from, as `runtime/nvim/init.lua`'s
//!   `wolf_edit_in_other` says. E5 reads both panes after it.
//! - A shell exiting in its tabpage's last window leaves the window open on an empty buffer, as
//!   `terminal_lifecycle.rs` measures, so E8's pane stays bound to that window.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use common::{
    ex_command, interactive_sh, open_session, pane_window, poll_layout, poll_until, self_sigkill,
    sh_script, split_by_op, start_panes, start_served_panes, sync_settle, term_key, wait_for_text,
    win_terminal, window_file, FlushWaiter,
};
use wolf_core::{
    CoreApi, EditMode, Key, Liveness, PaneId, PaneLayout, SettingsStore, SplitOrientation,
    TerminalTarget,
};

/// A core, its waiter, its cwd and its first pane's layout, as `start_panes` returns them.
type Panes<C> = (C, FlushWaiter, PathBuf, Arc<PaneLayout>);

/// How long a mode that must not change is given to change anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The Markdown file a case opens before it previews.
const DOC: &str = "doc.md";

/// Held by every case for its whole run, since every core of the binary reads the setting from
/// one `wolf.sqlite`.
static SETTING_LOCK: Mutex<()> = Mutex::new(());

/// Takes [`SETTING_LOCK`], whether or not a case that held it panicked.
fn hold_setting() -> MutexGuard<'static, ()> {
    SETTING_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes the edit-in-place setting into the binary's hermetic `wolf.sqlite`, which every core of
/// the binary reads.
fn set_setting(on: bool) {
    SettingsStore::open(&common::hermetic_state_dir()).set_edit_in_place(on);
}

/// The mode the setting `on` calls for: in place when on, else plain.
fn mode_for(on: bool) -> EditMode {
    if on {
        EditMode::InPlace
    } else {
        EditMode::Plain
    }
}

/// The mode of `pane` in `layout`; `None` when it has none or is not bound.
fn mode_of(layout: &PaneLayout, pane: PaneId) -> Option<EditMode> {
    layout.pane(pane).and_then(|p| p.edit_mode)
}

/// Polls until `pane` has a mode and returns it with that layout, so a wrong mode fails at once.
fn wait_mode<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    pane: PaneId,
    what: &str,
) -> (EditMode, Arc<PaneLayout>) {
    let layout = poll_layout(
        core,
        waiter,
        &format!("pane {pane} ({what}) to have a mode"),
        |l| mode_of(l, pane).is_some(),
    );
    let mode = mode_of(&layout, pane).expect("poll_layout returned only once the pane had a mode");
    (mode, layout)
}

/// Whether the snapshot lists window `win` as showing a preview.
fn in_previews<C: CoreApi>(core: &C, win: i64) -> bool {
    core.read_snapshot().previews.contains_key(&win)
}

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
        |l| in_previews(core, win) && mode_of(l, pane).is_none(),
    );
}

/// The active pane of `layout`, which a starter returned only once it was set.
fn first_pane(layout: &PaneLayout) -> PaneId {
    layout
        .active
        .expect("the starter returned only with an active first pane")
}

/// E1a: the first pane takes the setting, on.
#[test]
fn first_pane_takes_the_setting_on() {
    first_pane_takes_the_setting_case(true, start_panes);
}

/// E1a through a session server.
#[test]
fn first_pane_takes_the_setting_on_through_server() {
    first_pane_takes_the_setting_case(true, start_served_panes);
}

/// E1b: the first pane takes the setting, off.
#[test]
fn first_pane_takes_the_setting_off() {
    first_pane_takes_the_setting_case(false, start_panes);
}

/// E1b through a session server.
#[test]
fn first_pane_takes_the_setting_off_through_server() {
    first_pane_takes_the_setting_case(false, start_served_panes);
}

/// E1's body: the setting `on`, then a core from `start`.
fn first_pane_takes_the_setting_case<C: CoreApi>(on: bool, start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    set_setting(on);
    let (core, waiter, _cwd, layout) = start();
    let first = first_pane(&layout);
    let (mode, _) = wait_mode(&core, &waiter, first, "the first pane");
    assert_eq!(
        mode,
        mode_for(on),
        "with the setting {on}, the first pane must take {:?}; it took {mode:?}",
        mode_for(on)
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E2a: a split of an in-place pane is in place, though the setting is off when it is made.
#[test]
fn a_split_of_an_in_place_pane_stays_in_place_under_the_setting_off() {
    a_split_of_an_in_place_pane_case(start_panes);
}

/// E2a through a session server.
#[test]
fn a_split_of_an_in_place_pane_stays_in_place_under_the_setting_off_through_server() {
    a_split_of_an_in_place_pane_case(start_served_panes);
}

/// E2a's body, on a core from `start`. A Plain split took the setting rather than the mode of the
/// pane it split.
fn a_split_of_an_in_place_pane_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    set_setting(true);
    let (core, waiter, _cwd, layout) = start();
    let first = first_pane(&layout);
    let (mode, _) = wait_mode(&core, &waiter, first, "the first pane");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: the setting on gives the first pane InPlace"
    );

    set_setting(false);
    let (second, _) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let (split_mode, layout) = wait_mode(&core, &waiter, second, "the split");
    let first_mode = mode_of(&layout, first);
    assert_eq!(
        (split_mode, first_mode),
        (EditMode::InPlace, Some(EditMode::InPlace)),
        "a split of the in-place pane {first} must be InPlace under the setting off, and {first} \
         must stay InPlace; the split is {split_mode:?} and {first} is {first_mode:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E2b: a typed `:new` from a plain pane gives a plain pane, though the setting is on.
#[test]
fn a_new_window_from_a_plain_pane_stays_plain_under_the_setting_on() {
    a_new_window_from_a_plain_pane_case(start_panes);
}

/// E2b through a session server.
#[test]
fn a_new_window_from_a_plain_pane_stays_plain_under_the_setting_on_through_server() {
    a_new_window_from_a_plain_pane_case(start_served_panes);
}

/// E2b's body, on a core from `start`. An InPlace pane took the setting rather than the mode of
/// the pane it split.
fn a_new_window_from_a_plain_pane_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    set_setting(false);
    let (core, waiter, _cwd, layout) = start();
    let first = first_pane(&layout);
    let (mode, _) = wait_mode(&core, &waiter, first, "the first pane");
    assert_eq!(
        mode,
        EditMode::Plain,
        "premise: the setting off gives the first pane Plain"
    );

    set_setting(true);
    ex_command(&core, "new");
    let layout = poll_layout(
        &core,
        &waiter,
        "a typed :new to bind a new active pane with a mode",
        |l| {
            l.active
                .is_some_and(|a| a != first && l.leaves().contains(&a) && mode_of(l, a).is_some())
        },
    );
    let new = layout
        .active
        .expect("poll_layout returned only with a new active pane");
    let new_mode = mode_of(&layout, new);
    assert_eq!(
        new_mode,
        Some(EditMode::Plain),
        "the window :new makes from the plain pane {first} must be Plain under the setting on; \
         it is {new_mode:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E3a: Edit on a preview pane makes an edit pane that takes the setting, on.
#[test]
fn edit_on_a_preview_takes_the_setting_on() {
    edit_on_a_preview_case(true, start_panes);
}

/// E3a through a session server.
#[test]
fn edit_on_a_preview_takes_the_setting_on_through_server() {
    edit_on_a_preview_case(true, start_served_panes);
}

/// E3b: Edit on a preview pane makes an edit pane that takes the setting, off.
#[test]
fn edit_on_a_preview_takes_the_setting_off() {
    edit_on_a_preview_case(false, start_panes);
}

/// E3b through a session server.
#[test]
fn edit_on_a_preview_takes_the_setting_off_through_server() {
    edit_on_a_preview_case(false, start_served_panes);
}

/// E3's body: the pane starts in the mode of `!on`, previews, and is edited under `on`. A
/// timeout while it previews, with its window in the snapshot's previews, means a preview pane
/// keeps a mode; the mode of `!on` after the edit, that it was kept through the preview.
fn edit_on_a_preview_case<C: CoreApi>(on: bool, start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    set_setting(!on);
    let (core, waiter, cwd, layout) = start();
    let first = first_pane(&layout);
    let win = pane_window(&layout, first);
    let (mode, _) = wait_mode(&core, &waiter, first, "the first pane");
    assert_eq!(
        mode,
        mode_for(!on),
        "premise: the first pane takes the setting {}",
        !on
    );
    edit_doc(&core, &waiter, &cwd, win);

    set_setting(on);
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
    let (edited, _) = wait_mode(&core, &waiter, first, "the pane Edit made an edit pane");
    assert_eq!(
        edited,
        mode_for(on),
        "the preview pane Edit made an edit pane must take the setting {on}, {:?}; it is \
         {edited:?}, and it was {mode:?} before the preview",
        mode_for(on)
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E4a: Edit in Another Pane into a preview pane makes it an edit pane that takes the setting,
/// on.
#[test]
fn edit_in_another_pane_into_a_preview_takes_the_setting_on() {
    edit_in_another_pane_into_a_preview_case(true, start_panes);
}

/// E4a through a session server.
#[test]
fn edit_in_another_pane_into_a_preview_takes_the_setting_on_through_server() {
    edit_in_another_pane_into_a_preview_case(true, start_served_panes);
}

/// E4b: Edit in Another Pane into a preview pane makes it an edit pane that takes the setting,
/// off.
#[test]
fn edit_in_another_pane_into_a_preview_takes_the_setting_off() {
    edit_in_another_pane_into_a_preview_case(false, start_panes);
}

/// E4b through a session server.
#[test]
fn edit_in_another_pane_into_a_preview_takes_the_setting_off_through_server() {
    edit_in_another_pane_into_a_preview_case(false, start_served_panes);
}

/// E4's body: E starts in the mode of `!on` and previews into a split N; E then previews in
/// place, and Edit in Another Pane binds the source into N under `on`. N in the mode of `!on`
/// kept the mode it inherited from E's split, or took while its window showed E's buffer.
fn edit_in_another_pane_into_a_preview_case<C: CoreApi>(on: bool, start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    set_setting(!on);
    let (core, waiter, cwd, layout) = start();
    let e = first_pane(&layout);
    let e_win = pane_window(&layout, e);
    let (mode, _) = wait_mode(&core, &waiter, e, "E");
    assert_eq!(mode, mode_for(!on), "premise: E takes the setting {}", !on);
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
                        && mode_of(l, p).is_none()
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

    set_setting(on);
    let bound = core.edit_in_other(n_win);
    assert!(
        bound > 0,
        "premise: edit_in_other into N's window {n_win} answered 0"
    );
    let (n_mode, layout) = wait_mode(&core, &waiter, n, "N, which Edit in Another Pane edits in");
    let e_mode = mode_of(&layout, e);
    assert_eq!(
        (n_mode, e_mode),
        (mode_for(on), None),
        "the preview pane N that Edit in Another Pane made an edit pane must take the setting \
         {on}, and E, still a preview, must have no mode; N is {n_mode:?} and E {e_mode:?}, and E \
         was {mode:?} before it split"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E5a: Edit in Another Pane into a split edits in the pane it ran from, which takes the
/// setting, on; the split keeps the preview and has no mode.
#[test]
fn edit_in_another_pane_into_a_split_takes_the_setting_on() {
    edit_in_another_pane_into_a_split_case(true, start_panes);
}

/// E5a through a session server.
#[test]
fn edit_in_another_pane_into_a_split_takes_the_setting_on_through_server() {
    edit_in_another_pane_into_a_split_case(true, start_served_panes);
}

/// E5b: as E5a, the setting off.
#[test]
fn edit_in_another_pane_into_a_split_takes_the_setting_off() {
    edit_in_another_pane_into_a_split_case(false, start_panes);
}

/// E5b through a session server.
#[test]
fn edit_in_another_pane_into_a_split_takes_the_setting_off_through_server() {
    edit_in_another_pane_into_a_split_case(false, start_served_panes);
}

/// E5's body: E starts in the mode of `!on` and previews in place; Edit in Another Pane splits
/// under `on`. A timeout while E previews, with its window in the snapshot's previews, means a
/// preview pane keeps a mode.
fn edit_in_another_pane_into_a_split_case<C: CoreApi>(on: bool, start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    set_setting(!on);
    let (core, waiter, cwd, layout) = start();
    let e = first_pane(&layout);
    let e_win = pane_window(&layout, e);
    let (mode, _) = wait_mode(&core, &waiter, e, "E");
    assert_eq!(mode, mode_for(!on), "premise: E takes the setting {}", !on);
    edit_doc(&core, &waiter, &cwd, e_win);

    let preview = core.open_preview();
    assert!(
        preview > 0,
        "premise: open_preview on {DOC} previews it, but it answered {preview}"
    );
    wait_previewing(&core, &waiter, e, e_win);

    set_setting(on);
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
                && mode_of(l, e).is_some()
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
    let (e_mode, n_mode) = (mode_of(&layout, e), mode_of(&layout, n));
    assert_eq!(
        (e_mode, n_mode),
        (Some(mode_for(on)), None),
        "E, the preview pane Edit in Another Pane made an edit pane, must take the setting {on}, \
         and the split N, showing the preview, must have no mode; E is {e_mode:?} and N \
         {n_mode:?}, and E was {mode:?} before the preview"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E6a: the whole-tab split a file placed beside only a terminal makes takes the setting, on.
#[test]
fn the_whole_tab_split_takes_the_setting_on() {
    the_whole_tab_split_case(true, start_panes);
}

/// E6a through a session server.
#[test]
fn the_whole_tab_split_takes_the_setting_on_through_server() {
    the_whole_tab_split_case(true, start_served_panes);
}

/// E6b: as E6a, the setting off.
#[test]
fn the_whole_tab_split_takes_the_setting_off() {
    the_whole_tab_split_case(false, start_panes);
}

/// E6b through a session server.
#[test]
fn the_whole_tab_split_takes_the_setting_off_through_server() {
    the_whole_tab_split_case(false, start_served_panes);
}

/// E6's body: the only pane, made under `!on`, shows a terminal; a file is placed under `on`.
fn the_whole_tab_split_case<C: CoreApi>(on: bool, start: fn() -> Panes<C>) {
    common::pin_default_shell();
    let _lock = hold_setting();
    set_setting(!on);
    let (core, waiter, cwd, layout) = start();
    let first = first_pane(&layout);
    let first_win = pane_window(&layout, first);
    let session = open_session(&core, TerminalTarget::Window(0), interactive_sh());
    poll_layout(
        &core,
        &waiter,
        "the only pane to show the session with no mode",
        |l| win_terminal(&core, first_win) == Some(session) && mode_of(l, first).is_none(),
    );
    std::fs::write(cwd.join("d.md"), "# d\n").expect("failed to write d.md");

    set_setting(on);
    core.place_file(cwd.join("d.md"), None, None);
    let layout = poll_layout(
        &core,
        &waiter,
        "d.md to show in a new pane left of the terminal pane, with a mode",
        |l| {
            let leaves = l.leaves();
            leaves.len() == 2
                && leaves[1] == first
                && mode_of(l, leaves[0]).is_some()
                && l.pane(leaves[0])
                    .is_some_and(|b| window_file(&core, b.win).as_deref() == Some("d.md"))
        },
    );
    let new = layout.leaves()[0];
    let new_mode = mode_of(&layout, new);
    assert_eq!(
        new_mode,
        Some(mode_for(on)),
        "the whole-tab split a placed file makes must take the setting {on}; it is {new_mode:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E7i: an in-place pane stays in place as it opens another Markdown file and a file that is not
/// Markdown, the setting off.
#[test]
fn another_file_keeps_an_in_place_pane_in_place() {
    another_file_keeps_the_mode_case(true, start_panes);
}

/// E7i through a session server.
#[test]
fn another_file_keeps_an_in_place_pane_in_place_through_server() {
    another_file_keeps_the_mode_case(true, start_served_panes);
}

/// E7p: a plain pane stays plain as it opens those files, the setting on.
#[test]
fn another_file_keeps_a_plain_pane_plain() {
    another_file_keeps_the_mode_case(false, start_panes);
}

/// E7p through a session server.
#[test]
fn another_file_keeps_a_plain_pane_plain_through_server() {
    another_file_keeps_the_mode_case(false, start_served_panes);
}

/// E7's body: the pane takes the mode of `on`, then opens each file under `!on`. `None` after a
/// file means the file made the pane no edit pane; the mode of `!on`, that it took the setting
/// again.
fn another_file_keeps_the_mode_case<C: CoreApi>(on: bool, start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    set_setting(on);
    let (core, waiter, cwd, layout) = start();
    let first = first_pane(&layout);
    let win = pane_window(&layout, first);
    let (mode, _) = wait_mode(&core, &waiter, first, "the first pane");
    assert_eq!(
        mode,
        mode_for(on),
        "premise: the first pane takes the setting {on}"
    );
    std::fs::write(cwd.join("other.md"), "# Other\n").expect("failed to write other.md");
    std::fs::write(cwd.join("notes.txt"), "plain notes\n").expect("failed to write notes.txt");

    set_setting(!on);
    for name in ["other.md", "notes.txt"] {
        ex_command(&core, &format!("e {name}"));
        poll_until(
            &waiter,
            &format!("premise: window {win} to show {name}"),
            || window_file(&core, win),
            |file| file.as_deref() == Some(name),
        );
        let layout = sync_settle(&core, &waiter, NEGATIVE_SETTLE);
        let after = mode_of(&layout, first);
        assert_eq!(
            after,
            Some(mode),
            "the pane must keep {mode:?} as it opens {name} under the setting {}; it is \
             {after:?}",
            !on
        );
    }
    core.shutdown().expect("shutdown should be Ok");
}

/// E8: a terminal pane whose shell exits, leaving its window on an empty buffer, takes the
/// setting.
#[test]
fn a_terminal_pane_whose_shell_exits_takes_the_setting() {
    a_terminal_pane_whose_shell_exits_case(start_panes);
}

/// E8 through a session server.
#[test]
fn a_terminal_pane_whose_shell_exits_takes_the_setting_through_server() {
    a_terminal_pane_whose_shell_exits_case(start_served_panes);
}

/// E8's body: an in-place pane shows a shell, which exits under the setting off. A timeout while
/// the session shows, with the pane's window on it, means a terminal pane keeps a mode; InPlace
/// after the exit, that the pane kept its mode through the terminal.
fn a_terminal_pane_whose_shell_exits_case<C: CoreApi>(start: fn() -> Panes<C>) {
    common::pin_default_shell();
    let _lock = hold_setting();
    set_setting(true);
    let (core, waiter, _cwd, layout) = start();
    let first = first_pane(&layout);
    let win = pane_window(&layout, first);
    let (mode, _) = wait_mode(&core, &waiter, first, "the first pane");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: the setting on gives the first pane InPlace"
    );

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
        |l| win_terminal(&core, win) == Some(id) && mode_of(l, first).is_none(),
    );

    set_setting(false);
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
                && mode_of(l, first).is_some()
        },
    );
    let after = mode_of(&layout, first);
    assert_eq!(
        after,
        Some(EditMode::Plain),
        "the terminal pane whose window comes to show a buffer must take the setting off, Plain; \
         it is {after:?}, and it was {mode:?} before the terminal"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E9: after a Neovim restart, the pane that binds takes the setting, not the mode of the pane
/// before it, whose mode a pane keeping a stale setting would show. In process alone: no case
/// measures a Neovim restart through a server's client.
#[test]
fn a_pane_bound_after_a_restart_takes_the_setting() {
    let _lock = hold_setting();
    set_setting(true);
    let (core, waiter, _cwd, layout) = start_panes();
    let first = first_pane(&layout);
    let (mode, _) = wait_mode(&core, &waiter, first, "the first pane");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: the setting on gives the first pane InPlace"
    );

    set_setting(false);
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
                .is_some_and(|a| a != first && mode_of(l, a).is_some())
        },
    );
    let pane = layout
        .active
        .expect("poll_layout returned only with an active pane");
    let after = mode_of(&layout, pane);
    assert_eq!(
        after,
        Some(EditMode::Plain),
        "the pane bound after the restart must take the setting off, Plain; it is {after:?}, \
         and the pane before the restart was {mode:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// E10: a session client reads each pane's mode from the state it takes: the first pane's, and
/// none for a preview beside it. Through a server alone, since the client is its subject. A
/// timeout on the first pane's mode means the session state carries no mode.
#[test]
fn a_client_reads_each_panes_mode_from_its_state() {
    let _lock = hold_setting();
    set_setting(true);
    let (client, waiter, cwd, layout) = start_served_panes();
    let first = first_pane(&layout);
    let win = pane_window(&layout, first);
    let layout = poll_layout(
        &client,
        &waiter,
        "the client's layout to give the first pane a mode",
        |l| mode_of(l, first).is_some(),
    );
    let mode = mode_of(&layout, first);
    assert_eq!(
        mode,
        Some(EditMode::InPlace),
        "the client must read the first pane InPlace, the setting on; it read {mode:?}"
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
                        && mode_of(l, p).is_none()
                        && l.pane(p).is_some_and(|b| in_previews(&client, b.win))
                })
        },
    );
    let after = mode_of(&layout, first);
    assert_eq!(
        after,
        Some(EditMode::InPlace),
        "beside the preview, the client must still read the first pane InPlace; it read {after:?}"
    );
    client.shutdown().expect("shutdown should be Ok");
}
