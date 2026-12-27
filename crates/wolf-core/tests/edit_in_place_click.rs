//! Integration tests of a mouse event over the page of an edit pane that edits in place, by
//! specs/edit-in-place.md#clicks, against a real, hermetic Neovim: a click on rendered text moving
//! the cursor and the active range, in a window that is not current too, and ending a selection;
//! a press, drag and release over the presented grid's cells selecting, and a double click on one
//! selecting a word; a drag that starts on rendered text, a plain click on a link and another
//! button's click moving nothing, and Alt-click on a link moving the cursor into its source; a
//! click after an edit the body has not caught up with; an answer naming a body or frame the
//! window does not show; and the click's retarget the presentation carries.
//!
//! Every case writes the edit-in-place setting on, so it holds [`hold_setting`]'s lock for its
//! whole run. It writes [`TEXT`] into the cwd as [`DOC`], edits it in the first pane's window,
//! asserts the units its body carries as a premise, and waits for the window's frame of that
//! document's buffer. Before the edit the window shows another listed buffer, which has a frame
//! of its own, so every wait filters frames by the case's buffer.
//!
//! EC1 asserts only what any client sees, so it also runs through a session server,
//! `<name>_through_server`, whose client's replica must never diverge. The rest run in process
//! alone, since what they assert is Neovim's answer to the click, which a client relays as EC1's
//! twin covers.
//!
//! ## The page a case describes
//!
//! A case builds what the page's `hit(x, y)` would answer by hand and sends it as a front-end
//! forwards it, in an `InputEvent::PageMouse`. Its `frame` names the window's frame as the
//! snapshot holds it. A text answer's offset is that of the caret after a word's first character,
//! which the frame's body's projection maps the word to, and the cursor it expects is where the
//! projection maps that caret back to, checked as a premise to be inside the word. A cell
//! answer's row and column are of the window's grid, whose row 0 is the range's first line while
//! the range fits the window. A case reads the cursor through [`probe_values`], and Visual mode
//! from the snapshot's cursor mode, since a probe's typed `:` would end it.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim, with `tools/nvim-probe.sh` from the repository root.
//!
//! - P1: under Wolf's runtime, which sets neither `number` nor `signcolumn`, a press at column 2
//!   of a window's grid puts the cursor on byte column 3, a drag after the press landed starts a
//!   characterwise selection from the press's cell to the drag's, a probe typed between them
//!   notwithstanding, and one press with Neovim's click count `"2"` selects the word under it
//!   (EC3, EC4). `p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX"); E='[line("'"'"'<"),
//!   col("'"'"'<"), line("'"'"'>"), col("'"'"'>"), visualmode()]'; nix develop --command
//!   tools/nvim-probe.sh --wolf --ui 40x12 --only '' --ex 'call setline(1, ["Third paragraph
//!   starts", "with a middle word", "and closes."])' --ex 'lua vim.api.nvim_input_mouse("left",
//!   "press", "", 2, 0, 2)' --keys ":call writefile([line('.'), col('.')], '$p/w')<CR>" --eval
//!   "readfile('$p/w')" --ex 'lua vim.api.nvim_input_mouse("left", "drag", "", 2, 1, 4)' --eval
//!   'mode(1)' --ex 'lua vim.api.nvim_input_mouse("left", "release", "", 2, 1, 4)' --keys
//!   '<Esc>' --eval "$E" --ex 'lua vim.api.nvim_input_mouse("left", "press", "2", 2, 1, 8)
//!   vim.api.nvim_input_mouse("left", "release", "", 2, 1, 8)' --eval 'mode(1)' --keys '<Esc>'
//!   --eval "$E"` printed `["1","3"]`, `"v"`, `[1,3,2,5,"v"]`, `"v"` and `[2,8,2,13,"v"]`.
//! - P2: a press and a drag queued before Neovim reads them both take the drag's cell and select
//!   nothing, so a case waits for each press to land before its drag (EC3). `nix develop
//!   --command tools/nvim-probe.sh --ui 40x6 --only '' --ex 'call setline(1, ["alpha beta
//!   gamma", "delta epsilon"])' --ex 'set mouse=a' --ex 'lua vim.api.nvim_input_mouse("left",
//!   "press", "", 2, 0, 2) vim.api.nvim_input_mouse("left", "drag", "", 2, 1, 4)
//!   vim.api.nvim_input_mouse("left", "release", "", 2, 1, 4)' --eval '[mode(1), line("."),
//!   col(".")]' --ex 'lua vim.api.nvim_input_mouse("left", "press", "", 2, 0, 2)' --ex 'lua
//!   vim.api.nvim_input_mouse("left", "drag", "", 2, 1, 4)' --ex 'lua
//!   vim.api.nvim_input_mouse("left", "release", "", 2, 1, 4)' --eval '[mode(1), line("v"),
//!   col("v"), line("."), col(".")]'` printed `["n",2,5]` and `["v",1,3,2,5]`.
//! - P3: `runtime/nvim/init.lua` sets `linebreak`, so a line wraps at a space; every line of
//!   [`TEXT`] is shorter than the window, and EC3 and EC4 assert as a premise that the range's
//!   rows are its lines, with its first line at the window's first row.
//!
//! | ID | Test |
//! | --- | --- |
//! | EC1 | [`a_click_on_rendered_text_moves_the_cursor_and_the_range`] |
//! | EC11 | [`a_click_on_rendered_text_moves_the_cursor_and_the_range_through_server`] |
//! | EC2 | [`a_click_in_a_window_that_is_not_current_makes_it_current`] |
//! | EC3 | [`a_press_drag_and_release_over_cells_select_between_them`] |
//! | EC4 | [`a_double_click_on_a_cell_selects_the_word`] |
//! | EC5 | [`a_drag_that_starts_on_rendered_text_moves_no_cursor`] |
//! | EC6 | [`alt_click_on_a_link_puts_the_cursor_inside_its_source`] |
//! | EC7 | [`a_plain_click_on_a_link_moves_no_cursor`] |
//! | EC8 | [`after_an_edit_above_a_click_lands_in_the_same_text`] |
//! | EC9 | [`a_click_naming_a_body_or_frame_the_window_does_not_show_does_nothing`] |
//! | EC10 | [`the_presentation_after_a_click_carries_its_retarget_once`] |
//! | EC12 | [`a_click_on_rendered_text_ends_a_selection`] |
//! | EC13 | [`another_buttons_click_does_nothing`] |

