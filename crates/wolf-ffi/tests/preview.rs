//! Integration test for the `wolf-ffi` MARKDOWN-PREVIEW bridge surface: the "is the active buffer
//! markdown" gate, the IN-PLACE `open_preview()` mechanism (the pane-mode model: the active pane's
//! buffer is replaced by the preview scratch — no new pane, no pane-hunting heuristic), the
//! `previews()` snapshot of `FfiPreview` rows, the body core pushes for a previewed source
//! (announced by a row's `body_version()` and read whole, its HTML and its page, through
//! `pushed_body`), a row's `wolf-preview:` base URI, the image call, the link classification,
//! the marker stride and the patch rule that cross the bridge, the `preview_file(win, path)` /
//! `preview_buffer(win, bufnr)` binds, a preview window's pager presentation through
//! `preview_pager(win)`, and the buffer picker's per-file union listing (the preview scratch is
//! UNLISTED, so no `Preview: <rel>` rows appear; a previewed source is made buflisted, so every
//! source file gets exactly ONE picker row whether it is edited, previewed, or both).
//!
//! It ALSO covers the scroll-sync CURSOR join: `WolfCoreHandle::previews()` hands each
//! row the cursor `wolf_core::Snapshot::followed_cursor` answers for its `source_bufnr`,
//! as `FfiPreview::source_cursor_line()` / `source_cursor_col()`: the source's cursor
//! while an editor pane shows the source, and the `line == 0` "cursor unknown" sentinel
//! for a source that has never reported one or that no editor pane shows. That join is
//! otherwise covered only by compilation, so `preview_carries_the_source_buffers_cursor`,
//! `preview_cursor_defaults_to_zero_when_unreported` and
//! `a_preview_withholds_the_cursor_once_no_editor_shows_its_source` drive it end to end. A
//! row also carries the scroll its pane's history recorded for the preview, which
//! `a_preview_row_carries_the_scroll_its_history_recorded` drives.
//!
//! NOTE on ground truth: `WolfCoreHandle`'s inner `WolfCore` is private, so an FFI
//! test cannot read `Snapshot::markdown_cursors` directly to compare against. The
//! ground truth used here is therefore the KEYSTROKES — an absolute, normalized
//! cursor position driven into the source buffer — which is a strictly stronger,
//! end-to-end assertion: a broken join reports the `(0, 0)` default (or another
//! buffer's position) rather than the position we just navigated to.
//!
//! This drives the RUST half against a REAL, hermetic Neovim — NO mocks, per the
//! project testing policy. It is modeled on `tests/buffer_picker.rs` and
//! `tests/pane_status.rs`, reusing `tests/common/mod.rs`.
//!
//! ## The surface under test
//!
//! On `WolfCoreHandle`:
//!   * `open_preview(&self) -> i64` — takes no `mode`; always acts in place
//!   * `edit_source(&self) -> i64` — takes no `mode`; always acts in place
//!   * `preview_buffer(&self, win: i64, bufnr: i64) -> i64` — binds an already-open
//!     markdown BUFFER's preview into `win` (0 → current), returning the source
//!     bufnr or the neutral 0 (non-markdown / invalid bufnr / shut down)
//!
//! The picker union it asserts — an unlisted scratch plus a buflisted source — is
//! built in `runtime/nvim/init.lua`.

mod common;

use std::thread::sleep;
use std::time::{Duration, Instant};

use common::{
    bufnr_for_suffix, char_key, esc_key, focus_markdown_source, live_window_count, poll_last,
    ranked_snapshot, rows_ending_with, send_ex_command, start_attached, type_str,
    wait_for_current_file, wait_for_frame_text, wait_for_markdown_active, wait_for_preview_active,
    wait_for_previews, wait_for_pushed_body, wait_for_ranked, wait_for_window_count, POLL_INTERVAL,
};
use wolf_ffi::{
    wolf_ffi_classify_preview_link, wolf_ffi_marker_column_stride, wolf_ffi_preview_patch_js,
    FfiBufferRow, FfiPreview, WolfCoreHandle,
};

/// `preview_link_kind::OPEN_EXTERNALLY`, kept in sync by hand.
const OPEN_EXTERNALLY: u8 = 0;

/// `preview_link_kind::SCROLL_TO_FRAGMENT`, kept in sync by hand.
const SCROLL_TO_FRAGMENT: u8 = 1;

/// `preview_link_kind::REFUSE`, kept in sync by hand.
const REFUSE: u8 = 3;

/// How long to keep re-reading `previews()` while asserting that a cursor did NOT
/// appear for a source buffer that has never reported one. Generous, so a late
/// out-of-band `wolf_markdown_cursor` cannot sneak past the NEGATIVE assertion.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The `(line, col)` an `FfiPreview` reports while no editor pane shows its source, or
/// until the first `wolf_markdown_cursor` lands for it: the "cursor unknown" sentinel
/// `Snapshot::followed_cursor` answers. The front-end reads it as "do not scroll".
const CURSOR_UNKNOWN: (u32, u32) = (0, 0);

/// A Markdown fixture whose SECOND line is a plain, non-empty paragraph, so `gg0`,
/// `j` and `l` land on predictable ABSOLUTE (line, column) pairs rather than on
/// wherever nvim happened to leave the cursor.
const CURSOR_DOC: &str = "# Alpha Heading\nalpha bravo\ncharlie\n";

/// The `(line, col)` [`CURSOR_DOC`] reports after `gg0`: the 1-based FIRST line and
/// the 0-based FIRST column.
const CURSOR_AT_START: (u32, u32) = (1, 0);

/// The `(line, col)` after one `j` from [`CURSOR_AT_START`] — down one hard line,
/// column retained.
const CURSOR_AFTER_J: (u32, u32) = (2, 0);

/// The `(line, col)` after one further `l` — right one CHARACTER, so the 0-BASED
/// column is 1 (a byte/1-based regression would report 2).
const CURSOR_AFTER_L: (u32, u32) = (2, 1);

/// The single-pane window count: the in-place preview NEVER creates a pane, so a
/// lone editor pane previewing stays a lone pane.
const ONE_PANE: usize = 1;

/// The two-pane window count reached after a typed `:vsplit`.
const TWO_PANES: usize = 2;

/// Types `text` into the active buffer via the insert-mode path: an `i` to enter
/// insert, then each printable character, then Escape back to normal mode so the
/// buffer change is committed and observable.
fn type_in_insert(handle: &wolf_ffi::WolfCoreHandle, text: &str) {
    handle.send_key(char_key('i'));
    type_str(handle, text);
    handle.send_key(esc_key());
}

/// The `source_tick()` of the preview row whose `source_bufnr()` is `bufnr`, or
/// `None` if no such row is present in this snapshot.
fn tick_for_source(previews: &[FfiPreview], bufnr: i64) -> Option<u64> {
    previews
        .iter()
        .find(|p| p.source_bufnr() == bufnr)
        .map(FfiPreview::source_tick)
}

/// The `(source_cursor_line(), source_cursor_col())` pair of the preview row whose
/// `source_bufnr()` is `bufnr`, or `None` when no such row is present.
///
/// Looking the pair up through the SAME `source_bufnr` key that
/// `WolfCoreHandle::previews()` hands `Snapshot::followed_cursor` is what makes the
/// cursor assertions a test OF that join: a join keyed on anything else (the preview
/// scratch bufnr, the window handle) yields [`CURSOR_UNKNOWN`] instead of the position
/// the test navigated to.
fn cursor_for_source(previews: &[FfiPreview], bufnr: i64) -> Option<(u32, u32)> {
    previews
        .iter()
        .find(|p| p.source_bufnr() == bufnr)
        .map(|p| (p.source_cursor_line(), p.source_cursor_col()))
}

/// The `display()` strings of a ranked snapshot, for assertion messages.
fn displays(rows: &[FfiBufferRow]) -> Vec<String> {
    rows.iter().map(FfiBufferRow::display).collect()
}

