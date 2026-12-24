//! Integration tests of the command lines entered from a window that shows its edit-in-place
//! page, against a real, hermetic Neovim. A `/` or `?` line shows the window whole, by
//! `specs/edit-in-place.md#a-search-command-line`: the frame as the line opens says so in the view
//! the line opened with, Neovim's own incremental search draws its match in the presented rows
//! with no further refit, no slice and no table moves the window while it is open, and the first
//! refit after it ran lands back on the range it opened from or on the match with the row the
//! window drew it on. A `:` line holds `'incsearch'` and `'inccommand'` off and gives them back,
//! by `specs/edit-in-place.md#the-held-options`. `<CR>` moves the cursor to the match, after
//! which the buffer's own matches are sent only when what they are found from changed, by
//! `specs/edit-in-place.md#search-matches`.
//!
//! Every case writes the edit-in-place setting before it starts its core, so it holds
//! [`hold_setting`]'s lock for its whole run, and every read is of the case's own buffer, since
//! the first pane's window shows the startup buffer in place before the case's `:e`. A count that
//! must stay at zero, and a frame that must not change, is read after [`sync_settle`] for
//! [`NEGATIVE_SETTLE`].
//!
//! A command line is open while a case reads Neovim, and [`probe_values`] types a `:` line of its
//! own, so a case reads Neovim during the line through the autocommand [`watch_lines`] defines,
//! which runs at each change of the line, or through a Neovim timer, and reads core through the
//! snapshot. Every case runs in process alone: what it asserts is what Neovim sends, holds and
//! draws.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim from the repository root. P3 and P9 first set
//! [`DOC_TEXT`]'s lines with `--ex "$doc"`, after `doc='call setline(1, ["# Search", "", "alpha
//! one and alpha two", "", "The second unit holds alpha.", "", "alpha three", "", "beta nine",
//! "", "a/b and a?b stand here.", "", "alph bravo"])'`. P12 to P14 ran over a scratch directory
//! `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")` holding the scripts their commands name, each
//! given in full under "A search line shown whole" in `notes/edit-in-place-measurements-search.md`.
//!
//! - P1: Wolf's runtime starts with `'incsearch'` on, `'inccommand'` `nosplit`, and `'hlsearch'`
//!   and `'wrapscan'` on (IS7, IS13, and the matches IS5 waits for). `nix develop --command
//!   tools/nvim-probe.sh --ui 40x8 --wolf --only '' --eval '[&incsearch, &inccommand,
//!   &hlsearch, &wrapscan]'` printed `[1,"nosplit",1,1]`.
//! - P2: `CmdlineChanged` fires for each typed character with `getcmdline()` the line so far, and
//!   for the outer line once a nested `<C-r>=` line closes ([`line_read`], IS7, IS24). `nix
//!   develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --ex 'let g:seen = []' --ex
//!   'autocmd CmdlineChanged * call add(g:seen, getcmdtype() .. getcmdline())' --keys
//!   '/a<C-r>=1<CR>b' --keys '<Esc>' --eval 'g:seen'` printed `["/a","=1","/a1","/a1b"]`.
//! - P3: with `'incsearch'` on, `line('.')` in `CmdlineChanged` reads the line of a match of the
//!   pattern by its third character, so the cursor of a line shown whole stands on the match while
//!   the pattern is typed (IS21). `nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf
//!   --only '' --ex "$doc" --ex 'call cursor(3, 15)' --ex 'let g:seen = []' --ex 'autocmd
//!   CmdlineChanged * call add(g:seen, getcmdline() .. ":" .. line(".") .. ":" .. col(".") .. ":"
//!   .. &incsearch)' --keys '/alp' --keys '<Esc>' --eval 'g:seen'` printed
//!   `["a:3:15:1","al:3:15:1","alp:5:26:1"]`.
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
//! - P7: a Markdown window of Wolf's runtime holds no match of its own, so IS15 reads `[]` from
//!   `getmatches()` while its line is open unless something added one. `nix develop --command
//!   tools/nvim-probe.sh --ui 40x8 --wolf --only '' --ex 'edit doc.md' --ex 'call setline(1, ["#
//!   Search", "", "alpha one"])' --eval 'getmatches()'` printed `[]`.
//! - P8: Neovim drops the keys typed after a `<C-c>` closes a `/` or `?` line, those of a later
//!   `nvim_input` too, until a request such as an `nvim_eval` reaches it, so IS13 makes one
//!   through `list_buffers` before it reads the options. `nix develop --command
//!   tools/nvim-probe.sh --ex 'call setline(1, ["alpha", "beta"])' --keys '/alp<C-c>' --keys ':let
//!   g:a = 1<CR>' --eval 'len(getbufinfo({"buflisted": 1}))' --keys ':let g:b = 1<CR>' --eval
//!   '[get(g:, "a", 0), get(g:, "b", 0)]'` printed `1` and `[0,1]`, and so it did with
//!   `?alp<C-c>` for `/alp<C-c>`; with `/alp<Esc>` or `?alp<Esc>` for it, it printed `1` and
//!   `[1,1]`.
//! - P9: `/alp<CR>` typed twice from line 6 lands on line 7, column 1, both times, and leaves what
//!   the matches are found from as the first left it, so IS5's second search is followed by no
//!   send. `nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --ex "$doc" --ex
//!   'call cursor(6, 1)' --keys '/alp<CR>' --eval '[line("."), col("."), getreg("/"), v:hlsearch,
//!   &ignorecase, &smartcase, b:changedtick]' --ex 'call cursor(6, 1)' --keys '/alp<CR>' --eval
//!   '[line("."), col("."), getreg("/"), v:hlsearch, &ignorecase, &smartcase, b:changedtick]'`
//!   printed `[7,1,"alp",1,0,0,4]` twice.
//! - P10: once `CmdlineLeave` has run and before the line runs, Neovim gives `'inccommand'` back
//!   as it stood before `CmdlineEnter`, not as its default, and leaves `'incsearch'` as the
//!   autocommands set it, so IS7's readings after a close show the user's `'inccommand'` whatever
//!   `init.lua` gives back. `nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only ''
//!   --ex 'call setline(1, ["alpha", "beta"])' --ex 'set inccommand=split' --ex 'let g:seen = []'
//!   --ex 'autocmd CmdlineEnter * noautocmd set inccommand= noincsearch' --ex 'autocmd
//!   CmdlineLeave * call add(g:seen, v:event.cmdtype .. &inccommand)' --keys ':echo 1<CR>' --keys
//!   ':let g:read = [&incsearch, &inccommand]<CR>' --eval '[g:read, g:seen]'` printed
//!   `[[0,"split"],[":",":"]]`.
//! - P11: under Wolf's runtime `IncSearch`, the highlight Neovim draws an incremental match in,
//!   and `Search`, the one `'hlsearch'` draws, have different backgrounds, so a run in the first
//!   tells the typed pattern's match from a highlight of the last search (IS15, IS19). `nix develop
//!   --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --eval
//!   "[synIDattr(synIDtrans(hlID('IncSearch')),'bg#'), synIDattr(synIDtrans(hlID('Search')),'bg#')]"`
//!   printed `["#fce094","#6b5300"]`.
//! - P12: a view set in `CmdlineEnter` of a `/` line does not stand: the first typed key puts back
//!   the view the line opened with, though its match lies inside the view set, so a window shown
//!   whole opens in the view it had, the active range's first line at its top (IS14). `nix develop
//!   --command tools/nvim-probe.sh --ui 40x8 --only '' --lua "$p/plain.lua" --lua
//!   "$p/setview.lua" --keys '/' --eval '[line("w0"), line(".")]' --keys 'l' --eval '[line("w0"),
//!   line(".")]' --keys '<Esc>' --eval '[line("w0"), line("."), luaeval("table.concat(_G.ev, \"
//!   \")")]'` printed `[2,5]`, `[5,6]` and `[5,5,"enter:w0=2 changed:l:w0=5:.6"]`.
//! - P13: as a `/` line closes, Neovim puts the cursor and the view back where the line opened and
//!   fires `ModeChanged` before the line runs; after `<CR>` to a match `CursorMoved` follows in
//!   Neovim's own view, and after `<Esc>`, a search that finds nothing or one that lands on its
//!   own start no `CursorMoved` follows, but a `SafeState` does, `E486` included (IS16 to IS18,
//!   IS20). `nix develop --command tools/nvim-probe.sh --ui 40x8 --only '' --lua "$p/plain.lua"
//!   --lua "$p/close.lua" --keys '/' --keys 'zeta' --ex 'lua _G.ev = {}' --keys '<CR>' --eval
//!   'luaeval("table.concat(_G.ev, \" \")")'` printed `SafeState:c:w0=28:.31,13 …
//!   CmdlineLeave(false):c:w0=28:.31,13 ModeChanged(c:n):n:w0=5:.5,1 CursorMoved:n:w0=28:.31,9
//!   WinScrolled:n:w0=28:.31,9 SafeState:n:…`, and with `<Esc>` for `<CR>`
//!   `CmdlineLeave(true):c:w0=28:.31,13 ModeChanged(c:n):n:w0=5:.5,1 SafeState:n:w0=5:.5,1`; the
//!   same with `--keys '/nomatch<CR>'`, `'/line 5<CR>'` and `'/line<Esc>'` printed no
//!   `CursorMoved` and a `SafeState:n` after `ModeChanged(c:n)`, the first with `v:errmsg`
//!   `E486: Pattern not found: nomatch`.
//! - P14: the cursor's row in Neovim's own view after a search is the row the match stood on in
//!   the window at the last typed key, forward and backward (IS17, IS19, IS20). `for k in zeta
//!   word 'line 3'; do for d in / '?'; do nix develop --command tools/nvim-probe.sh --ui 40x8
//!   --only '' --lua "$p/plain2.lua" --lua "$p/row2.lua" --keys "$d" --keys "$k" --keys '<CR>'
//!   --eval 'luaeval("table.concat(_G.rows, \" | \")")'; done; done` printed, for each of the
//!   six, the same row at the last typed key and at `CursorMoved`: `/zeta` `top=29 line=31
//!   row=4`, `/word` row 2, `?word` row 4, `/line 3` row 2 at top 28 and `?line 3` row 2 at top 1.
//!
//! | ID | Test |
//! | --- | --- |
//! | IS5 | [`return_moves_the_cursor_and_the_frame_to_the_match_and_sends_the_own_matches`] |
//! | IS7 | [`a_colon_line_from_the_page_holds_both_options_and_changes_no_row`] |
//! | IS13 | [`a_search_line_from_the_page_reads_the_users_options`] |
//! | IS14 | [`a_search_line_opens_its_window_whole_in_the_view_it_had`] |
//! | IS15 | [`a_typed_pattern_draws_neovims_incremental_match_with_no_refit`] |
//! | IS16 | [`escape_lands_back_on_the_range_the_line_opened_from`] |
//! | IS17 | [`return_lands_on_the_matchs_unit_with_the_row_the_window_drew_it_on`] |
//! | IS18 | [`a_pattern_with_no_match_lands_back`] |
//! | IS19 | [`a_backward_search_shows_the_window_whole_and_lands_with_its_row`] |
//! | IS20 | [`a_visual_search_lands_once_on_the_selections_range`] |
//! | IS21 | [`a_window_shown_whole_takes_no_slice_and_sends_no_refit`] |
//! | IS22 | [`with_incsearch_off_a_search_line_changes_nothing`] |
//! | IS24 | [`a_nested_line_neither_ends_nor_starts_the_whole_state`] |

mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::{
    count_notifications, ctrl, ex_command, feed, flip, hold_setting, key, notification_count,
    pane_window, poll_layout, poll_synced, poll_until, probe_values, set_setting, start_panes,
    sync_settle, FlushWaiter, Panes,
};
use wolf_core::markdown::presentation::{build, Presentation};
use wolf_core::{CoreApi, EditMode, InPlaceFrame, Key};

/// How long a change that must not happen is given to happen anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The Markdown file every case's start writes into its cwd.
const DOC: &str = "doc.md";

/// The file [`watch_lines`]'s autocommand writes into the case's cwd.
const LINE_FILE: &str = "line.txt";

/// IS5's and IS13's text: one-line plain paragraphs, each with a blank line after it but the
/// last, so its units are `1-2`, `3-4` and so on to `11-12`, then `13-13`. No line wraps at the
/// default width.
const DOC_TEXT: &str = "# Search\n\nalpha one and alpha two\n\nThe second unit holds alpha.\n\n\
                        alpha three\n\nbeta nine\n\na/b and a?b stand here.\n\nalph bravo\n";

/// The text of the heading every case's document opens with, which a body rendered from it holds.
const HEADING: &str = "Search";

/// Every `alp` of [`DOC_TEXT`], in buffer order, as `(line, start, end)`.
const ALPS: [(u32, u32, u32); 5] = [(3, 0, 3), (3, 14, 17), (5, 22, 25), (7, 0, 3), (13, 0, 3)];

