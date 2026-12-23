//! Integration tests of the tentative match a search pattern typed in a window that shows its
//! edit-in-place page publishes, by `specs/edit-in-place.md#the-tentative-match`, against a real,
//! hermetic Neovim: the matches of the pattern typed so far with the current one after the cursor
//! for `/` and before it for `?`, as `'wrapscan'` says; the pattern up to an unescaped
//! terminator, and one that does not compile; `<Esc>`, which sends the search's own matches with
//! a scroll back, and `<CR>`, which moves the cursor; `'incsearch'` and `'inccommand'` held off
//! while such a line is open, and a plain pane's left as they are; the current match inside the
//! active range as a window-local match; and `'hlsearch'` off. IS1 also runs through a session
//! server, as IS10.
//!
//! Every case writes the edit-in-place setting before it starts its core, so it holds
//! [`hold_setting`]'s lock for its whole run, and every read is of the case's own buffer, since
//! the first pane's window shows the startup buffer in place before the case's `:e`. A count that
//! must stay at zero, and a presentation that must not change, is read after [`sync_settle`] for
//! [`NEGATIVE_SETTLE`].
//!
//! A command line is open while a case reads Neovim, and [`probe_values`] types a `:` line of its
//! own, so a case reads Neovim during the line through the autocommand [`watch_lines`] defines,
//! which runs after `init.lua`'s on each change. A case waits for the send of a line's last change
//! by its `seq`: [`type_pattern`] waits for the first change's send, then for one more per
//! character after it, and [`escape`] for the send `<Esc>` makes. Each case starts with no
//! tentative match, and each wait names the send it waits for.
//!
//! IS2 to IS8 and IS11 run in process alone: what they assert is what Neovim sends and core folds,
//! which a client relays as IS10 shows.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim from the repository root.
//!
//! - P1: Wolf's runtime starts with `'incsearch'` on, `'inccommand'` `nosplit`, and `'hlsearch'`
//!   and `'wrapscan'` on (IS6, IS7, IS2). `nix develop --command tools/nvim-probe.sh --ui 40x8
//!   --wolf --only '' --eval '[&incsearch, &inccommand, &hlsearch, &wrapscan]'` printed
//!   `[1,"nosplit",1,1]`.
//! - P2: `CmdlineChanged` fires for each typed character with `getcmdline()` the line so far, and
//!   for the outer line once a nested `<C-r>=` line closes (the waits, IS5's count, IS6). `nix
//!   develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --ex 'let g:seen = []' --ex
//!   'autocmd CmdlineChanged * call add(g:seen, getcmdtype() .. getcmdline())' --keys
//!   '/a<C-r>=1<CR>b' --keys '<Esc>' --eval 'g:seen'` printed `["/a","=1","/a1","/a1b"]`.
//! - P3: with `'incsearch'` on, `line('.')` in `CmdlineChanged` reads the line of a match of the
//!   pattern by its third character, so IS1's unchanged cursor tells the hold from its absence.
//!   `nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --ex 'call setline(1,
//!   ["alpha one and alpha two", "", "The second unit holds alpha."])' --ex 'call cursor(1, 15)'
//!   --ex 'let g:seen = []' --ex 'autocmd CmdlineChanged * call add(g:seen, getcmdline() .. ":"
//!   .. line(".") .. ":" .. col("."))' --keys '/alp' --keys '<Esc>' --eval 'g:seen'` printed
//!   `["a:1:15","al:1:15","alp:3:26"]`.
//! - P4: Neovim's own search reads `?a\?b` as `a?b` and `/a\/b/e` as `a\/b`, which IS3 expects of
//!   the tentative pattern. `nix develop --command tools/nvim-probe.sh --ex 'call setline(1, ["x",
//!   "ab", "a?b", "a/b", "a[/]b", "zz"])' --keys 'G' --keys '?a\?b<CR>' --eval '[line("."),
//!   getreg("/")]' --keys 'gg' --keys '/a[/]b<CR>' --eval '[line("."), getreg("/")]' --keys 'gg'
//!   --keys '/a\/b/e<CR>' --eval '[line("."), col("."), getreg("/")]'` printed `[3,"a?b"]`,
//!   `[4,"a[/]b"]` and `[4,3,"a\\/b"]`.
//! - P5: with Wolf's runtime, `:%s/zeta/X` typed and not run over a buffer whose `zeta` lies far
//!   below the window redraws the window's rows while either `'incsearch'` or `'inccommand'` is
//!   on, and redraws none while both are off (IS7). `for opts in 'set inccommand=nosplit
//!   incsearch' 'set inccommand= incsearch' 'set inccommand=nosplit noincsearch' 'set inccommand=
//!   noincsearch'; do nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only
//!   grid_line,win_viewport --ex 'call setline(1, map(range(1, 60), {i, v -> v == 51 ? "para 26
//!   zeta" : "para " .. v}))' --ex "$opts" --keys 5G --eval '"typed"' --keys ':%s/zeta/X' --eval
//!   '"esc"' --keys '<Esc>'; done` printed, after `"typed"`, rows 0 to 7 as lines 48 to 55 for
//!   each of the first three, row 3 reading `26 X` with `'inccommand'` on, and nothing for the
//!   last.
//! - P6: a window-local match added in `CmdlineChanged` reaches the grid in that key's flush only
//!   when `nvim__redraw` flushes the window (IS8). `for r in 0 1; do nix develop --command
//!   tools/nvim-probe.sh --ui 40x6 --wolf --hl --only grid_line,cmdline_show,flush --ex 'call
//!   setline(1, ["alpha one", "", "beta"])' --ex 'set noincsearch' --ex "let g:r = $r" --ex
//!   'autocmd CmdlineChanged * call matchaddpos("CurSearch", [[1, 1, len(getcmdline())]], 10, -1)
//!   | if g:r | call v:lua.vim.api.nvim__redraw({"win": win_getid(), "valid": v:true, "flush":
//!   v:true}) | endif' --eval '"typed"' --keys '/al' --eval '"after"'; done` printed, with 0,
//!   `cmdline_show` and `flush`, then `grid_line 2 0 0 [["al",59]]` only in the probe's own flush
//!   after the step; with 1, each key's `grid_line` before its `cmdline_show` and `flush`.
//! - P7: a Markdown window of Wolf's runtime holds no match of its own, so IS8 reads `[]` once
//!   the line closes. `nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --ex
//!   'edit doc.md' --ex 'call setline(1, ["# Search", "", "alpha one"])' --eval 'getmatches()'`
//!   printed `[]`.
//! - P8: Neovim drops the keys typed after a `<C-c>` closes a `/` line, those of a later
//!   `nvim_input` too, until a request such as an `nvim_eval` reaches it, so IS6 makes one through
//!   `list_buffers` before it reads `'incsearch'`. `nix develop --command tools/nvim-probe.sh --ex
//!   'call setline(1, ["alpha", "beta"])' --keys '/alp<C-c>' --keys ':let g:a = 1<CR>' --eval
//!   'len(getbufinfo({"buflisted": 1}))' --keys ':let g:b = 1<CR>' --eval '[get(g:, "a", 0),
//!   get(g:, "b", 0)]'` printed `1` and `[0,1]`, and with `/alp<Esc>` for `/alp<C-c>` it printed
//!   `1` and `[1,1]`.
//!
//! | ID | Test |
//! | --- | --- |
//! | IS1 | [`typing_a_pattern_publishes_its_matches_with_the_first_after_the_cursor_current`] |
//! | IS2 | [`a_backward_pattern_marks_the_last_before_the_cursor_and_wraps_as_wrapscan_says`] |
//! | IS3 | [`the_pattern_ends_at_an_unescaped_terminator_and_an_invalid_one_finds_none`] |
//! | IS4 | [`escape_sends_the_searchs_own_matches_with_a_scroll_back`] |
//! | IS5 | [`return_moves_the_cursor_and_the_frame_to_the_match_and_sends_the_own_matches`] |
//! | IS6 | [`incsearch_is_held_off_only_while_a_line_from_the_page_is_open`] |
//! | IS7 | [`a_colon_line_from_the_page_holds_both_options_and_changes_no_row`] |
//! | IS8 | [`a_current_match_in_the_active_range_is_a_window_local_match_while_the_line_is_open`] |
//! | IS10 | IS1's test with the suffix `_through_server` |
//! | IS11 | [`with_nohlsearch_only_the_current_match_is_sent`] |

