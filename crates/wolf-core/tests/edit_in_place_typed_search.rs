//! Integration tests of the search matches Neovim sends while a `/` or `?` pattern is typed, by
//! `specs/edit-in-place.md#search-matches`, against a real, hermetic Neovim: the typed pattern's
//! list at each key, the pattern read from the line as Neovim's incremental search reads it, the
//! line with nothing typed, a pattern that does not compile, each option off, each way out, a `:`
//! line, a line opened inside the line, every buffer a window in place shows and none other, the
//! string core answers for a second window on the buffer, the bound on a long buffer, and a key
//! that leaves the pattern. TY1 also runs through a session server.
//!
//! Every case writes the edit-in-place setting before it starts its core, so it holds
//! [`hold_setting`]'s lock for its whole run. With the setting on, the first pane's window shows
//! the startup buffer in place before the case's `:e`, so every read here is of the case's own
//! buffers. A poll calls `sync_panes` before it reads the snapshot, and a count that must stay at
//! zero is read after [`sync_settle`] for [`NEGATIVE_SETTLE`]. TY2 to TY12 run in process alone:
//! what they assert is what Neovim sends and core folds, which a client relays as TY1 shows.
//!
//! A poll of core's list waits for an exact list that the state before its keys does not hold.
//! Where a line's last state can read as an earlier one, the case reads Neovim instead, through
//! the recorder [`record_sends`] installs, since a command line is open while it reads and
//! [`probe_values`] types a `:` line of its own.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim from the repository root, over a scratch directory
//! `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")`.
//!
//! - P1: `CmdlineChanged` fires for each typed key of a `/` line, the keys of one input included,
//!   so each key of a typed pattern can send a list (TY1, TY12); P2 of
//!   `edit_in_place_incsearch.rs` measures it.
//! - P2: an autocommand defined after another for the same event runs after it, so the
//!   recorder's record of a change, defined after `init.lua`'s handler, holds that change's send.
//!   `nix develop --command tools/nvim-probe.sh --ex 'augroup First | autocmd CmdlineChanged * let
//!   g:o = get(g:, "o", "") .. "1" | augroup END' --ex 'autocmd CmdlineChanged * let g:o = g:o ..
//!   "2"' --keys '/a' --eval 'g:o'` printed `"12"`.
//! - P3: the lists of [`TY_TEXT`] are those `matchbufline()` finds, and the pattern Neovim's
//!   incremental search highlights for each line TY2 types is the one its row reads, `/alpha\|`
//!   highlighting none. `ty.lua` sets the text, records `@/` and `v:hlsearch` in each redraw in
//!   Command-line mode through a decoration provider's `on_start`, and keeps, as each line
//!   closes, the record of its last `CmdlineChanged`, which runs after that redraw:
//!
//!   ```lua
//!   vim.fn.setline(1, { "# Typed", "", "alpha one and alpha two", "", "a/b and a?b and ab here",
//!     "", "x/y and x[ here", "", "beta nine and two", "", "alph bravo" })
//!   vim.o.incsearch, vim.o.hlsearch = true, true
//!   _G.seen, _G.last, _G.cur = {}, "none", nil
//!   vim.api.nvim_set_decoration_provider(vim.api.nvim_create_namespace("ty"), {
//!     on_start = function()
//!       if vim.fn.mode() == "c" then _G.last = vim.fn.getreg("/") .. " hls=" .. vim.v.hlsearch end
//!     end,
//!   })
//!   vim.api.nvim_create_autocmd("CmdlineChanged", { callback = function()
//!     _G.cur = vim.fn.getcmdtype() .. vim.fn.getcmdline() .. " => " .. _G.last
//!   end })
//!   vim.api.nvim_create_autocmd("CmdlineLeave", { callback = function()
//!     if vim.v.event.cmdtype == "/" or vim.v.event.cmdtype == "?" then
//!       _G.seen[#_G.seen + 1] = _G.cur or "?"; _G.cur = nil
//!     end
//!   end })
//!   function _G.lists(pats)
//!     local out = {}
//!     for _, pat in ipairs(pats) do
//!       local t = {}
//!       for _, x in ipairs(vim.fn.matchbufline(vim.fn.bufnr(), pat, 1, "$")) do
//!         t[#t + 1] = string.format("(%d,%d,%d)", x.lnum, x.byteidx, x.byteidx + #x.text)
//!       end
//!       out[#out + 1] = pat .. " " .. table.concat(t, ",")
//!     end
//!     return table.concat(out, " | ")
//!   end
//!   ```
//!
//!   `nix develop --command tools/nvim-probe.sh --ui 40x14 --only '' --lua "$p/ty.lua" --eval
//!   "luaeval('_G.lists(_A)', ['al', 'alp', 'alph', 'alpha', 'be', 'a\\/b', 'a?b', 'x[/]y', 'two',
//!   'beta', 'a\\?b', 'x['])" --keys '/alp/e' --keys '<Esc>' --keys '/a\/b' --keys '<Esc>' --keys
//!   '?a\?b' --keys '<Esc>' --keys '/x[/]y' --keys '<Esc>' --keys '/alp/;/two' --keys '<Esc>' --ex
//!   "let @/ = 'beta'" --ex 'nohlsearch' --eval '[getreg("/"), v:hlsearch]' --keys '//e' --keys
//!   '<Esc>' --keys '/alpha\|' --keys '<Esc>' --eval 'luaeval("table.concat(_G.seen, \" |
//!   \")")'` printed `"al (3,0,2),(3,14,16),(11,0,2) | alp (3,0,3),(3,14,17),(11,0,3) | alph
//!   (3,0,4),(3,14,18),(11,0,4) | alpha (3,0,5),(3,14,19) | be (9,0,2) | a\\/b (5,0,3) | a?b
//!   (5,8,11) | x[/]y (7,0,3) | two (3,20,23),(9,14,17) | beta (9,0,4) | a\\?b
//!   (5,2,3),(5,10,11),(5,16,18),(9,0,1),(11,5,6) | x[ (7,8,10)"`, `["beta",0]` and `"/alp/e =>
//!   alp hls=1 | /a\\/b => a\\/b hls=1 | ?a\\?b => a?b hls=1 | /x[/]y => x[/]y hls=1 | /alp/;/two
//!   => two hls=1 | //e => beta hls=1 | /alpha\\| => alpha\\| hls=0"`. So the wrong readings TY2
//!   tells apart, `a\?b` for `?a\?b` and `x[` for `/x[/]y`, match other text.
//! - P4: a backward search from line 1 wraps to the last line, where Neovim's incremental search
//!   puts the cursor at the last typed key (TY11). `nix develop --command tools/nvim-probe.sh --ui
//!   80x24 --only '' --ex 'call setline(1, ["# Typed", ""] + map(range(1, 6000), {_, n -> "alpha "
//!   .. n}))' --ex 'set incsearch hlsearch wrapscan' --ex 'call cursor(1, 1)' --ex 'autocmd
//!   CmdlineChanged * let g:seen = get(g:, "seen", []) + [getcmdline() .. ":" .. line(".")]'
//!   --keys '?alpha' --eval 'g:seen'` printed `["a:1","al:1","alp:1","alph:1","alpha:6002"]`.
//!   Wolf's runtime sets `'wrapscan'`, by P1 of `edit_in_place_incsearch.rs`.
//! - P5: Neovim drops the keys typed after a `<C-c>` closes a `/` line until a request reaches
//!   it, so TY6 makes one after its `<C-c>`; P8 of `edit_in_place_incsearch.rs` measures it.
//! - P6: `matchbufline()` ends a line's matches at its first match of no text, so the own list
//!   of `beta\|` that TY6 waits for is [`BETA`] alone, and that of `alpha\|` would miss line 3's
//!   second `alpha`. `nix develop --command tools/nvim-probe.sh --ex 'call setline(1, ["# Typed",
//!   "", "alpha one and alpha two", "", "a/b and a?b and ab here", "", "x/y and x[ here", "",
//!   "beta nine and two", "", "alph bravo"])' --eval 'map(matchbufline(bufnr(), "alpha\\|", 1,
//!   "$"), {_, m -> [m.lnum, m.byteidx, len(m.text)]})' --eval 'map(matchbufline(bufnr(),
//!   "beta\\|", 1, "$"), {_, m -> [m.lnum, m.byteidx, len(m.text)]})'` printed
//!   `[[1,0,0],[2,0,0],[3,0,5],[3,5,0],[4,0,0],[5,0,0],[6,0,0],[7,0,0],[8,0,0],[9,0,0],[10,0,0],
//!   [11,0,0]]` and `[[1,0,0],[2,0,0],[3,0,0],[4,0,0],[5,0,0],[6,0,0],[7,0,0],[8,0,0],[9,0,4],
//!   [9,4,0],[10,0,0],[11,0,0]]`.
//!
//! | ID | Test |
//! | --- | --- |
//! | TY1 | [`typing_a_pattern_sends_its_matches_at_each_key`] |
//! | TY2 | [`a_typed_line_is_read_as_neovims_incremental_search_reads_it`] |
//! | TY3 | [`with_nothing_typed_the_buffers_own_list_stands`] |
//! | TY4 | [`a_typed_pattern_that_does_not_compile_sends_an_empty_list_and_no_error`] |
//! | TY5 | [`with_either_option_off_a_typed_key_sends_nothing`] |
//! | TY6 | [`each_way_out_of_a_typed_line_sends_the_buffers_own_list`] |
//! | TY7 | [`a_colon_line_sends_nothing_for_a_typed_key`] |
//! | TY8 | [`a_line_opened_inside_a_typed_line_neither_reads_nor_ends_it`] |
//! | TY9 | [`every_buffer_a_window_in_place_shows_takes_the_typed_list_and_no_other`] |
//! | TY10 | [`a_second_window_on_the_buffer_paints_the_typed_matches`] |
//! | TY11 | [`a_typed_list_is_cut_around_the_match_the_line_lands_on`] |
//! | TY12 | [`a_key_that_leaves_the_pattern_sends_nothing`] |

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{
    count_notifications, ctrl, edit_in, ex_command, feed, focus_pane_now, hold_setting, key,
    notification_count, pane_window, poll_layout, poll_synced, poll_until, probe_values,
    set_setting, split_by_op, start_panes, start_served_panes, sync_settle, window_bufnr,
    FlushWaiter, Panes,
};
use wolf_core::markdown::projection::{search_paint, SourceRange, SEARCH_SET};
use wolf_core::markdown::unit_key;
use wolf_core::{CoreApi, EditMode, Key, PaneId, SessionClient, Snapshot, SplitOrientation};

