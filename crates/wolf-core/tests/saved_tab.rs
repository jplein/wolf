//! Integration tests of the saved tab core captures and writes, against a real, hermetic Neovim:
//! what a tab writes after each layout change, its views at the capture moments of
//! `specs/application-state.md` §4, and what a tab whose live state cannot be read writes.
//!
//! Each test opens an `AppStateStore` over a tempdir of its own, attaches it with `save_tab_to`
//! under a fresh `TabId`, or a restored tab's saved one as a front-end's restore does, and
//! submits one window naming that tab. It reads what the store wrote through `window_state`,
//! after a `sync_panes`, as a front-end's wake makes, and a `flush`. The expected tabs are written
//! out by hand in the shapes the front-ends' gathers wrote, each carrying the ID its core is
//! attached under: an empty tab writes its sidebar and no root, focus, zoom or drawer, and a
//! folder tab writes its root, its focus and zoom by depth-first index or as the drawer, and its
//! drawer, open or closed.
//!
//! A tab whose live state cannot be read writes its seed until it has a capture, so a test that
//! asserts a seed waits for the pane it could have captured, then gives a capture a settle to
//! happen anyway before it reads again.
//!
//! ## Premises about the components
//!
//! - Fixtures are Markdown written into the core's canonical cwd and edited by that absolute
//!   path, which is the path Neovim reports for the window's buffer.
//! - `preview_in_other(0)` from a lone Markdown pane splits it and shows the preview in the new
//!   pane, as `pane_model_zoom.rs` measures; SV4 asserts its answer is a buffer.
//! - An interactive `/bin/sh` started in a terminal split has a directory `terminal_cwd` reads;
//!   SV4 asserts it is `Some`.
//! - `set_window_cursor` moves a window that is not current and leaves focus alone, as its doc
//!   says; SV6 polls `window_cursor` until the window is there before it captures.
//! - A Neovim killed by `self_sigkill` leaves its windows readable until a restart, so SV11's
//!   tab could be captured but for the liveness gate. Its falsifier measures that.

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{
    ex_command, focus_pane_now, interactive_sh, open_session, pane_window, poll_layout, poll_until,
    self_sigkill, split_by_op, start_core_at, start_panes, sync_settle, wait_first_pane,
    win_terminal, window_file, FlushWaiter,
};
use wolf_core::app_state::{
    Cursor, Drawer, Layout, Node, Pane, PaneOrientation, PaneRef, Sidebar, SidebarMode, Tab,
    TabContent, TabEntry, WindowEntry,
};
use wolf_core::{
    AppStateStore, LayoutNode, Liveness, PaneEdge, PaneId, PaneLayout, PaneOp, RestorePhase,
    SplitOrientation, TabId, TerminalTarget, WindowCursor, WindowId, WolfCore, DRAWER_SHARE,
};

/// How long a test waits for the store's writer.
const STORE_FLUSH: Duration = Duration::from_secs(10);

/// How long a capture that must not happen is given to happen anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// Tolerance for the weight and share comparisons.
const EPS: f64 = 1e-9;

/// The lines of the long fixtures, far more than the core's 24-row grid shows.
const LONG_LINES: usize = 200;

/// The frame of the one window each test submits.
const FRAME: wolf_core::app_state::Frame = wolf_core::app_state::Frame {
    x: Some(10.0),
    y: Some(20.0),
    width: 800.0,
    height: 600.0,
};

/// A sidebar that differs from `Sidebar::default()` in every field.
fn live_sidebar() -> Sidebar {
    Sidebar {
        visible: false,
        mode: Some(SidebarMode::Search),
        query: Some("needle".to_owned()),
        case_sensitive: Some(true),
        use_regex: Some(false),
        all_files: Some(true),
    }
}

/// Writes `name` into `cwd` with a one-line body and returns its path as a saved tab holds it.
fn write_md(cwd: &Path, name: &str) -> String {
    write_body(cwd, name, &format!("# {name}\n"))
}

/// Writes `name` into `cwd` with [`LONG_LINES`] lines, each starting with no blank, and returns
/// its path as a saved tab holds it.
fn write_long_md(cwd: &Path, name: &str) -> String {
    let body: String = (1..=LONG_LINES).map(|n| format!("{name} {n}\n")).collect();
    write_body(cwd, name, &body)
}

fn write_body(cwd: &Path, name: &str, body: &str) -> String {
    let path = cwd.join(name);
    std::fs::write(&path, body).unwrap_or_else(|e| panic!("writing {name}: {e}"));
    path.to_str().expect("a UTF-8 temp path").to_owned()
}

/// Edits `path` in Neovim's current window, `win`, and waits until the window shows it.
fn edit_in(core: &WolfCore, waiter: &FlushWaiter, win: i64, path: &str) {
    ex_command(core, &format!("e {path}"));
    let name = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .expect("a fixture name");
    poll_until(
        waiter,
        &format!("premise: window {win} to show {name}"),
        || window_file(core, win),
        |file| file.as_deref() == Some(name),
    );
}

fn edit(path: &str) -> Node {
    Node::Pane(Pane::Edit {
        path: path.to_owned(),
        cursor: None,
        top_line: None,
    })
}

