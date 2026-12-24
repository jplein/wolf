//! Integration tests of the held options of a command line entered from a window that shows its
//! edit-in-place page, by `specs/edit-in-place.md#the-held-options`, against a real, hermetic
//! Neovim: `'incsearch'` and `'inccommand'` held off while such a line is open and given back on
//! each way out, and a plain pane's left as they are; a `/` line that sends no matches and no
//! refit, adds no match to the window and leaves the cursor where it stood until it closes; and
//! `<CR>`, which moves the cursor to the match, after which the buffer's own matches are sent
//! only when what they are found from changed, by `specs/edit-in-place.md#search-matches`.
//!
//! Every case writes the edit-in-place setting before it starts its core, so it holds
//! [`hold_setting`]'s lock for its whole run, and every read is of the case's own buffer, since
//! the first pane's window shows the startup buffer in place before the case's `:e`. A count that
//! must stay at zero, and a presentation that must not change, is read after [`sync_settle`] for
//! [`NEGATIVE_SETTLE`].
//!
//! A command line is open while a case reads Neovim, and [`probe_values`] types a `:` line of its
//! own, so a case reads Neovim during the line through the autocommand [`watch_lines`] defines,
//! which runs at each change of the line. Every case runs in process alone: what it asserts is
//! what Neovim sends, holds and draws.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim from the repository root. P3 and P9 first set
//! [`DOC_TEXT`]'s lines with `--ex "$doc"`, after `doc='call setline(1, ["# Search", "", "alpha
//! one and alpha two", "", "The second unit holds alpha.", "", "alpha three", "", "beta nine",
//! "", "a/b and a?b stand here.", "", "alph bravo"])'`.
//!
//! - P1: Wolf's runtime starts with `'incsearch'` on, `'inccommand'` `nosplit`, and `'hlsearch'`
//!   and `'wrapscan'` on (IS6, IS7, and the matches IS5 and IS12 wait for). `nix develop
//!   --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --eval '[&incsearch, &inccommand,
//!   &hlsearch, &wrapscan]'` printed `[1,"nosplit",1,1]`.
//! - P2: `CmdlineChanged` fires for each typed character with `getcmdline()` the line so far, and
//!   for the outer line once a nested `<C-r>=` line closes ([`line_read`], IS6). `nix develop
//!   --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --ex 'let g:seen = []' --ex
//!   'autocmd CmdlineChanged * call add(g:seen, getcmdtype() .. getcmdline())' --keys
//!   '/a<C-r>=1<CR>b' --keys '<Esc>' --eval 'g:seen'` printed `["/a","=1","/a1","/a1b"]`.
//! - P3: with `'incsearch'` on, `line('.')` in `CmdlineChanged` reads the line of a match of the
//!   pattern by its third character, so IS12's unchanged cursor tells the hold from its absence.
//!   `nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --ex "$doc" --ex
//!   'call cursor(3, 15)' --ex 'let g:seen = []' --ex 'autocmd CmdlineChanged * call add(g:seen,
//!   getcmdline() .. ":" .. line(".") .. ":" .. col(".") .. ":" .. &incsearch)' --keys '/alp'
//!   --keys '<Esc>' --eval 'g:seen'` printed `["a:3:15:1","al:3:15:1","alp:5:26:1"]`.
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
//! - P7: a Markdown window of Wolf's runtime holds no match of its own, so IS12 reads `[]` from
//!   `getmatches()` while its line is open unless something added one. `nix develop --command
//!   tools/nvim-probe.sh --ui 40x8 --wolf --only '' --ex 'edit doc.md' --ex 'call setline(1, ["#
//!   Search", "", "alpha one"])' --eval 'getmatches()'` printed `[]`.
//! - P8: Neovim drops the keys typed after a `<C-c>` closes a `/` or `?` line, those of a later
//!   `nvim_input` too, until a request such as an `nvim_eval` reaches it, so IS6 makes one through
//!   `list_buffers` before it reads the options. `nix develop --command tools/nvim-probe.sh --ex
//!   'call setline(1, ["alpha", "beta"])' --keys '/alp<C-c>' --keys ':let g:a = 1<CR>' --eval
//!   'len(getbufinfo({"buflisted": 1}))' --keys ':let g:b = 1<CR>' --eval '[get(g:, "a", 0),
//!   get(g:, "b", 0)]'` printed `1` and `[0,1]`, and so it did with `?alp<C-c>` for `/alp<C-c>`;
//!   with `/alp<Esc>` or `?alp<Esc>` for it, it printed `1` and `[1,1]`.
//! - P9: `/alp<CR>` typed twice from line 6 lands on line 7, column 1, both times, and leaves what
//!   the matches are found from as the first left it, so IS5's second search is followed by no
//!   send. `nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --ex "$doc" --ex
//!   'call cursor(6, 1)' --keys '/alp<CR>' --eval '[line("."), col("."), getreg("/"), v:hlsearch,
//!   &ignorecase, &smartcase, b:changedtick]' --ex 'call cursor(6, 1)' --keys '/alp<CR>' --eval
//!   '[line("."), col("."), getreg("/"), v:hlsearch, &ignorecase, &smartcase, b:changedtick]'`
//!   printed `[7,1,"alp",1,0,0,4]` twice.
//! - P10: once `CmdlineLeave` has run and before the line runs, Neovim gives `'inccommand'` back
//!   as it stood before `CmdlineEnter`, and leaves `'incsearch'` as the autocommands set it, so
//!   the readings of IS6 and IS7 after a close show the user's `'inccommand'` whatever `init.lua`
//!   gives back. `nix develop --command tools/nvim-probe.sh --ui 40x8 --wolf --only '' --ex 'call
//!   setline(1, ["alpha", "beta"])' --ex 'let g:seen = []' --ex 'autocmd CmdlineEnter * noautocmd
//!   set inccommand= noincsearch' --ex 'autocmd CmdlineLeave * call add(g:seen, v:event.cmdtype ..
//!   &inccommand)' --keys '?alp<CR>' --keys ':let g:read = [&incsearch, &inccommand]<CR>' --eval
//!   '[g:read, g:seen]'` printed `[[0,"nosplit"],["?",":"]]`.
//!
//! | ID | Test |
//! | --- | --- |
//! | IS5 | [`return_moves_the_cursor_and_the_frame_to_the_match_and_sends_the_own_matches`] |
//! | IS6 | [`incsearch_is_held_off_only_while_a_line_from_the_page_is_open`] |
//! | IS7 | [`a_colon_line_from_the_page_holds_both_options_and_changes_no_row`] |
//! | IS12 | [`a_search_typed_and_escaped_from_the_page_sends_nothing_and_adds_no_match`] |

mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::{
    count_notifications, ctrl, ex_command, feed, flip, hold_setting, key, notification_count,
    pane_window, poll_layout, poll_synced, poll_until, probe_values, set_setting, start_panes,
    sync_settle, FlushWaiter, Panes,
};
use wolf_core::markdown::presentation::{build, Presentation};
use wolf_core::{CoreApi, EditMode, Key};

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

/// IS6: `'incsearch'` and `'inccommand'` read off during a `/` or `?` line from the page and as
/// the user's values after its `<CR>`, `<Esc>` or `<C-c>` (premises P1 and P10); a
/// `:set noincsearch` typed from the page stands through a line; a nested `<C-r>=` line leaves
/// `'incsearch'` off; and a `/` line from a plain pane on the same core reads it on.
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
                ["0", "", "1", "nosplit"],
                "'incsearch' and 'inccommand' must read off while {line} is typed from line 6 of \
                 the page and as the user's values once {name} closes the line (premise P1); left \
                 is each at the last change, then each after {name}"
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

/// IS12: after `/alpha<CR>` publishes every `alpha`, `/alp` typed from line 3, column 15, leaves
/// the cursor there and adds no match to the window while the line is open, and from its `/` to
/// after its `<Esc>` Neovim sends no `wolf_search_matches` and no `wolf_refit`.
#[test]
fn a_search_typed_and_escaped_from_the_page_sends_nothing_and_adds_no_match() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let Case {
        core,
        waiter,
        cwd,
        win,
    } = &case;
    let b = open_framed(core, waiter, *win);
    watch_lines(&case);
    feed(core, "/alpha<CR>");
    wait_own(&case, b, &ALPHAS, "after /alpha<CR>");
    ex_command(core, "call cursor(3, 15)");
    count_notifications(core);
    forget_line(&case);

    feed(core, "/alp");
    let read = line_read(&case, "/alp");
    assert_eq!(
        (read.cursor, read.matches.as_str()),
        (("3".to_owned(), "15".to_owned()), "[]"),
        "while /alp is typed from line 3, column 15, the cursor must stay there and the window \
         must hold no match; left is line('.') and col('.'), and getmatches() as JSON, at the last \
         change. Another line is Neovim's own incremental search moving the cursor (premise P3), \
         and a match one added for the typed pattern (premise P7)"
    );

    feed(core, "<Esc>");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let sends = notification_count(core, "wolf_search_matches", &cwd.join("count.txt"));
    let refits = notification_count(core, "wolf_refit", &cwd.join("count.txt"));
    assert_eq!(
        (sends, refits),
        (0, 0),
        "from the / of /alp to after its <Esc>, Neovim must send no wolf_search_matches and no \
         wolf_refit, since nothing of the typed pattern is sent and the cursor and the active \
         range stay as they were; left is how many of each it sent"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}