/// How long a notification that must not come is given to come anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The Markdown file every case's start writes into its cwd.
const DOC: &str = "doc.md";

/// The text of the heading every case's document opens with, which a body rendered from it holds.
const HEADING: &str = "Typed";

/// [`DOC`]'s text: one-line plain paragraphs, each with a blank line after it but the last, so
/// its units are `1-2`, `3-4` and so on to `9-10`, then `11-11`.
const TY_TEXT: &str = "# Typed\n\nalpha one and alpha two\n\na/b and a?b and ab here\n\n\
                       x/y and x[ here\n\nbeta nine and two\n\nalph bravo\n";

/// The matches of `al` in [`TY_TEXT`], as `(line, start, end)` (premise P3).
const AL: [(u32, u32, u32); 3] = [(3, 0, 2), (3, 14, 16), (11, 0, 2)];

/// The matches of `alp` in [`TY_TEXT`].
const ALP: [(u32, u32, u32); 3] = [(3, 0, 3), (3, 14, 17), (11, 0, 3)];

/// The matches of `alph` in [`TY_TEXT`].
const ALPH: [(u32, u32, u32); 3] = [(3, 0, 4), (3, 14, 18), (11, 0, 4)];

/// The matches of `alpha` in [`TY_TEXT`].
const ALPHA: [(u32, u32, u32); 2] = [(3, 0, 5), (3, 14, 19)];

/// The matches of `be` in [`TY_TEXT`].
const BE: [(u32, u32, u32); 1] = [(9, 0, 2)];

