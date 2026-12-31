//! Integration test for the `wolf-ffi` OTHER-PANE bridge surface: the
//! "Preview in Another Pane" / "Edit in Another Pane" command pair. Where
//! `open_preview()` / `edit_source()` act IN PLACE on the active pane, this pair
//! targets ANOTHER pane: reuse the given target window when it is valid, else
//! split — an atomic split+bind performed inside Lua (`wolf_do_split("v")` plus a
//! bind), surfacing to the front-end as an ordinary vertical Split layout intent.
//!
//! The focus rule under test: **focus follows the edit-mode view of the
//! document**. Preview-in-other keeps focus in the pane EDITING the source (the
//! preview lands unfocused elsewhere); Edit-in-other moves focus to the pane now
//! editing the source.
//!
//! This drives the RUST half against a REAL, hermetic Neovim — NO mocks, per the
//! project testing policy. It is modeled on `tests/preview.rs` / `tests/edit.rs`
//! (helpers, poll idiom) and `tests/panes.rs` (the Split layout-intent drain),
//! reusing `tests/common/mod.rs`.
//!
//! ## The surface under test
//!
//! On `WolfCoreHandle`:
//!   * `preview_in_other(&self, target_win: i64) -> i64` — previews the active
//!     markdown pane's file in `target_win` (0 / invalid → split right), returning
//!     the SOURCE bufnr or the neutral 0 (gate failed / shut down)
//!   * `edit_in_other(&self, target_win: i64) -> i64` — edits the document of the
//!     active preview pane, its source, or of a window that edits in place, its own
//!     buffer, in `target_win` (0 / invalid → split, the editor lands LEFT), returning
//!     the bufnr bound into the target or the neutral 0
//!
//! Both are backed by the `_G.wolf_preview_in_other` / `_G.wolf_edit_in_other`
//! helpers in `runtime/nvim/init.lua`.
//!
//! FO1 and FO2 make a window edit in place by calling `wolf_set_in_place` over it, as core
//! does for a pane in place, and publish no layout before the command, since a publish sends
//! Neovim the model's own list, which holds no pane in place there. FO3 turns a pane in place
//! through the pane model.
//!
//! | ID | Test |
//! | --- | --- |
//! | FO1 | [`edit_in_other_from_a_window_in_place_splits_and_keeps_its_buffer`] |
//! | FO2 | [`edit_in_other_from_a_window_in_place_binds_its_buffer_at_its_cursor`] |
//! | FO3 | [`edit_in_other_from_a_pane_in_place_lands_plain_across_the_bridge`] |

mod common;

use std::thread::sleep;
use std::time::{Duration, Instant};

use common::{
    active_in_place, live_window_count, live_windows, poll, poll_last, rows_ending_with,
    seed_markdown_cwd, send_ex_command, start_attached, wait_for_active_win, wait_for_current_file,
    wait_for_markdown_active, wait_for_nonzero_active_win, wait_for_preview_active,
    wait_for_previews, wait_for_ranked, wait_for_sentinel, wait_for_window_count, FLUSH_TIMEOUT,
    POLL_INTERVAL,
};
use wolf_ffi::FfiPreview;

/// How long to keep draining intents while asserting that a Split did NOT happen.
/// Generous, so a late out-of-band Split intent cannot sneak past the NEGATIVE
/// assertion. Mirrors `preview.rs`'s `NEGATIVE_SETTLE`.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The single-pane window count (the gate no-op cases must stay here).
const ONE_PANE: usize = 1;

/// The two-pane window count reached after a split (typed or helper-driven).
const TWO_PANES: usize = 2;

/// The three-window count reached when the split fallback fires beside a
/// terminal pane (source pane + terminal pane or drawer + new split).
const THREE_WINDOWS: usize = 3;

/// `terminal_target::SPLIT_VERTICAL`: show a session in a vertical split of the window.
const TARGET_SPLIT_VERTICAL: u8 = 2;

// -- Layout-intent discriminants (mirror `panes.rs` / `mod intent_kind`) -------
/// `FfiLayoutIntent::kind()` for a window SPLIT.
const INTENT_KIND_SPLIT: u8 = 0;
/// `SplitOrientation::Vertical` discriminant (side-by-side, `:vsplit` /
/// `wolf_do_split("v")`).
const ORIENTATION_VERTICAL: u8 = 1;
/// `FfiLayoutIntent::kind()` for a DRAWER_OPEN intent (mirrors `terminal.rs` /
/// `mod intent_kind`): the `wolf_toggle_terminal` open path names the drawer
/// window through this intent.
const INTENT_KIND_DRAWER_OPEN: u8 = 2;

