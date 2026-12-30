//! Tests of the Edit in Place command through the function the GTK dispatch runs once the press
//! is offered, `wolf_gnome::pane_view::edit_in_place`, over a tab's core served inside the app,
//! against a real Neovim: over a plain edit pane on a Markdown file it turns the pane in place
//! with no toast, and over a preview it edits the preview's source in place in that pane
//! (`specs/pane-model.md#the-edit-in-place-command`).
//!
//! No display and no compositor: the function takes the tab's core cell, not a widget. Requires
//! `WOLF_NVIM_BIN`, which `common::config_in` panics without.
//!
//! | ID | Test |
//! | --- | --- |
//! | GE1 | [`edit_in_place_turns_a_plain_markdown_pane_in_place_with_no_toast`] |
//! | GE2 | [`edit_in_place_edits_a_previews_source_in_place`] |

mod common;

use std::path::PathBuf;

use wolf_core::{EditMode, InputEvent, PaneId};
use wolf_gnome::pane_view::edit_in_place;
use wolf_gnome::tab_core::TabCore;
use wolf_gnome::tab_view::CoreCell;

use common::{close_tab, poll_core, start_tab, unique_temp_dir, FlushWaiter};

/// The Markdown file each case writes into its core's working directory and opens.
const DOC: &str = "doc.md";

/// What GE1 echoes after the command, so that a toast the command queued before it has shown by
/// the time this does. Premise, measured on the pinned Neovim: two echoes sent one after the
/// other both stay in the toast, the later one beside the earlier, not over it.
const MARKER: &str = "edit in place marker";

/// The toast's lines, each its chunks' text.
fn toast_lines(core: &TabCore) -> Vec<String> {
    core.read_snapshot()
        .toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|chunk| chunk.text.as_str()).collect())
        .collect()
}

/// The layout's active pane and its mode, `None` for either when it has none.
fn active_mode(core: &TabCore) -> (Option<PaneId>, Option<EditMode>) {
    let layout = core.pane_layout();
    let mode = layout
        .active
        .and_then(|active| layout.pane(active))
        .and_then(|pane| pane.edit_mode);
    (layout.active, mode)
}

/// Starts a tab's core in a fresh directory holding [`DOC`], opens it and waits until it is the
/// current file, a Markdown buffer, and the active pane has a mode. Returns the cell, its waiter
/// and the active pane with its mode.
fn start_on_doc() -> (CoreCell, FlushWaiter, PaneId, EditMode) {
    let cwd = unique_temp_dir("wolf-gnome-edit-in-place");
    std::fs::write(cwd.join(DOC), "# Doc\n\nA paragraph.\n").expect("failed to write doc.md");
    let (cell, waiter) = start_tab(cwd);
    if let Some(core) = cell.borrow().as_ref() {
        core.send_input(InputEvent::Open {
            path: PathBuf::from(DOC),
        });
    }
    let (file, markdown, (pane, mode)) = poll_core(
        &cell,
        &waiter,
        |core| {
            let (file, markdown) = {
                let snap = core.read_snapshot();
                (snap.current_file.clone(), snap.is_markdown_active())
            };
            (file, markdown, active_mode(core))
        },
        |(file, markdown, (_, mode))| {
            file.as_ref().is_some_and(|f| f.ends_with(DOC)) && *markdown && mode.is_some()
        },
    );
    assert!(
        file.as_ref().is_some_and(|f| f.ends_with(DOC)) && markdown,
        "premise: opening {DOC} must make it the current file, a Markdown buffer; it is {file:?}, \
         Markdown: {markdown}"
    );
    match (pane, mode) {
        (Some(pane), Some(mode)) => (cell, waiter, pane, mode),
        seen => panic!("premise: the active pane must have a mode; read {seen:?}"),
    }
}