mod common;

use std::cell::Cell;
use std::path::PathBuf;
use std::time::Duration;

use common::{
    count_notifications, ctrl, ex_command, feed, flip, hold_setting, key, notification_count,
    pane_window, poll_layout, poll_synced, poll_until, probe_values, set_setting, start_panes,
    start_served_panes, sync_settle, FlushWaiter, Panes,
};
use wolf_core::markdown::presentation::{build, Presentation};
use wolf_core::markdown::projection::{
    search_paint, ScrollTo, SourceRange, CURRENT_SET, SEARCH_SET,
};
use wolf_core::{CoreApi, EditMode, Key, SessionClient, TentativeMatch};

/// How long a change that must not happen is given to happen anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The Markdown file every case's start writes into its cwd.
const DOC: &str = "doc.md";

/// The file [`watch_lines`]'s autocommand writes into the case's cwd.
const LINE_FILE: &str = "line.txt";

/// Most cases' text: one-line plain paragraphs, each with a blank line after it but the last, so
/// its units are `1-2`, `3-4` and so on to `11-12`, then `13-13`. No line wraps at the default
/// width.
const DOC_TEXT: &str = "# Search\n\nalpha one and alpha two\n\nThe second unit holds alpha.\n\n\
                        alpha three\n\nbeta nine\n\na/b and a?b stand here.\n\nalph bravo\n";

/// The text of the heading every case's document opens with, which a body rendered from it holds.
const HEADING: &str = "Search";

/// Every `alp` of [`DOC_TEXT`], in buffer order, as `(line, start, end)`.
const ALPS: [(u32, u32, u32); 5] = [(3, 0, 3), (3, 14, 17), (5, 22, 25), (7, 0, 3), (13, 0, 3)];

/// Every `alpha` of [`DOC_TEXT`], in buffer order.
const ALPHAS: [(u32, u32, u32); 4] = [(3, 0, 5), (3, 14, 19), (5, 22, 27), (7, 0, 5)];

/// The one `bet` of [`DOC_TEXT`].
const BET: (u32, u32, u32) = (9, 0, 3);

/// The one `a/b` of [`DOC_TEXT`].
const A_SLASH_B: (u32, u32, u32) = (11, 0, 3);

/// The one `a?b` of [`DOC_TEXT`].
const A_QUERY_B: (u32, u32, u32) = (11, 8, 11);

