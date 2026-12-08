//! Integration test for the `wolf-ffi` BUFFER-PICKER bridge surface: the opaque
//! `FfiBufferPicker` returned by `WolfCoreHandle::buffer_picker()` (seeded from a
//! blocking `list_buffers()` snapshot taken at construction), its
//! `ranked(query, max) -> Vec<FfiBufferRow>` ranker, and the HANDLE-level activation
//! `WolfCoreHandle::switch_buffer(bufnr)` (which resolves `active_win()` live and
//! window-scopes the switch via `nvim_win_set_buf`, then restores that pane's saved
//! `(winid, bufnr)` view).
//!
//! This drives the RUST half against a REAL, hermetic Neovim — NO mocks, per the
//! project testing policy. It is modeled on `tests/command_palette.rs` and
//! `tests/panes.rs`, reusing `tests/common/mod.rs`; the
//! `//crates/wolf-ffi:buffer_picker` `rust_test` target runs it under Bazel.
//!
//! ## Test-per-session
//!
//! Each `#[test]` walks a stateful sequence against its OWN single embedded
//! Neovim (create buffers, snapshot bufnrs, then observe), mirroring
//! `command_palette.rs`. The first covers listing/switching/view round-trips;
//! the second covers the pane-mode UNION listing (one row per file across
//! edited + previewed, no `Preview: ` scratch rows).

mod common;

use std::thread::sleep;
use std::time::Duration;

use common::{
    bufnr_for_suffix, char_key, poll_until, rows_ending_with, send_ex_command, start_attached,
    wait_for_previews, wait_for_ranked, wait_for_window_count,
};
use wolf_ffi::FfiBufferRow;

/// Line count for each generated temp buffer — comfortably larger than the 24-row
/// grid so a `G` (jump to last line) forces a NONZERO topline.
const LINE_COUNT: usize = 200;

/// Writes a temp buffer file of [`LINE_COUNT`] numbered lines under `dir`, named
/// `name`, and returns its absolute path as a string.
fn write_long_file(dir: &std::path::Path, name: &str) -> String {
    let mut body = String::new();
    for i in 1..=LINE_COUNT {
        body.push_str(&format!("line {i}\n"));
    }
    let path = dir.join(name);
    std::fs::write(&path, body).expect("failed to write temp buffer file");
    path.to_string_lossy().into_owned()
}

/// True if any ranked row's `display()` ends with `suffix` (robust to
/// cwd-relative vs. absolute display and to `/var`↔`/private/var` symlinking).
fn any_display_ends_with(rows: &[FfiBufferRow], suffix: &str) -> bool {
    rows.iter().any(|r| r.display().ends_with(suffix))
}

/// The topline reported by the ACTIVE pane's grid (0-based, per `win_viewport`).
fn active_topline(handle: &wolf_ffi::WolfCoreHandle) -> u64 {
    let grid = handle.grid_for_win(handle.active_win());
    handle.read_frame_for_grid(grid).topline()
}

/// The base filename shown by the ACTIVE pane's statusbar.
fn active_filename(handle: &wolf_ffi::WolfCoreHandle) -> String {
    let grid = handle.grid_for_win(handle.active_win());
    handle.pane_status_for_grid(grid).filename()
}

/// Blocks until the active pane's filename equals `target`.
fn wait_for_active_filename(handle: &wolf_ffi::WolfCoreHandle, target: &str) {
    poll_until(
        &format!("the active pane to show {target}"),
        || active_filename(handle),
        |name| name == target,
    );
}

/// Blocks until the active pane's topline equals `target`.
fn wait_for_active_topline(handle: &wolf_ffi::WolfCoreHandle, target: u64, desc: &str) {
    poll_until(
        &format!("the active topline to be {target} ({desc})"),
        || active_topline(handle),
        |&topline| topline == target,
    );
}

