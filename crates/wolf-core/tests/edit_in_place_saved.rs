//! Integration tests of each edit pane's saved mode, by `specs/application-state.md` §4 and §5
//! and `specs/pane-model.md#restoring-a-saved-tab`, against a real, hermetic Neovim: a capture
//! writes each edit pane's mode, Edit in Place and Edit save the tab at once, a restored tab's
//! edit leaves take their saved modes whatever the mode of the pane bound before; a lone edit
//! pane with no file gives its saved mode to the bound pane, before the model's first sync or
//! after it; and of the empty panes a restore puts where a file is missing, one saved as an edit
//! pane keeps its mode while one saved as a preview is plain.
//!
//! A case that needs the pane bound before the restore in place turns it in place by Edit in
//! Place, so a leaf that took that pane's mode shows it. An expected mode is a literal. The saved
//! tabs hold Markdown written into the core's canonical cwd; [`GONE`] is a path in it never
//! written.
//!
//! A case whose assertions hold for any client runs as `<name>` on a `WolfCore` in process and as
//! `<name>_through_server` on a `SessionClient`; a case that runs in process alone says why.
//!
//! ## Premises about the components
//!
//! - A rebuilt empty edit leaf keeps the buffer of the window it was split from, since the
//!   rebuild issues no `:edit` for an empty path, as `SessionRestoreTests`' SR1 measures on macOS.
//!   So the leaf a restore puts where `gone.md` is missing shows no `gone.md`, and the one put
//!   where a preview's source is missing shows no preview; SM7 and SM8 assert each before the
//!   modes, so a leaf that only looks restored fails as a premise.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{
    hermetic_state_dir, leaf_index, pane_edit_mode, pane_window, poll_layout, poll_until,
    split_by_op, start_core_at, start_panes, start_served_panes, turn_in_place, wait_edit_mode,
    window_file, written, FlushWaiter, Panes,
};
use wolf_core::app_state::{
    Layout, Node, Pane, PaneOrientation, Tab, TabContent, TabEntry, WindowEntry,
};
use wolf_core::{
    AppStateStore, CoreApi, EditMode, PaneId, PaneLayout, PreviewTheme, RestorePhase,
    SplitOrientation, TabId, WindowId,
};

/// The name of the file a saved tab names and the case never writes.
const GONE: &str = "gone.md";

/// The frame of the one window SM1 submits.
const FRAME: wolf_core::app_state::Frame = wolf_core::app_state::Frame {
    x: Some(10.0),
    y: Some(20.0),
    width: 800.0,
    height: 600.0,
};

/// Starts a core from `start` and waits for its first pane's mode, asserting it is plain, then
/// turns the pane in place when `on`. Returns the core, its waiter, its cwd and the first pane.
fn start_in<C: CoreApi>(on: bool, start: fn() -> Panes<C>) -> (C, FlushWaiter, PathBuf, PaneId) {
    let (core, waiter, cwd, layout) = start();
    let first = layout
        .active
        .expect("the starter returned only with an active first pane");
    let (mode, _) = wait_edit_mode(&core, &waiter, first, "the first pane");
    assert_eq!(mode, EditMode::Plain, "premise: the first pane is plain");
    if on {
        turn_in_place(&core, &waiter, first, "the first pane");
    }
    (core, waiter, cwd, first)
}

/// Writes `name` into `cwd` with a one-line body and returns its path as a saved tab holds it.
fn write_md(cwd: &Path, name: &str) -> String {
    let path = cwd.join(name);
    std::fs::write(&path, format!("# {name}\n")).unwrap_or_else(|e| panic!("writing {name}: {e}"));
    path.to_str().expect("a UTF-8 temp path").to_owned()
}

/// The path of [`GONE`] in `cwd`, asserted missing.
fn gone_path(cwd: &Path) -> String {
    let path = cwd.join(GONE);
    assert!(
        !path.exists(),
        "premise: {} must not exist, so the restore finds it missing",
        path.display()
    );
    path.to_str().expect("a UTF-8 temp path").to_owned()
}

/// A saved edit pane on `path`, in place when `in_place`.
fn edit(path: &str, in_place: bool) -> Node {
    Node::Pane(Pane::Edit {
        path: path.to_owned(),
        cursor: None,
        top_line: None,
        in_place,
        theme: PreviewTheme::Traditional,
    })
}

/// A saved preview of `path`.
fn preview(path: &str) -> Node {
    Node::Pane(Pane::Preview {
        path: path.to_owned(),
        scroll: None,
        theme: PreviewTheme::Traditional,
    })
}

/// A saved tab whose root is `left` and `right` side by side, of equal weight.
fn vertical(left: Node, right: Node) -> TabContent {
    lone(Node::Layout(Layout {
        orientation: PaneOrientation::Vertical,
        weights: vec![0.5, 0.5],
        children: vec![left, right],
    }))
}

