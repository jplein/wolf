//! Integration tests of the search matches Neovim sends for each buffer a window that edits in
//! place shows, and the string core answers for that window's page, by
//! `specs/edit-in-place.md#search-matches`, against a real, hermetic Neovim: the matches of `/`,
//! `*` and `:let @/` at the buffer's tick, none while Neovim highlights none, the case options,
//! an edit, a pattern that does not compile or matches no text, a cursor move, a plain pane, and
//! the bound on a long buffer. SM1 and SM2 also run through a session server.
//!
//! Every case writes the edit-in-place setting before it starts its core, so it holds
//! [`hold_setting`]'s lock for its whole run. With the setting on, the first pane's window shows
//! the startup buffer in place before the case's `:e`, so every read here is of the case's own
//! buffer. A poll calls `sync_panes` before it reads the snapshot, since an in-process core tells
//! Neovim which windows edit in place only on its caller's thread. A count that must stay at zero
//! is read after [`sync_settle`] for [`NEGATIVE_SETTLE`].
//!
//! A page range is read against the rendered text of its unit in the body its string names:
//! that unit's tagged element in the body's HTML with its tags removed, which for the one-line
//! plain paragraphs of [`DOC_TEXT`] is the line. SM3, SM4, SM6, SM7, SM8, SM11 and SM12 run in
//! process alone: what they assert is what Neovim sends and core folds, which a client relays as
//! SM1 and SM2 show.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim with `tools/nvim-probe.sh`.
//!
//! - `:let @/` after `:nohlsearch` leaves `v:hlsearch` at 0, and `n` sets it to 1 again (SM2),
//!   measured with `nix develop --command tools/nvim-probe.sh --ex 'call setline(1, ["alpha",
//!   "beta"])' --keys '/alpha<CR>' --eval 'v:hlsearch' --keys ':nohlsearch<CR>' --eval
//!   'v:hlsearch' --keys ':let @/ = "beta"<CR>' --eval 'v:hlsearch' --keys 'n' --eval
//!   'v:hlsearch'`, which printed `1`, `0`, `0`, `1`. So every step of SM3 runs while it is 1.
//! - With `v:hlsearch` 1, `:let @/ = "\\("` shows no message and leaves `v:errmsg` empty (SM6),
//!   measured with `nix develop --command tools/nvim-probe.sh --ui 40x6 --wolf --only
//!   msg_show,msg_clear --ex 'call setline(1, ["alpha (", "beta"])' --keys '/alpha<CR>' --eval
//!   'v:hlsearch' --keys ':let @/ = "\\("<CR>' --eval '[v:hlsearch, getreg("/"), v:errmsg]'
//!   --keys 'j' --keys 'k' --eval 'v:errmsg'`, which printed no `msg_show`. So a toast holding
//!   `E54` comes from Wolf's runtime.
//! - `:w` raises `changedtick` only when it resets `'modified'`, by one and with no change to
//!   the text, and a search after it leaves the tick, so SM12 sets `'modified'` before its `:w`.
//!   Over a file written by `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX") && printf 'alpha
//!   one\n\nbeta two\n' >"$p/doc.md"`, `nix develop --command tools/nvim-probe.sh --ui 40x6
//!   --wolf --only '' --ex "e $p/doc.md" --keys '/alpha<CR>' --eval 'b:changedtick' --keys
//!   ':w<CR>' --eval 'b:changedtick' --eval '&modified' --keys '/beta<CR>' --eval
//!   'b:changedtick' --keys ':w<CR>' --eval 'b:changedtick'` printed `2`, `2`, `0`, `2`, `2`,
//!   and `nix develop --command tools/nvim-probe.sh --ui 40x6 --wolf --only '' --keys ":e
//!   $p/doc.md<CR>" --keys '/alpha<CR>' --eval '[b:changedtick, &modified]' --keys ':set
//!   modified<CR>' --eval '[b:changedtick, &modified]' --keys ':w<CR>' --eval '[b:changedtick,
//!   &modified]' --keys '/beta<CR>' --eval '[b:changedtick, &modified]'` printed `[2,0]`,
//!   `[2,1]`, `[3,0]`, `[3,0]`.
//! - Keys `feedkeys()` queues come to Neovim at once, so its incremental search moves the cursor
//!   at none of a pattern's keys that come with a `<CR>` after them (SM11). `nix develop --command
//!   tools/nvim-probe.sh --ui 80x24 --only '' --ex 'call setline(1, ["# Search", ""] +
//!   map(range(1, 6000), {_, n -> "alpha " .. n}))' --ex 'set incsearch hlsearch' --ex 'call
//!   cursor(3002, 1)' --ex 'autocmd CmdlineChanged / let g:seen = get(g:, "seen", []) +
//!   [getcmdline() .. ":" .. line(".")]' --keys ':call feedkeys("/alpha\<lt>CR>", "t")<CR>'
//!   --eval '[g:seen, line(".")]'` printed
//!   `[["a:3002","al:3002","alp:3002","alph:3002","alpha:3002"],3003]`.
//!
//! | ID | Test |
//! | --- | --- |
//! | SM1 | [`a_search_publishes_the_buffers_matches_and_the_pages_string`] |
//! | SM2 | [`nohlsearch_publishes_none_and_n_publishes_them_again`] |
//! | SM3 | [`star_let_and_the_case_options_change_the_list_as_neovims_highlight`] |
//! | SM4 | [`a_typed_match_is_painted_only_on_the_body_at_its_tick`] |
//! | SM6 | [`a_pattern_that_does_not_compile_or_matches_no_text_publishes_none`] |
//! | SM7 | [`a_cursor_move_sends_no_matches_and_changes_no_string`] |
//! | SM8 | [`a_buffer_only_a_plain_pane_shows_sends_no_matches`] |
//! | SM11 | [`a_long_buffers_list_is_cut_around_the_cursor`] |
//! | SM12 | [`a_search_across_a_write_paints_on_the_body_at_the_writes_tick`] |

