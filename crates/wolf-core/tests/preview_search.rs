//! Real-Neovim tests of search in a preview (specs/preview-navigation.md#search): the lists of a
//! preview scratch's matches `init.lua` sends, after a finished search and at each key of a typed
//! pattern, from the preview's window and from an editor's
//! (specs/preview-navigation.md#the-matches);
//! the string core answers the preview's page for them, with its current match
//! (specs/preview-navigation.md#the-current-match); the search line `init.lua` reports in the
//! window's pager (specs/preview-navigation.md#a-search-line); one pattern shared with an editor
//! pane, and `:nohlsearch`; a list cut around the cursor of the window that shows the scratch; a
//! scratch shown again; and a pane that turns from a preview to edit in place and back.
//!
//! Each case writes its document into a temp cwd, edits it in the first pane, previews it in
//! another pane with `preview_in_other(0)` and waits for the scratch to hold its page's text
//! ([`previewed`]), but QS14, whose pane turns into the preview itself. Every case but QS14 writes
//! the edit-in-place setting off, so that the source's window shows its plain grid, and every
//! case holds [`hold_setting`]'s lock for its whole run. A case reads the scratch's number as
//! `_G.wolf_preview_bufs[<source>]` through `probe_values`, a list from
//! `read_snapshot().search_matches` and a pager from `read_snapshot().pagers`, polling, since each
//! arrives out of band, and a page's string from `search_paint` over the snapshot it reads. The
//! page ranges a case expects are the newest body's text map's, which `markdown_projection.rs`
//! holds against the page, of the matches a literal search of the scratch's lines finds
//! ([`literal`]).
//!
//! A key a case types alone is sent by itself, and the case waits for the command line to show
//! it before it sends the next ([`Previewed::type_alone`]), since Neovim's incremental search
//! moves the cursor only at a key that comes with no other pending. No case reads Neovim through
//! `probe_values` while a `/` line is open, since that types a `:` line of its own.
//!
//! ## Premises about Neovim
//!
//! - At a key of a `/` line that comes with no other pending, Neovim's incremental search moves
//!   the current window's cursor to the byte past the end of the match the line would land on,
//!   and back where the line opened once the text matches nothing; `<Esc>` puts it back too
//!   (QS10, QS11;
//!   notes/preview-navigation-measurements-search.md#the-cursor-while-a-pattern-is-typed).
//! - `<Esc>` and a `<CR>` that finds nothing fire no `CursorMoved`, and a `<CR>` that lands
//!   elsewhere fires one (QS11;
//!   notes/preview-navigation-measurements-search.md#the-reports-around-a-search-line).
//! - Wolf's runtime sets `'wrapscan'`, so `n` from the last match goes on at the first (QS10; P1
//!   of `edit_in_place_incsearch.rs` measures it).
//!
//! QS13 waits under `:nohlsearch`, whose list is found from nothing a write of the scratch
//! changes, so only the scratch's send forgotten when no window showed it brings its list back.
//!
//! QS1, QS3, QS5 and QS7 hold for any client and run as `<name>` on a `WolfCore` in process and
//! as `<name>_through_server` on a `SessionClient`, whose replica must fold them with no resync.
//! The others assert what Neovim sends and core folds, or a function of one snapshot, which a
//! client relays as those show, and QS13 and QS14 steer the pane model on the caller's thread,
//! so they run in process alone.
//!
//! | ID | Test |
//! | --- | --- |
//! | QS1 | [`a_search_across_a_link_matches_the_text_its_page_shows`] |
//! | QS2 | [`a_search_across_a_link_matches_the_text_its_page_shows_through_server`] |
//! | QS3 | [`the_scratch_takes_the_typed_list_at_each_key_typed_in_the_preview`] |
//! | QS4 | [`the_scratch_takes_the_typed_list_at_each_key_typed_in_the_preview_through_server`] |
//! | QS5 | [`n_in_a_preview_finds_the_pattern_an_editor_pane_searched`] |
//! | QS6 | [`n_in_a_preview_finds_the_pattern_an_editor_pane_searched_through_server`] |
//! | QS7 | [`nohlsearch_clears_the_previews_string`] |
//! | QS8 | [`nohlsearch_clears_the_previews_string_through_server`] |
//! | QS9 | [`a_pattern_typed_in_a_plain_editor_pane_paints_the_preview_beside_it`] |
//! | QS10 | [`the_current_match_follows_n_and_the_typed_key_and_goes_when_the_cursor_leaves`] |
//! | QS11 | [`a_search_line_in_a_preview_reports_its_state_and_its_landing`] |
//! | QS12 | [`a_scratch_list_is_cut_around_the_cursor_of_the_window_that_shows_it`] |
//! | QS13 | [`a_scratch_shown_again_takes_its_list_again`] |
//! | QS14 | [`a_pane_that_turns_from_a_preview_to_edit_in_place_and_back_answers_each_kinds_matches`] |

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use common::{
    ch, edit_in, ex_command, feed, first_pane, focus_pane_now, hold_setting, key, pane_window,
    poll_layout, poll_synced, poll_until, probe_values, set_setting, settle_for, start_panes,
    start_served_panes, window_bufnr, FlushWaiter, Panes,
};
use wolf_core::markdown::preview_text::TextRange;
use wolf_core::markdown::projection::{search_paint, SourceRange, CUR_SEARCH_SET, SEARCH_SET};
use wolf_core::markdown::render_body_with_projection;
use wolf_core::{CoreApi, Key, Pager, PagerSearch, PaneId, SessionClient, Snapshot};

/// How long a change that must not come is given to come anyway. Widen it if a case flakes.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The name most cases write their document under.
const DOC: &str = "doc.md";

