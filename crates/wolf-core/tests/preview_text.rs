//! Real-Neovim tests of a preview's scratch buffer, which holds its page's rendered text as
//! specs/preview-navigation.md#the-buffer says: the scratch holds the lines of its source's
//! newest body; an edit of one block rewrites that block's lines alone, leaves the scratch
//! unmodified, and keeps each window's cursor; a scratch no window shows is not written until a
//! window shows it again; one `:bdelete` or `:bwipeout` took is written whole once its source is
//! previewed again; a write starts no loop of notifications; the scratch stays unlisted,
//! `nomodifiable`, without undo or swap file, out of the buffer list and the unsaved check; and
//! a typed character in the long document rewrites one line, whose timings it prints.
//!
//! Each case writes its document as `doc.md` into a temp dir, opens it, and previews it with
//! `preview_in_other(0)` ([`previewed`]), but PT4 and PT9, whose source edits in place. The text a
//! case expects is `render_body_with_projection`'s of the document, which `markdown_projection.rs`
//! holds against the page. A case reads the scratch, `_G.wolf_preview_bufs[<source>]`, through
//! `probe_values`, and polls for a write with `poll_until`, since core writes on its own runtime
//! after the render a notification made due.
//!
//! ## Premises about Neovim
//!
//! Measured on the pinned Neovim running Wolf's `init.lua`, through `tools/nvim-probe.sh --wolf`:
//!
//! - `on_lines` reports a write of one line in place at 0-based line `k` as `{k, k + 1, k + 1}`,
//!   and a write of the whole text as `{0, <old count>, <new count>}` (PT2).
//! - A line written between two windows' cursors on one buffer leaves the cursor above it and
//!   moves the one below it down by the lines added (PT3).
//! - A write of the scratch with `undolevels` at `-1` and `modifiable` lifted for it leaves it
//!   unmodified, unlisted, `nomodifiable`, with no undo entry and no swap file (PT2, PT6), and
//!   raises its `changedtick` by one for a write of one line (PT5).
//! - One typed `:lua` edit of a previewed source sends one `wolf_markdown_dirty` (PT5).
//! - `:bdelete` of a scratch a window shows closes that window and leaves the scratch a valid,
//!   unloaded buffer with Neovim's default `buftype`, `modifiable` and `swapfile`, its name, and
//!   no `b:wolf_preview_source` (PT8).
//! - Neovim gives a wiped buffer's number to no later buffer, a scratch made again after a wipe
//!   included, so the scratch a preview makes after `:bwipeout` is a buffer core never wrote (PT9).
//!
//! `preview_in_other(0)` splits a pane for the preview and keeps the source's window active, as
//! `preview_push.rs` says, so a typed `:lua` line runs with the source current.
//!
//! PT1 and PT6 hold for any client and run as `<name>` on a `WolfCore` in process and as
//! `<name>_through_server` on a `SessionClient`. The others drive Neovim's windows, buffers and
//! Lua through typed lines, which a client relays unchanged, and PT4 and PT9 steer the pane model
//! on the caller's thread, so they run in process alone.
//!
//! | ID | Test |
//! | --- | --- |
//! | PT1 | [`a_previews_scratch_holds_its_pages_text`], [`a_previews_scratch_holds_its_pages_text_through_server`] |
//! | PT2 | [`an_edit_to_one_paragraph_rewrites_its_lines_alone`] |
//! | PT3 | [`two_windows_on_one_scratch_keep_their_own_cursors_across_a_write`] |
//! | PT4 | [`a_scratch_no_window_shows_is_written_once_shown_again`] |
//! | PT5 | [`a_scratch_write_starts_no_notification_loop`] |
//! | PT6 | [`a_written_scratch_stays_unlisted_unmodifiable_unmodified_and_without_undo_or_swap`], [`a_written_scratch_stays_unlisted_unmodifiable_unmodified_and_without_undo_or_swap_through_server`] |
//! | PT7 | [`a_typed_character_in_the_long_document_rewrites_one_line`] |
//! | PT8 | [`a_scratch_deleted_with_bdelete_is_written_once_previewed_again`] |
//! | PT9 | [`a_scratch_wiped_beside_an_in_place_pane_is_written_once_previewed_again`] |

mod common;

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{
    ch, count_notifications, edit_in, ex_command, first_pane, focus_pane_now, hold_setting, key,
    pane_window, poll_layout, poll_synced, poll_until, preview_in_another_pane, probe_values,
    set_setting, settle_for, start_core_at, start_panes, start_served_at, sync_settle,
    wait_edit_mode, window_bufnr, FlushWaiter, FLUSH_TIMEOUT,
};
use wolf_core::markdown::long_document::{generate, DEFAULT_LINES};
use wolf_core::markdown::render_body_with_projection;
use wolf_core::preview::coalescer::PREVIEW_MAX_STALENESS;
use wolf_core::{CoreApi, EditMode, InputEvent, Key, UnsavedAnswer};

