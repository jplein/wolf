//! Real-Neovim tests of a raw-markup block's text, which a page reads and core holds
//! (specs/raw-markup-text.md): the question core answers a window
//! (specs/raw-markup-text.md#the-question); what core takes of a page's answer, sent as
//! `InputEvent::RawText` as a front-end forwards it (specs/raw-markup-text.md#what-core-takes);
//! the block's lines in a preview's scratch and the search there
//! (specs/raw-markup-text.md#a-previews-lines); and the match a window that edits in place
//! paints on the block's text (specs/raw-markup-text.md#lining-up).
//!
//! Each case writes [`DOC_TEXT`] into a temp cwd and edits it in the first pane. A preview case
//! writes the edit-in-place setting off, previews the document in another pane with
//! `preview_in_other(0)` and waits for the scratch to hold the page's text with no line for the
//! block ([`previewed`]); an in-place case writes it on and waits for the window's frame
//! ([`in_place`]). Every case holds [`hold_setting`]'s lock for its whole run. A case reads a
//! window's question through `raw_text::question` over the snapshot it reads, and a page's
//! string through `search_paint`, polling, since each follows a publish out of band. The answer a
//! case sends is the one a page gives for the block, [`FOXTROT_NODE`], built by [`answer`].
//!
//! A change that must not come is read [`NEGATIVE_SETTLE`] after the answer that would make it,
//! and each case that asserts one then sends a good answer and waits for it to be taken, so that
//! the pump is known to reach answers in that core.
//!
//! ## Premises about Neovim
//!
//! - After core writes a scratch, `init.lua` sends the scratch's list at the tick the write leaves
//!   with no key typed (RX7), as notes/raw-markup-text-measurements.md#the-list-after-a-write
//!   records.
//! - `:let @/` with no search before it leaves `v:hlsearch` at 1 under Wolf's runtime, which sets
//!   `'hlsearch'` (RX8), measured with `nix develop --command tools/nvim-probe.sh --wolf --ui
//!   40x6 --only '' --ex 'call setline(1, ["alpha"])' --eval 'v:hlsearch' --keys ':let @/ =
//!   "alpha"<CR>' --eval '[v:hlsearch, &hlsearch, getreg("/")]'`, which printed `1` and
//!   `[1,1,"alpha"]`.
//!
//! RX1 and RX3 hold for any client and run as `<name>` on a `WolfCore` in process and as
//! `<name>_through_server` on a `SessionClient`, whose replica must fold them with no resync.
//! The others assert core's checks of an answer and the question, a function of one snapshot,
//! which a client relays as RX2 and RX4 show, so they run in process alone.
//!
//! | ID | Test |
//! | --- | --- |
//! | RX1 | [`a_previews_scratch_takes_a_raw_blocks_lines_once_its_page_answers`] |
//! | RX2 | [`a_previews_scratch_takes_a_raw_blocks_lines_once_its_page_answers_through_server`] |
//! | RX3 | [`a_character_typed_elsewhere_asks_nothing_and_an_edit_of_the_block_asks_again`] |
//! | RX4 | [`a_character_typed_elsewhere_asks_nothing_and_an_edit_of_the_block_asks_again_through_server`] |
//! | RX5 | [`two_windows_on_one_source_ask_once`] |
//! | RX6a | [`an_answer_that_names_a_block_the_body_lacks_is_refused`] |
//! | RX6b | [`an_answer_core_did_not_ask_for_is_refused`] |
//! | RX6c | [`an_answer_past_a_bound_is_refused`] |
//! | RX7 | [`a_search_typed_before_the_answer_paints_the_previews_block_once_it_arrives`] |
//! | RX8 | [`an_edit_in_place_window_paints_a_raw_blocks_match_with_no_point`] |
//! | RX9 | [`an_edit_in_place_window_asks_nothing_of_the_block_its_cursor_is_in`] |

mod common;

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Value};