/// A saved tab whose root is `root`.
fn lone(root: Node) -> TabContent {
    TabContent {
        root: Some(root),
        ..TabContent::default()
    }
}

/// Polls until the restore has ended and every leaf has a mode, asserts it ended `Restored` with
/// `leaves` leaves, and returns the layout.
fn wait_restored<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    what: &str,
    leaves: usize,
) -> Arc<PaneLayout> {
    let layout = poll_layout(
        core,
        waiter,
        &format!("the restore of {what} to end and every leaf to have a mode"),
        |l| {
            matches!(l.restore, RestorePhase::Restored | RestorePhase::Failed)
                && l.leaves().iter().all(|&p| pane_edit_mode(l, p).is_some())
        },
    );
    assert_eq!(
        (layout.restore, layout.leaves().len()),
        (RestorePhase::Restored, leaves),
        "premise: the restore of {what} must end Restored with {leaves} leaves; read the phase \
         and the leaf count of {layout:?}"
    );
    layout
}

/// Each leaf's mode, depth-first.
fn leaf_modes(layout: &PaneLayout) -> Vec<Option<EditMode>> {
    layout
        .leaves()
        .iter()
        .map(|&p| pane_edit_mode(layout, p))
        .collect()
}

/// Polls until every leaf's window shows a file, and returns each file, depth-first.
fn leaf_files<C: CoreApi>(core: &C, waiter: &FlushWaiter, layout: &PaneLayout) -> Vec<String> {
    poll_until(
        waiter,
        "every restored leaf's window to show a file",
        || {
            layout
                .leaves()
                .iter()
                .map(|&p| window_file(core, pane_window(layout, p)))
                .collect::<Vec<_>>()
        },
        |files| files.iter().all(Option::is_some),
    )
    .into_iter()
    .flatten()
    .collect()
}

/// The saved panes of `tab`, depth-first.
fn saved_panes(tab: &Tab) -> Vec<Pane> {
    tab.content
        .root
        .as_ref()
        .map(|root| root.panes().into_iter().cloned().collect())
        .unwrap_or_default()
}

/// Whether `pane` is a saved edit pane whose `in_place` is `in_place`.
fn is_edit(pane: Option<&Pane>, in_place: bool) -> bool {
    matches!(pane, Some(Pane::Edit { in_place: i, .. }) if *i == in_place)
}

/// Splits `first`'s pane and waits for the split's mode, asserting it is `Plain`, then turns it
/// in place by Edit in Place. Returns the split.
fn split_and_edit_in_place<C: CoreApi>(core: &C, waiter: &FlushWaiter, first: PaneId) -> PaneId {
    let (second, _) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let (mode, _) = wait_edit_mode(core, waiter, second, "the split");
    assert_eq!(
        mode,
        EditMode::Plain,
        "premise: a split of the plain pane {first} is Plain"
    );
    turn_in_place(core, waiter, second, "the split");
    second
}

/// SM1: a capture writes each edit pane's mode, one in place and one plain, to the store a tab
/// is attached to.
#[test]
fn each_edit_panes_mode_is_captured() {
    each_edit_panes_mode_is_captured_case(start_panes);
}

/// SM1 through a session server, whose capture the client posts.
#[test]
fn each_edit_panes_mode_is_captured_through_server() {
    each_edit_panes_mode_is_captured_case(start_served_panes);
}

/// SM1's body, on a core from `start`.
fn each_edit_panes_mode_is_captured_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, _cwd, first) = start_in(false, start);
    let state = tempfile::tempdir_in(hermetic_state_dir())
        .expect("failed to create the store's dir in the throwaway state dir");
    let store = AppStateStore::open(state.path());
    let id = TabId::random();
    core.save_tab_to(store.clone(), id);
    store.submit(
        vec![WindowEntry {
            id: WindowId::random(),
            frame: FRAME,
            active_tab: 0,
            minimized: false,
            tabs: vec![TabEntry::Core(id)],
        }],
        vec![vec![0]],
    );

    let second = split_and_edit_in_place(&core, &waiter, first);
    let layout = core.pane_layout();
    let (at_first, at_second) = (leaf_index(&layout, first), leaf_index(&layout, second));
    let tab = poll_until(
        &waiter,
        &format!("the written tab's pane {at_second}, the split in place, to be in place"),
        || written(&core, &store),
        |tab| {
            tab.as_ref()
                .is_some_and(|tab| is_edit(saved_panes(tab).get(at_second), true))
        },
    )
    .expect("poll_until returned only once a tab was written");
    let panes = saved_panes(&tab);
    assert!(
        is_edit(panes.get(at_first), false),
        "the plain pane {first}, written at index {at_first}, must be an edit pane with \
         in_place false beside the in-place split at {at_second}; written panes: {panes:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// Splits `first`'s plain pane and polls, syncing, until the posted tab holds two plain edit
/// panes. Returns the split, its leaf index and the posted panes.
fn split_and_post<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    first: PaneId,
) -> (PaneId, usize, Option<Vec<Pane>>) {
    let (second, _) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let (mode, _) = wait_edit_mode(core, waiter, second, "the split");
    assert_eq!(
        mode,
        EditMode::Plain,
        "premise: a split of the plain pane {first} is Plain"
    );
    let before = poll_until(
        waiter,
        "the posted tab to hold two plain edit panes",
        || {
            core.sync_panes();
            core.saved_tab().map(|tab| saved_panes(&tab))
        },
        |panes| {
            panes.as_ref().is_some_and(|panes| {
                panes.len() == 2 && panes.iter().all(|p| is_edit(Some(p), false))
            })
        },
    );
    (second, leaf_index(&core.pane_layout(), second), before)
}