/// Polls `drain_intents()` until a SPLIT intent appears, returning the
/// `(orientation, from, win)` scalars of the last one drained with it. Panics with
/// `desc` on timeout.
fn poll_for_split_intent(handle: &wolf_ffi::WolfCoreHandle, desc: &str) -> (u8, i64, i64) {
    let split = poll_last(
        || {
            handle
                .drain_intents()
                .iter()
                .rev()
                .find(|intent| intent.kind() == INTENT_KIND_SPLIT)
                .map(|intent| (intent.orientation(), intent.from(), intent.win()))
        },
        Option::is_some,
    );
    split.unwrap_or_else(|| {
        panic!("timed out after {FLUSH_TIMEOUT:?} waiting for a SPLIT layout intent ({desc})")
    })
}

/// Polls `drain_intents()` until a DRAWER_OPEN intent appears, returning the `win()`
/// (the drawer window handle) of the last one drained with it. Panics with `desc` on
/// timeout.
fn poll_for_drawer_open_intent(handle: &wolf_ffi::WolfCoreHandle, desc: &str) -> i64 {
    let drawer_win = poll_last(
        || {
            handle
                .drain_intents()
                .iter()
                .rev()
                .find(|intent| intent.kind() == INTENT_KIND_DRAWER_OPEN)
                .map(|intent| intent.win())
        },
        Option::is_some,
    );
    drawer_win.unwrap_or_else(|| {
        panic!("timed out after {FLUSH_TIMEOUT:?} waiting for a DRAWER_OPEN layout intent ({desc})")
    })
}

/// Keeps draining intents for [`NEGATIVE_SETTLE`] and asserts NO Split intent
/// surfaces — the "gate rejected the call BEFORE any split" / "reuse never
/// splits" negative. The caller must have drained (or consumed) any Split intent
/// from earlier deliberate splits first.
fn assert_no_split_intent(handle: &wolf_ffi::WolfCoreHandle, desc: &str) {
    let deadline = Instant::now() + NEGATIVE_SETTLE;
    while Instant::now() < deadline {
        for intent in handle.drain_intents() {
            assert_ne!(
                intent.kind(),
                INTENT_KIND_SPLIT,
                "no Split layout intent may surface ({desc})"
            );
        }
        sleep(POLL_INTERVAL);
    }
}

/// Opens `alpha.md` as the deterministically-active buffer (the real-switch
/// barrier the siblings use: the startup buffer is a markdown `Untitled.md`, so
/// `wait_for_markdown_active(true)` alone cannot witness the `:e`).
fn open_alpha(handle: &wolf_ffi::WolfCoreHandle) {
    send_ex_command(handle, ":e alpha.md");
    wait_for_markdown_active(handle, true, "after :e alpha.md");
    wait_for_current_file(handle, "alpha.md");
}

#[test]
fn preview_in_other_splits_right_and_keeps_focus() {
    // Case 1 (split-preview) + case 7 (post-shutdown neutrals).
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = seed_markdown_cwd();
    let handle = start_attached(tmp.path());

    // --- 1. alpha.md active in the single editor pane ------------------------
    open_alpha(&handle);
    let from_win = wait_for_nonzero_active_win(&handle);
    // Discard any startup intents so the Split observed below is OURS.
    let _ = handle.drain_intents();

    // --- 2. preview_in_other(0): no valid target -> split right + bind --------
    let source_bufnr = handle.preview_in_other(0);
    assert!(
        source_bufnr > 0,
        "preview_in_other(0) on a markdown pane must return the SOURCE bufnr \
         (> 0), got {source_bufnr}"
    );

    // The split surfaces as an ordinary VERTICAL Split intent from the original
    // window (the pane model's split puts the new pane AFTER `from`, so it lands right).
    let (orientation, split_from, new_win) =
        poll_for_split_intent(&handle, "preview_in_other(0) split");
    assert_eq!(
        orientation, ORIENTATION_VERTICAL,
        "the preview_in_other split must be VERTICAL ({ORIENTATION_VERTICAL})"
    );
    assert_eq!(
        split_from, from_win,
        "the Split intent's from() must be the original (source) window"
    );
    assert_ne!(
        new_win, 0,
        "the Split intent's win() must be a nonzero new handle"
    );
    assert_ne!(
        new_win, from_win,
        "the Split intent's win() must be DISTINCT from the original window"
    );
    wait_for_window_count(&handle, TWO_PANES, "preview_in_other(0) splits");

    // --- 3. The preview is bound into the NEW window; source keeps its pane ---
    let previews = wait_for_previews(&handle, "one preview in the new window", |p| {
        p.len() == 1 && p.iter().any(|row| row.win() == new_win)
    });
    assert_eq!(
        previews[0].source_bufnr(),
        source_bufnr,
        "the preview row must carry the returned SOURCE bufnr"
    );

    // --- 4. Focus rule: focus follows the EDIT-mode view (the source editor) --
    wait_for_active_win(
        &handle,
        from_win,
        "preview_in_other keeps focus in the pane editing the source",
    );
    wait_for_markdown_active(
        &handle,
        true,
        "the focused pane still edits the markdown source",
    );
    wait_for_preview_active(
        &handle,
        false,
        "the focused pane is NOT the preview (it landed in the other pane)",
    );

    // --- 5. Shutdown: both calls return the neutral 0 -------------------------
    handle.shutdown();
    assert_eq!(
        handle.preview_in_other(0),
        0,
        "after shutdown preview_in_other() must be the neutral 0"
    );
    assert_eq!(
        handle.edit_in_other(0),
        0,
        "after shutdown edit_in_other() must be the neutral 0"
    );

    drop(tmp);
}