/// IS7's text: [`HEADING`], then thirty one-line paragraphs, `para 1` to `para 30`, each but the
/// last with a blank line after it, so paragraph `k` is line `2k + 1`; paragraph 25, line 51, far
/// below the default window's rows, holds the only `zeta`.
fn zeta_text() -> String {
    let paragraphs: Vec<String> = (1..=30)
        .map(|k| {
            if k == 25 {
                format!("para {k} zeta")
            } else {
                format!("para {k}")
            }
        })
        .collect();
    format!("# {HEADING}\n\n{}\n", paragraphs.join("\n\n"))
}

/// A started case: its core, its waiter, its cwd holding [`DOC`], its first pane's window, and
/// the largest tentative `seq` it has seen published.
struct Case<C> {
    core: C,
    waiter: FlushWaiter,
    cwd: PathBuf,
    win: i64,
    seen: Cell<u64>,
}

/// Writes the setting `on`, starts a core from `start`, writes `text` into its cwd as [`DOC`]
/// and waits for the first pane's mode, which must be the setting's. The caller holds
/// [`hold_setting`]'s lock.
fn start_case<C: CoreApi>(on: bool, start: fn() -> Panes<C>, text: &str) -> Case<C> {
    set_setting(on);
    let (core, waiter, cwd, layout) = start();
    std::fs::write(cwd.join(DOC), text).expect("failed to write doc.md");
    let pane = layout
        .active
        .expect("the starter returned only with an active first pane");
    let win = pane_window(&layout, pane);
    let layout = poll_layout(&core, &waiter, "the first pane to have a mode", |l| {
        l.pane(pane).and_then(|p| p.edit_mode).is_some()
    });
    let mode = layout.pane(pane).and_then(|p| p.edit_mode);
    let expected = if on {
        EditMode::InPlace
    } else {
        EditMode::Plain
    };
    assert_eq!(
        mode,
        Some(expected),
        "premise: the setting {on} gives the first pane {expected:?}"
    );
    Case {
        core,
        waiter,
        cwd,
        win,
        seen: Cell::new(0),
    }
}

/// Edits [`DOC`] in window `win`, the current one, and waits for the window's frame of it, whose
/// body holds [`HEADING`]. Returns the buffer number.
fn open_framed<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64) -> i64 {
    ex_command(core, &format!("e {DOC}"));
    let b = poll_until(
        waiter,
        &format!("premise: window {win} to show {DOC}"),
        || {
            core.read_snapshot()
                .win_buffers
                .get(&win)
                .filter(|b| b.path.as_ref().is_some_and(|p| p.ends_with(DOC)))
                .map(|b| b.bufnr)
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the window showed the document");
    poll_synced(
        core,
        waiter,
        &format!("premise: window {win}'s frame of buffer {b}, its body holding {HEADING:?}"),
        |c| {
            c.read_snapshot()
                .in_place_frame(win)
                .filter(|(frame, _)| frame.source_bufnr == b)
                .map(|(frame, body)| (frame.body_version, body.body.contains(HEADING)))
        },
        |read| read.is_some_and(|(_, heading)| heading),
    );
    b
}

/// A source range from `(line, start, end)`.
fn range((line, start, end): (u32, u32, u32)) -> SourceRange {
    SourceRange { line, start, end }
}

/// A buffer's published matches: their `(line, start, end)` triples and their tentative match.
type Published = (Vec<(u32, u32, u32)>, Option<TentativeMatch>);

/// Buffer `bufnr`'s published matches as [`Published`], `None` for none.
fn published<C: CoreApi>(core: &C, bufnr: i64) -> Option<Published> {
    core.read_snapshot().search_matches.get(&bufnr).map(|m| {
        (
            m.ranges.iter().map(|r| (r.line, r.start, r.end)).collect(),
            m.tentative,
        )
    })
}

/// What a tentative match says, for comparing: its window, its current match and where it scrolls.
type Told = (i64, Option<SourceRange>, ScrollTo);

/// `published`'s triples and what its tentative match says, `None` for none.
fn told(published: &Published) -> (Vec<(u32, u32, u32)>, Option<Told>) {
    let (ranges, tentative) = published;
    (
        ranges.clone(),
        tentative.map(|t| (t.win, t.current, t.scroll.to)),
    )
}

/// Polls until buffer `bufnr`'s published matches carry a tentative match `done` accepts, `step`
/// naming the send, and answers them. Records the match's `seq` as the case's last seen.
fn wait_send<C: CoreApi>(
    case: &Case<C>,
    bufnr: i64,
    step: &str,
    done: impl Fn(&TentativeMatch) -> bool,
) -> Published {
    let read = poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "buffer {bufnr}'s matches to carry the tentative match {step}; the last observation \
             is the matches as triples and their tentative match"
        ),
        |c| published(c, bufnr),
        |read| {
            read.as_ref()
                .and_then(|(_, t)| t.as_ref())
                .is_some_and(&done)
        },
    )
    .expect("the poll returned only once the matches were there");
    if let Some(t) = &read.1 {
        case.seen.set(case.seen.get().max(t.scroll.seq));
    }
    read
}