/// The drawer a folder tab writes while it is closed at the opening share.
fn closed_drawer() -> Option<Drawer> {
    Some(Drawer {
        open: false,
        share: DRAWER_SHARE,
    })
}

/// One window naming the tab `id` posts.
fn window_naming(id: TabId) -> WindowEntry {
    WindowEntry {
        id: WindowId::random(),
        frame: FRAME,
        active_tab: 0,
        minimized: false,
        tabs: vec![TabEntry::Core(id)],
    }
}

/// Opens a store over a tempdir of its own, attaches it to `core` under `id`, and submits one
/// window naming that tab. Returns the store and the tempdir that keeps it.
fn attach_store_as(core: &WolfCore, id: TabId) -> (AppStateStore, tempfile::TempDir) {
    let state = tempfile::tempdir().expect("failed to create the state tempdir");
    let store = AppStateStore::open(state.path());
    core.save_tab_to(store.clone(), id);
    store.submit(vec![window_naming(id)], vec![vec![0]]);
    (store, state)
}

/// [`attach_store_as`] under a fresh `TabId`, which it returns with the store and its tempdir.
fn attach_store(core: &WolfCore) -> (AppStateStore, tempfile::TempDir, TabId) {
    let id = TabId::random();
    let (store, state) = attach_store_as(core, id);
    (store, state, id)
}

/// The tab the store wrote for its one window, after a sync and a flush; `None` when no window
/// was written.
fn written(core: &WolfCore, store: &AppStateStore) -> Option<Tab> {
    core.sync_panes();
    assert!(
        store.flush(STORE_FLUSH),
        "flush must return true within {STORE_FLUSH:?}: the writer never attempted the write"
    );
    store
        .window_state()
        .and_then(|state| state.windows.into_iter().next())
        .and_then(|window| window.tabs.into_iter().next())
}

/// Polls [`written`] until `done` accepts the tab, and returns it. Panics with `desc` and the
/// last tab read, `None` meaning that no window was written.
fn poll_written(
    core: &WolfCore,
    waiter: &FlushWaiter,
    store: &AppStateStore,
    desc: &str,
    done: impl Fn(&Tab) -> bool,
) -> Tab {
    poll_until(
        waiter,
        desc,
        || written(core, store),
        |tab| tab.as_ref().is_some_and(&done),
    )
    .expect("poll_until returned only once a tab was written")
}

/// A core with a store attached, its first pane bound.
struct Saving {
    core: WolfCore,
    waiter: FlushWaiter,
    cwd: PathBuf,
    layout: std::sync::Arc<PaneLayout>,
    store: AppStateStore,
    _state: tempfile::TempDir,
    /// The ID the store is attached under.
    id: TabId,
}

/// Starts a core in a fresh canonical cwd, waits for its first pane, and attaches a store.
fn start_saving() -> Saving {
    common::pin_default_shell();
    let (core, waiter, cwd, layout) = start_panes();
    let (store, state, id) = attach_store(&core);
    Saving {
        core,
        waiter,
        cwd,
        layout,
        store,
        _state: state,
        id,
    }
}

impl Saving {
    fn written(&self) -> Option<Tab> {
        written(&self.core, &self.store)
    }

    fn poll_written(&self, desc: &str, done: impl Fn(&Tab) -> bool) -> Tab {
        poll_written(&self.core, &self.waiter, &self.store, desc, done)
    }

    /// The first pane and its window.
    fn first(&self) -> (PaneId, i64) {
        let pane = self.layout.active.expect("an active first pane");
        (pane, pane_window(&self.layout, pane))
    }
}

/// The written pane at depth-first index `index`, or `None` past the last.
fn written_pane(tab: &Tab, index: usize) -> Option<Pane> {
    tab.content
        .root
        .as_ref()
        .and_then(|root| root.panes().get(index).map(|&p| p.clone()))
}

/// The position of `pane` among `layout`'s leaves, depth-first: the index a saved tab names it
/// by.
fn leaf_index(layout: &PaneLayout, pane: PaneId) -> usize {
    layout
        .leaves()
        .iter()
        .position(|&p| p == pane)
        .unwrap_or_else(|| panic!("pane {pane} is no leaf of {layout:?}"))
}

/// Reads window `win`'s cursor and top line, panicking when Neovim gives none.
fn cursor_of(core: &WolfCore, win: i64) -> WindowCursor {
    core.window_cursor(win)
        .unwrap_or_else(|| panic!("premise: window_cursor({win}) must answer for a live window"))
}

/// Moves window `win`'s cursor to the start of `line` with `line` on top, and polls until
/// Neovim reports it there. Returns what Neovim reports.
fn move_cursor(core: &WolfCore, waiter: &FlushWaiter, win: i64, line: u32) -> WindowCursor {
    core.set_window_cursor(
        win,
        WindowCursor {
            cursor: Cursor { line, col: 0 },
            top_line: line,
        },
    );
    poll_until(
        waiter,
        &format!("premise: window {win}'s cursor to reach line {line}"),
        || cursor_of(core, win),
        |c| c.cursor == Cursor { line, col: 0 },
    )
}