use common::{
    edit_in, ex_command, feed, first_pane, focus_pane_now, hold_setting, pane_window, poll_layout,
    poll_synced, poll_until, probe_values, set_setting, settle_for, start_panes,
    start_served_panes, window_bufnr, FlushWaiter, Panes,
};
use wolf_core::markdown::projection::{search_paint, SEARCH_SET};
use wolf_core::markdown::raw_text::{question, RAW_TEXT_GROWTH};
use wolf_core::markdown::unit_table;
use wolf_core::{CoreApi, InputEvent, PaneId, SessionClient, Snapshot};

/// How long a change that must not come is given to come anyway. Widen it if a case flakes.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The name every case writes its document under.
const DOC: &str = "doc.md";

/// A paragraph, the raw-markup block `<div>foxtrot</div>`, a block of one HTML comment and a
/// paragraph: units `1-2`, `3-4`, `5-6` and `7-7`.
const DOC_TEXT: &str =
    "Alpha paragraph.\n\n<div>foxtrot</div>\n\n<!-- tango -->\n\nBravo paragraph.\n";

/// The scratch's lines of [`DOC_TEXT`] while core holds no text of the block.
const PLAIN_LINES: [&str; 2] = ["Alpha paragraph.", "Bravo paragraph."];

/// The scratch's lines of [`DOC_TEXT`] once core holds the block's text.
const TEXT_LINES: [&str; 3] = ["Alpha paragraph.", "foxtrot", "Bravo paragraph."];

/// The one node a page answers for `<div>foxtrot</div>`: its text, that a line starts at it, and
/// that its white space collapses.
const FOXTROT_NODE: Node<'static> = ("foxtrot", true, false);

/// A window's question read back: the body version it names and each block it asks about as
/// `(first, last, read)`.
type Question = (u64, Vec<(u32, u32, bool)>);

/// The unit of [`DOC_TEXT`] that holds the line `word` stands on, as `(first, last)`.
fn unit_of(word: &str) -> (u32, u32) {
    let line = DOC_TEXT
        .lines()
        .position(|l| l.contains(word))
        .map(|i| u32::try_from(i + 1).expect("the document's lines fit a u32"))
        .unwrap_or_else(|| panic!("premise: {word:?} stands in the document"));
    unit_table(DOC_TEXT)
        .into_iter()
        .find(|u| u.first_line <= line && line <= u.last_line)
        .map(|u| (u.first_line, u.last_line))
        .unwrap_or_else(|| panic!("premise: a unit of the document holds line {line}"))
}

/// The raw-markup block's unit, `3-4`.
fn block() -> (u32, u32) {
    unit_of("foxtrot")
}

/// Window `win`'s question in `snap`, read back. Panics on one that is not the spec's JSON.
fn question_of(snap: &Snapshot, win: i64) -> Option<Question> {
    let q = question(snap, win)?;
    let value: Value = serde_json::from_str(&q)
        .unwrap_or_else(|e| panic!("window {win}'s question {q:?} is no JSON: {e}"));
    let version = value["version"]
        .as_u64()
        .unwrap_or_else(|| panic!("window {win}'s question {q:?} names no version"));
    let asks = serde_json::from_value(value["asks"].clone()).unwrap_or_else(|e| {
        panic!("window {win}'s question {q:?} holds no [first,last,read]s: {e}")
    });
    Some((version, asks))
}

/// A node of a page's answer, as `(text, starts a line, kept)`.
type Node<'a> = (&'a str, bool, bool);