mod common;

use std::path::PathBuf;

use serde_json::{json, Value};

use common::{
    edit_in, ex_command, feed, first_pane, hold_setting, pane_window, poll_synced, probe_values,
    set_setting, split_by_op, start_panes, start_served_panes, wait_edit_mode, window_bufnr,
    FlushWaiter, Panes, HOLD,
};
use wolf_core::markdown::presentation::build;
use wolf_core::markdown::projection::{Side, SourceRange};
use wolf_core::{
    CoreApi, EditMode, InPlaceFrame, InputEvent, MouseAction, MouseButton, PreviewBody,
    SplitOrientation,
};

/// The name every case's document is written under.
const DOC: &str = "doc.md";

/// The case's document: a heading, a two-line paragraph, a paragraph holding a link, and a
/// three-line paragraph, whose units are [`UNITS`].
const TEXT: &str = "# Click heading\n\
                    \n\
                    First paragraph opens\n\
                    and ends here.\n\
                    \n\
                    See the [link text](https://example.com/x) now.\n\
                    \n\
                    Third paragraph starts\n\
                    with a middle word\n\
                    and closes.\n";

/// The unit table of [`TEXT`]: the heading's and each paragraph's with its blank line, and the
/// last paragraph's alone.
const UNITS: [(u32, u32); 4] = [(1, 2), (3, 5), (6, 7), (8, 10)];

/// The two-line paragraph's unit, where a case's cursor starts.
const FIRST: (u32, u32) = UNITS[1];

/// The unit of the paragraph that holds the link.
const LINKED: (u32, u32) = UNITS[2];

/// The three-line paragraph's unit, which a click lands in.
const THIRD: (u32, u32) = UNITS[3];

/// The line of [`THIRD`] a click lands on, its second, and the word on it the click is on.
const CLICKED: (u32, &str) = (9, "middle");

/// The word of the link's text a click on the link is on, on [`LINKED`]'s first line.
const LINK_WORD: &str = "text";

/// The `top` a case's text answer gives for its unit, in CSS pixels: not a whole number, so a
/// value rounded on its way is told from it.
const TOP: f64 = 96.5;

// --- The case ---------------------------------------------------------------------------------

/// A started case: its core and waiter, the first pane's window, which edits [`DOC`] in place,
/// the document's buffer and a probe file.
struct Case<C> {
    core: C,
    waiter: FlushWaiter,
    win: i64,
    buf: i64,
    _probe_dir: tempfile::TempDir,
    probe: PathBuf,
}

