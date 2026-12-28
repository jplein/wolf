//! Real-Neovim tests of a preview's pager keys (specs/preview-navigation.md#the-keys): the
//! running counts and the follow `init.lua` reports for a preview's window, which core keeps in
//! `Snapshot.pagers` (specs/preview-navigation.md#the-running-counts); `H`, `M` and `L` against
//! the view the window holds (specs/preview-navigation.md#h-m-and-l); the view of a preview's
//! page moving the window's cursor onto its first block only when the cursor has left it
//! (specs/preview-navigation.md#the-view); and the keys of every other window, a user's own
//! mapping and a scratch made again keeping their meaning.
//!
//! Each case writes [`doc_text`] as `doc.md`, edits it in the first pane, previews it in another
//! pane with `preview_in_other(0)`, waits for the scratch to hold its page's text and makes the
//! preview the active pane ([`paged`]). It reads the window's entry from
//! `read_snapshot().pagers`, polling, since `wolf_pager` arrives out of band, and settles for
//! [`NEGATIVE_SETTLE`] before an entry it compares whole, so a report a key starts later would
//! show. It reads Neovim through `probe_values`. A case sends a view as a front-end forwards a
//! page's answer, built by hand from the units of the source's body ([`Paged::view_of`]): every
//! paragraph of the document is one line of the scratch whose text starts at its unit's offset
//! 0, so an offset into a paragraph's unit is a column of its line.
//!
//! Every case writes the edit-in-place setting off, so that the source's window shows its plain
//! grid with Neovim's own keys, and holds [`hold_setting`]'s lock for its whole run.
//!
//! ## Premises about Neovim
//!
//! - From the first line of a buffer that runs on past its window by more than `&scroll` lines,
//!   Neovim's own `<C-d>` moves the cursor down `&scroll` lines, with `scrolloff` at the `0` Wolf's
//!   runtime leaves it at (PN9; `edit_in_place_scroll.rs`'s P1 measures `scrolloff`).
//! - `}` moves the cursor to the next empty line, here the code block's (PN3).
//! - `<C-o>` returns to the position the last jump left, `m'` making one (PN5).
//!
//! PN1, PN3 and PN6 hold for any client and run as `<name>` on a `WolfCore` in process and as
//! `<name>_through_server` on a `SessionClient`. The others drive Neovim's modes, mappings and
//! buffers through typed lines, which a client relays unchanged, so they run in process alone.
//!
//! | ID | Test |
//! | --- | --- |
//! | PN1 | [`each_scroll_key_raises_its_count`], [`each_scroll_key_raises_its_count_through_server`] |
//! | PN2 | [`an_alignment_names_its_side_and_clears_the_counts`] |
//! | PN3 | [`a_cursor_move_counts_one_follow`], [`a_cursor_move_counts_one_follow_through_server`] |
//! | PN4 | [`keys_in_one_input_each_run_once`] |
//! | PN5 | [`h_m_and_l_pick_the_lines_of_the_held_view`] |
//! | PN6 | [`a_view_that_leaves_the_cursor_out_moves_it_to_its_first_block`], [`a_view_that_leaves_the_cursor_out_moves_it_to_its_first_block_through_server`] |
//! | PN7 | [`a_view_that_holds_the_cursor_moves_none`] |
//! | PN8 | [`a_view_moves_no_cursor_in_a_selection`] |
//! | PN9 | [`another_windows_keys_are_neovims_own`] |
//! | PN10 | [`a_users_global_mapping_keeps_its_meaning_in_a_scratch`] |
//! | PN11 | [`a_scratch_made_again_takes_the_keys_again`] |

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;

use common::{
    ch, ctrl, edit_in, ex_command, first_pane, focus_pane_now, hold_setting, key, pane_window,
    poll_layout, poll_synced, poll_until, probe_values, set_setting, settle_for, start_panes,
    start_served_panes, window_bufnr, FlushWaiter, Panes,
};
use wolf_core::markdown::render_body_with_projection;
use wolf_core::{CoreApi, InputEvent, Key, Pager, PagerScroll, PaneId, RowAt};

/// The name every case's document is written under.
const DOC: &str = "doc.md";

/// The one-line paragraphs the document opens with, the scratch's lines 1 to this.
const PARAGRAPHS: u32 = 40;

/// The scratch's line of the code block's empty line, its only empty line.
const CODE_EMPTY: u32 = PARAGRAPHS + 3;

/// The scratch's last line, the closing paragraph's.
const LAST_LINE: u32 = PARAGRAPHS + 5;

/// The column PN2 puts the cursor at before its counted `zt`.
const COLUMN: u32 = 3;

/// How long a report that must not come is given to come anyway. Widen it if a case flakes.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The text of paragraph `k`, the scratch's line `k`.
fn paragraph(k: u32) -> String {
    format!("Paragraph {k:02} of the pager document.")
}