/// The name every case's document is written under.
const DOC: &str = "doc.md";

/// The fixture of every block kind a preview's text holds or leaves out.
const BLOCKS: &str = include_str!("testdata/preview-text/blocks.markdown");

/// The fixture of front matter in `+++`.
const TOML_FRONT_MATTER: &str = include_str!("testdata/preview-text/toml-front-matter.markdown");

/// Five one-line paragraphs, the scratch's lines 1 to 5. Paragraph 3 is source line 4, 0-based.
const FIVE: &str = "alpha one\n\nbravo two\n\ncharlie three\n\ndelta four\n\necho five\n";

/// The 0-based source line of [`FIVE`]'s third paragraph, which PT2, PT4 and PT5 edit.
const THIRD: usize = 4;

/// The 0-based source line of [`FIVE`]'s fourth paragraph, before which PT3 inserts one.
const FOURTH: usize = 6;

/// How long a write that must not happen is given to happen anyway. Widen it if a case flakes.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// How long PT5 lets a render, its write and any notification they start land: twice the
/// longest a render waits, so a render a write made due would have run in it.
const SETTLE: Duration = PREVIEW_MAX_STALENESS.saturating_mul(2);

/// The notifications PT5 counts: the dirty its edit sends, and those a write would send were it
/// taken for a change to the source or a window.
const COUNTED: [&str; 4] = [
    "wolf_markdown_dirty",
    "wolf_windows",
    "wolf_search_matches",
    "wolf_refit",
];

/// A core previewing `doc.md` in another pane, the source's window active.
struct Previewed<C> {
    core: C,
    waiter: FlushWaiter,
    /// Holds the document and the probe file.
    _dir: tempfile::TempDir,
    /// The probe file `probe_values` writes.
    probe: PathBuf,
    /// The source's buffer number.
    src: i64,
    /// The source's window, the active one.
    source_win: i64,
    /// The preview's window.
    preview_win: i64,
    /// The preview's scratch buffer.
    scratch: i64,
}

/// Writes `text` as `doc.md` into a temp dir, starts a core there by `start`, opens it and
/// previews it in another pane, and reads the preview's scratch.
fn previewed<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter), text: &str) -> Previewed<C> {
    let dir = tempfile::tempdir().expect("failed to create the temp dir");
    let cwd = std::fs::canonicalize(dir.path()).expect("failed to canonicalize the temp dir");
    let doc = cwd.join(DOC);
    std::fs::write(&doc, text).expect("failed to write doc.md");
    let probe = cwd.join("probe.txt");
    let (core, waiter) = start(cwd);
    assert!(
        !core.list_buffers().is_empty(),
        "the startup barrier request (getbufinfo) failed: list_buffers() answered with an empty \
         list, so the seq baseline would not fence off late startup frames"
    );
    let baseline = core.read_snapshot().seq;
    core.send_input(InputEvent::Open { path: doc.clone() });
    waiter.wait_for_open(&core, &doc, baseline, true, FLUSH_TIMEOUT);

    let src = core.preview_in_other(0);
    assert!(
        src > 0,
        "premise: preview_in_other(0) on doc.md returns its source bufnr, but it returned {src}"
    );
    let preview_win = poll_until(
        &waiter,
        &format!("a preview window showing source buffer {src}"),
        || {
            core.read_snapshot()
                .previews
                .iter()
                .find(|(_, p)| p.source_bufnr == src)
                .map(|(win, _)| *win)
        },
        Option::is_some,
    )
    .expect("poll_until returned only once a preview showed the source");
    let source_win = poll_until(
        &waiter,
        "premise: the source's window to stay active beside the preview",
        || core.read_snapshot().active_win,
        |win| win.is_some_and(|w| w != preview_win),
    )
    .expect("poll_until returned only once an active window was set");
    let scratch = scratch_of(&core, src, &probe);
    Previewed {
        core,
        waiter,
        _dir: dir,
        probe,
        src,
        source_win,
        preview_win,
        scratch,
    }
}

/// The scratch buffer `init.lua` keeps for source buffer `src`, read at `probe`.
fn scratch_of<C: CoreApi>(core: &C, src: i64, probe: &Path) -> i64 {
    let expr = format!("luaeval(\"_G.wolf_preview_bufs[{src}] or 0\")");
    let value = probe_values(core, &[&expr], probe)
        .pop()
        .expect("probe_values returns one value per expression");
    let scratch = value.parse().unwrap_or(0);
    assert!(
        scratch > 0,
        "premise: a preview of buffer {src} has a scratch in _G.wolf_preview_bufs; it reads \
         {value:?}"
    );
    scratch
}