/// Five one-line paragraphs, so the scratch holds [`DOC_LINES`], each its unit's whole rendered
/// text from offset 0.
const DOC_TEXT: &str = "alpha one\n\nbeta foo two\n\ngamma alpha three\n\ndelta foo\n\nepsilon\n";

/// The scratch's lines of [`DOC_TEXT`].
const DOC_LINES: [&str; 5] = [
    "alpha one",
    "beta foo two",
    "gamma alpha three",
    "delta foo",
    "epsilon",
];

/// The fixture of every block kind a preview's text holds or leaves out.
const BLOCKS: &str = include_str!("testdata/preview-text/blocks.markdown");

/// The paragraph of [`BLOCKS`] that holds a link, as its source line reads.
const LINK_SOURCE: &str = "click [this link](https://example.com) and more";

/// [`LINK_SOURCE`]'s line in the scratch, its link's text with no seam.
const LINK_TEXT: &str = "click this link and more";

/// What QS1 searches for across the link.
const ACROSS: &str = "click this";

/// `MATCH_LIMIT` of `runtime/nvim/init.lua`, the most matches one list holds, re-typed here so
/// that QS12's document is longer than one list.
const MATCH_LIMIT: usize = 5000;

/// The one-line paragraphs of QS12's document.
const LONG_PARAGRAPHS: u32 = 6000;

/// The scratch line QS12 puts the preview's cursor on.
const LONG_CURSOR: u32 = 3002;

/// A list as `(line, start, end)` triples, in the order core holds them.
type Triples = Vec<(u32, u32, u32)>;

/// A page's string read back: the body version it names and each set as its name, its ranges as
/// `[first, last, start, end]` and how many points it holds.
type Painted = (u64, Vec<(String, Vec<[u32; 4]>, usize)>);

/// The matches of `needle` in `lines`, as a search of a pattern with no special character finds
/// them: each line's in order, none overlapping, as `(line, start, end)`.
fn literal<S: AsRef<str>>(lines: &[S], needle: &str) -> Triples {
    let mut out = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let line_no = u32::try_from(index + 1).expect("a fixture's lines fit a u32");
        for (at, found) in line.as_ref().match_indices(needle) {
            let start = u32::try_from(at).expect("a fixture's lines fit a u32");
            let end = start + u32::try_from(found.len()).expect("a fixture's lines fit a u32");
            out.push((line_no, start, end));
        }
    }
    out
}

/// The page's string `search_paint` answers for window `win` in `snap`, read back, or `None` for
/// none. Panics on a string that is no paint string.
fn painted(snap: &Snapshot, win: i64) -> Option<Painted> {
    let s = search_paint(snap, win)?;
    let value: Value = serde_json::from_str(&s)
        .unwrap_or_else(|e| panic!("window {win}'s paint string {s:?} is no JSON: {e}"));
    let version = value["version"]
        .as_u64()
        .unwrap_or_else(|| panic!("window {win}'s paint string {s:?} names no version"));
    let sets = value["sets"]
        .as_array()
        .unwrap_or_else(|| panic!("window {win}'s paint string {s:?} holds no sets"))
        .iter()
        .map(|set| {
            let name = set["name"].as_str().unwrap_or_default().to_owned();
            let ranges: Vec<[u32; 4]> = serde_json::from_value(set["ranges"].clone())
                .unwrap_or_else(|e| panic!("a set of {s:?} holds ranges that are no quads: {e}"));
            let points = set["points"].as_array().map_or(usize::MAX, Vec::len);
            (name, ranges, points)
        })
        .collect();
    Some((version, sets))
}

/// The ranges of set `name` in `painted`, `None` when it names no such set.
fn set_ranges(painted: &Painted, name: &str) -> Option<Vec<[u32; 4]>> {
    painted
        .1
        .iter()
        .find(|(n, _, _)| n == name)
        .map(|(_, ranges, _)| ranges.clone())
}