/// How many paragraphs [`zeta_text`] writes.
const ZETA_PARAGRAPHS: u32 = 30;

/// The paragraph of [`zeta_text`] that holds the only `zeta`.
const ZETA_PARAGRAPH: u32 = 25;

/// The line of [`zeta_text`] that holds the only `zeta`, far below the default window's rows.
const ZETA_LINE: u32 = 2 * ZETA_PARAGRAPH + 1;

/// The unit of [`ZETA_LINE`] in [`zeta_text`].
const ZETA_UNIT: (u32, u32) = (ZETA_LINE, ZETA_LINE + 1);

/// The line most [`zeta_text`] cases put the cursor on before a line opens: `para 2`.
const OPEN_LINE: u32 = 5;

/// The unit of [`OPEN_LINE`] in [`zeta_text`].
const OPEN_UNIT: (u32, u32) = (OPEN_LINE, OPEN_LINE + 1);

/// The text of [`OPEN_LINE`].
const OPEN_TEXT: &str = "para 2";

/// What the cases type after `/` or `?` to reach the only match of [`zeta_text`].
const ZETA: &str = "zeta";

/// [`HEADING`], then [`ZETA_PARAGRAPHS`] one-line paragraphs, `para 1` on, each but the last with
/// a blank line after it, so paragraph `k` is line `2k + 1` and its unit `(2k + 1)-(2k + 2)`;
/// paragraph [`ZETA_PARAGRAPH`] alone holds [`ZETA`].
fn zeta_text() -> String {
    let paragraphs: Vec<String> = (1..=ZETA_PARAGRAPHS)
        .map(|k| {
            if k == ZETA_PARAGRAPH {
                format!("para {k} {ZETA}")
            } else {
                format!("para {k}")
            }
        })
        .collect();
    format!("# {HEADING}\n\n{}\n", paragraphs.join("\n\n"))
}

/// A started case: its core, its waiter, its cwd holding [`DOC`] and its first pane's window.
struct Case<C> {
    core: C,
    waiter: FlushWaiter,
    cwd: PathBuf,
    win: i64,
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

/// Buffer `bufnr`'s published matches as `(line, start, end)` triples, `None` for none.
fn published<C: CoreApi>(core: &C, bufnr: i64) -> Option<Vec<(u32, u32, u32)>> {
    core.read_snapshot()
        .search_matches
        .get(&bufnr)
        .map(|m| m.ranges.iter().map(|r| (r.line, r.start, r.end)).collect())
}

/// Polls until buffer `bufnr`'s published matches are `want`, `step` naming the step.
fn wait_own<C: CoreApi>(case: &Case<C>, bufnr: i64, want: &[(u32, u32, u32)], step: &str) {
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "buffer {bufnr}'s matches to be exactly {want:?} {step}; the last observation is the \
             matches as triples"
        ),
        |c| published(c, bufnr),
        |read| read.as_deref() == Some(want),
    );
}

