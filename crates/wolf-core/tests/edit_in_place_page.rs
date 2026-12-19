//! Integration tests of the page core publishes for an edit pane that edits in place, by
//! `specs/architecture.md#output-preview-core--front-end`, against a real, hermetic Neovim: the
//! entry `Snapshot::in_place` holds for the pane's window and the body `Snapshot::preview_bodies`
//! holds for its buffer, with the unit table of the buffer's text it carries; their coming and
//! going with the pane's mode, the window's buffer and filetype, the window closing and a
//! nameless buffer; the body a preview shares; the window's own cursor; the Markdown
//! notifications Neovim sends; a Neovim restart; the page's images; and the body's unit table and
//! tags as the buffer's lines change.
//!
//! Every core of the binary reads the edit-in-place setting from the binary's hermetic
//! `wolf.sqlite`, so each case holds [`SETTING_LOCK`] for its whole run and writes the setting it
//! starts from before it starts its core.
//!
//! A poll calls `sync_panes` before it reads the snapshot, since an in-process core advances its
//! pane model, and so tells Neovim which windows edit in place, only on its caller's thread. A
//! page that must stay away is read after [`sync_settle`] for [`NEGATIVE_SETTLE`].
//!
//! A case whose assertions hold for any client takes any `CoreApi` and runs twice: `<name>` on a
//! `WolfCore` in process, and `<name>_through_server` on a `SessionClient` through a session
//! server. I11 runs in process alone: its subject is the first sync after a restart, which it
//! makes on its own thread, while a server syncs on its own wakes.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim with `tools/nvim-probe.sh`.
//!
//! - P-a: `:set filetype` fires `FileType` and none of `BufEnter`, `BufWinEnter`, `BufFilePost`,
//!   `WinEnter`, `WinNew`, `WinClosed` or `BufWinLeave`, so I4's `:set ft=text` reaches core
//!   through `FileType` alone.
//! - P-b: a typed `:enew` shows a nameless buffer, which `:setfiletype markdown` makes Markdown
//!   and `:file` names, firing `BufFilePost` (I10).
//! - P-c: the window a split makes starts at the cursor of the window it split (I8).
//! - P-d: a restarted Neovim gives its first window the handle the dead one's first window had,
//!   so I11's pane binds after the restart to the handle it had before. I11 asserts it.
//! - `preview_in_other(0)` splits a pane for the preview and keeps the source's window active, as
//!   `preview_push.rs` relies on too, so I6's toggle flips the source's pane.

mod common;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use common::{
    count_notifications, ex_command, focus_pane_now, grid_of_win, insert_text, key,
    notification_count, pane_window, poll_layout, poll_until, probe_values, self_sigkill,
    split_by_op, start_panes, start_served_panes, sync_settle, type_str, window_file, FlushWaiter,
};
use wolf_core::markdown::{preview_page, PreviewTheme};
use wolf_core::preview::link::base_uri_for;
use wolf_core::{
    CoreApi, EditMode, InPlaceInfo, InputEvent, Key, Liveness, MarkdownCursor, PaneId, PaneLayout,
    PaneOp, SettingsStore, SplitOrientation,
};

/// A core, its waiter, its cwd and its first pane's layout, as `start_panes` returns them.
type Panes<C> = (C, FlushWaiter, PathBuf, Arc<PaneLayout>);

/// A body as `(version, tick, html)`.
type Body = (u64, u64, String);

/// How long a page that must not come, or a body that must not be rendered again, is given to
/// do so anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The Markdown file every case's start writes into its cwd.
const DOC: &str = "doc.md";

/// [`DOC`]'s text. Its third line is `alpha`.
const DOC_TEXT: &str = "# Page Heading\n\nalpha\nbravo\ncharlie\n";

/// The text of [`DOC_TEXT`]'s heading, which a body rendered from it holds.
const HEADING: &str = "Page Heading";

/// A file that is not Markdown.
const NOTES: &str = "notes.txt";

/// The bytes of I12's image beside [`DOC`].
const IMG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nbeside the page";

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

/// A started case: its core, its waiter, its cwd holding [`DOC`], and its first pane and that
/// pane's window.
struct Case<C> {
    core: C,
    waiter: FlushWaiter,
    cwd: PathBuf,
    pane: PaneId,
    win: i64,
}