/// Writes the setting on, starts a core from `start`, writes [`TEXT`] as [`DOC`] into its cwd,
/// edits it in the first pane's window, which must be in place, asserts as a premise that its
/// body carries [`UNITS`], puts the cursor on [`FIRST`]'s first line and waits for the window's
/// frame of it. The caller holds [`hold_setting`]'s lock.
fn start_case<C: CoreApi>(start: fn() -> Panes<C>) -> Case<C> {
    set_setting(true);
    let (core, waiter, cwd, layout) = start();
    let pane = first_pane(&layout);
    let win = pane_window(&layout, pane);
    std::fs::write(cwd.join(DOC), TEXT).expect("failed to write the case's document");
    let (mode, _) = wait_edit_mode(&core, &waiter, pane, "the first pane");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: the setting on gives the first pane InPlace"
    );
    edit_in(&core, &waiter, win, DOC);
    let buf = window_bufnr(&core, win).expect("edit_in returned only once the window showed it");
    poll_synced(
        &core,
        &waiter,
        &format!(
            "premise: buffer {buf}'s body to carry the unit table {UNITS:?}; the last observation \
             is the body's"
        ),
        |c| {
            c.preview_body(buf).map(|body| {
                body.units
                    .iter()
                    .map(|unit| (unit.first_line, unit.last_line))
                    .collect::<Vec<_>>()
            })
        },
        |body| body.as_deref() == Some(&UNITS[..]),
    );
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let probe = probe_dir.path().join("probe.txt");
    let case = Case {
        core,
        waiter,
        win,
        buf,
        _probe_dir: probe_dir,
        probe,
    };
    feed(&case.core, &format!("{}G", FIRST.0));
    wait_unit(&case, case.win, FIRST);
    case
}

/// Polls until window `win`'s frame is of the case's buffer and names the table lines `unit`,
/// and returns it with the body it names.
fn wait_unit<C: CoreApi>(
    case: &Case<C>,
    win: i64,
    unit: (u32, u32),
) -> (InPlaceFrame, PreviewBody) {
    let buf = case.buf;
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "window {win}'s frame of buffer {buf} to name the table lines {unit:?}; the last \
             observation is its frame and the body it names"
        ),
        |c| {
            c.read_snapshot()
                .in_place_frame(win)
                .map(|(frame, body)| (*frame, body.clone()))
        },
        |shown| {
            shown.as_ref().is_some_and(|(f, _)| {
                f.source_bufnr == buf && (f.table_first, f.table_last) == unit
            })
        },
    )
    .expect("the poll returned only once the window had the frame")
}

/// The cursor's `[line('.'), col('.')]`, read after every event sent before.
fn cursor_at<C: CoreApi>(case: &Case<C>) -> Vec<String> {
    probe_values(&case.core, &["line('.')", "col('.')"], &case.probe)
}

/// `[line, col]` as [`cursor_at`] reads it.
fn at(line: u32, col: u32) -> Vec<String> {
    vec![line.to_string(), col.to_string()]
}

/// Polls until the snapshot's cursor mode is Visual when `visual`, or is not, after `what`.
fn wait_visual<C: CoreApi>(case: &Case<C>, what: &str, visual: bool) {
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "after {what}, the snapshot's cursor mode to be Visual: {visual}; the last \
             observation is whether it is"
        ),
        |c| c.read_snapshot().is_visual_mode(),
        |seen| *seen == visual,
    );
}

/// Ends Visual mode with `<Esc>` and reads the selection it left, as
/// `[line("'<"), col("'<"), line("'>"), col("'>"), visualmode()]`.
fn selection<C: CoreApi>(case: &Case<C>) -> Vec<String> {
    feed(&case.core, "<Esc>");
    probe_values(
        &case.core,
        &[
            "line(\"'<\")",
            "col(\"'<\")",
            "line(\"'>\")",
            "col(\"'>\")",
            "visualmode()",
        ],
        &case.probe,
    )
}

// --- The page's answers -----------------------------------------------------------------------

/// Where a click on a word lands: the unit and the offset in its rendered text the page answers,
/// and the cursor's line and `col('.')` the projection maps that caret back to.
struct Aim {
    unit: (u32, u32),
    offset: u32,
    line: u32,
    col: u32,
}

