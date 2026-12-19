//! Integration tests for `wolf-core`'s Markdown-preview CURSOR signal: the
//! snapshot exposes, per SOURCE Markdown buffer, the editing cursor's position via
//! `Snapshot::markdown_cursors: HashMap<i64, MarkdownCursor>`.
//!
//! The value is delivered by the cursor and buffer-entry autocmds installed by
//! `_G.wolf_setup_preview(chan)` in `runtime/nvim/init.lua`, which `rpcnotify` the
//! `wolf_markdown_cursor` event with FLAT SCALARS —
//! `(source_bufnr, line('.'), charcol('.') - 1, win)`, the last the window the cursor was read
//! from. Core UPSERTS the cursor into
//! `markdown_cursors`, keyed by the SOURCE buffer number (exactly like
//! `markdown_ticks`), which `Snapshot::followed_cursor` reads to hand each preview
//! window the cursor it follows, the cursor-unknown sentinel while no editor pane
//! shows the source.
//!
//! ## The contracts pinned here
//!
//!  * `line` is 1-BASED (it is `line('.')`, matching the `wl-{L}-{C}` marker
//!    scheme's `L` emitted by `crates/wolf-core/src/markdown.rs`).
//!  * `col` is a 0-BASED **CHARACTER** column (`charcol('.') - 1`), NOT a byte
//!    column — the marker scheme's `C`. A regression to `col('.')` is caught
//!    loudly by the multibyte test.
//!  * The cursor signal is INDEPENDENT of the dirty signal: a pure normal-mode
//!    motion updates `markdown_cursors` and leaves `markdown_ticks` alone.
//!  * Both signals are sent only for a buffer a page shows, a preview's or an edit-in-place
//!    window's: typing in a Markdown buffer that neither shows sends neither. These cases sync
//!    no pane, so no window edits in place, and every case that reads a cursor first opens a
//!    preview of its source beside it, keeping the source's window focused.
//!    `edit_in_place_page.rs` covers the edit-in-place window.
//!  * Opening a preview of a buffer sends that buffer's tick and cursor at once, with
//!    no keystroke after it, so the preview starts current.
//!  * A switch to a previewed buffer reports its cursor with no motion, even where the
//!    switch keeps the window's cursor coordinates.
//!  * Non-markdown buffers and PREVIEW SCRATCH buffers never become keys, not even
//!    through the exposed `_G.wolf_emit_markdown_cursor`.
//!  * Neither does a previewed markdown buffer loaded in the BACKGROUND, which
//!    `vim.fn.bufload()` enters inside nvim's synthetic AUTOCMD WINDOW.
//!  * `markdown_cursors` and `markdown_ticks` are keyed by the SAME source bufnr,
//!    which is also `PreviewInfo::source_bufnr` — the join the FFI depends on.
//!
//! Because the notification is out-of-band (it wakes but does NOT bump the redraw
//! `seq`), every assertion POLLS `read_snapshot()` with a generous deadline,
//! draining wakes as it goes, and panics LOUDLY with the last observed maps.
//! `seq` invariance is deliberately NOT tested: a cursor motion legitimately
//! produces its own redraw batch (`cursor_goto` + `flush`), so it is enforced
//! structurally (the handler never touches `snap.seq`) and by code review.
//!
//! All tests drive a REAL, hermetic nvim (no mocks) via `WOLF_NVIM_BIN`; the common
//! helpers panic loudly if none can be resolved (wolf-core has no SKIP path).

mod common;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{
    ch, count_notifications, key, notification_count, probe_values, type_str, FlushWaiter,
    FLUSH_TIMEOUT,
};
use wolf_core::{Key, MarkdownCursor, Snapshot, WolfCore};

/// A plain multi-line Markdown document. Line 1 is a heading; lines 2-4 are short
/// single-word paragraphs, so `j`/`l` motions land on predictable columns.
const DOC: &str = "# Cursor\nalpha\nbravo\ncharlie\n";

/// The content of `DOC`'s line 2, used by the insert-mode past-EOL test. Its
/// CHARACTER length is the column `charcol('.') - 1` must report when the insert
/// cursor sits one past the last character.
const DOC_LINE_2: &str = "alpha";

/// A SECOND plain Markdown document, for the cases that preview a buffer other than
/// the one in the focused window. Its content differs from [`DOC`] purely so a failure
/// message is unambiguous about which of the two files it is describing.
const OTHER_DOC: &str = "# Other\ndelta\necho\n";

/// A document whose third line is three `é` (2 bytes each in UTF-8) followed by
/// `X`. Line 1 is a heading, line 2 is blank, line 3 is the multibyte line.
const MULTIBYTE_DOC: &str = "# T\n\néééX\n";

/// The CHARACTER column reached by three `l` motions from column 0 on
/// `MULTIBYTE_DOC`'s line 3.
const MULTIBYTE_CHAR_COL: u32 = 3;

/// The BYTE column those same three characters occupy (3 x 2 bytes). If the Lua
/// side regressed from `charcol('.')` to `col('.')` this is what would be reported,
/// so the multibyte test asserts against it explicitly.
const MULTIBYTE_BYTE_COL: u32 = 6;

/// The 1-based line of `MULTIBYTE_DOC`'s multibyte line.
const MULTIBYTE_LINE: u32 = 3;

/// How long to poll for a `markdown_cursors` condition before failing loudly.
/// The notification arrives independently of redraw flushes and nvim startup is not
/// instantaneous, so we wait well beyond the expected latency.
const CURSOR_TIMEOUT: Duration = FLUSH_TIMEOUT;