/// A block of a page's answer: its unit as `(first, last)` and its nodes.
type Block<'a> = ((u32, u32), &'a [Node<'a>]);

/// A page's answer for body `version`: each block as `(first, last, nodes)`.
fn answer(version: u64, blocks: &[Block<'_>]) -> String {
    let blocks: Vec<Value> = blocks
        .iter()
        .map(|((first, last), nodes)| {
            let nodes: Vec<Value> = nodes
                .iter()
                .map(|(text, starts, kept)| json!([text, starts, kept]))
                .collect();
            json!([first, last, nodes])
        })
        .collect();
    json!({ "version": version, "blocks": blocks }).to_string()
}

/// The answer a page gives for the block in body `version`.
fn foxtrot_answer(version: u64) -> String {
    answer(version, &[(block(), &[FOXTROT_NODE])])
}

/// The ranges of [`SEARCH_SET`] and the count of its points in window `win`'s string in `snap`,
/// `None` for no string. Panics on a string that is no paint string.
fn search_set(snap: &Snapshot, win: i64) -> Option<(Vec<[u32; 4]>, usize)> {
    let s = search_paint(snap, win)?;
    let value: Value = serde_json::from_str(&s)
        .unwrap_or_else(|e| panic!("window {win}'s paint string {s:?} is no JSON: {e}"));
    let set = value["sets"]
        .as_array()
        .and_then(|sets| sets.iter().find(|set| set["name"] == SEARCH_SET))
        .unwrap_or_else(|| panic!("window {win}'s paint string {s:?} holds no {SEARCH_SET}"));
    let ranges = serde_json::from_value(set["ranges"].clone())
        .unwrap_or_else(|e| panic!("a set of {s:?} holds ranges that are no quads: {e}"));
    let points = set["points"].as_array().map_or(usize::MAX, Vec::len);
    Some((ranges, points))
}

/// Asserts that `client` folded what its server published with no resync, `what` naming it.
fn assert_no_divergence(client: &SessionClient, what: &str) {
    assert_eq!(
        client.divergences(),
        0,
        "the client's replica must fold {what} as the server published them, with no resync; \
         left is how many digests disagreed with it"
    );
}

/// A started case: its core, its waiter and its cwd, the document's buffer and pane, and, once
/// previewed, the preview's window, pane and scratch.
struct Case<C> {
    core: C,
    waiter: FlushWaiter,
    /// The probe file `probe_values` writes.
    probe: PathBuf,
    /// The document's buffer number.
    src: i64,
    /// The document's window.
    source_win: i64,
    /// The preview's window, `0` before [`Case::preview`].
    win: i64,
    /// The preview's pane.
    pane: Option<PaneId>,
    /// The preview's scratch buffer, `0` before [`Case::preview`].
    scratch: i64,
}

/// Writes the setting `on`, starts a core by `start`, writes [`DOC_TEXT`] into its cwd and edits
/// it in the first pane. The caller holds [`hold_setting`]'s lock.
fn started<C: CoreApi>(on: bool, start: fn() -> Panes<C>) -> Case<C> {
    set_setting(on);
    let (core, waiter, cwd, layout) = start();
    std::fs::write(cwd.join(DOC), DOC_TEXT).expect("failed to write doc.md");
    let source_pane = first_pane(&layout);
    let source_win = pane_window(&layout, source_pane);
    edit_in(&core, &waiter, source_win, DOC);
    let src =
        window_bufnr(&core, source_win).expect("edit_in returned only once the window showed it");
    Case {
        core,
        waiter,
        probe: cwd.join("probe.txt"),
        src,
        source_win,
        win: 0,
        pane: None,
        scratch: 0,
    }
}

/// A core by `start` with the setting off, previewing [`DOC_TEXT`] in another pane, the
/// document's pane active, its scratch holding [`PLAIN_LINES`].
fn previewed<C: CoreApi>(start: fn() -> Panes<C>) -> Case<C> {
    let mut case = started(false, start);
    case.preview();
    case
}

/// A core by `start` with the setting on, its first pane's window editing [`DOC_TEXT`] in place
/// with a frame of it, its cursor on line 1.
fn in_place<C: CoreApi>(start: fn() -> Panes<C>) -> Case<C> {
    let case = started(true, start);
    let (win, src) = (case.source_win, case.src);
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "premise: window {win} to edit buffer {src} in place with a frame; the last \
             observation is the frame's buffer, None for no frame"
        ),
        |c| {
            c.read_snapshot()
                .in_place_frame(win)
                .map(|(f, _)| f.source_bufnr)
        },
        |read| *read == Some(src),
    );
    case
}