/// The lines of buffer `buf`, read at `probe`.
fn lines_of<C: CoreApi>(core: &C, buf: i64, probe: &Path) -> Vec<String> {
    let expr = format!("json_encode(getbufline({buf}, 1, '$'))");
    let value = probe_values(core, &[&expr], probe)
        .pop()
        .expect("probe_values returns one value per expression");
    serde_json::from_str(&value)
        .unwrap_or_else(|e| panic!("buffer {buf}'s lines read {value:?}, which is no list: {e}"))
}

/// The `changedtick` of buffer `buf`, read at `probe`.
fn tick_of<C: CoreApi>(core: &C, buf: i64, probe: &Path) -> u64 {
    let expr = format!("getbufvar({buf}, 'changedtick')");
    let value = probe_values(core, &[&expr], probe)
        .pop()
        .expect("probe_values returns one value per expression");
    value
        .parse()
        .unwrap_or_else(|e| panic!("buffer {buf}'s changedtick read {value:?} ({e})"))
}

/// The lines of the text `render_body_with_projection` gives `source`, which its scratch holds.
fn page_lines(source: &str) -> Vec<String> {
    render_body_with_projection(source, &[]).text.lines
}

/// [`FIVE`] with `X` put before its third paragraph's text.
fn five_edited() -> String {
    FIVE.replace("charlie three", "Xcharlie three")
}

/// The `:lua` line that puts `X` before the text of 0-based line [`THIRD`] of buffer `src`.
fn edit_third(src: i64) -> String {
    format!("lua vim.api.nvim_buf_set_text({src}, {THIRD}, 0, {THIRD}, 0, {{'X'}})")
}

/// Polls until `p`'s scratch holds `want`, and returns what it holds. `what` names the text.
fn wait_scratch<C: CoreApi>(p: &Previewed<C>, want: &[String], what: &str) -> Vec<String> {
    poll_until(
        &p.waiter,
        &format!(
            "scratch {} to hold {what}, {want:?}; the last observation is its lines, [\"\"] \
             meaning core never wrote it",
            p.scratch
        ),
        || lines_of(&p.core, p.scratch, &p.probe),
        |lines| lines == want,
    )
}

/// The rows a probed `vim.json.encode` of a Lua list of number lists reads as. An empty Lua
/// table encodes as `{}`, which reads as no row.
fn rows(value: &str, what: &str) -> Vec<Vec<f64>> {
    if value == "{}" {
        return Vec::new();
    }
    serde_json::from_str(value)
        .unwrap_or_else(|e| panic!("{what} read {value:?}, which is no list of lists: {e}"))
}

// --- PT1 ---------------------------------------------------------------------------------------

/// PT1.
#[test]
fn a_previews_scratch_holds_its_pages_text() {
    holds_its_pages_text_case(start_core_at);
}

/// PT1 through a session server.
#[test]
fn a_previews_scratch_holds_its_pages_text_through_server() {
    holds_its_pages_text_case(start_served_at);
}

/// PT1's body: for each fixture, the scratch of its preview comes to hold the lines of its
/// page's text.
fn holds_its_pages_text_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    for (name, text) in [
        ("blocks.markdown", BLOCKS),
        ("toml-front-matter.markdown", TOML_FRONT_MATTER),
    ] {
        let p = previewed(start, text);
        wait_scratch(&p, &page_lines(text), &format!("{name}'s page text"));
        p.core.shutdown().expect("shutdown should be Ok");
    }
}

// --- PT2 ---------------------------------------------------------------------------------------

