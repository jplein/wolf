//! Integration tests of where `CoreApi::place_file` puts a file by the kind of the tab's active
//! pane, `specs/cli-and-file-open.md#52-choosing-the-pane`, against a real, hermetic Neovim: an
//! active editor pane, in place or plain, opens the file and keeps its mode; an active preview
//! pane previews a Markdown file, and opens a file it cannot preview, which makes it an editor
//! pane that takes the setting; and an editor pane already on the file, in either mode, is
//! focused over an active preview of it.
//!
//! Every core of the binary reads the edit-in-place setting from the binary's hermetic
//! `wolf.sqlite`, so each case holds [`SETTING_LOCK`] for its whole run and writes the setting it
//! starts from before it starts its core. A case flips the setting before it places, to the
//! value opposite the mode it expects, so a pane that took the setting where it should have kept
//! its mode shows the wrong mode. An expected mode is computed by [`mode_for`].
//!
//! Each case takes any `CoreApi` and runs twice: `<name>` on a `WolfCore` in process, and
//! `<name>_through_server` on a `SessionClient` through a session server. The file L1 to L3 place
//! is shown by no pane before it is placed, so a pane shows it only once it is placed.
//!
//! ## Premises about the components
//!
//! - `split_by_op(.., Vertical)` from a pane A puts the new pane B right of A, active, as
//!   `pane_model_targets.rs` O1 measures ("from A in A | B, Right must name B's window").
//! - `open_preview()` previews the active edit pane in its own window, and the pane stays active,
//!   as `edit_in_place_modes.rs` E3 and E5 measure.
//! - `preview_in_other(0)` from a lone pane splits, the preview in the new pane and the source
//!   pane still active, as `edit_in_place_modes.rs` E4 measures.
//! - `preview_file` answers `0` for a readable `.txt`, as `crates/wolf-ffi/tests/preview.rs`
//!   measures, so L3's `notes.txt` cannot be previewed.

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use common::{
    ex_command, focus_pane_now, pane_window, poll_layout, poll_until, split_by_op, start_panes,
    start_served_panes, sync_settle, window_file, FlushWaiter,
};
use wolf_core::{CoreApi, EditMode, PaneId, PaneLayout, SettingsStore, SplitOrientation};

/// A core, its waiter, its cwd and its first pane's layout, as `start_panes` returns them.
type Panes<C> = (C, FlushWaiter, PathBuf, Arc<PaneLayout>);

/// How long a placement that must not change a pane further is given to change it anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The file pane A shows.
const A_FILE: &str = "a.md";

/// The Markdown file pane B previews before a file is placed.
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

/// Polls until `pane` has a mode and returns it.
fn wait_mode<C: CoreApi>(core: &C, waiter: &FlushWaiter, pane: PaneId, what: &str) -> EditMode {
    let layout = poll_layout(
        core,
        waiter,
        &format!("pane {pane} ({what}) to have a mode"),
        |l| mode_of(l, pane).is_some(),
    );
    mode_of(&layout, pane).expect("poll_layout returned only once the pane had a mode")
}

/// Whether the snapshot lists window `win` as showing a preview.
fn in_previews<C: CoreApi>(core: &C, win: i64) -> bool {
    core.read_snapshot().previews.contains_key(&win)
}

/// The file name of the source window `win` previews, by the snapshot's `previews`; `None` when
/// it shows no preview.
fn preview_source<C: CoreApi>(core: &C, win: i64) -> Option<String> {
    core.read_snapshot()
        .previews
        .get(&win)
        .and_then(|info| info.source_path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
}

/// Writes `text` to `cwd/name` and returns its path.
fn write(cwd: &Path, name: &str, text: &str) -> PathBuf {
    let path = cwd.join(name);
    std::fs::write(&path, text).unwrap_or_else(|e| panic!("failed to write {name}: {e}"));
    path
}

/// Edits `name` in Neovim's current window and waits until `win` shows it.
fn edit_in<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64, name: &str) {
    ex_command(core, &format!("e {name}"));
    poll_until(
        waiter,
        &format!("premise: window {win} to show {name}"),
        || window_file(core, win),
        |file| file.as_deref() == Some(name),
    );
}