/// The matches of `a\/b` in [`TY_TEXT`].
const SLASH: [(u32, u32, u32); 1] = [(5, 0, 3)];

/// The matches of `a?b` in [`TY_TEXT`]; `a\?b` matches five others.
const QMARK: [(u32, u32, u32); 1] = [(5, 8, 11)];

/// The matches of `x[/]y` in [`TY_TEXT`]; `x[` matches `(7, 8, 10)`.
const XY: [(u32, u32, u32); 1] = [(7, 0, 3)];

/// The matches of `two` in [`TY_TEXT`].
const TWO: [(u32, u32, u32); 2] = [(3, 20, 23), (9, 14, 17)];

/// The matches of `beta` in [`TY_TEXT`].
const BETA: [(u32, u32, u32); 1] = [(9, 0, 4)];

/// A started case: its core, its waiter, its cwd holding [`DOC`], and its first pane and that
/// pane's window.
struct Case<C> {
    core: C,
    waiter: FlushWaiter,
    cwd: PathBuf,
    pane: PaneId,
    win: i64,
}

/// Writes the setting on, starts a core from `start`, writes `text` into its cwd as [`DOC`] and
/// waits for the first pane's mode, which must be in place. The caller holds [`hold_setting`]'s
/// lock.
fn start_case<C: CoreApi>(start: fn() -> Panes<C>, text: &str) -> Case<C> {
    set_setting(true);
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
    assert_eq!(
        mode,
        Some(EditMode::InPlace),
        "premise: the setting on gives the first pane InPlace"
    );
    Case {
        core,
        waiter,
        cwd,
        pane,
        win,
    }
}

/// Edits [`DOC`] in window `win`, the current one, and waits for the window's frame of it, whose
/// body holds [`HEADING`]. Returns the buffer number.
fn open_framed<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64) -> i64 {
    edit_in(core, waiter, win, DOC);
    let b = window_bufnr(core, win).expect("edit_in returned only once the window showed DOC");
    wait_framed(core, waiter, win, b);
    b
}

/// Polls until window `win` has a frame of buffer `bufnr` whose body holds [`HEADING`].
fn wait_framed<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64, bufnr: i64) {
    poll_synced(
        core,
        waiter,
        &format!("premise: window {win}'s frame of buffer {bufnr}, its body holding {HEADING:?}"),
        |c| {
            c.read_snapshot()
                .in_place_frame(win)
                .filter(|(frame, _)| frame.source_bufnr == bufnr)
                .map(|(frame, body)| (frame.body_version, body.body.contains(HEADING)))
        },
        |read| read.is_some_and(|(_, heading)| heading),
    );
}

/// `ranges` as `(line, start, end)` triples.
fn triples(ranges: &[SourceRange]) -> Vec<(u32, u32, u32)> {
    ranges.iter().map(|r| (r.line, r.start, r.end)).collect()
}

/// A buffer's matches as `(tick, (line, start, end) triples)`.
type Held = (u64, Vec<(u32, u32, u32)>);

/// Buffer `bufnr`'s published matches as [`Held`], `None` for none.
fn matches_of(snap: &Snapshot, bufnr: i64) -> Option<Held> {
    snap.search_matches
        .get(&bufnr)
        .map(|m| (m.tick, triples(&m.ranges)))
}

/// Buffer `bufnr`'s published matches as triples, `None` for none.
fn held<C: CoreApi>(core: &C, bufnr: i64) -> Option<Vec<(u32, u32, u32)>> {
    matches_of(&core.read_snapshot(), bufnr).map(|(_, ranges)| ranges)
}

/// Polls until buffer `bufnr`'s published matches are exactly `want`, `step` naming the step, and
/// answers their tick.
fn wait_matches<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    bufnr: i64,
    want: &[(u32, u32, u32)],
    step: &str,
) -> u64 {
    poll_synced(
        core,
        waiter,
        &format!(
            "buffer {bufnr}'s matches to be exactly {want:?} {step}; the last observation is the \
             matches as (tick, triples)"
        ),
        |c| matches_of(&c.read_snapshot(), bufnr),
        |matches| matches.as_ref().is_some_and(|(_, r)| r == want),
    )
    .map(|(tick, _)| tick)
    .expect("the poll returned only once the matches were there")
}

/// Types `/alpha<CR>` and waits for buffer `bufnr`'s own list, [`ALPHA`].
fn search_alpha<C: CoreApi>(case: &Case<C>, bufnr: i64) {
    feed(&case.core, "/alpha<CR>");
    wait_matches(&case.core, &case.waiter, bufnr, &ALPHA, "after /alpha<CR>");
}

/// Buffer `bufnr`'s `changedtick`, read from Neovim.
fn changedtick<C: CoreApi>(core: &C, cwd: &Path, bufnr: i64) -> u64 {
    let value = probe_values(
        core,
        &[&format!("getbufvar({bufnr}, 'changedtick')")],
        &cwd.join("tick.txt"),
    )
    .pop()
    .expect("probe_values returns one value per expression");
    value
        .parse()
        .unwrap_or_else(|e| panic!("premise: buffer {bufnr}'s changedtick read {value:?}: {e}"))
}