#[test]
fn edit_in_other_splits_and_moves_focus_to_the_source_editor() {
    // Case 2 (split-edit): the scratch stays in the new right window, the source binds into the
    // original left one and takes focus.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = seed_markdown_cwd();
    let handle = start_attached(tmp.path());

    // --- 1. alpha.md, then the in-place preview (active pane becomes preview) --
    open_alpha(&handle);
    let scratch_bufnr = handle.open_preview();
    assert!(
        scratch_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {scratch_bufnr}"
    );
    wait_for_window_count(&handle, ONE_PANE, "in-place preview creates no pane");
    wait_for_preview_active(&handle, true, "the active pane is now the preview");
    let previews = wait_for_previews(&handle, "one alpha.md preview", |p| {
        p.len() == 1 && p.iter().any(|row| row.source_name() == "alpha.md")
    });
    let preview_win = previews[0].win();
    assert!(
        preview_win > 0,
        "the preview row must carry a real window handle (> 0), got {preview_win}"
    );
    let _ = handle.drain_intents();

    // --- 2. edit_in_other(0): split; scratch right, source left, focus left ----
    let returned = handle.edit_in_other(0);
    assert_ne!(
        returned, 0,
        "edit_in_other(0) on the active preview pane must return the bufnr bound \
         into the target window (nonzero)"
    );

    let (orientation, split_from, new_win) =
        poll_for_split_intent(&handle, "edit_in_other(0) split");
    assert_eq!(
        orientation, ORIENTATION_VERTICAL,
        "the edit_in_other split must be VERTICAL ({ORIENTATION_VERTICAL})"
    );
    assert_eq!(
        split_from, preview_win,
        "the Split intent's from() must be the (formerly preview) original window"
    );
    assert_ne!(new_win, preview_win, "the new window must be distinct");
    wait_for_window_count(&handle, TWO_PANES, "edit_in_other(0) splits");

    // The scratch stays in the NEW window: previews() re-emits with the single
    // preview row now carrying the new (right) window.
    wait_for_previews(&handle, "the scratch moved to the new window", |p| {
        p.len() == 1 && p.iter().any(|row| row.win() == new_win)
    });

    // --- 3. Focus rule: the ORIGINAL window now edits the source, focused ------
    wait_for_active_win(
        &handle,
        preview_win,
        "edit_in_other moves focus to the pane now EDITING the source",
    );
    wait_for_current_file(&handle, "alpha.md");
    wait_for_preview_active(
        &handle,
        false,
        "the focused pane edits the source, so is_preview_active falls",
    );
    wait_for_markdown_active(
        &handle,
        true,
        "the focused pane shows the markdown source again",
    );

    handle.shutdown();
    drop(tmp);
}

