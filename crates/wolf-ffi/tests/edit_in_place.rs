//! Integration test of Edit in Place and the layout's in-place column across the bridge,
//! `WolfCoreHandle::edit_in_place` and `FfiPaneLayout::pane_in_place`, against a real, hermetic
//! Neovim: the first pane, plain on the startup buffer, reads `false` in the column, Edit in
//! Place turns it in place and the column reads `true`, and once the core is shut down Edit in
//! Place answers `false` and the column is empty.
//!
//! | ID | Test |
//! | --- | --- |
//! | FX1 | [`edit_in_place_and_the_in_place_column_cross_the_bridge`] |

mod common;

use common::{active_in_place, poll, poll_until, start_attached};

/// FX1.
#[test]
fn edit_in_place_and_the_in_place_column_cross_the_bridge() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let cwd = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle = start_attached(cwd.path());
    poll(
        "premise: the first pane to bind and be active over a Markdown buffer, the startup one",
        || {
            handle.sync_panes();
            active_in_place(&handle).is_some() && handle.is_markdown_active()
        },
    );
    let layout = handle.pane_layout();
    let (ids, column) = (layout.pane_ids(), layout.pane_in_place());
    let at = ids.iter().position(|&id| id == layout.active());
    assert_eq!(
        (column.len(), at.and_then(|at| column.get(at).copied())),
        (ids.len(), Some(false)),
        "pane_in_place() must hold one entry per bound pane, false at the active first pane, \
         which is plain; read (its length, its entry at the active pane) beside the {} pane ids \
         {ids:?}",
        ids.len()
    );

    assert!(
        handle.edit_in_place(),
        "edit_in_place() over the plain first pane on a Markdown buffer must answer true; false \
         means the call did not reach core's Edit in Place"
    );
    let read = poll_until(
        "pane_in_place() to read true at the active pane after edit_in_place()",
        || {
            handle.sync_panes();
            active_in_place(&handle)
        },
        |read| *read == Some(true),
    );
    assert_eq!(
        read,
        Some(true),
        "pane_in_place() must read true at the pane Edit in Place turned"
    );

    handle.shutdown();
    let (answer, column) = (handle.edit_in_place(), handle.pane_layout().pane_in_place());
    assert_eq!(
        (answer, column.len()),
        (false, 0),
        "after shutdown edit_in_place() must answer the neutral false and pane_in_place() be \
         empty; read (answer, the column's length)"
    );
}