/// The document: [`PARAGRAPHS`] one-line paragraphs, a fenced code block with an indented line
/// and an empty line, then a closing paragraph.
fn doc_text() -> String {
    let mut text: String = (1..=PARAGRAPHS)
        .map(|k| format!("{}\n\n", paragraph(k)))
        .collect();
    text.push_str("```\nfn main() {\n    let x = 1;\n\n}\n```\n\nThe closing paragraph.\n");
    text
}

/// The lines [`doc_text`]'s scratch holds, as the module's constants name them.
fn scratch_lines() -> Vec<String> {
    let mut lines: Vec<String> = (1..=PARAGRAPHS).map(paragraph).collect();
    lines.extend(
        [
            "fn main() {",
            "    let x = 1;",
            "",
            "}",
            "The closing paragraph.",
        ]
        .map(String::from),
    );
    lines
}

/// The key events `spec` types: each character as itself, and `<Down>`, `<Up>`, `<PageDown>`,
/// `<PageUp>`, `<Esc>` and `<C-x>` as those keys.
fn typed(spec: &str) -> Vec<InputEvent> {
    let mut events = Vec::new();
    let mut rest = spec;
    while let Some(c) = rest.chars().next() {
        if c != '<' {
            events.push(ch(c));
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let end = rest
            .find('>')
            .unwrap_or_else(|| panic!("typed: {spec:?} opens a key it does not close"));
        let (token, after) = rest.split_at(end + 1);
        let ctrl_char = token
            .strip_prefix("<C-")
            .and_then(|t| t.strip_suffix('>'))
            .filter(|t| t.chars().count() == 1)
            .and_then(|t| t.chars().next());
        events.push(match (token, ctrl_char) {
            ("<Down>", _) => key(Key::Down),
            ("<Up>", _) => key(Key::Up),
            ("<PageDown>", _) => key(Key::PageDown),
            ("<PageUp>", _) => key(Key::PageUp),
            ("<Esc>", _) => key(Key::Esc),
            (_, Some(c)) => ctrl(Key::Char(c)),
            _ => panic!("typed: {spec:?} names no key typed knows, {token:?}"),
        });
        rest = after;
    }
    events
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

/// Polls until a preview window of `src` shows and a pane is bound to it, and returns both.
/// `what` names the moment.
fn wait_preview<C: CoreApi>(core: &C, waiter: &FlushWaiter, src: i64, what: &str) -> (i64, PaneId) {
    let win = poll_synced(
        core,
        waiter,
        &format!("premise: a preview window showing source buffer {src} {what}"),
        |c| {
            c.read_snapshot()
                .previews
                .iter()
                .find(|(_, p)| p.source_bufnr == src)
                .map(|(win, _)| *win)
        },
        Option::is_some,
    )
    .expect("poll_synced returned only once a preview showed the source");
    let layout = poll_layout(
        core,
        waiter,
        &format!("premise: a pane bound to the preview's window {win} {what}"),
        |l| {
            l.leaves()
                .iter()
                .any(|&id| l.pane(id).is_some_and(|p| p.win == win))
        },
    );
    let pane = layout
        .leaves()
        .into_iter()
        .find(|&id| layout.pane(id).is_some_and(|p| p.win == win))
        .expect("poll_layout returned only once a pane was bound to the preview's window");
    (win, pane)
}

/// Polls until the scratch of `src` holds [`scratch_lines`]. `what` names the moment.
fn wait_text<C: CoreApi>(core: &C, waiter: &FlushWaiter, src: i64, probe: &Path, what: &str) {
    let scratch = scratch_of(core, src, probe);
    let want = scratch_lines();
    poll_until(
        waiter,
        &format!(
            "premise: scratch {scratch} of source buffer {src}, {what}, to hold the document's \
             page text {want:?}; the last observation is its lines"
        ),
        || lines_of(core, scratch, probe),
        |lines| *lines == want,
    );
}

/// A core previewing `doc.md` in another pane, the preview the active pane.
struct Paged<C> {
    core: C,
    waiter: FlushWaiter,
    /// The probe file `probe_values` writes.
    probe: PathBuf,
    /// The source's buffer number.
    src: i64,
    /// The source's pane.
    source_pane: PaneId,
    /// The preview's window.
    win: i64,
}

/// Starts a core by `start`, edits [`doc_text`] as `doc.md` in its first pane, types each of
/// `before` as an Ex line, previews the document in another pane, waits for its scratch to hold
/// the page's text, and makes the preview the active pane.
fn paged<C: CoreApi>(start: fn() -> Panes<C>, before: &[&str]) -> Paged<C> {
    let text = doc_text();
    assert_eq!(
        render_body_with_projection(&text, &[]).text.lines,
        scratch_lines(),
        "premise: the document's page text is the lines the module's constants name"
    );
    let (core, waiter, cwd, layout) = start();
    std::fs::write(cwd.join(DOC), &text).expect("failed to write doc.md");
    let probe = cwd.join("probe.txt");
    let source_pane = first_pane(&layout);
    let source_win = pane_window(&layout, source_pane);
    edit_in(&core, &waiter, source_win, DOC);
    let src =
        window_bufnr(&core, source_win).expect("edit_in returned only once the window showed it");
    for line in before {
        ex_command(&core, line);
    }
    let previewed = core.preview_in_other(0);
    assert_eq!(
        previewed, src,
        "premise: Preview in Another Pane from window {source_win} previews its buffer {src}; \
         left is what preview_in_other answered, 0 for none"
    );
    let (win, pane) = wait_preview(&core, &waiter, src, "after Preview in Another Pane");
    wait_text(&core, &waiter, src, &probe, "once previewed");
    focus_pane_now(&core, &waiter, pane);
    Paged {
        core,
        waiter,
        probe,
        src,
        source_pane,
        win,
    }
}

impl<C: CoreApi> Paged<C> {
    /// Window `win`'s pager entry, `None` for none.
    fn entry_of(&self, win: i64) -> Option<Pager> {
        self.core.read_snapshot().pagers.get(&win).copied()
    }

    /// Polls until window `win`'s entry satisfies `done`, and returns it. `what` says what the
    /// state means.
    fn wait_of(&self, win: i64, what: &str, done: impl Fn(&Pager) -> bool) -> Pager {
        poll_until(
            &self.waiter,
            &format!(
                "window {win}'s pager entry {what}; the last observation is the entry, None for \
                 none"
            ),
            || self.entry_of(win),
            |entry| entry.as_ref().is_some_and(&done),
        )
        .expect("poll_until returned only once the window had an entry")
    }

    /// [`wait_of`](Self::wait_of) for the preview's window.
    fn wait(&self, what: &str, done: impl Fn(&Pager) -> bool) -> Pager {
        self.wait_of(self.win, what, done)
    }

    /// Window `win`'s entry once it has one, read again [`NEGATIVE_SETTLE`] later.
    fn settled_of(&self, win: i64) -> Pager {
        self.wait_of(win, "to stand", |_| true);
        settle_for(&self.waiter, NEGATIVE_SETTLE);
        self.entry_of(win)
            .unwrap_or_else(|| panic!("window {win}'s pager entry went during a settle"))
    }

    /// [`settled_of`](Self::settled_of) for the preview's window.
    fn settled(&self) -> Pager {
        self.settled_of(self.win)
    }

    /// Types `spec`, as [`typed`] reads it.
    fn press(&self, spec: &str) {
        for event in typed(spec) {
            self.core.send_input(event);
        }
    }

    /// Sends `view` as the page of window `win` answered it, as a front-end forwards it.
    fn send_view(&self, win: i64, view: String) {
        self.core.send_input(InputEvent::PageView { win, view });
    }

    /// The view a page answers whose first character in view stands at `first_offset` into the
    /// rendered text of the unit of scratch line `first`, and its last at `last_offset` into that
    /// of line `last`'s, each unit named by its lines as the body's table holds it.
    fn view_of(&self, first: u32, first_offset: u32, last: u32, last_offset: u32) -> String {
        let body = self
            .core
            .preview_body(self.src)
            .unwrap_or_else(|| panic!("premise: source buffer {} has a body", self.src));
        let unit = |line: u32| {
            body.text_map
                .unit_of(&body.units, line)
                .unwrap_or_else(|| panic!("premise: scratch line {line} belongs to a unit"))
        };
        let (f, l) = (unit(first), unit(last));
        json!({
            "first": [f.first_line, f.last_line, first_offset],
            "last": [l.first_line, l.last_line, last_offset],
        })
        .to_string()
    }

    /// Window `win`'s cursor as Neovim holds it, as (1-based line, 0-based byte column).
    fn cursor_of(&self, win: i64) -> (u32, u32) {
        let expr = format!("json_encode(nvim_win_get_cursor({win}))");
        let value = probe_values(&self.core, &[&expr], &self.probe)
            .pop()
            .expect("probe_values returns one value per expression");
        let [line, col]: [u32; 2] = serde_json::from_str(&value)
            .unwrap_or_else(|e| panic!("window {win}'s cursor read {value:?}: {e}"));
        (line, col)
    }

    /// Ends the core.
    fn shutdown(self) {
        self.core.shutdown().expect("shutdown should be Ok");
    }
}

/// `before` with its scroll's counts moved by `cells`, `halves` and `pages` and `seq` raised by
/// one, the rest of it as it was.
fn stepped(before: &Pager, cells: i64, halves: i64, pages: i64) -> Pager {
    Pager {
        scroll: PagerScroll {
            seq: before.scroll.seq + 1,
            cells: before.scroll.cells + cells,
            halves: before.scroll.halves + halves,
            pages: before.scroll.pages + pages,
            ..before.scroll
        },
        ..*before
    }
}

/// The scroll an alignment to `to` leaves when it is key `seq` of the window.
fn aligned(seq: u64, to: RowAt) -> PagerScroll {
    PagerScroll {
        seq,
        cells: 0,
        halves: 0,
        pages: 0,
        align: seq,
        to: Some(to),
    }
}

// --- PN1 ---------------------------------------------------------------------------------------

/// PN1.
#[test]
fn each_scroll_key_raises_its_count() {
    let _lock = hold_setting();
    set_setting(false);
    scroll_keys_case(start_panes);
}

/// PN1 through a session server.
#[test]
fn each_scroll_key_raises_its_count_through_server() {
    let _lock = hold_setting();
    set_setting(false);
    scroll_keys_case(start_served_panes);
}

/// PN1's body: each scroll key raises `seq` by one and moves its own count alone, by its count
/// for the cell keys and by one step whatever the count for the half and page keys, and moves
/// no cursor and no `follow`.
fn scroll_keys_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let p = paged(start, &[]);
    let rows: [(&str, i64, i64, i64); 18] = [
        ("j", 1, 0, 0),
        ("5j", 5, 0, 0),
        ("<Down>", 1, 0, 0),
        ("k", -1, 0, 0),
        ("3k", -3, 0, 0),
        ("<Up>", -1, 0, 0),
        ("<C-e>", 1, 0, 0),
        ("4<C-e>", 4, 0, 0),
        ("<C-y>", -1, 0, 0),
        ("2<C-y>", -2, 0, 0),
        ("<C-d>", 0, 1, 0),
        ("3<C-d>", 0, 1, 0),
        ("<C-u>", 0, -1, 0),
        ("<C-f>", 0, 0, 1),
        ("<PageDown>", 0, 0, 1),
        ("2<C-f>", 0, 0, 1),
        ("<C-b>", 0, 0, -1),
        ("<PageUp>", 0, 0, -1),
    ];
    let mut before = p.settled();
    for (spec, cells, halves, pages) in rows {
        p.press(spec);
        let after = p.wait(
            &format!("to count `{spec}`, its seq above {before:?}'s"),
            |e| e.scroll.seq > before.scroll.seq,
        );
        let want = stepped(&before, cells, halves, pages);
        assert_eq!(
            after, want,
            "`{spec}` in the preview must raise seq by one and move cells by {cells}, halves by \
             {halves} and pages by {pages}, leaving the cursor, follow and the rest as they \
             were; left is the entry after it, right what it must be. A cells of 1 for a counted \
             key means the count was dropped; a step in another count, that the key counts as \
             another; a line or follow moved, that the key moved the cursor"
        );
        before = after;
    }
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    assert_eq!(
        p.entry_of(p.win),
        Some(before),
        "nothing must change {NEGATIVE_SETTLE:?} after the last scroll key; left is the entry \
         then, right the one its own report gave. A follow above means a key moved the cursor"
    );
    p.shutdown();
}

// --- PN2 ---------------------------------------------------------------------------------------

/// PN2. `zt`, `zz` and `zb` each raise `seq`, set `align` to it and `to` to their side, and set
/// the three counts to 0; a counted `zt` first moves the cursor to the count's line, keeping its
/// column, a move that counts no `follow`.
#[test]
fn an_alignment_names_its_side_and_clears_the_counts() {
    let _lock = hold_setting();
    set_setting(false);
    let p = paged(start_panes, &[]);
    let start = p.settled();
    p.press("jj<C-d><C-f>");
    let counted = p.wait("to count `jj<C-d><C-f>`", |e| {
        e.scroll.seq >= start.scroll.seq + 4
    });
    assert_eq!(
        counted.scroll,
        PagerScroll {
            seq: start.scroll.seq + 4,
            cells: start.scroll.cells + 2,
            halves: start.scroll.halves + 1,
            pages: start.scroll.pages + 1,
            ..start.scroll
        },
        "premise: `jj<C-d><C-f>` counts 2 cells, a half and a page, so an alignment has counts to \
         clear; left is the scroll after them"
    );
    let mut before = counted;
    for (spec, to) in [
        ("zt", RowAt::Top),
        ("zz", RowAt::Middle),
        ("zb", RowAt::Bottom),
    ] {
        p.press(spec);
        let after = p.wait(&format!("to count `{spec}`"), |e| {
            e.scroll.seq > before.scroll.seq
        });
        let want = Pager {
            scroll: aligned(before.scroll.seq + 1, to),
            ..before
        };
        assert_eq!(
            after, want,
            "`{spec}` must raise seq by one, set align to it and to to {to:?}, and set cells, \
             halves and pages to 0, moving no cursor; left is the entry after it, right what it \
             must be. Counts left as they were mean the alignment does not clear them"
        );
        before = after;
    }

    p.press(&format!("{COLUMN}l"));
    p.wait(&format!("to show the cursor at column {COLUMN}"), |e| {
        e.col == COLUMN
    });
    let moved = p.settled();
    p.press("7zt");
    p.wait("to count `7zt`", |e| e.scroll.seq > moved.scroll.seq);
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    let after = p.entry_of(p.win).expect("the window kept its entry");
    let want = Pager {
        line: 7,
        col: COLUMN,
        scroll: aligned(moved.scroll.seq + 1, RowAt::Top),
        ..moved
    };
    assert_eq!(
        after, want,
        "`7zt` from line {} column {COLUMN} must put the cursor on line 7 at the same column and \
         align it to the top, with follow unchanged; left is the entry {NEGATIVE_SETTLE:?} after \
         it, right what it must be. A follow one above means the counted alignment's move was \
         counted as a cursor move the page follows; column 0, that the column was not kept",
        moved.line
    );
    p.shutdown();
}

// --- PN3 ---------------------------------------------------------------------------------------

/// PN3.
#[test]
fn a_cursor_move_counts_one_follow() {
    let _lock = hold_setting();
    set_setting(false);
    follow_case(start_panes);
}

/// PN3 through a session server.
#[test]
fn a_cursor_move_counts_one_follow_through_server() {
    let _lock = hold_setting();
    set_setting(false);
    follow_case(start_served_panes);
}

/// PN3's body: the window's first entry counts no `follow`; `G` and `gg` each count exactly one,
/// moved or not, and so do Neovim's own `{count}G` and `}`.
fn follow_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let p = paged(start, &[]);
    let first = p.settled();
    assert_eq!(
        (first.line, first.follow),
        (1, 0),
        "the preview window's first entry must show the cursor on line 1 and count no follow; \
         left is its (line, follow)"
    );
    let steps: [(&str, u32, &str); 6] = [
        ("G", LAST_LINE, "to the last line"),
        ("G", LAST_LINE, "again, on the last line"),
        ("gg", 1, "to the first line"),
        ("gg", 1, "again, on the first line"),
        ("5G", 5, "to line 5"),
        ("}", CODE_EMPTY, "to the code block's empty line"),
    ];
    let mut before = first;
    for (spec, line, what) in steps {
        p.press(spec);
        p.wait(&format!("to count `{spec}` {what}"), |e| {
            e.follow > before.follow
        });
        settle_for(&p.waiter, NEGATIVE_SETTLE);
        let after = p.entry_of(p.win).expect("the window kept its entry");
        assert_eq!(
            (after.line, after.follow),
            (line, before.follow + 1),
            "`{spec}` {what} must leave the cursor on line {line} and count exactly one follow, \
             from {}; left is the entry's (line, follow) {NEGATIVE_SETTLE:?} after it. A follow \
             two above means its own count and the CursorMoved report each counted the move",
            before.follow
        );
        before = after;
    }
    p.shutdown();
}