impl<C: CoreApi> Case<C> {
    /// Previews the document in another pane, waits for a pane bound to the preview's window and
    /// for its scratch to hold [`PLAIN_LINES`], and takes them.
    fn preview(&mut self) {
        let src = self.src;
        let previewed = self.core.preview_in_other(0);
        assert_eq!(
            previewed, src,
            "premise: Preview in Another Pane previews buffer {src}; left is what it answered, 0 \
             for none"
        );
        let win = poll_synced(
            &self.core,
            &self.waiter,
            &format!("premise: a preview window of buffer {src}; the last observation is it"),
            |c| {
                c.read_snapshot()
                    .previews
                    .iter()
                    .find(|(_, p)| p.source_bufnr == src)
                    .map(|(win, p)| (*win, p.scratch_bufnr))
            },
            Option::is_some,
        )
        .expect("poll_synced returned only once a preview showed the document");
        (self.win, self.scratch) = win;
        let layout = poll_layout(
            &self.core,
            &self.waiter,
            &format!("premise: a pane bound to the preview's window {}", self.win),
            |l| {
                l.leaves()
                    .iter()
                    .any(|&id| l.pane(id).is_some_and(|p| p.win == win.0))
            },
        );
        self.pane = layout
            .leaves()
            .into_iter()
            .find(|&id| layout.pane(id).is_some_and(|p| p.win == win.0));
        self.wait_lines(&PLAIN_LINES, "once previewed, with no text of the block");
    }

    /// The scratch's lines, read from Neovim.
    fn lines(&self) -> Vec<String> {
        let expr = format!("json_encode(getbufline({}, 1, '$'))", self.scratch);
        let value = probe_values(&self.core, &[&expr], &self.probe)
            .pop()
            .expect("probe_values returns one value per expression");
        serde_json::from_str(&value)
            .unwrap_or_else(|e| panic!("the scratch's lines read {value:?}, no list: {e}"))
    }

    /// Polls until the scratch holds `want`, `what` naming the moment.
    fn wait_lines(&self, want: &[&str], what: &str) {
        poll_until(
            &self.waiter,
            &format!(
                "scratch {} {what} to hold {want:?}; the last observation is its lines",
                self.scratch
            ),
            || self.lines(),
            |lines| lines == want,
        );
    }

    /// The version of the source's newest body.
    fn newest(&self) -> u64 {
        self.core
            .preview_body(self.src)
            .map_or(0, |body| body.version)
    }

    /// Window `win`'s question, read back.
    fn question_of(&self, win: i64) -> Option<Question> {
        self.core.sync_panes();
        question_of(&self.core.read_snapshot(), win)
    }

    /// Polls until window `win`'s question is `asks` for a body `done` takes, `what` naming the
    /// moment, and answers its version.
    fn wait_question(
        &self,
        win: i64,
        asks: &[(u32, u32, bool)],
        what: &str,
        done: impl Fn(u64) -> bool,
    ) -> u64 {
        poll_synced(
            &self.core,
            &self.waiter,
            &format!(
                "window {win}'s question {what} to ask {asks:?}; the last observation is the \
                 question as (version, [(first, last, read)]), None for none, and the newest \
                 body's version"
            ),
            |c| (question_of(&c.read_snapshot(), win), self.newest()),
            |(q, _)| q.as_ref().is_some_and(|(v, a)| a == asks && done(*v)),
        )
        .0
        .map(|(v, _)| v)
        .expect("the poll returned only once the question was there")
    }

    /// Sends window `win`'s page's answer, as a front-end forwards it.
    fn send(&self, win: i64, answer: String) {
        self.core.send_input(InputEvent::RawText { win, answer });
    }

    /// Polls until window `win`'s [`search_set`] satisfies `done`, `what` saying what it must
    /// hold, and answers it.
    fn wait_search(
        &self,
        win: i64,
        what: &str,
        done: impl Fn(&(Vec<[u32; 4]>, usize)) -> bool,
    ) -> (Vec<[u32; 4]>, usize) {
        poll_synced(
            &self.core,
            &self.waiter,
            &format!(
                "window {win}'s {SEARCH_SET} {what}; the last observation is its (ranges, \
                 points), None for no string"
            ),
            |c| search_set(&c.read_snapshot(), win),
            |s| s.as_ref().is_some_and(&done),
        )
        .expect("the poll returned only once the string was there")
    }