/// Asserts that `client` folded what its server published with no resync, `what` naming it.
fn assert_no_divergence(client: &SessionClient, what: &str) {
    let divergences = client.divergences();
    assert_eq!(
        divergences, 0,
        "the client's replica must fold {what} as the server published them, with no resync; \
         left is how many digests disagreed with it"
    );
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

/// Polls until a preview window of `src` other than `not` shows and a pane is bound to it, and
/// returns both. `what` names the moment.
fn wait_preview<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    src: i64,
    not: Option<i64>,
    what: &str,
) -> (i64, PaneId) {
    let win = poll_synced(
        core,
        waiter,
        &format!("premise: a preview window showing source buffer {src} {what}"),
        |c| {
            c.read_snapshot()
                .previews
                .iter()
                .find(|(win, p)| p.source_bufnr == src && Some(**win) != not)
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

/// A core previewing a document in another pane, the source's pane active.
struct Previewed<C> {
    core: C,
    waiter: FlushWaiter,
    /// The case's cwd, which holds its documents.
    cwd: PathBuf,
    /// The probe file `probe_values` writes.
    probe: PathBuf,
    /// The source's buffer number.
    src: i64,
    /// The source's pane.
    source_pane: PaneId,
    /// The preview's window.
    win: i64,
    /// The preview's pane.
    pane: PaneId,
    /// The preview's scratch buffer.
    scratch: i64,
    /// The lines the scratch holds.
    lines: Vec<String>,
}

/// Starts a core by `start`, writes `text` as `name` into its cwd, edits it in the first pane,
/// previews it in another pane and waits for the scratch to hold the page's text, the source's
/// pane staying active. The caller holds [`hold_setting`]'s lock and has written the setting.
fn previewed<C: CoreApi>(start: fn() -> Panes<C>, name: &str, text: &str) -> Previewed<C> {
    let (core, waiter, cwd, layout) = start();
    std::fs::write(cwd.join(name), text).unwrap_or_else(|e| panic!("failed to write {name}: {e}"));
    let probe = cwd.join("probe.txt");
    let source_pane = first_pane(&layout);
    let source_win = pane_window(&layout, source_pane);
    edit_in(&core, &waiter, source_win, name);
    let src =
        window_bufnr(&core, source_win).expect("edit_in returned only once the window showed it");
    let previewed = core.preview_in_other(0);
    assert_eq!(
        previewed, src,
        "premise: Preview in Another Pane from window {source_win} previews its buffer {src}; \
         left is what preview_in_other answered, 0 for none"
    );
    let (win, pane) = wait_preview(&core, &waiter, src, None, "after Preview in Another Pane");
    let scratch = scratch_of(&core, src, &probe);
    let lines = render_body_with_projection(text, &[]).text.lines;
    let p = Previewed {
        core,
        waiter,
        cwd,
        probe,
        src,
        source_pane,
        win,
        pane,
        scratch,
        lines,
    };
    p.wait_text("once previewed");
    p
}

impl<C: CoreApi> Previewed<C> {
    /// Polls until the scratch holds the page's text. `what` names the moment.
    fn wait_text(&self, what: &str) {
        let want = self.lines.clone();
        poll_until(
            &self.waiter,
            &format!(
                "premise: scratch {} of source buffer {}, {what}, to hold the page's text, {} \
                 lines; the last observation is its line count",
                self.scratch,
                self.src,
                want.len()
            ),
            || lines_of(&self.core, self.scratch, &self.probe),
            |lines| *lines == want,
        );
    }

    /// The scratch's list as core holds it, as `(tick, triples)`, `None` for none.
    fn list(&self) -> Option<(u64, Triples)> {
        self.core
            .read_snapshot()
            .search_matches
            .get(&self.scratch)
            .map(|m| {
                (
                    m.tick,
                    m.ranges.iter().map(|r| (r.line, r.start, r.end)).collect(),
                )
            })
    }

    /// Polls until the scratch's list is exactly `want`, `step` naming the step, and answers its
    /// tick.
    fn wait_list(&self, want: &[(u32, u32, u32)], step: &str) -> u64 {
        poll_synced(
            &self.core,
            &self.waiter,
            &format!(
                "scratch {}'s list to be exactly {want:?} {step}; the last observation is the list \
                 as (tick, triples), None for none",
                self.scratch
            ),
            |_| self.list(),
            |list| list.as_ref().is_some_and(|(_, r)| r == want),
        )
        .map(|(tick, _)| tick)
        .expect("the poll returned only once the list was there")
    }

    /// The newest body's version and the page ranges its text map gives `ranges`.
    fn pages(&self, ranges: &[(u32, u32, u32)]) -> (u64, Vec<[u32; 4]>) {
        let body = self
            .core
            .preview_body(self.src)
            .unwrap_or_else(|| panic!("premise: source buffer {} has a body", self.src));
        let text: Vec<TextRange> = ranges
            .iter()
            .map(|&(line, start, end)| TextRange { line, start, end })
            .collect();
        let pages = body
            .text_map
            .to_page(&body.units, &text)
            .iter()
            .map(|p| [p.first, p.last, p.start, p.end])
            .collect();
        (body.version, pages)
    }

    /// Window `win`'s string as [`painted`] reads it.
    fn painted_of(&self, win: i64) -> Option<Painted> {
        painted(&self.core.read_snapshot(), win)
    }

    /// Polls until window `win`'s string satisfies `done`, `what` saying what it must hold, and
    /// answers it.
    fn wait_painted(&self, win: i64, what: &str, done: impl Fn(&Painted) -> bool) -> Painted {
        poll_synced(
            &self.core,
            &self.waiter,
            &format!(
                "window {win}'s paint string {what}; the last observation is it as (version, \
                 [(set, ranges, points)]), None for none"
            ),
            |_| self.painted_of(win),
            |p| p.as_ref().is_some_and(&done),
        )
        .expect("the poll returned only once the string was there")
    }

    /// Polls until the preview's string names the newest body and holds exactly `matches` in
    /// `wolf-search` and `current` in `wolf-cur-search`, each as page ranges of the scratch's
    /// `(line, start, end)`, with no point. `what` names the step.
    fn wait_sets(&self, matches: &[(u32, u32, u32)], current: &[(u32, u32, u32)], what: &str) {
        let (version, search) = self.pages(matches);
        let (_, cur) = self.pages(current);
        let want = (
            version,
            vec![
                (SEARCH_SET.to_owned(), search, 0),
                (CUR_SEARCH_SET.to_owned(), cur, 0),
            ],
        );
        self.wait_painted(
            self.win,
            &format!(
                "{what} to be {want:?}: body {version}, wolf-search holding the matches {matches:?} \
                 and then wolf-cur-search the current match {current:?}, each with no point"
            ),
            |p| *p == want,
        );
    }

    /// Window `win`'s pager entry, `None` for none.
    fn pager_of(&self, win: i64) -> Option<Pager> {
        self.core.read_snapshot().pagers.get(&win).copied()
    }

    /// Polls until the preview's pager entry satisfies `done`, `what` saying what it must hold,
    /// and answers it.
    fn wait_pager(&self, what: &str, done: impl Fn(&Pager) -> bool) -> Pager {
        poll_until(
            &self.waiter,
            &format!(
                "window {}'s pager entry {what}; the last observation is the entry, None for none",
                self.win
            ),
            || self.pager_of(self.win),
            |entry| entry.as_ref().is_some_and(&done),
        )
        .expect("poll_until returned only once the window had an entry")
    }

    /// The preview's pager entry once it has one, read again [`NEGATIVE_SETTLE`] later.
    fn settled_pager(&self) -> Pager {
        self.wait_pager("to stand", |_| true);
        settle_for(&self.waiter, NEGATIVE_SETTLE);
        self.pager_of(self.win)
            .unwrap_or_else(|| panic!("window {}'s pager entry went during a settle", self.win))
    }

    /// Polls until the command line shows a `/` line that reads `text`.
    fn wait_line(&self, text: &str) {
        poll_until(
            &self.waiter,
            &format!(
                "the command line to show a / line reading {text:?}; the last observation is \
                 (active, firstc, text)"
            ),
            || {
                let snap = self.core.read_snapshot();
                (
                    snap.cmdline.active,
                    snap.cmdline.firstc.clone(),
                    snap.cmdline.text(),
                )
            },
            |(active, firstc, read)| *active && firstc == "/" && read == text,
        );
    }

    /// Polls until no command line shows.
    fn wait_line_closed(&self) {
        poll_until(
            &self.waiter,
            "the command line to close; the last observation is whether one shows",
            || self.core.read_snapshot().cmdline.active,
            |active| !active,
        );
    }

    /// Opens a `/` line with a key sent alone, and waits for it to show.
    fn open_line(&self) {
        self.core.send_input(ch('/'));
        self.wait_line("");
    }

    /// Types `c` into the open `/` line, sent alone, and waits for the line to read `line`.
    fn type_alone(&self, c: char, line: &str) {
        self.core.send_input(ch(c));
        self.wait_line(line);
    }

    /// Turns the active pane, the case's window, into a preview of its source with Preview, takes
    /// its scratch, and waits for the window to show it with the page's text. `what` names the
    /// turn.
    fn turn_to_preview(&mut self, what: &str) {
        let (win, src) = (self.win, self.src);
        self.scratch = self.core.open_preview();
        assert!(
            self.scratch > 0,
            "premise: Preview turns window {win}'s pane into a preview {what}; open_preview \
             answered {}",
            self.scratch
        );
        poll_synced(
            &self.core,
            &self.waiter,
            &format!(
                "premise: window {win} to show a preview of buffer {src} {what}, and not edit in \
                 place; the last observation is (previewed source, in place)"
            ),
            |c| {
                let snap = c.read_snapshot();
                (
                    snap.previews.get(&win).map(|v| v.source_bufnr),
                    snap.in_place.contains_key(&win),
                )
            },
            |read| *read == (Some(src), false),
        );
        self.wait_text(what);
    }

    /// Focuses the preview's pane.
    fn focus_preview(&self) {
        focus_pane_now(&self.core, &self.waiter, self.pane);
    }

    /// Ends the core.
    fn shutdown(self) {
        self.core.shutdown().expect("shutdown should be Ok");
    }
}

// --- QS1 ---------------------------------------------------------------------------------------

/// QS1.
#[test]
fn a_search_across_a_link_matches_the_text_its_page_shows() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_panes, DOC, BLOCKS);
    across_case(&p);
    p.shutdown();
}

/// QS2: QS1 through a session server, read from the client, whose replica folds it with no
/// resync.
#[test]
fn a_search_across_a_link_matches_the_text_its_page_shows_through_server() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_served_panes, DOC, BLOCKS);
    across_case(&p);
    assert_no_divergence(
        &p.core,
        "the scratch's list and core's write of the scratch",
    );
    p.shutdown();
}