#[test]
fn preview_in_other_reuses_an_existing_pane_without_splitting() {
    // Case 3 (reuse-preview): passing an open second pane reuses it, with no Split and no focus move.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = seed_markdown_cwd();
    let handle = start_attached(tmp.path());

    // --- 1. alpha.md, then a typed :vsplit into TWO editor panes --------------
    open_alpha(&handle);
    send_ex_command(&handle, ":vsplit");
    // Consume the :vsplit's OWN Split intent so the negative drain below only
    // sees intents from the reuse call.
    let (_, _, vsplit_new_win) = poll_for_split_intent(&handle, "the typed :vsplit");
    wait_for_window_count(&handle, TWO_PANES, "after the typed :vsplit");

    // The active pane is the new split; the OTHER pane is the reuse target.
    let active = wait_for_nonzero_active_win(&handle);
    let other_win = live_windows(&handle)
        .iter()
        .map(|(_, win)| *win)
        .find(|win| *win != active)
        .expect("two live windows must yield a non-active other window");
    assert!(
        active == vsplit_new_win || other_win == vsplit_new_win,
        "the :vsplit's new window must be one of the two live windows"
    );

    // --- 2. preview_in_other(other_win): bind into the target, focus untouched --
    let source_bufnr = handle.preview_in_other(other_win);
    assert!(
        source_bufnr > 0,
        "preview_in_other(other_win) on a markdown pane must return the SOURCE \
         bufnr (> 0), got {source_bufnr}"
    );
    wait_for_previews(&handle, "the other pane previews alpha.md", |p| {
        p.iter()
            .any(|row| row.win() == other_win && row.source_bufnr() == source_bufnr)
    });

    // --- 3. Negatives: no split, no focus move --------------------------------
    assert_no_split_intent(&handle, "reusing an existing pane must NOT split");
    assert_eq!(
        live_window_count(&handle),
        TWO_PANES,
        "reusing an existing pane must keep the window count at two",
    );
    assert_eq!(
        handle.active_win(),
        active,
        "preview_in_other must leave focus in the source-editing pane",
    );
    wait_for_markdown_active(
        &handle,
        true,
        "the focused pane still edits the markdown source",
    );

    handle.shutdown();
    drop(tmp);
}

#[test]
fn edit_in_other_reuses_an_existing_pane_and_focuses_it() {
    // Case 4 (reuse-edit): the source binds into the passed pane and focuses it; the preview stays.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = seed_markdown_cwd();
    let handle = start_attached(tmp.path());

    // --- 1. alpha.md, :vsplit, then the in-place preview in the ACTIVE pane ----
    open_alpha(&handle);
    send_ex_command(&handle, ":vsplit");
    let _ = poll_for_split_intent(&handle, "the typed :vsplit");
    wait_for_window_count(&handle, TWO_PANES, "after the typed :vsplit");

    let scratch_bufnr = handle.open_preview();
    assert!(
        scratch_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {scratch_bufnr}"
    );
    wait_for_preview_active(&handle, true, "the active pane is now the preview");
    let previews = wait_for_previews(&handle, "one alpha.md preview", |p| {
        p.len() == 1 && p.iter().any(|row| row.source_name() == "alpha.md")
    });
    let preview_win = previews[0].win();
    let other_win = live_windows(&handle)
        .iter()
        .map(|(_, win)| *win)
        .find(|win| *win != preview_win)
        .expect("two live windows must yield a non-preview other window");

    // --- 2. edit_in_other(other_win): bind the source there, focus it ---------
    let returned = handle.edit_in_other(other_win);
    assert_ne!(
        returned, 0,
        "edit_in_other(other_win) on the active preview pane must return the \
         bufnr bound into the target (nonzero)"
    );
    wait_for_active_win(
        &handle,
        other_win,
        "edit_in_other moves focus to the pane now EDITING the source",
    );
    wait_for_current_file(&handle, "alpha.md");

    // --- 3. The preview window is untouched; layout unchanged ----------------
    let after = wait_for_previews(&handle, "the preview window keeps its preview", |p| {
        p.iter().any(|row| row.win() == preview_win)
    });
    assert!(
        after.iter().any(|row| row.win() == preview_win),
        "the original preview window must still appear in previews(): {:?}",
        after.iter().map(FfiPreview::win).collect::<Vec<_>>(),
    );
    assert_eq!(
        live_window_count(&handle),
        TWO_PANES,
        "reusing an existing pane must keep the window count at two",
    );
    assert_no_split_intent(&handle, "reusing an existing pane must NOT split");

    handle.shutdown();
    drop(tmp);
}