/// Asserts the pane-mode picker-union invariant on a ranked snapshot: the preview
/// scratch is UNLISTED, so no `Preview: ` row may ever appear.
fn assert_no_preview_rows(rows: &[FfiBufferRow], desc: &str) {
    assert!(
        !rows.iter().any(|r| r.display().starts_with("Preview: ")),
        "the buffer picker must list the per-file UNION with no `Preview: ` rows \
         ({desc}): {:?}",
        displays(rows)
    );
}

#[test]
fn preview_opens_in_place_and_round_trips_with_edit() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // A fresh temp cwd holding a markdown file (heading + paragraph) and a plain
    // text file (the non-markdown gate case), kept alive until after `shutdown()`.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(
        tmp.path().join("alpha.md"),
        "# Alpha Heading\n\nSome paragraph text.\n",
    )
    .expect("failed to write alpha.md");
    std::fs::write(tmp.path().join("notes.txt"), "plain text notes\n")
        .expect("failed to write notes.txt");

    // --- 1. Attach -----------------------------------------------------------
    let handle = start_attached(tmp.path());

    // --- 2. The "is markdown" gate follows the active buffer's filetype -------
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "after :e alpha.md");

    send_ex_command(&handle, ":e notes.txt");
    wait_for_markdown_active(&handle, false, "after :e notes.txt");

    // Back on the markdown buffer for the preview.
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "back on alpha.md");
    // Barrier on alpha.md being current: the markdown gate cannot witness a markdown-to-markdown
    // switch, and the sync `open_preview` would race the buffered `:e`.
    wait_for_current_file(&handle, "alpha.md");

    // --- 3. In-place open_preview(): the single pane becomes the preview in the same window, and
    // the call returns the scratch bufnr.
    let active_win = handle.active_win();
    assert!(
        active_win > 0,
        "the editing pane must carry a real window handle (> 0), got {active_win}"
    );
    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {preview_bufnr}"
    );
    wait_for_window_count(&handle, ONE_PANE, "in-place preview creates no pane");
    wait_for_preview_active(
        &handle,
        true,
        "the in-place preview leaves the SAME (now preview) pane current",
    );

    // --- 4. previews() surfaces one row for alpha.md, in the SAME window ------
    let previews = wait_for_previews(&handle, "one alpha.md preview", |p| {
        p.iter().any(|row| row.source_name() == "alpha.md")
    });
    assert_eq!(
        previews.len(),
        1,
        "exactly one preview row after the in-place open: {previews:?}"
    );
    let alpha_row = previews
        .iter()
        .find(|row| row.source_name() == "alpha.md")
        .expect("a preview row for alpha.md must exist");
    assert_eq!(
        alpha_row.win(),
        active_win,
        "the in-place preview must be bound into the previously-active window"
    );
    let alpha_bufnr = alpha_row.source_bufnr();
    assert!(
        alpha_bufnr > 0,
        "the preview row must carry alpha.md's real source bufnr (> 0), got {alpha_bufnr}"
    );

    // --- 5. The pushed body carries the heading and markers, and no head --------
    let html = wait_for_pushed_body(&handle, alpha_bufnr, "Alpha Heading");
    assert!(
        html.contains(r#"id="wl-1-0""#),
        "the pushed body must carry the first hard line's `wl-1-0` anchor: {html}"
    );
    // The heading slug survives the nvim -> pushed-body round-trip, not just the `render_html`
    // unit tests: `# Alpha Heading` slugs to `alpha-heading`.
    assert!(
        html.contains(r#"id="alpha-heading""#),
        "the pushed body must carry the heading slug id from the nvim path: {html}"
    );
    assert!(
        !html.contains("<head"),
        "the pushed body must carry no head, which the page alone holds: {html}"
    );

    // --- 5b. The row's cwd-relative display path ends with the basename. `ends_with`, not equality:
    // an uncanonicalized source vs a canonical cwd can leave it absolute (`/var`).
    let alpha_display = alpha_row.source_display_path();
    assert!(
        !alpha_display.is_empty(),
        "the preview row must expose a non-empty source_display_path(), got {alpha_display:?}"
    );
    assert!(
        alpha_display.ends_with("alpha.md"),
        "source_display_path() must end with the source file path (alpha.md), got {alpha_display}"
    );

    // --- 6. Buffer picker: the unlisted scratch and buflisted source give exactly one alpha.md row.
    let rows = wait_for_ranked(&handle, "one alpha.md row while previewing", |rows| {
        rows_ending_with(rows, "alpha.md") == 1
    });
    assert_no_preview_rows(&rows, "while alpha.md is previewed in place");
    assert_eq!(
        rows_ending_with(&rows, "alpha.md"),
        1,
        "exactly ONE picker row for the previewed source file: {:?}",
        displays(&rows)
    );

    // --- 7. edit_source() flips the pane back to the source, in place ---------
    let returned = handle.edit_source();
    assert_eq!(
        returned, alpha_bufnr,
        "edit_source() on the active preview pane must return its SOURCE bufnr"
    );
    wait_for_preview_active(
        &handle,
        false,
        "replacing the preview with its source flips is_preview_active back off",
    );
    wait_for_markdown_active(
        &handle,
        true,
        "the pane shows the markdown source again after edit_source()",
    );
    wait_for_previews(&handle, "no preview rows after the in-place edit", |p| {
        p.is_empty()
    });
    assert_eq!(
        live_window_count(&handle),
        ONE_PANE,
        "the in-place edit must NOT create a pane either",
    );
    assert_eq!(
        handle.active_win(),
        active_win,
        "the preview/edit round trip stays in the SAME window",
    );

    // --- 8. Re-opening the preview REUSES the same scratch buffer -------------
    let reused = handle.open_preview();
    assert_eq!(
        reused, preview_bufnr,
        "open_preview() after an edit/preview cycle must REUSE the same scratch \
         buffer for this source"
    );
    wait_for_previews(&handle, "the reused preview row is back", |p| {
        p.len() == 1 && p.iter().any(|row| row.source_bufnr() == alpha_bufnr)
    });

    // --- 9. Shutdown: handle calls return neutral values ---------------------
    handle.shutdown();
    assert!(
        !handle.is_markdown_active(),
        "after shutdown is_markdown_active() must be the neutral false"
    );
    assert!(
        handle.previews().is_empty(),
        "after shutdown previews() must be the neutral empty vec"
    );
    assert_eq!(
        handle.open_preview(),
        0,
        "after shutdown open_preview() must be the neutral 0"
    );

    drop(tmp);
}

#[test]
fn preview_picker_shows_one_cwd_relative_row_for_subdir_source() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // Seed the source in a subdirectory: the picker names it `docs/alpha.md`, pinning the union
    // listing for a relative-path source (no basename duplicate, no `Preview: ` row).
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let docs_dir = tmp.path().join("docs");
    std::fs::create_dir(&docs_dir).expect("failed to create docs subdir");
    std::fs::write(
        docs_dir.join("alpha.md"),
        "# Alpha Heading\n\nSome paragraph text.\n",
    )
    .expect("failed to write docs/alpha.md");

    // --- 1. Attach; open docs/alpha.md (in the subdir) as the source ---------
    let handle = start_attached(tmp.path());
    send_ex_command(&handle, ":e docs/alpha.md");
    wait_for_markdown_active(&handle, true, "after :e docs/alpha.md");
    // Barrier on alpha.md being current: the startup `Untitled.md` is already markdown, so the
    // markdown gate returns at once and the sync `open_preview` would race the buffered `:e`.
    wait_for_current_file(&handle, "alpha.md");

    // --- 2. In-place preview: previews() surfaces one row for alpha.md --------
    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {preview_bufnr}"
    );
    wait_for_window_count(&handle, ONE_PANE, "in-place preview creates no pane");
    // `source_name()` is the BASENAME, so the row is found by `alpha.md` regardless
    // of the subdirectory it lives in.
    let previews = wait_for_previews(&handle, "one docs/alpha.md preview", |p| {
        p.iter().any(|row| row.source_name() == "alpha.md")
    });
    let alpha_row = previews
        .iter()
        .find(|row| row.source_name() == "alpha.md")
        .expect("a preview row for docs/alpha.md must exist");

    // --- 3. The row's display path is the cwd-relative subdir path; `ends_with`, since an
    // uncanonicalized source vs a canonical cwd can leave it absolute.
    let display = alpha_row.source_display_path();
    assert!(
        display.ends_with("docs/alpha.md"),
        "source_display_path() must be the cwd-relative subdir path docs/alpha.md, got {display}"
    );

    // --- 4. One picker row for `docs/alpha.md`; the unlisted `Preview: docs/alpha.md` has none.
    let rows = wait_for_ranked(&handle, "one docs/alpha.md row while previewing", |rows| {
        rows_ending_with(rows, "docs/alpha.md") == 1
    });
    assert_no_preview_rows(&rows, "while docs/alpha.md is previewed in place");
    assert_eq!(
        rows_ending_with(&rows, "alpha.md"),
        1,
        "the subdir source must have exactly ONE picker row (its cwd-relative \
         `docs/alpha.md` entry, no bare-basename duplicate): {:?}",
        displays(&rows)
    );

    handle.shutdown();
    drop(tmp);
}