/// Opens a `kind` command line, types `pattern` into it and waits until buffer `bufnr`'s matches
/// carry the send of its last change: a `"match"` send above the case's last seen `seq` for the
/// first character, then one more `seq` for each character after it (premise P2). Answers the
/// matches then.
fn type_pattern<C: CoreApi>(case: &Case<C>, bufnr: i64, kind: char, pattern: &str) -> Published {
    let mut chars = pattern.chars();
    let first = chars
        .next()
        .expect("type_pattern types at least one character");
    let rest: String = chars.collect();
    let after = case.seen.get();
    feed(&case.core, &format!("{kind}{first}"));
    let (_, sent) = wait_send(
        case,
        bufnr,
        &format!("of {kind}{first}, to Match with a seq above {after}"),
        |t| t.scroll.seq > after && matches!(t.scroll.to, ScrollTo::Match { .. }),
    );
    let first_seq = sent.map_or(after, |t| t.scroll.seq);
    if rest.is_empty() {
        return published(&case.core, bufnr).expect("wait_send returned only once they were there");
    }
    feed(&case.core, &rest);
    let last = first_seq + rest.chars().count() as u64;
    wait_send(
        case,
        bufnr,
        &format!("of {kind}{pattern}, seq {last}, one send for each character after the first"),
        |t| t.scroll.seq >= last,
    )
}

/// Types `<Esc>` and waits until buffer `bufnr`'s matches carry the send it makes, to `Back` with
/// a `seq` above the case's last seen. Answers the matches then.
fn escape<C: CoreApi>(case: &Case<C>, bufnr: i64) -> Published {
    let after = case.seen.get();
    feed(&case.core, "<Esc>");
    wait_send(
        case,
        bufnr,
        &format!("that <Esc> sends, to Back with a seq above {after}"),
        |t| t.scroll.to == ScrollTo::Back && t.scroll.seq > after,
    )
}

/// Polls until buffer `bufnr`'s published matches carry no tentative match and their triples are
/// `want`, `step` naming the step.
fn wait_own<C: CoreApi>(case: &Case<C>, bufnr: i64, want: &[(u32, u32, u32)], step: &str) {
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "buffer {bufnr}'s matches to be exactly {want:?} with no tentative match {step}; the \
             last observation is the matches as triples and their tentative match"
        ),
        |c| published(c, bufnr),
        |read| {
            read.as_ref()
                .is_some_and(|(ranges, t)| t.is_none() && ranges == want)
        },
    );
}

/// Defines the autocommand that writes, at each change of a `/` or `?` command line, or of a `:`
/// line that starts `%s/`, the line's type and text, `line('.')`, `col('.')`, `&incsearch`,
/// `&inccommand` and `getmatches()` as JSON, one a line, to the case's [`LINE_FILE`].
fn watch_lines<C: CoreApi>(case: &Case<C>) {
    ex_command(
        &case.core,
        &format!(
            "autocmd CmdlineChanged * if getcmdtype() =~# '[/?]' || getcmdline() =~# '^%s/' | \
             call writefile([getcmdtype() .. getcmdline(), line('.'), col('.'), &incsearch, \
             &inccommand, json_encode(getmatches())], '{}') | endif",
            case.cwd.join(LINE_FILE).display()
        ),
    );
}

/// What [`watch_lines`]'s autocommand wrote at one change.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LineRead {
    /// The line's type and text, as `/alp`.
    line: String,
    /// `line('.')` and `col('.')`.
    cursor: (String, String),
    /// `&incsearch`.
    incsearch: String,
    /// `&inccommand`.
    inccommand: String,
    /// `getmatches()` as JSON.
    matches: String,
}

/// Removes the case's [`LINE_FILE`], so a read waits for a change after it.
fn forget_line<C: CoreApi>(case: &Case<C>) {
    let _ = std::fs::remove_file(case.cwd.join(LINE_FILE));
}

/// Polls the case's [`LINE_FILE`] until the autocommand wrote it at the change that made the line
/// read `line`, and answers what it wrote.
fn line_read<C: CoreApi>(case: &Case<C>, line: &str) -> LineRead {
    let path = case.cwd.join(LINE_FILE);
    let read = poll_until(
        &case.waiter,
        &format!(
            "the autocommand to write {} at the change that made the command line read {line:?}; \
             the last observation is the file's lines",
            path.display()
        ),
        || {
            std::fs::read_to_string(&path)
                .map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
                .unwrap_or_default()
        },
        |lines| lines.len() == 6 && lines[0] == line,
    );
    LineRead {
        line: read[0].clone(),
        cursor: (read[1].clone(), read[2].clone()),
        incsearch: read[3].clone(),
        inccommand: read[4].clone(),
        matches: read[5].clone(),
    }
}

/// Window `win`'s presentation in `core`'s snapshot, focused. Panics when `build` answers none.
fn presented<C: CoreApi>(core: &C, win: i64) -> Presentation {
    let snap = core.read_snapshot();
    let json = build(&snap, win, true)
        .unwrap_or_else(|| panic!("build answered no presentation for window {win}"));
    serde_json::from_str(&json)
        .unwrap_or_else(|e| panic!("build's presentation does not parse: {e}\n{json}"))
}