/// PT2. An edit to one paragraph of the source rewrites that paragraph's line of the scratch
/// alone, and leaves the scratch unmodified.
#[test]
fn an_edit_to_one_paragraph_rewrites_its_lines_alone() {
    let p = previewed(start_core_at, FIVE);
    wait_scratch(&p, &page_lines(FIVE), "the five paragraphs");
    ex_command(
        &p.core,
        &format!(
            "lua _G.wolf_test_writes = {{}}; vim.api.nvim_buf_attach({}, false, {{ on_lines = \
             function(_, _, _, first, last, new_last) \
             table.insert(_G.wolf_test_writes, {{ first, last, new_last }}) end }})",
            p.scratch
        ),
    );
    ex_command(&p.core, &edit_third(p.src));
    wait_scratch(
        &p,
        &page_lines(&five_edited()),
        "the edited third paragraph",
    );

    let modified = format!("getbufvar({}, '&modified')", p.scratch);
    let values = probe_values(
        &p.core,
        &[
            "luaeval(\"vim.json.encode(_G.wolf_test_writes)\")",
            &modified,
        ],
        &p.probe,
    );
    let writes = rows(&values[0], "the scratch's on_lines calls");
    assert_eq!(
        writes,
        [vec![2.0, 3.0, 3.0]],
        "the edit of the third paragraph must reach the scratch as one write of its line 3 alone, \
         as on_lines's {{first, last, new_last}} (0-based, end-exclusive); left is each call \
         on_lines saw from the edit to the scratch showing it. {{0, 5, 5}} is a write of the \
         whole text; more than one call, a write in pieces or a second write"
    );
    assert_eq!(
        values[1], "0",
        "scratch {} must read unmodified after core's write; left is its &modified",
        p.scratch
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

// --- PT3 ---------------------------------------------------------------------------------------

/// The `:lua` expression of the cursors of the two windows PT3 put on the scratch, as JSON.
const CURSORS: &str =
    "luaeval(\"vim.json.encode({ vim.api.nvim_win_get_cursor(_G.wolf_test_wins[1]), \
                       vim.api.nvim_win_get_cursor(_G.wolf_test_wins[2]) })\")";

/// PT3. Two windows on one scratch keep their own cursors across a write that adds a line
/// between them: the one above stays, the one below moves down by the line.
#[test]
fn two_windows_on_one_scratch_keep_their_own_cursors_across_a_write() {
    let p = previewed(start_core_at, FIVE);
    wait_scratch(&p, &page_lines(FIVE), "the five paragraphs");
    ex_command(
        &p.core,
        &format!(
            "lua local w1 = {}; vim.api.nvim_set_current_win(w1); vim.cmd('split'); \
             local w2 = vim.api.nvim_get_current_win(); \
             vim.api.nvim_win_set_cursor(w1, {{ 2, 2 }}); \
             vim.api.nvim_win_set_cursor(w2, {{ 5, 1 }}); \
             _G.wolf_test_wins = {{ w1, w2 }}; vim.api.nvim_set_current_win({})",
            p.preview_win, p.source_win
        ),
    );
    let before = rows(
        &probe_values(&p.core, &[CURSORS], &p.probe)[0],
        "the two windows' cursors",
    );
    assert_eq!(
        before,
        [vec![2.0, 2.0], vec![5.0, 1.0]],
        "premise: the preview's window and its split show the scratch with their cursors at \
         [2, 2] and [5, 1]; left is their cursors"
    );

    ex_command(
        &p.core,
        &format!(
            "lua vim.api.nvim_buf_set_lines({}, {FOURTH}, {FOURTH}, false, {{ 'New.', '' }})",
            p.src
        ),
    );
    let inserted = FIVE.replace("delta four", "New.\n\ndelta four");
    wait_scratch(&p, &page_lines(&inserted), "a paragraph before the fourth");
    let after = rows(
        &probe_values(&p.core, &[CURSORS], &p.probe)[0],
        "the two windows' cursors",
    );
    assert_eq!(
        after,
        [vec![2.0, 2.0], vec![6.0, 1.0]],
        "a line written into the scratch between the two windows' cursors at [2, 2] and [5, 1] \
         must leave the first where it was and move the second down one line; left is their \
         cursors. A second at [5, 1] means the write rewrote the lines below the new one as \
         well; the two at one place, that a write moved one window's cursor to another's"
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

// --- PT4 ---------------------------------------------------------------------------------------

/// PT4. A scratch whose preview window shows its source instead is not written while no window
/// shows it, though its source's body moves on, and is written once a window shows it again.
///
/// The source's own pane edits in place, so core keeps rendering its body with no preview open.
/// It writes the edit-in-place setting, so it holds [`hold_setting`]'s lock for its whole run,
/// and steers the pane model on its caller's thread, so it runs in process alone.
#[test]
fn a_scratch_no_window_shows_is_written_once_shown_again() {
    let _lock = hold_setting();
    set_setting(true);
    let (core, waiter, cwd, layout) = start_panes();
    std::fs::write(cwd.join(DOC), FIVE).expect("failed to write doc.md");
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let probe = probe_dir.path().join("probe.txt");
    let pane = first_pane(&layout);
    let win = pane_window(&layout, pane);
    let (mode, _) = wait_edit_mode(&core, &waiter, pane, "the first pane");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: the setting on gives the first pane InPlace"
    );
    edit_in(&core, &waiter, win, DOC);
    let src = window_bufnr(&core, win).expect("edit_in returned only once the window showed it");
    let preview_win = preview_in_another_pane(&core, &waiter, win, src);
    let layout = poll_layout(
        &core,
        &waiter,
        &format!("premise: a pane bound to the preview's window {preview_win}"),
        |l| {
            l.leaves()
                .iter()
                .any(|&id| l.pane(id).is_some_and(|p| p.win == preview_win))
        },
    );
    let preview_pane = layout
        .leaves()
        .into_iter()
        .find(|&id| layout.pane(id).is_some_and(|p| p.win == preview_win))
        .expect("poll_layout returned only once a pane was bound to the preview's window");
    let scratch = scratch_of(&core, src, &probe);
    poll_until(
        &waiter,
        &format!("premise: scratch {scratch} to hold the five paragraphs"),
        || lines_of(&core, scratch, &probe),
        |lines| *lines == page_lines(FIVE),
    );

    focus_pane_now(&core, &waiter, preview_pane);
    let edited = core.edit_source();
    assert_eq!(
        edited, src,
        "premise: Edit in the preview's pane binds its source, buffer {src}, there; left is the \
         buffer edit_source answered"
    );
    poll_synced(
        &core,
        &waiter,
        &format!("premise: window {preview_win} to show buffer {src} and be no preview"),
        |c| {
            let snap = c.read_snapshot();
            (
                snap.previews.contains_key(&preview_win),
                snap.win_buffers.get(&preview_win).map(|b| b.bufnr),
            )
        },
        |&(preview, shown)| !preview && shown == Some(src),
    );
    let hidden_tick = tick_of(&core, scratch, &probe);
    let hidden_lines = lines_of(&core, scratch, &probe);

    ex_command(&core, &edit_third(src));
    let source_tick = tick_of(&core, src, &probe);
    poll_synced(
        &core,
        &waiter,
        &format!("premise: buffer {src}'s body to be rendered at its changedtick {source_tick}"),
        |c| c.preview_body(src).map(|body| body.tick),
        |tick| *tick == Some(source_tick),
    );
    sync_settle(&core, &waiter, NEGATIVE_SETTLE);
    let after = (
        tick_of(&core, scratch, &probe),
        lines_of(&core, scratch, &probe),
    );
    assert_eq!(
        after,
        (hidden_tick, hidden_lines),
        "scratch {scratch}, which no window shows, must not be written when its source's body \
         moves on; left is its (changedtick, lines) {NEGATIVE_SETTLE:?} after the body for the \
         source's tick {source_tick} was published, right what it held before the edit"
    );

    let shown = core.open_preview();
    assert_eq!(
        shown, scratch,
        "premise: Preview in the pane showing the source shows its scratch {scratch} again; left \
         is the buffer open_preview answered"
    );
    let want = page_lines(&five_edited());
    poll_until(
        &waiter,
        &format!(
            "scratch {scratch}, shown again, to hold the edit, {want:?}; the last observation is \
             its lines, the text from before the edit meaning it was never written once shown"
        ),
        || lines_of(&core, scratch, &probe),
        |lines| *lines == want,
    );
    core.shutdown().expect("shutdown should be Ok");
}

// --- PT5 ---------------------------------------------------------------------------------------

/// The counts of [`COUNTED`], by name, and the scratch's `changedtick`, read in one probe.
fn counts_and_tick<C: CoreApi>(p: &Previewed<C>) -> (Vec<(&'static str, u64)>, u64) {
    let mut exprs: Vec<String> = COUNTED
        .iter()
        .map(|name| format!("luaeval(\"_G.wolf_test_counts['{name}'] or 0\")"))
        .collect();
    exprs.push(format!("getbufvar({}, 'changedtick')", p.scratch));
    let refs: Vec<&str> = exprs.iter().map(String::as_str).collect();
    let values = probe_values(&p.core, &refs, &p.probe);
    let number = |value: &str| -> u64 {
        value
            .parse()
            .unwrap_or_else(|e| panic!("a count or tick read {value:?} ({e})"))
    };
    let counts = COUNTED
        .iter()
        .zip(&values)
        .map(|(&name, value)| (name, number(value)))
        .collect();
    (counts, number(&values[COUNTED.len()]))
}

/// PT5. A write of the scratch starts no loop: one edit of the source sends one
/// `wolf_markdown_dirty` and no notification of a window, a search or a refit, the scratch is
/// written once, and nothing more is sent or written after.
///
/// It writes the edit-in-place setting off, so that no window edits in place and refits, and
/// holds [`hold_setting`]'s lock for it. It counts what Neovim sends through
/// `count_notifications`, and types its edit, so it runs in process alone.
#[test]
fn a_scratch_write_starts_no_notification_loop() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_core_at, FIVE);
    wait_scratch(&p, &page_lines(FIVE), "the five paragraphs");
    settle_for(&p.waiter, SETTLE);
    count_notifications(&p.core);
    let start = tick_of(&p.core, p.scratch, &p.probe);

    ex_command(&p.core, &edit_third(p.src));
    wait_scratch(
        &p,
        &page_lines(&five_edited()),
        "the edited third paragraph",
    );
    settle_for(&p.waiter, SETTLE);
    let (counts, tick) = counts_and_tick(&p);
    let want: Vec<(&str, u64)> = COUNTED
        .iter()
        .map(|&name| (name, u64::from(name == "wolf_markdown_dirty")))
        .collect();
    assert_eq!(
        (&counts, tick),
        (&want, start + 1),
        "one typed edit of the source must send one wolf_markdown_dirty and none of the others, \
         and raise scratch {}'s changedtick by its one write, from {start}; left is each count \
         and the tick {SETTLE:?} after the scratch showed the edit, right what they must be. A \
         dirty above 1 or a tick past {} means a write was taken for an edit of the source",
        p.scratch,
        start + 1
    );
    settle_for(&p.waiter, SETTLE);
    let again = counts_and_tick(&p);
    assert_eq!(
        again,
        (counts, tick),
        "nothing must be sent or written once the edit's write landed; left is each count and \
         scratch {}'s changedtick another {SETTLE:?} on, right what they were",
        p.scratch
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

// --- PT6 ---------------------------------------------------------------------------------------

/// PT6.
#[test]
fn a_written_scratch_stays_unlisted_unmodifiable_unmodified_and_without_undo_or_swap() {
    stays_a_scratch_case(start_core_at);
}

/// PT6 through a session server.
#[test]
fn a_written_scratch_stays_unlisted_unmodifiable_unmodified_and_without_undo_or_swap_through_server(
) {
    stays_a_scratch_case(start_served_at);
}

/// PT6's body: once written, the scratch is unlisted, `nomodifiable` and unmodified, has no undo
/// entry and no swap file, holds no row of the buffer list, and leaves the tab clean.
fn stays_a_scratch_case<C: CoreApi>(start: fn(PathBuf) -> (C, FlushWaiter)) {
    let p = previewed(start, BLOCKS);
    wait_scratch(&p, &page_lines(BLOCKS), "blocks.markdown's page text");
    let s = p.scratch;
    let reads = [
        ("buflisted", format!("buflisted({s})"), "0"),
        ("&modifiable", format!("getbufvar({s}, '&modifiable')"), "0"),
        ("&modified", format!("getbufvar({s}, '&modified')"), "0"),
        (
            "undotree().seq_last",
            format!("undotree({s}).seq_last"),
            "0",
        ),
        ("swapname", format!("swapname({s})"), ""),
    ];
    let exprs: Vec<&str> = reads.iter().map(|(_, expr, _)| expr.as_str()).collect();
    let values = probe_values(&p.core, &exprs, &p.probe);
    let seen: Vec<(&str, &str)> = reads
        .iter()
        .zip(&values)
        .map(|((name, _, _), value)| (*name, value.as_str()))
        .collect();
    let want: Vec<(&str, &str)> = reads.iter().map(|(name, _, want)| (*name, *want)).collect();
    assert_eq!(
        seen, want,
        "scratch {s}, written with blocks.markdown's text, must stay unlisted, nomodifiable and \
         unmodified, with no undo entry and no swap file; left is what each read, right what it \
         must"
    );
    let listed: Vec<i64> = p.core.list_buffers().iter().map(|b| b.bufnr).collect();
    assert!(
        !listed.contains(&s),
        "the buffer list must hold no row of scratch {s}; it holds buffers {listed:?}"
    );
    let unsaved = p.core.request_unsaved();
    assert_eq!(
        unsaved,
        UnsavedAnswer::Clean,
        "a tab whose only change is core's write of scratch {s} must ask no save; left is \
         request_unsaved's answer"
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

// --- PT7 ---------------------------------------------------------------------------------------

/// The `:lua` line PT7 types before its keystroke. It records, in microseconds from
/// `_G.wolf_test_t0`, each change of the source and each write of the scratch with its
/// `on_lines` span, and wraps `wolf_set_preview_text`, which core looks up by name at each call,
/// to record its own duration.
fn timing_lua(src: i64, scratch: i64) -> String {
    format!(
        "lua _G.wolf_test_t0 = vim.uv.hrtime(); _G.wolf_test_source = {{}}; \
         _G.wolf_test_scratch = {{}}; _G.wolf_test_helper = {{}}; \
         local function us() return (vim.uv.hrtime() - _G.wolf_test_t0) / 1e3 end; \
         vim.api.nvim_buf_attach({src}, false, {{ on_lines = function() \
         table.insert(_G.wolf_test_source, {{ us() }}) end }}); \
         vim.api.nvim_buf_attach({scratch}, false, {{ on_lines = \
         function(_, _, _, first, last, new_last) \
         table.insert(_G.wolf_test_scratch, {{ first, last, new_last, us() }}) end }}); \
         local set = _G.wolf_set_preview_text; _G.wolf_set_preview_text = function(...) \
         local t = vim.uv.hrtime(); local held = set(...); \
         table.insert(_G.wolf_test_helper, {{ (vim.uv.hrtime() - t) / 1e3 }}); \
         return held end"
    )
}

/// The 1-based line of `doc` from its middle on that starts a paragraph: a line after a blank
/// one that starts with a capital, as `long_document`'s paragraphs and no other block do.
fn paragraph_line(doc: &str) -> usize {
    let lines: Vec<&str> = doc.lines().collect();
    (lines.len() / 2..lines.len())
        .find(|&i| {
            lines[i - 1].is_empty() && lines[i].starts_with(|c: char| c.is_ascii_uppercase())
        })
        .map(|i| i + 1)
        .unwrap_or_else(|| panic!("premise: the long document starts a paragraph past its middle"))
}

/// PT7. One character typed into a paragraph of the long document rewrites one line of the
/// scratch. It writes to stderr the time from the source's change to the scratch's write and
/// the helper's own duration.
///
/// It wraps `init.lua`'s helper and types its keystroke, so it runs in process alone.
#[test]
fn a_typed_character_in_the_long_document_rewrites_one_line() {
    let doc = generate(DEFAULT_LINES);
    let count = page_lines(&doc).len();
    let p = previewed(start_core_at, &doc);
    let lines_expr = format!("getbufinfo({})[0].linecount", p.scratch);
    poll_until(
        &p.waiter,
        &format!(
            "premise: scratch {} to hold the long document's {count} lines of text; the last \
             observation is its line count",
            p.scratch
        ),
        || probe_values(&p.core, &[&lines_expr], &p.probe).pop(),
        |lines| lines.as_deref() == Some(count.to_string().as_str()),
    );
    ex_command(&p.core, &timing_lua(p.src, p.scratch));
    ex_command(&p.core, &paragraph_line(&doc).to_string());
    p.core.send_input(ch('i'));
    p.core.send_input(ch('Q'));
    p.core.send_input(key(Key::Esc));
    poll_until(
        &p.waiter,
        "the scratch's first write after the keystroke; the last observation is how many \
         on_lines saw",
        || {
            probe_values(&p.core, &["luaeval(\"#_G.wolf_test_scratch\")"], &p.probe)
                .pop()
                .unwrap_or_default()
        },
        |calls| calls.parse::<u64>().is_ok_and(|calls| calls > 0),
    );
    settle_for(&p.waiter, SETTLE);
    let values = probe_values(
        &p.core,
        &[
            "luaeval(\"vim.json.encode(_G.wolf_test_source)\")",
            "luaeval(\"vim.json.encode(_G.wolf_test_scratch)\")",
            "luaeval(\"vim.json.encode(_G.wolf_test_helper)\")",
        ],
        &p.probe,
    );
    let source = rows(&values[0], "the source's on_lines calls");
    let scratch = rows(&values[1], "the scratch's on_lines calls");
    let helper = rows(&values[2], "the helper's durations");
    let wide: Vec<&Vec<f64>> = scratch
        .iter()
        .filter(|call| call[1] - call[0] != 1.0 || call[2] - call[0] != 1.0)
        .collect();
    assert!(
        wide.is_empty(),
        "each write of the scratch after one character typed into a paragraph must rewrite that \
         paragraph's one line; these on_lines calls, {{first, last, new_last, us}}, span more \
         or fewer, of all {scratch:?}"
    );
    assert!(
        !source.is_empty() && !helper.is_empty(),
        "premise: the keystroke changed the source and core called the helper; the source's \
         on_lines saw {source:?} and the helper ran {helper:?}"
    );
    let changed = source[0][0];
    let written = scratch[0][3];
    let durations: Vec<f64> = helper.iter().map(|call| call[0]).collect();
    // Straight to stderr, which libtest does not capture, so a passing run prints it too.
    let _ = writeln!(
        std::io::stderr(),
        "PT7: from the source's change to the scratch's write {:.3} ms; the helper's own \
         duration per call {durations:?} us",
        (written - changed) / 1e3
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

// --- PT8 and PT9 -------------------------------------------------------------------------------

/// Polls until a preview window of `src` shows, and returns it. `what` names the moment.
fn wait_previewed<C: CoreApi>(core: &C, waiter: &FlushWaiter, src: i64, what: &str) -> i64 {
    poll_synced(
        core,
        waiter,
        &format!("a preview window showing source buffer {src} {what}"),
        |c| {
            c.read_snapshot()
                .previews
                .iter()
                .find(|(_, p)| p.source_bufnr == src)
                .map(|(win, _)| *win)
        },
        Option::is_some,
    )
    .expect("poll_synced returned only once a preview showed the source")
}

/// Reads the scratch `init.lua` keeps for `src` and polls until it holds the lines of `source`'s
/// text. `what` names the moment.
fn wait_scratch_of<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    src: i64,
    probe: &Path,
    source: &str,
    what: &str,
) {
    let scratch = scratch_of(core, src, probe);
    let want = page_lines(source);
    poll_until(
        waiter,
        &format!(
            "scratch {scratch} of source buffer {src}, {what}, to hold {want:?}; the last \
             observation is its lines, [\"\"] meaning core never wrote it"
        ),
        || lines_of(core, scratch, probe),
        |lines| *lines == want,
    );
}

/// PT8. A scratch `:bdelete` took from its preview window is written once its source is
/// previewed again, though the source's text is the one core last wrote there.
///
/// The source's pane is plain, so its body goes with its last preview and Preview renders it
/// again with equal text. It writes the edit-in-place setting, so it holds [`hold_setting`]'s
/// lock for its whole run. No preview window of the source after Preview again means Preview
/// bound a buffer that no window scan reports as a preview, as the one `:bdelete` leaves is.
#[test]
fn a_scratch_deleted_with_bdelete_is_written_once_previewed_again() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_core_at, FIVE);
    wait_scratch(&p, &page_lines(FIVE), "the five paragraphs");

    ex_command(&p.core, &format!("bd {}", p.scratch));
    poll_synced(
        &p.core,
        &p.waiter,
        &format!(
            "premise: after :bd {} from window {}, no preview window of source buffer {} and no \
             body for it; left is whether a preview shows it, right whether it has a body",
            p.scratch, p.source_win, p.src
        ),
        |c| {
            let previewed = c
                .read_snapshot()
                .previews
                .values()
                .any(|preview| preview.source_bufnr == p.src);
            (previewed, c.preview_body(p.src).is_some())
        },
        |&(previewed, body)| !previewed && !body,
    );

    let again = p.core.preview_in_other(0);
    assert_eq!(
        again, p.src,
        "premise: Preview again from the source's window {} previews source buffer {}; left is \
         the buffer preview_in_other answered, 0 for none",
        p.source_win, p.src
    );
    wait_previewed(&p.core, &p.waiter, p.src, "after :bd and Preview again");
    wait_scratch_of(
        &p.core,
        &p.waiter,
        p.src,
        &p.probe,
        FIVE,
        "shown again after :bd",
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

/// PT9. A scratch `:bwipeout` took from its preview window, while the source edits in place in
/// another pane, is written once its source is previewed again, though no render follows.
///
/// The in-place pane keeps the source's body, so its text and version stand from the wipe to the
/// new preview. It writes the edit-in-place setting, so it holds [`hold_setting`]'s lock for its
/// whole run, and steers the pane model on its caller's thread, so it runs in process alone.
#[test]
fn a_scratch_wiped_beside_an_in_place_pane_is_written_once_previewed_again() {
    let _lock = hold_setting();
    set_setting(true);
    let (core, waiter, cwd, layout) = start_panes();
    std::fs::write(cwd.join(DOC), FIVE).expect("failed to write doc.md");
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let probe = probe_dir.path().join("probe.txt");
    let pane = first_pane(&layout);
    let win = pane_window(&layout, pane);
    let (mode, _) = wait_edit_mode(&core, &waiter, pane, "the first pane");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: the setting on gives the first pane InPlace"
    );
    edit_in(&core, &waiter, win, DOC);
    let src = window_bufnr(&core, win).expect("edit_in returned only once the window showed it");
    let preview_win = preview_in_another_pane(&core, &waiter, win, src);
    let layout = poll_layout(
        &core,
        &waiter,
        &format!("premise: a pane bound to the preview's window {preview_win}"),
        |l| {
            l.leaves()
                .iter()
                .any(|&id| l.pane(id).is_some_and(|p| p.win == preview_win))
        },
    );
    let preview_pane = layout
        .leaves()
        .into_iter()
        .find(|&id| layout.pane(id).is_some_and(|p| p.win == preview_win))
        .expect("poll_layout returned only once a pane was bound to the preview's window");
    let scratch = scratch_of(&core, src, &probe);
    poll_until(
        &waiter,
        &format!("premise: scratch {scratch} to hold the five paragraphs"),
        || lines_of(&core, scratch, &probe),
        |lines| *lines == page_lines(FIVE),
    );

    focus_pane_now(&core, &waiter, preview_pane);
    ex_command(&core, "bw");
    poll_synced(
        &core,
        &waiter,
        &format!(
            "premise: after :bw in window {preview_win}, no preview window of source buffer {src} \
             and its body kept for window {win}; left is whether a preview shows it, right \
             whether it has a body"
        ),
        |c| {
            let previewed = c
                .read_snapshot()
                .previews
                .values()
                .any(|preview| preview.source_bufnr == src);
            (previewed, c.preview_body(src).is_some())
        },
        |&(previewed, body)| !previewed && body,
    );

    focus_pane_now(&core, &waiter, pane);
    preview_in_another_pane(&core, &waiter, win, src);
    wait_scratch_of(&core, &waiter, src, &probe, FIVE, "shown again after :bw");
    core.shutdown().expect("shutdown should be Ok");
}