/// Panes A and B as L2 and L3 need them: A, the first pane, on [`A_FILE`], and B, split right of
/// it and active, previewing [`DOC`] in its own window with no mode. Returns A, B and B's mode
/// before the preview.
fn a_beside_a_preview<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    cwd: &Path,
    layout: &PaneLayout,
) -> (PaneId, PaneId, EditMode) {
    write(cwd, A_FILE, "# A\n");
    write(cwd, DOC, "# Doc\n\nA paragraph.\n");
    let a = first_pane(layout);
    edit_in(core, waiter, pane_window(layout, a), A_FILE);
    let (b, layout) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let b_win = pane_window(&layout, b);
    edit_in(core, waiter, b_win, DOC);
    let b_mode = wait_mode(core, waiter, b, "B, before its preview");

    let preview = core.open_preview();
    assert!(
        preview > 0,
        "premise: open_preview on {DOC} in B previews it, but it answered {preview}"
    );
    poll_layout(
        core,
        waiter,
        &format!("premise: B ({b}) to preview {DOC} in window {b_win} with no mode, B active"),
        |l| {
            preview_source(core, b_win).as_deref() == Some(DOC)
                && mode_of(l, b).is_none()
                && l.active == Some(b)
                && l.leaves() == [a, b]
        },
    );
    (a, b, b_mode)
}

/// The active pane of `layout`, which a starter returned only once it was set.
fn first_pane(layout: &PaneLayout) -> PaneId {
    layout
        .active
        .expect("the starter returned only with an active first pane")
}

/// L1i: an active in-place pane takes the placed file and stays in place under the setting off.
#[test]
fn the_active_in_place_pane_takes_the_file() {
    the_active_editor_pane_case(true, start_panes);
}

/// L1i through a session server.
#[test]
fn the_active_in_place_pane_takes_the_file_through_server() {
    the_active_editor_pane_case(true, start_served_panes);
}

/// L1p: an active plain pane takes the placed file and stays plain under the setting on.
#[test]
fn the_active_plain_pane_takes_the_file() {
    the_active_editor_pane_case(false, start_panes);
}

/// L1p through a session server.
#[test]
fn the_active_plain_pane_takes_the_file_through_server() {
    the_active_editor_pane_case(false, start_served_panes);
}