/// GE1. Over the first pane, plain on [`DOC`], Edit in Place answers `true`, turns the pane in
/// place and shows no toast.
#[test]
fn edit_in_place_turns_a_plain_markdown_pane_in_place_with_no_toast() {
    let (cell, waiter, pane, mode) = start_on_doc();
    assert_eq!(mode, EditMode::Plain, "premise: the first pane is plain");
    let before = {
        let core = cell.borrow();
        toast_lines(core.as_ref().expect("the case's core was taken out"))
    };

    let changed = edit_in_place(&cell);
    assert!(
        changed,
        "Edit in Place over the plain pane {pane} on {DOC} must answer true; false means it did \
         not reach core's command, or core took the pane for one it leaves as it is"
    );
    let after = {
        let core = cell.borrow();
        active_mode(core.as_ref().expect("the case's core was taken out"))
    };
    assert_eq!(
        after,
        (Some(pane), Some(EditMode::InPlace)),
        "Edit in Place must turn the active pane {pane} in place where it stands; read (active \
         pane, its mode): Plain means it did not reach the pane, None that the pane lost its mode"
    );

    if let Some(core) = cell.borrow().as_ref() {
        core.echo_error(MARKER);
    }
    let shown = poll_core(&cell, &waiter, toast_lines, |lines| {
        lines.iter().any(|line| line == MARKER)
    });
    let new_lines: Vec<&String> = shown.iter().filter(|line| !before.contains(line)).collect();
    assert_eq!(
        new_lines,
        [MARKER],
        "Edit in Place must show no toast: the toast's lines that were not there before it are \
         the marker echoed after it alone; a line beside it is a message the command showed"
    );
    close_tab(&cell);
}

/// GE2. Over the first pane previewing [`DOC`], Edit in Place answers `true`, and the pane's
/// window comes to show [`DOC`] with no preview, the pane in place and active, Neovim's current
/// window its own, and `Snapshot.in_place` an entry for it on [`DOC`].
#[test]
fn edit_in_place_edits_a_previews_source_in_place() {
    let (cell, waiter, pane, _) = start_on_doc();
    let (preview, win) = {
        let core = cell.borrow();
        let core = core.as_ref().expect("the case's core was taken out");
        let win = core
            .pane_layout()
            .pane(pane)
            .map(|p| p.win)
            .expect("premise: the active pane is bound to a window");
        (core.open_preview(), win)
    };
    assert!(
        preview > 0,
        "premise: open_preview on {DOC} previews it, but it answered {preview}"
    );
    let previewing = poll_core(
        &cell,
        &waiter,
        |core| core.read_snapshot().previews.contains_key(&win) && active_mode(core).1.is_none(),
        |previewing| *previewing,
    );
    assert!(
        previewing,
        "premise: pane {pane}'s window {win} must show the preview, with no mode, before the \
         command"
    );

    let changed = edit_in_place(&cell);
    assert!(
        changed,
        "Edit in Place over the preview pane {pane} must answer true; false means Edit did not \
         bind the preview's source"
    );
    let want = (
        true,
        false,
        Some(win),
        Some(DOC.to_owned()),
        (Some(pane), Some(EditMode::InPlace)),
    );
    let seen = poll_core(
        &cell,
        &waiter,
        |core| {
            let snap_read = {
                let snap = core.read_snapshot();
                let file_of = |path: Option<&std::path::Path>| {
                    path.and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                };
                (
                    file_of(snap.win_buffers.get(&win).and_then(|b| b.path.as_deref())).as_deref()
                        == Some(DOC),
                    snap.previews.contains_key(&win),
                    snap.active_win,
                    file_of(snap.in_place.get(&win).map(|e| e.source_path.as_path())),
                )
            };
            (
                snap_read.0,
                snap_read.1,
                snap_read.2,
                snap_read.3,
                active_mode(core),
            )
        },
        |seen| *seen == want,
    );
    assert_eq!(
        seen, want,
        "the preview pane {pane} must come to edit {DOC} in place in its window {win}, active; \
         read (window shows {DOC}, window previews, Neovim's current window, the in_place \
         entry's file, (active pane, its mode))"
    );
    close_tab(&cell);
}