    /// Asserts that `bad`, sent for the preview, changed nothing: `what` names it. Then sends
    /// the good answer for the block and waits for the scratch to take it.
    fn assert_refused(&self, version: u64, bad: String, what: &str) {
        self.send(self.win, bad);
        settle_for(&self.waiter, NEGATIVE_SETTLE);
        let read = (self.newest(), self.lines(), self.question_of(self.win));
        let block = block();
        let want = (
            version,
            PLAIN_LINES.map(str::to_owned).to_vec(),
            Some((version, vec![(block.0, block.1, true)])),
        );
        assert_eq!(
            read, want,
            "{what} must change nothing: left is the newest body's version, the scratch's lines \
             and the preview's question {NEGATIVE_SETTLE:?} after it, right as they stood. A \
             newer version or more lines mean core took it"
        );
        self.send(self.win, foxtrot_answer(version));
        self.wait_lines(
            &TEXT_LINES,
            "after the good answer that follows, which the pump must reach",
        );
    }

    /// Focuses the preview's pane.
    fn focus_preview(&self) {
        let pane = self.pane.expect("the case previewed the document");
        focus_pane_now(&self.core, &self.waiter, pane);
    }

    /// Ends the core.
    fn shutdown(self) {
        self.core.shutdown().expect("shutdown should be Ok");
    }
}

// --- RX1 ---------------------------------------------------------------------------------------

/// RX1.
#[test]
fn a_previews_scratch_takes_a_raw_blocks_lines_once_its_page_answers() {
    let _lock = hold_setting();
    let p = previewed(start_panes);
    answered_case(&p);
    found_case(&p);
    p.shutdown();
}

/// RX2: RX1 through a session server, whose client's replica folds it with no resync.
#[test]
fn a_previews_scratch_takes_a_raw_blocks_lines_once_its_page_answers_through_server() {
    let _lock = hold_setting();
    let p = previewed(start_served_panes);
    answered_case(&p);
    found_case(&p);
    assert_no_divergence(&p.core, "the bodies, the scratch's list and the pager");
    p.shutdown();
}

/// RX1's first half: before an answer the preview's question asks about the block in the newest
/// body and the scratch holds [`PLAIN_LINES`]; after the page's answer it holds
/// [`TEXT_LINES`]. Answers the newest body's version then.
fn answered_case<C: CoreApi>(p: &Case<C>) -> u64 {
    let (first, last) = block();
    let version = p.wait_question(
        p.win,
        &[(first, last, true)],
        "before any answer, for the newest body",
        |v| v == p.newest(),
    );
    assert_eq!(
        p.lines(),
        PLAIN_LINES,
        "premise: before the answer the scratch holds no line for the block; left is its lines"
    );
    p.send(p.win, foxtrot_answer(version));
    p.wait_lines(&TEXT_LINES, "after the page's answer for the block");
    p.newest()
}

/// RX1's second half: `/foxtrot<CR>` typed in the preview puts its cursor on the block's line,
/// 2, and the preview's string paints the block's text, bytes 0 to 7 of its unit.
fn found_case<C: CoreApi>(p: &Case<C>) {
    p.focus_preview();
    feed(&p.core, "/foxtrot<CR>");
    let line = poll_until(
        &p.waiter,
        &format!(
            "window {}'s pager to stand on line 2, foxtrot's, after /foxtrot<CR>; the last \
             observation is its line, None for no pager",
            p.win
        ),
        || p.core.read_snapshot().pagers.get(&p.win).map(|e| e.line),
        |line| *line == Some(2),
    );
    assert_eq!(
        line,
        Some(2),
        "the poll returned only once the pager stood on line 2"
    );
    let (first, last) = block();
    let want = vec![[first, last, 0, 7]];
    p.wait_search(
        p.win,
        &format!("to hold the block's foxtrot, {want:?}, and no point"),
        |(ranges, points)| *ranges == want && *points == 0,
    );
}