/// Whether the written pane at `index` is an edit pane at `view`.
fn edit_at(tab: &Tab, index: usize, view: WindowCursor) -> bool {
    matches!(
        written_pane(tab, index),
        Some(Pane::Edit { cursor: Some(c), top_line: Some(t), .. })
            if c == view.cursor && t == view.top_line
    )
}

/// SV1: a lone pane writes its directory, its file, its focus, a closed drawer at the opening
/// share and the sidebar its front-end handed core, with no zoom.
#[test]
fn a_lone_pane_writes_its_file_and_extras() {
    let s = start_saving();
    let (_, win) = s.first();
    let a = write_md(&s.cwd, "a.md");
    s.core.set_sidebar(live_sidebar());
    edit_in(&s.core, &s.waiter, win, &a);

    let cwd = s.cwd.to_str().expect("a UTF-8 cwd").to_owned();
    let expected = Tab {
        id: s.id,
        directory: cwd,
        content: TabContent {
            root: Some(edit(&a)),
            focused: Some(PaneRef::Pane(0)),
            zoomed: None,
            sidebar: live_sidebar(),
            drawer: closed_drawer(),
            terminals: None,
        },
    };
    s.poll_written(
        &format!(
            "the written tab to be {expected:?}. A directory of \"\" means the folder was written \
             as an empty tab's, a default sidebar that the set one was not written, and no focus \
             that the active pane was not named"
        ),
        |tab| *tab == expected,
    );
    s.core.shutdown().expect("shutdown should be Ok");
}

/// SV2: a split writes the tree with the new pane focused, and a resize writes its weights
/// verbatim.
#[test]
fn a_split_and_a_resize_write_the_tree_and_weights() {
    let s = start_saving();
    let (first, first_win) = s.first();
    let (a, b) = (write_md(&s.cwd, "a.md"), write_md(&s.cwd, "b.md"));
    edit_in(&s.core, &s.waiter, first_win, &a);
    let (second, _) = split_by_op(&s.core, &s.waiter, SplitOrientation::Vertical);
    let layout = focus_pane_now(&s.core, &s.waiter, second);
    edit_in(&s.core, &s.waiter, pane_window(&layout, second), &b);

    let leaves = layout.leaves();
    let files: Vec<&str> = leaves
        .iter()
        .map(|&p| if p == first { a.as_str() } else { b.as_str() })
        .collect();
    let new_index = leaf_index(&layout, second);
    let tree_is =
        |tab: &Tab, weights: [f64; 2]| {
            let root_ok =
                match &tab.content.root {
                    Some(Node::Layout(Layout {
                        orientation: PaneOrientation::Vertical,
                        weights: w,
                        children,
                    })) => w.len() == 2
                        && (w[0] - weights[0]).abs() < EPS
                        && (w[1] - weights[1]).abs() < EPS
                        && children.len() == 2
                        && children.iter().zip(&files).all(
                            |(c, f)| matches!(c, Node::Pane(Pane::Edit { path, .. }) if path == f),
                        ),
                    _ => false,
                };
            root_ok && tab.content.focused == Some(PaneRef::Pane(new_index))
        };
    s.poll_written(
        &format!(
            "the written root to be a Vertical layout of {files:?} at [0.5, 0.5], focused on the \
             new pane {new_index}. A Horizontal layout means the orientation was mapped wrongly"
        ),
        |tab| tree_is(tab, [0.5, 0.5]),
    );

    s.core.pane_op(PaneOp::SetArea { cols: 80, rows: 24 });
    s.core.pane_op(PaneOp::Resize {
        path: vec![],
        boundary: 0,
        fraction: 0.3,
    });
    s.poll_written(
        "the written weights to be [0.3, 0.7] after the resize. [0.5, 0.5] means the weights \
         were written equal rather than copied from the layout",
        |tab| tree_is(tab, [0.3, 0.7]),
    );
    s.core.shutdown().expect("shutdown should be Ok");
}

/// SV3: a zoom writes the zoomed pane's index, and the drawer writes itself open, its share, and
/// the focus as `"drawer"` while it has it.
#[test]
fn zoom_and_the_drawer_write_their_references() {
    let s = start_saving();
    let (second, layout) = split_by_op(&s.core, &s.waiter, SplitOrientation::Vertical);
    let second_index = leaf_index(&layout, second);

    s.core.pane_op(PaneOp::ToggleZoom);
    poll_layout(
        &s.core,
        &s.waiter,
        "premise: Zoom Pane to zoom the active pane",
        |l| l.zoomed == Some(second),
    );
    s.poll_written(
        &format!(
            "the written zoom to name pane {second_index}, the zoomed one; None means the zoom \
             was not written"
        ),
        |tab| tab.content.zoomed == Some(PaneRef::Pane(second_index)),
    );

    s.core.pane_op(PaneOp::ToggleZoom);
    s.poll_written("the written zoom to be None after the unzoom", |tab| {
        tab.content.zoomed.is_none()
    });

    s.core.pane_op(PaneOp::ToggleDrawer);
    poll_layout(&s.core, &s.waiter, "premise: the drawer to bind", |l| {
        l.drawer.is_some()
    });
    s.poll_written(
        "the written drawer to be open once it binds; closed means its state was not written",
        |tab| tab.content.drawer.is_some_and(|d| d.open),
    );
    s.poll_written(
        "the written focus to be \"drawer\" while the drawer is active. None means the drawer \
         pane, which is no tree leaf, was named by nothing",
        |tab| tab.content.focused == Some(PaneRef::Drawer),
    );

    s.core.pane_op(PaneOp::ResizeDrawer(0.5));
    s.poll_written(
        "the written drawer share to be 0.5 after ResizeDrawer(0.5)",
        |tab| {
            tab.content
                .drawer
                .is_some_and(|d| d.open && (d.share - 0.5).abs() < EPS)
        },
    );
    s.core.shutdown().expect("shutdown should be Ok");
}