/// Gap between `read_snapshot` polls while waiting for a condition to settle.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How long to let the out-of-band notifications settle before asserting that
/// something did NOT happen (no key appeared, no tick advanced). Generous so a late
/// emit cannot sneak a false positive past a NEGATIVE assertion.
const NEGATIVE_SETTLE: Duration = Duration::from_secs(2);

/// Polls `core`'s snapshot until `probe` yields `Some`, returning that value.
/// Drains pending wakes each iteration so the wake channel never backs up, and
/// panics after [`CURSOR_TIMEOUT`] with the last observed cursor/tick/preview maps
/// so a failure is diagnosable rather than a bare timeout.
fn poll_snapshot<T>(
    core: &WolfCore,
    waiter: &FlushWaiter,
    desc: &str,
    probe: impl Fn(&Snapshot) -> Option<T>,
) -> T {
    let deadline = Instant::now() + CURSOR_TIMEOUT;
    loop {
        {
            let snap = core.read_snapshot();
            if let Some(v) = probe(&snap) {
                return v;
            }
        }
        if Instant::now() >= deadline {
            let snap = core.read_snapshot();
            panic!(
                "timed out after {CURSOR_TIMEOUT:?} waiting for {desc}; last observed: \
                 markdown_cursors={:?}, markdown_ticks={:?}, previews={:?}, \
                 active_win={:?}, win_buffers={:?}",
                snap.markdown_cursors,
                snap.markdown_ticks,
                snap.previews,
                snap.active_win,
                snap.win_buffers
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Resolves the Neovim buffer NUMBER of the buffer showing `path`, by polling the
/// per-window `win_buffers` map (fed by the `wolf_windows` notification) for an
/// entry whose canonicalized path matches.
///
/// Both sides are canonicalized: `/tmp` and `/var` are symlinks on macOS and core
/// canonicalizes buffer paths, so a raw comparison would never match.
fn wait_for_source_bufnr(core: &WolfCore, waiter: &FlushWaiter, path: &Path) -> i64 {
    let want = std::fs::canonicalize(path).expect("the opened .md must exist and canonicalize");
    poll_snapshot(
        core,
        waiter,
        "win_buffers to report the opened .md's buffer number",
        |snap| {
            snap.win_buffers
                .values()
                .find(|wb| wb.path.as_deref() == Some(want.as_path()))
                .map(|wb| wb.bufnr)
        },
    )
}

/// Polls the ACTIVE window's buffer number (via `active_win` + `win_buffers`) until
/// it satisfies `pred`, and returns it.
///
/// Preview scratch panes are EXCLUDED from `win_buffers`, so while a preview pane is
/// active this never resolves — which is exactly the property the preview-guard test
/// relies on when it waits to be back in the source pane.
fn wait_for_active_bufnr(
    core: &WolfCore,
    waiter: &FlushWaiter,
    desc: &str,
    pred: impl Fn(i64) -> bool,
) -> i64 {
    poll_snapshot(core, waiter, desc, |snap| {
        let win = snap.active_win?;
        let bufnr = snap.win_buffers.get(&win)?.bufnr;
        pred(bufnr).then_some(bufnr)
    })
}

/// Polls `markdown_cursors[bufnr]` until it exists AND satisfies `pred`, returning
/// the matching [`MarkdownCursor`].
fn wait_for_cursor(
    core: &WolfCore,
    waiter: &FlushWaiter,
    bufnr: i64,
    desc: &str,
    pred: impl Fn(MarkdownCursor) -> bool,
) -> MarkdownCursor {
    poll_snapshot(core, waiter, desc, |snap| {
        snap.markdown_cursors
            .get(&bufnr)
            .copied()
            .filter(|c| pred(*c))
    })
}

/// The current key set of `markdown_cursors`, for before/after comparisons in the
/// NEGATIVE tests (no new key may appear for a non-markdown / preview buffer).
fn cursor_keys(core: &WolfCore) -> HashSet<i64> {
    core.read_snapshot()
        .markdown_cursors
        .keys()
        .copied()
        .collect()
}

/// Types an ex command as raw keystrokes: `:` enters command-line mode, `cmd` is
/// typed literally, Enter executes it (the same mechanism `current_file.rs` uses for
/// its raw `:enew`).
fn ex(core: &WolfCore, cmd: &str) {
    core.send_input(ch(':'));
    type_str(core, cmd);
    core.send_input(key(Key::Enter));
}

/// Burns [`NEGATIVE_SETTLE`] while draining wakes, so a NEGATIVE assertion made
/// afterwards cannot be beaten by a late notification.
fn settle(waiter: &FlushWaiter) {
    let deadline = Instant::now() + NEGATIVE_SETTLE;
    while Instant::now() < deadline {
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Sends `gg0`: jump to line 1, then to column 0. Normalizes the cursor before a
/// motion sequence so the asserted line/column values are absolute, not relative to
/// wherever nvim happened to leave the cursor after the open.
fn normalize_cursor(core: &WolfCore) {
    core.send_input(ch('g'));
    core.send_input(ch('g'));
    core.send_input(ch('0'));
}

/// Opens a preview of the focused source `bufnr` in a new pane beside it, through
/// `preview_in_other(0)`, and returns once `previews` shows it and the source's window
/// is the active one again, so later keys reach the source.
fn preview_beside(core: &WolfCore, waiter: &FlushWaiter, bufnr: i64) {
    let source = core.preview_in_other(0);
    assert_eq!(
        source, bufnr,
        "preview_in_other(0) must return the focused source's bufnr {bufnr}; left is what it \
         returned, 0 meaning it refused"
    );
    poll_snapshot(
        core,
        waiter,
        &format!("previews to show a preview of source bufnr {bufnr}"),
        |snap| {
            snap.previews
                .values()
                .any(|p| p.source_bufnr == bufnr)
                .then_some(())
        },
    );
    wait_for_active_bufnr(
        core,
        waiter,
        &format!("the source bufnr {bufnr} to stay in the active window beside its preview"),
        |b| b == bufnr,
    );
}

/// Types a `:vsplit` and returns the window of the two that is not the active one.
fn split_and_other_window(core: &WolfCore, waiter: &FlushWaiter) -> i64 {
    ex(core, "vsplit");
    poll_snapshot(
        core,
        waiter,
        "two visible windows after `:vsplit`, one of them active",
        |snap| {
            let active = snap.active_win?;
            let wins: HashSet<i64> = snap
                .windows
                .values()
                .filter(|w| !w.hidden)
                .map(|w| w.win)
                .collect();
            if wins.len() < 2 || !wins.contains(&active) {
                return None;
            }
            wins.into_iter().find(|&w| w != active)
        },
    )
}

/// `markdown_cursors[bufnr]`, if any.
fn cursor_of(core: &WolfCore, bufnr: i64) -> Option<MarkdownCursor> {
    core.read_snapshot().markdown_cursors.get(&bufnr).copied()
}

/// `markdown_ticks[bufnr]`, if any.
fn tick_of(core: &WolfCore, bufnr: i64) -> Option<u64> {
    core.read_snapshot().markdown_ticks.get(&bufnr).copied()
}

/// The ground-truth contract: `line` is 1-BASED and `col` is 0-BASED.
///
/// Opens a plain multi-line `.md`, normalizes the cursor to line 1 / column 0, then
/// sends a `j` (down one hard line) and an `l` (right one character) and asserts the
/// reported pair walks `(1, 0)` -> `(2, 0)` -> `(2, 1)`.
#[test]
fn cursor_reports_one_based_line_and_zero_based_char_col() {
    let (core, waiter, file) = common::start_core_with_temp_md(DOC);
    let bufnr = wait_for_source_bufnr(&core, &waiter, file.path());
    preview_beside(&core, &waiter, bufnr);

    normalize_cursor(&core);
    let start = wait_for_cursor(
        &core,
        &waiter,
        bufnr,
        "the cursor to settle at line 1, column 0 after `gg0`",
        |c| c.line == 1 && c.col == 0,
    );
    assert_eq!(
        (start.line, start.col),
        (1, 0),
        "`gg0` must report the FIRST line as 1 (line() is 1-based) and the FIRST \
         column as 0 (charcol() - 1 is 0-based)"
    );

    // `j` moves down one hard line; the column is retained.
    core.send_input(ch('j'));
    let after_j = wait_for_cursor(
        &core,
        &waiter,
        bufnr,
        "the cursor line to advance to 2 after `j`",
        |c| c.line == 2,
    );
    assert_eq!(
        after_j.line, 2,
        "a single `j` from line 1 must report line 2 (1-based, +1 per hard line)"
    );
    assert_eq!(
        after_j.col, 0,
        "`j` retains the column, so the reported 0-based column stays 0"
    );

    // `l` moves right one CHARACTER.
    core.send_input(ch('l'));
    let after_l = wait_for_cursor(
        &core,
        &waiter,
        bufnr,
        "the cursor column to advance to 1 after `l`",
        |c| c.line == 2 && c.col == 1,
    );
    assert_eq!(
        (after_l.line, after_l.col),
        (2, 1),
        "one `l` from column 0 must report the 0-BASED column 1 (not the 1-based 2)"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A switch to a previewed buffer reports its cursor with no motion.
///
/// The premise, measured on the pinned Neovim: switching a window from a buffer at
/// line 1, column 0 to a loaded buffer whose cursor is also at line 1, column 0 fires
/// `BufEnter` and no `CursorMoved`. So the motion events alone would leave the
/// preview of the buffer switched to with no cursor until the first keystroke.
///
/// `other.md` is previewed through `preview_file` into the second window, which loads
/// it in the background, so no normal window has shown it and it has no cursor key.
/// The focused window, on the empty startup buffer at line 1, column 0, then switches
/// to it with a typed `:buffer`.
#[test]
fn a_switch_to_a_previewed_buffer_reports_its_cursor_without_motion() {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("the fresh cwd canonicalizes");
    let other: PathBuf = cwd.join("other.md");
    std::fs::write(&other, OTHER_DOC).expect("failed to write other.md");
    let (core, waiter) = common::start_core_at(cwd);

    let preview_win = split_and_other_window(&core, &waiter);
    let other_path = other
        .to_str()
        .expect("the fixture path must be valid UTF-8 to pass to preview_file");
    let other_bufnr = core.preview_file(preview_win, other_path);
    assert!(
        other_bufnr > 0,
        "preview_file({preview_win}, {other_path}) must return the source bufnr (> 0); got \
         {other_bufnr}"
    );

    settle(&waiter);
    let before = cursor_of(&core, other_bufnr);
    assert_eq!(
        before, None,
        "premise: other.md (bufnr {other_bufnr}), previewed but shown in no normal window, \
         must have no cursor before the switch; left is its markdown_cursors entry"
    );

    ex(&core, &format!("buffer {other_bufnr}"));
    let cursor = wait_for_cursor(
        &core,
        &waiter,
        other_bufnr,
        "the previewed other.md to report its cursor after a `:buffer` switch with no motion",
        |c| c.line >= 1,
    );
    assert_eq!(
        (cursor.line, cursor.col),
        (1, 0),
        "the switch must report other.md's own cursor, line 1, column 0; left is the (line, \
         col) reported"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// THE load-bearing character-column test: the reported column is a CHARACTER
/// column, never a BYTE column.
///
/// Line 3 of [`MULTIBYTE_DOC`] is `éééX`; each `é` is 2 bytes in UTF-8. Three `l`
/// motions from column 0 move three CHARACTERS, so `charcol('.') - 1` must report
/// `3`. A regression to `col('.') - 1` would report the byte column `6`, which is
/// asserted against explicitly so the failure names the bug rather than reading as a
/// vague off-by-N.
#[test]
fn multibyte_line_reports_character_column_not_byte_column() {
    let (core, waiter, file) = common::start_core_with_temp_md(MULTIBYTE_DOC);
    let bufnr = wait_for_source_bufnr(&core, &waiter, file.path());
    preview_beside(&core, &waiter, bufnr);

    // Jump to the multibyte line (`3G`), then to its first column (`0`).
    core.send_input(ch('3'));
    core.send_input(ch('G'));
    core.send_input(ch('0'));
    wait_for_cursor(
        &core,
        &waiter,
        bufnr,
        "the cursor to reach the multibyte line at column 0",
        |c| c.line == MULTIBYTE_LINE && c.col == 0,
    );

    // Three `l` motions == three CHARACTERS (nvim's `l` is character-wise).
    core.send_input(ch('l'));
    core.send_input(ch('l'));
    core.send_input(ch('l'));

    let cursor = wait_for_cursor(
        &core,
        &waiter,
        bufnr,
        "the cursor column to reach the 3rd CHARACTER of the multibyte line",
        |c| c.line == MULTIBYTE_LINE && c.col == MULTIBYTE_CHAR_COL,
    );
    assert_eq!(
        cursor.col, MULTIBYTE_CHAR_COL,
        "three `l` motions over three 2-byte `é` characters must report the CHARACTER \
         column {MULTIBYTE_CHAR_COL}"
    );
    assert_ne!(
        cursor.col, MULTIBYTE_BYTE_COL,
        "the reported column must NOT be the BYTE column {MULTIBYTE_BYTE_COL} — that \
         means the Lua side regressed from `charcol('.')` to `col('.')`, which would \
         desync the `wl-{{L}}-{{C}}` marker lookup for every non-ASCII line"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Pins `charcol()`'s past-end-of-line insert-mode semantics.
///
/// In insert mode the cursor may sit ONE PAST the last character, where
/// `charcol('.')` returns `char_len + 1`, so the reported 0-based column equals the
/// line's CHARACTER LENGTH — a column no marker can ever exist at. This is benign
/// (the scroll JS rounds the column down to a multiple of 100 and falls back to the
/// line marker), but it must be pinned rather than assumed, because a future
/// "defensive clamp to the last character" would silently change the contract.
#[test]
fn insert_mode_past_eol_reports_the_character_length_column() {
    let (core, waiter, file) = common::start_core_with_temp_md(DOC);
    let bufnr = wait_for_source_bufnr(&core, &waiter, file.path());
    preview_beside(&core, &waiter, bufnr);

    // Park on line 2 ("alpha") at column 0.
    normalize_cursor(&core);
    core.send_input(ch('j'));
    wait_for_cursor(
        &core,
        &waiter,
        bufnr,
        "the cursor to reach line 2 before entering insert mode",
        |c| c.line == 2,
    );

    // `A` appends AFTER the last character: insert mode, cursor one past EOL.
    core.send_input(ch('A'));

    let eol_col = u32::try_from(DOC_LINE_2.chars().count())
        .expect("the fixture line length must fit in a u32");
    let cursor = wait_for_cursor(
        &core,
        &waiter,
        bufnr,
        "the insert-mode cursor to report the past-EOL column",
        |c| c.line == 2 && c.col == eol_col,
    );
    assert_eq!(
        cursor.col, eol_col,
        "in insert mode past EOL `charcol('.')` returns char_len + 1, so the reported \
         0-based column must equal the line's CHARACTER length ({eol_col}) — one past \
         the last character"
    );

    core.send_input(key(Key::Esc));
    core.shutdown().expect("shutdown should be Ok");
}

/// The cursor signal is INDEPENDENT of the dirty signal: a pure normal-mode motion
/// updates `markdown_cursors` and leaves `markdown_ticks` untouched.
///
/// An edit is made first, so the tick pinned is one an edit recorded.
#[test]
fn cursor_updates_without_an_edit() {
    let (core, waiter, file) = common::start_core_with_temp_md(DOC);
    let bufnr = wait_for_source_bufnr(&core, &waiter, file.path());
    preview_beside(&core, &waiter, bufnr);

    // Edit once so `wolf_markdown_dirty` has fired and a tick is recorded.
    core.send_input(ch('i'));
    core.send_input(ch('x'));
    core.send_input(key(Key::Esc));
    poll_snapshot(
        &core,
        &waiter,
        "markdown_ticks to record a changedtick for the edited source buffer",
        |snap| snap.markdown_ticks.get(&bufnr).copied(),
    );

    // Let any trailing TextChanged emits land before baselining the tick.
    settle(&waiter);
    let tick_before = core
        .read_snapshot()
        .markdown_ticks
        .get(&bufnr)
        .copied()
        .expect("the edited source buffer must have a recorded changedtick");

    normalize_cursor(&core);
    let cursor_before = wait_for_cursor(
        &core,
        &waiter,
        bufnr,
        "the cursor to settle at line 1 before the pure motion",
        |c| c.line == 1 && c.col == 0,
    );

    // A PURE normal-mode motion: `j` fires CursorMoved but NOT TextChanged.
    core.send_input(ch('j'));
    let cursor_after = wait_for_cursor(
        &core,
        &waiter,
        bufnr,
        "the cursor to move to line 2 on a pure normal-mode motion",
        |c| c.line == 2,
    );
    assert_ne!(
        cursor_before, cursor_after,
        "a pure normal-mode motion must UPDATE markdown_cursors"
    );

    // Give a (hypothetical) spurious dirty emit every chance to land, then assert.
    settle(&waiter);
    let tick_after = core
        .read_snapshot()
        .markdown_ticks
        .get(&bufnr)
        .copied()
        .expect("the source buffer must still have a recorded changedtick");
    assert_eq!(
        tick_after, tick_before,
        "a pure normal-mode motion must NOT bump markdown_ticks — the cursor signal \
         and the dirty signal are independent, so a cursor move must never arm the \
         front-end's HTML-reload coalescer"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The filetype guard: a previewed buffer whose filetype is not `markdown` sends
/// neither a cursor nor a tick.
///
/// The source is previewed beside it, so only the filetype stands between its motions
/// and edits and the two notifications. Its filetype is set to `text`, and a motion and
/// an edit must leave both entries as they were. Setting it back to `markdown` and
/// moving must then move the cursor entry, so the entries held still because of the
/// filetype and not because nothing was sent at all.
#[test]
fn non_markdown_buffer_reports_no_cursor() {
    let (core, waiter, file) = common::start_core_with_temp_md(DOC);
    let bufnr = wait_for_source_bufnr(&core, &waiter, file.path());
    preview_beside(&core, &waiter, bufnr);
    let probe_dir = tempfile::tempdir().expect("failed to create the filetype probe dir");
    let probe = probe_dir.path().join("filetype.txt");

    normalize_cursor(&core);
    core.send_input(ch('j'));
    wait_for_cursor(
        &core,
        &waiter,
        bufnr,
        "the previewed source to report line 2 after `j`",
        |c| c.line == 2,
    );

    ex(&core, "setlocal filetype=text");
    let filetype = probe_values(&core, &["&filetype"], &probe);
    assert_eq!(
        filetype,
        vec!["text".to_string()],
        "premise: `:setlocal filetype=text` must leave the source's filetype `text`; left is \
         what &filetype read"
    );
    settle(&waiter);
    let (c0, t0) = (cursor_of(&core, bufnr), tick_of(&core, bufnr));

    core.send_input(ch('j'));
    core.send_input(ch('i'));
    core.send_input(ch('x'));
    core.send_input(key(Key::Esc));
    settle(&waiter);

    let c1 = cursor_of(&core, bufnr);
    assert_eq!(
        c1, c0,
        "a motion in the previewed source with filetype `text` must leave its cursor entry; \
         left is the entry after `j`, right the entry before it"
    );
    let t1 = tick_of(&core, bufnr);
    assert_eq!(
        t1, t0,
        "an edit in the previewed source with filetype `text` must leave its tick entry; left \
         is the entry after `ix<Esc>`, right the entry before it"
    );

    ex(&core, "setlocal filetype=markdown");
    core.send_input(ch('j'));
    let moved = wait_for_cursor(
        &core,
        &waiter,
        bufnr,
        "the cursor entry to move to line 4 once the filetype is `markdown` again",
        |c| c.line == 4,
    );
    assert_ne!(
        Some(moved),
        c0,
        "with the filetype back to `markdown`, `j` must move the cursor entry off {c0:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The `b:wolf_preview_source` guard: a PREVIEW SCRATCH buffer never becomes a
/// `markdown_cursors` key, even when its filetype IS markdown.
///
/// A typed `:vsplit` first gives the source a second window; `wolf_open_preview()`
/// then binds the preview scratch IN PLACE into the active (new split) pane,
/// leaving that PREVIEW pane current. The scratch is then deliberately made
/// `modifiable` and given `filetype=markdown`, which defeats the INCIDENTAL exclusion
/// the sibling `wolf_markdown_dirty` autocmd relies on (a scratch never runs filetype
/// detection, so its filetype is normally `""`). That leaves the EXPLICIT
/// `b:wolf_preview_source` guard as the only thing standing between the scratch's
/// cursor moves and the notification — which is exactly what this test pins.
///
/// A second leg calls the exposed `_G.wolf_emit_markdown_cursor` on the scratch
/// directly, which sends whether or not its buffer is previewed, so the explicit guard is
/// all that rejects it there too.
///
/// The final leg hops back to the source pane and moves the cursor there, proving the
/// pipeline was alive the whole time so the absence of the preview key is meaningful
/// rather than vacuous.
#[test]
fn preview_scratch_buffer_reports_no_cursor() {
    let (core, waiter, file) = common::start_core_with_temp_md(DOC);
    let source_bufnr = wait_for_source_bufnr(&core, &waiter, file.path());

    normalize_cursor(&core);

    // A second pane first (typed `:vsplit`), so the SOURCE keeps a window of its
    // own once the in-place open_preview() converts the active pane to a preview.
    ex(&core, "vsplit");
    poll_snapshot(&core, &waiter, "two live windows after :vsplit", |snap| {
        (snap.windows.len() >= 2).then_some(())
    });

    let preview_bufnr = core.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() on a markdown buffer must return the preview scratch bufnr \
         (> 0), got {preview_bufnr}"
    );
    assert_ne!(
        preview_bufnr, source_bufnr,
        "the preview scratch must be a DIFFERENT buffer from its source"
    );

    poll_snapshot(&core, &waiter, "a preview window to appear", |snap| {
        (!snap.previews.is_empty()).then_some(())
    });
    poll_snapshot(
        &core,
        &waiter,
        "the in-place-bound PREVIEW pane to become the active pane",
        |snap| snap.is_preview_active().then_some(()),
    );

    // Defeat the incidental empty-filetype exclusion so the EXPLICIT preview guard is
    // the only thing under test, and make the scratch typable so motions really move.
    ex(&core, "setlocal modifiable");
    ex(&core, "setlocal filetype=markdown");
    core.send_input(ch('i'));
    type_str(&core, "typed into the preview scratch");
    core.send_input(key(Key::Esc));
    core.send_input(ch('0'));
    core.send_input(ch('l'));
    core.send_input(ch('l'));
    core.send_input(ch('$'));

    settle(&waiter);
    // Snapshot the key set ONCE (never hold two read guards across one assert).
    let keys_in_preview = cursor_keys(&core);
    assert!(
        !keys_in_preview.contains(&preview_bufnr),
        "the PREVIEW SCRATCH buffer (bufnr {preview_bufnr}) must never become a \
         markdown_cursors key — only SOURCE buffers are keys, so the `wl-{{L}}-{{C}}` \
         anchor a preview scrolls to always describes its own source; keys were \
         {keys_in_preview:?}"
    );

    // The exposed emit is ungated, so only its explicit scratch guard keeps the scratch out.
    ex(
        &core,
        "lua _G.wolf_emit_markdown_cursor(vim.api.nvim_get_current_buf())",
    );
    settle(&waiter);
    let keys_after_emit = cursor_keys(&core);
    assert!(
        !keys_after_emit.contains(&preview_bufnr),
        "`_G.wolf_emit_markdown_cursor` called on the current, modifiable, markdown PREVIEW \
         SCRATCH (bufnr {preview_bufnr}) must not make it a markdown_cursors key; keys were \
         {keys_after_emit:?}"
    );

    // Hop back to the SOURCE pane and move: proves the cursor pipeline is still live,
    // so the absence above is a real guard and not a dead notification channel.
    ex(&core, "wincmd w");
    wait_for_active_bufnr(
        &core,
        &waiter,
        "the SOURCE pane to become active again after `:wincmd w`",
        |b| b == source_bufnr,
    );
    core.send_input(ch('j'));
    wait_for_cursor(
        &core,
        &waiter,
        source_bufnr,
        "the SOURCE buffer's cursor to move again after returning to its pane",
        |c| c.line == 2,
    );

    let keys_after_return = cursor_keys(&core);
    assert!(
        !keys_after_return.contains(&preview_bufnr),
        "the preview scratch must STILL not be a markdown_cursors key after the \
         source's cursor started moving again; keys were {keys_after_return:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The `win_gettype()` guard: a previewed markdown buffer loaded in the BACKGROUND —
/// with no normal window of its own — must never become a `markdown_cursors` key.
///
/// **The measured premise this pins:** `vim.fn.bufload()` of a previewed, unloaded
/// source fires `BufEnter` **and** `BufWinEnter` for it inside nvim's synthetic
/// **autocmd window**, where both `win_gettype()` and `win_gettype(<its id>)` read
/// `autocmd`. That window shows the buffer, the buffer is a loaded markdown file and no
/// preview scratch, and a preview shows it, so every other guard passes there. Only
/// `win_gettype() ~= ""` rejects it: a NORMAL window is the only kind that carries a
/// real cursor. Without it the source would report the autocmd window's fabricated
/// `(1, 0)` instead of the `line == 0` "cursor unknown" sentinel the front-end relies on
/// to leave a freshly bound preview's scroll position alone.
///
/// The source `other.md` is previewed into the second window with `preview_buffer`,
/// then unloaded with `:bunload` and loaded again with a typed `bufload`.
///
/// **Why the negative assertion is not vacuous:**
///  * `markdown_cursors` is UPSERT-ONLY, so ONE read taken after [`settle`] means "no
///    key EVER appeared", not merely "none is present at this instant".
///  * The buffer is finally shown in the focused window with `:buffer` and MUST then
///    report a cursor, which proves the guard rejected the synthetic autocmd WINDOW, not
///    this buffer or this file.
#[test]
fn background_bufload_of_a_markdown_file_reports_no_cursor() {
    let (core, waiter, file) = common::start_core_with_temp_md(DOC);
    let source_bufnr = wait_for_source_bufnr(&core, &waiter, file.path());
    let probe_dir = tempfile::tempdir().expect("failed to create the buffer probe dir");
    let probe = probe_dir.path().join("buffer.txt");

    // A second, real markdown file on disk. Kept alive for the test's duration.
    let other = common::temp_md(OTHER_DOC);
    let other_path = other
        .path()
        .to_str()
        .expect("the temp .md path must be valid UTF-8 to type as an ex command")
        .to_owned();

    ex(&core, &format!("badd {other_path}"));
    let other_bufnr: i64 = probe_values(&core, &[&format!("bufnr('{other_path}')")], &probe)[0]
        .parse()
        .expect("bufnr() reads an integer");
    assert!(
        other_bufnr > 0 && other_bufnr != source_bufnr,
        "premise: `:badd` must add other.md as a buffer of its own; bufnr() read \
         {other_bufnr}, and the focused source is {source_bufnr}"
    );

    let preview_win = split_and_other_window(&core, &waiter);
    let previewed = core.preview_buffer(preview_win, other_bufnr);
    assert_eq!(
        previewed, other_bufnr,
        "preview_buffer({preview_win}, {other_bufnr}) must return the source bufnr; left is \
         what it returned, 0 meaning it refused"
    );

    ex(&core, &format!("bunload {other_bufnr}"));
    let loaded = probe_values(&core, &[&format!("bufloaded({other_bufnr})")], &probe);
    assert_eq!(
        loaded,
        vec!["0".to_string()],
        "premise: `:bunload` must unload the previewed other.md (bufnr {other_bufnr}); left is \
         what bufloaded() read"
    );
    settle(&waiter);
    let before = cursor_of(&core, other_bufnr);
    assert_eq!(
        before, None,
        "premise: the previewed other.md (bufnr {other_bufnr}) has never been in a normal \
         window, so it must have no cursor before the bufload; left is its markdown_cursors \
         entry"
    );

    ex(&core, &format!("call bufload({other_bufnr})"));
    settle(&waiter);
    let keys_after = cursor_keys(&core);
    assert!(
        !keys_after.contains(&other_bufnr),
        "a BACKGROUND bufload of the previewed other.md (bufnr {other_bufnr}) must add no \
         markdown_cursors key; it reads {:?}, and the keys were {keys_after:?}",
        cursor_of(&core, other_bufnr)
    );

    ex(&core, &format!("buffer {other_bufnr}"));
    let other_cursor = wait_for_cursor(
        &core,
        &waiter,
        other_bufnr,
        "the previewed other.md to report a cursor once the focused NORMAL window shows it",
        |c| c.line >= 1,
    );
    assert!(
        other_cursor.line >= 1,
        "the same buffer MUST report a real 1-based line once a normal window shows it; got \
         {other_cursor:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `markdown_cursors` and `markdown_ticks` are keyed by the SAME SOURCE buffer
/// number, and that number is `PreviewInfo::source_bufnr` — the three-way join the
/// FFI's `previews()` accessor pair depends on.
///
/// Every buffer that reports a TICK must also report a CURSOR under the identical
/// key, so the key relation asserted is a SUBSET.
#[test]
fn cursor_and_tick_share_the_source_bufnr_key() {
    let (core, waiter, file) = common::start_core_with_temp_md(DOC);
    let source_bufnr = wait_for_source_bufnr(&core, &waiter, file.path());
    preview_beside(&core, &waiter, source_bufnr);

    // Fire wolf_markdown_dirty (the tick) and wolf_markdown_cursor (the position).
    core.send_input(ch('i'));
    core.send_input(ch('x'));
    core.send_input(key(Key::Esc));
    poll_snapshot(
        &core,
        &waiter,
        "markdown_ticks to record a changedtick for the edited source buffer",
        |snap| snap.markdown_ticks.get(&source_bufnr).copied(),
    );
    wait_for_cursor(
        &core,
        &waiter,
        source_bufnr,
        "markdown_cursors to record a position for the edited source buffer",
        |c| c.line >= 1,
    );

    // Open the preview in place so `previews` carries the same source bufnr as both maps; the maps
    // are upsert-only, so losing the source's window does not disturb the keys.
    let preview_bufnr = core.open_preview();
    assert!(
        preview_bufnr > 0,
        "open_preview() must return the preview scratch bufnr, got {preview_bufnr}"
    );
    let preview_source_bufnrs = poll_snapshot(
        &core,
        &waiter,
        "a preview window carrying its source bufnr to appear",
        |snap| {
            let bufnrs: Vec<i64> = snap.previews.values().map(|p| p.source_bufnr).collect();
            (!bufnrs.is_empty()).then_some(bufnrs)
        },
    );
    assert!(
        preview_source_bufnrs.contains(&source_bufnr),
        "PreviewInfo::source_bufnr must be the SOURCE buffer's number ({source_bufnr}); \
         got {preview_source_bufnrs:?}"
    );

    // Copy both key sets out under ONE read guard, then assert on the copies.
    let (tick_key_set, cursor_key_set): (HashSet<i64>, HashSet<i64>) = {
        let snap = core.read_snapshot();
        (
            snap.markdown_ticks.keys().copied().collect(),
            snap.markdown_cursors.keys().copied().collect(),
        )
    };
    assert!(
        tick_key_set.contains(&source_bufnr),
        "markdown_ticks must be keyed by the SOURCE bufnr {source_bufnr}; keys were \
         {tick_key_set:?}"
    );
    assert!(
        cursor_key_set.contains(&source_bufnr),
        "markdown_cursors must be keyed by the SAME SOURCE bufnr {source_bufnr} so the \
         FFI `previews()` join can hand each preview window its source's cursor; keys \
         were {cursor_key_set:?}"
    );
    assert!(
        tick_key_set.is_subset(&cursor_key_set),
        "every buffer that reports a TICK must report a CURSOR under the IDENTICAL key \
         (both maps are keyed by the SOURCE bufnr); tick keys {tick_key_set:?} are not \
         a subset of cursor keys {cursor_key_set:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The gate: typing in a Markdown buffer that no preview and no edit-in-place window shows
/// sends neither a cursor nor a tick, and once a preview shows it, the same typing sends both.
/// The case syncs no pane, so no window edits in place; `edit_in_place_page.rs` covers one.
///
/// It counts what Neovim sends rather than what the snapshot holds, since a notification
/// that repeats a published value leaves the snapshot as it was.
#[test]
fn typing_sends_no_cursor_or_dirty_until_a_preview_shows_the_buffer() {
    let (core, waiter, file) = common::start_core_with_temp_md(DOC);
    let bufnr = wait_for_source_bufnr(&core, &waiter, file.path());
    let probe_dir = tempfile::tempdir().expect("failed to create the count probe dir");
    let probe = probe_dir.path().join("count.txt");

    count_notifications(&core);
    for event in [ch('j'), ch('l'), ch('i'), ch('x'), key(Key::Esc)] {
        core.send_input(event);
    }
    settle(&waiter);
    let cursors = notification_count(&core, "wolf_markdown_cursor", &probe);
    let dirties = notification_count(&core, "wolf_markdown_dirty", &probe);
    assert_eq!(
        cursors, 0,
        "`jlix<Esc>` in a Markdown buffer no preview shows must send no wolf_markdown_cursor; \
         left is how many Neovim sent, with {dirties} wolf_markdown_dirty"
    );
    assert_eq!(
        dirties, 0,
        "`jlix<Esc>` in a Markdown buffer no preview shows must send no wolf_markdown_dirty; \
         left is how many Neovim sent"
    );

    preview_beside(&core, &waiter, bufnr);
    count_notifications(&core);
    for event in [ch('j'), ch('i'), ch('x'), key(Key::Esc)] {
        core.send_input(event);
    }
    settle(&waiter);
    let cursors = notification_count(&core, "wolf_markdown_cursor", &probe);
    let dirties = notification_count(&core, "wolf_markdown_dirty", &probe);
    assert!(
        cursors >= 1,
        "`jix<Esc>` in a Markdown buffer a preview shows must send wolf_markdown_cursor; Neovim \
         sent {cursors}, with {dirties} wolf_markdown_dirty"
    );
    assert!(
        dirties >= 1,
        "`jix<Esc>` in a Markdown buffer a preview shows must send wolf_markdown_dirty; Neovim \
         sent {dirties}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Opening a preview of a buffer that sent nothing while unpreviewed sends its tick and
/// cursor at once, with no key after the preview opens, so the preview starts current.
///
/// The source is moved and edited while no preview shows it, so neither entry exists. The
/// preview is then bound into the other window of a split, leaving the source in the
/// focused one, whose cursor is the one that must arrive.
#[test]
fn opening_a_preview_sends_the_source_tick_and_cursor_at_once() {
    let (core, waiter, file) = common::start_core_with_temp_md(DOC);
    let bufnr = wait_for_source_bufnr(&core, &waiter, file.path());
    let probe_dir = tempfile::tempdir().expect("failed to create the tick probe dir");
    let probe = probe_dir.path().join("tick.txt");

    normalize_cursor(&core);
    for event in [ch('j'), ch('l'), ch('x')] {
        core.send_input(event);
    }
    let tick_expr = format!("getbufvar({bufnr}, 'changedtick')");
    let changedtick: u64 = probe_values(&core, &[&tick_expr], &probe)[0]
        .parse()
        .expect("changedtick reads an integer");
    settle(&waiter);
    let (cursor0, tick0) = (cursor_of(&core, bufnr), tick_of(&core, bufnr));
    assert_eq!(
        (cursor0, tick0),
        (None, None),
        "premise: the unpreviewed source (bufnr {bufnr}) must have no cursor and no tick \
         before its preview opens; left is its (markdown_cursors, markdown_ticks) entries"
    );

    let preview_win = split_and_other_window(&core, &waiter);
    let source = core.preview_buffer(preview_win, bufnr);
    assert_eq!(
        source, bufnr,
        "preview_buffer({preview_win}, {bufnr}) must return the source bufnr; left is what it \
         returned, 0 meaning it refused"
    );

    let tick = poll_snapshot(
        &core,
        &waiter,
        &format!("markdown_ticks[{bufnr}] to reach the source's changedtick {changedtick}"),
        |snap| {
            snap.markdown_ticks
                .get(&bufnr)
                .copied()
                .filter(|&t| t == changedtick)
        },
    );
    assert_eq!(
        tick, changedtick,
        "the preview's opening must send the source's current changedtick; left is the tick \
         published"
    );
    let cursor = wait_for_cursor(
        &core,
        &waiter,
        bufnr,
        "the source's cursor, line 2, column 1, to arrive with no key after the preview opened",
        |c| c.line == 2 && c.col == 1,
    );
    assert_eq!(
        (cursor.line, cursor.col),
        (2, 1),
        "the preview's opening must send the cursor of the normal window showing the source; \
         left is the (line, col) published"
    );

    core.shutdown().expect("shutdown should be Ok");
}