/// Writes the setting `on`, starts a core from `start`, writes [`DOC`] into its cwd and waits for
/// the first pane's mode, which must be the setting's. The caller holds [`SETTING_LOCK`].
fn start_case<C: CoreApi>(on: bool, start: fn() -> Panes<C>) -> Case<C> {
    set_setting(on);
    let (core, waiter, cwd, layout) = start();
    std::fs::write(cwd.join(DOC), DOC_TEXT).expect("failed to write doc.md");
    let pane = layout
        .active
        .expect("the starter returned only with an active first pane");
    let win = pane_window(&layout, pane);
    let layout = poll_layout(&core, &waiter, "the first pane to have a mode", |l| {
        l.pane(pane).and_then(|p| p.edit_mode).is_some()
    });
    let mode = layout.pane(pane).and_then(|p| p.edit_mode);
    let expected = if on {
        EditMode::InPlace
    } else {
        EditMode::Plain
    };
    assert_eq!(
        mode,
        Some(expected),
        "premise: the setting {on} gives the first pane {expected:?}"
    );
    Case {
        core,
        waiter,
        cwd,
        pane,
        win,
    }
}

/// A cursor at 1-based `line` and 0-based character column `col`.
fn at(line: u32, col: u32) -> MarkdownCursor {
    MarkdownCursor { line, col }
}

/// Window `win`'s in-place entry, as the snapshot holds it.
fn entry_of<C: CoreApi>(core: &C, win: i64) -> Option<InPlaceInfo> {
    core.read_snapshot().in_place.get(&win).cloned()
}

/// Buffer `bufnr`'s body, as `preview_body` answers it.
fn body_of<C: CoreApi>(core: &C, bufnr: i64) -> Option<Body> {
    core.preview_body(bufnr)
        .map(|b| (b.version, b.tick, b.body.to_string()))
}

/// Re-runs `observe` as `poll_until` does, calling `sync_panes` before each try.
fn poll_synced<C: CoreApi, T: std::fmt::Debug>(
    core: &C,
    waiter: &FlushWaiter,
    desc: &str,
    observe: impl Fn(&C) -> T,
    done: impl Fn(&T) -> bool,
) -> T {
    poll_until(
        waiter,
        desc,
        || {
            core.sync_panes();
            observe(core)
        },
        done,
    )
}

/// Polls until window `win` has an in-place entry that `done` accepts, and returns it.
fn wait_entry<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    win: i64,
    desc: &str,
    done: impl Fn(&InPlaceInfo) -> bool,
) -> InPlaceInfo {
    poll_synced(
        core,
        waiter,
        &format!("window {win}'s in-place entry {desc}"),
        |c| entry_of(c, win),
        |e| e.as_ref().is_some_and(&done),
    )
    .expect("poll_until returned only once the entry was there")
}

/// Polls until window `win`'s in-place entry has `cursor`, and returns the entry.
fn wait_cursor<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    win: i64,
    cursor: MarkdownCursor,
    what: &str,
) -> InPlaceInfo {
    wait_entry(
        core,
        waiter,
        win,
        &format!("to carry {cursor:?} {what}"),
        |e| e.cursor == cursor,
    )
}

/// Polls until buffer `bufnr` has a body that `done` accepts, and returns it.
fn wait_body<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    bufnr: i64,
    desc: &str,
    done: impl Fn(&Body) -> bool,
) -> Body {
    poll_synced(
        core,
        waiter,
        &format!("buffer {bufnr}'s body {desc}"),
        |c| body_of(c, bufnr),
        |b| b.as_ref().is_some_and(&done),
    )
    .expect("poll_until returned only once the body was there")
}

/// Polls until window `win` has an in-place entry for `bufnr` and `bufnr` a body holding
/// [`HEADING`], and returns both. `what` names the step.
fn wait_page<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    win: i64,
    bufnr: i64,
    what: &str,
) -> (InPlaceInfo, Body) {
    let entry = wait_entry(
        core,
        waiter,
        win,
        &format!("for buffer {bufnr} {what}"),
        |e| e.source_bufnr == bufnr,
    );
    let body = wait_body(
        core,
        waiter,
        bufnr,
        &format!("holding {HEADING:?} {what}"),
        |b| b.2.contains(HEADING),
    );
    (entry, body)
}

/// Polls until window `win` has no in-place entry and `bufnr` no body. `what` names the step; the
/// last observation on a timeout is the entry and the body's version, so it says which stayed.
fn wait_page_gone<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64, bufnr: i64, what: &str) {
    poll_synced(
        core,
        waiter,
        &format!("window {win}'s in-place entry and buffer {bufnr}'s body to go {what}"),
        |c| (entry_of(c, win), body_of(c, bufnr).map(|b| b.0)),
        |(entry, version)| entry.is_none() && version.is_none(),
    );
}