// --- RX3 ---------------------------------------------------------------------------------------

/// RX3.
#[test]
fn a_character_typed_elsewhere_asks_nothing_and_an_edit_of_the_block_asks_again() {
    let _lock = hold_setting();
    let p = previewed(start_panes);
    asks_again_case(&p);
    p.shutdown();
}

/// RX4: RX3 through a session server, whose client's replica folds it with no resync.
#[test]
fn a_character_typed_elsewhere_asks_nothing_and_an_edit_of_the_block_asks_again_through_server() {
    let _lock = hold_setting();
    let p = previewed(start_served_panes);
    asks_again_case(&p);
    assert_no_divergence(&p.core, "the bodies and the scratch's writes");
    p.shutdown();
}

/// RX3's body: after the answer, a character added to `Alpha paragraph.` gives a newer body whose
/// question asks about nothing, its scratch keeping the block's line; then `foxtrot` edited to
/// `foxtrots` gives a body whose question asks about the block again.
fn asks_again_case<C: CoreApi>(p: &Case<C>) {
    let answered = answered_case(p);
    ex_command(&p.core, "call setline(1, 'Alpha paragraphs.')");
    let typed = ["Alpha paragraphs.", "foxtrot", "Bravo paragraph."];
    poll_until(
        &p.waiter,
        &format!(
            "premise: after the edit of line 1 a body newer than {answered} and the scratch's \
             line 1 reading `Alpha paragraphs.`; the last observation is (version, line 1)"
        ),
        || (p.newest(), p.lines().first().cloned()),
        |(v, first)| *v > answered && first.as_deref() == Some(typed[0]),
    );
    let read = (p.question_of(p.win), p.lines());
    let version = p.newest();
    assert_eq!(
        read,
        (
            Some((version, Vec::new())),
            typed.map(str::to_owned).to_vec()
        ),
        "after a character typed outside the block, the newer body's question must ask about \
         nothing and the scratch keep the block's line; left is (question, lines). The block \
         asked again, its line gone, means core dropped the text it held"
    );

    ex_command(&p.core, "call setline(3, '<div>foxtrots</div>')");
    let (first, last) = block();
    let edited = poll_until(
        &p.waiter,
        &format!(
            "premise: after the edit of the block a body newer than {version} that renders \
             foxtrots; the last observation is (version, whether it does)"
        ),
        || {
            let body = p.core.preview_body(p.src);
            body.map_or((0, false), |b| (b.version, b.body.contains("foxtrots")))
        },
        |(v, holds)| *v > version && *holds,
    );
    let q = p.question_of(p.win);
    assert_eq!(
        q,
        Some((edited.0, vec![(first, last, true)])),
        "after foxtrot is edited to foxtrots, body {}'s question must ask about the block again, \
         right; left is the question. One asking nothing means core held the old text for the \
         new block",
        edited.0
    );
}

// --- RX5 ---------------------------------------------------------------------------------------