/// QS1's body: over `blocks.markdown`, `/click this<CR>` typed in the preview's window gives the
/// scratch one match, bytes 0 to 10 of the line of the paragraph whose link reads `this`, and the
/// preview's string that match in `wolf-search`, as one page range on the paragraph's unit from
/// offset 0 to 10, which holds the link's text from offset 6.
fn across_case<C: CoreApi>(p: &Previewed<C>) {
    let line = p
        .lines
        .iter()
        .position(|l| l == LINK_TEXT)
        .map(|i| u32::try_from(i + 1).expect("the scratch's lines fit a u32"))
        .unwrap_or_else(|| panic!("premise: the scratch holds {LINK_TEXT:?}: {:?}", p.lines));
    let source_line = BLOCKS
        .lines()
        .position(|l| l == LINK_SOURCE)
        .map(|i| u32::try_from(i + 1).expect("the fixture's lines fit a u32"))
        .unwrap_or_else(|| panic!("premise: blocks.markdown holds {LINK_SOURCE:?}"));
    p.focus_preview();
    feed(&p.core, &format!("/{ACROSS}<CR>"));
    let end = u32::try_from(ACROSS.len()).expect("the pattern's length fits a u32");
    p.wait_list(
        &[(line, 0, end)],
        &format!("after /{ACROSS}<CR> in the preview"),
    );

    let body = p
        .core
        .preview_body(p.src)
        .unwrap_or_else(|| panic!("premise: source buffer {} has a body", p.src));
    let unit = body
        .text_map
        .unit_of(&body.units, line)
        .unwrap_or_else(|| panic!("premise: scratch line {line} belongs to a unit"));
    let link_start = u32::try_from(LINK_SOURCE.find("this").expect("the link's text is this"))
        .expect("the fixture's lines fit a u32");
    let this = body.projection.to_page(
        &body.units,
        &[SourceRange {
            line: source_line,
            start: link_start,
            end: link_start + 4,
        }],
    );
    let this: Vec<[u32; 4]> = this
        .iter()
        .map(|r| [r.first, r.last, r.start, r.end])
        .collect();
    assert_eq!(
        this,
        [[unit.first_line, unit.last_line, 6, 10]],
        "premise: the link's text `this` is bytes 6 to 10 of the rendered text of the unit of \
         scratch line {line}; left is the page range the projection gives the source's `this`, \
         right that place"
    );

    let want = vec![[unit.first_line, unit.last_line, 0, end]];
    let got = p.wait_painted(p.win, &format!("to hold {want:?} in wolf-search"), |s| {
        set_ranges(s, SEARCH_SET).as_ref() == Some(&want)
    });
    assert_eq!(
        (
            got.0,
            got.1.iter().map(|(_, _, points)| *points).sum::<usize>()
        ),
        (body.version, 0),
        "the preview's string must name the newest body {} and hold no point, since the match \
         covers text its page shows; left is the version it names and the points its sets hold",
        body.version
    );
}