/// Advances the pane model for [`NEGATIVE_SETTLE`] and returns buffer `bufnr`'s body's version.
fn settled_version<C: CoreApi>(core: &C, waiter: &FlushWaiter, bufnr: i64) -> Option<u64> {
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    body_of(core, bufnr).map(|b| b.0)
}

/// Edits [`DOC`] in Neovim's current window, which is `win`, waits until `win` shows it and
/// returns its buffer number.
fn open_doc<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64) -> i64 {
    ex_command(core, &format!("e {DOC}"));
    poll_until(
        waiter,
        &format!("premise: window {win} to show {DOC}"),
        || {
            core.read_snapshot()
                .win_buffers
                .get(&win)
                .filter(|b| b.path.as_ref().is_some_and(|p| p.ends_with(DOC)))
                .map(|b| b.bufnr)
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the window showed the document")
}

/// Edits `name` in Neovim's current window, which is `win`, and waits until `win` shows it.
fn open_other<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64, name: &str) {
    ex_command(core, &format!("e {name}"));
    poll_until(
        waiter,
        &format!("premise: window {win} to show {name}"),
        || window_file(core, win),
        |file| file.as_deref() == Some(name),
    );
}

/// Toggles Edit in Place, which must flip the active pane's mode.
fn flip<C: CoreApi>(core: &C, what: &str) {
    let toggle = core.toggle_edit_in_place();
    assert!(
        toggle.pane_changed,
        "premise: Toggle Edit in Place flips the active edit pane {what}; it answered {toggle:?}"
    );
}

/// Previews `bufnr`, which window `win` shows in place, in another pane, and waits until a
/// preview of it shows while `win`'s entry stands. Returns the preview's window.
fn preview_in_another_pane<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    win: i64,
    bufnr: i64,
) -> i64 {
    let previewed = core.preview_in_other(0);
    assert!(
        previewed > 0,
        "premise: preview_in_other(0) previews {DOC}, but it answered {previewed}"
    );
    poll_synced(
        core,
        waiter,
        &format!("premise: a preview of buffer {bufnr} beside window {win}, whose entry stands"),
        |c| {
            let snap = c.read_snapshot();
            let preview = snap
                .previews
                .iter()
                .find(|(_, p)| p.source_bufnr == bufnr)
                .map(|(w, _)| *w);
            (preview, snap.in_place.contains_key(&win))
        },
        |(preview, stands)| preview.is_some() && *stands,
    )
    .0
    .expect("poll_until returned only once a preview showed the buffer")
}

/// Closes window `preview` through Vim's own close and waits until no preview shows in it.
fn close_preview<C: CoreApi>(core: &C, waiter: &FlushWaiter, preview: i64) {
    ex_command(
        core,
        &format!("lua vim.api.nvim_win_close({preview}, true)"),
    );
    poll_synced(
        core,
        waiter,
        &format!("premise: the preview window {preview} to close"),
        |c| c.read_snapshot().previews.contains_key(&preview),
        |shown| !shown,
    );
}

/// I1.
#[test]
fn an_in_place_pane_publishes_its_entry_and_body_and_a_plain_one_neither() {
    an_in_place_pane_publishes_case(start_panes);
}

/// I1 through a session server.
#[test]
fn an_in_place_pane_publishes_its_entry_and_body_and_a_plain_one_neither_through_server() {
    an_in_place_pane_publishes_case(start_served_panes);
}