#[test]
fn two_panes_previewing_the_same_source_share_one_scratch_and_one_picker_row() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(
        tmp.path().join("alpha.md"),
        "# Alpha Heading\n\nSome paragraph text.\n\nAnd another.\n",
    )
    .expect("failed to write alpha.md");

    // --- 1. Attach; open alpha.md; split into TWO panes via typed :vsplit -----
    let handle = start_attached(tmp.path());
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "after :e alpha.md");
    wait_for_current_file(&handle, "alpha.md");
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
    let previews = wait_for_previews(&handle, "one alpha.md preview", |p| {
        p.len() == 1 && p.iter().any(|row| row.source_name() == "alpha.md")
    });
    let alpha_bufnr = previews[0].source_bufnr();
    let first_preview_win = previews[0].win();
    assert!(
        first_preview_win > 0,
        "the preview row must carry a real window handle (> 0), got {first_preview_win}"
    );

    // --- 3. Live update: `dd` in the source pane fires TextChanged, advancing the joined source_tick.
    wait_for_preview_active(
        &handle,
        true,
        "the in-place preview leaves the preview pane current before cycling",
    );
    focus_markdown_source(&handle);
    // `active_win()` rides the async notification path, so poll it off the
    // preview window rather than reading it once.
    let source_win = poll_last(
        || handle.active_win(),
        |&source_win| source_win > 0 && source_win != first_preview_win,
    );
    assert_ne!(
        source_win, first_preview_win,
        "the source pane must be the OTHER window"
    );
    let initial_tick = tick_for_source(&handle.previews(), alpha_bufnr).unwrap_or(0);

    handle.send_key(char_key('d'));
    handle.send_key(char_key('d'));

    wait_for_previews(&handle, "source_tick advances after an edit", |p| {
        tick_for_source(p, alpha_bufnr).is_some_and(|t| t > initial_tick)
    });

    // --- 4. Preview alpha.md in THIS pane too: same scratch, two windows ------
    let second_scratch = handle.open_preview();
    assert_eq!(
        second_scratch, scratch_bufnr,
        "a second pane previewing the SAME source must reuse the same scratch buffer"
    );
    let previews = wait_for_previews(&handle, "both panes preview alpha.md", |p| {
        p.len() == TWO_PANES && p.iter().all(|row| row.source_bufnr() == alpha_bufnr)
    });
    let wins: Vec<i64> = previews.iter().map(FfiPreview::win).collect();
    assert!(
        wins.contains(&first_preview_win) && wins.contains(&source_win),
        "previews() must list BOTH windows once each pane previews alpha.md: {wins:?}"
    );
    assert_eq!(
        live_window_count(&handle),
        TWO_PANES,
        "in-place previews never create panes (still two live windows)",
    );

    // --- 5. The picker still shows exactly ONE row for the shared source ------
    let rows = wait_for_ranked(&handle, "one alpha.md row with two previews", |rows| {
        rows_ending_with(rows, "alpha.md") == 1
    });
    assert_no_preview_rows(&rows, "while two panes preview the same source");
    assert_eq!(
        rows_ending_with(&rows, "alpha.md"),
        1,
        "two panes previewing one file must still yield ONE picker row: {:?}",
        displays(&rows)
    );

    handle.shutdown();
    drop(tmp);
}

#[test]
fn the_pushed_body_carries_math_and_the_page_the_fonts() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // A fresh temp cwd holding a markdown file with BOTH inline `$...$` and display
    // `$$...$$` LaTeX math. Kept alive until after `shutdown()`.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(
        tmp.path().join("math.md"),
        "# Math\n\n$e=mc^2$\n\n$$\\int_0^1 x\\,dx$$\n",
    )
    .expect("failed to write math.md");

    // --- 1. Attach; open math.md as the source and preview it in place --------
    let handle = start_attached(tmp.path());
    send_ex_command(&handle, ":e math.md");
    wait_for_markdown_active(&handle, true, "after :e math.md");
    // Barrier on math.md being current: the startup `Untitled.md` is already markdown, so the
    // markdown gate returns at once and the sync `open_preview` would race the buffered `:e`.
    wait_for_current_file(&handle, "math.md");

    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {preview_bufnr}"
    );
    wait_for_window_count(&handle, ONE_PANE, "in-place preview creates no pane");

    // --- 2. previews() surfaces one row for math.md --------------------------
    let previews = wait_for_previews(&handle, "one math.md preview", |p| {
        p.iter().any(|row| row.source_name() == "math.md")
    });
    let math_bufnr = previews
        .iter()
        .find(|row| row.source_name() == "math.md")
        .expect("a preview row for math.md must exist")
        .source_bufnr();
    assert!(
        math_bufnr > 0,
        "the preview row must carry math.md's real source bufnr (> 0), got {math_bufnr}"
    );

    // --- 3. The pushed body carries MathML and the page the inlined fonts, through real nvim.
    // Assertions key off stable contracts, not exact MathML bytes.
    let html = wait_for_pushed_body(&handle, math_bufnr, "<math");
    assert!(
        html.contains("display=\"block\""),
        "the pushed body must render the display `$$...$$` math as `display=\"block\"`: {html}"
    );
    let page = handle
        .pushed_body(math_bufnr)
        .page("traditional".to_owned(), String::new());
    assert!(
        page.contains(&html),
        "the pushed body's page must hold the pushed body verbatim; the page is {} bytes and the \
         body {}",
        page.len(),
        html.len()
    );
    assert!(
        page.contains("@font-face"),
        "the pushed body's page must inline an @font-face rule; the page is {} bytes, the empty \
         page meaning no body was composed",
        page.len()
    );
    // On the rule's quoted family: a quote never occurs in base64, so no payload can match it.
    for family in ["Source Serif 4", "Source Sans 3", "iA Writer Mono S"] {
        assert!(
            page.contains(&format!("font-family:'{family}'")),
            "the pushed body's page must inline an `@font-face` rule for the `{family}` text \
             face; the page is {} bytes and holds no `font-family:'{family}'`",
            page.len()
        );
    }
    assert!(
        page.contains("Latin Modern Math"),
        "the pushed body's page must bundle + pin the `Latin Modern Math` font"
    );

    handle.shutdown();
    drop(tmp);
}