/// L1's body: A on `a.md` and B, split right of it and active, on `b.md`, both in the mode of
/// `on`; `f.md` is placed under `!on`. `f.md` in A means the active pane was passed over for the
/// leftmost editor; the mode of `!on` on B, that B took the setting rather than keeping its mode.
fn the_active_editor_pane_case<C: CoreApi>(on: bool, start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    set_setting(on);
    let (core, waiter, cwd, layout) = start();
    write(&cwd, A_FILE, "# A\n");
    write(&cwd, "b.md", "# B\n");
    let f = write(&cwd, "f.md", "# F\n");
    let a = first_pane(&layout);
    let a_win = pane_window(&layout, a);
    edit_in(&core, &waiter, a_win, A_FILE);
    let (b, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let b_win = pane_window(&layout, b);
    edit_in(&core, &waiter, b_win, "b.md");
    let b_mode = wait_mode(&core, &waiter, b, "B");
    assert_eq!(
        b_mode,
        mode_for(on),
        "premise: B, split from A under the setting {on}, is {:?}",
        mode_for(on)
    );

    set_setting(!on);
    core.place_file(f, None, None);
    poll_until(
        &waiter,
        "f.md to open in B, the active editor pane, and A to keep a.md",
        || {
            core.sync_panes();
            (window_file(&core, a_win), window_file(&core, b_win))
        },
        |files| *files == (Some(A_FILE.to_owned()), Some("f.md".to_owned())),
    );
    let layout = sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let after = (layout.leaves(), layout.active, mode_of(&layout, b));
    assert_eq!(
        after,
        (vec![a, b], Some(b), Some(mode_for(on))),
        "after f.md opens in B, the tab must keep its panes [A, B] = [{a}, {b}], B active, and B \
         its mode {:?} under the setting {}; it has leaves, active and B's mode {after:?}",
        mode_for(on),
        !on
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// L2: a Markdown file placed while a preview pane is active is previewed there, and no pane
/// becomes an editor pane.
#[test]
fn a_markdown_file_is_previewed_in_the_active_preview_pane() {
    a_markdown_file_is_previewed_case(start_panes);
}

/// L2 through a session server.
#[test]
fn a_markdown_file_is_previewed_in_the_active_preview_pane_through_server() {
    a_markdown_file_is_previewed_case(start_served_panes);
}

/// L2's body: A on `a.md`, B previewing `doc.md` and active; `f.md` is placed at line 2. A
/// timeout with `f.md` in A means the leftmost editor was preferred to the active preview; B
/// showing `f.md` but not previewing it after the settle, that the file was opened over its
/// preview.
fn a_markdown_file_is_previewed_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    set_setting(false);
    let (core, waiter, cwd, layout) = start();
    let (a, b, _) = a_beside_a_preview(&core, &waiter, &cwd, &layout);
    let layout = core.pane_layout();
    let (a_win, b_win) = (pane_window(&layout, a), pane_window(&layout, b));
    let f = write(&cwd, "f.md", "# F\n\nThe second line is above.\n");

    core.place_file(f, Some((2, 0)), None);
    poll_until(
        &waiter,
        "B's window to preview f.md",
        || {
            core.sync_panes();
            (
                preview_source(&core, b_win),
                window_file(&core, a_win),
                window_file(&core, b_win),
            )
        },
        |(source, _, _)| source.as_deref() == Some("f.md"),
    );
    let layout = sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let after = (
        preview_source(&core, b_win),
        mode_of(&layout, b),
        window_file(&core, a_win),
        layout.leaves(),
        layout.active,
    );
    assert_eq!(
        after,
        (
            Some("f.md".to_owned()),
            None,
            Some(A_FILE.to_owned()),
            vec![a, b],
            Some(b)
        ),
        "after f.md is previewed in B, B ({b}) must still preview it with no mode, A ({a}) keep \
         a.md, and the tab keep [A, B] with B active; it has B's preview source, B's mode, A's \
         file, leaves and active {after:?}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// L3: a file the active preview pane cannot preview opens in it at its line, and the pane, now
/// an editor pane, takes the setting.
#[test]
fn a_file_the_preview_pane_cannot_show_opens_in_it() {
    a_file_the_preview_pane_cannot_show_case(start_panes);
}

/// L3 through a session server.
#[test]
fn a_file_the_preview_pane_cannot_show_opens_in_it_through_server() {
    a_file_the_preview_pane_cannot_show_case(start_served_panes);
}

/// L3's body: A on `a.md`, made under the setting off, and B previewing `doc.md` and active;
/// `notes.txt` is placed at line 2 under the setting on. A timeout with `notes.txt` in A means
/// the leftmost editor was preferred to the active preview; one with B still a preview, that no
/// open followed the declined preview.
fn a_file_the_preview_pane_cannot_show_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    set_setting(false);
    let (core, waiter, cwd, layout) = start();
    let (a, b, b_before) = a_beside_a_preview(&core, &waiter, &cwd, &layout);
    let layout = core.pane_layout();
    let (a_win, b_win) = (pane_window(&layout, a), pane_window(&layout, b));
    let notes = write(&cwd, "notes.txt", "first\nsecond\nthird\n");

    set_setting(true);
    core.place_file(notes, Some((2, 0)), None);
    let layout = poll_layout(
        &core,
        &waiter,
        "B's window to show notes.txt as an editor pane with a mode",
        |l| {
            window_file(&core, b_win).as_deref() == Some("notes.txt")
                && !in_previews(&core, b_win)
                && mode_of(l, b).is_some()
        },
    );
    let after = (
        mode_of(&layout, b),
        window_file(&core, a_win),
        layout.leaves(),
        layout.active,
    );
    assert_eq!(
        after,
        (
            Some(EditMode::InPlace),
            Some(A_FILE.to_owned()),
            vec![a, b],
            Some(b)
        ),
        "B ({b}), the preview pane notes.txt opened in, must take the setting on, InPlace, A \
         ({a}) keep a.md, and the tab keep [A, B] with B active; it has B's mode, A's file, \
         leaves and active {after:?}, and B was {b_before:?} before its preview"
    );
    poll_until(
        &waiter,
        "the cursor in B's window to be on line 2 of notes.txt, the line placed",
        || core.window_cursor(b_win).map(|c| c.cursor.line),
        |line| *line == Some(2),
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// L4i: an in-place pane on the file is focused over the active preview of it.
#[test]
fn an_in_place_pane_on_the_file_is_focused_over_the_active_preview() {
    a_pane_on_the_file_is_focused_case(true, start_panes);
}

/// L4i through a session server.
#[test]
fn an_in_place_pane_on_the_file_is_focused_over_the_active_preview_through_server() {
    a_pane_on_the_file_is_focused_case(true, start_served_panes);
}

/// L4p: a plain pane on the file is focused over the active preview of it.
#[test]
fn a_plain_pane_on_the_file_is_focused_over_the_active_preview() {
    a_pane_on_the_file_is_focused_case(false, start_panes);
}

/// L4p through a session server.
#[test]
fn a_plain_pane_on_the_file_is_focused_over_the_active_preview_through_server() {
    a_pane_on_the_file_is_focused_case(false, start_served_panes);
}

/// L4's body: A, in the mode of `on`, edits `f.md`, which B previews beside it; B is focused and
/// `f.md` is placed under `!on`. A timeout with B still active means the preview was chosen over
/// the editor pane already on the file.
fn a_pane_on_the_file_is_focused_case<C: CoreApi>(on: bool, start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    set_setting(on);
    let (core, waiter, cwd, layout) = start();
    let f = write(&cwd, "f.md", "# F\n\nA paragraph.\n");
    let a = first_pane(&layout);
    let a_win = pane_window(&layout, a);
    edit_in(&core, &waiter, a_win, "f.md");

    let previewed = core.preview_in_other(0);
    assert!(
        previewed > 0,
        "premise: preview_in_other(0) previews f.md, but it answered 0"
    );
    let layout = poll_layout(
        &core,
        &waiter,
        "premise: a second pane to preview f.md, A still active",
        |l| {
            l.leaves().len() == 2
                && l.active == Some(a)
                && l.leaves().iter().any(|&p| {
                    p != a
                        && l.pane(p).is_some_and(|b| {
                            preview_source(&core, b.win).as_deref() == Some("f.md")
                        })
                })
        },
    );
    let b = *layout
        .leaves()
        .iter()
        .find(|&&p| p != a)
        .expect("poll_layout returned only with a second leaf");
    let b_win = pane_window(&layout, b);
    focus_pane_now(&core, &waiter, b);

    set_setting(!on);
    core.place_file(f, None, None);
    poll_until(
        &waiter,
        "A, the editor pane on f.md, to be active with Neovim's current window its own",
        || {
            core.sync_panes();
            (core.pane_layout().active, core.read_snapshot().active_win)
        },
        |seen| *seen == (Some(a), Some(a_win)),
    );
    let layout = core.pane_layout();
    let after = (
        layout.leaves(),
        preview_source(&core, b_win),
        mode_of(&layout, a),
    );
    assert_eq!(
        after,
        (vec![a, b], Some("f.md".to_owned()), Some(mode_for(on))),
        "after A ({a}) is focused, the tab must keep its panes [A, B], B ({b}) still previewing \
         f.md, and A its mode {:?} under the setting {}; it has leaves, B's preview source and \
         A's mode {after:?}",
        mode_for(on),
        !on
    );
    core.shutdown().expect("shutdown should be Ok");
}
