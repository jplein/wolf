//! Integration tests of Toggle Edit in Place and its menu checkmark, by
//! `specs/pane-model.md#toggle-edit-in-place`, against a real, hermetic Neovim: the four rows of
//! the spec's table, no edit pane active with a preview and with the drawer, two edit panes of
//! which only the active one changes, and the checkmark in each of those states.
//!
//! Every core of the binary reads the edit-in-place setting from the binary's hermetic
//! `wolf.sqlite`, so each case holds [`SETTING_LOCK`] for its whole run and writes the setting it
//! starts from before it starts its core. The setting a toggle leaves is read back through a
//! store of the test's own. An expected mode is a literal, never the `EditMode::from_setting`
//! under test.
//!
//! Every case takes any `CoreApi` and runs twice: `<name>` on a `WolfCore` in process, and
//! `<name>_through_server` on a `SessionClient` through a session server. A client takes the
//! session state before the reply of the request it sent, so a case reads the layout as soon as
//! the toggle returns.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use common::{
    ex_command, focus_pane_now, pane_window, poll_layout, poll_until, split_by_op, start_panes,
    start_served_panes, sync_settle, window_file, FlushWaiter, FLUSH_TIMEOUT,
};
use wolf_core::{
    CoreApi, EditInPlaceToggle, EditMode, PaneId, PaneLayout, SettingsStore, SplitOrientation,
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

/// A store on the binary's hermetic `wolf.sqlite`, which every core of the binary reads.
fn settings() -> SettingsStore {
    SettingsStore::open(&common::hermetic_state_dir())
}

/// The mode of `pane` in `layout`; `None` when it has none or is not bound.
fn mode_of(layout: &PaneLayout, pane: PaneId) -> Option<EditMode> {
    layout.pane(pane).and_then(|p| p.edit_mode)
}

/// Polls until `pane` has a mode and returns it, so a wrong mode fails at once.
fn wait_mode<C: CoreApi>(core: &C, waiter: &FlushWaiter, pane: PaneId, what: &str) -> EditMode {
    let layout = poll_layout(
        core,
        waiter,
        &format!("pane {pane} ({what}) to have a mode"),
        |l| mode_of(l, pane).is_some(),
    );
    mode_of(&layout, pane).expect("poll_layout returned only once the pane had a mode")
}

/// Starts a core from `start` under the setting `on` and waits for its first pane's mode,
/// asserting it is `expected`. Returns the core, its waiter, its cwd and the first pane.
fn start_in<C: CoreApi>(
    on: bool,
    expected: EditMode,
    start: fn() -> Panes<C>,
) -> (C, FlushWaiter, PathBuf, PaneId) {
    settings().set_edit_in_place(on);
    let (core, waiter, cwd, layout) = start();
    let first = layout
        .active
        .expect("the starter returned only with an active first pane");
    let mode = wait_mode(&core, &waiter, first, "the first pane");
    assert_eq!(
        mode, expected,
        "premise: the setting {on} gives the first pane {expected:?}"
    );
    (core, waiter, cwd, first)
}

/// Writes [`DOC`] into `cwd`, edits it in `pane`'s window, previews it in place and waits until
/// the pane shows the preview with no mode.
fn preview_doc<C: CoreApi>(core: &C, waiter: &FlushWaiter, cwd: &Path, pane: PaneId) {
    let win = pane_window(&core.pane_layout(), pane);
    std::fs::write(cwd.join(DOC), "# Doc\n\nA paragraph.\n").expect("failed to write doc.md");
    ex_command(core, &format!("e {DOC}"));
    poll_until(
        waiter,
        &format!("premise: window {win} to show {DOC}"),
        || window_file(core, win),
        |file| file.as_deref() == Some(DOC),
    );
    let preview = core.open_preview();
    assert!(
        preview > 0,
        "premise: open_preview on {DOC} previews it, but it answered {preview}"
    );
    poll_layout(
        core,
        waiter,
        &format!("pane {pane} to show a preview in window {win} with no mode"),
        |l| core.read_snapshot().previews.contains_key(&win) && mode_of(l, pane).is_none(),
    );
}

/// Asserts that the checkmark reads `expected` in `state`, which the message names.
fn assert_checkmark<C: CoreApi>(core: &C, state: &str, expected: bool) {
    let checked = core.is_edit_in_place_active();
    assert_eq!(
        checked, expected,
        "{state}: the checkmark must be {expected}; it is {checked}"
    );
}

/// T1: the spec table's first row: the setting off, a plain pane.
#[test]
fn toggle_turns_a_plain_pane_in_place_and_the_setting_on() {
    toggle_row_case((false, false), (EditMode::InPlace, true), start_panes);
}

/// T1 through a session server.
#[test]
fn toggle_turns_a_plain_pane_in_place_and_the_setting_on_through_server() {
    toggle_row_case(
        (false, false),
        (EditMode::InPlace, true),
        start_served_panes,
    );
}

/// T2: the second row: the setting on, an in-place pane.
#[test]
fn toggle_turns_an_in_place_pane_plain_and_the_setting_off() {
    toggle_row_case((true, true), (EditMode::Plain, false), start_panes);
}

/// T2 through a session server.
#[test]
fn toggle_turns_an_in_place_pane_plain_and_the_setting_off_through_server() {
    toggle_row_case((true, true), (EditMode::Plain, false), start_served_panes);
}

/// T3: the third row: the setting on, a plain pane.
#[test]
fn toggle_turns_a_plain_pane_in_place_under_the_setting_on() {
    toggle_row_case((false, true), (EditMode::InPlace, true), start_panes);
}

/// T3 through a session server.
#[test]
fn toggle_turns_a_plain_pane_in_place_under_the_setting_on_through_server() {
    toggle_row_case((false, true), (EditMode::InPlace, true), start_served_panes);
}

/// T4: the fourth row: the setting off, an in-place pane.
#[test]
fn toggle_turns_an_in_place_pane_plain_under_the_setting_off() {
    toggle_row_case((true, false), (EditMode::Plain, false), start_panes);
}

/// T4 through a session server.
#[test]
fn toggle_turns_an_in_place_pane_plain_under_the_setting_off_through_server() {
    toggle_row_case((true, false), (EditMode::Plain, false), start_served_panes);
}

/// T1 to T4's body: the first pane takes its mode under `made_on`, the row's setting
/// `setting_before` is written, and the toggle must leave the pane `pane_after` and the setting
/// `setting_after`, and answer so.
fn toggle_row_case<C: CoreApi>(
    (made_on, setting_before): (bool, bool),
    (pane_after, setting_after): (EditMode, bool),
    start: fn() -> Panes<C>,
) {
    let _lock = hold_setting();
    let pane_before = if made_on {
        EditMode::InPlace
    } else {
        EditMode::Plain
    };
    let (core, _waiter, _cwd, first) = start_in(made_on, pane_before, start);
    settings().set_edit_in_place(setting_before);

    let answer = core.toggle_edit_in_place();
    let after = mode_of(&core.pane_layout(), first);
    let stored = settings().edit_in_place();
    assert_eq!(
        (answer, after, stored),
        (
            EditInPlaceToggle {
                pane_changed: true,
                setting: setting_after
            },
            Some(pane_after),
            setting_after
        ),
        "from the setting {setting_before} and the active pane {pane_before:?}, the toggle must \
         answer a changed pane and the setting {setting_after}, leave the pane {pane_after:?} and \
         store {setting_after}; it answered {answer:?}, left the pane {after:?} and stored \
         {stored}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// T5: with a preview pane active, the toggle flips the setting and changes no pane.
#[test]
fn toggle_with_a_preview_active_flips_the_setting() {
    toggle_with_a_preview_active_case(start_panes);
}

/// T5 through a session server.
#[test]
fn toggle_with_a_preview_active_flips_the_setting_through_server() {
    toggle_with_a_preview_active_case(start_served_panes);
}

/// T5's body, on a core from `start`.
fn toggle_with_a_preview_active_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let (core, waiter, cwd, first) = start_in(false, EditMode::Plain, start);
    preview_doc(&core, &waiter, &cwd, first);

    let answer = core.toggle_edit_in_place();
    let after = mode_of(&core.pane_layout(), first);
    let stored = settings().edit_in_place();
    assert_eq!(
        (answer, after, stored),
        (
            EditInPlaceToggle {
                pane_changed: false,
                setting: true
            },
            None,
            true
        ),
        "with the preview pane {first} active and the setting off, the toggle must answer no \
         changed pane and the setting on, leave the preview with no mode and store on; it \
         answered {answer:?}, left the pane {after:?} and stored {stored}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// T6: with the drawer active, the toggle flips the setting and changes no pane, the tree's
/// in-place pane included, and the checkmark follows the setting rather than the tree's pane.
#[test]
fn toggle_with_the_drawer_active_flips_the_setting() {
    toggle_with_the_drawer_active_case(start_panes);
}

/// T6 through a session server.
#[test]
fn toggle_with_the_drawer_active_flips_the_setting_through_server() {
    toggle_with_the_drawer_active_case(start_served_panes);
}

/// T6's body, on a core from `start`.
fn toggle_with_the_drawer_active_case<C: CoreApi>(start: fn() -> Panes<C>) {
    common::pin_default_shell();
    let _lock = hold_setting();
    let (core, waiter, _cwd, first) = start_in(true, EditMode::InPlace, start);
    assert!(
        core.toggle_terminal(),
        "premise: toggle_terminal must start the drawer's shell"
    );
    let layout = poll_layout(&core, &waiter, "the drawer to bind and be active", |l| {
        l.drawer.is_some() && l.active == l.drawer
    });
    let drawer = layout
        .drawer
        .expect("poll_layout returned only with the drawer bound");

    let answer = core.toggle_edit_in_place();
    let layout = core.pane_layout();
    let (after, drawer_mode) = (mode_of(&layout, first), mode_of(&layout, drawer));
    let stored = settings().edit_in_place();
    assert_eq!(
        (answer, after, drawer_mode, stored),
        (
            EditInPlaceToggle {
                pane_changed: false,
                setting: false
            },
            Some(EditMode::InPlace),
            None,
            false
        ),
        "with the drawer {drawer} active and the setting on, the toggle must answer no changed \
         pane and the setting off, leave the tree pane {first} InPlace and the drawer with no \
         mode, and store off; it answered {answer:?}, left {first} {after:?} and the drawer \
         {drawer_mode:?}, and stored {stored}"
    );
    assert_checkmark(&core, "the drawer active, the setting off", false);
    settings().set_edit_in_place(true);
    assert_checkmark(&core, "the drawer active, the setting on", true);
    core.shutdown().expect("shutdown should be Ok");
}

/// T7: with two edit panes, the toggle changes the active one alone, and the checkmark follows
/// whichever of them is active.
#[test]
fn toggle_changes_the_active_pane_alone() {
    toggle_changes_the_active_pane_alone_case(start_panes);
}

/// T7 through a session server.
#[test]
fn toggle_changes_the_active_pane_alone_through_server() {
    toggle_changes_the_active_pane_alone_case(start_served_panes);
}

/// T7's body, on a core from `start`. The other pane InPlace after the settle means a pane took
/// the setting again once the toggle turned it on.
fn toggle_changes_the_active_pane_alone_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let (core, waiter, _cwd, first) = start_in(false, EditMode::Plain, start);
    let (second, _) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let mode = wait_mode(&core, &waiter, second, "the split");
    assert_eq!(
        mode,
        EditMode::Plain,
        "premise: a split of a plain pane is Plain"
    );

    let answer = core.toggle_edit_in_place();
    assert_eq!(
        answer,
        EditInPlaceToggle {
            pane_changed: true,
            setting: true
        },
        "with the plain pane {second} active and the setting off, the toggle must answer a \
         changed pane and the setting on; it answered {answer:?}"
    );
    // A server syncs its panes only on its core's wakes, so make Neovim report before the settle.
    waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || ex_command(&core, "redraw!"));
    let layout = sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let seen = (
        layout.active,
        mode_of(&layout, second),
        mode_of(&layout, first),
    );
    assert_eq!(
        seen,
        (Some(second), Some(EditMode::InPlace), Some(EditMode::Plain)),
        "after the toggle and a settle, the active pane {second} must be InPlace and the other \
         pane {first} still Plain; the active pane, {second}'s mode and {first}'s are {seen:?}"
    );
    assert_checkmark(&core, "the in-place one of two active", true);
    focus_pane_now(&core, &waiter, first);
    assert_checkmark(&core, "the plain one of two active, the setting on", false);
    core.shutdown().expect("shutdown should be Ok");
}

/// K1: the checkmark follows the active edit pane's mode, else the setting: unchecked for a
/// plain pane under either setting, checked for an in-place one under either, and the setting's
/// value with a preview active.
#[test]
fn the_checkmark_follows_the_active_pane_else_the_setting() {
    the_checkmark_case(start_panes);
}

/// K2: K1 through a session server.
#[test]
fn the_checkmark_follows_the_active_pane_else_the_setting_through_server() {
    the_checkmark_case(start_served_panes);
}

/// K1 and K2's body, on a core from `start`. Each step's message names the state it reads, so a
/// step that answers the setting where the pane's mode should win fails at "set on".
fn the_checkmark_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let (core, waiter, cwd, first) = start_in(false, EditMode::Plain, start);
    assert_checkmark(&core, "a plain pane active, the setting off", false);
    settings().set_edit_in_place(true);
    assert_checkmark(&core, "a plain pane active, the setting on", false);

    let answer = core.toggle_edit_in_place();
    assert_eq!(
        answer,
        EditInPlaceToggle {
            pane_changed: true,
            setting: true
        },
        "premise: the toggle on a plain pane under the setting on turns it in place and leaves \
         the setting on; it answered {answer:?}"
    );
    assert_checkmark(&core, "an in-place pane active, the setting on", true);
    settings().set_edit_in_place(false);
    assert_checkmark(&core, "an in-place pane active, the setting off", true);

    preview_doc(&core, &waiter, &cwd, first);
    assert_checkmark(&core, "a preview active, the setting off", false);
    settings().set_edit_in_place(true);
    assert_checkmark(&core, "a preview active, the setting on", true);
    core.shutdown().expect("shutdown should be Ok");
}