/// Each line of `p`, its runs' text joined and trimmed at the end.
fn line_texts(p: &Presentation) -> Vec<String> {
    p.lines
        .iter()
        .map(|runs| {
            runs.iter()
                .map(|run| run.text.as_str())
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect()
}

/// The background of the run of line `row` of `p` that covers column `col`, `None` for none.
fn background_at(p: &Presentation, row: usize, col: usize) -> Option<String> {
    p.lines
        .get(row)?
        .iter()
        .find(|run| run.col <= col && col < run.col + run.cells)?
        .bg
        .clone()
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

/// IS1.
#[test]
fn typing_a_pattern_publishes_its_matches_with_the_first_after_the_cursor_current() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    first_after_case(&case);
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS10: IS1 through a session server, and the client's replica never diverged from the
/// server's.
#[test]
fn typing_a_pattern_publishes_its_matches_with_the_first_after_the_cursor_current_through_server() {
    let _lock = hold_setting();
    let case = start_case(true, start_served_panes, DOC_TEXT);
    first_after_case(&case);
    assert_no_divergence(&case.core, "the tentative matches");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS1's body: from the start of line 3's second `alp`, typing `/alp` publishes every `alp` with
/// the next one, line 5's, current and a scroll to it, outside the active range, while the
/// cursor reads where it stood; and nothing from the `/` to `<Esc>` sends a `wolf_refit`.
fn first_after_case<C: CoreApi>(case: &Case<C>) {
    let Case {
        core,
        waiter,
        cwd,
        win,
        ..
    } = case;
    let win = *win;
    let b = open_framed(core, waiter, win);
    watch_lines(case);
    ex_command(core, "call cursor(3, 15)");
    count_notifications(core);
    forget_line(case);

    let sent = type_pattern(case, b, '/', "alp");
    let want = (
        ALPS.to_vec(),
        Some((win, Some(range((5, 22, 25))), ScrollTo::Match { row: None })),
    );
    assert_eq!(
        told(&sent),
        want,
        "/alp typed from line 3, column 14, must publish every alp of buffer {b} with the first \
         that starts after the cursor, line 5's, current, and a scroll to it with no row, since \
         line 5 lies outside the active range 3-4; left is the matches and what the tentative \
         match says as (window, current, scroll). Line 3's alp at 14 as current is one that \
         starts at the cursor"
    );
    let read = line_read(case, "/alp");
    assert_eq!(
        read.cursor,
        ("3".to_owned(), "15".to_owned()),
        "while /alp is typed the cursor must stay on line 3, column 15; left is line('.') and \
         col('.') at the last change. Another line is Neovim's own incremental search moving it \
         (premise P3)"
    );

    escape(case, b);
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let refits = notification_count(core, "wolf_refit", &cwd.join("count.txt"));
    assert_eq!(
        refits, 0,
        "typing /alp and <Esc> must send no wolf_refit, since the cursor, the active range and \
         the frame stay as they were; left is how many Neovim sent"
    );
}

/// IS2: `?alp` from line 5's `alpha` marks line 3's second `alp`; from line 1, column 0, it wraps
/// to the buffer's last; and after `:set nowrapscan` it marks none, with the list unchanged.
#[test]
fn a_backward_pattern_marks_the_last_before_the_cursor_and_wraps_as_wrapscan_says() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let win = *win;
    let b = open_framed(core, waiter, win);

    let steps = [
        (
            "call cursor(5, 23)",
            "from line 5, column 22",
            Some((3, 14, 17)),
            "the last alp that starts before the cursor, line 3's second",
        ),
        (
            "call cursor(1, 1)",
            "from line 1, column 0",
            Some((13, 0, 3)),
            "the buffer's last alp, since none starts before the cursor and 'wrapscan' is on",
        ),
        (
            "set nowrapscan",
            "from line 1, column 0 after :set nowrapscan",
            None,
            "none, since none starts before the cursor and 'wrapscan' is off",
        ),
    ];
    for (setup, from, current, which) in steps {
        ex_command(core, setup);
        let sent = type_pattern(&case, b, '?', "alp");
        assert_eq!(
            told(&sent),
            (
                ALPS.to_vec(),
                Some((win, current.map(range), ScrollTo::Match { row: None }))
            ),
            "?alp typed {from} must publish every alp of buffer {b} with {which} current; left \
             is the matches and what the tentative match says as (window, current, scroll)"
        );
        escape(&case, b);
    }
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS3: from line 1, column 0, `/alp/e` publishes `alp`'s matches and current, `/a\/b` those of
/// the text `a/b`, `?a\?b` those of `a?b`, and `/\(` none and no current, with no error shown.
/// Each line closes by `<Esc>`, so Neovim's own search never runs.
#[test]
fn the_pattern_ends_at_an_unescaped_terminator_and_an_invalid_one_finds_none() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let win = *win;
    let b = open_framed(core, waiter, win);
    ex_command(core, "call cursor(1, 1)");

    let steps = [
        (
            '/',
            "alp/e",
            ALPS.to_vec(),
            Some(ALPS[0]),
            "alp, the pattern ending at the unescaped / before the offset",
        ),
        (
            '/',
            "a\\/b",
            vec![A_SLASH_B],
            Some(A_SLASH_B),
            "the text a/b, the escaped / standing for itself",
        ),
        (
            '?',
            "a\\?b",
            vec![A_QUERY_B],
            Some(A_QUERY_B),
            "the text a?b, the escaped ? standing for itself in a ? line, and current by the \
             wrap to the buffer's last",
        ),
        (
            '/',
            "\\(",
            Vec::new(),
            None,
            "nothing, since the pattern does not compile",
        ),
    ];
    for (kind, pattern, ranges, current, what) in steps {
        let sent = type_pattern(&case, b, kind, pattern);
        assert_eq!(
            told(&sent),
            (
                ranges,
                Some((win, current.map(range), ScrollTo::Match { row: None }))
            ),
            "{kind}{pattern} typed from line 1, column 0 must publish the matches of {what}; \
             left is the matches and what the tentative match says as (window, current, scroll)"
        );
        escape(&case, b);
    }
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let toast = toast_text(core);
    assert!(
        !toast.contains("E54") && !toast.contains("Error"),
        "a typed pattern that does not compile must show the user no error; the toast reads \
         {toast:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// The text of every toast message the snapshot holds, its lines joined with `\n`.
fn toast_text<C: CoreApi>(core: &C) -> String {
    core.read_snapshot()
        .toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// IS4: after `/alpha<CR>` and `/bet`, `<Esc>` publishes `alpha`'s matches again with no current
/// match, a scroll back and a `seq` above `/bet`'s last, and the window's string holds an empty
/// current set and that scroll back.
#[test]
fn escape_sends_the_searchs_own_matches_with_a_scroll_back() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let win = *win;
    let b = open_framed(core, waiter, win);
    ex_command(core, "call cursor(1, 1)");
    feed(core, "/alpha<CR>");
    wait_own(&case, b, &ALPHAS, "after /alpha<CR>");

    let typed = type_pattern(&case, b, '/', "bet");
    assert_eq!(
        told(&typed),
        (
            vec![BET],
            Some((win, Some(range(BET)), ScrollTo::Match { row: None }))
        ),
        "premise: /bet typed after /alpha<CR> publishes line 9's bet as the list and current; \
         left is the matches and what the tentative match says"
    );
    let typed_seq = typed.1.map_or(0, |t| t.scroll.seq);

    let back = escape(&case, b);
    let back_seq = back.1.map_or(0, |t| t.scroll.seq);
    assert_eq!(
        (told(&back), back_seq > typed_seq),
        ((ALPHAS.to_vec(), Some((win, None, ScrollTo::Back))), true),
        "<Esc> after /bet must publish /alpha's own matches again with no current match and a \
         scroll back, at a seq above /bet's last, {typed_seq}; left is the matches, what the \
         tentative match says and whether its seq, {back_seq}, rose. bet's matches mean <Esc> \
         sent nothing"
    );

    let paint = poll_synced(
        core,
        waiter,
        &format!("window {win}'s string to carry the scroll of seq {back_seq}"),
        |c| search_paint(&c.read_snapshot(), win),
        |paint| {
            paint.as_deref().is_some_and(|p| {
                serde_json::from_str::<serde_json::Value>(p)
                    .is_ok_and(|v| v["scroll"]["seq"].as_u64() == Some(back_seq))
            })
        },
    )
    .expect("the poll returned only once the string was there");
    let value: serde_json::Value =
        serde_json::from_str(&paint).unwrap_or_else(|e| panic!("{paint:?} does not parse: {e}"));
    let names: Vec<Option<&str>> = value["sets"]
        .as_array()
        .map(|sets| sets.iter().map(|s| s["name"].as_str()).collect())
        .unwrap_or_default();
    assert_eq!(
        (
            names,
            value["sets"][1]["ranges"].clone(),
            value["scroll"].clone()
        ),
        (
            vec![Some(SEARCH_SET), Some(CURRENT_SET)],
            serde_json::json!([]),
            serde_json::json!({ "seq": back_seq, "to": "back", "row": null })
        ),
        "after <Esc>, window {win}'s string must hold the search set and an empty current set, \
         and the scroll back; left is its set names, the current set's ranges and its scroll \
         member. The string is {paint}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// Window `win`'s frame of buffer `bufnr` as its table lines, `None` without one.
fn frame_lines<C: CoreApi>(core: &C, win: i64, bufnr: i64) -> Option<(u32, u32)> {
    core.read_snapshot()
        .in_place_frames
        .get(&win)
        .filter(|f| f.source_bufnr == bufnr)
        .map(|f| (f.table_first, f.table_last))
}

/// Polls until window `win`'s frame of buffer `bufnr` names the table lines `want`.
fn wait_frame_lines<C: CoreApi>(case: &Case<C>, bufnr: i64, want: (u32, u32), step: &str) {
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "window {}'s frame of buffer {bufnr} to name the table lines {want:?} {step}; the \
             last observation is its table lines",
            case.win
        ),
        |c| frame_lines(c, case.win, bufnr),
        |lines| *lines == Some(want),
    );
}

/// IS5: from the blank line 6, `/alp<CR>` lands on line 7's `alp` and frames its unit, and from
/// line 6 again, `/alp` and `<CR>` land there again, frame that unit and publish the own matches
/// with no tentative match, though the pattern is the last send's. From that second `/` on,
/// Neovim sends one `wolf_search_matches` per typed character (premise P2) and then only the
/// `SafeState` send, so `<CR>` sends none.
#[test]
fn return_moves_the_cursor_and_the_frame_to_the_match_and_sends_the_own_matches() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let Case {
        core,
        waiter,
        cwd,
        win,
        ..
    } = &case;
    let win = *win;
    let b = open_framed(core, waiter, win);
    let probe = cwd.join("cursor.txt");

    ex_command(core, "call cursor(6, 1)");
    feed(core, "/alp<CR>");
    wait_own(&case, b, &ALPS, "after the first /alp<CR> from line 6");
    wait_frame_lines(&case, b, (7, 8), "after the first /alp<CR> from line 6");

    ex_command(core, "call cursor(6, 1)");
    wait_frame_lines(&case, b, (5, 6), "after the cursor's move back to line 6");
    count_notifications(core);
    type_pattern(&case, b, '/', "alp");
    feed(core, "<CR>");
    wait_own(
        &case,
        b,
        &ALPS,
        "after the second /alp<CR>, whose pattern the last send was found from",
    );
    let cursor = probe_values(core, &["line('.')", "col('.')"], &probe);
    assert_eq!(
        cursor,
        ["7", "1"],
        "/alp<CR> from line 6 must move the cursor to the first alp after it, line 7, column 1; \
         left is line('.') and col('.'). Line 3 means the search ran from another position than \
         where the line opened"
    );
    wait_frame_lines(&case, b, (7, 8), "after the second /alp<CR> from line 6");
    let sends = notification_count(core, "wolf_search_matches", &cwd.join("count.txt"));
    assert_eq!(
        sends,
        "alp".len() as u64 + 1,
        "from the second / on, Neovim must send one wolf_search_matches per character of alp \
         (premise P2) and the SafeState send of the own matches, and none as <CR> closes the \
         line; left is how many it sent. One more is a tentative match sent on <CR>, such as a \
         scroll back"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// Reads `&incsearch` through [`probe_values`], so after every key sent before it.
fn incsearch<C: CoreApi>(case: &Case<C>) -> String {
    probe_values(&case.core, &["&incsearch"], &case.cwd.join("incsearch.txt"))
        .pop()
        .expect("probe_values returns one value per expression")
}

/// IS6: `'incsearch'` reads off during a `/` line from the page and on after its `<CR>`, `<Esc>`
/// or `<C-c>`; a `:set noincsearch` typed from the page stands through a line; a nested `<C-r>=`
/// line leaves it off; and a `/` line from a plain pane on the same core reads it on.
#[test]
fn incsearch_is_held_off_only_while_a_line_from_the_page_is_open() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let win = *win;
    open_framed(core, waiter, win);
    watch_lines(&case);

    for (close, name) in [
        (key(Key::Enter), "<CR>"),
        (key(Key::Esc), "<Esc>"),
        (ctrl(Key::Char('c')), "<C-c>"),
    ] {
        ex_command(core, "call cursor(1, 1)");
        forget_line(&case);
        feed(core, "/alp");
        let during = line_read(&case, "/alp").incsearch;
        core.send_input(close);
        // Neovim drops keys typed after a <C-c> until a request reaches it (P8), and a query takes
        // its turn after the key, so the probe's keys run.
        let _ = core.list_buffers();
        let after = incsearch(&case);
        assert_eq!(
            (during.as_str(), after.as_str()),
            ("0", "1"),
            "'incsearch' must read off while /alp is typed from the page and on again once {name} \
             closes the line; left is it at the last change and after {name}"
        );
    }

    ex_command(core, "set noincsearch");
    let set = incsearch(&case);
    forget_line(&case);
    feed(core, "/alp");
    line_read(&case, "/alp");
    feed(core, "<Esc>");
    let kept = incsearch(&case);
    assert_eq!(
        (set.as_str(), kept.as_str()),
        ("0", "0"),
        ":set noincsearch typed from the page must set the user's value, which a /alp line and \
         its <Esc> leave off; left is it after the :set and after the line"
    );

    ex_command(core, "set incsearch");
    forget_line(&case);
    feed(core, "/a");
    core.send_input(ctrl(Key::Char('r')));
    feed(core, "=1<CR>b");
    let nested = line_read(&case, "/a1b").incsearch;
    feed(core, "<Esc>");
    let after = incsearch(&case);
    assert_eq!(
        (nested.as_str(), after.as_str()),
        ("0", "1"),
        "with 'incsearch' on, a /a line into which <C-r>=1<CR> inserts must keep it off after the \
         nested = line closes and give it back after <Esc>; left is it once the line reads a1b \
         and after <Esc>"
    );

    flip(core, "to plain");
    poll_synced(
        core,
        waiter,
        &format!("premise: window {win} to leave the snapshot's in_place after the flip"),
        |c| c.read_snapshot().in_place.contains_key(&win),
        |listed| !*listed,
    );
    forget_line(&case);
    feed(core, "/alp");
    let plain = line_read(&case, "/alp").incsearch;
    feed(core, "<Esc>");
    assert_eq!(
        plain, "1",
        "a /alp line from the window once its pane shows the plain grid must leave 'incsearch' \
         on; left is it at the last change"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS7: on [`zeta_text`], with the cursor in the unit of lines 5-6, `:%s/zeta/X` typed and not run
/// leaves the window's presentation's lines as they were, with both options off at its last
/// change, and `<Esc>` gives them back.
#[test]
fn a_colon_line_from_the_page_holds_both_options_and_changes_no_row() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, &zeta_text());
    let Case {
        core,
        waiter,
        cwd,
        win,
        ..
    } = &case;
    let win = *win;
    let b = open_framed(core, waiter, win);
    watch_lines(&case);
    ex_command(core, "call cursor(5, 1)");
    wait_frame_lines(&case, b, (5, 6), "after the cursor's move to line 5");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let before = line_texts(&presented(core, win));
    assert_eq!(
        before.first().map(String::as_str),
        Some("para 2"),
        "premise: window {win}'s presentation starts with line 5, para 2; its lines are \
         {before:?}"
    );

    forget_line(&case);
    feed(core, ":%s/zeta/X");
    let read = line_read(&case, ":%s/zeta/X");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let typed = line_texts(&presented(core, win));
    assert_eq!(
        (read.incsearch.as_str(), read.inccommand.as_str(), &typed),
        ("0", "", &before),
        "while :%s/zeta/X is typed from the page, 'incsearch' must read 0, 'inccommand' empty and \
         window {win}'s presentation must show the lines it showed before; left is the options \
         at the last change and the lines then, right what both read held and the lines before. \
         Other lines are rows Neovim redrew while the line was typed, as premise P5 measures"
    );

    feed(core, "<Esc>");
    let after = probe_values(
        core,
        &["&incsearch", "&inccommand"],
        &cwd.join("options.txt"),
    );
    assert_eq!(
        after,
        ["1", "nosplit"],
        "<Esc> must give 'incsearch' and 'inccommand' back as the line found them (premise P1); \
         left is each after it"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// The `bg#` expression [`probe_values`] reads `CurSearch`'s background through.
const CUR_SEARCH_BG: &str = "synIDattr(synIDtrans(hlID('CurSearch')), 'bg#')";

/// IS8: from the start of line 3, which takes one row, `/alp` makes line 3's second `alp` current
/// at range row 0, adds one `CurSearch` match of it local to the window, and the presentation's
/// run over it takes `CurSearch`'s background while the first `alp`'s does not; after `<Esc>` the
/// window holds no match.
#[test]
fn a_current_match_in_the_active_range_is_a_window_local_match_while_the_line_is_open() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let Case {
        core,
        waiter,
        cwd,
        win,
        ..
    } = &case;
    let win = *win;
    let b = open_framed(core, waiter, win);
    watch_lines(&case);
    ex_command(core, "call cursor(3, 1)");
    wait_frame_lines(&case, b, (3, 4), "after the cursor's move to line 3");
    let rows = core
        .read_snapshot()
        .in_place_frames
        .get(&win)
        .map(|f| f.rows);
    assert_eq!(
        rows,
        Some(2),
        "premise: the frame of lines 3-4 takes 2 rows, so line 3 takes one and range row 0 is \
         its; left is the frame's rows"
    );
    let probe = cwd.join("probe.txt");
    let cur_search = probe_values(core, &[CUR_SEARCH_BG], &probe)
        .pop()
        .expect("probe_values returns one value per expression");
    assert!(
        cur_search.starts_with('#') && cur_search.len() == 7,
        "premise: CurSearch has a #rrggbb background in Wolf's runtime; it reads {cur_search:?}"
    );

    forget_line(&case);
    let sent = type_pattern(&case, b, '/', "alp");
    assert_eq!(
        told(&sent).1,
        Some((
            win,
            Some(range((3, 14, 17))),
            ScrollTo::Match { row: Some(0) }
        )),
        "/alp from line 3, column 0 must make line 3's second alp current, at range row 0 of the \
         active range 3-4; left is what the tentative match says as (window, current, scroll)"
    );
    let read = line_read(&case, "/alp");
    let matches: serde_json::Value = serde_json::from_str(&read.matches)
        .unwrap_or_else(|e| panic!("getmatches() {:?} does not parse: {e}", read.matches));
    let entries: Vec<(Option<&str>, serde_json::Value)> = matches
        .as_array()
        .map(|all| {
            all.iter()
                .map(|m| (m["group"].as_str(), m["pos1"].clone()))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        entries,
        [(Some("CurSearch"), serde_json::json!([3, 15, 3]))],
        "while /alp is open the window must hold one match, in CurSearch, of line 3's second \
         alp at column 15 for 3 bytes; left is each of getmatches() as (group, pos1)"
    );
    let painted = poll_synced(
        core,
        waiter,
        &format!(
            "window {win}'s presentation to draw column 14 of row 0 in CurSearch's {cur_search}; \
             the last observation is the backgrounds at columns 14 and 0"
        ),
        |c| {
            let p = presented(c, win);
            (background_at(&p, 0, 14), background_at(&p, 0, 0))
        },
        |(current, _)| current.as_deref() == Some(cur_search.as_str()),
    );
    assert_ne!(
        painted.1.as_deref(),
        Some(cur_search.as_str()),
        "row 0's first alp, at column 0, is not the current match, so it must not take \
         CurSearch's {cur_search}; left is its background"
    );

    escape(&case, b);
    let after = probe_values(core, &["json_encode(getmatches())"], &probe);
    assert_eq!(
        after,
        ["[]"],
        "once <Esc> closes the line the window must hold no match (premise P7); left is \
         getmatches() as JSON"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS11: after `:set nohlsearch`, `/alp` from line 1, column 0 publishes no match with line 3's
/// first `alp` current.
#[test]
fn with_nohlsearch_only_the_current_match_is_sent() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let win = *win;
    let b = open_framed(core, waiter, win);
    ex_command(core, "set nohlsearch");
    ex_command(core, "call cursor(1, 1)");
    let sent = type_pattern(&case, b, '/', "alp");
    assert_eq!(
        told(&sent),
        (
            Vec::new(),
            Some((win, Some(range(ALPS[0])), ScrollTo::Match { row: None }))
        ),
        "with 'hlsearch' off, /alp must publish no match, as Neovim highlights none, and line \
         3's first alp current; left is the matches and what the tentative match says"
    );
    escape(&case, b);
    case.core.shutdown().expect("shutdown should be Ok");
}