// --- PN4 ---------------------------------------------------------------------------------------

/// PN4. Keys sent in one batch each run once: `jj<C-d>5j` raises `seq` by four, `cells` by seven
/// and `halves` by one, and `Gzt` counts one `follow` and aligns to the top.
#[test]
fn keys_in_one_input_each_run_once() {
    let _lock = hold_setting();
    set_setting(false);
    let p = paged(start_panes, &[]);
    let start = p.settled();
    p.press("jj<C-d>5j");
    p.wait("to count all of `jj<C-d>5j`", |e| {
        e.scroll.seq >= start.scroll.seq + 4
    });
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    let batch = p.entry_of(p.win).expect("the window kept its entry");
    let want = Pager {
        scroll: PagerScroll {
            seq: start.scroll.seq + 4,
            cells: start.scroll.cells + 7,
            halves: start.scroll.halves + 1,
            ..start.scroll
        },
        ..start
    };
    assert_eq!(
        batch, want,
        "`jj<C-d>5j` sent at once must raise seq by 4, cells by 7 and halves by 1; left is the \
         entry {NEGATIVE_SETTLE:?} after them, right what it must be. Cells of 5 mean a key set \
         the count rather than adding to it; a seq short of 4, that a key was lost"
    );
    p.press("Gzt");
    p.wait("to count `Gzt`", |e| {
        e.scroll.seq > batch.scroll.seq && e.follow > batch.follow
    });
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    let after = p.entry_of(p.win).expect("the window kept its entry");
    let want = Pager {
        line: LAST_LINE,
        follow: batch.follow + 1,
        scroll: aligned(batch.scroll.seq + 1, RowAt::Top),
        ..after
    };
    assert_eq!(
        after,
        want,
        "`Gzt` sent at once must put the cursor on the last line, count one follow and align to \
         the top as key {} of the window; left is the entry {NEGATIVE_SETTLE:?} after it, right \
         what it must be",
        batch.scroll.seq + 1
    );
    p.shutdown();
}