/// `pushed_body(source_bufnr)` reads one pushed body whole: its HTML and its page.
#[test]
fn the_pushed_body_carries_its_page() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(
        tmp.path().join("units.md"),
        "# Alpha heading\n\nBravo one\nbravo two\n\n\nCharlie\n",
    )
    .expect("failed to write units.md");

    let handle = start_attached(tmp.path());
    send_ex_command(&handle, ":e units.md");
    wait_for_markdown_active(&handle, true, "after :e units.md");
    wait_for_current_file(&handle, "units.md");
    assert!(
        handle.open_preview() > 0,
        "premise: open_preview() on units.md must return a preview bufnr"
    );
    let previews = wait_for_previews(&handle, "one units.md preview", |p| {
        p.iter().any(|row| row.source_name() == "units.md")
    });
    let bufnr = previews
        .iter()
        .find(|row| row.source_name() == "units.md")
        .expect("a preview row for units.md must exist")
        .source_bufnr();
    wait_for_pushed_body(&handle, bufnr, "Charlie");

    let pushed = handle.pushed_body(bufnr);
    let html = pushed.html();
    assert!(
        html.contains("Charlie"),
        "pushed_body's html must be the pushed body, which holds `Charlie`; it reads {html:?}, \
         empty meaning no body was read"
    );
    let page = pushed.page("traditional".to_owned(), String::new());
    assert!(
        page.contains(&html),
        "the pushed body's page must hold its html verbatim; the page is {} bytes and the html {}, \
         an empty page meaning no page was composed",
        page.len(),
        html.len()
    );
    assert!(
        page.contains("@font-face"),
        "the pushed body's page must inline an @font-face rule; the page is {} bytes",
        page.len()
    );
    let none = handle.pushed_body(999_999).html();
    assert!(
        none.is_empty(),
        "a buffer core pushed no body for must read an empty html; it reads {none:?}"
    );
    handle.shutdown();
    let after = handle.pushed_body(bufnr).html();
    assert!(
        after.is_empty(),
        "after shutdown pushed_body must read an empty html; it reads {} bytes",
        after.len()
    );
    drop(tmp);
}

#[test]
fn preview_file_repoints_pane_and_keeps_the_source_buflisted() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // A temp cwd: alpha.md linking to beta.md at an anchor, beta.md, and a plain-text file for the
    // non-markdown gate. Kept alive until after `shutdown()`.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(
        tmp.path().join("alpha.md"),
        "# Alpha Heading\n\n[to beta](beta.md#beta-heading)\n",
    )
    .expect("failed to write alpha.md");
    std::fs::write(
        tmp.path().join("beta.md"),
        "# Beta Heading\n\nAnother paragraph.\n",
    )
    .expect("failed to write beta.md");
    std::fs::write(tmp.path().join("notes.txt"), "plain text notes\n")
        .expect("failed to write notes.txt");

    // Absolute paths (as WebKit would resolve a `file://` link; Lua does NO
    // relative resolution). `tmp.path()` is already absolute.
    let beta_path = tmp.path().join("beta.md").to_string_lossy().into_owned();
    let txt_path = tmp.path().join("notes.txt").to_string_lossy().into_owned();

    // --- 1. Attach; open alpha.md as the source and preview it in place -------
    let handle = start_attached(tmp.path());
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "after :e alpha.md");
    // Barrier on alpha.md being current: the startup `Untitled.md` is already markdown, so the
    // markdown gate returns at once and the sync `open_preview` would race the buffered `:e`.
    wait_for_current_file(&handle, "alpha.md");

    let alpha_preview_bufnr = handle.open_preview();
    assert!(
        alpha_preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {alpha_preview_bufnr}"
    );
    wait_for_window_count(&handle, ONE_PANE, "in-place preview creates no pane");
    let previews = wait_for_previews(&handle, "one alpha.md preview", |p| {
        p.iter().any(|row| row.source_name() == "alpha.md")
    });
    let preview_win = previews
        .iter()
        .find(|row| row.source_name() == "alpha.md")
        .expect("a preview row for alpha.md must exist")
        .win();
    assert!(
        preview_win > 0,
        "the alpha.md preview must carry a real preview WINDOW handle (> 0), got {preview_win}"
    );

    // --- 2. preview_file repoints that preview WINDOW at beta.md --------------
    // Returns beta.md's SOURCE bufnr (> 0); it must NOT open a new pane.
    let beta_bufnr = handle.preview_file(preview_win, beta_path.clone());
    assert!(
        beta_bufnr > 0,
        "preview_file(win, <abs beta.md>) must return beta.md's source bufnr (> 0), got {beta_bufnr}"
    );

    // The preview row for THIS window now reports beta.md (a re-emit replaces the
    // snapshot), and the live window count is unchanged (view-only repoint).
    wait_for_previews(&handle, "the preview window now previews beta.md", |p| {
        p.iter()
            .any(|row| row.win() == preview_win && row.source_name() == "beta.md")
    });
    assert_eq!(
        live_window_count(&handle),
        ONE_PANE,
        "preview_file must NOT create a new pane (still one live window)",
    );

    // --- 3. beta.md, background-loaded and never edited, is buflisted by `wolf_preview_file`, so
    // it gets exactly one picker row and still no `Preview: ` row.
    let rows = wait_for_ranked(&handle, "a beta.md row after the link-follow", |rows| {
        rows_ending_with(rows, "beta.md") == 1
    });
    assert_no_preview_rows(&rows, "after the preview_file link-follow");
    assert_eq!(
        rows_ending_with(&rows, "beta.md"),
        1,
        "the preview-only (never-edited) source must get exactly ONE picker row: {:?}",
        displays(&rows)
    );

    // --- 4. beta's pushed body carries its heading text + slug id ------------
    let html = wait_for_pushed_body(&handle, beta_bufnr, "Beta Heading");
    assert!(
        html.contains(r#"id="beta-heading""#),
        "beta's pushed body must carry its heading slug id: {html}"
    );

    // --- 5. Negative: a non-markdown link returns 0 and changes nothing -------
    let before = handle.previews();
    let non_md = handle.preview_file(preview_win, txt_path.clone());
    assert_eq!(
        non_md, 0,
        "preview_file(win, <abs .txt>) must return the neutral 0 (non-markdown gate)"
    );
    // The preview window still previews beta.md (the failed call left it alone).
    let after = handle.previews();
    assert!(
        after
            .iter()
            .any(|row| row.win() == preview_win && row.source_name() == "beta.md"),
        "a rejected non-markdown preview_file must leave the previews() snapshot unchanged: \
         before {:?} after {:?}",
        before
            .iter()
            .map(|r| (r.win(), r.source_name()))
            .collect::<Vec<_>>(),
        after
            .iter()
            .map(|r| (r.win(), r.source_name()))
            .collect::<Vec<_>>(),
    );

    // --- 5b. The rejected file gains no row: buflisting follows the markdown gate, and the sync
    // `preview_file` makes a snapshot after its 0 return a valid negative read.
    let rows = ranked_snapshot(&handle);
    assert_eq!(
        rows_ending_with(&rows, "notes.txt"),
        0,
        "a preview_file call rejected by the markdown gate must NOT buflist the \
         file (no picker row for notes.txt): {:?}",
        displays(&rows)
    );

    // --- 6. Shutdown: preview_file returns the neutral 0 ---------------------
    handle.shutdown();
    assert_eq!(
        handle.preview_file(preview_win, beta_path.clone()),
        0,
        "after shutdown preview_file() must be the neutral 0"
    );

    drop(tmp);
}