mod common;

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use common::{
    count_notifications, ex_command, feed, hold_setting, insert_text, notification_count,
    pane_window, poll_layout, poll_synced, poll_until, probe_values, set_setting, start_panes,
    start_served_panes, sync_settle, type_str, FlushWaiter, Panes,
};
use wolf_core::markdown::projection::{search_paint, SourceRange, SEARCH_SET};
use wolf_core::markdown::unit_key;
use wolf_core::{CoreApi, EditMode, SessionClient, Snapshot};

/// How long a notification that must not come is given to come anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The Markdown file every case's start writes into its cwd.
const DOC: &str = "doc.md";

/// [`DOC`]'s text: one-line plain paragraphs, each with a blank line after it but the last, so
/// its units are `1-2`, `3-4` and so on to `13-14`, then `15-15`.
const DOC_TEXT: &str = "# Search\n\nalpha one and alpha two\n\nThe second unit holds alpha.\n\n\
                        alpha three\n\nbeta nine\n\nBeta eleven\n\ngamma and beta\n\nalph bravo\n";

/// The text of [`DOC_TEXT`]'s heading, which a body rendered from it holds.
const HEADING: &str = "Search";

/// Every `alpha` of [`DOC_TEXT`], in buffer order, as `(line, start, end)`.
const ALPHAS: [(u32, u32, u32); 4] = [(3, 0, 5), (3, 14, 19), (5, 22, 27), (7, 0, 5)];

/// The line of [`DOC_TEXT`] that SM4 types the `a` of `alpha` into.
const ALPH_LINE: u32 = 15;

/// A started case: its core, its waiter, its cwd holding [`DOC`], and its first pane's window.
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