/// One written pane as `(kind, path, scroll)`, the fields SV4 compares.
fn kind_of(pane: &Pane) -> (&'static str, String, Option<f64>) {
    match pane {
        Pane::Edit { path, .. } => ("edit", path.clone(), None),
        Pane::Preview { path, scroll, .. } => ("preview", path.clone(), *scroll),
        Pane::Terminal { path, .. } => ("terminal", path.clone(), None),
    }
}

/// SV4: a preview pane writes its source as a preview, a terminal pane writes its shell's
/// directory as a terminal, and the scroll a front-end reports is written once the views are
/// captured.
#[test]
fn a_preview_and_a_terminal_pane_write_their_kinds() {
    let s = start_saving();
    let (source, source_win) = s.first();
    let a = write_md(&s.cwd, "a.md");
    edit_in(&s.core, &s.waiter, source_win, &a);

    assert_ne!(
        s.core.preview_in_other(0),
        0,
        "premise: Preview in Another Pane must preview a.md, a Markdown buffer"
    );
    let layout = poll_layout(
        &s.core,
        &s.waiter,
        "premise: the preview to bind as a second pane",
        |l| l.leaves().len() == 2,
    );
    let preview = *layout
        .leaves()
        .iter()
        .find(|&&p| p != source)
        .expect("a second leaf");
    let preview_win = pane_window(&layout, preview);
    focus_pane_now(&s.core, &s.waiter, source);

    let session = open_session(
        &s.core,
        TerminalTarget::Split {
            win: 0,
            orientation: SplitOrientation::Horizontal,
        },
        interactive_sh(),
    );
    let layout = poll_layout(
        &s.core,
        &s.waiter,
        "premise: the terminal split to bind as a third pane",
        |l| {
            l.leaves().len() == 3
                && l.panes
                    .iter()
                    .any(|p| win_terminal(&s.core, p.win) == Some(session))
        },
    );
    let terminal = layout
        .panes
        .iter()
        .find(|p| win_terminal(&s.core, p.win) == Some(session))
        .map(|p| p.id)
        .expect("the terminal pane");
    let shell_dir = poll_until(
        &s.waiter,
        "premise: terminal_cwd to read the shell's directory",
        || s.core.terminal_cwd(session),
        Option::is_some,
    )
    .expect("poll_until returned only once the directory was Some");
    let shell_dir = shell_dir.to_str().expect("a UTF-8 directory").to_owned();

    let expected = |scroll: Option<f64>| -> Vec<(&'static str, String, Option<f64>)> {
        layout
            .leaves()
            .iter()
            .map(|&p| match p {
                p if p == preview => ("preview", a.clone(), scroll),
                p if p == terminal => ("terminal", shell_dir.clone(), None),
                _ => ("edit", a.clone(), None),
            })
            .collect()
    };
    let kinds = |tab: &Tab| -> Vec<(&'static str, String, Option<f64>)> {
        tab.content
            .root
            .as_ref()
            .map(|root| root.panes().into_iter().map(kind_of).collect())
            .unwrap_or_default()
    };
    let before = expected(None);
    s.poll_written(
        &format!(
            "the written leaves, as (kind, path, scroll), to be {before:?}. An edit pane where \
             the preview or the terminal is expected means that leaf's kind was not written"
        ),
        |tab| kinds(tab) == before,
    );

    s.core.set_preview_scroll(preview_win, 0.25);
    s.core.capture_views();
    let after = expected(Some(0.25));
    s.poll_written(
        &format!(
            "the written leaves to be {after:?} once the views are captured after a reported \
             scroll of 0.25. A scroll of None means the reported scroll was not captured"
        ),
        |tab| kinds(tab) == after,
    );
    s.core.shutdown().expect("shutdown should be Ok");
}

/// SV5: focus leaving a pane captures that pane's cursor and top line, and nothing captures it
/// while it keeps the focus.
#[test]
fn focus_leaving_a_pane_captures_its_cursor() {
    let s = start_saving();
    let (first, first_win) = s.first();
    let long = write_long_md(&s.cwd, "long.md");
    edit_in(&s.core, &s.waiter, first_win, &long);
    let (second, _) = split_by_op(&s.core, &s.waiter, SplitOrientation::Vertical);
    let layout = focus_pane_now(&s.core, &s.waiter, second);
    let (second_win, second_index) = (pane_window(&layout, second), leaf_index(&layout, second));

    ex_command(&s.core, "150");
    poll_until(
        &s.waiter,
        "premise: the second pane's cursor to reach line 150",
        || cursor_of(&s.core, second_win).cursor,
        |c| *c == Cursor { line: 150, col: 0 },
    );
    sync_settle(&s.core, &s.waiter, NEGATIVE_SETTLE);
    let unfocused = s.written();
    let pane_before = unfocused
        .as_ref()
        .and_then(|tab| written_pane(tab, second_index));
    assert!(
        matches!(pane_before, Some(Pane::Edit { cursor: None, .. })),
        "the active pane {second_index} must be written as an edit pane with no cursor while \
         it keeps the focus, since no capture moment has come; read {pane_before:?} of \
         {unfocused:?}. A cursor means a save captured the active pane"
    );

    let view = cursor_of(&s.core, second_win);
    focus_pane_now(&s.core, &s.waiter, first);
    s.poll_written(
        &format!(
            "pane {second_index} to be written at {view:?}, read before the focus left it; no \
             cursor means the focus move captured nothing"
        ),
        |tab| edit_at(tab, second_index, view),
    );
    s.core.shutdown().expect("shutdown should be Ok");
}