#[test]
fn preview_buffer_binds_markdown_and_gates_non_markdown() {
    // `preview_buffer(win, bufnr)` previews an open buffer and returns its bufnr, or 0 for a
    // non-markdown one, the front-end's cue to fall back to `switch_buffer`.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    /// The heading typed into the startup `Untitled.md` buffer (the unsaved case).
    const HEADING: &str = "# Untitled Heading";
    const HEADING_TEXT: &str = "Untitled Heading";

    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(
        tmp.path().join("alpha.md"),
        "# Alpha Heading\n\nSome paragraph text.\n",
    )
    .expect("failed to write alpha.md");
    std::fs::write(tmp.path().join("notes.txt"), "plain text notes\n")
        .expect("failed to write notes.txt");
    // gamma.md is only ever `:badd`-ed (buflisted but UNLOADED), never displayed
    // or `:e`-ed — the bufload-inside-preview_buffer case.
    std::fs::write(
        tmp.path().join("gamma.md"),
        "# Gamma Heading\n\nGamma paragraph text.\n",
    )
    .expect("failed to write gamma.md");

    // --- 1. Type a heading into the unsaved markdown `Untitled.md` and wait for it to render (a
    // pure frame read), so the later render assertion has deterministic content.
    let handle = start_attached(tmp.path());
    wait_for_current_file(&handle, "Untitled.md");
    type_in_insert(&handle, HEADING);
    wait_for_frame_text(&handle, HEADING_TEXT);

    let rows = wait_for_ranked(&handle, "an Untitled.md picker row", |rows| {
        bufnr_for_suffix(rows, "Untitled.md").is_some()
    });
    let untitled_bufnr =
        bufnr_for_suffix(&rows, "Untitled.md").expect("Untitled.md must have a bufnr");

    // --- 2. Open alpha.md and badd notes.txt, snapshotting their bufnrs -------
    send_ex_command(&handle, ":e alpha.md");
    wait_for_current_file(&handle, "alpha.md");
    send_ex_command(&handle, ":badd notes.txt");
    let rows = wait_for_ranked(&handle, "alpha.md and notes.txt picker rows", |rows| {
        bufnr_for_suffix(rows, "alpha.md").is_some()
            && bufnr_for_suffix(rows, "notes.txt").is_some()
    });
    let alpha_bufnr = bufnr_for_suffix(&rows, "alpha.md").expect("alpha.md must have a bufnr");
    let notes_bufnr = bufnr_for_suffix(&rows, "notes.txt").expect("notes.txt must have a bufnr");

    // --- 3. preview_buffer binds a markdown BUFFER into the given window ------
    let active_win = handle.active_win();
    assert!(
        active_win > 0,
        "the editing pane must carry a real window handle (> 0), got {active_win}"
    );
    let returned = handle.preview_buffer(active_win, alpha_bufnr);
    assert_eq!(
        returned, alpha_bufnr,
        "preview_buffer(win, <markdown bufnr>) must bind and return the SOURCE bufnr"
    );
    wait_for_previews(&handle, "the window previews alpha.md", |p| {
        p.iter()
            .any(|row| row.win() == active_win && row.source_bufnr() == alpha_bufnr)
    });
    assert_eq!(
        live_window_count(&handle),
        ONE_PANE,
        "preview_buffer must NOT create a new pane (still one live window)",
    );

    // --- 4. Negative: a non-markdown bufnr returns 0 and changes nothing ------
    let non_md = handle.preview_buffer(active_win, notes_bufnr);
    assert_eq!(
        non_md, 0,
        "preview_buffer(win, <non-markdown bufnr>) must return the neutral 0 — the \
         front-end's cue to fall back to switch_buffer (edit mode)"
    );
    let after = handle.previews();
    assert!(
        after
            .iter()
            .any(|row| row.win() == active_win && row.source_bufnr() == alpha_bufnr),
        "a rejected non-markdown preview_buffer must leave the window previewing \
         alpha.md: {:?}",
        after
            .iter()
            .map(|r| (r.win(), r.source_bufnr()))
            .collect::<Vec<_>>(),
    );

    // --- 5. `:badd gamma.md` makes an unloaded buffer with no filetype: the gate must match on the
    // name, and `bufload` must pull the on-disk contents before binding.
    send_ex_command(&handle, ":badd gamma.md");
    let rows = wait_for_ranked(&handle, "a gamma.md picker row after :badd", |rows| {
        bufnr_for_suffix(rows, "gamma.md").is_some()
    });
    let gamma_bufnr = bufnr_for_suffix(&rows, "gamma.md").expect("gamma.md must have a bufnr");
    let returned = handle.preview_buffer(active_win, gamma_bufnr);
    assert_eq!(
        returned, gamma_bufnr,
        "preview_buffer(win, <unloaded markdown bufnr>) must load, bind and return \
         the SOURCE bufnr — the gate matches the NAME when no filetype is detected yet"
    );
    wait_for_previews(&handle, "the window previews gamma.md", |p| {
        p.iter()
            .any(|row| row.win() == active_win && row.source_bufnr() == gamma_bufnr)
    });
    // The pushed body carries gamma.md's on-disk contents; an un-bufload-ed buffer renders empty.
    wait_for_pushed_body(&handle, gamma_bufnr, "Gamma Heading");

    // --- 6. The unsaved Untitled.md previews too (`win == 0` is the current window), pinning the
    // gate on filetype rather than file existence.
    let returned = handle.preview_buffer(0, untitled_bufnr);
    assert_eq!(
        returned, untitled_bufnr,
        "preview_buffer(0, <unsaved Untitled.md bufnr>) must bind the CURRENT window \
         and return the source bufnr — the markdown gate is the filetype, not a file \
         on disk"
    );
    wait_for_previews(&handle, "the window previews Untitled.md", |p| {
        p.iter()
            .any(|row| row.win() == active_win && row.source_bufnr() == untitled_bufnr)
    });
    // The pushed body reflects the source buffer's current lines, the typed heading included.
    wait_for_pushed_body(&handle, untitled_bufnr, HEADING_TEXT);

    // --- 7. Shutdown: preview_buffer returns the neutral 0 --------------------
    handle.shutdown();
    assert_eq!(
        handle.preview_buffer(0, alpha_bufnr),
        0,
        "after shutdown preview_buffer() must be the neutral 0"
    );

    drop(tmp);
}

#[test]
fn preview_renders_untitled_buffer() {
    // A fresh session with no markdown on disk lands on a markdown `Untitled.md`, so the preview
    // gate passes.
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    // The un-numbered first name and the heading text we type into the buffer.
    const UNTITLED: &str = "Untitled.md";
    const HEADING: &str = "# Untitled Heading";
    const HEADING_TEXT: &str = "Untitled Heading";

    // A fresh, empty temp cwd with no markdown file to open. Kept alive until after `shutdown()`.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");

    // --- 1. Attach: the startup buffer is a markdown-named Untitled.md --------
    let handle = start_attached(tmp.path());
    // `filetype=markdown` is set at naming time, so the "is markdown" gate is true
    // even though nothing was `:e`-opened.
    wait_for_markdown_active(&handle, true, "startup anonymous Untitled.md buffer");
    // And `current_file()` names it `Untitled.md` (basename `ends_with`, robust to
    // `/var` <-> `/private/var` symlinking).
    wait_for_current_file(&handle, UNTITLED);

    // --- 2. Type a heading into the (empty) Untitled.md buffer ----------------
    type_in_insert(&handle, HEADING);

    // Barrier: keys are async but `open_preview()` is sync and binds the nomodifiable scratch, so a
    // late `i` would fail with E21. Wait, by frame read with no RPC, until the heading renders.
    wait_for_frame_text(&handle, HEADING_TEXT);

    // --- 3. open_preview() returns a real preview bufnr, in place -------------
    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on the Untitled.md buffer must return a valid preview bufnr \
         (> 0, the anonymous buffer's markdown filetype passes the gate), got {preview_bufnr}"
    );
    wait_for_window_count(
        &handle,
        ONE_PANE,
        "the in-place preview of Untitled.md creates no pane",
    );

    // --- 4. previews() surfaces the Untitled.md source row --------------------
    let previews = wait_for_previews(&handle, "one Untitled.md preview", |p| {
        p.iter().any(|row| row.source_name() == UNTITLED)
    });
    let source_bufnr = previews
        .iter()
        .find(|row| row.source_name() == UNTITLED)
        .expect("a preview row for Untitled.md must exist")
        .source_bufnr();
    assert!(
        source_bufnr > 0,
        "the preview row must carry Untitled.md's real source bufnr (> 0), got {source_bufnr}"
    );

    // --- 5. The pushed body carries the heading typed into the Untitled.md buffer -
    wait_for_pushed_body(&handle, source_bufnr, HEADING_TEXT);

    handle.shutdown();
    drop(tmp);
}