// --- QS3 ---------------------------------------------------------------------------------------

/// QS3.
#[test]
fn the_scratch_takes_the_typed_list_at_each_key_typed_in_the_preview() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_panes, DOC, DOC_TEXT);
    typed_in_preview_case(&p);
    p.shutdown();
}

/// QS4: QS3 through a session server, whose client's replica folds it with no resync.
#[test]
fn the_scratch_takes_the_typed_list_at_each_key_typed_in_the_preview_through_server() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_served_panes, DOC, DOC_TEXT);
    typed_in_preview_case(&p);
    assert_no_divergence(&p.core, "the scratch's typed lists");
    p.shutdown();
}

/// QS3's body: in the preview's window, `/`, `a` and `l`, each alone, give the scratch the list
/// of the pattern typed so far at each key, and `<CR>` leaves it the list of `al`, its own.
fn typed_in_preview_case<C: CoreApi>(p: &Previewed<C>) {
    assert_eq!(
        p.lines, DOC_LINES,
        "premise: the document's page text is DOC_LINES; left is its lines"
    );
    p.focus_preview();
    p.wait_list(&[], "with no search before, as the preview shows");
    p.open_line();
    p.type_alone('a', "a");
    p.wait_list(&literal(&p.lines, "a"), "after /a typed in the preview");
    p.type_alone('l', "al");
    let al = literal(&p.lines, "al");
    p.wait_list(&al, "after /al typed in the preview");
    p.core.send_input(key(Key::Enter));
    p.wait_line_closed();
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    let pattern = probe_values(&p.core, &["getreg('/')"], &p.probe);
    assert_eq!(
        (p.list().map(|(_, r)| r), pattern),
        (Some(al), vec!["al".to_owned()]),
        "after <CR> the scratch must hold the list of al, the search it made, and @/ read al; \
         left is the list {NEGATIVE_SETTLE:?} later and @/"
    );
}

// --- QS5 ---------------------------------------------------------------------------------------

/// The document the editor pane of QS5 and QS7 searches, which holds `foo`.
const EDITOR_DOC: &str = "editor.md";

/// [`EDITOR_DOC`]'s text.
const EDITOR_TEXT: &str = "foo in the editor\n";

/// QS5.
#[test]
fn n_in_a_preview_finds_the_pattern_an_editor_pane_searched() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_panes, DOC, DOC_TEXT);
    editor_search(&p);
    n_in_preview_case(&p);
    p.shutdown();
}

/// QS6: QS5 through a session server, whose client's replica folds it with no resync.
#[test]
fn n_in_a_preview_finds_the_pattern_an_editor_pane_searched_through_server() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_served_panes, DOC, DOC_TEXT);
    editor_search(&p);
    n_in_preview_case(&p);
    assert_no_divergence(&p.core, "the scratch's list and the preview's pager");
    p.shutdown();
}

/// Edits [`EDITOR_DOC`] in the source's pane, so the preview shows another document, types
/// `/foo<CR>` there, and waits for the scratch to take its list of `foo` while the editor's
/// window is current.
fn editor_search<C: CoreApi>(p: &Previewed<C>) {
    assert_eq!(
        p.lines, DOC_LINES,
        "premise: the document's page text is DOC_LINES; left is its lines"
    );
    std::fs::write(p.cwd.join(EDITOR_DOC), EDITOR_TEXT).expect("failed to write editor.md");
    let layout = p.core.pane_layout();
    let editor_win = pane_window(&layout, p.source_pane);
    edit_in(&p.core, &p.waiter, editor_win, EDITOR_DOC);
    feed(&p.core, "/foo<CR>");
    p.wait_line_closed();
    p.wait_list(
        &literal(&p.lines, "foo"),
        "after /foo<CR> in the editor pane on another document",
    );
    let active = p.core.read_snapshot().active_win;
    assert_eq!(
        active,
        Some(editor_win),
        "the scratch must take its list of foo while the editor's window {editor_win} is \
         current, before the preview is visited; left is the window current then"
    );
}

/// QS5's body after [`editor_search`]: in the preview's pane, `n` moves the scratch's cursor from
/// the start to its first `foo`.
fn n_in_preview_case<C: CoreApi>(p: &Previewed<C>) {
    p.focus_preview();
    let before = p.settled_pager();
    assert_eq!(
        (before.line, before.col),
        (1, 0),
        "premise: the preview's cursor stands at the start of its scratch; left is (line, col)"
    );
    let (line, start, _) = literal(&p.lines, "foo")[0];
    p.core.send_input(ch('n'));
    let after = p.wait_pager("to show `n` moving the cursor off (1, 0)", |e| {
        (e.line, e.col) != (1, 0)
    });
    assert_eq!(
        (after.line, after.col),
        (line, start),
        "`n` in the preview after /foo<CR> in an editor pane must move the scratch's cursor to \
         its first foo; left is where it moved it, as (line, col)"
    );
}

// --- QS7 ---------------------------------------------------------------------------------------

/// QS7.
#[test]
fn nohlsearch_clears_the_previews_string() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_panes, DOC, DOC_TEXT);
    editor_search(&p);
    nohlsearch_case(&p);
    p.shutdown();
}

/// QS8: QS7 through a session server, whose client's replica folds it with no resync.
#[test]
fn nohlsearch_clears_the_previews_string_through_server() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_served_panes, DOC, DOC_TEXT);
    editor_search(&p);
    nohlsearch_case(&p);
    assert_no_divergence(&p.core, "the scratch's lists");
    p.shutdown();
}