#[test]
fn buffer_picker_lists_switches_and_restores_view() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // A fresh temp cwd (also the directory holding the buffer files), kept alive
    // until after `shutdown()`.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");

    // Distinctive suffixes so end-of-display matching is unambiguous.
    let path_a = write_long_file(tmp.path(), "buffer_a.md");
    let path_b = write_long_file(tmp.path(), "buffer_b.md");
    let path_c = write_long_file(tmp.path(), "buffer_c.md");
    let path_z = write_long_file(tmp.path(), "unlisted_z.md");

    // --- 1. Start and attach -----------------------------------------------
    let handle = start_attached(tmp.path());

    // --- 2. Visit A then B, `:badd` C unshown, show Z then unlist it. `lastused` has one-second
    // resolution, so A and B must become current in different seconds or they tie.
    send_ex_command(&handle, &format!(":e {path_a}"));
    wait_for_active_filename(&handle, "buffer_a.md"); // A is current at t0, BEFORE the gap
    sleep(Duration::from_millis(1100));
    send_ex_command(&handle, &format!(":e {path_b}"));
    wait_for_active_filename(&handle, "buffer_b.md"); // B enters in the later second
    send_ex_command(&handle, &format!(":badd {path_c}"));
    send_ex_command(&handle, &format!(":e {path_z}"));
    send_ex_command(&handle, ":setlocal nobuflisted");

    // --- 3. buflisted-only filtering: A, B and C are listed; the unlisted current Z is not.
    let rows = wait_for_ranked(&handle, "A, B, C all listed", |rows| {
        any_display_ends_with(rows, "buffer_a.md")
            && any_display_ends_with(rows, "buffer_b.md")
            && any_display_ends_with(rows, "buffer_c.md")
    });
    assert!(
        !any_display_ends_with(&rows, "unlisted_z.md"),
        "the UNLISTED buffer (unlisted_z.md) must be excluded from ranked(\"\"): {:?}",
        rows.iter().map(FfiBufferRow::display).collect::<Vec<_>>()
    );

    let bufnr_a = bufnr_for_suffix(&rows, "buffer_a.md").expect("buffer_a.md must have a bufnr");
    let bufnr_b = bufnr_for_suffix(&rows, "buffer_b.md").expect("buffer_b.md must have a bufnr");
    let bufnr_c = bufnr_for_suffix(&rows, "buffer_c.md").expect("buffer_c.md must have a bufnr");

    // --- 4. lastused MRU ordering: B (visited last) first, then A ahead of never-visited C.
    assert!(
        rows.first()
            .is_some_and(|r| r.display().ends_with("buffer_b.md")),
        "the most-recently-used listed buffer (buffer_b.md) must sort to index 0: {:?}",
        rows.iter().map(FfiBufferRow::display).collect::<Vec<_>>()
    );
    let pos = |bufnr: i64| {
        rows.iter()
            .position(|r| r.bufnr() == bufnr)
            .expect("bufnr must be present in the ranked snapshot")
    };
    assert!(
        pos(bufnr_a) < pos(bufnr_c),
        "the visited buffer A must sort ahead of the never-visited buffer C"
    );

    // --- 5. switch_buffer switches the active pane (window-scoped); its statusbar follows.
    handle.switch_buffer(bufnr_a);
    wait_for_active_filename(&handle, "buffer_a.md");

    // --- 6. (winid, bufnr) view round-trip: scroll A to a nonzero topline, visit B, return.
    // An RPC `switch_buffer` leaves the editor in normal mode, so `G` jumps to the last line.
    handle.send_key(char_key('G'));

    let t_scrolled = poll_until(
        "jumping to the last line of A to force a NONZERO topline",
        || active_topline(&handle),
        |&topline| topline > 0,
    );

    // Leave A (winsaveview captured for (win, A)) ...
    handle.switch_buffer(bufnr_b);
    wait_for_active_filename(&handle, "buffer_b.md");

    // ... then return to A: the saved view for THIS pane + A is restored.
    handle.switch_buffer(bufnr_a);
    wait_for_active_filename(&handle, "buffer_a.md");
    wait_for_active_topline(&handle, t_scrolled, "restored view for (win, A)");

    // --- 7. Top of buffer: this pane never showed C, so it has no saved view and lands on topline 0.
    handle.switch_buffer(bufnr_c);
    wait_for_active_filename(&handle, "buffer_c.md");
    wait_for_active_topline(&handle, 0, "top-of-buffer for a never-shown buffer");

    // --- 8. Shutdown: clean teardown ----------------------------------------
    handle.shutdown();
    drop(tmp);
}