/// Defines the autocommand that writes, at each change of a `/` or `?` command line, or of a `:`
/// line that starts `%s/`, the line's type and text, `line('.')`, `col('.')`, `&incsearch`,
/// `&inccommand`, `getmatches()` as JSON, and the counts of `wolf_refit` and
/// `wolf_search_matches` since the last [`count_notifications`], `0` before any, one a line, to
/// the case's [`LINE_FILE`].
fn watch_lines<C: CoreApi>(case: &Case<C>) {
    ex_command(
        &case.core,
        &format!(
            "autocmd CmdlineChanged * if getcmdtype() =~# '[/?]' || getcmdline() =~# '^%s/' | \
             call writefile([getcmdtype() .. getcmdline(), line('.'), col('.'), &incsearch, \
             &inccommand, json_encode(getmatches()), \
             luaeval(\"(_G.wolf_test_counts or {{}})['wolf_refit'] or 0\"), \
             luaeval(\"(_G.wolf_test_counts or {{}})['wolf_search_matches'] or 0\")], '{}') | \
             endif",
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
    /// The count of `wolf_refit` notifications.
    refits: String,
    /// The count of `wolf_search_matches` notifications.
    sends: String,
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
        |lines| lines.len() == 8 && lines[0] == line,
    );
    LineRead {
        line: read[0].clone(),
        cursor: (read[1].clone(), read[2].clone()),
        incsearch: read[3].clone(),
        inccommand: read[4].clone(),
        matches: read[5].clone(),
        refits: read[6].clone(),
        sends: read[7].clone(),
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

/// Window `win`'s frame of buffer `bufnr`, `None` without one.
fn buf_frame<C: CoreApi>(core: &C, win: i64, bufnr: i64) -> Option<InPlaceFrame> {
    core.read_snapshot()
        .in_place_frames
        .get(&win)
        .copied()
        .filter(|f| f.source_bufnr == bufnr)
}

/// Window `win`'s frame of buffer `bufnr` as its table lines, `None` without one.
fn frame_lines<C: CoreApi>(core: &C, win: i64, bufnr: i64) -> Option<(u32, u32)> {
    buf_frame(core, win, bufnr).map(|f| (f.table_first, f.table_last))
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

/// Polls until the case window's frame of buffer `bufnr` satisfies `done`, `step` naming what it
/// waits for, and answers that frame.
fn wait_frame<C: CoreApi>(
    case: &Case<C>,
    bufnr: i64,
    step: &str,
    done: impl Fn(&InPlaceFrame) -> bool,
) -> InPlaceFrame {
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "window {}'s frame of buffer {bufnr} {step}; the last observation is that frame",
            case.win
        ),
        |c| buf_frame(c, case.win, bufnr),
        |frame| frame.as_ref().is_some_and(&done),
    )
    .expect("poll_synced returned only once a frame satisfied the wait")
}

/// Polls until the case window's frame of buffer `bufnr` says the window is shown whole, `step`
/// naming what opened the line, and answers that frame.
fn wait_whole<C: CoreApi>(case: &Case<C>, bufnr: i64, step: &str) -> InPlaceFrame {
    wait_frame(
        case,
        bufnr,
        &format!("to say it is shown whole {step}"),
        |f| f.whole,
    )
}

/// Polls until the case window's frame of buffer `bufnr` carries a `land.seq` above `seq`, `step`
/// naming what closed the line, and answers that frame.
fn wait_landing<C: CoreApi>(case: &Case<C>, bufnr: i64, seq: u64, step: &str) -> InPlaceFrame {
    wait_frame(
        case,
        bufnr,
        &format!("to carry a land.seq above {seq} {step}"),
        |f| f.land.seq > seq,
    )
}

/// The backgrounds Neovim draws `IncSearch` and `Search` in, read through [`probe_values`].
/// Asserts premise P11, that the two differ and the first is a colour.
fn match_colours<C: CoreApi>(case: &Case<C>) -> (String, String) {
    let read = probe_values(
        &case.core,
        &[
            "synIDattr(synIDtrans(hlID('IncSearch')),'bg#')",
            "synIDattr(synIDtrans(hlID('Search')),'bg#')",
        ],
        &case.cwd.join("colours.txt"),
    );
    let (inc, search) = (read[0].to_lowercase(), read[1].to_lowercase());
    assert!(
        inc.starts_with('#') && inc != search,
        "premise P11: IncSearch's background is a colour other than Search's; IncSearch's reads \
         {inc:?} and Search's {search:?}"
    );
    (inc, search)
}

/// The index of the first line of `p` that holds a run whose text contains [`ZETA`] and whose
/// background is `colour`, or with no `colour` whose runs' text does, `None` for none.
fn zeta_row(p: &Presentation, colour: Option<&str>) -> Option<usize> {
    p.lines.iter().position(|runs| match colour {
        Some(colour) => runs.iter().any(|run| {
            run.text.contains(ZETA)
                && run
                    .bg
                    .as_deref()
                    .is_some_and(|bg| bg.eq_ignore_ascii_case(colour))
        }),
        None => runs
            .iter()
            .map(|run| run.text.as_str())
            .collect::<String>()
            .contains(ZETA),
    })
}

/// Polls until the case window's frame of buffer `bufnr` says the window is shown whole and its
/// presentation holds [`ZETA`] in a run of `colour`, or in a line's runs with no `colour`, `step`
/// naming what was typed. Answers that frame, that presentation and the index of the line.
fn wait_zeta<C: CoreApi>(
    case: &Case<C>,
    bufnr: i64,
    colour: Option<&str>,
    step: &str,
) -> (InPlaceFrame, Presentation, usize) {
    let background = colour.unwrap_or("any");
    let read = poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "window {}'s frame of buffer {bufnr} to say it is shown whole and its presentation to \
             hold {ZETA:?} in a run of the background {background} {step}; the last observation \
             is the frame, and the presentation's lines with each run as (text, background)",
            case.win
        ),
        |c| {
            let frame = buf_frame(c, case.win, bufnr)?;
            let snap = c.read_snapshot();
            let p: Presentation = serde_json::from_str(&build(&snap, case.win, true)?).ok()?;
            Some((frame, p))
        },
        |read| {
            read.as_ref()
                .is_some_and(|(frame, p)| frame.whole && zeta_row(p, colour).is_some())
        },
    )
    .expect("poll_synced returned only once a presentation held the match");
    let (frame, p) = read;
    let row = zeta_row(&p, colour).expect("the poll returned only once a line held the match");
    (frame, p, row)
}

/// Window `win`'s grid rows in `core`'s snapshot. Panics when it has no grid.
fn grid_rows<C: CoreApi>(core: &C, win: i64) -> usize {
    let snap = core.read_snapshot();
    snap.grid_for_win(win)
        .and_then(|id| snap.grid(id))
        .unwrap_or_else(|| panic!("premise: window {win} has a grid in the snapshot"))
        .rows
}

/// Starts a case on [`zeta_text`], defines [`watch_lines`]' autocommand, puts the cursor on
/// [`OPEN_LINE`] and waits for its pinned frame. Returns the case and the document's buffer.
fn start_zeta() -> (Case<wolf_core::WolfCore>, i64) {
    let case = start_case(true, start_panes, &zeta_text());
    let b = open_framed(&case.core, &case.waiter, case.win);
    watch_lines(&case);
    ex_command(&case.core, &format!("call cursor({OPEN_LINE}, 1)"));
    wait_frame(
        &case,
        b,
        &format!("to name {OPEN_UNIT:?} pinned, with the cursor on line {OPEN_LINE}"),
        |f| (f.table_first, f.table_last) == OPEN_UNIT && f.anchor == 0 && !f.whole,
    );
    (case, b)
}

/// Reads `name`'s count since the last [`count_notifications`] through a probe file in the case's
/// cwd.
fn count_of<C: CoreApi>(case: &Case<C>, name: &str) -> u64 {
    notification_count(&case.core, name, &case.cwd.join("count.txt"))
}