/// RX5. A window that edits the document in place, its cursor on line 1, and a preview of it ask
/// about the block in one body; after the preview's page answers, neither asks about it, and the
/// in-place page's answer for the body they both asked about changes neither the newest body's
/// version nor the scratch.
#[test]
fn two_windows_on_one_source_ask_once() {
    let _lock = hold_setting();
    let mut p = in_place(start_panes);
    p.preview();
    let (first, last) = block();
    let asked = vec![(first, last, true)];
    let both = poll_synced(
        &p.core,
        &p.waiter,
        &format!(
            "the in-place window {} and the preview {} to ask {asked:?} of one body version, \
             so core asks once for both; the last observation is each question",
            p.source_win, p.win
        ),
        |c| {
            let snap = c.read_snapshot();
            (question_of(&snap, p.source_win), question_of(&snap, p.win))
        },
        |(a, b)| match (a, b) {
            (Some(a), Some(b)) => a.1 == asked && b.1 == asked && a.0 == b.0,
            _ => false,
        },
    );
    let (Some((in_place_version, _)), Some((preview_version, _))) = both else {
        unreachable!("the poll returned only once both windows asked");
    };

    p.send(p.win, foxtrot_answer(preview_version));
    p.wait_lines(&TEXT_LINES, "after the preview's answer");
    let names = |q: &Option<Question>| {
        q.as_ref()
            .is_some_and(|q| q.1.iter().any(|&(f, l, _)| (f, l) == (first, last)))
    };
    poll_synced(
        &p.core,
        &p.waiter,
        "neither window's question to name the block once the preview answered; the last \
         observation is the in-place window's and the preview's questions",
        |c| {
            let snap = c.read_snapshot();
            (question_of(&snap, p.source_win), question_of(&snap, p.win))
        },
        |(a, b)| !names(a) && !names(b),
    );

    let version = p.newest();
    p.send(p.source_win, foxtrot_answer(in_place_version));
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    assert_eq!(
        (p.newest(), p.lines()),
        (version, TEXT_LINES.map(str::to_owned).to_vec()),
        "the in-place page's answer for body {in_place_version}, which both windows asked about, \
         must change nothing once the preview's stands; left is the newest body's version and \
         the scratch's lines {NEGATIVE_SETTLE:?} after it. A newer version means core took the \
         block's text twice"
    );
    p.shutdown();
}

// --- RX6 ---------------------------------------------------------------------------------------

/// RX6a. An answer naming lines `3-5`, no unit of the body, with the block's text changes no body
/// version, no scratch line and no question.
#[test]
fn an_answer_that_names_a_block_the_body_lacks_is_refused() {
    let _lock = hold_setting();
    let p = previewed(start_panes);
    let (first, last) = block();
    let version = p.wait_question(p.win, &[(first, last, true)], "before any answer", |_| true);
    let bad = answer(version, &[((first, last + 1), &[FOXTROT_NODE])]);
    p.assert_refused(
        version,
        bad,
        &format!(
            "an answer naming lines {first}-{}, a block the body lacks",
            last + 1
        ),
    );
    p.shutdown();
}

/// RX6b. An answer for the comment's unit, which core never asks about, changes nothing.
#[test]
fn an_answer_core_did_not_ask_for_is_refused() {
    let _lock = hold_setting();
    let p = previewed(start_panes);
    let (first, last) = block();
    let version = p.wait_question(p.win, &[(first, last, true)], "before any answer", |_| true);
    let comment = unit_of("tango");
    let bad = answer(version, &[(comment, &[("tango", true, false)])]);
    p.assert_refused(
        version,
        bad,
        &format!("an answer for the comment's unit {comment:?}, which core did not ask for"),
    );
    p.shutdown();
}

/// RX6c. An answer whose one node's text is [`RAW_TEXT_GROWTH`] times the whole document's bytes
/// and one byte more, past any bound of the block's own bytes, changes nothing.
#[test]
fn an_answer_past_a_bound_is_refused() {
    let _lock = hold_setting();
    let p = previewed(start_panes);
    let (first, last) = block();
    let version = p.wait_question(p.win, &[(first, last, true)], "before any answer", |_| true);
    let long = "x".repeat(RAW_TEXT_GROWTH * DOC_TEXT.len() + 1);
    let bad = answer(version, &[((first, last), &[(long.as_str(), true, false)])]);
    p.assert_refused(
        version,
        bad,
        &format!("an answer of {} bytes of text for the block", long.len()),
    );
    p.shutdown();
}

// --- RX7 ---------------------------------------------------------------------------------------