#[test]
fn preview_carries_the_source_buffers_cursor() {
    // Scroll-sync join: `previews()` exposes each row's cursor from `Snapshot::followed_cursor`.
    // See notes/crates/wolf-ffi/tests/preview.rs.md#scroll-sync-join
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(tmp.path().join("alpha.md"), CURSOR_DOC).expect("failed to write alpha.md");

    // --- 1. Attach; open alpha.md as the source ------------------------------
    let handle = start_attached(tmp.path());
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "after :e alpha.md");
    // Barrier on alpha.md being current: the startup `Untitled.md` is already markdown, so the
    // markdown gate returns at once and the sync `open_preview` would race the buffered `:e`.
    wait_for_current_file(&handle, "alpha.md");

    // --- 2. Split (typed :vsplit), then preview IN PLACE in the new pane ------
    // A second pane is needed so the SOURCE keeps a window for the motions below.
    send_ex_command(&handle, ":vsplit");
    wait_for_window_count(&handle, TWO_PANES, "after the typed :vsplit");
    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {preview_bufnr}"
    );
    // Barrier before cycling back: the in-place bind leaves the preview current, and
    // `focus_markdown_source` could otherwise read a stale true and skip the cycle.
    wait_for_preview_active(
        &handle,
        true,
        "the in-place bind leaves the preview pane current",
    );

    let previews = wait_for_previews(&handle, "one alpha.md preview", |p| {
        p.iter().any(|row| row.source_name() == "alpha.md")
    });
    let alpha_bufnr = previews
        .iter()
        .find(|row| row.source_name() == "alpha.md")
        .expect("a preview row for alpha.md must exist")
        .source_bufnr();
    assert!(
        alpha_bufnr > 0,
        "the preview row must carry alpha.md's real source bufnr (> 0), got {alpha_bufnr}"
    );

    // --- 3. Drive the source cursor to an absolute position, from the source pane so the motions
    // move it rather than the guarded preview scratch's.
    focus_markdown_source(&handle);
    handle.send_key(char_key('g'));
    handle.send_key(char_key('g'));
    handle.send_key(char_key('0'));

    let previews = wait_for_previews(
        &handle,
        "the joined preview cursor to settle at line 1, column 0 after `gg0`",
        |p| cursor_for_source(p, alpha_bufnr) == Some(CURSOR_AT_START),
    );
    assert_eq!(
        cursor_for_source(&previews, alpha_bufnr),
        Some(CURSOR_AT_START),
        "the preview row must report its SOURCE buffer's cursor as a 1-based line and \
         a 0-based column — a broken followed_cursor join would report \
         {CURSOR_UNKNOWN:?}"
    );

    // --- 4. A pure motion moves the JOINED cursor with it --------------------
    handle.send_key(char_key('j'));
    let previews = wait_for_previews(
        &handle,
        "the joined preview cursor line to advance to 2 after `j`",
        |p| cursor_for_source(p, alpha_bufnr).is_some_and(|(line, _)| line == CURSOR_AFTER_J.0),
    );
    assert_eq!(
        cursor_for_source(&previews, alpha_bufnr),
        Some(CURSOR_AFTER_J),
        "a single `j` must advance the joined LINE by one hard line and retain the \
         column — this is the signal that makes the preview follow the cursor at all"
    );

    handle.send_key(char_key('l'));
    let previews = wait_for_previews(
        &handle,
        "the joined preview cursor column to advance to 1 after `l`",
        |p| cursor_for_source(p, alpha_bufnr) == Some(CURSOR_AFTER_L),
    );
    assert_eq!(
        cursor_for_source(&previews, alpha_bufnr),
        Some(CURSOR_AFTER_L),
        "one `l` from column 0 must report the 0-BASED column 1 (not the 1-based 2) — \
         the front-end rounds this DOWN to a marker stride to build the `wl-{{L}}-{{C}}` \
         anchor id, so an off-by-one here silently mis-anchors every scroll"
    );

    // --- 5. The join keys on the source bufnr: no row's `source_bufnr()` is the scratch, so steps
    // 3 and 4 provably read the source cursor.
    assert!(
        cursor_for_source(&previews, preview_bufnr).is_none(),
        "the preview SCRATCH bufnr {preview_bufnr} must never appear as a row's \
         source_bufnr(); previews were {previews:?}"
    );

    handle.shutdown();
    drop(tmp);
}

#[test]
fn preview_cursor_defaults_to_zero_when_unreported() {
    // Cursor-unknown sentinel: a source that never reported a cursor reads `(0, 0)`.
    // See notes/crates/wolf-ffi/tests/preview.rs.md#cursor-unknown-sentinel
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(tmp.path().join("alpha.md"), CURSOR_DOC).expect("failed to write alpha.md");
    std::fs::write(
        tmp.path().join("beta.md"),
        "# Beta Heading\n\nAnother paragraph.\n",
    )
    .expect("failed to write beta.md");
    // Absolute, as WebKit would resolve a `file://` link; Lua does NO relative
    // resolution. `tmp.path()` is already absolute.
    let beta_path = tmp.path().join("beta.md").to_string_lossy().into_owned();

    // --- 1. Attach; open alpha.md, split it and preview it in place in one half ---
    // The other half keeps alpha.md in an editor, without which no cursor is followed at all.
    let handle = start_attached(tmp.path());
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "after :e alpha.md");
    wait_for_current_file(&handle, "alpha.md");
    send_ex_command(&handle, ":vsplit");
    wait_for_window_count(&handle, TWO_PANES, "after the typed :vsplit");

    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {preview_bufnr}"
    );
    wait_for_window_count(&handle, TWO_PANES, "in-place preview creates no pane");

    // --- 2. Positive control: alpha.md's preview carries a known cursor, since an editor shows
    // alpha.md, so the negative assertion below is not vacuous.
    let previews = wait_for_previews(
        &handle,
        "alpha.md's preview row to carry a KNOWN cursor (line >= 1)",
        |p| {
            p.iter()
                .any(|row| row.source_name() == "alpha.md" && row.source_cursor_line() >= 1)
        },
    );
    let preview_win = previews
        .iter()
        .find(|row| row.source_name() == "alpha.md")
        .expect("a preview row for alpha.md must exist")
        .win();
    assert!(
        preview_win > 0,
        "the alpha.md preview must carry a real preview WINDOW handle (> 0), got {preview_win}"
    );

    // --- 3. Repoint that window at beta.md, which has NO reported cursor -----
    let beta_bufnr = handle.preview_file(preview_win, beta_path);
    assert!(
        beta_bufnr > 0,
        "preview_file(win, <abs beta.md>) must return beta.md's source bufnr (> 0), got {beta_bufnr}"
    );
    let previews = wait_for_previews(&handle, "the preview window now previews beta.md", |p| {
        p.iter()
            .any(|row| row.win() == preview_win && row.source_name() == "beta.md")
    });
    assert_eq!(
        cursor_for_source(&previews, beta_bufnr),
        Some(CURSOR_UNKNOWN),
        "a preview whose SOURCE buffer has never reported a cursor, and that no editor \
         shows, must expose the `line == 0` unknown sentinel, which is what makes the \
         front-end leave the freshly bound preview's scroll position alone; previews were \
         {previews:?}"
    );

    // --- 4. And it STAYS the sentinel (no late emit sneaks in) ---------------
    let deadline = Instant::now() + NEGATIVE_SETTLE;
    while Instant::now() < deadline {
        let now = handle.previews();
        assert_eq!(
            cursor_for_source(&now, beta_bufnr),
            Some(CURSOR_UNKNOWN),
            "a background `bufadd`/`bufload` source is never CURRENT, so no \
             wolf_markdown_cursor may ever land for it; previews were {now:?}"
        );
        sleep(POLL_INTERVAL);
    }

    handle.shutdown();
    drop(tmp);
}