/// SV6: `capture_views` captures every edit pane, not only the active one.
#[test]
fn capture_views_captures_every_edit_pane() {
    let s = start_saving();
    let (first, first_win) = s.first();
    let long = write_long_md(&s.cwd, "long.md");
    edit_in(&s.core, &s.waiter, first_win, &long);
    let (second, _) = split_by_op(&s.core, &s.waiter, SplitOrientation::Vertical);
    let layout = focus_pane_now(&s.core, &s.waiter, second);
    let second_win = pane_window(&layout, second);
    let (first_index, second_index) = (leaf_index(&layout, first), leaf_index(&layout, second));

    ex_command(&s.core, "120");
    poll_until(
        &s.waiter,
        "premise: the active pane's cursor to reach line 120",
        || cursor_of(&s.core, second_win).cursor,
        |c| *c == Cursor { line: 120, col: 0 },
    );
    let first_view = move_cursor(&s.core, &s.waiter, first_win, 20);
    let second_view = cursor_of(&s.core, second_win);
    assert_eq!(
        s.core.pane_layout().active,
        Some(second),
        "premise: moving the inactive pane's cursor must leave the focus on pane {second}"
    );

    s.core.capture_views();
    s.poll_written(
        &format!(
            "pane {first_index} to be written at {first_view:?} and the active pane \
             {second_index} at {second_view:?}. The inactive pane's old cursor means only the \
             active pane was captured"
        ),
        |tab| edit_at(tab, first_index, first_view) && edit_at(tab, second_index, second_view),
    );
    s.core.shutdown().expect("shutdown should be Ok");
}

/// SV29: while a front-end holds a pane's view, a capture keeps the view last written for it,
/// whatever Neovim shows; once released, the next capture takes Neovim's view again.
#[test]
fn a_held_view_is_kept_until_it_is_released() {
    let s = start_saving();
    let (pane, win) = s.first();
    let long = write_long_md(&s.cwd, "long.md");
    edit_in(&s.core, &s.waiter, win, &long);

    let kept = move_cursor(&s.core, &s.waiter, win, 50);
    s.core.capture_views();
    s.poll_written(
        &format!("premise: pane 0 to be written at {kept:?}, captured before any hold"),
        |tab| edit_at(tab, 0, kept),
    );

    s.core.hold_view(pane, true);
    let moved = move_cursor(&s.core, &s.waiter, win, 150);
    s.core.capture_views();
    let held = s.written();
    let held_pane = held.as_ref().and_then(|tab| written_pane(tab, 0));
    assert!(
        held.as_ref().is_some_and(|tab| edit_at(tab, 0, kept)),
        "a capture while pane {pane} is held must keep its written view {kept:?}, not Neovim's \
         {moved:?}; pane 0 reads {held_pane:?}. Neovim's view means the capture read Neovim \
         despite the hold"
    );

    s.core.hold_view(pane, false);
    s.core.capture_views();
    s.poll_written(
        &format!(
            "pane 0 to be written at Neovim's {moved:?} once the hold is released; the held \
             {kept:?} means the release left the pane held"
        ),
        |tab| edit_at(tab, 0, moved),
    );
    s.core.shutdown().expect("shutdown should be Ok");
}

/// SV7: a tab with no folder writes an empty tab: its sidebar, and no root, focus, zoom or
/// drawer.
#[test]
fn an_empty_tab_writes_its_sidebar_and_no_layout() {
    let s = start_saving();
    s.core.set_sidebar(live_sidebar());
    s.core.set_has_folder(false);
    let expected = Tab {
        id: s.id,
        directory: String::new(),
        content: TabContent {
            root: None,
            focused: None,
            zoomed: None,
            sidebar: live_sidebar(),
            drawer: None,
            terminals: None,
        },
    };
    s.poll_written(
        &format!(
            "the written tab to be the empty tab {expected:?}. The core's cwd as the directory \
             means the folder flag was ignored and Neovim's directory was written as a folder"
        ),
        |tab| *tab == expected,
    );
    s.core.shutdown().expect("shutdown should be Ok");
}