/// Edits [`DOC`] in Neovim's current window, which is `win`, waits until `win` shows it and
/// returns its buffer number.
fn open_doc<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64) -> i64 {
    ex_command(core, &format!("e {DOC}"));
    poll_until(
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
    .expect("poll_until returned only once the window showed the document")
}

/// Opens [`DOC`] in window `win` and waits for the window's frame of it, whose body holds
/// [`HEADING`]. Returns the buffer number.
fn open_framed<C: CoreApi>(core: &C, waiter: &FlushWaiter, win: i64) -> i64 {
    let b = open_doc(core, waiter, win);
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

/// The units and texts of [`ALPHAS`] as [`painted`] reads them on a body of [`DOC_TEXT`].
fn alphas_painted() -> Vec<(String, Option<String>)> {
    ["3-4", "3-4", "5-6", "7-8"]
        .iter()
        .map(|unit| ((*unit).to_owned(), Some("alpha".to_owned())))
        .collect()
}

/// One read of buffer `bufnr` and window `win`: the buffer's matches, the version and tick of the
/// body the window's frame names, `None` without a frame of the buffer, and the window's string.
type SearchRead = (Option<Held>, Option<(u64, u64)>, Option<String>);

/// Reads [`SearchRead`] from one snapshot.
fn search_read<C: CoreApi>(core: &C, bufnr: i64, win: i64) -> SearchRead {
    let snap = core.read_snapshot();
    let body = snap
        .in_place_frame(win)
        .filter(|(frame, _)| frame.source_bufnr == bufnr)
        .map(|(frame, body)| (frame.body_version, body.tick));
    (matches_of(&snap, bufnr), body, search_paint(&snap, win))
}

/// Buffer `bufnr`'s `changedtick`, read from Neovim.
fn changedtick<C: CoreApi>(core: &C, cwd: &std::path::Path, bufnr: i64) -> u64 {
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

/// Types `/alpha<CR>` from line 1 of [`DOC`] in place and waits until the snapshot holds the
/// buffer's matches of [`ALPHAS`] and a string for the window. Asserts SM1 on that read, and
/// returns the buffer and the string.
fn search_alpha<C: CoreApi>(case: &Case<C>) -> (i64, String) {
    let Case {
        core,
        waiter,
        cwd,
        win,
    } = case;
    let win = *win;
    let b = open_framed(core, waiter, win);
    feed(core, "/alpha<CR>");
    let want = ALPHAS.to_vec();
    let (matches, body, paint) = poll_synced(
        core,
        waiter,
        &format!(
            "buffer {b}'s matches to be every alpha, {want:?}, and window {win} to have a \
             string; the last observation is the matches as (tick, triples), the frame's body \
             as (version, tick) and the string"
        ),
        |c| search_read(c, b, win),
        |(matches, _, paint)| {
            matches.as_ref().is_some_and(|(_, ranges)| ranges == &want) && paint.is_some()
        },
    );
    let (tick, _) = matches.expect("the poll returned only once the matches were there");
    let paint = paint.expect("the poll returned only once the string was there");
    let now = changedtick(core, cwd, b);
    assert_eq!(
        tick, now,
        "buffer {b}'s matches must carry its changedtick; left is the matches' tick, right the \
         buffer's"
    );
    let snap = core.read_snapshot();
    let read = painted(&snap, b, &paint);
    drop(snap);
    let (version, texts) = read.unwrap_or_else(|why| panic!("window {win}'s string: {why}"));
    assert_eq!(
        (Some(version), body.map(|(_, body_tick)| body_tick)),
        (body.map(|(v, _)| v), Some(tick)),
        "window {win}'s string must name the body its frame names, which must be at the \
         matches' tick {tick}; left is the string's version and the frame's body's tick, right \
         the frame's body's version and the matches' tick"
    );
    assert_eq!(
        texts,
        alphas_painted(),
        "window {win}'s string must hold a range for each alpha, in its unit, reading `alpha` in \
         the unit's rendered text; left is each range's unit and the text it covers, None for \
         one past its unit's text"
    );
    (b, paint)
}

/// SM1.
#[test]
fn a_search_publishes_the_buffers_matches_and_the_pages_string() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    search_alpha(&case);
    case.core.shutdown().expect("shutdown should be Ok");
}

/// SM1 through a session server: SM1's steps, and the client's replica never diverged from the
/// server's.
#[test]
fn a_search_publishes_the_buffers_matches_and_the_pages_string_through_server() {
    let _lock = hold_setting();
    let case = start_case(true, start_served_panes, DOC_TEXT);
    search_alpha(&case);
    assert_no_divergence(&case.core, "the matches and the string");
    case.core.shutdown().expect("shutdown should be Ok");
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

/// SM2.
#[test]
fn nohlsearch_publishes_none_and_n_publishes_them_again() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    nohlsearch_case(&case);
    case.core.shutdown().expect("shutdown should be Ok");
}

/// SM2 through a session server: SM2's steps, and the client's replica never diverged from the
/// server's.
#[test]
fn nohlsearch_publishes_none_and_n_publishes_them_again_through_server() {
    let _lock = hold_setting();
    let case = start_case(true, start_served_panes, DOC_TEXT);
    nohlsearch_case(&case);
    assert_no_divergence(&case.core, "the matches and the strings");
    case.core.shutdown().expect("shutdown should be Ok");
}

/// SM2's body: after SM1's search, `:nohlsearch` publishes an empty list and a string painting no
/// range, and `n`, which turns the highlight on again, publishes SM1's list again.
fn nohlsearch_case<C: CoreApi>(case: &Case<C>) {
    let (b, _) = search_alpha(case);
    let Case {
        core, waiter, win, ..
    } = case;
    let win = *win;
    ex_command(core, "nohlsearch");
    let (matches, _, paint) = poll_synced(
        core,
        waiter,
        &format!(
            "buffer {b}'s matches to be empty after :nohlsearch; the last observation is the \
             matches as (tick, triples), the frame's body and the string"
        ),
        |c| search_read(c, b, win),
        |(matches, _, _)| matches.as_ref().is_some_and(|(_, r)| r.is_empty()),
    );
    let snap = core.read_snapshot();
    let read = paint.as_deref().map(|p| painted(&snap, b, p));
    drop(snap);
    let texts = read.map(|r| r.map(|(_, texts)| texts));
    assert_eq!(
        texts,
        Some(Ok(Vec::new())),
        "after :nohlsearch window {win}'s string must paint no range, so the page clears at once; \
         left is what it paints, None for no string, beside the matches {matches:?}"
    );

    type_str(core, "n");
    let want = ALPHAS.to_vec();
    poll_synced(
        core,
        waiter,
        &format!(
            "buffer {b}'s matches to be every alpha again, {want:?}, after n turns the highlight \
             on; the last observation is the matches as (tick, triples)"
        ),
        |c| matches_of(&c.read_snapshot(), b),
        |matches| matches.as_ref().is_some_and(|(_, r)| r == &want),
    );
}

/// Polls until buffer `bufnr`'s published matches are `want`, `step` naming the step.
fn wait_matches<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    bufnr: i64,
    want: &[(u32, u32, u32)],
    step: &str,
) {
    poll_synced(
        core,
        waiter,
        &format!(
            "buffer {bufnr}'s matches to be exactly {want:?} {step}, as Neovim's own highlight \
             shows them; the last observation is the matches as (tick, triples)"
        ),
        |c| matches_of(&c.read_snapshot(), bufnr),
        |matches| matches.as_ref().is_some_and(|(_, r)| r == want),
    );
}

/// SM3: with the highlight on, `*` on a word, `:let @/` twice, `:set ignorecase`, and
/// `'smartcase'` with a pattern holding an upper-case letter each change the list to the matches
/// Neovim highlights. In process alone, as the module's doc says.
#[test]
fn star_let_and_the_case_options_change_the_list_as_neovims_highlight() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let (b, _) = search_alpha(&case);
    let Case { core, waiter, .. } = &case;

    ex_command(core, "call cursor(9, 1)");
    type_str(core, "*");
    let betas = [(9, 0, 4), (13, 10, 14)];
    wait_matches(
        core,
        waiter,
        b,
        &betas,
        "after * on line 9's beta, \\<beta\\>",
    );
    ex_command(core, "let @/ = 'gamma'");
    wait_matches(core, waiter, b, &[(13, 0, 5)], "after :let @/ = 'gamma'");
    ex_command(core, "let @/ = 'beta'");
    wait_matches(core, waiter, b, &betas, "after :let @/ = 'beta'");
    ex_command(core, "set ignorecase");
    wait_matches(
        core,
        waiter,
        b,
        &[(9, 0, 4), (11, 0, 4), (13, 10, 14)],
        "after :set ignorecase, which adds line 11's Beta",
    );
    ex_command(core, "set smartcase");
    ex_command(core, "let @/ = 'Beta'");
    wait_matches(
        core,
        waiter,
        b,
        &[(11, 0, 4)],
        "after :set smartcase and :let @/ = 'Beta', whose upper-case B matches with case",
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// SM4: after `/alpha<CR>`, typing the `a` that makes `alph bravo` read `alpha bravo` gives, once
/// the body at the new tick exists, a string naming that body with a range on the line's unit
/// reading `alpha`; and no string read on the way pairs ranges with a body they do not read
/// `alpha` in. In process alone, as the module's doc says.
#[test]
fn a_typed_match_is_painted_only_on_the_body_at_its_tick() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let (b, _) = search_alpha(&case);
    let Case {
        core, waiter, win, ..
    } = &case;
    let win = *win;
    let first_tick = matches_of(&core.read_snapshot(), b)
        .map(|(tick, _)| tick)
        .expect("search_alpha returned only once the matches were there");

    ex_command(core, &format!("call cursor({ALPH_LINE}, 5)"));
    insert_text(core, waiter, "a");
    let unit = format!("{ALPH_LINE}-{ALPH_LINE}");
    let strays: RefCell<Vec<String>> = RefCell::new(Vec::new());
    poll_synced(
        core,
        waiter,
        &format!(
            "window {win}'s string to name a body of buffer {b} above tick {first_tick} and \
             paint unit {unit} reading `alpha`; the last observation is the body's tick and \
             what the string paints"
        ),
        |c| {
            let snap = c.read_snapshot();
            let paint = search_paint(&snap, win)?;
            let read = painted(&snap, b, &paint);
            let tick = read
                .as_ref()
                .ok()
                .and_then(|(version, _)| snap.in_place_body(b, *version))
                .map(|body| body.tick);
            Some((tick, read))
        },
        |read| {
            let Some((tick, read)) = read else {
                return false;
            };
            if let Ok((version, texts)) = read {
                let wrong: Vec<_> = texts
                    .iter()
                    .filter(|(_, text)| text.as_deref() != Some("alpha"))
                    .collect();
                if !wrong.is_empty() {
                    strays
                        .borrow_mut()
                        .push(format!("body {version} at tick {tick:?}: {wrong:?}"));
                }
            }
            tick.is_some_and(|t| t > first_tick)
                && read.as_ref().is_ok_and(|(_, texts)| {
                    texts.contains(&(unit.clone(), Some("alpha".to_owned())))
                })
        },
    );
    let strays = strays.into_inner();
    assert!(
        strays.is_empty(),
        "every string read while the edit landed must paint ranges reading `alpha` in the body \
         it names; these painted other text, as the body, its tick and each (unit, text): \
         {strays:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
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

/// The tick `read`'s matches and the body its string names share, when the matches are `want`
/// and the string paints `texts`; `None` otherwise.
fn paints_at(
    read: &PaintRead,
    want: &[(u32, u32, u32)],
    texts: &[(String, Option<String>)],
) -> Option<u64> {
    let (Some((at, ranges)), Some((Some(tick), Ok((_, painted))))) = read else {
        return None;
    };
    (at == tick && ranges == want && painted == texts).then_some(*tick)
}

/// SM12: after `/alpha<CR>`, a `:w` of the modified buffer raises its tick with no change to the
/// text, and the window's string then paints every alpha on a body at the write's tick, the
/// matches at that tick too; after `/beta<CR>` it paints every beta on a body at that tick. In
/// process alone, as the module's doc says.
#[test]
fn a_search_across_a_write_paints_on_the_body_at_the_writes_tick() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let (b, _) = search_alpha(&case);
    let Case {
        core,
        waiter,
        cwd,
        win,
    } = &case;
    let win = *win;
    let first_tick = matches_of(&core.read_snapshot(), b)
        .map(|(tick, _)| tick)
        .expect("search_alpha returned only once the matches were there");

    ex_command(core, "set modified");
    ex_command(core, "w");
    let alphas = alphas_painted();
    let (matches, _) = poll_synced(
        core,
        waiter,
        &format!(
            "after :set modified and :w, window {win}'s string to name a body of buffer {b} \
             above tick {first_tick}, the buffer's matches to be every alpha, {ALPHAS:?}, at that \
             body's tick, and the string to paint {alphas:?}. A string still on the body at tick \
             {first_tick}, or none, means no body was rendered at the write's tick; the last \
             observation is the matches as (tick, triples), then the string's body's tick and \
             what it paints"
        ),
        |c| paint_read(c, b, win),
        |read| paints_at(read, &ALPHAS, &alphas).is_some_and(|tick| tick > first_tick),
    );
    let (written, _) = matches.expect("the poll returned only once the matches were there");
    let now = changedtick(core, cwd, b);
    assert_eq!(
        written, now,
        "the tick the string's body and the matches share after :w must be buffer {b}'s \
         changedtick; left is that tick, right the buffer's, and {first_tick} the tick before \
         the write"
    );

    feed(core, "/beta<CR>");
    let betas = [(9, 0, 4), (13, 10, 14)];
    let beta_texts: Vec<(String, Option<String>)> = ["9-10", "13-14"]
        .iter()
        .map(|unit| ((*unit).to_owned(), Some("beta".to_owned())))
        .collect();
    poll_synced(
        core,
        waiter,
        &format!(
            "after /beta<CR>, buffer {b}'s matches to be every beta, {betas:?}, at the write's \
             tick {written}, and window {win}'s string to name a body at that tick painting \
             {beta_texts:?}. Alpha's ranges mean the string never followed the new list; the \
             last observation is the matches as (tick, triples), then the string's body's tick \
             and what it paints"
        ),
        |c| paint_read(c, b, win),
        |read| paints_at(read, &betas, &beta_texts) == Some(written),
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

/// SM6: after `/alpha<CR>`, a pattern that does not compile publishes an empty list and shows the
/// user no error, and after `/alpha<CR>` again, `/\zs<CR>`, which matches only the empty string,
/// publishes an empty list too. In process alone, as the module's doc says.
#[test]
fn a_pattern_that_does_not_compile_or_matches_no_text_publishes_none() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let (b, _) = search_alpha(&case);
    let Case { core, waiter, .. } = &case;

    ex_command(core, "let @/ = '\\('");
    wait_matches(
        core,
        waiter,
        b,
        &[],
        "after :let @/ = '\\(', a pattern that does not compile",
    );
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let toast = toast_text(core);
    assert!(
        !toast.contains("E54") && !toast.contains("Error"),
        "a search pattern that does not compile must show the user no error; the toast reads \
         {toast:?}"
    );

    feed(core, "/alpha<CR>");
    wait_matches(core, waiter, b, &ALPHAS, "after /alpha<CR> again");
    feed(core, "/\\zs<CR>");
    wait_matches(
        core,
        waiter,
        b,
        &[],
        "after /\\zs<CR>, whose matches hold no text",
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// SM7: once SM1's string stands, moving the cursor within its unit sends no
/// `wolf_search_matches` and leaves the window's string as it was. In process alone, as the
/// module's doc says.
#[test]
fn a_cursor_move_sends_no_matches_and_changes_no_string() {
    let _lock = hold_setting();
    let case = start_case(true, start_panes, DOC_TEXT);
    let (_, before) = search_alpha(&case);
    let Case {
        core,
        waiter,
        cwd,
        win,
    } = &case;
    let win = *win;

    count_notifications(core);
    type_str(core, "lllll");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let after = search_paint(&core.read_snapshot(), win);
    let sends = notification_count(core, "wolf_search_matches", &cwd.join("count.txt"));
    assert_eq!(
        (sends, after.as_deref()),
        (0, Some(before.as_str())),
        "moving the cursor five columns within unit 3-4 must send no wolf_search_matches and \
         leave window {win}'s string as it was; left is how many Neovim sent and the string \
         after, right the string before"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// SM8: with the setting off, a Markdown buffer only a plain pane shows sends no
/// `wolf_search_matches` through `/alpha<CR>`, and core holds no matches for it. In process
/// alone, as the module's doc says.
#[test]
fn a_buffer_only_a_plain_pane_shows_sends_no_matches() {
    let _lock = hold_setting();
    let case = start_case(false, start_panes, DOC_TEXT);
    let Case {
        core,
        waiter,
        cwd,
        win,
    } = &case;

    count_notifications(core);
    let b = open_doc(core, waiter, *win);
    feed(core, "/alpha<CR>");
    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let held = matches_of(&core.read_snapshot(), b);
    let sends = notification_count(core, "wolf_search_matches", &cwd.join("count.txt"));
    assert_eq!(
        (sends, held),
        (0, None),
        "/alpha<CR> in buffer {b}, which only a plain pane shows, must send no \
         wolf_search_matches and leave core no matches for it; left is how many Neovim sent \
         and the matches core holds as (tick, triples)"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// `MATCH_LIMIT` of `runtime/nvim/init.lua`, the most matches one list holds, re-typed here so
/// that SM11's fixture is longer than one list.
const MATCH_LIMIT: u32 = 5000;

/// The lines of SM11's fixture past [`MATCH_LIMIT`].
const LONG_EXTRA: u32 = 1000;

/// The line SM11 searches from.
const LONG_FROM: u32 = 3000;

/// SM11: on a buffer of `MATCH_LIMIT + 1000` lines `alpha N`, `/alpha<CR>` from line 3000 lands
/// on line 3001 and publishes fewer matches than the buffer has lines, on one run of lines that
/// holds the cursor's line and reaches as far above it as below it, within a line. `feedkeys()`
/// queues the keys at once, so Neovim's incremental search moves the cursor at none of them, each
/// typed list is cut around line 3000, and the close sends the list again. In process alone, as
/// the module's doc says.
#[test]
fn a_long_buffers_list_is_cut_around_the_cursor() {
    let _lock = hold_setting();
    let lines = MATCH_LIMIT + LONG_EXTRA;
    let text: String = (1..=lines).map(|n| format!("alpha {n}\n")).collect();
    let case = start_case(true, start_panes, &format!("# {HEADING}\n\n{text}"));
    let Case {
        core, waiter, win, ..
    } = &case;
    let b = open_framed(core, waiter, *win);
    // The heading and its blank line come first, so line `alpha N` is buffer line N + 2.
    let from = LONG_FROM + 2;
    ex_command(core, &format!("call cursor({from}, 1)"));
    ex_command(core, r#"call feedkeys("/alpha\<CR>", "t")"#);
    let cursor = from + 1;
    let (count, low, high, contiguous) = poll_synced(
        core,
        waiter,
        &format!(
            "buffer {b}'s matches of alpha, every range five bytes long, to be published after \
             /alpha<CR> from line {from} on lines that reach as far above the cursor's line \
             {cursor} as below it, within one; the last observation is their count, their lowest \
             and highest lines and whether those run with no gap"
        ),
        |c| matches_of(&c.read_snapshot(), b).and_then(|(_, r)| alpha_run(&r)),
        |run| {
            run.is_some_and(|(_, low, high, _)| {
                low <= cursor && cursor <= high && (cursor - low).abs_diff(high - cursor) <= 1
            })
        },
    )
    .expect("the poll returned only once the matches were there");
    assert!(
        count < lines as usize,
        "a buffer of {lines} matching lines must publish fewer matches than that; it published \
         {count}, lines {low} to {high}"
    );
    assert!(
        contiguous,
        "the {count} matches published must lie on one run of lines; they run from line {low} to \
         {high} with a gap"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// SM11's reading of a list once every range is five bytes long, `alpha`'s length: how many
/// matches it holds, its lowest and highest lines, and whether those run with no gap.
fn alpha_run(ranges: &[(u32, u32, u32)]) -> Option<(usize, u32, u32, bool)> {
    let five = !ranges.is_empty() && ranges.iter().all(|&(_, start, end)| end - start == 5);
    let lines: Vec<u32> = ranges.iter().map(|&(line, _, _)| line).collect();
    let contiguous = lines.windows(2).all(|w| w[1] == w[0] + 1);
    five.then(|| (lines.len(), lines[0], lines[lines.len() - 1], contiguous))
}