/// T13: once no editor pane shows a previewed source, its row stops carrying the source's cursor
/// and reads the cursor-unknown sentinel, so the front-end keeps the page's own scroll.
#[test]
fn a_preview_withholds_the_cursor_once_no_editor_shows_its_source() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(tmp.path().join("alpha.md"), CURSOR_DOC).expect("failed to write alpha.md");
    std::fs::write(
        tmp.path().join("beta.md"),
        "# Beta Heading\n\nAnother paragraph.\n",
    )
    .expect("failed to write beta.md");

    // --- 1. alpha.md split in two, one half previewing it in place ------------
    let handle = start_attached(tmp.path());
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "after :e alpha.md");
    wait_for_current_file(&handle, "alpha.md");
    send_ex_command(&handle, ":vsplit");
    wait_for_window_count(&handle, TWO_PANES, "after the typed :vsplit");
    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {preview_bufnr}"
    );
    wait_for_preview_active(
        &handle,
        true,
        "the in-place bind leaves the preview pane current",
    );
    let previews = wait_for_previews(&handle, "one alpha.md preview", |p| {
        p.iter().any(|row| row.source_name() == "alpha.md")
    });
    let alpha_bufnr = previews
        .iter()
        .find(|row| row.source_name() == "alpha.md")
        .expect("a preview row for alpha.md must exist")
        .source_bufnr();

    // --- 2. Positive control: the editor half reports a cursor the row carries -
    focus_markdown_source(&handle);
    handle.send_key(char_key('g'));
    handle.send_key(char_key('g'));
    handle.send_key(char_key('0'));
    let previews = poll_last(
        || handle.previews(),
        |p| cursor_for_source(p, alpha_bufnr) == Some(CURSOR_AT_START),
    );
    assert_eq!(
        cursor_for_source(&previews, alpha_bufnr),
        Some(CURSOR_AT_START),
        "precondition: while an editor shows alpha.md, its row must carry the cursor `gg0` \
         put at {CURSOR_AT_START:?}; without it, the sentinel below says nothing. Previews \
         were {previews:?}"
    );

    // --- 3. The editor half leaves alpha.md: the row reads the sentinel, and stays there
    send_ex_command(&handle, ":e beta.md");
    wait_for_current_file(&handle, "beta.md");
    let previews = poll_last(
        || handle.previews(),
        |p| cursor_for_source(p, alpha_bufnr) == Some(CURSOR_UNKNOWN),
    );
    assert_eq!(
        cursor_for_source(&previews, alpha_bufnr),
        Some(CURSOR_UNKNOWN),
        "once no editor shows alpha.md, its row must read the sentinel {CURSOR_UNKNOWN:?}; \
         {CURSOR_AT_START:?} means the row still carries the last cursor of a source no \
         editor shows, so the front-end would scroll the page to it. Previews were \
         {previews:?}"
    );
    let deadline = Instant::now() + NEGATIVE_SETTLE;
    while Instant::now() < deadline {
        let now = handle.previews();
        assert_eq!(
            cursor_for_source(&now, alpha_bufnr),
            Some(CURSOR_UNKNOWN),
            "alpha.md's row left the sentinel {CURSOR_UNKNOWN:?} within {NEGATIVE_SETTLE:?} \
             while no editor showed it; previews were {now:?}"
        );
        sleep(POLL_INTERVAL);
    }

    handle.shutdown();
    drop(tmp);
}

/// The display of window `win`'s checkmarked history row, or `None`.
fn current_history_row(handle: &WolfCoreHandle, win: i64) -> Option<String> {
    handle
        .history_entries(win)
        .iter()
        .find(|row| row.is_current())
        .map(|row| row.display())
}

/// T14: a preview row carries the scroll its pane's history recorded for the preview, once the
/// pane has left the entry and come back to it.
///
/// It waits for the `Preview: alpha.md` row to be current before it reports a scroll, and for
/// `Preview: beta.md` before Back, because a report counts for the history's current preview and
/// the history pushes the preview's entry after the snapshot shows the preview.
#[test]
fn a_preview_row_carries_the_scroll_its_history_recorded() {
    /// The scroll the test reports for alpha.md's page.
    const ALPHA_SCROLL: f64 = 0.25;

    if common::nvim_bin_or_skip().is_none() {
        return;
    }

    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(tmp.path().join("alpha.md"), CURSOR_DOC).expect("failed to write alpha.md");
    std::fs::write(
        tmp.path().join("beta.md"),
        "# Beta Heading\n\nAnother paragraph.\n",
    )
    .expect("failed to write beta.md");
    let beta_path = tmp.path().join("beta.md").to_string_lossy().into_owned();

    // --- 1. alpha.md previewed in place, its history entry current ---------------
    let handle = start_attached(tmp.path());
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "after :e alpha.md");
    wait_for_current_file(&handle, "alpha.md");
    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return a valid preview bufnr \
         (> 0), got {preview_bufnr}"
    );
    let previews = wait_for_previews(&handle, "one alpha.md preview", |p| {
        p.iter().any(|row| row.source_name() == "alpha.md")
    });
    let win = previews
        .iter()
        .find(|row| row.source_name() == "alpha.md")
        .expect("a preview row for alpha.md must exist")
        .win();
    let row = poll_last(
        || current_history_row(&handle, win),
        |row| row.as_deref() == Some("Preview: alpha.md"),
    );
    assert_eq!(
        row.as_deref(),
        Some("Preview: alpha.md"),
        "premise: window {win}'s current history row must become the preview's"
    );

    // --- 2. A report while the pane stays: nothing recorded yet ------------------
    handle.set_preview_scroll(win, ALPHA_SCROLL);
    let alpha = handle
        .previews()
        .into_iter()
        .find(|row| row.win() == win && row.source_name() == "alpha.md")
        .expect("alpha.md's row on the preview window");
    assert!(
        !alpha.has_history_scroll(),
        "alpha.md's row reports a history scroll of {} while its pane has not left the \
         entry; want none, since an entry records its scroll only when the pane leaves it",
        alpha.history_scroll()
    );

    // --- 3. Leave alpha.md for beta.md, then come Back --------------------------
    let beta_bufnr = handle.preview_file(win, beta_path);
    assert!(
        beta_bufnr > 0,
        "preview_file(win, <abs beta.md>) must return beta.md's source bufnr (> 0), got {beta_bufnr}"
    );
    wait_for_previews(&handle, "the preview window to preview beta.md", |p| {
        p.iter()
            .any(|row| row.win() == win && row.source_name() == "beta.md")
    });
    let row = poll_last(
        || current_history_row(&handle, win),
        |row| row.as_deref() == Some("Preview: beta.md"),
    );
    assert_eq!(
        row.as_deref(),
        Some("Preview: beta.md"),
        "premise: window {win}'s current history row must become beta.md's preview before Back"
    );
    handle.history_back(win);
    let previews = wait_for_previews(&handle, "Back to preview alpha.md again", |p| {
        p.iter()
            .any(|row| row.win() == win && row.source_name() == "alpha.md")
    });
    let alpha = previews
        .iter()
        .find(|row| row.win() == win)
        .expect("wait_for_previews returned only once the row was there");
    assert!(
        alpha.has_history_scroll() && alpha.history_scroll() == ALPHA_SCROLL,
        "after Back, alpha.md's row reports has_history_scroll() {} and history_scroll() {}; \
         want true and {ALPHA_SCROLL}, the scroll reported before preview_file left it. false \
         means previews() does not fill the row from the pane's history, or reads another \
         window's",
        alpha.has_history_scroll(),
        alpha.history_scroll()
    );

    handle.shutdown();
    drop(tmp);
}

/// Opens `name`, typed as `escaped` on the command line, and previews it in place, returning its
/// preview row once the row announces a pushed body.
fn previewed_row(handle: &WolfCoreHandle, name: &str, escaped: &str) -> FfiPreview {
    send_ex_command(handle, &format!(":e {escaped}"));
    wait_for_current_file(handle, name);
    let preview_bufnr = handle.open_preview();
    assert!(
        preview_bufnr > 0,
        "premise: open_preview() on {name} returns a preview bufnr (> 0), got {preview_bufnr}"
    );
    let previews = wait_for_previews(handle, &format!("{name}'s row with a pushed body"), |p| {
        p.iter()
            .any(|row| row.source_name() == name && row.body_version() > 0)
    });
    previews
        .into_iter()
        .find(|row| row.source_name() == name)
        .expect("wait_for_previews returned only once the row was present")
}