#[test]
fn gates_reject_without_splitting_and_invalid_target_falls_back_to_split() {
    // Cases 5 (gates) and 6 (invalid target): the gate runs before any split, so a rejected call
    // leaves the layout untouched.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // alpha.md plus a plain-text file for the non-markdown gate case.
    let tmp = seed_markdown_cwd();
    std::fs::write(tmp.path().join("notes.txt"), "plain text notes\n")
        .expect("failed to write notes.txt");
    let handle = start_attached(tmp.path());

    // --- 1. Non-markdown gate: preview_in_other(0) is a 0 no-op, NO split -----
    send_ex_command(&handle, ":e notes.txt");
    wait_for_markdown_active(&handle, false, "after :e notes.txt");
    wait_for_current_file(&handle, "notes.txt");
    let _ = handle.drain_intents();
    assert_eq!(
        handle.preview_in_other(0),
        0,
        "preview_in_other(0) on a non-markdown pane must return the neutral 0"
    );
    assert_no_split_intent(
        &handle,
        "the markdown gate runs BEFORE the split, so a rejected call must not split",
    );
    assert_eq!(
        live_window_count(&handle),
        ONE_PANE,
        "a gate-rejected preview_in_other must leave the single pane alone",
    );
    assert!(
        handle.previews().is_empty(),
        "a gate-rejected preview_in_other must leave previews() empty",
    );

    // --- 2. Off-preview gate: edit_in_other(0) is a 0 no-op -------------------
    open_alpha(&handle);
    wait_for_preview_active(
        &handle,
        false,
        "a plain markdown editor pane is not a preview",
    );
    assert_eq!(
        handle.edit_in_other(0),
        0,
        "edit_in_other(0) off a NON-preview pane must return the neutral 0"
    );
    assert_eq!(
        live_window_count(&handle),
        ONE_PANE,
        "a gate-rejected edit_in_other must leave the single pane alone",
    );

    // --- 3. Invalid target (the active window ITSELF) -> split fallback -------
    let active = wait_for_nonzero_active_win(&handle);
    let _ = handle.drain_intents();
    let source_bufnr = handle.preview_in_other(active);
    assert!(
        source_bufnr > 0,
        "preview_in_other(<the active win>) must fall back to the split path and \
         return the SOURCE bufnr (> 0), got {source_bufnr}"
    );
    let (orientation, split_from, new_win) =
        poll_for_split_intent(&handle, "the invalid-target split fallback");
    assert_eq!(
        orientation, ORIENTATION_VERTICAL,
        "the fallback split must be VERTICAL ({ORIENTATION_VERTICAL})"
    );
    assert_eq!(
        split_from, active,
        "the fallback Split intent's from() must be the active window"
    );
    wait_for_window_count(&handle, TWO_PANES, "the invalid-target fallback splits");
    wait_for_previews(&handle, "the preview landed in the NEW window", |p| {
        p.len() == 1 && p.iter().any(|row| row.win() == new_win)
    });
    assert_ne!(
        new_win, active,
        "the preview must NOT land in the (invalid) target: the active window itself"
    );

    handle.shutdown();
    drop(tmp);
}

/// Calls `preview_in_other(target_win)` from the markdown pane `source_win` and asserts the
/// terminal pane `target_win`, which shows `session`, is rejected as a target: the call takes
/// the split path, the preview lands in the new split, the terminal pane keeps its session, and
/// focus stays in the source pane.
fn assert_terminal_target_rejected(
    handle: &wolf_ffi::WolfCoreHandle,
    source_win: i64,
    target_win: i64,
    session: u64,
    what: &str,
) {
    let _ = handle.drain_intents();
    let source_bufnr = handle.preview_in_other(target_win);
    assert!(
        source_bufnr > 0,
        "preview_in_other(<the {what} win>) must fall back to the split path and return the \
         SOURCE bufnr (> 0), got {source_bufnr}"
    );
    let (orientation, split_from, new_win) =
        poll_for_split_intent(handle, &format!("the {what}-target split fallback"));
    assert_eq!(
        (orientation, split_from),
        (ORIENTATION_VERTICAL, source_win),
        "the fallback must split the markdown pane {source_win} VERTICALLY; no split at all \
         (a timeout above) means the {what} was accepted as the target"
    );
    assert_ne!(
        new_win, target_win,
        "the split's new window must be DISTINCT from the {what} window"
    );
    wait_for_window_count(
        handle,
        THREE_WINDOWS,
        &format!("the {what}-target fallback splits (source + {what} + new split)"),
    );

    let previews = wait_for_previews(handle, "the preview landed in the new split", |p| {
        p.len() == 1 && p.iter().any(|row| row.win() == new_win)
    });
    assert!(
        !previews.iter().any(|row| row.win() == target_win),
        "no preview row may ever bind the {what} window: {:?}",
        previews.iter().map(FfiPreview::win).collect::<Vec<_>>(),
    );
    assert_eq!(
        handle.win_buffer(target_win).terminal(),
        session,
        "the {what} window {target_win} must still show session {session}; another value means \
         the preview replaced its placeholder"
    );

    // Focus rule unchanged: the source editor stays focused after the fallback.
    wait_for_active_win(
        handle,
        source_win,
        "preview_in_other keeps focus in the pane editing the source",
    );
}