/// RX7. `/foxtrot<CR>` typed in the document's pane, before any answer, leaves the preview's
/// string with no range, since the scratch has no line for the block; the page's answer, with no
/// key typed after it, brings the preview's string the block's foxtrot.
#[test]
fn a_search_typed_before_the_answer_paints_the_previews_block_once_it_arrives() {
    let _lock = hold_setting();
    let p = previewed(start_panes);
    let (first, last) = block();
    let version = p.wait_question(p.win, &[(first, last, true)], "before any answer", |_| true);
    feed(&p.core, "/foxtrot<CR>");
    let pattern = probe_values(&p.core, &["getreg('/')"], &p.probe);
    assert_eq!(
        pattern,
        ["foxtrot"],
        "premise: /foxtrot<CR> has run before the answer is sent; left is @/ read after it"
    );
    p.wait_search(
        p.win,
        "after /foxtrot<CR> in the document's pane, before the answer, to hold no range",
        |(ranges, _)| ranges.is_empty(),
    );
    p.send(p.win, foxtrot_answer(version));
    let want = vec![[first, last, 0, 7]];
    p.wait_search(
        p.win,
        &format!("after the answer, with no key typed, to hold the block's foxtrot, {want:?}"),
        |(ranges, _)| *ranges == want,
    );
    p.shutdown();
}

// --- RX8 ---------------------------------------------------------------------------------------

/// RX8. In a window that edits the document in place, its cursor on `Bravo paragraph.`, the
/// match of `:let @/ = 'foxtrot'` maps to a point while core holds no text of the block, and to
/// bytes 0 to 7 of the block's text with no point once the page's answer stands.
#[test]
fn an_edit_in_place_window_paints_a_raw_blocks_match_with_no_point() {
    let _lock = hold_setting();
    let p = in_place(start_panes);
    let win = p.source_win;
    let (bravo, _) = unit_of("Bravo");
    ex_command(&p.core, &format!("call cursor({bravo}, 1)"));
    ex_command(&p.core, "let @/ = 'foxtrot'");
    let (first, last) = block();
    let start = u32::try_from(
        DOC_TEXT
            .lines()
            .nth(2)
            .and_then(|l| l.find("foxtrot"))
            .expect("premise: line 3 holds foxtrot"),
    )
    .expect("a line fits a u32");
    let want = vec![(first, start, start + 7)];
    poll_synced(
        &p.core,
        &p.waiter,
        &format!(
            "premise: buffer {}'s matches to be foxtrot in the block, {want:?}; the last \
             observation is them as triples",
            p.src
        ),
        |c| {
            c.read_snapshot().search_matches.get(&p.src).map(|m| {
                m.ranges
                    .iter()
                    .map(|r| (r.line, r.start, r.end))
                    .collect::<Vec<_>>()
            })
        },
        |m| m.as_ref() == Some(&want),
    );
    p.wait_search(
        win,
        "before any answer to hold no range and one point, the match covering no rendered text",
        |(ranges, points)| ranges.is_empty() && *points == 1,
    );
    let version = p.wait_question(
        win,
        &[(first, last, true)],
        "with the cursor on Bravo",
        |_| true,
    );
    p.send(win, foxtrot_answer(version));
    let painted = vec![[first, last, 0, 7]];
    p.wait_search(
        win,
        &format!("after the answer to hold the block's foxtrot, {painted:?}, and no point"),
        |(ranges, points)| *ranges == painted && *points == 0,
    );
    p.shutdown();
}

// --- RX9 ---------------------------------------------------------------------------------------

/// RX9. A window that edits the document in place asks about the block with `read` false while
/// its cursor stands in the block, and with `read` true once it stands on `Bravo paragraph.`.
#[test]
fn an_edit_in_place_window_asks_nothing_of_the_block_its_cursor_is_in() {
    let _lock = hold_setting();
    let p = in_place(start_panes);
    let win = p.source_win;
    let (first, last) = block();
    ex_command(&p.core, &format!("call cursor({first}, 1)"));
    p.wait_question(
        win,
        &[(first, last, false)],
        "with the cursor in the block, its frame's range",
        |_| true,
    );
    let (bravo, _) = unit_of("Bravo");
    ex_command(&p.core, &format!("call cursor({bravo}, 1)"));
    p.wait_question(
        win,
        &[(first, last, true)],
        "with the cursor on Bravo, out of the block",
        |_| true,
    );
    p.shutdown();
}