#[test]
fn the_base_uri_names_the_source_under_the_preview_scheme() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(tmp.path().join("my doc.md"), "# Spaced\n").expect("failed to write my doc.md");
    let handle = start_attached(tmp.path());
    let row = previewed_row(&handle, "my doc.md", "my\\ doc.md");

    let source_path = row.source_path();
    let base = row.base_uri();
    assert!(
        base.starts_with("wolf-preview:///") && base.ends_with("/my%20doc.md"),
        "the row's base must be the preview scheme, an empty authority and the source's path with \
         its space encoded; got {base:?} for the source {source_path:?}"
    );
    assert_eq!(
        Some(base.clone()),
        wolf_core::preview::link::base_uri_for(&source_path),
        "the row's base must be core's base for the row's own source path {source_path:?}"
    );

    handle.shutdown();
    drop(tmp);
}

#[test]
fn link_classification_crosses_the_bridge() {
    let source = "/a/README.md".to_owned();

    let ssh = wolf_ffi_classify_preview_link("ssh://example.invalid/x".to_owned(), source.clone());
    assert!(
        ssh.kind() == REFUSE && ssh.reason() == wolf_core::preview::link::SCHEME_REFUSAL,
        "an ssh: link must cross as REFUSE ({REFUSE}) with core's scheme refusal; got kind {} with \
         reason {:?}",
        ssh.kind(),
        ssh.reason()
    );

    let uri = "https://example.com/docs#install";
    let https = wolf_ffi_classify_preview_link(uri.to_owned(), source.clone());
    assert!(
        https.kind() == OPEN_EXTERNALLY && https.uri() == uri,
        "an https: link must cross as OPEN_EXTERNALLY ({OPEN_EXTERNALLY}) with the URI verbatim; \
         got kind {} with uri {:?}",
        https.kind(),
        https.uri()
    );

    let anchor = wolf_ffi_classify_preview_link(
        "wolf-preview:///a/README.md#intro".to_owned(),
        source.clone(),
    );
    assert!(
        anchor.kind() == SCROLL_TO_FRAGMENT && anchor.fragment() == "intro",
        "an anchor into the source must cross as SCROLL_TO_FRAGMENT ({SCROLL_TO_FRAGMENT}) with \
         the fragment `intro`; got kind {} with fragment {:?}",
        anchor.kind(),
        anchor.fragment()
    );
}

#[test]
fn the_marker_stride_crosses_the_bridge() {
    let stride = wolf_ffi_marker_column_stride();
    assert_eq!(
        usize::try_from(stride).ok(),
        Some(wolf_core::MARKER_COLUMN_STRIDE),
        "the bridge's marker stride {stride} must be core's MARKER_COLUMN_STRIDE, or a front-end \
         rounds a cursor column to a marker core never emits"
    );
}

#[test]
fn the_patch_rule_crosses_the_bridge() {
    let rule = wolf_ffi_preview_patch_js();
    assert!(
        rule == wolf_core::markdown::PREVIEW_PATCH_JS,
        "wolf_ffi_preview_patch_js() must answer core's PREVIEW_PATCH_JS: it answers {} byte(s) \
         against core's {}. Empty is the call's neutral value, and any other length a rule of the \
         bridge's own, which the macOS update would wrap while wolf-gnome embeds core's",
        rule.len(),
        wolf_core::markdown::PREVIEW_PATCH_JS.len()
    );
}

#[test]
fn an_image_crosses_the_bridge() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let bytes: &[u8] = b"\x89PNG\r\n\x1a\nbeside alpha";
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(tmp.path().join("alpha.md"), "# Alpha Heading\n").expect("failed to write");
    std::fs::write(tmp.path().join("img.png"), bytes).expect("failed to write img.png");
    let handle = start_attached(tmp.path());
    let row = previewed_row(&handle, "alpha.md", "alpha.md");

    let base = row.base_uri();
    let (dir, _) = base
        .rsplit_once('/')
        .unwrap_or_else(|| panic!("premise: the row's base {base:?} holds a `/`"));
    let uri = format!("{dir}/img.png");
    let asset = handle.preview_asset(row.win(), uri.clone());
    assert!(
        asset.found() && asset.mime() == "image/png",
        "{uri}, an image beside the previewed source, must be found as image/png for the preview's \
         window {}; got found {} with {:?}",
        row.win(),
        asset.found(),
        asset.mime()
    );
    assert!(
        asset.bytes() == bytes,
        "{uri} must cross as img.png's {} bytes; got {}",
        bytes.len(),
        asset.bytes().len()
    );
    let missing = format!("{dir}/nothere.png");
    assert!(
        !handle.preview_asset(row.win(), missing.clone()).found(),
        "{missing}, which names no file, must not be found"
    );

    handle.shutdown();
    drop(tmp);
}

/// The integer that follows `"key":` in `json`, a presentation as `preview_pager` answers it,
/// or `None` when it holds none. This test binary has no JSON parser, and each key it reads is
/// named once in a presentation.
fn json_integer(json: &str, key: &str) -> Option<i64> {
    let needle = format!("\"{key}\":");
    let rest = &json[json.find(&needle)? + needle.len()..];
    let end = rest
        .find(|c: char| c != '-' && !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// PN14. `preview_pager(win)` answers the presentation core builds for a preview's window, which
/// counts a `j` typed in the preview as one scroll key of one cell, and nothing for the source's
/// window.
#[test]
fn preview_pager_answers_a_preview_windows_presentation() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let source: String = (1..=12)
        .map(|k| format!("Paragraph {k} of the paged document.\n\n"))
        .collect();
    std::fs::write(tmp.path().join("alpha.md"), source).expect("failed to write alpha.md");
    let handle = start_attached(tmp.path());
    send_ex_command(&handle, ":e alpha.md");
    wait_for_markdown_active(&handle, true, "after :e alpha.md");
    wait_for_current_file(&handle, "alpha.md");
    send_ex_command(&handle, ":vsplit");
    wait_for_window_count(&handle, TWO_PANES, "after the typed :vsplit");
    let scratch = handle.open_preview();
    assert!(
        scratch > 0,
        "premise: open_preview() on alpha.md returns its scratch (> 0), got {scratch}"
    );
    wait_for_preview_active(
        &handle,
        true,
        "the in-place bind leaves the preview current",
    );
    let previews = wait_for_previews(&handle, "alpha.md's row with a pushed body", |p| {
        p.iter()
            .any(|row| row.source_name() == "alpha.md" && row.body_version() > 0)
    });
    let preview_win = previews
        .iter()
        .find(|row| row.source_name() == "alpha.md")
        .expect("wait_for_previews returned only once the row was present")
        .win();
    let source_win = handle
        .windows()
        .iter()
        .map(|w| w.win())
        .find(|&win| win != preview_win)
        .expect("premise: the split leaves the source a window beside the preview's");

    handle.send_key(char_key('j'));
    let presentation = poll_last(
        || handle.preview_pager(preview_win),
        |p| json_integer(p, "seq") == Some(1),
    );
    assert_eq!(
        (
            json_integer(&presentation, "seq"),
            json_integer(&presentation, "cells")
        ),
        (Some(1), Some(1)),
        "after one `j` in the preview, preview_pager({preview_win}) must answer a presentation \
         counting one scroll key of one cell; left is its (seq, cells), None for a count it \
         does not hold, of {presentation:?}. Both None with an empty string means the bridge \
         answered no presentation"
    );
    assert_eq!(
        handle.preview_pager(source_win),
        "",
        "preview_pager({source_win}), the source's window, which shows no preview, must answer \
         nothing; left is what it answered"
    );

    handle.shutdown();
    drop(tmp);
}