/// QS7's body after [`editor_search`]: the preview's string holds the matches of `foo`, and
/// `:nohlsearch` in the editor pane gives the scratch an empty list and the preview a string of
/// the newest body with no range in either set.
fn nohlsearch_case<C: CoreApi>(p: &Previewed<C>) {
    let (version, matched) = p.pages(&literal(&p.lines, "foo"));
    p.wait_painted(
        p.win,
        &format!("premise: to hold the matches of foo {matched:?} before :nohlsearch"),
        |s| set_ranges(s, SEARCH_SET).as_ref() == Some(&matched),
    );
    ex_command(&p.core, "nohlsearch");
    p.wait_list(&[], "after :nohlsearch");
    let want = (
        version,
        vec![
            (SEARCH_SET.to_owned(), Vec::new(), 0),
            (CUR_SEARCH_SET.to_owned(), Vec::new(), 0),
        ],
    );
    let got = poll_synced(
        &p.core,
        &p.waiter,
        &format!(
            "window {}'s string after :nohlsearch to be body {version}'s with no range, {want:?}; \
             the last observation is it, None for none",
            p.win
        ),
        |_| p.painted_of(p.win),
        |s| s.as_ref() == Some(&want),
    );
    assert_eq!(
        got,
        Some(want),
        "after :nohlsearch the preview's string must hold no range in either set; None means \
         core answered no string for an empty list, so the page keeps the matches it painted"
    );
}

// --- QS9 ---------------------------------------------------------------------------------------

/// QS9. With the document in a plain pane and its preview beside it, whose cursor stands at the
/// start of the scratch, on a match of `a`, `al` and `alp`, `/`, `a`, `l` and `p` typed alone in
/// the plain pane give the scratch the typed pattern's list at each key, and the preview a string
/// of those matches with an empty `wolf-cur-search`, while the preview's pager entry stays as it
/// was, with no search line.
#[test]
fn a_pattern_typed_in_a_plain_editor_pane_paints_the_preview_beside_it() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_panes, DOC, DOC_TEXT);
    assert_eq!(
        p.lines, DOC_LINES,
        "premise: the document's page text is DOC_LINES; left is its lines"
    );
    let before = p.settled_pager();
    assert_eq!(
        (before.line, before.col, before.search),
        (1, 0, None),
        "premise: the preview's cursor stands at the start of the scratch, on `alpha`, with no \
         search line; left is (line, col, search)"
    );
    p.open_line();
    let mut typed = String::new();
    for c in ['a', 'l', 'p'] {
        typed.push(c);
        p.type_alone(c, &typed);
        let found = literal(&p.lines, &typed);
        p.wait_list(&found, &format!("after /{typed} typed in the plain pane"));
        p.wait_sets(
            &found,
            &[],
            &format!("after /{typed} typed in the plain pane"),
        );
        let entry = p.pager_of(p.win);
        assert_eq!(
            entry,
            Some(before),
            "after /{typed} typed in the plain pane the preview's pager entry must stay as it \
             was; left is it, right before the line. A search set means the preview's window \
             took a line typed in another"
        );
    }
    p.core.send_input(key(Key::Esc));
    p.wait_line_closed();
    p.shutdown();
}

// --- QS10 --------------------------------------------------------------------------------------

/// QS10. In the preview's window: after `/alpha<CR>` from the start, `wolf-cur-search` holds the
/// match the cursor lands on; after `n`, the next, the first; after `w`, which leaves the cursor
/// on that line off the match, nothing; and with `/al` typed alone, the typed match that ends at
/// the cursor, where the line would land.
#[test]
fn the_current_match_follows_n_and_the_typed_key_and_goes_when_the_cursor_leaves() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_panes, DOC, DOC_TEXT);
    assert_eq!(
        p.lines, DOC_LINES,
        "premise: the document's page text is DOC_LINES; left is its lines"
    );
    p.focus_preview();
    let alpha = literal(&p.lines, "alpha");
    assert_eq!(
        alpha,
        [(1, 0, 5), (3, 6, 11)],
        "premise: alpha matches at the start of line 1 and in line 3; left is its matches"
    );
    feed(&p.core, "/alpha<CR>");
    p.wait_line_closed();
    p.wait_sets(&alpha, &[alpha[1]], "after /alpha<CR> from the start");
    p.core.send_input(ch('n'));
    p.wait_sets(
        &alpha,
        &[alpha[0]],
        "after n, which goes on at the first match",
    );
    p.core.send_input(ch('w'));
    p.wait_pager("to show `w` moving the cursor to line 1 column 6", |e| {
        (e.line, e.col) == (1, 6)
    });
    p.wait_sets(
        &alpha,
        &[],
        "after w, with the cursor off the match on its line",
    );

    p.open_line();
    p.type_alone('a', "a");
    p.type_alone('l', "al");
    let al = literal(&p.lines, "al");
    let landing = al
        .iter()
        .copied()
        .find(|&(line, start, _)| (line, start) > (1, 6))
        .expect("premise: al matches after line 1 column 6");
    p.wait_sets(
        &al,
        &[landing],
        "with /al typed alone from line 1 column 6, the match the line would land on",
    );
    p.core.send_input(key(Key::Esc));
    p.wait_line_closed();
    p.shutdown();
}

// --- QS11 --------------------------------------------------------------------------------------