// --- PN5 ---------------------------------------------------------------------------------------

/// PN5. With a view of paragraphs 10 to 21 held, `H`, `M`, `L`, `2H` and `2L` put the cursor on
/// lines 10, 15, 21, 11 and 20 at their first non-blank, counting no `follow` and no `seq`; with
/// the view's first character at offset 4, `H` goes to that column; `H` adds a jump `<C-o>`
/// returns from; and with no view held `H` leaves the cursor.
///
/// It types mappings and a jump through Neovim's own keys, so it runs in process alone.
#[test]
fn h_m_and_l_pick_the_lines_of_the_held_view() {
    let _lock = hold_setting();
    set_setting(false);
    let p = paged(start_panes, &[]);
    p.settled();
    p.send_view(p.win, p.view_of(10, 0, 21, 0));
    p.wait(
        "to show the cursor dragged to line 10 by the view of 10 to 21",
        |e| e.line == 10,
    );
    p.press("18G");
    p.wait("to show `18G`", |e| e.line == 18);
    let held = p.settled();
    let mut at = (held.line, held.col);
    for (spec, want) in [
        ("H", (10, 0)),
        ("M", (15, 0)),
        ("L", (21, 0)),
        ("2H", (11, 0)),
        ("2L", (20, 0)),
    ] {
        p.press(spec);
        let after = p.wait(
            &format!("to show `{spec}` moving the cursor from {at:?} in a view of 10 to 21"),
            |e| (e.line, e.col) != at,
        );
        assert_eq!(
            (after.line, after.col),
            want,
            "`{spec}` with the view of paragraphs 10 to 21 held must put the cursor at {want:?}, \
             as (line, column); left is where it put it, from {at:?}"
        );
        at = (after.line, after.col);
    }
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    let after = p.entry_of(p.win).expect("the window kept its entry");
    assert_eq!(
        (after.follow, after.scroll.seq),
        (held.follow, held.scroll.seq),
        "H, M and L must count no follow and no scroll key; left is (follow, seq) after them, \
         right before them"
    );

    p.send_view(p.win, p.view_of(10, 4, 21, 0));
    p.press("H");
    let into = p.wait(
        "to show `H` in a view whose first character is at offset 4",
        |e| (e.line, e.col) != at,
    );
    assert_eq!(
        (into.line, into.col),
        (10, 4),
        "`H` with a view whose first character is column 4 of line 10 must put the cursor there, \
         not at the line's first non-blank; left is where it put it"
    );

    p.press("G");
    p.wait("to show `G` on the last line", |e| e.line == LAST_LINE);
    p.press("H");
    p.wait("to show `H` from the last line", |e| {
        (e.line, e.col) == (10, 4)
    });
    p.press("<C-o>");
    let returned = "to show `<C-o>` moving the cursor off line 10, back to the last line `H` \
                    jumped from; staying on line 10 means `H` added no jump";
    let back = p.wait(returned, |e| e.line != 10);
    assert_eq!(
        back.line, LAST_LINE,
        "`<C-o>` after `H` must return to the last line, where `H` jumped from; left is the line \
         it went to. Another line means `H` added no jump"
    );
    p.shutdown();

    let fresh = paged(start_panes, &[]);
    fresh.settled();
    fresh.press("5G");
    let five = fresh.wait("to show `5G` in a fresh preview window", |e| e.line == 5);
    fresh.press("Hj");
    let after = fresh.wait("to count the `j` after `H`", |e| {
        e.scroll.seq > five.scroll.seq
    });
    assert_eq!(
        (after.line, after.col),
        (five.line, five.col),
        "`H` in a preview window that holds no view must leave the cursor; left is where it \
         stands once the `j` typed after it counted, right where `5G` left it"
    );
    fresh.shutdown();
}