/// The [`Aim`] of a caret after the first character of `word`, which stands once on line `line`
/// of [`TEXT`], against `body`. Asserts as a premise that the word maps to one unit's text and
/// that its caret maps back to the word's second byte.
fn aim(body: &PreviewBody, line: u32, word: &str) -> Aim {
    let text = TEXT
        .lines()
        .nth(line as usize - 1)
        .expect("the line is one of TEXT's");
    let start = text
        .find(word)
        .unwrap_or_else(|| panic!("premise: {word:?} stands on line {line}, {text:?}"));
    assert!(
        text[start + 1..].find(word).is_none(),
        "premise: {word:?} stands once on line {line}, {text:?}"
    );
    let range = SourceRange {
        line,
        start: start as u32,
        end: (start + word.len()) as u32,
    };
    let pages = body
        .projection
        .to_page(&body.units, std::slice::from_ref(&range));
    let [page] = pages[..] else {
        panic!("premise: {word:?} on line {line}, {range:?}, maps to one page range; {pages:?}");
    };
    let offset = page.start + 1;
    let back = body
        .projection
        .to_source(&body.units, page.first, page.last, offset, Side::Start);
    let want = (line, range.start + 1);
    assert_eq!(
        back.map(|p| (p.line, p.col)),
        Some(want),
        "premise: the caret after {word:?}'s first character, offset {offset} of unit {}-{}, \
         maps back to its second byte, line {line} byte column {}; left is (line, byte column)",
        page.first,
        page.last,
        want.1
    );
    Aim {
        unit: (page.first, page.last),
        offset,
        line,
        col: want.1 + 1,
    }
}

/// The `frame` member of the page's answers against `frame`.
fn frame_json(frame: &InPlaceFrame) -> Value {
    json!({
        "version": frame.body_version,
        "first": frame.table_first,
        "last": frame.table_last,
    })
}

/// The page's answer for a point on rendered text at `aim`, against `frame`.
fn text_hit(frame: &InPlaceFrame, aim: &Aim, link: bool) -> String {
    json!({
        "frame": frame_json(frame),
        "text": {
            "first": aim.unit.0,
            "last": aim.unit.1,
            "offset": aim.offset,
            "top": TOP,
            "link": link,
        },
    })
    .to_string()
}

/// The page's answer for a point on cell (`row`, `col`) of the presented grid, against `frame`.
fn cell_hit(frame: &InPlaceFrame, row: u32, col: u32) -> String {
    json!({
        "frame": frame_json(frame),
        "cell": { "row": row, "col": col },
    })
    .to_string()
}

/// A mouse event over window `win`'s page whose point the page answered `hit` for.
fn page_mouse(
    win: i64,
    hit: &str,
    button: MouseButton,
    action: MouseAction,
    clicks: u32,
    alt: bool,
) -> InputEvent {
    InputEvent::PageMouse {
        win,
        hit: hit.to_owned(),
        button,
        action,
        clicks,
        ctrl: false,
        shift: false,
        alt,
    }
}

/// Sends a press and a release of `button` over window `win`'s page at `hit`, with no drag.
fn click<C: CoreApi>(case: &Case<C>, win: i64, hit: &str, button: MouseButton, alt: bool) {
    for action in [MouseAction::Press, MouseAction::Release] {
        case.core
            .send_input(page_mouse(win, hit, button, action, 1, alt));
    }
}

/// Sends a left click over the case window's page on [`CLICKED`]'s word against its frame `frame`
/// and body `body`, and returns where it must land.
fn click_word<C: CoreApi>(case: &Case<C>, frame: &InPlaceFrame, body: &PreviewBody) -> Aim {
    let aim = aim(body, CLICKED.0, CLICKED.1);
    click(
        case,
        case.win,
        &text_hit(frame, &aim, false),
        MouseButton::Left,
        false,
    );
    aim
}

/// The `frame` of the presentation `build` answers for the case's window, as JSON, or `Null`
/// when it answers none.
fn presented<C: CoreApi>(case: &Case<C>) -> Value {
    build(&case.core.read_snapshot(), case.win, true)
        .and_then(|json| serde_json::from_str::<Value>(&json).ok())
        .map_or(Value::Null, |p| p["frame"].clone())
}

// --- EC1 ---------------------------------------------------------------------------------------

/// EC1.
#[test]
fn a_click_on_rendered_text_moves_the_cursor_and_the_range() {
    let _lock = hold_setting();
    let case = click_case(start_panes);
    case.core.shutdown().expect("shutdown should be Ok");
}