#[test]
fn drawer_target_is_rejected_and_falls_back_to_split() {
    // The drawer is never a bind target (`w:wolf_drawer`), so passing it takes the split path and
    // the drawer keeps its session.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    common::pin_default_shell();

    let tmp = seed_markdown_cwd();
    let handle = start_attached(tmp.path());

    // --- 1. alpha.md active in the single editor pane ------------------------
    open_alpha(&handle);
    let source_win = wait_for_nonzero_active_win(&handle);

    // --- 2. Open the terminal drawer; capture its window from DRAWER_OPEN -----
    handle.toggle_terminal();
    let drawer_win = poll_for_drawer_open_intent(&handle, "toggle_terminal opens the drawer");
    assert_ne!(drawer_win, 0, "the drawer window handle must be nonzero");
    wait_for_window_count(&handle, TWO_PANES, "the drawer window is open");
    poll(
        &format!("the drawer window {drawer_win} to show a core session"),
        || handle.win_buffer(drawer_win).terminal() != 0,
    );
    let session = handle.win_buffer(drawer_win).terminal();

    // --- 3. Focus back in the markdown pane, as a front-end does on a click ---
    handle.focus_win(source_win);
    wait_for_active_win(&handle, source_win, "back in the markdown pane");
    wait_for_markdown_active(&handle, true, "the markdown pane is focused again");

    // --- 4. preview_in_other(<drawer win>): rejected target -> split fallback --
    assert_terminal_target_rejected(&handle, source_win, drawer_win, session, "drawer");

    handle.shutdown();
    drop(tmp);
}

#[test]
fn terminal_pane_target_is_rejected_and_falls_back_to_split() {
    // A split terminal pane is never a bind target (`b:wolf_terminal_id`), so passing it takes the
    // split path and the pane keeps its session.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = seed_markdown_cwd();
    let handle = start_attached(tmp.path());

    // --- 1. alpha.md active in the single editor pane ------------------------
    open_alpha(&handle);
    let source_win = wait_for_nonzero_active_win(&handle);
    let _ = handle.drain_intents();

    // --- 2. A terminal pane in a vertical split of it -------------------------
    let session =
        handle.open_terminal(source_win, TARGET_SPLIT_VERTICAL, "exec /bin/sh".to_owned());
    assert_ne!(
        session, 0,
        "open_terminal must start the split terminal pane's session"
    );
    let (_, _, terminal_win) = poll_for_split_intent(&handle, "the terminal pane's split");
    wait_for_window_count(&handle, TWO_PANES, "the terminal pane is open");
    assert_eq!(
        handle.win_buffer(terminal_win).terminal(),
        session,
        "the split's new window must show the session open_terminal started"
    );

    // --- 3. Focus back in the markdown pane, as a front-end does on a click ---
    handle.focus_win(source_win);
    wait_for_active_win(&handle, source_win, "back in the markdown pane");
    wait_for_markdown_active(&handle, true, "the markdown pane is focused again");

    // --- 4. preview_in_other(<terminal pane win>): rejected -> split fallback -
    assert_terminal_target_rejected(&handle, source_win, terminal_win, session, "terminal pane");

    handle.shutdown();
    drop(tmp);
}