/// QS11. In the preview's window, read from its pager entry: as `/` opens, a search line not
/// moved from where it opened; after `f`, which matches `foo`, one moved with the cursor past the
/// match's end; after `z`, which leaves nothing matched, one back where it opened; after `<Esc>`,
/// no line, a landing counted that went back and no follow; after `/alpha<CR>` from the start,
/// which lands elsewhere, a landing that did not go back and a follow; and after `/zzzz<CR>`,
/// which finds nothing, a landing that went back.
#[test]
fn a_search_line_in_a_preview_reports_its_state_and_its_landing() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_panes, DOC, DOC_TEXT);
    assert_eq!(
        p.lines, DOC_LINES,
        "premise: the document's page text is DOC_LINES; left is its lines"
    );
    p.focus_preview();
    let before = p.settled_pager();
    assert_eq!(
        (before.line, before.col, before.search),
        (1, 0, None),
        "premise: the preview's cursor stands at the start of the scratch with no search line; \
         left is (line, col, search)"
    );
    let open = Some(PagerSearch { back: true });
    let moved = Some(PagerSearch { back: false });

    p.open_line();
    p.wait_pager(
        "to report a search line as `/` opens, back where it opened",
        |e| e.search == open,
    );
    p.type_alone('f', "f");
    let (line, _, end) = literal(&p.lines, "f")[0];
    p.wait_pager(
        &format!("to report the line moved, the cursor past f's end at ({line}, {end})"),
        |e| e.search == moved && (e.line, e.col) == (line, end),
    );
    p.type_alone('z', "fz");
    p.wait_pager(
        "to report the line back where it opened, at (1, 0), once fz matches nothing",
        |e| e.search == open && (e.line, e.col) == (1, 0),
    );
    p.core.send_input(key(Key::Esc));
    let escaped = p.wait_pager("to report no search line after <Esc>", |e| {
        e.search.is_none()
    });
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    let escaped = p.pager_of(p.win).unwrap_or(escaped);
    assert_eq!(
        (
            escaped.land.seq,
            escaped.land.back,
            escaped.follow,
            escaped.line,
            escaped.col
        ),
        (before.land.seq + 1, true, before.follow, 1, 0),
        "after <Esc> the entry must count one landing more, from {}, that went back, and no \
         follow, the cursor where the line opened; left is (land.seq, land.back, follow, line, \
         col) {NEGATIVE_SETTLE:?} later. A seq unchanged means the closed line was never \
         landed; back false, that the return was not reported",
        before.land.seq
    );

    let (line, start, _) = literal(&p.lines, "alpha")[1];
    feed(&p.core, "/alpha<CR>");
    let landed = p.wait_pager("to count the landing of /alpha<CR>", |e| {
        e.land.seq > escaped.land.seq
    });
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    let landed = p.pager_of(p.win).unwrap_or(landed);
    assert_eq!(
        (
            landed.land.seq,
            landed.land.back,
            landed.follow,
            landed.line,
            landed.col,
            landed.search
        ),
        (
            escaped.land.seq + 1,
            false,
            escaped.follow + 1,
            line,
            start,
            None
        ),
        "/alpha<CR> from the start must count one landing that did not go back and one follow, \
         the cursor on the match at ({line}, {start}); left is (land.seq, land.back, follow, \
         line, col, search) {NEGATIVE_SETTLE:?} later"
    );

    feed(&p.core, "/zzzz<CR>");
    let missed = p.wait_pager("to count the landing of /zzzz<CR>", |e| {
        e.land.seq > landed.land.seq
    });
    settle_for(&p.waiter, NEGATIVE_SETTLE);
    let missed = p.pager_of(p.win).unwrap_or(missed);
    assert_eq!(
        (
            missed.land.seq,
            missed.land.back,
            missed.follow,
            missed.line,
            missed.col,
            missed.search
        ),
        (landed.land.seq + 1, true, landed.follow, line, start, None),
        "/zzzz<CR>, which finds nothing, must count one landing that went back and no follow, \
         the cursor where it stood; left is (land.seq, land.back, follow, line, col, search) \
         {NEGATIVE_SETTLE:?} later"
    );
    p.shutdown();
}

// --- QS12 --------------------------------------------------------------------------------------

/// QS12. A document of [`LONG_PARAGRAPHS`] one-line paragraphs `alpha N` previewed beside a plain
/// pane, the preview's cursor on scratch line [`LONG_CURSOR`]: `/alpha<CR>` typed in the plain
/// pane on another document that holds `alpha` gives the scratch [`MATCH_LIMIT`] matches,
/// among them line [`LONG_CURSOR`]'s and not line 1's.
#[test]
fn a_scratch_list_is_cut_around_the_cursor_of_the_window_that_shows_it() {
    let _lock = hold_setting();
    set_setting(false);
    let text: String = (1..=LONG_PARAGRAPHS)
        .map(|n| format!("alpha {n}\n\n"))
        .collect();
    let p = previewed(start_panes, DOC, &text);
    assert_eq!(
        p.lines.len(),
        LONG_PARAGRAPHS as usize,
        "premise: the long document's page text is one line a paragraph; left is its line count"
    );
    p.focus_preview();
    p.settled_pager();
    feed(&p.core, &format!("{LONG_CURSOR}G"));
    p.wait_pager(&format!("to show `{LONG_CURSOR}G`"), |e| {
        e.line == LONG_CURSOR
    });
    focus_pane_now(&p.core, &p.waiter, p.source_pane);
    std::fs::write(p.cwd.join(EDITOR_DOC), "alpha in the editor\n").expect("failed to write");
    let layout = p.core.pane_layout();
    edit_in(
        &p.core,
        &p.waiter,
        pane_window(&layout, p.source_pane),
        EDITOR_DOC,
    );
    feed(&p.core, "/alpha<CR>");
    p.wait_line_closed();
    let lines = poll_synced(
        &p.core,
        &p.waiter,
        &format!(
            "scratch {}'s list of alpha to hold {MATCH_LIMIT} matches; the last observation is \
             its count, None for no list",
            p.scratch
        ),
        |_| {
            p.list()
                .map(|(_, r)| r.iter().map(|&(line, _, _)| line).collect::<Vec<_>>())
        },
        |lines| lines.as_ref().is_some_and(|l| l.len() == MATCH_LIMIT),
    )
    .expect("the poll returned only once the list was there");
    let held = (lines.contains(&LONG_CURSOR), lines.contains(&1));
    assert_eq!(
        held,
        (true, false),
        "the scratch's list of {MATCH_LIMIT} must be cut around the preview's cursor on line \
         {LONG_CURSOR}, so it holds that line and not line 1; left is whether it holds each, its \
         lines running from {:?} to {:?}. (true, true) means the list was cut around line 1",
        lines.iter().min(),
        lines.iter().max()
    );
    p.shutdown();
}