/// SV8 and K1: a tab restored from what a core wrote writes that tab again, its ID and views
/// included, once its restore is done.
#[test]
fn a_restore_writes_what_was_saved() {
    let s = start_saving();
    let (first, first_win) = s.first();
    let (a, b) = (write_long_md(&s.cwd, "a.md"), write_long_md(&s.cwd, "b.md"));
    edit_in(&s.core, &s.waiter, first_win, &a);
    let (second, _) = split_by_op(&s.core, &s.waiter, SplitOrientation::Vertical);
    let layout = focus_pane_now(&s.core, &s.waiter, second);
    let second_win = pane_window(&layout, second);
    edit_in(&s.core, &s.waiter, second_win, &b);
    let (first_index, second_index) = (leaf_index(&layout, first), leaf_index(&layout, second));

    s.core.pane_op(PaneOp::SetArea { cols: 80, rows: 24 });
    s.core.pane_op(PaneOp::Resize {
        path: vec![],
        boundary: 0,
        fraction: 0.3,
    });
    let second_view = move_cursor(&s.core, &s.waiter, second_win, 30);
    focus_pane_now(&s.core, &s.waiter, first);
    let first_view = move_cursor(&s.core, &s.waiter, first_win, 20);
    s.core.capture_views();
    let saved = s.poll_written(
        &format!(
            "premise: core A to write pane {first_index} at {first_view:?}, pane {second_index} \
             at {second_view:?}, weights [0.3, 0.7] and the focus on pane {first_index}"
        ),
        |tab| {
            edit_at(tab, first_index, first_view)
                && edit_at(tab, second_index, second_view)
                && tab.content.focused == Some(PaneRef::Pane(first_index))
                && matches!(&tab.content.root, Some(Node::Layout(l))
                    if l.weights.len() == 2 && (l.weights[0] - 0.3).abs() < EPS)
        },
    );
    let cwd = s.cwd.clone();
    s.core.shutdown().expect("shutdown should be Ok");

    let (core, waiter) = start_core_at(cwd);
    let (store, _state) = attach_store_as(&core, saved.id);
    core.seed_tab(saved.clone());
    core.restore_panes(&saved.content);
    let (phase, _) = poll_until(
        &waiter,
        &format!(
            "the restore to end Restored with the written tab {saved:?}. Leaf cursors of None \
             mean the restored panes' views were not seeded from the saved tab, swapped cursors \
             that they were seeded onto the wrong leaves, and another id that core B's tab does \
             not carry the saved ID it is attached under"
        ),
        || {
            let tab = written(&core, &store);
            (core.pane_layout().restore, tab)
        },
        |(phase, tab)| *phase == RestorePhase::Restored && tab.as_ref() == Some(&saved),
    );
    sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let settled = written(&core, &store);
    assert_eq!(
        settled.as_ref(),
        Some(&saved),
        "once the restore is {phase:?} and its panes can be captured, the restored tab must \
         still write the saved tab, views included. A difference in a leaf's cursor means its \
         view was not seeded, or was seeded onto another leaf"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// Whether `root` is `(c - a) | b` as a tab writes it: a `Vertical` layout at halves of a
/// `Horizontal` one at halves, of the edit panes of `c` above `a`, then the edit pane of `b`,
/// whatever the panes' views.
fn moved_root_is(root: Option<&Node>, [c, a, b]: [&str; 3]) -> bool {
    let halves = |w: &[f64]| w.len() == 2 && w.iter().all(|w| (w - 0.5).abs() < EPS);
    let edits = |node: &Node, file: &str| match node {
        Node::Pane(Pane::Edit { path, .. }) => path == file,
        _ => false,
    };
    let Some(Node::Layout(Layout {
        orientation: PaneOrientation::Vertical,
        weights,
        children,
    })) = root
    else {
        return false;
    };
    let [Node::Layout(Layout {
        orientation: PaneOrientation::Horizontal,
        weights: column,
        children: stacked,
    }), right] = children.as_slice()
    else {
        return false;
    };
    halves(weights)
        && halves(column)
        && edits(right, b)
        && matches!(stacked.as_slice(), [top, bottom] if edits(top, c) && edits(bottom, a))
}

/// SV30: a layout a Move made is written as it is, and a tab restored from what it wrote shows
/// that layout, each pane on its file.
#[test]
fn a_moved_layout_survives_a_save_and_restore() {
    let s = start_saving();
    let (first, first_win) = s.first();
    let (a, b, c) = (
        write_md(&s.cwd, "a.md"),
        write_md(&s.cwd, "b.md"),
        write_md(&s.cwd, "c.md"),
    );
    edit_in(&s.core, &s.waiter, first_win, &a);
    let (second, _) = split_by_op(&s.core, &s.waiter, SplitOrientation::Vertical);
    let layout = focus_pane_now(&s.core, &s.waiter, second);
    edit_in(&s.core, &s.waiter, pane_window(&layout, second), &b);
    let (third, _) = split_by_op(&s.core, &s.waiter, SplitOrientation::Horizontal);
    let layout = focus_pane_now(&s.core, &s.waiter, third);
    edit_in(&s.core, &s.waiter, pane_window(&layout, third), &c);
    let column = |l: &PaneLayout| {
        matches!(&l.root, Some(LayoutNode::Split { orientation: SplitOrientation::Vertical, children, .. })
            if children.len() == 2
                && children[0] == LayoutNode::Leaf(first)
                && matches!(&children[1], LayoutNode::Split { orientation: SplitOrientation::Horizontal, children: stacked, .. }
                    if stacked == &vec![LayoutNode::Leaf(second), LayoutNode::Leaf(third)]))
    };
    assert!(
        column(&layout),
        "premise: the splits must give A | (B - C), A={first}, B={second}, C={third}; the root \
         reads {:?}",
        layout.root
    );

    s.core.pane_op(PaneOp::Move {
        pane: third,
        target: first,
        edge: PaneEdge::Top,
    });
    let halves = |children: Vec<LayoutNode>| LayoutNode::Split {
        orientation: SplitOrientation::Horizontal,
        weights: vec![0.5, 0.5],
        children,
    };
    let want = LayoutNode::Split {
        orientation: SplitOrientation::Vertical,
        weights: vec![0.5, 0.5],
        children: vec![
            halves(vec![LayoutNode::Leaf(third), LayoutNode::Leaf(first)]),
            LayoutNode::Leaf(second),
        ],
    };
    let moved = s.core.pane_layout();
    assert_eq!(
        moved.root,
        Some(want.clone()),
        "premise: C={third} moved onto A={first}'s top edge must give (C - A) | B, {want:?}"
    );

    let files = [c.as_str(), a.as_str(), b.as_str()];
    s.core.capture_views();
    let saved = s.poll_written(
        "the written root to be (c.md - a.md) | b.md, at halves, once the move is made. A | \
         (B - C)'s files mean the move was not written",
        |tab| moved_root_is(tab.content.root.as_ref(), files),
    );
    let cwd = s.cwd.clone();
    s.core.shutdown().expect("shutdown should be Ok");

    let (core, waiter) = start_core_at(cwd);
    let (store, _state) = attach_store_as(&core, saved.id);
    core.seed_tab(saved.clone());
    core.restore_panes(&saved.content);
    poll_until(
        &waiter,
        "the restore to end Restored and the restored tab to write (c.md - a.md) | b.md at \
         halves again",
        || {
            let tab = written(&core, &store);
            (core.pane_layout().restore, tab)
        },
        |(phase, tab)| {
            *phase == RestorePhase::Restored
                && tab
                    .as_ref()
                    .is_some_and(|t| moved_root_is(t.content.root.as_ref(), files))
        },
    );
    let restored = core.pane_layout();
    let leaves = restored.leaves();
    let nested = matches!(&restored.root, Some(LayoutNode::Split { orientation: SplitOrientation::Vertical, children, .. })
        if children.len() == 2
            && matches!(&children[0], LayoutNode::Split { orientation: SplitOrientation::Horizontal, children: stacked, .. }
                if stacked.len() == 2 && stacked.iter().all(|n| matches!(n, LayoutNode::Leaf(_))))
            && matches!(children[1], LayoutNode::Leaf(_)));
    assert!(
        nested,
        "the restored tree must be (x - y) | z, as the move left it; it reads {:?}. Two panes \
         side by side in the left slot mean the saved orientation was restored as another",
        restored.root
    );
    poll_until(
        &waiter,
        "the restored panes' windows, depth-first, to show c.md, a.md and b.md",
        || {
            leaves
                .iter()
                .map(|&p| window_file(&core, pane_window(&restored, p)))
                .collect::<Vec<_>>()
        },
        |shown| {
            shown
                == &[
                    Some("c.md".to_owned()),
                    Some("a.md".to_owned()),
                    Some("b.md".to_owned()),
                ]
        },
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// The tab S of SV9: a folder tab in `directory`, with a sidebar unlike [`live_sidebar`].
fn seed_in(directory: &Path) -> Tab {
    let file = write_md(directory, "s.md");
    Tab {
        id: TabId::random(),
        directory: directory.to_str().expect("a UTF-8 directory").to_owned(),
        content: TabContent {
            root: Some(edit(&file)),
            focused: Some(PaneRef::Pane(0)),
            zoomed: None,
            sidebar: Sidebar {
                visible: true,
                mode: Some(SidebarMode::Tree),
                ..Sidebar::default()
            },
            drawer: closed_drawer(),
            terminals: None,
        },
    }
}

/// Starts a core in a fresh canonical cwd without syncing its pane model, so nothing is captured
/// before the test hands core its seed.
fn start_unsynced() -> (WolfCore, FlushWaiter, PathBuf) {
    common::pin_default_shell();
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd.clone());
    (core, waiter, cwd)
}

/// SV9: a tab restored without its folder writes its saved tab, with the live sidebar, until it
/// has a folder, and then writes its own directory.
#[test]
fn a_tab_restored_without_its_folder_writes_its_saved_tab() {
    let (core, waiter, cwd) = start_unsynced();
    let elsewhere = tempfile::tempdir().expect("failed to create the saved tab's directory");
    let elsewhere_dir =
        std::fs::canonicalize(elsewhere.path()).expect("failed to canonicalize the directory");
    let seed = seed_in(&elsewhere_dir);
    core.seed_tab(seed.clone());
    core.set_sidebar(live_sidebar());
    core.set_has_folder(false);
    let (store, _state) = attach_store_as(&core, seed.id);

    let mut expected = seed.clone();
    expected.content.sidebar = live_sidebar();
    wait_first_pane(&core, &waiter);
    poll_written(
        &core,
        &waiter,
        &store,
        &format!(
            "the written tab to be the saved one with the live sidebar, {expected:?}. An empty \
             tab means a tab with no folder was captured over its saved tab, and the saved \
             sidebar that the seed was written without the live one"
        ),
        |tab| *tab == expected,
    );
    sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let settled = written(&core, &store);
    assert_eq!(
        settled.as_ref(),
        Some(&expected),
        "with its first pane bound, a tab with no folder whose saved tab has a directory must \
         still write that saved tab; another tab means it was captured"
    );

    core.set_has_folder(true);
    let cwd = cwd.to_str().expect("a UTF-8 cwd").to_owned();
    poll_written(
        &core,
        &waiter,
        &store,
        &format!(
            "the written directory to be the core's cwd {cwd} once the tab has a folder; the \
             saved tab's directory means the tab was never captured"
        ),
        |tab| tab.directory == cwd,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SV10: a tab whose restore failed writes the tab it was restored from, with the live sidebar,
/// not the lone pane it kept.
#[test]
fn a_failed_restore_writes_its_saved_tab() {
    let (core, waiter, cwd) = start_unsynced();
    let (a, b) = (write_md(&cwd, "a.md"), write_md(&cwd, "b.md"));
    let seed = Tab {
        id: TabId::random(),
        directory: cwd.to_str().expect("a UTF-8 cwd").to_owned(),
        content: TabContent {
            // One weight for two children: a tree the restore refuses.
            root: Some(Node::Layout(Layout {
                orientation: PaneOrientation::Vertical,
                weights: vec![1.0],
                children: vec![edit(&a), edit(&b)],
            })),
            focused: Some(PaneRef::Pane(0)),
            zoomed: None,
            sidebar: Sidebar::default(),
            drawer: closed_drawer(),
            terminals: None,
        },
    };
    core.seed_tab(seed.clone());
    core.set_sidebar(live_sidebar());
    let (store, _state) = attach_store_as(&core, seed.id);
    core.restore_panes(&seed.content);

    let mut expected = seed;
    expected.content.sidebar = live_sidebar();
    poll_until(
        &waiter,
        &format!("the restore to fail with the saved tab written, {expected:?}"),
        || {
            let tab = written(&core, &store);
            (core.pane_layout().restore, tab)
        },
        |(phase, tab)| *phase == RestorePhase::Failed && tab.as_ref() == Some(&expected),
    );
    sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let settled = written(&core, &store);
    assert_eq!(
        settled.as_ref(),
        Some(&expected),
        "a tab whose restore failed must go on writing its saved tab with the live sidebar. A \
         lone edit pane means the pane the failed restore kept was captured over it"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// SV11: a tab whose Neovim is dead keeps writing the tab it last captured.
#[test]
fn a_dead_neovim_keeps_the_last_written_tab() {
    let s = start_saving();
    let (_, win) = s.first();
    let a = write_md(&s.cwd, "a.md");
    edit_in(&s.core, &s.waiter, win, &a);
    s.poll_written("premise: the folder tab to be written with a.md", |tab| {
        tab.content.root == Some(edit(&a))
    });
    let before = s.written();

    self_sigkill(&s.core);
    poll_until(
        &s.waiter,
        "liveness() to become Dead after the SIGKILL",
        || s.core.liveness(),
        |l| *l == Liveness::Dead,
    );
    s.core.set_has_folder(false);
    sync_settle(&s.core, &s.waiter, NEGATIVE_SETTLE);
    let after = s.written();
    assert_eq!(
        after, before,
        "a tab whose Neovim is dead must keep writing its last captured tab. An empty tab means \
         a dead Neovim's panes were captured with the folder flag cleared after the death"
    );
    s.core.kill();
}

/// K2: a tab moved to another window is written there under the ID it was written with.
#[test]
fn a_tab_moved_to_another_window_keeps_its_id() {
    let s = start_saving();
    s.poll_written("premise: the tab to be written once", |_| true);

    let (w1, w2) = (WindowId::random(), WindowId::random());
    let other = Tab {
        id: TabId::random(),
        directory: String::new(),
        content: TabContent::default(),
    };
    s.store.submit(
        vec![
            WindowEntry {
                id: w1,
                tabs: vec![TabEntry::Saved(other.clone())],
                ..window_naming(s.id)
            },
            WindowEntry {
                id: w2,
                ..window_naming(s.id)
            },
        ],
        vec![vec![0], vec![0]],
    );
    s.core.sync_panes();
    assert!(
        s.store.flush(STORE_FLUSH),
        "flush must return true within {STORE_FLUSH:?}: the writer never attempted the write"
    );
    let ids: Vec<(WindowId, Vec<TabId>)> = s
        .store
        .window_state()
        .map(|state| {
            state
                .windows
                .into_iter()
                .map(|w| (w.id, w.tabs.into_iter().map(|t| t.id).collect()))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        ids,
        vec![(w1, vec![other.id]), (w2, vec![s.id])],
        "the core's tab, moved into window W2 {w2}, must be written there with the ID its core \
         is attached under, {}. Another ID on W2's tab means the tab a core posts does not carry \
         its core's ID",
        s.id
    );
    s.core.shutdown().expect("shutdown should be Ok");
}