#[test]
fn edit_in_other_falls_back_to_edit_when_the_source_bufnr_is_stale() {
    // Stale-bufnr fallback: with the source wiped, `wolf_edit_in_other` `:edit`s its path and still
    // returns non-zero, unlike `wolf_edit_source`.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = seed_markdown_cwd();
    let handle = start_attached(tmp.path());

    // --- 1. alpha.md, then the in-place preview (active pane becomes preview) --
    open_alpha(&handle);
    let scratch_bufnr = handle.open_preview();
    assert!(
        scratch_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {scratch_bufnr}"
    );
    wait_for_preview_active(&handle, true, "the active pane is now the preview");
    let previews = wait_for_previews(&handle, "one alpha.md preview", |p| {
        p.len() == 1 && p.iter().any(|row| row.source_name() == "alpha.md")
    });
    let preview_win = previews[0].win();
    let stale_source_bufnr = previews[0].source_bufnr();
    assert!(
        stale_source_bufnr > 0,
        "the preview row must carry alpha.md's real source bufnr (> 0), got \
         {stale_source_bufnr}"
    );

    // --- 2. Wipe the undisplayed source so the recorded bufnr goes stale. The picker losing its
    // alpha.md row is the wipe barrier.
    send_ex_command(&handle, &format!(":bwipeout {stale_source_bufnr}"));
    wait_for_ranked(&handle, "the wiped source leaves the picker", |rows| {
        rows_ending_with(rows, "alpha.md") == 0
    });
    let _ = handle.drain_intents();

    // --- 3. edit_in_other(0): the stale bufnr takes the :edit fallback ---------
    let returned = handle.edit_in_other(0);
    assert_ne!(
        returned, 0,
        "edit_in_other(0) with a stale source bufnr must still return the bufnr \
         bound into the target (the :edit fallback reports non-zero)"
    );
    assert_ne!(
        returned, stale_source_bufnr,
        "the :edit fallback must produce a FRESH buffer for the source path \
         (bufnrs are never reused within a session)"
    );
    let (orientation, split_from, new_win) =
        poll_for_split_intent(&handle, "the stale-bufnr edit_in_other split");
    assert_eq!(
        orientation, ORIENTATION_VERTICAL,
        "the edit_in_other split must be VERTICAL ({ORIENTATION_VERTICAL})"
    );
    assert_eq!(
        split_from, preview_win,
        "the Split intent's from() must be the (formerly preview) original window"
    );
    wait_for_window_count(&handle, TWO_PANES, "edit_in_other(0) splits");

    // --- 4. The source is edited again in the focused original window ---------
    wait_for_active_win(
        &handle,
        preview_win,
        "edit_in_other moves focus to the pane now EDITING the source",
    );
    wait_for_current_file(&handle, "alpha.md");
    wait_for_preview_active(
        &handle,
        false,
        "the focused pane edits the re-opened source, so is_preview_active falls",
    );
    wait_for_markdown_active(
        &handle,
        true,
        "the focused pane shows the markdown source again",
    );
    // The scratch stays in the NEW (right) window.
    wait_for_previews(&handle, "the scratch moved to the new window", |p| {
        p.iter().any(|row| row.win() == new_win)
    });

    handle.shutdown();
    drop(tmp);
}

/// The `:lua` line that makes Neovim's current window one that edits in place, as core's
/// `wolf_set_in_place` call does for a pane in place.
const SET_CURRENT_IN_PLACE: &str = ":lua wolf_set_in_place({ vim.api.nvim_get_current_win() })";

/// Has the captive Neovim write `expr`, a Vim expression giving a string or a number, to `path`
/// in `dir`, behind every key sent before it, and returns the line it wrote.
fn probe_line(
    handle: &wolf_ffi::WolfCoreHandle,
    dir: &std::path::Path,
    name: &str,
    expr: &str,
) -> String {
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    send_ex_command(
        handle,
        &format!(":call writefile([{expr}], '{}')", path.display()),
    );
    wait_for_sentinel(&path, 1).trim().to_owned()
}

/// FO1.
#[test]
fn edit_in_other_from_a_window_in_place_splits_and_keeps_its_buffer() {
    // The split path from a window in place: the new right window keeps its buffer, the window
    // it ran from keeps it too and takes focus.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = seed_markdown_cwd();
    let handle = start_attached(tmp.path());

    // --- 1. alpha.md in the one window, which edits in place ------------------
    open_alpha(&handle);
    let from_win = wait_for_nonzero_active_win(&handle);
    send_ex_command(&handle, SET_CURRENT_IN_PLACE);
    let alpha_bufnr = probe_line(&handle, tmp.path(), "fo1-bufnr.txt", "bufnr('%')");
    let _ = handle.drain_intents();

    // --- 2. edit_in_other(0): a split, the buffer in both windows -------------
    let returned = handle.edit_in_other(0);
    assert_eq!(
        returned.to_string(),
        alpha_bufnr,
        "edit_in_other(0) from the window in place must answer alpha.md's buffer {alpha_bufnr}; \
         0 means it was refused from a window in place"
    );
    let (orientation, split_from, new_win) =
        poll_for_split_intent(&handle, "edit_in_other(0) from a window in place");
    assert_eq!(
        (orientation, split_from),
        (ORIENTATION_VERTICAL, from_win),
        "the split must be VERTICAL ({ORIENTATION_VERTICAL}) from the window in place {from_win}; \
         read (orientation, from)"
    );
    wait_for_window_count(&handle, TWO_PANES, "edit_in_other(0) splits");
    let shown = [from_win, new_win].map(|win| handle.win_buffer(win).abs_path());
    assert!(
        new_win != from_win && shown.iter().all(|path| path.ends_with("alpha.md")),
        "both the window the command ran from, {from_win}, and the split's new window, \
         {new_win}, must show alpha.md; they show {shown:?}"
    );
    wait_for_active_win(
        &handle,
        from_win,
        "edit_in_other moves focus to the window it ran from, which now edits",
    );

    handle.shutdown();
    drop(tmp);
}