// --- QS13 --------------------------------------------------------------------------------------

/// QS13. After `/alpha<CR>` and then `:nohlsearch` in the preview, closing the preview's pane
/// drops the scratch's list from core, and previewing the source again in another pane shows the
/// same scratch and gives it its list again with no new search.
#[test]
fn a_scratch_shown_again_takes_its_list_again() {
    let _lock = hold_setting();
    set_setting(false);
    let p = previewed(start_panes, DOC, DOC_TEXT);
    p.focus_preview();
    feed(&p.core, "/alpha<CR>");
    p.wait_line_closed();
    p.wait_list(
        &literal(&p.lines, "alpha"),
        "after /alpha<CR> in the preview",
    );
    ex_command(&p.core, "nohlsearch");
    p.wait_list(&[], "after :nohlsearch");
    ex_command(&p.core, "close");
    poll_synced(
        &p.core,
        &p.waiter,
        &format!(
            "premise: after :close in the preview's pane, no preview window of source buffer {} \
             and no list of scratch {}; the last observation is (previewed, list)",
            p.src, p.scratch
        ),
        |c| {
            let snap = c.read_snapshot();
            let previewed = snap.previews.values().any(|v| v.source_bufnr == p.src);
            (previewed, snap.search_matches.contains_key(&p.scratch))
        },
        |&(previewed, listed)| !previewed && !listed,
    );
    focus_pane_now(&p.core, &p.waiter, p.source_pane);
    let again = p.core.preview_in_other(0);
    assert_eq!(
        again, p.src,
        "premise: Preview in Another Pane from the source's pane previews buffer {} again; left \
         is what preview_in_other answered, 0 for none",
        p.src
    );
    wait_preview(&p.core, &p.waiter, p.src, Some(p.win), "previewed again");
    let scratch = scratch_of(&p.core, p.src, &p.probe);
    assert_eq!(
        scratch, p.scratch,
        "premise: the preview made again shows the scratch the closed one showed; left is its \
         scratch"
    );
    p.wait_list(
        &[],
        "once the scratch shows again, the list it sent before its window closed",
    );
    p.shutdown();
}

// --- QS14 --------------------------------------------------------------------------------------

/// QS14. With the setting on, over `blocks.markdown` in one pane: as a preview, after
/// `/click this<CR>` in it, the pane's string holds QS1's range; after Edit, in place, a string
/// with no range, since the source does not match across its link's markup; after Preview again,
/// QS1's range.
#[test]
fn a_pane_that_turns_from_a_preview_to_edit_in_place_and_back_answers_each_kinds_matches() {
    let _lock = hold_setting();
    set_setting(true);
    let (core, waiter, cwd, layout) = start_panes();
    std::fs::write(cwd.join(DOC), BLOCKS).expect("failed to write doc.md");
    let pane = first_pane(&layout);
    let win = pane_window(&layout, pane);
    edit_in(&core, &waiter, win, DOC);
    let src = window_bufnr(&core, win).expect("edit_in returned only once the window showed it");
    let mut p = Previewed {
        core,
        waiter,
        probe: cwd.join("probe.txt"),
        cwd,
        src,
        source_pane: pane,
        win,
        pane,
        scratch: 0,
        lines: render_body_with_projection(BLOCKS, &[]).text.lines,
    };
    let line = p
        .lines
        .iter()
        .position(|l| l == LINK_TEXT)
        .map(|i| u32::try_from(i + 1).expect("the scratch's lines fit a u32"))
        .unwrap_or_else(|| panic!("premise: the scratch holds {LINK_TEXT:?}"));
    let end = u32::try_from(ACROSS.len()).expect("the pattern's length fits a u32");

    p.turn_to_preview("first");
    feed(&p.core, &format!("/{ACROSS}<CR>"));
    p.wait_line_closed();
    p.wait_list(&[(line, 0, end)], "after /click this<CR> in the preview");
    let (_, want) = p.pages(&[(line, 0, end)]);
    p.wait_painted(
        win,
        &format!("as a preview to hold {want:?} in wolf-search"),
        |s| set_ranges(s, SEARCH_SET).as_ref() == Some(&want),
    );

    let edited = p.core.edit_source();
    assert_eq!(
        edited, src,
        "premise: Edit turns the preview's pane back to its source {src}; edit_source answered \
         {edited}"
    );
    poll_synced(
        &p.core,
        &p.waiter,
        &format!(
            "window {win}, edited in place again, to have a frame and a string holding no range, \
             since the source does not match {ACROSS:?}; the last observation is (previewed, \
             framed, string), None for no string"
        ),
        |c| {
            let snap = c.read_snapshot();
            (
                snap.previews.contains_key(&win),
                snap.in_place_frame(win).is_some(),
                painted(&snap, win),
            )
        },
        |(previewed, framed, s)| {
            !*previewed
                && *framed
                && s.as_ref()
                    .is_some_and(|s| s.1.iter().all(|(_, ranges, _)| ranges.is_empty()))
        },
    );

    p.turn_to_preview("again");
    p.wait_painted(
        win,
        &format!("as a preview again to hold {want:?} in wolf-search"),
        |s| set_ranges(s, SEARCH_SET).as_ref() == Some(&want),
    );
    p.shutdown();
}