/// IS5: from the blank line 6, `/alp<CR>` lands on line 7's `alp`, frames its unit and publishes
/// every `alp`; from line 6 again, `/alp<CR>` lands there again and frames that unit, and from its
/// `/` on Neovim sends no `wolf_search_matches`, since what the matches are found from is what the
/// last send's were found from (premise P9).
#[test]
fn return_moves_the_cursor_and_the_frame_to_the_match_and_sends_the_own_matches() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let Case {
        core,
        waiter,
        cwd,
        win,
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
    feed(core, "/alp<CR>");
    let cursor = probe_values(core, &["line('.')", "col('.')"], &probe);
    assert_eq!(
        cursor,
        ["7", "1"],
        "/alp<CR> from line 6 must move the cursor to the first alp after it, line 7, column 1; \
         left is line('.') and col('.'). Line 3 means the search ran from another position than \
         where the line opened"
    );
    wait_frame_lines(&case, b, (7, 8), "after the second /alp<CR> from line 6");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let sends = notification_count(core, "wolf_search_matches", &cwd.join("count.txt"));
    assert_eq!(
        sends, 0,
        "from the second / on, Neovim must send no wolf_search_matches, since the pattern, the \
         case options and the changedtick are those of the last send (premise P9) and nothing of \
         the typed pattern is sent; left is how many it sent. One is a send as <CR> closes the \
         line, of the matches core already holds"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// Reads `&incsearch` through [`probe_values`], so after every key sent before it.
fn incsearch<C: CoreApi>(case: &Case<C>) -> String {
    probe_values(&case.core, &["&incsearch"], &case.cwd.join("incsearch.txt"))
        .pop()
        .expect("probe_values returns one value per expression")
}

/// IS7: on [`zeta_text`], with the cursor in the unit of lines 5-6, `:%s/zeta/X` typed and not run
/// leaves the window's presentation's lines as they were, with both options off at its last
/// change, and `<Esc>` gives them back. A `:%s/z` line into which `<C-r>=1<CR>` inserts keeps
/// `'incsearch'` off after the nested `=` line closes, and `<Esc>` gives it back.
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
        Some(OPEN_TEXT),
        "premise: window {win}'s presentation starts with line 5, {OPEN_TEXT}; its lines are \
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
        "<Esc> must give 'incsearch' and 'inccommand' back as the line found them (premises P1 \
         and P10); left is each after it"
    );

    ex_command(core, "call cursor(5, 1)");
    forget_line(&case);
    feed(core, ":%s/z");
    core.send_input(ctrl(Key::Char('r')));
    feed(core, "=1<CR>x");
    let nested = line_read(&case, ":%s/z1x").incsearch;
    feed(core, "<Esc>");
    let given = incsearch(&case);
    assert_eq!(
        (nested.as_str(), given.as_str()),
        ("0", "1"),
        "with 'incsearch' on, a :%s/z line from the page into which <C-r>=1<CR> inserts must keep \
         it off after the nested = line closes (premise P2) and give it back after <Esc>; left is \
         it once the line reads %s/z1x and after <Esc>. A 1 on the left is the nested line's \
         close giving the outer line's hold back"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS13: `'incsearch'` and `'inccommand'` read the user's values during a `/` or `?` line from
/// the page and after its `<CR>`, `<Esc>` or `<C-c>` (premise P1); a `:set noincsearch` typed
/// from the page stands through a `/` line; and a `/` line from a plain pane on the same core
/// reads `'incsearch'` on and sends no refit.
#[test]
fn a_search_line_from_the_page_reads_the_users_options() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let win = *win;
    open_framed(core, waiter, win);
    watch_lines(&case);

    for line in ["/alp", "?alp"] {
        for (close, name) in [
            (key(Key::Enter), "<CR>"),
            (key(Key::Esc), "<Esc>"),
            (ctrl(Key::Char('c')), "<C-c>"),
        ] {
            ex_command(core, "call cursor(6, 1)");
            forget_line(&case);
            feed(core, line);
            let during = line_read(&case, line);
            core.send_input(close);
            // Neovim drops keys typed after a <C-c> until a request reaches it (P8), and a query
            // takes its turn after the key, so the probe's keys run.
            let _ = core.list_buffers();
            let mut read = vec![during.incsearch, during.inccommand];
            read.extend(probe_values(
                core,
                &["&incsearch", "&inccommand"],
                &case.cwd.join("options.txt"),
            ));
            assert_eq!(
                read,
                ["1", "nosplit", "1", "nosplit"],
                "'incsearch' and 'inccommand' must read the user's values while {line} is typed \
                 from line 6 of the page and once {name} closes the line (premise P1); left is \
                 each at the last change, then each after {name}. A 0 and an empty value on the \
                 left are the options held off for a search line"
            );
        }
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
         its <Esc> leave off; left is it after the :set and after the line. A 1 after the :set is \
         the : line's hold giving back the value it found over the one the line set"
    );

    ex_command(core, "set incsearch");
    flip(core, "to plain");
    poll_synced(
        core,
        waiter,
        &format!("premise: window {win} to leave the snapshot's in_place after the flip"),
        |c| c.read_snapshot().in_place.contains_key(&win),
        |listed| !*listed,
    );
    count_notifications(core);
    forget_line(&case);
    feed(core, "/alp");
    let plain = line_read(&case, "/alp");
    feed(core, "<Esc>");
    assert_eq!(
        (plain.incsearch.as_str(), plain.refits.as_str()),
        ("1", "0"),
        "a /alp line from the window once its pane shows the plain grid must leave 'incsearch' on \
         and send no wolf_refit; left is 'incsearch' and the count of wolf_refit since before the \
         /, at the last change"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS14: on [`zeta_text`] with the cursor on line 5, `/` sends a frame that says the window is
/// shown whole, naming the range the line opened from, `5-6`, with anchor `0`, the view's top at
/// line 5 and the window grid's rows as its `rows` (premise P12); its presentation holds a line for
/// every row of the grid, the first `para 2`.
#[test]
fn a_search_line_opens_its_window_whole_in_the_view_it_had() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let (core, waiter, win) = (&case.core, &case.waiter, case.win);

    feed(core, "/");
    let frame = wait_whole(&case, b, "after / from line 5");
    let rows = grid_rows(core, win);
    assert_eq!(
        (
            (frame.table_first, frame.table_last),
            frame.anchor,
            frame.top_line,
            frame.rows as usize,
        ),
        (OPEN_UNIT, 0, OPEN_LINE, rows),
        "the frame / sends from line 5 must name the range the line opened from, {OPEN_UNIT:?}, \
         with anchor 0, the view's top line {OPEN_LINE}, as the line opened, and the window \
         grid's {rows} rows as its rows; left is its table lines, anchor, top line and rows. The \
         frame is {frame:?}. Rows of 2 are the range's, not the window's"
    );

    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let texts = line_texts(&presented(core, win));
    assert_eq!(
        (texts.len(), texts.first().map(String::as_str)),
        (rows, Some(OPEN_TEXT)),
        "the presentation of the window shown whole must hold a line for each of the grid's {rows} \
         rows, the first {OPEN_TEXT:?}, line {OPEN_LINE}, where the view stood as the line \
         opened; left is how many lines it holds and its first. Its lines are {texts:?}. Another \
         first line is an opening refit that left the view off the range's first line"
    );
    feed(core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS15: on [`zeta_text`] with the cursor on line 5, `/zeta` has the window's presentation hold
/// a run of `zeta` in the background Neovim draws an incremental match in (premise P11), while the
/// frame still says the window is shown whole with the act of the frame before the `/`, and at the
/// change reading `/zeta` Neovim has sent the one `wolf_refit` that opened the line, no
/// `wolf_search_matches`, and holds no match in the window (premise P7).
#[test]
fn a_typed_pattern_draws_neovims_incremental_match_with_no_refit() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let (inc, search) = match_colours(&case);
    let before = buf_frame(&case.core, case.win, b).expect("start_zeta waited for the frame");
    count_notifications(&case.core);
    forget_line(&case);

    feed(&case.core, &format!("/{ZETA}"));
    let (frame, p, row) = wait_zeta(&case, b, Some(&inc), "after /zeta from line 5");
    assert_eq!(
        (frame.whole, frame.act),
        (true, before.act),
        "while /zeta is open the frame must still say the window is shown whole, with the act of \
         the frame before the /, {}; left is its whole and act. The frame is {frame:?}",
        before.act
    );
    let read = line_read(&case, &format!("/{ZETA}"));
    assert_eq!(
        (
            read.refits.as_str(),
            read.sends.as_str(),
            read.matches.as_str()
        ),
        ("1", "0", "[]"),
        "at the change reading /zeta Neovim must have sent the one wolf_refit that opened the \
         line, no wolf_search_matches, and hold no match in the window; left is the counts of \
         wolf_refit and wolf_search_matches since before the /, and getmatches() as JSON. More \
         refits are refits of the moved view; a match is one Wolf added (premise P7). The match's \
         line is row {row} of {:?}; Search's background is {search}",
        line_texts(&p)
    );
    feed(&case.core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS16: on [`zeta_text`] with the cursor on line 5, `/zeta` then `<Esc>` sends a frame that no
/// longer says whole, naming `5-6` pinned at line 5, its `land.seq` one above the whole frame's and
/// its `land.row` none, back; Neovim sent two `wolf_refit` from before the `/` (premise P13).
#[test]
fn escape_lands_back_on_the_range_the_line_opened_from() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    count_notifications(&case.core);
    feed(&case.core, &format!("/{ZETA}"));
    let whole = wait_whole(&case, b, "after /zeta from line 5");
    line_read(&case, &format!("/{ZETA}"));

    feed(&case.core, "<Esc>");
    let landed = wait_frame(&case, b, "to no longer say whole after <Esc>", |f| !f.whole);
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.anchor,
            landed.top_line,
            landed.land.seq,
            landed.land.row,
        ),
        (OPEN_UNIT, 0, OPEN_LINE, whole.land.seq + 1, None),
        "after /zeta<Esc> from line 5 the frame must name {OPEN_UNIT:?} pinned, anchor 0 at top \
         line {OPEN_LINE}, with a land.seq one above the whole frame's {} and no land.row, which \
         says back; left is its table lines, anchor, top line, land.seq and land.row. The frame \
         is {landed:?}. A row is a landing that took the cursor for moved",
        whole.land.seq
    );
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    let refits = count_of(&case, "wolf_refit");
    assert_eq!(
        refits, 2,
        "from before the / of /zeta to after its <Esc>, Neovim must send two wolf_refit, the one \
         that opened the line and the one that landed it; left is how many it sent"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS17: on [`zeta_text`] with the cursor on line 5, `/zeta` draws the match on a row `r` of the
/// window shown whole, and `<CR>` sends one frame, which names the match's unit `51-52` pinned at
/// line 51 with `land.row` `r` (premise P14); the cursor stands on line 51 and Neovim sent two
/// `wolf_refit` from before the `/`, so none came between the `<CR>` and the landing.
#[test]
fn return_lands_on_the_matchs_unit_with_the_row_the_window_drew_it_on() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let (inc, _) = match_colours(&case);
    count_notifications(&case.core);
    feed(&case.core, &format!("/{ZETA}"));
    let (whole, _, row) = wait_zeta(&case, b, Some(&inc), "after /zeta from line 5");

    feed(&case.core, "<CR>");
    let landed = wait_landing(&case, b, whole.land.seq, "after /zeta<CR>");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.anchor,
            landed.top_line,
            landed.whole,
            landed.land.row,
        ),
        (ZETA_UNIT, 0, ZETA_LINE, false, u32::try_from(row).ok()),
        "the frame that lands /zeta<CR> from line 5 must name the match's unit {ZETA_UNIT:?} \
         pinned, anchor 0 at top line {ZETA_LINE}, no longer whole, with land.row {row}, the row \
         the window shown whole drew the match on; left is its table lines, anchor, top line, \
         whole and land.row. The frame is {landed:?}. No row is a landing taken for back; row 0 \
         a row read after the pin"
    );
    let cursor = probe_values(&case.core, &["line('.')"], &case.cwd.join("cursor.txt"));
    assert_eq!(
        cursor,
        [ZETA_LINE.to_string()],
        "/zeta<CR> must leave the cursor on the match's line {ZETA_LINE}; left is line('.')"
    );
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    let refits = count_of(&case, "wolf_refit");
    assert_eq!(
        refits, 2,
        "from before the / of /zeta to after its <CR>, Neovim must send two wolf_refit, the one \
         that opened the line and the landing one; left is how many it sent. Three is a frame \
         between the <CR> and the landing, as of the range the line opened from"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS18: on [`zeta_text`] with the cursor on line 5, `/nomatchword<CR>` finds nothing and lands
/// back: its landing frame names `5-6` at line 5 with no `land.row`, and the cursor stays on line
/// 5 (premise P13).
#[test]
fn a_pattern_with_no_match_lands_back() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    feed(&case.core, "/nomatchword");
    let whole = wait_whole(&case, b, "after /nomatchword from line 5");
    line_read(&case, "/nomatchword");

    feed(&case.core, "<CR>");
    let landed = wait_landing(&case, b, whole.land.seq, "after /nomatchword<CR>");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.top_line,
            landed.whole,
            landed.land.row,
        ),
        (OPEN_UNIT, OPEN_LINE, false, None),
        "the frame that lands /nomatchword<CR> from line 5, which finds nothing, must name \
         {OPEN_UNIT:?} at top line {OPEN_LINE}, no longer whole, with no land.row, which says \
         back; left is its table lines, top line, whole and land.row. The frame is {landed:?}"
    );
    let cursor = probe_values(&case.core, &["line('.')"], &case.cwd.join("cursor.txt"));
    assert_eq!(
        cursor,
        [OPEN_LINE.to_string()],
        "/nomatchword<CR> must leave the cursor on line {OPEN_LINE}; left is line('.')"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS19: on [`zeta_text`] with the cursor on line 59, `?zeta` shows the window whole from the
/// unit `59-60` and draws the match on a row `r`, and `<CR>` lands on `51-52` with `land.row` `r`
/// (premise P14).
#[test]
fn a_backward_search_shows_the_window_whole_and_lands_with_its_row() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    let (inc, _) = match_colours(&case);
    let below = (59, 60);
    ex_command(&case.core, &format!("call cursor({}, 1)", below.0));
    wait_frame(
        &case,
        b,
        &format!("to name {below:?} with the cursor on line {}", below.0),
        |f| (f.table_first, f.table_last) == below && !f.whole,
    );

    feed(&case.core, &format!("?{ZETA}"));
    let (whole, _, row) = wait_zeta(&case, b, Some(&inc), "after ?zeta from line 59");
    assert_eq!(
        (whole.table_first, whole.table_last),
        below,
        "the frame ?zeta sends from line {} must name the range the line opened from, {below:?}; \
         left is its table lines. The frame is {whole:?}",
        below.0
    );

    feed(&case.core, "<CR>");
    let landed = wait_landing(&case, b, whole.land.seq, "after ?zeta<CR>");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.whole,
            landed.land.row,
        ),
        (ZETA_UNIT, false, u32::try_from(row).ok()),
        "the frame that lands ?zeta<CR> from line {} must name the match's unit {ZETA_UNIT:?}, no \
         longer whole, with land.row {row}, the row the window shown whole drew the match on; \
         left is its table lines, whole and land.row. The frame is {landed:?}",
        below.0
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS20: on [`zeta_text`] with the cursor on line 5, `v/zeta<CR>` lands once, on the selection's
/// range `5-52` with `land.row` the row the window shown whole drew the match on, and to after the
/// `<Esc>` that ends Visual mode Neovim sends four `wolf_refit` from before the `v`: `v`'s, the
/// one that opened the line, the landing one and the `<Esc>`'s (premise P13).
#[test]
fn a_visual_search_lands_once_on_the_selections_range() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    count_notifications(&case.core);
    feed(&case.core, &format!("v/{ZETA}"));
    // The selection's highlight covers the match and splits its runs; only its line holds zeta.
    let (whole, _, row) = wait_zeta(&case, b, None, "after v/zeta from line 5");

    feed(&case.core, "<CR>");
    let landed = wait_landing(&case, b, whole.land.seq, "after v/zeta<CR>");
    let range = (OPEN_LINE, ZETA_UNIT.1);
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.whole,
            landed.land.row,
        ),
        (range, false, u32::try_from(row).ok()),
        "the frame that lands v/zeta<CR> from line 5 must name the selection's range {range:?}, \
         no longer whole, with land.row {row}, the row the window shown whole drew the match on; \
         left is its table lines, whole and land.row. The frame is {landed:?}"
    );
    // A : line typed in Visual mode refits as it leaves the selection, so the count is read after
    // the <Esc>, whose collapse of the selection sends a refit of its own.
    feed(&case.core, "<Esc>");
    wait_frame(&case, b, "to name the match's unit after the <Esc>", |f| {
        (f.table_first, f.table_last) == ZETA_UNIT
    });
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    let refits = count_of(&case, "wolf_refit");
    assert_eq!(
        refits, 4,
        "from before v/zeta<CR><Esc> to after it, Neovim must send four wolf_refit, v's, the one \
         that opened the line, the landing one and the <Esc>'s; left is how many it sent. Five is \
         a frame as the line closed, of the range it opened from"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// The file IS21's timer writes into the case's cwd.
const TIMER_FILE: &str = "timer.txt";

/// IS21: on [`zeta_text`] with the cursor on line 5, while `/zeta` is open, a Neovim timer calls
/// `wolf_show_slice` for the cursor's unit, which leaves the window's top line, and
/// `wolf_set_unit_table` with the buffer's own units, which sends no `wolf_refit`.
#[test]
fn a_window_shown_whole_takes_no_slice_and_sends_no_refit() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    count_notifications(&case.core);
    let path = case.cwd.join(TIMER_FILE);
    let _ = std::fs::remove_file(&path);
    // Runs while the line is open, where a typed : line would close it; writes topline, the
    // refit count, topline after the slice, the count after the table, and the cursor's line.
    ex_command(
        &case.core,
        &format!(
            "lua local t; t = vim.fn.timer_start(20, function() \
             if vim.fn.mode() ~= 'c' or vim.fn.getcmdline() ~= '{ZETA}' then return end; \
             vim.fn.timer_stop(t); \
             local win, buf = vim.api.nvim_get_current_win(), vim.api.nvim_get_current_buf(); \
             local count = function() return (_G.wolf_test_counts or {{}})['wolf_refit'] or 0 end; \
             local line = vim.fn.line('.'); \
             local top, refits = vim.fn.winsaveview().topline, count(); \
             local u = wolf_units_at(buf, line)[1]; \
             wolf_show_slice(win, u.tick, u.table_first, u.table_last, 0, 0, 0); \
             local sliced = vim.fn.winsaveview().topline; \
             local units = {{ {{1, 2}} }}; \
             for k = 1, {ZETA_PARAGRAPHS} do local f = 2 * k + 1; \
             units[#units + 1] = {{ f, k < {ZETA_PARAGRAPHS} and f + 1 or f }} end; \
             wolf_set_unit_table(buf, vim.b[buf].changedtick, units); \
             vim.fn.writefile({{ tostring(top), tostring(refits), tostring(sliced), \
             tostring(count()), tostring(line) }}, '{}') end, {{ ['repeat'] = -1 }})",
            path.display()
        ),
    );

    feed(&case.core, &format!("/{ZETA}"));
    wait_whole(&case, b, "after /zeta from line 5");
    let read = poll_until(
        &case.waiter,
        &format!(
            "the timer to write {} while /zeta is open; the last observation is the file's lines",
            path.display()
        ),
        || {
            std::fs::read_to_string(&path)
                .map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
                .unwrap_or_default()
        },
        |lines| lines.len() == 5,
    );
    assert_eq!(
        read[4],
        ZETA_LINE.to_string(),
        "premise P3: while /zeta is open the cursor stands on the match's line {ZETA_LINE}, so the \
         slice names the active range the cursor gives; left is line('.') in the timer"
    );
    assert_eq!(
        (&read[2], &read[3]),
        (&read[0], &read[1]),
        "while /zeta is open, wolf_show_slice for the cursor's unit must leave the window's top \
         line and wolf_set_unit_table must send no wolf_refit; left is the top line after the \
         slice and the refit count after the table, right each before them. Another top line is \
         a slice shown for the window shown whole; a higher count a refit it sent"
    );
    feed(&case.core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS22: on [`zeta_text`] with the cursor on line 5 and `'incsearch'` off, `/zeta` sends no
/// `wolf_refit` and no frame that says whole, and `<CR>` retargets onto the match's unit with the
/// `land.seq` of the frame before the `/`.
#[test]
fn with_incsearch_off_a_search_line_changes_nothing() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    ex_command(&case.core, "set noincsearch");
    let before = buf_frame(&case.core, case.win, b).expect("start_zeta waited for the frame");
    count_notifications(&case.core);
    forget_line(&case);

    feed(&case.core, &format!("/{ZETA}"));
    let read = line_read(&case, &format!("/{ZETA}"));
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    let typed = buf_frame(&case.core, case.win, b);
    assert_eq!(
        (read.refits.as_str(), typed.map(|f| f.whole)),
        ("0", Some(false)),
        "with 'incsearch' off, /zeta from the page must send no wolf_refit and leave the frame \
         not whole; left is the count of wolf_refit at the change reading /zeta and the frame's \
         whole after a settle. The frame is {typed:?}"
    );

    feed(&case.core, "<CR>");
    wait_frame_lines(&case, b, ZETA_UNIT, "after /zeta<CR> with 'incsearch' off");
    let landed = buf_frame(&case.core, case.win, b);
    assert_eq!(
        landed.map(|f| (f.whole, f.land.seq)),
        Some((false, before.land.seq)),
        "with 'incsearch' off, /zeta<CR> must retarget onto {ZETA_UNIT:?} with the land.seq of the \
         frame before the /, {}, since no line was shown whole; left is the frame's whole and \
         land.seq. The frame is {landed:?}",
        before.land.seq
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// IS24: on [`zeta_text`] with the cursor on line 5, a `/a` line into which `<C-r>=1<CR>` inserts
/// stays shown whole after the nested `=` line closes, with only the opening `wolf_refit` sent at
/// the change reading `/a1b` (premise P2), and its `<Esc>` sends one landing frame, back, the
/// second `wolf_refit`.
#[test]
fn a_nested_line_neither_ends_nor_starts_the_whole_state() {
    let _lock = hold_setting();
    let (case, b) = start_zeta();
    count_notifications(&case.core);
    forget_line(&case);

    feed(&case.core, "/a");
    let whole = wait_whole(&case, b, "after /a from line 5");
    case.core.send_input(ctrl(Key::Char('r')));
    feed(&case.core, "=1<CR>b");
    let read = line_read(&case, "/a1b");
    let during = buf_frame(&case.core, case.win, b);
    assert_eq!(
        (read.refits.as_str(), during.map(|f| (f.whole, f.land.seq))),
        ("1", Some((true, whole.land.seq))),
        "a /a line into which <C-r>=1<CR> inserts must stay shown whole once the nested = line \
         closes, with only the wolf_refit that opened it sent; left is the count of wolf_refit \
         at the change reading /a1b and the frame's whole and land.seq then. The frame is \
         {during:?}. Two refits, or a land.seq above {}, is the nested close landing the outer \
         line",
        whole.land.seq
    );

    feed(&case.core, "<Esc>");
    let landed = wait_landing(&case, b, whole.land.seq, "after /a1b<Esc>");
    sync_settle(&case.core, &case.waiter, NEGATIVE_SETTLE);
    let refits = count_of(&case, "wolf_refit");
    assert_eq!(
        (
            (landed.table_first, landed.table_last),
            landed.land.seq,
            landed.land.row,
            refits,
        ),
        (OPEN_UNIT, whole.land.seq + 1, None, 2),
        "the <Esc> of /a1b must send one landing frame, back on {OPEN_UNIT:?} with a land.seq one \
         above {} and no land.row, the second wolf_refit since before the /; left is its table \
         lines, land.seq and land.row, and the count of wolf_refit. The frame is {landed:?}",
        whole.land.seq
    );
    case.core.shutdown().expect("shutdown should be Ok");
}