/// SM2: Edit in Place saves the tab itself, with no sync after it. In process alone: it reads the
/// posted tab with no sync between, and a server syncs on its own wakes.
#[test]
fn edit_in_place_saves_the_tab_at_once() {
    let (core, waiter, _cwd, first) = start_in(false, start_panes);
    let (second, at_second, before) = split_and_post(&core, &waiter, first);
    poll_until(
        &waiter,
        "premise: Neovim's current buffer, the split's, to be Markdown",
        || core.is_markdown_active(),
        |markdown| *markdown,
    );

    let changed = core.edit_in_place();
    assert!(
        changed,
        "premise: Edit in Place with the split {second} active turns it in place; it answered \
         false"
    );
    let after = core.saved_tab().map(|tab| saved_panes(&tab));
    assert!(
        after
            .as_ref()
            .is_some_and(|panes| is_edit(panes.get(at_second), true)),
        "with no sync after Edit in Place, the posted tab's pane {at_second}, the split it turned, \
         must be in place; posted before it: {before:?}, after it: {after:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SM2e: Edit from a pane in place saves the tab itself, with no sync after it. In process alone,
/// as SM2.
#[test]
fn edit_from_a_pane_in_place_saves_the_tab_at_once() {
    let (core, waiter, _cwd, first) = start_in(false, start_panes);
    let (second, at_second, _) = split_and_post(&core, &waiter, first);
    turn_in_place(&core, &waiter, second, "the split");
    let before = poll_until(
        &waiter,
        &format!("premise: the posted tab's pane {at_second}, the split, to be in place"),
        || {
            core.sync_panes();
            core.saved_tab().map(|tab| saved_panes(&tab))
        },
        |panes| {
            panes
                .as_ref()
                .is_some_and(|panes| is_edit(panes.get(at_second), true))
        },
    );

    let bufnr = core.edit_source();
    assert!(
        bufnr > 0,
        "premise: Edit with the split {second}, in place, active makes it plain and answers its \
         buffer; it answered {bufnr}"
    );
    let after = core.saved_tab().map(|tab| saved_panes(&tab));
    assert!(
        after
            .as_ref()
            .is_some_and(|panes| is_edit(panes.get(at_second), false)),
        "with no sync after Edit, the posted tab's pane {at_second}, the split it made plain, must \
         be plain; posted before it: {before:?}, after it: {after:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SM3: `Vertical[a.md plain, b.md in place]` restores with those modes over a bound pane in
/// place.
#[test]
fn saved_modes_win_over_the_bound_panes_mode() {
    saved_modes_win_over_the_bound_panes_mode_case(start_panes);
}

/// SM3 through a session server.
#[test]
fn saved_modes_win_over_the_bound_panes_mode_through_server() {
    saved_modes_win_over_the_bound_panes_mode_case(start_served_panes);
}

/// SM3's body: the first pane is turned in place, then `Vertical[a.md plain, b.md in place]` is
/// restored. A leaf that took the bound pane's mode, or the mode a new pane takes, shows the other.
fn saved_modes_win_over_the_bound_panes_mode_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, cwd, _first) = start_in(true, start);
    let (a, b) = (write_md(&cwd, "a.md"), write_md(&cwd, "b.md"));
    core.restore_panes(&vertical(edit(&a, false), edit(&b, true)));

    let layout = wait_restored(&core, &waiter, "a.md plain and b.md in place", 2);
    let files = leaf_files(&core, &waiter, &layout);
    assert_eq!(
        files,
        ["a.md", "b.md"],
        "premise: the restored leaves show a.md and b.md, depth-first"
    );
    let modes = leaf_modes(&layout);
    assert_eq!(
        modes,
        [Some(EditMode::Plain), Some(EditMode::InPlace)],
        "over a bound pane in place, the leaves saved plain and in place must restore Plain and \
         InPlace; read each leaf's mode, depth-first"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SM5: restored after the model's first sync, a lone edit pane with no file gives the bound
/// pane its saved mode, which replaces the mode that pane has taken.
#[test]
fn a_lone_empty_edit_pane_gives_the_bound_pane_its_saved_mode() {
    a_lone_empty_edit_pane_case(start_panes);
}

/// SM5 through a session server.
#[test]
fn a_lone_empty_edit_pane_gives_the_bound_pane_its_saved_mode_through_server() {
    a_lone_empty_edit_pane_case(start_served_panes);
}

/// SM5's body, on a core from `start`.
fn a_lone_empty_edit_pane_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, _cwd, first) = start_in(false, start);
    core.restore_panes(&lone(edit("", true)));

    let layout = wait_restored(&core, &waiter, "a lone empty edit pane in place", 1);
    let seen = (layout.leaves(), pane_edit_mode(&layout, first));
    assert_eq!(
        seen,
        (vec![first], Some(EditMode::InPlace)),
        "the lone empty edit pane rebuilds nothing, so the leaves must be the bound pane {first} \
         alone, and it must take the saved InPlace over the Plain it had; read the leaves and \
         {first}'s mode"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SM6: restored before the model's first sync, a lone edit pane with no file gives the pane
/// that binds first its saved mode. In process alone: a server makes the first sync itself.
#[test]
fn a_lone_empty_edit_pane_restored_before_the_first_sync_takes_its_saved_mode() {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd);
    core.restore_panes(&lone(edit("", true)));

    let layout = wait_restored(&core, &waiter, "a lone empty edit pane in place", 1);
    let modes = leaf_modes(&layout);
    assert_eq!(
        modes,
        [Some(EditMode::InPlace)],
        "the one pane must take the saved InPlace; Plain means it took the mode a new pane \
         takes. Read the leaf's mode"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SM7: an edit pane whose file is missing restores as an empty edit pane in its saved mode.
#[test]
fn an_edit_pane_whose_file_is_missing_keeps_its_saved_mode() {
    a_missing_file_case(start_panes);
}

/// SM7 through a session server.
#[test]
fn an_edit_pane_whose_file_is_missing_keeps_its_saved_mode_through_server() {
    a_missing_file_case(start_served_panes);
}

/// SM7's body, on a core from `start`.
fn a_missing_file_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, cwd, _first) = start_in(false, start);
    let (gone, a) = (gone_path(&cwd), write_md(&cwd, "a.md"));
    core.restore_panes(&vertical(edit(&gone, true), edit(&a, false)));

    let layout = wait_restored(&core, &waiter, "gone.md in place and a.md plain", 2);
    let files = leaf_files(&core, &waiter, &layout);
    assert!(
        files[0] != GONE && files[1] == "a.md",
        "premise: leaf 0 is an empty pane, showing no {GONE}, and leaf 1 shows a.md; the leaves \
         show {files:?}"
    );
    let modes = leaf_modes(&layout);
    assert_eq!(
        modes,
        [Some(EditMode::InPlace), Some(EditMode::Plain)],
        "the empty pane put where the in-place {GONE} is missing must keep InPlace, and a.md \
         restore Plain; read each leaf's mode, depth-first"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SM8: the empty pane a restore puts where a preview's source is missing is plain.
#[test]
fn an_empty_pane_in_place_of_a_missing_preview_is_plain() {
    a_missing_preview_case(start_panes);
}

/// SM8 through a session server.
#[test]
fn an_empty_pane_in_place_of_a_missing_preview_is_plain_through_server() {
    a_missing_preview_case(start_served_panes);
}

/// SM8's body, on a core from `start`. The first pane is turned in place before the restore, so
/// leaf 0 InPlace took the bound pane's mode.
fn a_missing_preview_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let (core, waiter, cwd, _first) = start_in(true, start);
    let (gone, a) = (gone_path(&cwd), write_md(&cwd, "a.md"));
    core.restore_panes(&vertical(preview(&gone), edit(&a, false)));

    let layout = wait_restored(&core, &waiter, "a preview of gone.md and a.md plain", 2);
    let files = leaf_files(&core, &waiter, &layout);
    let win = pane_window(&layout, layout.leaves()[0]);
    let previewed = core.read_snapshot().previews.contains_key(&win);
    assert!(
        !previewed && files[0] != GONE && files[1] == "a.md",
        "premise: leaf 0 is an empty edit pane, showing no preview and no {GONE}, and leaf 1 \
         shows a.md; leaf 0's window {win} previews: {previewed}, the leaves show {files:?}"
    );
    let modes = leaf_modes(&layout);
    assert_eq!(
        modes,
        [Some(EditMode::Plain), Some(EditMode::Plain)],
        "the empty pane put where the preview's source is missing must be Plain, and a.md its \
         saved Plain; read each leaf's mode, depth-first"
    );
    core.shutdown().expect("shutdown should be Ok");
}