/// FO2.
#[test]
fn edit_in_other_from_a_window_in_place_binds_its_buffer_at_its_cursor() {
    // The bind path from a window in place: its buffer goes into the other window at its cursor,
    // which takes focus, and nothing splits.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = seed_markdown_cwd();
    std::fs::write(tmp.path().join("beta.md"), "# Beta Heading\n")
        .expect("failed to write beta.md");
    let handle = start_attached(tmp.path());

    // --- 1. Two windows: beta.md in the split, alpha.md in the first ----------
    open_alpha(&handle);
    let first_win = wait_for_nonzero_active_win(&handle);
    send_ex_command(&handle, ":vsplit");
    let _ = poll_for_split_intent(&handle, "the typed :vsplit");
    wait_for_window_count(&handle, TWO_PANES, "after the typed :vsplit");
    send_ex_command(&handle, ":e beta.md");
    wait_for_current_file(&handle, "beta.md");
    let other_win = wait_for_nonzero_active_win(&handle);
    assert_ne!(
        other_win, first_win,
        "premise: the :vsplit's new window is current and shows beta.md"
    );

    // --- 2. Back in the first, its cursor moved; it edits in place ------------
    send_ex_command(&handle, ":wincmd p");
    wait_for_active_win(&handle, first_win, "premise: back in the first window");
    wait_for_current_file(&handle, "alpha.md");
    send_ex_command(&handle, ":call cursor(3, 3)");
    send_ex_command(&handle, SET_CURRENT_IN_PLACE);
    let cursor_of = |name: &str, win: i64| {
        probe_line(
            &handle,
            tmp.path(),
            name,
            &format!("join(nvim_win_get_cursor({win}), ',')"),
        )
    };
    let at = cursor_of("fo2-before.txt", first_win);
    assert_eq!(
        at, "3,2",
        "premise: `:call cursor(3, 3)` puts the first window's cursor at line 3, byte 2"
    );
    let _ = handle.drain_intents();

    // --- 3. edit_in_other(<the other window>): bind there at the cursor -------
    let returned = handle.edit_in_other(other_win);
    assert_ne!(
        returned, 0,
        "edit_in_other(<the other window>) from the window in place must answer the bufnr bound \
         there; 0 means it was refused from a window in place"
    );
    wait_for_active_win(
        &handle,
        other_win,
        "edit_in_other moves focus to the window it bound into",
    );
    wait_for_current_file(&handle, "alpha.md");
    let landed = cursor_of("fo2-after.txt", other_win);
    assert_eq!(
        landed, at,
        "the other window {other_win} must take alpha.md at the first window's cursor {at}; it \
         reads {landed}, its own cursor in alpha.md"
    );
    assert_no_split_intent(&handle, "a bind into the other window must NOT split");
    assert_eq!(
        live_window_count(&handle),
        TWO_PANES,
        "a bind into the other window must keep the window count at two",
    );

    handle.shutdown();
    drop(tmp);
}

/// FO3.
#[test]
fn edit_in_other_from_a_pane_in_place_lands_plain_across_the_bridge() {
    // Through the pane model: from a lone pane in place, the split leaves the pane it ran from
    // plain and active on the left, and the new pane in place on its right.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = seed_markdown_cwd();
    let handle = start_attached(tmp.path());
    poll(
        "premise: the first pane to bind and be active over a Markdown buffer",
        || {
            handle.sync_panes();
            active_in_place(&handle).is_some() && handle.is_markdown_active()
        },
    );
    open_alpha(&handle);
    assert!(
        handle.edit_in_place(),
        "premise: edit_in_place() turns the plain pane on alpha.md in place"
    );
    poll("premise: the active pane to read in place", || {
        handle.sync_panes();
        active_in_place(&handle) == Some(true)
    });
    assert_eq!(
        handle.other_pane_window(false),
        Some(0),
        "premise: the lone pane asks for a split"
    );

    let returned = handle.edit_in_other(0);
    assert_ne!(
        returned, 0,
        "edit_in_other(0) from the pane in place must answer the bufnr it bound; 0 means it was \
         refused from a pane in place"
    );
    let (ids, column, active) = poll_last(
        || {
            handle.sync_panes();
            let layout = handle.pane_layout();
            (layout.pane_ids(), layout.pane_in_place(), layout.active())
        },
        |(ids, column, _)| ids.len() == 2 && column.contains(&true),
    );
    assert_eq!(
        (column.clone(), ids.first().copied()),
        (vec![false, true], Some(active)),
        "after the split, pane_in_place() must read [false, true] over the pane ids {ids:?}, the \
         pane the command ran from first, plain and active ({active}), and the new pane in place; \
         read (the column, the first id)"
    );

    handle.shutdown();
    drop(tmp);
}
