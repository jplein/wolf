//! Integration tests of what core decides of a preview's scroll, against a real, hermetic Neovim:
//! the scroll a pane's history records with a preview entry, which `history_preview_scroll`
//! answers on arrival, and the editor cursor a preview follows, which
//! `Snapshot::followed_cursor` answers.
//!
//! Every scroll a test expects is one it reported itself through `set_preview_scroll`, and every
//! cursor line one it moved to with an Ex line number.
//!
//! ## Premises about the components
//!
//! - A report counts for the preview the pane's history has as its current entry, and the fold
//!   publishes a preview before the history pushes its entry. So a test waits for the
//!   `Preview: <name>` row to be current before it reports a scroll for a preview it just
//!   opened. After a history move it does not wait, since the pump moves the history's cursor
//!   before it asks Neovim to move the window.
//! - `<C-o>` in a window that showed a preview scratch before an `:e` returns that window to the
//!   scratch: Neovim's jumplist holds the scratch, as a probe on plain Neovim measured.
//!   [`back_into_a_preview_by_c_o_takes_its_earlier_scroll`] measures it under Wolf's runtime.
//! - Switching an editor window off a previewed source leaves the source's last cursor in
//!   `markdown_cursors`. [`a_preview_follows_the_cursor_only_while_an_editor_shows_its_source`]
//!   asserts it before the assertion that rests on it.

mod common;

use std::path::PathBuf;

use common::{active_window, ctrl, ex_command, poll_until, start_core_at, FlushWaiter};
use wolf_core::{Key, MarkdownCursor, WolfCore};

/// The Markdown fixture every case previews: a heading and more lines than any line a case moves
/// the cursor to, so no Ex line number is clamped.
const DOC: &str = "# Scroll\none\ntwo\nthree\nfour\nfive\nsix\n";

/// The scroll reported for `a.md`'s preview.
const A_SCROLL: f64 = 0.25;

/// The scroll reported for `b.md`'s preview, apart from [`A_SCROLL`] so one carried to the other
/// entry reads differently.
const B_SCROLL: f64 = 0.75;

/// Starts a core in a fresh cwd holding `a.md` and `b.md`, and returns it with the canonical cwd.
fn start_with_two_docs() -> (WolfCore, FlushWaiter, PathBuf) {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("the fresh cwd canonicalizes");
    for name in ["a.md", "b.md"] {
        std::fs::write(cwd.join(name), DOC)
            .unwrap_or_else(|e| panic!("failed to write {name}: {e}"));
    }
    let (core, waiter) = start_core_at(cwd.clone());
    (core, waiter, cwd)
}

/// The display of window `win`'s checkmarked history row, or `None`.
fn current_row(core: &WolfCore, win: i64) -> Option<String> {
    core.history_entries(win)
        .into_iter()
        .find(|row| row.is_current)
        .map(|row| row.display)
}

/// Polls until window `win`'s checkmarked history row reads `display`.
fn wait_for_current_row(core: &WolfCore, waiter: &FlushWaiter, win: i64, display: &str) {
    poll_until(
        waiter,
        &format!("window {win}'s current history row to read {display:?}"),
        || current_row(core, win),
        |row| row.as_deref() == Some(display),
    );
}

/// Polls until window `win` shows a preview whose source path ends with `name`, and returns that
/// source path. `why` says what a timeout means.
fn wait_for_preview_of(
    core: &WolfCore,
    waiter: &FlushWaiter,
    win: i64,
    name: &str,
    why: &str,
) -> PathBuf {
    poll_until(
        waiter,
        &format!("window {win} to show a preview of {name}; {why}"),
        || {
            core.read_snapshot()
                .previews
                .get(&win)
                .map(|p| p.source_path.clone())
        },
        |source| source.as_deref().is_some_and(|s| s.ends_with(name)),
    )
    .expect("poll_until returned only once the preview was there")
}