// --- PN6 ---------------------------------------------------------------------------------------

/// PN6.
#[test]
fn a_view_that_leaves_the_cursor_out_moves_it_to_its_first_block() {
    let _lock = hold_setting();
    set_setting(false);
    leaves_view_case(start_panes);
}

/// PN6 through a session server.
#[test]
fn a_view_that_leaves_the_cursor_out_moves_it_to_its_first_block_through_server() {
    let _lock = hold_setting();
    set_setting(false);
    leaves_view_case(start_served_panes);
}

/// PN6's body: a view of paragraphs 10 to 20 moves a cursor above it, and one below it, to the
/// start of paragraph 10, counting no `follow` and no `seq`; and it moves the preview window's
/// cursor while the source's window is current.
fn leaves_view_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let p = paged(start, &[]);
    let before = p.settled();
    p.send_view(p.win, p.view_of(10, 0, 20, 0));
    let moved = p.wait(
        "to show the cursor moved off line 1 by a view of 10 to 20",
        |e| e.line != before.line,
    );
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    let after = p.entry_of(p.win).expect("the window kept its entry");
    assert_eq!(
        after,
        Pager {
            line: 10,
            col: 0,
            ..before
        },
        "a view of paragraphs 10 to 20 with the cursor on line 1 must move it to the start of \
         line 10 and count no follow and no seq; left is the entry {NEGATIVE_SETTLE:?} after the \
         view, right what it must be. The cursor first moved to {:?}",
        (moved.line, moved.col)
    );

    p.press("30G");
    p.wait("to show `30G`", |e| e.line == 30);
    p.send_view(p.win, p.view_of(10, 0, 20, 1));
    let below = p.wait(
        "to show the cursor moved off line 30 by a view of 10 to 20",
        |e| e.line != 30,
    );
    assert_eq!(
        (below.line, below.col),
        (10, 0),
        "a view of paragraphs 10 to 20 with the cursor on line 30 must move it to the start of \
         line 10; left is where it moved it"
    );

    p.press("30G");
    p.wait("to show `30G` again", |e| e.line == 30);
    focus_pane_now(&p.core, &p.waiter, p.source_pane);
    p.send_view(p.win, p.view_of(10, 0, 20, 2));
    let other = p.wait(
        "to show the cursor moved off line 30 by a view while the source's window is current",
        |e| e.line != 30,
    );
    assert_eq!(
        (other.line, other.col),
        (10, 0),
        "a view of the preview's window while the source's window is current must move the \
         preview's cursor from line 30 to the start of line 10; left is where it moved it"
    );
    p.shutdown();
}