/// EC11: EC1 through a session server, and the client's replica never diverged from the
/// server's.
#[test]
fn a_click_on_rendered_text_moves_the_cursor_and_the_range_through_server() {
    let _lock = hold_setting();
    let case = click_case(start_served_panes);
    let divergences = case.core.divergences();
    assert_eq!(
        divergences, 0,
        "the client's replica must fold every frame as the server published it, with no resync; \
         left is how many digests disagreed with it"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// EC1's body: with the cursor in [`FIRST`], a press and a release on [`CLICKED`]'s word in
/// [`THIRD`] move the cursor to the word's line and column and the frame's range to [`THIRD`].
/// Returns the case.
fn click_case<C: CoreApi>(start: fn() -> Panes<C>) -> Case<C> {
    let case = start_case(start);
    let (frame, body) = wait_unit(&case, case.win, FIRST);
    let aim = click_word(&case, &frame, &body);
    let landed = cursor_at(&case);
    assert_eq!(
        landed,
        at(aim.line, aim.col),
        "a click on rendered text, offset {} of unit {:?}, must move the cursor to the source \
         position the projection maps it to, line {} column {}; left is [line, col]. Line {} is \
         the cursor's before the click, which nothing moved, and another column on line {} a \
         column the mapping lost",
        aim.offset,
        aim.unit,
        aim.line,
        aim.col,
        FIRST.0,
        aim.line
    );
    wait_unit(&case, case.win, THIRD);
    case
}

// --- EC2 ---------------------------------------------------------------------------------------

/// EC2: with the document in place in two panes, the second current, a click on the first pane's
/// page makes its window current and moves its cursor there.
#[test]
fn a_click_in_a_window_that_is_not_current_makes_it_current() {
    let _lock = hold_setting();
    let case = start_case(start_panes);
    let (pane, layout) = split_by_op(&case.core, &case.waiter, SplitOrientation::Vertical);
    let other = pane_window(&layout, pane);
    let (frame, body) = wait_unit(&case, case.win, FIRST);
    poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "premise: the split's window {other} to have a frame of buffer {}; the last \
             observation is its frame",
            case.buf
        ),
        |c| c.read_snapshot().in_place_frames.get(&other).copied(),
        |f| f.is_some_and(|f| f.source_bufnr == case.buf),
    );
    let current = probe_values(&case.core, &["win_getid()"], &case.probe);
    assert_eq!(
        current,
        [other.to_string()],
        "premise: the split's window {other}, not window {}, is current before the click; left \
         is win_getid()",
        case.win
    );

    let aim = click_word(&case, &frame, &body);
    let landed = probe_values(
        &case.core,
        &["win_getid()", "line('.')", "col('.')"],
        &case.probe,
    );
    assert_eq!(
        landed,
        [
            case.win.to_string(),
            aim.line.to_string(),
            aim.col.to_string()
        ],
        "a click on window {}'s page while window {other} is current must make window {} current \
         and move its cursor to line {} column {}; left is [win_getid(), line, col]. A first \
         value of {other} is a click that left the current window as it was",
        case.win,
        case.win,
        aim.line,
        aim.col
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- EC3 and EC4: the grid's cells ------------------------------------------------------------

/// Moves the cursor to [`THIRD`]'s first line and returns its frame, asserting as premise P3 that
/// the range's rows are its lines and its first line stands at the window's first row.
fn on_third<C: CoreApi>(case: &Case<C>) -> InPlaceFrame {
    feed(&case.core, &format!("{}G", THIRD.0));
    let (frame, _) = wait_unit(case, case.win, THIRD);
    assert!(
        frame.anchor == 0 && frame.top_line == THIRD.0 && frame.rows == THIRD.1 - THIRD.0 + 1,
        "premise P3: the range of lines {THIRD:?} takes a row a line and starts at the window's \
         first row, so grid row r is line {} + r; the frame's anchor is {}, top line {} and rows \
         {}",
        THIRD.0,
        frame.anchor,
        frame.top_line,
        frame.rows
    );
    frame
}

/// EC3: a press at cell (0, 2) of the presented grid, a drag to cell (1, 4) and a release there
/// select characterwise from the press's cell to the drag's.
#[test]
fn a_press_drag_and_release_over_cells_select_between_them() {
    let _lock = hold_setting();
    let case = start_case(start_panes);
    let frame = on_third(&case);
    let line = THIRD.0;
    let cell = |row, col, action| {
        page_mouse(
            case.win,
            &cell_hit(&frame, row, col),
            MouseButton::Left,
            action,
            1,
            false,
        )
    };

    case.core.send_input(cell(0, 2, MouseAction::Press));
    let pressed = cursor_at(&case);
    assert_eq!(
        pressed,
        at(line, 3),
        "a press at cell (0, 2) of the presented grid must put the cursor on line {line}, column \
         3, as a click there in a plain grid pane does by premise P1; left is [line, col]. Column \
         1 is a press that never reached Neovim"
    );
    case.core.send_input(cell(1, 4, MouseAction::Drag));
    wait_visual(&case, "a drag to cell (1, 4) after the press", true);
    case.core.send_input(cell(1, 4, MouseAction::Release));
    let selected = selection(&case);
    assert_eq!(
        selected,
        [
            line.to_string(),
            "3".to_owned(),
            (line + 1).to_string(),
            "5".to_owned(),
            "v".to_owned()
        ],
        "a press at cell (0, 2), a drag to (1, 4) and a release there must select characterwise \
         from line {line} column 3 to line {} column 5; left is [line(\"'<\"), col(\"'<\"), \
         line(\"'>\"), col(\"'>\"), visualmode()] after <Esc>",
        line + 1
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// EC4: a press with a click count of 2 and its release at a cell of [`CLICKED`]'s word select
/// that word. No press comes before it in the case, so Neovim's own timing cannot make it a
/// double click, by premise P1.
#[test]
fn a_double_click_on_a_cell_selects_the_word() {
    let _lock = hold_setting();
    let case = start_case(start_panes);
    let frame = on_third(&case);
    let (line, word) = CLICKED;
    let text = TEXT
        .lines()
        .nth(line as usize - 1)
        .expect("CLICKED's line is one of TEXT's");
    let start = text.find(word).expect("CLICKED's word stands on its line") as u32;
    let row = line - THIRD.0;
    let hit = cell_hit(&frame, row, start + 1);
    for (action, clicks) in [(MouseAction::Press, 2), (MouseAction::Release, 1)] {
        case.core.send_input(page_mouse(
            case.win,
            &hit,
            MouseButton::Left,
            action,
            clicks,
            false,
        ));
    }
    wait_visual(&case, &format!("a double click on {word:?}"), true);
    let selected = selection(&case);
    assert_eq!(
        selected,
        [
            line.to_string(),
            (start + 1).to_string(),
            line.to_string(),
            (start + word.len() as u32).to_string(),
            "v".to_owned()
        ],
        "a press with a click count of 2 at cell ({row}, {}) must select {word:?}, line {line} \
         columns {} to {}; left is [line(\"'<\"), col(\"'<\"), line(\"'>\"), col(\"'>\"), \
         visualmode()] after <Esc>",
        start + 1,
        start + 1,
        start + word.len() as u32
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- EC5 ---------------------------------------------------------------------------------------

/// EC5: a press on rendered text, a drag over it and a release leave the cursor where it was.
#[test]
fn a_drag_that_starts_on_rendered_text_moves_no_cursor() {
    let _lock = hold_setting();
    let case = start_case(start_panes);
    let (frame, body) = wait_unit(&case, case.win, FIRST);
    let from = aim(&body, CLICKED.0, CLICKED.1);
    let to = aim(&body, CLICKED.0 + 1, "closes");
    for (aim, action) in [
        (&from, MouseAction::Press),
        (&to, MouseAction::Drag),
        (&to, MouseAction::Release),
    ] {
        case.core.send_input(page_mouse(
            case.win,
            &text_hit(&frame, aim, false),
            MouseButton::Left,
            action,
            1,
            false,
        ));
    }
    let stayed = cursor_at(&case);
    assert_eq!(
        stayed,
        at(FIRST.0, 1),
        "a press on rendered text, a drag and a release must move no cursor, the page selecting \
         the text itself; left is [line, col]. Line {} or {} is the press's or the release's \
         position taken for a click",
        from.line,
        to.line
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- EC6 and EC7: a link ----------------------------------------------------------------------

/// The [`Aim`] of a click on [`LINK_WORD`] in the link's text, asserting as a premise that it
/// lands inside the brackets of the link's source.
fn link_aim(body: &PreviewBody) -> Aim {
    let aim = aim(body, LINKED.0, LINK_WORD);
    let text = TEXT
        .lines()
        .nth(LINKED.0 as usize - 1)
        .expect("the link's line is one of TEXT's");
    let (open, close) = (
        text.find('[').expect("the link's line holds a [") as u32,
        text.find(']').expect("the link's line holds a ]") as u32,
    );
    assert!(
        open < aim.col - 1 && aim.col - 1 < close,
        "premise: a click on {LINK_WORD:?} lands at byte column {}, inside the link's text, \
         between its [ at {open} and its ] at {close}",
        aim.col - 1
    );
    aim
}

/// EC6: Alt-click on a link's text moves the cursor inside the link's source.
#[test]
fn alt_click_on_a_link_puts_the_cursor_inside_its_source() {
    let _lock = hold_setting();
    let case = start_case(start_panes);
    let (frame, body) = wait_unit(&case, case.win, FIRST);
    let aim = link_aim(&body);
    click(
        &case,
        case.win,
        &text_hit(&frame, &aim, true),
        MouseButton::Left,
        true,
    );
    let landed = cursor_at(&case);
    assert_eq!(
        landed,
        at(aim.line, aim.col),
        "Alt-click on the link's {LINK_WORD:?} must move the cursor inside its source, line {} \
         column {}; left is [line, col]. Line {} is a click on a link that Alt did not make the \
         cursor's",
        aim.line,
        aim.col,
        FIRST.0
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

/// EC7: a plain click on a link's text, which the front-end follows, moves no cursor.
#[test]
fn a_plain_click_on_a_link_moves_no_cursor() {
    let _lock = hold_setting();
    let case = start_case(start_panes);
    let (frame, body) = wait_unit(&case, case.win, FIRST);
    let aim = link_aim(&body);
    click(
        &case,
        case.win,
        &text_hit(&frame, &aim, true),
        MouseButton::Left,
        false,
    );
    let stayed = cursor_at(&case);
    assert_eq!(
        stayed,
        at(FIRST.0, 1),
        "a click with no Alt on the link's {LINK_WORD:?} must move no cursor, since the front-end \
         follows the link; left is [line, col]. Line {} column {} is the link taken for text",
        aim.line,
        aim.col
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- EC8 ---------------------------------------------------------------------------------------

/// EC8: with the unit table held, a line opened above [`THIRD`], and a click naming the body the
/// frame names, from before the edit, on [`CLICKED`]'s word: the cursor lands on that word, one
/// line below the line the body's table names.
#[test]
fn after_an_edit_above_a_click_lands_in_the_same_text() {
    let _lock = hold_setting();
    let case = start_case(start_panes);
    let (before, body) = wait_unit(&case, case.win, FIRST);
    ex_command(&case.core, HOLD);
    feed(&case.core, &format!("{}GOopened<Esc>", THIRD.0));
    let opened = probe_values(&case.core, &[&format!("getline({})", THIRD.0)], &case.probe);
    assert_eq!(
        opened,
        ["opened"],
        "premise: the line opened above the third paragraph stands on line {}; left is its text",
        THIRD.0
    );
    let frame = poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "premise: window {}'s frame after the edit to name the body of version {}, from \
             before it, since the table is held; the last observation is its frame",
            case.win, before.body_version
        ),
        |c| c.read_snapshot().in_place_frames.get(&case.win).copied(),
        |f| f.is_some_and(|f| f.source_bufnr == case.buf && f.body_version == before.body_version),
    )
    .expect("the poll returned only once the window had the frame");

    let aim = click_word(&case, &frame, &body);
    let landed = probe_values(
        &case.core,
        &["line('.')", "col('.')", "getline('.')"],
        &case.probe,
    );
    let (line, word) = CLICKED;
    let text = TEXT
        .lines()
        .nth(line as usize - 1)
        .expect("CLICKED's line is one of TEXT's");
    assert_eq!(
        landed,
        [
            (aim.line + 1).to_string(),
            aim.col.to_string(),
            text.to_owned()
        ],
        "after a line opened above the third paragraph, a click the page answered against the \
         body from before the edit on {word:?}, its table's line {}, must land on that word, now \
         on line {}, column {}; left is [line, col, getline('.')]. Line {} is the table's line \
         taken as the buffer's",
        aim.line,
        aim.line + 1,
        aim.col,
        aim.line
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- EC9 ---------------------------------------------------------------------------------------

/// EC9: a text answer naming a body the window's frame does not name, and a cell answer naming
/// table lines its frame does not, each move no cursor and start no selection.
#[test]
fn a_click_naming_a_body_or_frame_the_window_does_not_show_does_nothing() {
    let _lock = hold_setting();
    let case = start_case(start_panes);
    let (frame, body) = wait_unit(&case, case.win, FIRST);
    let aim = aim(&body, CLICKED.0, CLICKED.1);
    let stale_body = InPlaceFrame {
        body_version: frame.body_version + 1000,
        ..frame
    };
    click(
        &case,
        case.win,
        &text_hit(&stale_body, &aim, false),
        MouseButton::Left,
        false,
    );
    let after_text = cursor_at(&case);
    assert_eq!(
        after_text,
        at(FIRST.0, 1),
        "a click on rendered text whose answer names body version {}, where the window's frame \
         names {}, must move no cursor; left is [line, col]. Line {} column {} is the answer \
         mapped against the body the window shows",
        stale_body.body_version,
        frame.body_version,
        aim.line,
        aim.col
    );

    let other_lines = InPlaceFrame {
        table_first: frame.table_first + 1000,
        table_last: frame.table_last + 1000,
        ..frame
    };
    click(
        &case,
        case.win,
        &cell_hit(&other_lines, 1, 4),
        MouseButton::Left,
        false,
    );
    let after_cell = cursor_at(&case);
    let visual = case.core.read_snapshot().is_visual_mode();
    assert_eq!(
        (after_cell, visual),
        (at(FIRST.0, 1), false),
        "a click on cell (1, 4) whose answer names the table lines {:?}, where the window's frame \
         names {:?}, must move no cursor and start no selection; left is [line, col] and whether \
         the snapshot is in Visual mode. Line {} column 5 is the cell clicked on the window's \
         grid",
        (other_lines.table_first, other_lines.table_last),
        (frame.table_first, frame.table_last),
        FIRST.0 + 1
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- EC10 --------------------------------------------------------------------------------------

/// EC10: after a click on rendered text the window's presentation carries the click as one more
/// in `frame.click.seq`, with the `top` the page answered, and after a key that moves the cursor
/// it carries the same click, so the page makes the click's retarget once.
#[test]
fn the_presentation_after_a_click_carries_its_retarget_once() {
    let _lock = hold_setting();
    let case = start_case(start_panes);
    let (frame, body) = wait_unit(&case, case.win, FIRST);
    let before = presented(&case);
    let seq = before["click"]["seq"].as_u64().unwrap_or_else(|| {
        panic!("premise: the presentation's frame carries a click count; its frame is {before}")
    });
    click_word(&case, &frame, &body);
    let clicked = poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "the presentation's frame.click.seq to rise from {seq} after a click on rendered \
             text; the last observation is its frame"
        ),
        |_| presented(&case),
        |p| p["click"]["seq"].as_u64().is_some_and(|s| s != seq),
    );
    let want = json!({ "seq": seq + 1, "top": TOP });
    assert_eq!(
        clicked["click"],
        want,
        "after one click on rendered text whose answer gave top {TOP}, the presentation's \
         frame.click must count one more click, {}, and carry that top; left is frame.click. A \
         seq above it counts the click twice, and another top one rounded or lost on its way",
        seq + 1
    );

    let act = clicked["act"].as_u64().unwrap_or_else(|| {
        panic!("premise: the presentation's frame carries act; it is {clicked}")
    });
    feed(&case.core, "l");
    let moved = poll_synced(
        &case.core,
        &case.waiter,
        &format!(
            "the presentation's frame.act to rise from {act} after an l that moves the cursor; \
             the last observation is its frame"
        ),
        |_| presented(&case),
        |p| p["act"].as_u64().is_some_and(|a| a > act),
    );
    assert_eq!(
        moved["click"],
        want,
        "after an l that moves the cursor, the presentation's frame.click must stay {want}, so \
         the page makes the click's retarget once; left is frame.click. A seq above {} is a \
         click counted again by a refit that was no click",
        seq + 1
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- EC12 --------------------------------------------------------------------------------------

/// EC12: with a selection in [`FIRST`], a click on rendered text in [`THIRD`] ends the selection
/// and moves the cursor to the word clicked.
#[test]
fn a_click_on_rendered_text_ends_a_selection() {
    let _lock = hold_setting();
    let case = start_case(start_panes);
    feed(&case.core, "vl");
    wait_visual(&case, "vl", true);
    let (frame, body) = wait_unit(&case, case.win, FIRST);
    let aim = click_word(&case, &frame, &body);
    wait_visual(&case, "a click on rendered text in Visual mode", false);
    let landed = cursor_at(&case);
    assert_eq!(
        landed,
        at(aim.line, aim.col),
        "a click on rendered text in Visual mode must end the selection and move the cursor to \
         line {} column {}; left is [line, col]",
        aim.line,
        aim.col
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- EC13 --------------------------------------------------------------------------------------

/// EC13: a press and a release of the right button on rendered text move no cursor.
#[test]
fn another_buttons_click_does_nothing() {
    let _lock = hold_setting();
    let case = start_case(start_panes);
    let (frame, body) = wait_unit(&case, case.win, FIRST);
    let aim = aim(&body, CLICKED.0, CLICKED.1);
    click(
        &case,
        case.win,
        &text_hit(&frame, &aim, false),
        MouseButton::Right,
        false,
    );
    let stayed = cursor_at(&case);
    assert_eq!(
        stayed,
        at(FIRST.0, 1),
        "a right click on rendered text must move no cursor; left is [line, col]. Line {} column \
         {} is the right button taken for the left",
        aim.line,
        aim.col
    );
    case.core.shutdown().expect("shutdown should be Ok");
}