/// The two-pane window count reached after a typed `:vsplit`.
const TWO_PANES: usize = 2;

#[test]
fn buffer_picker_lists_the_union_of_edited_and_previewed_files() {
    // One row per file, edited or previewed; the unlisted preview scratch adds no row.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // A fresh temp cwd holding two real markdown files, kept alive until after
    // `shutdown()`. beta.md is NEVER `:e`-ed — it enters only via `preview_file`.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(
        tmp.path().join("alpha.md"),
        "# Alpha Heading\n\nSome paragraph text.\n",
    )
    .expect("failed to write alpha.md");
    std::fs::write(
        tmp.path().join("beta.md"),
        "# Beta Heading\n\nAnother paragraph.\n",
    )
    .expect("failed to write beta.md");
    let beta_path = tmp.path().join("beta.md").to_string_lossy().into_owned();

    // --- 1. Attach; edit alpha.md; split into a second pane -------------------
    let handle = start_attached(tmp.path());
    send_ex_command(&handle, ":e alpha.md");
    wait_for_active_filename(&handle, "alpha.md");
    send_ex_command(&handle, ":vsplit");
    wait_for_window_count(&handle, TWO_PANES, "after the typed :vsplit");

    // --- 2. Preview alpha.md in place in the new split. Read the preview window from previews(),
    // not a pre-captured `active_win()`, which can lag the typed `:vsplit`.
    let scratch_bufnr = handle.open_preview();
    assert!(
        scratch_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {scratch_bufnr}"
    );
    let previews = wait_for_previews(&handle, "one alpha.md preview in the split pane", |p| {
        p.len() == 1
    });
    let preview_win = previews[0].win();
    assert!(
        preview_win > 0,
        "the preview row must carry a real window handle (> 0), got {preview_win}"
    );

    // --- 3. UNION: edited-in-A + previewed-in-B alpha.md is ONE picker row ----
    let rows = wait_for_ranked(&handle, "exactly one alpha.md row", |rows| {
        rows_ending_with(rows, "alpha.md") == 1
    });
    assert_eq!(
        rows_ending_with(&rows, "alpha.md"),
        1,
        "a file edited in one pane AND previewed in another must be ONE picker row: {:?}",
        rows.iter().map(FfiBufferRow::display).collect::<Vec<_>>()
    );
    assert!(
        !rows.iter().any(|r| r.display().starts_with("Preview: ")),
        "the preview scratch is unlisted, so no `Preview: ` row may appear: {:?}",
        rows.iter().map(FfiBufferRow::display).collect::<Vec<_>>()
    );

    // --- 4. A preview-only file gets its own row: the link-follow buflists never-edited beta.md.
    let beta_bufnr = handle.preview_file(preview_win, beta_path);
    assert!(
        beta_bufnr > 0,
        "preview_file(win, <abs beta.md>) must return beta.md's source bufnr (> 0), \
         got {beta_bufnr}"
    );
    wait_for_previews(&handle, "the preview pane now previews beta.md", |p| {
        p.iter()
            .any(|row| row.win() == preview_win && row.source_bufnr() == beta_bufnr)
    });

    let rows = wait_for_ranked(&handle, "a beta.md row after the link-follow", |rows| {
        rows_ending_with(rows, "beta.md") == 1
    });
    assert_eq!(
        rows_ending_with(&rows, "beta.md"),
        1,
        "a preview-only (never-edited) file must get exactly ONE picker row: {:?}",
        rows.iter().map(FfiBufferRow::display).collect::<Vec<_>>()
    );
    assert_eq!(
        rows_ending_with(&rows, "alpha.md"),
        1,
        "alpha.md keeps its single union row alongside the preview-only file: {:?}",
        rows.iter().map(FfiBufferRow::display).collect::<Vec<_>>()
    );
    assert!(
        !rows.iter().any(|r| r.display().starts_with("Preview: ")),
        "still no `Preview: ` scratch rows in the union listing: {:?}",
        rows.iter().map(FfiBufferRow::display).collect::<Vec<_>>()
    );

    handle.shutdown();
    drop(tmp);
}