// --- PN7 ---------------------------------------------------------------------------------------

/// PN7. A view that holds the cursor's line moves no cursor.
#[test]
fn a_view_that_holds_the_cursor_moves_none() {
    let _lock = hold_setting();
    set_setting(false);
    let p = paged(start_panes, &[]);
    p.settled();
    p.press("15G");
    p.wait("to show `15G`", |e| e.line == 15);
    let before = p.settled();
    p.send_view(p.win, p.view_of(10, 0, 20, 0));
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    let after = p.entry_of(p.win).expect("the window kept its entry");
    let cursor = p.cursor_of(p.win);
    assert_eq!(
        (after, cursor),
        (before, (15, 0)),
        "a view of paragraphs 10 to 20 with the cursor on line 15 must move no cursor; left is \
         the entry and Neovim's cursor {NEGATIVE_SETTLE:?} after the view, right those before it"
    );
    p.send_view(p.win, p.view_of(16, 0, 20, 0));
    let moved = p.wait("to show a later view of 16 to 20 moving the cursor", |e| {
        e.line != 15
    });
    assert_eq!(
        (moved.line, moved.col),
        (16, 0),
        "premise: a later view of 16 to 20 moves the cursor from line 15 to line 16, so views \
         reach Neovim in order and the one before it was taken; left is where it moved it"
    );
    p.shutdown();
}