/// How many `wolf_search_matches` Neovim sent since the last [`count_notifications`].
fn sends<C: CoreApi>(case: &Case<C>) -> u64 {
    notification_count(
        &case.core,
        "wolf_search_matches",
        &case.cwd.join("count.txt"),
    )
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

// --- The recorder ------------------------------------------------------------------------------

/// The file [`record_sends`]' autocommands write into the case's cwd.
const RECORD_FILE: &str = "typed.txt";

/// The `:lua` line [`record_sends`] types. The first run wraps `vim.rpcnotify`, keeping the
/// original as `_G.wolf_test_typed_send`; every run empties `_G.wolf_test_flat`, each buffer's
/// last `wolf_search_matches` list as JSON, and `_G.wolf_test_sends`, each buffer's count of them.
const RECORD_SENDS_LUA: &str = "lua if not _G.wolf_test_typed_send then \
     _G.wolf_test_typed_send = vim.rpcnotify; \
     vim.rpcnotify = function(chan, name, ...) \
     if name == 'wolf_search_matches' then local a = { ... }; \
     _G.wolf_test_flat[a[1]] = '[' .. table.concat(a[3], ',') .. ']'; \
     _G.wolf_test_sends[a[1]] = (_G.wolf_test_sends[a[1]] or 0) + 1 end; \
     return _G.wolf_test_typed_send(chan, name, ...) end end; \
     _G.wolf_test_flat, _G.wolf_test_sends = {}, {}";

/// Starts recording each buffer's `wolf_search_matches` from here on, and defines the
/// autocommands that record, at each change of a `/` or `?` line, the line's type and text,
/// buffer `bufnr`'s last list as JSON, `[]` before any, and its count of sends, and that write
/// the last record, one value a line, to the case's [`RECORD_FILE`] once Neovim waits for a key
/// with the line open, at a `SafeState` in Command-line mode (P21 of
/// `edit_in_place_incsearch.rs`).
///
/// It types `:` lines through [`ex_command`], so the record starts after every key sent before
/// it, and relies on every emitter looking `vim.rpcnotify` up when it sends, as
/// [`count_notifications`] does. Its `CmdlineChanged` autocommand is defined after `init.lua`'s,
/// so it runs after it and a record holds its change's send (premise P2). The autocommand that
/// ends a closed line's record is defined first, so no `:` line typed here leaves a record.
fn record_sends<C: CoreApi>(case: &Case<C>, bufnr: i64) {
    ex_command(&case.core, RECORD_SENDS_LUA);
    ex_command(
        &case.core,
        "autocmd CmdlineLeave * unlet! g:wolf_test_typed",
    );
    ex_command(
        &case.core,
        &format!(
            "autocmd SafeState * if mode() ==# 'c' && exists('g:wolf_test_typed') | \
             call writefile(g:wolf_test_typed, '{}') | unlet g:wolf_test_typed | endif",
            case.cwd.join(RECORD_FILE).display()
        ),
    );
    ex_command(
        &case.core,
        &format!(
            "autocmd CmdlineChanged * if getcmdtype() =~# '[/?]' | \
             let g:wolf_test_typed = [getcmdtype() .. getcmdline(), \
             luaeval(\"(_G.wolf_test_flat or {{}})[{bufnr}] or '[]'\"), \
             luaeval(\"(_G.wolf_test_sends or {{}})[{bufnr}] or 0\")] | endif"
        ),
    );
}

/// What [`record_sends`] recorded at one change.
#[derive(Debug)]
struct Recorded {
    /// The recorded buffer's last list, as `(line, start, end)` triples.
    list: Vec<(u32, u32, u32)>,
    /// The recorded buffer's count of sends.
    sends: u64,
}

/// Removes the case's [`RECORD_FILE`], so a read waits for a change after it.
fn forget_record<C: CoreApi>(case: &Case<C>) {
    let _ = std::fs::remove_file(case.cwd.join(RECORD_FILE));
}

/// Polls the case's [`RECORD_FILE`] until it holds what [`record_sends`] recorded at the change
/// that made the line read `line`, and answers that record, its flat list of a line, a byte
/// offset and a byte length for each match read as triples.
fn record_of<C: CoreApi>(case: &Case<C>, line: &str) -> Recorded {
    let path = case.cwd.join(RECORD_FILE);
    let read = poll_until(
        &case.waiter,
        &format!(
            "the autocommands to write {} with the record of the change that made the command \
             line read {line:?}; the last observation is the file's lines",
            path.display()
        ),
        || {
            std::fs::read_to_string(&path)
                .map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
                .unwrap_or_default()
        },
        |lines| lines.len() == 3 && lines[0] == line,
    );
    let flat: Vec<u32> = serde_json::from_str(&read[1])
        .unwrap_or_else(|e| panic!("the recorded list {:?} is no list of counts: {e}", read[1]));
    let list = flat
        .chunks(3)
        .map(|m| match *m {
            [line, start, len] => (line, start, start + len),
            _ => panic!("the recorded list {flat:?} is not whole triples"),
        })
        .collect();
    let sends = read[2]
        .parse()
        .unwrap_or_else(|e| panic!("the recorded count {:?} is no count: {e}", read[2]));
    Recorded { list, sends }
}

/// Buffer `bufnr`'s count of sends since the last [`record_sends`], read through
/// [`probe_values`], so after every key sent before it.
fn recorded_sends<C: CoreApi>(case: &Case<C>, bufnr: i64) -> u64 {
    let value = probe_values(
        &case.core,
        &[&format!(
            "luaeval(\"(_G.wolf_test_sends or {{}})[{bufnr}] or 0\")"
        )],
        &case.cwd.join("sends.txt"),
    )
    .pop()
    .expect("probe_values returns one value per expression");
    value
        .parse()
        .unwrap_or_else(|e| panic!("buffer {bufnr}'s recorded count read {value:?}: {e}"))
}

// --- TY1 ---------------------------------------------------------------------------------------

/// TY1: from line 1 with no search before, `/al` publishes the matches of `al`, and `p`, `h` and
/// `a` each those of the pattern so far, the last at the buffer's tick; `<BS>` publishes those of
/// `alph` again and `<Esc>` the buffer's own list, empty with no search.
#[test]
fn typing_a_pattern_sends_its_matches_at_each_key() {
    let _lock = hold_setting();
    let case = start_case(start_panes, TY_TEXT);
    typing_case(&case);
    case.core.shutdown().expect("shutdown should be Ok");
}

/// TY1 through a session server: TY1's steps, and the client's replica never diverged from the
/// server's.
#[test]
fn typing_a_pattern_sends_its_matches_at_each_key_through_server() {
    let _lock = hold_setting();
    let case = start_case(start_served_panes, TY_TEXT);
    typing_case(&case);
    assert_no_divergence(&case.core, "the typed lists");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// TY1's body.
fn typing_case<C: CoreApi>(case: &Case<C>) {
    let Case {
        core,
        waiter,
        cwd,
        win,
        ..
    } = case;
    let b = open_framed(core, waiter, *win);
    ex_command(core, "call cursor(1, 1)");

    feed(core, "/al");
    wait_matches(core, waiter, b, &AL, "after /al");
    feed(core, "p");
    wait_matches(core, waiter, b, &ALP, "after /alp");
    feed(core, "h");
    wait_matches(core, waiter, b, &ALPH, "after /alph");
    feed(core, "a");
    let tick = wait_matches(core, waiter, b, &ALPHA, "after /alpha");
    core.send_input(key(Key::Backspace));
    wait_matches(core, waiter, b, &ALPH, "after /alpha<BS>");
    feed(core, "<Esc>");
    wait_matches(
        core,
        waiter,
        b,
        &[],
        "after <Esc>, the own list with no search",
    );
    let now = changedtick(core, cwd, b);
    assert_eq!(
        tick, now,
        "the typed pattern's list must carry buffer {b}'s changedtick; left is the tick of the \
         list of alpha, right the buffer's"
    );
}

// --- TY2 ---------------------------------------------------------------------------------------

/// TY2: each line typed, its record read, then `<Esc>`: `/alp/e` records the matches of `alp`,
/// `/a\/b` those of `a\/b`, `?a\?b` those of `a?b`, `/x[/]y` those of `x[/]y` and `/alp/;/two`
/// those of `two`; then, with `@/` `beta` and `v:hlsearch` 0, `//e` records those of `beta` and
/// `/alpha\|` none (premise P3).
#[test]
fn a_typed_line_is_read_as_neovims_incremental_search_reads_it() {
    let _lock = hold_setting();
    let case = start_case(start_panes, TY_TEXT);
    let Case {
        core,
        waiter,
        cwd,
        win,
        ..
    } = &case;
    let b = open_framed(core, waiter, *win);
    record_sends(&case, b);

    let rows = [
        ("/alp/e", &ALP[..], "alp, the pattern before the offset"),
        (
            "/a\\/b",
            &SLASH[..],
            "a\\/b, the escaped / read as part of the pattern",
        ),
        (
            "?a\\?b",
            &QMARK[..],
            "a?b, the escaped ? read as itself; (5,2,3) and on are a\\?b's",
        ),
        (
            "/x[/]y",
            &XY[..],
            "x[/]y, the / inside the collection read on; (7,8,10) is x['s",
        ),
        (
            "/alp/;/two",
            &TWO[..],
            "two, the chained pattern; alp's are those of the pattern before the chain",
        ),
    ];
    for (row, want, what) in rows {
        type_row(&case, row, want, what);
    }

    ex_command(core, "let @/ = 'beta'");
    ex_command(core, "nohlsearch");
    let state = probe_values(core, &["getreg('/')", "v:hlsearch"], &cwd.join("state.txt"));
    assert_eq!(
        state,
        ["beta", "0"],
        "premise: :let @/ = 'beta' and :nohlsearch leave @/ beta and v:hlsearch 0; left is each"
    );
    wait_matches(
        core,
        waiter,
        b,
        &[],
        "after :let @/ = 'beta' and :nohlsearch",
    );
    type_row(
        &case,
        "//e",
        &BETA,
        "beta, @/ for the empty pattern though v:hlsearch is 0",
    );
    type_row(
        &case,
        "/alpha\\|",
        &[],
        "none, since Neovim highlights none for a pattern that matches everything; alpha's are \
         the pattern's own",
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// Types the line `row` and asserts that the record of its last change holds `want`, `what`
/// saying what that is; then `<Esc>`.
fn type_row<C: CoreApi>(case: &Case<C>, row: &str, want: &[(u32, u32, u32)], what: &str) {
    forget_record(case);
    feed(&case.core, row);
    let read = record_of(case, row);
    assert_eq!(
        read.list, want,
        "at the change that made the line read {row}, the buffer's last wolf_search_matches must \
         hold the matches of {what}; left is that list as triples, sent {} times since the \
         recorder started",
        read.sends
    );
    feed(&case.core, "<Esc>");
}

// --- TY3 ---------------------------------------------------------------------------------------

/// TY3: after `/alpha<CR>`, `/` alone leaves the own list and sends nothing to its `<Esc>`; `/be`
/// publishes the matches of `be`, and two `<BS>` the own list again; after `:nohlsearch`, `/be`
/// and two `<BS>` publish the matches of `be` and then the own list, empty.
#[test]
fn with_nothing_typed_the_buffers_own_list_stands() {
    let _lock = hold_setting();
    let case = start_case(start_panes, TY_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let b = open_framed(core, waiter, *win);
    search_alpha(&case, b);

    count_notifications(core);
    feed(core, "/");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let open = held(core, b);
    assert_eq!(
        open.as_deref(),
        Some(&ALPHA[..]),
        "with / alone open, buffer {b}'s list must stay its own, alpha's; left is the list core \
         holds as triples, None for none"
    );
    feed(core, "<Esc>");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let count = sends(&case);
    assert_eq!(
        count, 0,
        "from before / alone to after its <Esc>, Neovim must send no wolf_search_matches; left is \
         how many it sent"
    );

    let backspaces = || {
        core.send_input(key(Key::Backspace));
        core.send_input(key(Key::Backspace));
    };
    feed(core, "/be");
    wait_matches(core, waiter, b, &BE, "after /be");
    backspaces();
    wait_matches(
        core,
        waiter,
        b,
        &ALPHA,
        "after /be<BS><BS>, the own list of alpha",
    );
    feed(core, "<Esc>");

    ex_command(core, "nohlsearch");
    wait_matches(core, waiter, b, &[], "after :nohlsearch");
    feed(core, "/be");
    wait_matches(core, waiter, b, &BE, "after /be with v:hlsearch 0");
    backspaces();
    wait_matches(
        core,
        waiter,
        b,
        &[],
        "after /be<BS><BS> with v:hlsearch 0, the own list, empty",
    );
    feed(core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- TY4 ---------------------------------------------------------------------------------------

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

/// TY4: after `/alpha<CR>`, a typed `\(`, which does not compile, publishes an empty list and
/// shows the user no error, and its `<Esc>` publishes the own list again.
#[test]
fn a_typed_pattern_that_does_not_compile_sends_an_empty_list_and_no_error() {
    let _lock = hold_setting();
    let case = start_case(start_panes, TY_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let b = open_framed(core, waiter, *win);
    search_alpha(&case, b);

    feed(core, "/\\(");
    wait_matches(core, waiter, b, &[], "after /\\(, which does not compile");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let toast = toast_text(core);
    assert!(
        !toast.contains("E54") && !toast.contains("Error"),
        "a typed pattern that does not compile must show the user no error; the toast reads \
         {toast:?}"
    );
    feed(core, "<Esc>");
    wait_matches(core, waiter, b, &ALPHA, "after /\\(<Esc>, the own list");
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- TY5 ---------------------------------------------------------------------------------------

/// TY5: after `/alpha<CR>`, with `'hlsearch'` off, and then with `'incsearch'` off, `/al` and its
/// `<Esc>` send no `wolf_search_matches` and leave the list as it was.
#[test]
fn with_either_option_off_a_typed_key_sends_nothing() {
    let _lock = hold_setting();
    let case = start_case(start_panes, TY_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let b = open_framed(core, waiter, *win);
    search_alpha(&case, b);

    ex_command(core, "set nohlsearch");
    wait_matches(core, waiter, b, &[], "after :set nohlsearch");
    let empty: &[(u32, u32, u32)] = &[];
    for (option, want) in [("'hlsearch'", empty), ("'incsearch'", &ALPHA[..])] {
        if option == "'incsearch'" {
            ex_command(core, "set hlsearch noincsearch");
            wait_matches(core, waiter, b, &ALPHA, "after :set hlsearch noincsearch");
        }
        count_notifications(core);
        feed(core, "/al");
        sync_settle(core, waiter, NEGATIVE_SETTLE);
        feed(core, "<Esc>");
        sync_settle(core, waiter, NEGATIVE_SETTLE);
        let count = sends(&case);
        let list = held(core, b);
        assert_eq!(
            (count, list.as_deref()),
            (0, Some(want)),
            "with {option} off, /al and its <Esc> must send no wolf_search_matches and leave \
             buffer {b}'s list as it was; left is how many Neovim sent and the list core holds \
             as triples"
        );
    }
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- TY6 ---------------------------------------------------------------------------------------

/// TY6: after `/alpha<CR>`, `/be` publishes the matches of `be`, and each of `<Esc>`, `<C-c>` and
/// `<C-\><C-n>` then the own list again; `/beta\|` publishes an empty list, and its `<CR>` the
/// own list of `beta\|`, whose matches of no text are left out (premise P6).
#[test]
fn each_way_out_of_a_typed_line_sends_the_buffers_own_list() {
    let _lock = hold_setting();
    let case = start_case(start_panes, TY_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let b = open_framed(core, waiter, *win);
    search_alpha(&case, b);

    for (keys, name) in [
        (vec![key(Key::Esc)], "<Esc>"),
        (vec![ctrl(Key::Char('c'))], "<C-c>"),
        (
            vec![ctrl(Key::Char('\\')), ctrl(Key::Char('n'))],
            "<C-\\><C-n>",
        ),
    ] {
        feed(core, "/be");
        wait_matches(core, waiter, b, &BE, &format!("after /be, before {name}"));
        for k in keys {
            core.send_input(k);
        }
        // Neovim drops keys typed after a <C-c> until a request reaches it (premise P5).
        let _ = core.list_buffers();
        wait_matches(
            core,
            waiter,
            b,
            &ALPHA,
            &format!("after /be{name}, the own list"),
        );
    }

    feed(core, "/beta\\|");
    wait_matches(core, waiter, b, &[], "after /beta\\|");
    feed(core, "<CR>");
    wait_matches(
        core,
        waiter,
        b,
        &BETA,
        "after /beta\\|<CR>, the own list of beta\\|",
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- TY7 ---------------------------------------------------------------------------------------

/// TY7: after `/alpha<CR>`, `:%s/bet` and its `<Esc>` send no `wolf_search_matches` and leave the
/// own list, though Neovim's incremental search highlights `bet` there.
#[test]
fn a_colon_line_sends_nothing_for_a_typed_key() {
    let _lock = hold_setting();
    let case = start_case(start_panes, TY_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let b = open_framed(core, waiter, *win);
    search_alpha(&case, b);

    count_notifications(core);
    feed(core, ":%s/bet");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    feed(core, "<Esc>");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let count = sends(&case);
    let list = held(core, b);
    assert_eq!(
        (count, list.as_deref()),
        (0, Some(&ALPHA[..])),
        ":%s/bet and its <Esc> must send no wolf_search_matches and leave buffer {b}'s own list, \
         alpha's; left is how many Neovim sent and the list core holds as triples"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- TY8 ---------------------------------------------------------------------------------------

/// TY8: after `/alpha<CR>`, `/al` publishes the matches of `al`; a `<C-r>=` line opened inside it,
/// with `'ph'` typed, leaves them; its `<CR>`, which puts `ph` in the outer line, publishes those
/// of `alph`, and the outer line's `<Esc>` the own list.
#[test]
fn a_line_opened_inside_a_typed_line_neither_reads_nor_ends_it() {
    let _lock = hold_setting();
    let case = start_case(start_panes, TY_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let b = open_framed(core, waiter, *win);
    search_alpha(&case, b);

    feed(core, "/al");
    wait_matches(core, waiter, b, &AL, "after /al");
    core.send_input(ctrl(Key::Char('r')));
    feed(core, "='ph'");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let nested = held(core, b);
    assert_eq!(
        nested.as_deref(),
        Some(&AL[..]),
        "while a <C-r>= line opened inside /al reads 'ph', buffer {b}'s list must stay al's; left \
         is the list core holds as triples"
    );
    feed(core, "<CR>");
    wait_matches(
        core,
        waiter,
        b,
        &ALPH,
        "after the nested line's <CR> makes the outer line /alph",
    );
    feed(core, "<Esc>");
    wait_matches(core, waiter, b, &ALPHA, "after /alph<Esc>, the own list");
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- TY9 ---------------------------------------------------------------------------------------

/// The second document TY9 shows in place.
const OTHER_DOC: &str = "doc2.md";

/// [`OTHER_DOC`]'s text, whose one `alp` is at line 3.
const OTHER_TEXT: &str = "# Other\n\nalp in the other\n";

/// The document TY9 shows and then hides.
const HIDDEN_DOC: &str = "doc3.md";

/// [`HIDDEN_DOC`]'s text, which holds an `alp` too.
const HIDDEN_TEXT: &str = "# Hidden\n\nalp hidden\n";

/// TY9: with [`DOC`] in the first pane, [`OTHER_DOC`] in a second pane in place and
/// [`HIDDEN_DOC`] shown and then hidden, `/alp` typed in the first publishes the typed matches of
/// both shown buffers, and Neovim sends the hidden buffer no `wolf_search_matches`.
#[test]
fn every_buffer_a_window_in_place_shows_takes_the_typed_list_and_no_other() {
    let _lock = hold_setting();
    let case = start_case(start_panes, TY_TEXT);
    let Case {
        core,
        waiter,
        cwd,
        pane,
        win,
    } = &case;
    std::fs::write(cwd.join(OTHER_DOC), OTHER_TEXT).expect("failed to write doc2.md");
    std::fs::write(cwd.join(HIDDEN_DOC), HIDDEN_TEXT).expect("failed to write doc3.md");
    edit_in(core, waiter, *win, HIDDEN_DOC);
    let hidden =
        window_bufnr(core, *win).expect("edit_in returned only once the window showed doc3.md");
    let b = open_framed(core, waiter, *win);

    let (second_pane, layout) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let second = pane_window(&layout, second_pane);
    edit_in(core, waiter, second, OTHER_DOC);
    let other =
        window_bufnr(core, second).expect("edit_in returned only once the window showed doc2.md");
    poll_synced(
        core,
        waiter,
        &format!("premise: window {second}'s frame to name buffer {other}, {OTHER_DOC}"),
        |c| {
            c.read_snapshot()
                .in_place_frame(second)
                .map(|(f, _)| f.source_bufnr)
        },
        |source| *source == Some(other),
    );
    focus_pane_now(core, waiter, *pane);
    record_sends(&case, b);

    feed(core, "/alp");
    let want = (Some(ALP.to_vec()), Some(vec![(3, 0, 3)]));
    poll_synced(
        core,
        waiter,
        &format!(
            "buffer {b}'s matches to be {:?} and buffer {other}'s {:?} after /alp; the last \
             observation is each as triples",
            want.0, want.1
        ),
        |c| (held(c, b), held(c, other)),
        |read| *read == want,
    );
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    feed(core, "<Esc>");
    let counts = (recorded_sends(&case, hidden), recorded_sends(&case, other));
    assert!(
        counts.0 == 0 && counts.1 > 0,
        "through /alp and its <Esc>, Neovim must send no wolf_search_matches for buffer {hidden}, \
         {HIDDEN_DOC}, which no window shows, and some for buffer {other}, {OTHER_DOC}; left is \
         how many it sent for each, (hidden, shown): {counts:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- TY10 --------------------------------------------------------------------------------------

/// The rendered text of unit `unit`, `F-L`, in `html`, a body's HTML: the content of the element
/// whose unit tag names it, with every tag removed; `None` when no element carries that tag.
fn unit_text(html: &str, unit: &str) -> Option<String> {
    let attribute = format!("data-wolf-unit=\"{unit} {}\"", unit_key());
    let at = html.find(&attribute)?;
    let open = html[..at].rfind('<')?;
    let name: String = html[open + 1..]
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect();
    let content = at + html[at..].find('>')? + 1;
    let end = content + html[content..].find(&format!("</{name}>"))?;
    let mut text = String::new();
    let mut in_tag = false;
    for c in html[content..end].chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    Some(text)
}

/// What [`painted`] reads: a version and each range's unit and text.
type Painted = (u64, Vec<(String, Option<String>)>);

/// What a string `search_paint` answered paints, read in one snapshot: the version it names and,
/// for each range of its one set, [`SEARCH_SET`], the range's unit `F-L` and the text it covers in
/// that unit's rendered text in buffer `bufnr`'s body of that version, `None` where that body has
/// no such unit or the range runs past its text. `Err` says why the string reads otherwise.
fn painted(snap: &Snapshot, bufnr: i64, paint: &str) -> Result<Painted, String> {
    let value: serde_json::Value =
        serde_json::from_str(paint).map_err(|e| format!("{paint:?} does not parse: {e}"))?;
    let version = value["version"]
        .as_u64()
        .ok_or_else(|| format!("{paint:?} names no version"))?;
    let sets = value["sets"]
        .as_array()
        .ok_or_else(|| format!("{paint:?} holds no sets"))?;
    let [set] = sets.as_slice() else {
        return Err(format!("{paint:?} must hold one set, {SEARCH_SET}"));
    };
    if set["name"].as_str() != Some(SEARCH_SET) {
        return Err(format!("{paint:?}'s set is not named {SEARCH_SET}"));
    }
    let body = snap
        .in_place_body(bufnr, version)
        .ok_or_else(|| format!("{paint:?} names body {version}, which buffer {bufnr} lacks"))?;
    let ranges = set["ranges"]
        .as_array()
        .ok_or_else(|| format!("{paint:?}'s set holds no ranges"))?;
    let mut read = Vec::new();
    for range in ranges {
        let numbers: Vec<usize> = range
            .as_array()
            .map(|r| {
                r.iter()
                    .filter_map(serde_json::Value::as_u64)
                    .filter_map(|n| usize::try_from(n).ok())
                    .collect()
            })
            .unwrap_or_default();
        let [first, last, start, end] = numbers[..] else {
            return Err(format!(
                "{paint:?} holds the range {range}, not four counts"
            ));
        };
        let unit = format!("{first}-{last}");
        let text = unit_text(&body.body, &unit).and_then(|t| t.get(start..end).map(str::to_owned));
        read.push((unit, text));
    }
    Ok((version, read))
}

/// One read of buffer `bufnr` and window `win`: the buffer's matches, and the tick of the body
/// the window's string names beside what [`painted`] reads of that string, `None` for no string.
type PaintRead = (Option<Held>, Option<(Option<u64>, Result<Painted, String>)>);

/// Reads [`PaintRead`] from one snapshot.
fn paint_read<C: CoreApi>(core: &C, bufnr: i64, win: i64) -> PaintRead {
    let snap = core.read_snapshot();
    let paint = search_paint(&snap, win).map(|paint| {
        let read = painted(&snap, bufnr, &paint);
        let tick = read
            .as_ref()
            .ok()
            .and_then(|(version, _)| snap.in_place_body(bufnr, *version))
            .map(|body| body.tick);
        (tick, read)
    });
    (matches_of(&snap, bufnr), paint)
}

/// TY10: with a second window in place on [`DOC`]'s buffer, `/alp` typed in the first gives the
/// second's string the typed matches, painted on a body at the list's tick, each reading `alp`
/// in its unit's rendered text.
#[test]
fn a_second_window_on_the_buffer_paints_the_typed_matches() {
    let _lock = hold_setting();
    let case = start_case(start_panes, TY_TEXT);
    let Case {
        core,
        waiter,
        pane,
        win,
        ..
    } = &case;
    let b = open_framed(core, waiter, *win);
    let (second_pane, layout) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let second = pane_window(&layout, second_pane);
    wait_framed(core, waiter, second, b);
    focus_pane_now(core, waiter, *pane);

    feed(core, "/alp");
    let texts: Vec<(String, Option<String>)> = ["3-4", "3-4", "11-11"]
        .iter()
        .map(|unit| ((*unit).to_owned(), Some("alp".to_owned())))
        .collect();
    poll_synced(
        core,
        waiter,
        &format!(
            "after /alp in window {win}, buffer {b}'s matches to be {ALP:?} and window {second}'s \
             string to paint {texts:?} on a body at their tick. A string painting nothing means \
             the second window never took the typed list; the last observation is the matches \
             as (tick, triples), then the string's body's tick and what it paints"
        ),
        |c| paint_read(c, b, second),
        |(matches, paint)| {
            let (Some((at, ranges)), Some((Some(tick), Ok((_, read))))) = (matches, paint) else {
                return false;
            };
            at == tick && ranges == &ALP && read == &texts
        },
    );
    feed(core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- TY11 --------------------------------------------------------------------------------------

/// `MATCH_LIMIT` of `runtime/nvim/init.lua`, the most matches one list holds, re-typed here so
/// that TY11's fixture is longer than one list.
const MATCH_LIMIT: u32 = 5000;

/// The lines of TY11's fixture past [`MATCH_LIMIT`].
const LONG_EXTRA: u32 = 1000;

/// TY11: on a buffer of [`HEADING`], a blank line and `MATCH_LIMIT + 1000` lines `alpha N`,
/// `?alpha` typed from line 1 wraps to the last line (premise P4), and the typed list holds
/// `MATCH_LIMIT` matches on one run of lines that ends at the last line.
#[test]
fn a_typed_list_is_cut_around_the_match_the_line_lands_on() {
    let _lock = hold_setting();
    let lines = MATCH_LIMIT + LONG_EXTRA;
    let text: String = (1..=lines).map(|n| format!("alpha {n}\n")).collect();
    let case = start_case(start_panes, &format!("# {HEADING}\n\n{text}"));
    let Case {
        core, waiter, win, ..
    } = &case;
    let b = open_framed(core, waiter, *win);
    // The heading and its blank line come first, so line `alpha N` is buffer line N + 2.
    let last = lines + 2;
    ex_command(core, "call cursor(1, 1)");
    feed(core, "?alpha");
    let ranges = poll_synced(
        core,
        waiter,
        &format!(
            "buffer {b}'s matches to be those of alpha, every range five bytes long, after ?alpha \
             from line 1; the last observation's (line, start, end) triples"
        ),
        |c| held(c, b),
        |matches| {
            matches
                .as_ref()
                .is_some_and(|r| !r.is_empty() && r.iter().all(|&(_, start, end)| end - start == 5))
        },
    )
    .expect("the poll returned only once the matches were there");
    let matched: Vec<u32> = ranges.iter().map(|&(line, _, _)| line).collect();
    let (low, high) = (
        matched.first().copied().unwrap_or(0),
        matched.last().copied().unwrap_or(0),
    );
    let contiguous = matched.windows(2).all(|w| w[1] == w[0] + 1);
    assert!(
        contiguous && high == last && matched.len() == MATCH_LIMIT as usize,
        "?alpha from line 1, which lands on the last line {last}, must publish {MATCH_LIMIT} \
         matches on one run of lines ending at line {last}; they are {} from line {low} to \
         {high}, contiguous: {contiguous}",
        matched.len()
    );
    feed(core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- TY12 --------------------------------------------------------------------------------------

/// TY12: `/alp` records the matches of `alp` with a count of sends `c`; a `/` after it, making
/// `/alp/`, and an `e`, making `/alp/e`, leave the pattern, and each records the count `c`.
#[test]
fn a_key_that_leaves_the_pattern_sends_nothing() {
    let _lock = hold_setting();
    let case = start_case(start_panes, TY_TEXT);
    let Case {
        core, waiter, win, ..
    } = &case;
    let b = open_framed(core, waiter, *win);
    record_sends(&case, b);

    forget_record(&case);
    feed(core, "/alp");
    let typed = record_of(&case, "/alp");
    assert_eq!(
        typed.list, ALP,
        "at the change that made the line read /alp, buffer {b}'s last wolf_search_matches must \
         hold the matches of alp; left is that list as triples"
    );
    for (keys, line) in [("/", "/alp/"), ("e", "/alp/e")] {
        forget_record(&case);
        feed(core, keys);
        let read = record_of(&case, line);
        assert_eq!(
            (read.sends, read.list.as_slice()),
            (typed.sends, &ALP[..]),
            "{keys} typed after /alp, making {line}, leaves the pattern alp, so it must send \
             buffer {b} no wolf_search_matches; left is the count of sends and the last list at \
             {line}, right those at /alp"
        );
    }
    feed(core, "<Esc>");
    case.core.shutdown().expect("shutdown should be Ok");
}