/// I1's body: a plain pane on [`DOC`] publishes no page; flipped in place, its window gets the
/// entry, which reads the buffer and the window's cursor, and the buffer a body, which the page
/// core composes wraps; and the buffer's full-width flag reaches the entry.
fn an_in_place_pane_publishes_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let Case {
        core,
        waiter,
        cwd,
        win,
        ..
    } = start_case(false, start);
    let b = open_doc(&core, &waiter, win);
    ex_command(&core, "call cursor(3, 3)");

    sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let (entry, body) = (entry_of(&core, win), body_of(&core, b).map(|b| b.0));
    assert!(
        entry.is_none() && body.is_none(),
        "a plain pane on {DOC} must publish no page: window {win}'s in-place entry must be None \
         and buffer {b}'s body None; the entry is {entry:?} and the body's version {body:?}"
    );

    flip(&core, "from plain to in place");
    let entry = wait_entry(&core, &waiter, win, "after the flip", |_| true);
    let expected = InPlaceInfo {
        source_bufnr: b,
        source_path: cwd.join(DOC),
        source_full_width: false,
        cursor: at(3, 2),
    };
    assert_eq!(
        entry, expected,
        "the in-place window {win} on {DOC}, its cursor put on line 3 at byte column 3, must carry \
         the buffer's number, its canonical path, its flag off and the window's cursor at \
         character column 2; left is the entry, right the expected"
    );
    let (in_win_buffers, in_previews) = {
        let snap = core.read_snapshot();
        (
            snap.win_buffers.contains_key(&win),
            snap.previews.contains_key(&win),
        )
    };
    assert_eq!(
        (in_win_buffers, in_previews),
        (true, false),
        "the in-place window {win} must stay in win_buffers and stay out of previews; left is \
         whether it is in each"
    );

    let (_, _, html) = wait_body(&core, &waiter, b, &format!("holding {HEADING:?}"), |b| {
        b.2.contains(HEADING)
    });
    let page = core.preview_page(b, "");
    let composed = preview_page(PreviewTheme::Default, &html, "");
    assert!(
        page == composed,
        "core's page for buffer {b} must be markdown::preview_page of its body; core's is {} \
         bytes and the composed one {}",
        page.len(),
        composed.len()
    );

    core.send_input(InputEvent::ToggleFullWidth);
    wait_entry(
        &core,
        &waiter,
        win,
        "to carry the buffer's full-width flag, on after ToggleFullWidth",
        |e| e.source_full_width,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// I2.
#[test]
fn typing_in_an_in_place_pane_republishes_its_body() {
    typing_republishes_case(start_panes);
}

/// I2 through a session server.
#[test]
fn typing_in_an_in_place_pane_republishes_its_body_through_server() {
    typing_republishes_case(start_served_panes);
}

/// I2's body: an insert in the in-place pane gives its buffer a body holding the edit, at a
/// higher version and a later tick than the first.
fn typing_republishes_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let Case {
        core, waiter, win, ..
    } = start_case(true, start);
    let b = open_doc(&core, &waiter, win);
    let (_, (version, tick, _)) = wait_page(&core, &waiter, win, b, "before the edit");

    ex_command(&core, "call cursor(3, 1)");
    insert_text(&core, &waiter, "typed ");
    let (after, after_tick, _) = wait_body(
        &core,
        &waiter,
        b,
        &format!("holding \"typed alpha\" at a version above {version}"),
        |b| b.2.contains("typed alpha") && b.0 > version,
    );
    assert!(
        after_tick > tick,
        "the body holding the edit, at version {after}, must render a later changedtick than \
         the first body's {tick}; it rendered {after_tick}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// I3.
#[test]
fn flipping_to_plain_drops_the_entry_and_body_until_it_flips_back() {
    flipping_to_plain_case(start_panes);
}

/// I3 through a session server.
#[test]
fn flipping_to_plain_drops_the_entry_and_body_until_it_flips_back_through_server() {
    flipping_to_plain_case(start_served_panes);
}

/// I3's body: the pane's page goes when Toggle Edit in Place flips it plain and comes back when
/// it flips it in place again.
fn flipping_to_plain_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let Case {
        core, waiter, win, ..
    } = start_case(true, start);
    let b = open_doc(&core, &waiter, win);
    wait_page(&core, &waiter, win, b, "before the flip");

    flip(&core, "from in place to plain");
    wait_page_gone(&core, &waiter, win, b, "once the pane is plain");
    flip(&core, "from plain back in place");
    wait_page(&core, &waiter, win, b, "once the pane is in place again");
    core.shutdown().expect("shutdown should be Ok");
}

/// I4.
#[test]
fn a_buffer_that_is_not_markdown_drops_the_entry_and_body_until_markdown_returns() {
    not_markdown_case(start_panes);
}

/// I4 through a session server.
#[test]
fn a_buffer_that_is_not_markdown_drops_the_entry_and_body_until_markdown_returns_through_server() {
    not_markdown_case(start_served_panes);
}

/// I4's body: the page goes when the window shows a file that is not Markdown and when the
/// buffer's filetype is set to another, and comes back with Markdown each time.
fn not_markdown_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let Case {
        core,
        waiter,
        cwd,
        win,
        ..
    } = start_case(true, start);
    std::fs::write(cwd.join(NOTES), "plain notes\n").expect("failed to write notes.txt");
    let b = open_doc(&core, &waiter, win);
    wait_page(&core, &waiter, win, b, "on doc.md");

    open_other(&core, &waiter, win, NOTES);
    wait_page_gone(
        &core,
        &waiter,
        win,
        b,
        &format!("with {NOTES} in the window"),
    );
    let b = open_doc(&core, &waiter, win);
    wait_page(&core, &waiter, win, b, &format!("back on {DOC}"));

    ex_command(&core, "set ft=text");
    wait_page_gone(&core, &waiter, win, b, "once the buffer's filetype is text");
    ex_command(&core, "set ft=markdown");
    wait_page(
        &core,
        &waiter,
        win,
        b,
        "once the buffer's filetype is markdown again",
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// I5.
#[test]
fn closing_the_window_drops_its_entry_and_body() {
    closing_the_window_case(start_panes);
}

/// I5 through a session server.
#[test]
fn closing_the_window_drops_its_entry_and_body_through_server() {
    closing_the_window_case(start_served_panes);
}

/// I5's body: the first pane shows a file that is not Markdown, its split shows [`DOC`] in place,
/// and closing the split takes its entry and the buffer's body.
fn closing_the_window_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let Case {
        core,
        waiter,
        cwd,
        win,
        ..
    } = start_case(true, start);
    std::fs::write(cwd.join(NOTES), "plain notes\n").expect("failed to write notes.txt");
    open_other(&core, &waiter, win, NOTES);
    let (split, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let split_win = pane_window(&layout, split);
    let b = open_doc(&core, &waiter, split_win);
    wait_page(&core, &waiter, split_win, b, "in the split");

    core.pane_op(PaneOp::Close);
    wait_page_gone(&core, &waiter, split_win, b, "once the split is closed");
    core.shutdown().expect("shutdown should be Ok");
}

/// I6.
#[test]
fn a_preview_and_an_in_place_pane_share_one_body_while_either_shows_it() {
    shared_body_case(start_panes);
}

/// I6 through a session server.
#[test]
fn a_preview_and_an_in_place_pane_share_one_body_while_either_shows_it_through_server() {
    shared_body_case(start_served_panes);
}

/// I6's body: one body serves a preview and the in-place pane P1 on one buffer, and stays, at the
/// version it had, when the preview closes and when P1 flips plain; it goes once neither shows
/// the buffer. A body dropped and rendered again comes back at a higher version.
fn shared_body_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let Case {
        core,
        waiter,
        pane,
        win,
        ..
    } = start_case(true, start);
    let b = open_doc(&core, &waiter, win);
    wait_page(&core, &waiter, win, b, "on P1");

    let first = preview_in_another_pane(&core, &waiter, win, b);
    let baseline = settled_version(&core, &waiter, b)
        .unwrap_or_else(|| panic!("premise: buffer {b} has a body while P1 and a preview show it"));
    close_preview(&core, &waiter, first);
    let after = settled_version(&core, &waiter, b);
    assert_eq!(
        after,
        Some(baseline),
        "once the preview {first} closes, P1's window {win} still shows buffer {b} in place, so \
         its body must stay at the version it had with both, {baseline}; left is the body's \
         version after a settle, None when it went"
    );

    let second = preview_in_another_pane(&core, &waiter, win, b);
    let baseline = settled_version(&core, &waiter, b).unwrap_or_else(|| {
        panic!("premise: buffer {b} has a body while P1 and a second preview show it")
    });
    let active = core.pane_layout().active;
    assert_eq!(
        active,
        Some(pane),
        "premise: P1, pane {pane}, stays active beside the preview it made"
    );
    flip(&core, "P1 from in place to plain");
    poll_synced(
        &core,
        &waiter,
        &format!("premise: P1's window {win} to lose its entry once P1 is plain"),
        |c| entry_of(c, win),
        Option::is_none,
    );
    let after = settled_version(&core, &waiter, b);
    assert_eq!(
        after,
        Some(baseline),
        "once P1 is plain, the preview {second} still shows buffer {b}, so its body must stay at \
         the version it had with both, {baseline}; left is the body's version after a settle, \
         None when it went"
    );

    close_preview(&core, &waiter, second);
    poll_synced(
        &core,
        &waiter,
        &format!("buffer {b}'s body to go once neither a preview nor an in-place pane shows it"),
        |c| body_of(c, b).map(|b| b.0),
        Option::is_none,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// I7.
#[test]
fn the_cursor_follows_moves_in_normal_and_insert_mode() {
    the_cursor_follows_case(start_panes);
}

/// I7 through a session server.
#[test]
fn the_cursor_follows_moves_in_normal_and_insert_mode_through_server() {
    the_cursor_follows_case(start_served_panes);
}

/// I7's body: the entry's cursor follows each move of the window's cursor, an insert past the
/// end of a line and the step back at Escape included.
fn the_cursor_follows_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let Case {
        core, waiter, win, ..
    } = start_case(true, start);
    let b = open_doc(&core, &waiter, win);
    wait_entry(
        &core,
        &waiter,
        win,
        &format!(
            "for buffer {b} to carry {:?} once the window shows doc.md",
            at(1, 0)
        ),
        |e| e.source_bufnr == b && e.cursor == at(1, 0),
    );
    type_str(&core, "jj");
    wait_cursor(&core, &waiter, win, at(3, 0), "after jj");
    type_str(&core, "l");
    wait_cursor(&core, &waiter, win, at(3, 1), "after l");
    type_str(&core, "Axy");
    wait_cursor(
        &core,
        &waiter,
        win,
        at(3, 7),
        "after A and xy on alpha, still in insert mode",
    );
    core.send_input(key(Key::Esc));
    wait_cursor(&core, &waiter, win, at(3, 6), "after Escape");
    core.shutdown().expect("shutdown should be Ok");
}

/// I8.
#[test]
fn two_in_place_panes_on_one_buffer_each_report_their_own_cursor() {
    each_its_own_cursor_case(start_panes);
}

/// I8 through a session server.
#[test]
fn two_in_place_panes_on_one_buffer_each_report_their_own_cursor_through_server() {
    each_its_own_cursor_case(start_served_panes);
}

/// I8's body: P1 and its split P2 show [`DOC`] in place; a move in either moves its own entry's
/// cursor and leaves the other's where it was.
fn each_its_own_cursor_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let Case {
        core,
        waiter,
        pane: p1,
        win: w1,
        ..
    } = start_case(true, start);
    open_doc(&core, &waiter, w1);
    wait_cursor(&core, &waiter, w1, at(1, 0), "in P1");
    let (p2, layout) = split_by_op(&core, &waiter, SplitOrientation::Vertical);
    let w2 = pane_window(&layout, p2);
    wait_cursor(&core, &waiter, w2, at(1, 0), "in P2, the split of P1 (P-c)");

    type_str(&core, "jj");
    wait_cursor(&core, &waiter, w2, at(3, 0), "in P2 after jj there");
    let p1_cursor = entry_of(&core, w1).map(|e| e.cursor);
    assert_eq!(
        p1_cursor,
        Some(at(1, 0)),
        "jj in P2's window {w2} must leave P1's window {w1} at its own cursor; left is P1's \
         entry's cursor once P2's reached line 3"
    );

    focus_pane_now(&core, &waiter, p1);
    type_str(&core, "j");
    wait_cursor(&core, &waiter, w1, at(2, 0), "in P1 after j there");
    let p2_cursor = entry_of(&core, w2).map(|e| e.cursor);
    assert_eq!(
        p2_cursor,
        Some(at(3, 0)),
        "j in P1's window {w1} must leave P2's window {w2}, no longer current, at its own \
         cursor; left is P2's entry's cursor once P1's reached line 2"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// I9.
#[test]
fn typing_in_a_markdown_buffer_only_a_plain_pane_shows_sends_no_notification() {
    plain_pane_sends_nothing_case(start_panes);
}

/// I9 through a session server.
#[test]
fn typing_in_a_markdown_buffer_only_a_plain_pane_shows_sends_no_notification_through_server() {
    plain_pane_sends_nothing_case(start_served_panes);
}

/// I9's body: typing in [`DOC`] while only a plain pane shows it sends neither Markdown
/// notification, and the same typing once the pane is in place sends both. It counts what
/// Neovim sends, since a notification that repeats a published value leaves the snapshot as it
/// was.
fn plain_pane_sends_nothing_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let Case {
        core, waiter, win, ..
    } = start_case(false, start);
    open_doc(&core, &waiter, win);
    let probe_dir = tempfile::tempdir().expect("failed to create the count probe dir");
    let probe = probe_dir.path().join("count.txt");

    count_notifications(&core);
    type_str(&core, "jlix");
    core.send_input(key(Key::Esc));
    sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let cursors = notification_count(&core, "wolf_markdown_cursor", &probe);
    let dirties = notification_count(&core, "wolf_markdown_dirty", &probe);
    assert_eq!(
        (cursors, dirties),
        (0, 0),
        "`jlix<Esc>` in a Markdown buffer only a plain pane shows must send no \
         wolf_markdown_cursor and no wolf_markdown_dirty; left is how many of each Neovim sent"
    );

    flip(&core, "from plain to in place");
    wait_entry(&core, &waiter, win, "once the pane is in place", |_| true);
    count_notifications(&core);
    type_str(&core, "jix");
    core.send_input(key(Key::Esc));
    sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let cursors = notification_count(&core, "wolf_markdown_cursor", &probe);
    let dirties = notification_count(&core, "wolf_markdown_dirty", &probe);
    assert!(
        cursors >= 1 && dirties >= 1,
        "`jix<Esc>` in a Markdown buffer an in-place pane shows must send wolf_markdown_cursor \
         and wolf_markdown_dirty; Neovim sent {cursors} and {dirties}"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// I10.
#[test]
fn a_nameless_markdown_buffer_gets_no_entry_until_it_is_named() {
    a_nameless_buffer_case(start_panes);
}

/// I10 through a session server.
#[test]
fn a_nameless_markdown_buffer_gets_no_entry_until_it_is_named_through_server() {
    a_nameless_buffer_case(start_served_panes);
}

/// I10's body: an in-place pane on a nameless buffer whose filetype is Markdown publishes no
/// page, and `:file` naming the buffer brings the entry, with the new name, and a body.
fn a_nameless_buffer_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let Case {
        core, waiter, win, ..
    } = start_case(true, start);
    ex_command(&core, "enew");
    let n = poll_until(
        &waiter,
        &format!("premise: a typed :enew to show a nameless buffer in window {win}"),
        || {
            core.read_snapshot()
                .win_buffers
                .get(&win)
                .filter(|b| b.path.is_none())
                .map(|b| b.bufnr)
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the window showed a nameless buffer");
    ex_command(&core, "setfiletype markdown");
    let probe_dir = tempfile::tempdir().expect("failed to create the filetype probe dir");
    let filetype = probe_values(&core, &["&filetype"], &probe_dir.path().join("ft.txt"));
    assert_eq!(
        filetype,
        ["markdown"],
        "premise: :setfiletype markdown makes the nameless buffer {n} Markdown (P-b)"
    );

    sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let (entry, body) = (entry_of(&core, win), body_of(&core, n).map(|b| b.0));
    assert!(
        entry.is_none() && body.is_none(),
        "a nameless Markdown buffer {n} in the in-place window {win} must publish no page: the \
         entry must be None and the body None; the entry is {entry:?} and the body's version \
         {body:?}"
    );

    ex_command(&core, "file named.md");
    wait_entry(
        &core,
        &waiter,
        win,
        &format!("for buffer {n}, its path ending named.md, once :file names it"),
        |e| e.source_bufnr == n && e.source_path.ends_with("named.md"),
    );
    wait_body(&core, &waiter, n, "once :file names it", |_| true);
    core.shutdown().expect("shutdown should be Ok");
}

/// I11: after a Neovim restart, the in-place pane that binds to the restarted Neovim's window
/// publishes its page again. In process alone, since its subject is the first sync after the
/// restart: it reads the snapshot with no call that publishes the layout until that sync can
/// bind the pane and settle its mode at once.
#[test]
fn a_pane_that_binds_in_place_after_a_restart_publishes_again() {
    let _lock = hold_setting();
    let Case {
        core,
        waiter,
        cwd,
        win,
        ..
    } = start_case(true, start_panes);
    let b = open_doc(&core, &waiter, win);
    wait_page(&core, &waiter, win, b, "before the restart");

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
    let w = poll_until(
        &waiter,
        &format!("premise: the restarted Neovim's active window to have a grid and show {DOC}"),
        || {
            let snap = core.read_snapshot();
            snap.active_win.filter(|w| {
                snap.win_buffers
                    .get(w)
                    .and_then(|b| b.path.as_ref())
                    .is_some_and(|p| p.ends_with(DOC))
            })
        },
        |w| w.is_some_and(|w| grid_of_win(&core, w).is_some()),
    )
    .expect("poll_until returned only once the active window showed the document");
    assert_eq!(
        w, win,
        "premise P-d: the restarted Neovim's window reuses the handle the dead one's had; left \
         is the new window, right the old"
    );
    let bufnr = core
        .read_snapshot()
        .win_buffers
        .get(&w)
        .map(|b| b.bufnr)
        .expect("the poll returned only once the window showed a buffer");

    let (entry, _) = wait_page(&core, &waiter, w, bufnr, "after the restart");
    assert_eq!(
        entry.source_path,
        cwd.join(DOC),
        "the entry after the restart must name {DOC}; left is its path"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// I12.
#[test]
fn an_in_place_windows_page_is_served_its_images() {
    images_case(start_panes);
}

/// I12 through a session server.
#[test]
fn an_in_place_windows_page_is_served_its_images_through_server() {
    images_case(start_served_panes);
}

/// I12's body: an image beside [`DOC`] is served for the in-place window, and no longer once the
/// pane is plain.
fn images_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let Case {
        core,
        waiter,
        cwd,
        win,
        ..
    } = start_case(true, start);
    std::fs::write(cwd.join("img.png"), IMG_BYTES).expect("failed to write img.png");
    let b = open_doc(&core, &waiter, win);
    let (entry, _) = wait_page(&core, &waiter, win, b, "on doc.md");
    let source = entry.source_path.to_string_lossy().into_owned();
    let base = base_uri_for(&source)
        .unwrap_or_else(|| panic!("premise: the entry's path {source:?} is absolute"));
    let dir = base
        .rsplit_once('/')
        .unwrap_or_else(|| panic!("premise: the base {base:?} has a directory"))
        .0;
    let uri = format!("{dir}/img.png");

    let asset = core.preview_asset(win, &uri);
    assert!(
        asset
            .as_ref()
            .is_some_and(|a| a.bytes == IMG_BYTES && a.mime == "image/png"),
        "{uri}, beside {DOC}, must be served for the in-place window {win} as its {} bytes with \
         image/png, but preview_asset answered {}",
        IMG_BYTES.len(),
        asset.as_ref().map_or_else(
            || "None".to_owned(),
            |a| format!("{} bytes with {}", a.bytes.len(), a.mime)
        )
    );

    flip(&core, "from in place to plain");
    poll_synced(
        &core,
        &waiter,
        &format!("premise: window {win} to lose its entry once the pane is plain"),
        |c| entry_of(c, win),
        Option::is_none,
    );
    let served = core.preview_asset(win, &uri);
    assert!(
        served.is_none(),
        "{uri} must not be served for window {win} once its pane is plain, but preview_asset \
         answered {} bytes",
        served.as_ref().map_or(0, |a| a.bytes.len())
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// The heading tag of a body rendered from [`DOC_TEXT`], whose heading's unit is lines 1-2.
const HEADING_TAG: &str = "<h1 id=\"page-heading\" data-wolf-unit=\"1-2\">";

/// Buffer `bufnr`'s body's unit table, as `(first_line, last_line)` pairs, and the body's HTML.
fn units_of<C: CoreApi>(core: &C, bufnr: i64) -> Option<(Vec<(u32, u32)>, String)> {
    core.preview_body(bufnr).map(|b| {
        let units = b
            .units
            .iter()
            .map(|u| (u.first_line, u.last_line))
            .collect();
        (units, b.body.to_string())
    })
}

/// I13.
#[test]
fn the_body_carries_its_buffers_unit_table() {
    unit_table_case(start_panes);
}

/// I13 through a session server.
#[test]
fn the_body_carries_its_buffers_unit_table_through_server() {
    unit_table_case(start_served_panes);
}

/// I13's body: the body of [`DOC`] in place carries the unit table of the buffer's text, which its
/// tags name, and once an empty line is appended after the last, the table and tags that count
/// it as Neovim does.
fn unit_table_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let Case {
        core, waiter, win, ..
    } = start_case(true, start);
    let b = open_doc(&core, &waiter, win);
    wait_page(&core, &waiter, win, b, "on doc.md");
    let (units, html) = poll_synced(
        &core,
        &waiter,
        &format!("buffer {b}'s body holding {HEADING:?}"),
        |c| units_of(c, b),
        |u| u.as_ref().is_some_and(|(_, html)| html.contains(HEADING)),
    )
    .expect("poll_until returned only once the body was there");
    assert_eq!(
        units,
        [(1, 2), (3, 5)],
        "buffer {b}'s body must carry the unit table of {DOC_TEXT:?}: the heading and the blank \
         line after it, then the paragraph of lines 3-5. Left is the body's table, each pair a \
         unit's (first line, last line); an empty table is a body that carries none"
    );
    let missing: Vec<&str> = [HEADING_TAG, "<p data-wolf-unit=\"3-5\">"]
        .into_iter()
        .filter(|tag| !html.contains(tag))
        .collect();
    assert!(
        missing.is_empty(),
        "buffer {b}'s body must tag the units its table names; it lacks {missing:?}. Body: {html}"
    );

    ex_command(&core, "call append('$', '')");
    let (_, html) = poll_synced(
        &core,
        &waiter,
        &format!(
            "buffer {b}'s body to carry the units [(1, 2), (3, 6)] once an empty sixth line is \
             appended; the last observation is the table and the body"
        ),
        |c| units_of(c, b),
        |u| {
            u.as_ref()
                .is_some_and(|(units, _)| units == &[(1, 2), (3, 6)])
        },
    )
    .expect("poll_until returned only once the body was there");
    let missing: Vec<&str> = [HEADING_TAG, "<p data-wolf-unit=\"3-6\">"]
        .into_iter()
        .filter(|tag| !html.contains(tag))
        .collect();
    assert!(
        missing.is_empty(),
        "the body whose table is [(1, 2), (3, 6)] must tag the paragraph's unit through the \
         appended sixth line; it lacks {missing:?}. Body: {html}"
    );
    core.shutdown().expect("shutdown should be Ok");
}