// --- PN8 ---------------------------------------------------------------------------------------

/// PN8. In Visual mode in the current preview window, a view that leaves the cursor out moves
/// none, so the selection keeps its end.
#[test]
fn a_view_moves_no_cursor_in_a_selection() {
    let _lock = hold_setting();
    set_setting(false);
    let p = paged(start_panes, &[]);
    let before = p.settled();
    p.press("v");
    p.send_view(p.win, p.view_of(10, 0, 20, 0));
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    let during = p.entry_of(p.win).expect("the window kept its entry");
    p.press("<Esc>");
    let cursor = p.cursor_of(p.win);
    assert_eq!(
        ((during.line, during.col), cursor),
        ((before.line, before.col), (before.line, before.col)),
        "a view of paragraphs 10 to 20 in Visual mode must move no cursor; left is the entry's \
         cursor {NEGATIVE_SETTLE:?} after the view and Neovim's once Escape ended the selection, \
         right where the cursor stood. (10, 0) means the view moved a selection's end"
    );
    p.send_view(p.win, p.view_of(10, 0, 20, 1));
    let moved = p.wait("to show a view in Normal mode moving the cursor", |e| {
        e.line != before.line
    });
    assert_eq!(
        (moved.line, moved.col),
        (10, 0),
        "premise: the same view in Normal mode moves the cursor to the start of line 10, so the \
         one in Visual mode was taken; left is where it moved it"
    );
    p.shutdown();
}

// --- PN9 ---------------------------------------------------------------------------------------