/// T8: a preview entry keeps the scroll its page last reported, across Back and Forward, and
/// nothing is recorded while the pane stays on it.
#[test]
fn a_preview_entry_keeps_its_scroll_across_back_and_forward() {
    let (core, waiter, cwd) = start_with_two_docs();
    let win = active_window(&core, &waiter);

    ex_command(&core, "e a.md");
    poll_until(
        &waiter,
        "the window to show a.md",
        || common::window_file(&core, win),
        |file| file.as_deref().is_some_and(|f| f.ends_with("a.md")),
    );
    let preview_bufnr = core.open_preview();
    assert!(
        preview_bufnr > 0,
        "premise: open_preview() on a.md returns a preview bufnr, got {preview_bufnr}"
    );
    let a_src = wait_for_preview_of(&core, &waiter, win, "a.md", "the in-place preview opened");
    wait_for_current_row(&core, &waiter, win, "Preview: a.md");

    core.set_preview_scroll(win, A_SCROLL);
    assert_eq!(
        core.history_preview_scroll(win, &a_src),
        None,
        "while the pane stays on Preview(a), its entry reads a recorded scroll of {:?} after a \
         report of {A_SCROLL}; want None, since an entry takes its scroll only when the pane \
         leaves it. A value means a report is recorded into the current entry at once, so an \
         arrival could restore the scroll the previous page reported",
        core.history_preview_scroll(win, &a_src)
    );

    let b_abs = cwd.join("b.md").to_string_lossy().into_owned();
    let b_bufnr = core.preview_file(win, &b_abs);
    assert!(
        b_bufnr > 0,
        "premise: preview_file(win, <abs b.md>) returns b.md's bufnr, got {b_bufnr}"
    );
    let b_src = wait_for_preview_of(&core, &waiter, win, "b.md", "preview_file repointed it");
    wait_for_current_row(&core, &waiter, win, "Preview: b.md");
    core.set_preview_scroll(win, B_SCROLL);

    core.history_back(win);
    wait_for_preview_of(&core, &waiter, win, "a.md", "Back returned to Preview(a)");
    assert_eq!(
        core.history_preview_scroll(win, &a_src),
        Some(A_SCROLL),
        "after Back, Preview(a) reads a recorded scroll of {:?}; want {A_SCROLL}, its page's \
         last report before preview_file left it. None means the report never reached the \
         history, or leaving the entry recorded nothing; {B_SCROLL} means b's report was \
         recorded with a's entry",
        core.history_preview_scroll(win, &a_src)
    );

    core.history_forward(win);
    wait_for_preview_of(
        &core,
        &waiter,
        win,
        "b.md",
        "Forward returned to Preview(b)",
    );
    assert_eq!(
        core.history_preview_scroll(win, &b_src),
        Some(B_SCROLL),
        "after Forward, Preview(b) reads a recorded scroll of {:?}; want {B_SCROLL}, its page's \
         last report before Back left it. None means a history move records nothing with the \
         entry it leaves",
        core.history_preview_scroll(win, &b_src)
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// T9: Neovim's own `<C-o>` back into a preview, which core records as a new navigation, finds
/// the scroll the earlier entry of that preview recorded.
#[test]
fn back_into_a_preview_by_c_o_takes_its_earlier_scroll() {
    let (core, waiter, _cwd) = start_with_two_docs();
    let win = active_window(&core, &waiter);

    ex_command(&core, "e a.md");
    poll_until(
        &waiter,
        "the window to show a.md",
        || common::window_file(&core, win),
        |file| file.as_deref().is_some_and(|f| f.ends_with("a.md")),
    );
    let preview_bufnr = core.open_preview();
    assert!(
        preview_bufnr > 0,
        "premise: open_preview() on a.md returns a preview bufnr, got {preview_bufnr}"
    );
    let a_src = wait_for_preview_of(&core, &waiter, win, "a.md", "the in-place preview opened");
    wait_for_current_row(&core, &waiter, win, "Preview: a.md");
    core.set_preview_scroll(win, A_SCROLL);

    ex_command(&core, "e b.md");
    poll_until(
        &waiter,
        "the preview window to show b.md in an editor after `:e b.md`",
        || {
            core.read_snapshot()
                .win_buffers
                .get(&win)
                .and_then(|w| w.path.clone())
        },
        |path| path.as_deref().is_some_and(|p| p.ends_with("b.md")),
    );

    core.send_input(ctrl(Key::Char('o')));
    wait_for_preview_of(
        &core,
        &waiter,
        win,
        "a.md",
        "premise: `<C-o>` returns the window to the preview scratch it showed before `:e b.md`, \
         as Neovim's jumplist does on plain Neovim. A timeout means Wolf's runtime jumps \
         elsewhere, and this case cannot say anything about the scroll",
    );
    poll_until(
        &waiter,
        &format!(
            "Preview(a), reached by `<C-o>`, to read the recorded scroll {A_SCROLL} reported \
             before `:e b.md` left it. None means a pushed preview takes no scroll from an \
             earlier entry of it, so `<C-o>` back into a preview starts at the top"
        ),
        || core.history_preview_scroll(win, &a_src),
        |scroll| *scroll == Some(A_SCROLL),
    );
    assert!(
        !core.history_can_forward(win),
        "after `<C-o>`, the pane can go Forward, so core recorded the `<C-o>` as a history move \
         rather than a new navigation; this case's premise does not hold, and its scroll came \
         from the entry Back moved to"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A window that shows buffer `bufnr` in an editor, if any.
fn editor_showing(core: &WolfCore, bufnr: i64) -> Option<i64> {
    core.read_snapshot()
        .win_buffers
        .iter()
        .find(|(_, w)| w.bufnr == bufnr)
        .map(|(&win, _)| win)
}

/// T10: a preview follows its source's editor cursor while an editor pane shows the source, and
/// reads the cursor-unknown sentinel, so keeps its own scroll, while none does.
#[test]
fn a_preview_follows_the_cursor_only_while_an_editor_shows_its_source() {
    let (core, waiter, _cwd) = start_with_two_docs();
    let editor = active_window(&core, &waiter);

    ex_command(&core, "e a.md");
    poll_until(
        &waiter,
        "the editor to show a.md",
        || common::window_file(&core, editor),
        |file| file.as_deref().is_some_and(|f| f.ends_with("a.md")),
    );
    let source = core.preview_in_other(0);
    assert!(
        source > 0,
        "premise: preview_in_other(0) from a.md returns its bufnr, got {source}"
    );
    let a_buf = poll_until(
        &waiter,
        "a preview of a.md to open beside the editor",
        || {
            core.read_snapshot()
                .previews
                .values()
                .find(|p| p.source_path.ends_with("a.md"))
                .map(|p| p.source_bufnr)
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the preview was there");
    poll_until(
        &waiter,
        "premise: the focus to stay in the editor beside the new preview",
        || core.read_snapshot().active_win,
        |active| *active == Some(editor),
    );

    ex_command(&core, "3");
    poll_until(
        &waiter,
        "followed_cursor(a) to read line 3 while the editor shows a.md. Line 0 means the \
         preview does not follow the cursor of an editor pane that shows its source",
        || core.read_snapshot().followed_cursor(a_buf),
        |cursor| cursor.line == 3,
    );

    ex_command(&core, "e b.md");
    poll_until(
        &waiter,
        "no editor window to show a.md after `:e b.md`",
        || editor_showing(&core, a_buf),
        Option::is_none,
    );
    let (raw, followed) = {
        let snap = core.read_snapshot();
        (
            snap.markdown_cursors.get(&a_buf).copied(),
            snap.followed_cursor(a_buf),
        )
    };
    assert_eq!(
        raw.map(|c| c.line),
        Some(3),
        "premise: markdown_cursors keeps a.md's last cursor once no editor shows it, read \
         {raw:?}; want line 3. Without it the assertion below could pass on the raw map alone"
    );
    assert_eq!(
        followed,
        MarkdownCursor::default(),
        "followed_cursor(a) reads {followed:?} while no editor shows a.md and markdown_cursors \
         holds {raw:?}; want the cursor-unknown default. Line 3 means a preview whose source no \
         editor shows still follows that source's last cursor"
    );

    ex_command(&core, "e a.md");
    ex_command(&core, "4");
    poll_until(
        &waiter,
        "followed_cursor(a) to read line 4 once the editor shows a.md again. Line 0 means \
         the preview stops following for good once no editor showed its source",
        || core.read_snapshot().followed_cursor(a_buf),
        |cursor| cursor.line == 4,
    );

    core.shutdown().expect("shutdown should be Ok");
}