/// PN9. In the source's editor window, `j` moves the cursor one line down and `<C-d>` by
/// `&scroll` lines, as Neovim's own do, and the preview's cursor stays.
#[test]
fn another_windows_keys_are_neovims_own() {
    let _lock = hold_setting();
    set_setting(false);
    let p = paged(start_panes, &[]);
    let preview_before = p.cursor_of(p.win);
    focus_pane_now(&p.core, &p.waiter, p.source_pane);
    let read = |p: &Paged<_>| -> Vec<i64> {
        probe_values(
            &p.core,
            &["line('.')", "&scroll", "line('w$')", "line('$')"],
            &p.probe,
        )
        .iter()
        .map(|v| {
            v.parse()
                .unwrap_or_else(|e| panic!("a source readback read {v:?}: {e}"))
        })
        .collect()
    };
    let start = read(&p);
    assert_eq!(
        start[0], 1,
        "premise: the source's cursor stands on line 1; left is line('.') of [line('.'), \
         &scroll, line('w$'), line('$')] {start:?}"
    );
    p.press("j");
    let after_j = read(&p);
    assert_eq!(
        after_j[0], 2,
        "`j` in the source's editor window must move its cursor from line 1 to line 2, as \
         Neovim's own does; left is line('.'). 1 means a preview's `j` acted there"
    );
    let scroll = after_j[1];
    assert!(
        scroll > 0 && after_j[3] - after_j[2] > scroll,
        "premise: the source runs on past its window by more than &scroll lines, so `<C-d>` \
         moves the cursor by all of them; [line('.'), &scroll, line('w$'), line('$')] read \
         {after_j:?}"
    );
    p.press("<C-d>");
    let after_d = read(&p);
    assert_eq!(
        after_d[0],
        2 + scroll,
        "`<C-d>` in the source's editor window must move its cursor from line 2 by &scroll, \
         {scroll} lines, as Neovim's own does; left is line('.')"
    );
    assert_eq!(
        p.cursor_of(p.win),
        preview_before,
        "the keys typed in the source's window must leave the preview's cursor; left is it \
         after them, right before"
    );
    p.shutdown();
}

// --- PN10 --------------------------------------------------------------------------------------

/// The user's global mapping PN10 types before the preview: `j` counts itself in `g:user_j`.
const USER_J: &str = "nnoremap j <Cmd>let g:user_j = get(g:, 'user_j', 0) + 1<CR>";

/// PN10. A key the user mapped globally keeps the user's mapping in a scratch made after it,
/// while a key the user left alone is the preview's.
///
/// It maps a key through a typed line, so it runs in process alone.
#[test]
fn a_users_global_mapping_keeps_its_meaning_in_a_scratch() {
    let _lock = hold_setting();
    set_setting(false);
    let p = paged(start_panes, &[USER_J]);
    let before = p.settled();
    p.press("jk");
    p.wait("to count the `k` after the user's `j`", |e| {
        e.scroll.seq > before.scroll.seq
    });
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    let after = p.entry_of(p.win).expect("the window kept its entry");
    let user_j = probe_values(&p.core, &["get(g:, 'user_j', 0)"], &p.probe);
    assert_eq!(
        (
            after.scroll.seq - before.scroll.seq,
            after.scroll.cells - before.scroll.cells,
            user_j
        ),
        (1, -1, vec!["1".to_owned()]),
        "in a scratch made after the user's global `j`, `j` must run the user's mapping and `k` \
         the preview's; left is (seq raised, cells moved, g:user_j) after `jk`. A seq raised by \
         2 and g:user_j 0 mean the preview's `j` replaced the user's; a seq raised by 0, that \
         `k` was not mapped"
    );
    p.shutdown();
}

// --- PN11 --------------------------------------------------------------------------------------

/// PN11. After `:bd` in the preview pane, a preview of the source again takes the keys: `j` in
/// it raises `seq`.
///
/// It types `:bd` and steers the pane model on the caller's thread, so it runs in process alone.
#[test]
fn a_scratch_made_again_takes_the_keys_again() {
    let _lock = hold_setting();
    set_setting(false);
    let p = paged(start_panes, &[]);
    p.settled();
    ex_command(&p.core, "bd");
    poll_synced(
        &p.core,
        &p.waiter,
        &format!(
            "premise: after :bd in the preview pane, no preview window of source buffer {}",
            p.src
        ),
        |c| {
            c.read_snapshot()
                .previews
                .values()
                .any(|preview| preview.source_bufnr == p.src)
        },
        |previewed| !previewed,
    );
    focus_pane_now(&p.core, &p.waiter, p.source_pane);
    let again = p.core.preview_in_other(0);
    assert_eq!(
        again, p.src,
        "premise: Preview in Another Pane from the source's pane previews buffer {} again; left \
         is what preview_in_other answered, 0 for none",
        p.src
    );
    let (win, pane) = wait_preview(&p.core, &p.waiter, p.src, "after :bd and a preview again");
    wait_text(&p.core, &p.waiter, p.src, &p.probe, "previewed again");
    focus_pane_now(&p.core, &p.waiter, pane);
    let before = p.settled_of(win);
    p.press("j");
    let after = p.wait_of(win, "to count `j` in the scratch made again", |e| {
        e.scroll.seq > before.scroll.seq
    });
    assert_eq!(
        after,
        stepped(&before, 1, 0, 0),
        "`j` in the preview made again after :bd must raise seq by one and cells by one; left is \
         the entry after it, right what it must be"
    );
    p.shutdown();
}
