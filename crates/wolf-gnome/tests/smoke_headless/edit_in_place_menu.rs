//! The edit-in-place menu smoke: a completion popup anchored to a cell of the grid of an edit
//! pane that edits in place opens under the box the page draws that cell in, follows it as the
//! page scrolls, opens under a cell on the view's top row while its cell lies above the view,
//! hides once an ask for that box fails, and, over a plain grid, opens where the native cells put
//! it.
//!
//! The observable is the menu log, `page_presentation::MENU_LOG_PREFIX`, which the app writes to
//! its stderr in the cage log under `page_presentation::ACTIVE_RANGE_LOG_ENV`: each placement of
//! a popup anchored to a grid cell writes where it put the popup, where the native cells put that
//! cell, the web view's bounds and the page's answer with a reading of the page taken with it.

use super::extras::{Evidence, EXTRAS_HELPERS};
use super::pointer::SCROLL_AXIS_VALUE;
use super::preview_appearance::preview_theme_pane_area;
use super::preview_trust::pt_check;
use super::*;

use serde_json::Value;
use wolf_gnome::page_presentation::{
    ACTIVE_RANGE_LOG_ENV, MENU_ASK_FAILED_PREFIX, MENU_LOG_PREFIX,
};

/// The Markdown buffer the smoke edits in place. Its name carries no asserted term.
const EM_DOC_FILE: &str = "emdoc.md";

/// The readback of `[win_getid()]` once the pane edits in place.
const EM_G_NAME: &str = "wolf_gnome_em_g.txt";

/// The source line the menu is opened on, the first of the paragraph of [`EM_ANCHOR_ROWS`].
const EM_ANCHOR_LINE: usize = 83;

/// The lines of the paragraph on [`EM_ANCHOR_LINE`].
const EM_ANCHOR_ROWS: [&str; 8] = [
    "Anchor line",
    "line two",
    "line three",
    "line four",
    "line five",
    "line six",
    "line seven",
    "line eight",
];

/// How many one-line paragraphs follow the anchor's paragraph: some 2,400 px of page at two
/// dozen px a paragraph, past what [`EM_DOWN_DETENTS`] scroll.
const EM_PARAGRAPHS_BELOW: usize = 100;

/// How many detents the wheel down sends: at tens of px a detent, enough to scroll the cursor's
/// cell, some ten cells above the view's bottom, wholly above the view. GM3's premise row checks
/// it on every run.
const EM_DOWN_DETENTS: usize = 30;

/// A cold page's budget from Edit in Place: the wake, the web view's WebProcess spawn, core's
/// render and the full load.
const EM_PAGE_SETTLE: &str = "3.0";

/// How far the popup may sit from the place wanted, in px: its margins are whole pixels.
pub(crate) const EM_TOLERANCE_PX: f64 = 1.0;

/// The markers [`EM_BODY`] writes to stderr, in order; each splits the cage log.
const EM_MARKERS: [&str; 6] = [
    "EM_M1_OPENED",
    "EM_M2_WHEELED_UP",
    "EM_M3_WHEELED_DOWN",
    "EM_M4_KILLED",
    "EM_M5_AGAIN",
    "EM_M6_PLAIN",
];

/// What each of [`EM_BODY`]'s exit codes means, for failure messages.
const EM_CODES: &str = "Exit 29: Neovim did not answer readback G, after Edit in Place.";

/// The body of [`EM_DOC_FILE`]: a heading, forty one-line paragraphs, the paragraph of
/// [`EM_ANCHOR_ROWS`] on [`EM_ANCHOR_LINE`], then [`EM_PARAGRAPHS_BELOW`] one-line paragraphs,
/// each paragraph followed by a blank line but the last.
fn em_body() -> String {
    let mut body = String::from("# Completion heading\n\n");
    for k in 1..=40 {
        body.push_str(&format!("Filler paragraph {k:03}.\n\n"));
    }
    body.push_str(&EM_ANCHOR_ROWS.join("\n"));
    for k in 41..=40 + EM_PARAGRAPHS_BELOW {
        body.push_str(&format!("\n\nFiller paragraph {k:03}."));
    }
    body
}

/// Body of [`edit_in_place_menu_opens_under_the_cursors_cell_under_cage`], appended to
/// [`POINTER_PREAMBLE`] and [`EXTRAS_HELPERS`].
///
/// Set `completeopt=menuone,noinsert`, open [`EM_DOC_FILE`] on line 3, run `:WolfEditInPlace` and
/// read G. Move to [`EM_ANCHOR_LINE`], type `A`, a space and Ctrl+N, M1. Wheel one detent up over
/// the page, M2; wheel [`EM_DOWN_DETENTS`] down, M3. Kill the page's web process and type Ctrl+N,
/// M4, then Ctrl+N again, M5. Press Escape, `:WolfEdit`, type `A`, a space and Ctrl+N, M6. Each
/// marker follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `29` | Neovim did not answer readback G |
const EM_BODY: &str = r#"
# A move's wake and the page's script; the menu's wake, the page's answer and its placement;
# the wheel's scroll, smooth or not, its report and the answer.
MOVE_SETTLE=1.5
MENU_SETTLE=2.0
SCROLL_SETTLE=2.0

open_menu() {
    wtype -- A
    wtype -k space
    wtype -M ctrl -k n -m ctrl
    sleep "$MENU_SETTLE"
}

nvim_ex "set completeopt=menuone,noinsert"
nvim_ex "e $EM_DOC"
nvim_ex "call cursor(3, 1)"
nvim_ex "WolfEditInPlace"
sleep "$EM_PAGE_SETTLE"
wtype -- ":call writefile([win_getid()], '$EM_G')"
wtype -k Return
wait_file "$EM_G" || exit 29
sleep "$SETTLE"

# --- M1: the menu over the page ------------------------------------------------
nvim_ex "call cursor($EM_ANCHOR, 1)"
sleep "$MOVE_SETTLE"
open_menu
echo "$EM_M1" >&2

# --- M2, M3: the wheel over the page, up then down -----------------------------
hsend motion "$EM_PAGE_X" "$EM_PAGE_Y"
sleep "$SETTLE"
hstep axis "-$EM_AXIS" -1
sleep "$SCROLL_SETTLE"
echo "$EM_M2" >&2
n=0
while [ "$n" -lt "$EM_DETENTS" ]; do
    hstep axis "$EM_AXIS" 1
    n=$((n + 1))
done
sleep "$SCROLL_SETTLE"
echo "$EM_M3" >&2
hsend motion 1 1
sleep "$SETTLE"

# --- M4, M5: the page's web process killed, each Ctrl+N then presenting and asking ---
pkill -KILL -P "$app_pid" -f WebKitWebProcess
sleep "$SETTLE"
wtype -M ctrl -k n -m ctrl
sleep "$MENU_SETTLE"
echo "$EM_M4" >&2
wtype -M ctrl -k n -m ctrl
sleep "$MENU_SETTLE"
echo "$EM_M5" >&2

# --- M6: the menu over the plain grid ------------------------------------------
wtype -k Escape
sleep "$SETTLE"
nvim_ex "WolfEdit"
sleep "$MOVE_SETTLE"
open_menu
echo "$EM_M6" >&2

hsend quit
exit 0
"#;

/// One menu log line.
#[derive(Debug)]
pub(crate) struct MenuLine {
    /// The `win=` field, the window whose grid the popup is anchored to.
    win: i64,
    /// The `row=` and `col=` fields, the anchor cell.
    cell: (i64, i64),
    /// The `placed=` field, the popup's left and top margins.
    pub(crate) placed: (f64, f64),
    /// The `native=` field, where the native cells put the anchor cell.
    native: (f64, f64),
    /// The `view=` field, the web view's bounds `(x, y, w, h)`, `None` over a plain grid.
    pub(crate) view: Option<(f64, f64, f64, f64)>,
    /// The `page=` field, `{answer, reading}`, `None` over a plain grid.
    page: Option<Value>,
    /// The line as the log wrote it, after the prefix.
    pub(crate) text: String,
}

impl MenuLine {
    /// Whether the line is of a popup placed by its page's answer.
    pub(crate) fn of_page(&self) -> bool {
        self.view.is_some() && self.page.is_some()
    }

    /// The page reading's cursor number at `key`: `left`, `top` or `height`.
    pub(crate) fn cursor(&self, key: &str) -> Option<f64> {
        self.page.as_ref()?["reading"]["cursor"][key].as_f64()
    }

    /// The page reading's cell height.
    fn cell_height(&self) -> Option<f64> {
        self.page.as_ref()?["reading"]["cell"]["height"].as_f64()
    }

    /// The page's answer's number at `key`.
    pub(crate) fn answer(&self, key: &str) -> Option<f64> {
        self.page.as_ref()?["answer"][key].as_f64()
    }

    /// Whether the reading's cursor lies wholly inside the web view's height.
    fn cursor_in_view(&self) -> bool {
        let (Some((_, _, _, h)), Some(top), Some(height)) =
            (self.view, self.cursor("top"), self.cursor("height"))
        else {
            return false;
        };
        top >= 0.0 && top + height <= h
    }

    /// The view's origin plus the reading cursor's bottom-left: where a popup opens under the
    /// cursor's cell.
    fn under_cursor(&self) -> Option<(f64, f64)> {
        let (x, y, _, _) = self.view?;
        Some((
            x + self.cursor("left")?,
            y + self.cursor("top")? + self.cursor("height")?,
        ))
    }

    /// Whether `placed` is `want` within [`EM_TOLERANCE_PX`].
    fn placed_at(&self, want: Option<(f64, f64)>) -> bool {
        want.is_some_and(|(x, y)| {
            (self.placed.0 - x).abs() <= EM_TOLERANCE_PX
                && (self.placed.1 - y).abs() <= EM_TOLERANCE_PX
        })
    }
}

/// `line`, or `none`, for a failure message.
fn em_text(line: Option<&MenuLine>) -> String {
    line.map_or_else(|| "none".to_owned(), |line| line.text.clone())
}

/// A pair `<a>,<b>` of numbers.
fn em_pair(field: &str) -> Result<(f64, f64), String> {
    let (a, b) = field
        .split_once(',')
        .ok_or_else(|| format!("{field:?} is no pair"))?;
    let number = |s: &str| {
        s.parse::<f64>()
            .map_err(|e| format!("{s:?} in {field:?} is no number: {e}"))
    };
    Ok((number(a)?, number(b)?))
}

/// Parses a cage-log line that starts with [`MENU_LOG_PREFIX`]: `win=<win> row=<row> col=<col>
/// placed=<x>,<y> native=<x>,<y> view=<x>,<y>,<w>,<h> page=<JSON>`, or `view=none page=none`.
pub(crate) fn parse_em_line(line: &str) -> Result<MenuLine, String> {
    let body = line
        .strip_prefix(MENU_LOG_PREFIX)
        .ok_or_else(|| format!("it does not start with {MENU_LOG_PREFIX:?}"))?;
    let (head, page) = body
        .split_once(" page=")
        .ok_or_else(|| "it has no ` page=` field".to_owned())?;
    let field = |name: &str| {
        head.split_whitespace()
            .find_map(|field| field.strip_prefix(name))
            .ok_or_else(|| format!("{head:?} has no `{name}` field"))
    };
    let int = |name: &str| -> Result<i64, String> {
        field(name)?
            .parse()
            .map_err(|e| format!("its `{name}` is no whole number: {e}"))
    };
    let view = match field("view=")? {
        "none" => None,
        view => {
            let parts: Vec<f64> = view
                .split(',')
                .map(str::parse)
                .collect::<Result<_, _>>()
                .map_err(|e| format!("its view {view:?}: {e}"))?;
            let [x, y, w, h] = parts[..] else {
                return Err(format!("its view {view:?} is not four numbers"));
            };
            Some((x, y, w, h))
        }
    };
    let page = match page {
        "none" => None,
        page => Some(serde_json::from_str(page).map_err(|e| format!("its page {page:?}: {e}"))?),
    };
    Ok(MenuLine {
        win: int("win=")?,
        cell: (int("row=")?, int("col=")?),
        placed: em_pair(field("placed=")?)?,
        native: em_pair(field("native=")?)?,
        view,
        page,
        text: body.trim().to_owned(),
    })
}

/// The smoke's menu log, split at the markers its scenario wrote to stderr.
struct EmLog {
    /// The cage log's path.
    path: PathBuf,
    /// Every menu line of the log, in order.
    lines: Vec<MenuLine>,
    /// For marker `k`, 1-based, at `k - 1`: how many of `lines` come before it.
    ends: Vec<usize>,
    /// For each line of the log that starts with [`MENU_ASK_FAILED_PREFIX`], the 1-based number
    /// of the marker it comes before.
    failed: Vec<usize>,
}

impl EmLog {
    /// Reads `smoke`'s cage log in `runtime_dir`, with where its failed asks for the menu's cell
    /// stand. Panics as a precondition unless each of [`EM_MARKERS`] is one whole line of it, once
    /// and in order, and every menu line parses.
    fn read(smoke: &str, runtime_dir: &Path) -> Self {
        let path = runtime_dir.join(CAGE_LOG_NAME);
        let log = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "{smoke}: could not read the cage log {}: {e}. `cage_command` sends the app's \
                 stderr there, so this smoke cannot see what the menu log wrote.",
                path.display()
            )
        });
        let mut lines = Vec::new();
        let mut ends = Vec::new();
        let mut failed = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        for line in log.lines() {
            if line.starts_with(MENU_LOG_PREFIX) {
                lines.push(parse_em_line(line).unwrap_or_else(|why| {
                    panic!("{smoke}: the menu line {line:?} does not parse: {why}")
                }));
            } else if line.starts_with(MENU_ASK_FAILED_PREFIX) {
                failed.push(ends.len() + 1);
            } else if EM_MARKERS.contains(&line) {
                seen.push(line);
                ends.push(lines.len());
            }
        }
        assert_eq!(
            seen,
            EM_MARKERS,
            "{smoke}: the cage log {} carries the markers {seen:?}, not each of {EM_MARKERS:?} \
             once and in order. The scenario echoes each once to stderr, so after a clean exit \
             the log is not the cage's stderr.",
            path.display()
        );
        Self {
            path,
            lines,
            ends,
            failed,
        }
    }

    /// Window `win`'s lines between marker `k - 1`, or the log's start for `k` 1, and marker `k`.
    fn segment(&self, win: i64, k: usize) -> Vec<&MenuLine> {
        let start = if k == 1 { 0 } else { self.ends[k - 2] };
        self.lines[start..self.ends[k - 1]]
            .iter()
            .filter(|line| line.win == win)
            .collect()
    }

    /// Window `win`'s last line before marker `k`.
    fn last_before(&self, win: i64, k: usize) -> Option<&MenuLine> {
        self.lines[..self.ends[k - 1]]
            .iter()
            .rev()
            .find(|line| line.win == win)
    }

    /// Prints every line on a `<smoke> readings:` line, with the marker it comes before.
    fn print(&self, smoke: &str) {
        for (n, line) in self.lines.iter().enumerate() {
            let k = self.ends.iter().position(|&end| n < end);
            let at = k.map_or_else(
                || "after the last marker".to_owned(),
                |k| format!("to M{}", k + 1),
            );
            eprintln!("{smoke} readings: {at}: {}", line.text);
        }
    }
}

/// **A completion popup anchored to a cell of an edit-in-place pane's grid opens under the box
/// the page draws that cell in, follows it as the page scrolls, opens under a cell on the view's
/// top row while its cell lies above the view, hides once an ask for that box fails, and over a
/// plain grid opens where the native cells put the cell.**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with [`ACTIVE_RANGE_LOG_ENV`] set. [`EM_BODY`]
/// walks [`em_body`] through its steps, writing [`EM_MARKERS`] in turn to stderr after each
/// step's settle. The cage log, split at the markers, gives each step's menu lines. Only the
/// lines of the window G names are read.
///
/// "Under the cursor" of a page line is its `view`'s origin plus its reading's cursor's
/// bottom-left: in Insert mode the page draws the cursor as a bar at its cell's left edge, a cell
/// tall, so its bottom-left is its cell's.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; G exists; each marker is one whole line of the cage log, in order; every menu line parses | precondition |
/// | — | the last line to M1 is a page line whose answer's left and top are its reading's cursor's, whose cursor lies inside the view, and whose cursor's top in the container differs from `native`'s by more than its cell's height | premise |
/// | GM1 | that line is `placed` under the cursor | discriminator |
/// | — | some page line from M1 to M2 has GM1's cell and a cursor top more than [`EM_TOLERANCE_PX`] from GM1's; the last such has its cursor inside the view | premise |
/// | GM2 | that last line is `placed` under the cursor | discriminator |
/// | — | the last page line to M3 has its reading's cursor wholly above the view | premise |
/// | GM3 | that line is `placed` at the view's origin plus the cursor's left and its height | discriminator |
/// | — | the cage log holds a failed ask for the menu's cell from M3 to M4, and another from M4 to M5 | premise |
/// | GM5 | no line of the window from M4 to M5 | discriminator |
/// | GM4 | the last line to M6 has no view and no page, and is `placed` at `native` | discriminator |
///
/// Reading a failure: a GM1 line with no page placed the popup by the native cells; one placed
/// off by its `view`'s origin placed the page's box as if in the container's coordinates; a GM2
/// with no line of a moved cursor took no answer after the scroll; a GM5 line placed the popup by
/// a box held from before a failed ask; a GM4 with no plain line hid a plain grid's popup.
///
/// ## Premises
///
/// - One wheel detent over the page scrolls it tens of px, less than the eight cells between the
///   cursor's row and the slot's bottom, which the present leaves on the view's bottom edge, so
///   the cursor stays in view; `edit_in_place_page`'s wheel smoke measured tens of px a detent.
///   GM2's premise row checks it on every run.
/// - Ctrl+N after a space, with `completeopt=menuone,noinsert`, anchors the menu to the cursor's
///   own cell. GM1's premise row checks it on every run: the page's answer for the anchor is the
///   cursor's box.
/// - `runtime/nvim/init.lua` sets no number column and no sign column, so the anchor's column is
///   the cursor's column in the page.
/// - Each Ctrl+N after the first inserts the next item and keeps the menu's anchor, measured with
///   `nix develop --command tools/nvim-probe.sh --ui 80x24 --only
///   'popupmenu_show,popupmenu_select' --ex 'set completeopt=menuone,noinsert' --ex 'call
///   setline(1, ["Anchor line", "line two", "Filler paragraph"])' --keys 'GA <C-n>' --lines
///   --keys '<C-n>' --lines`, which printed one `popupmenu_show`, then a `popupmenu_select` and a
///   changed line per Ctrl+N. GM5's premise row checks on every run that an ask for the cell
///   follows each.
/// - The page's web process is a child of the app, which `pkill -P` reaches, and once it is
///   killed every ask for the cell fails; GM5's premise row checks on every run that the asks
///   after the kill fail.
#[test]
fn edit_in_place_menu_opens_under_the_cursors_cell_under_cage() {
    const SMOKE: &str = "edit_in_place_menu_opens_under_the_cursors_cell_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let body = em_body();
    assert_eq!(
        body.lines().nth(EM_ANCHOR_LINE - 1),
        Some(EM_ANCHOR_ROWS[0]),
        "{SMOKE}: premise: em_body must put the anchor paragraph's first line on line \
         {EM_ANCHOR_LINE}, which the scenario moves to"
    );
    write_relaunch_fixtures(SMOKE, &cwd, &[(EM_DOC_FILE, body.as_str())]);
    let out_png = runtime_dir.join("wolf_gnome_em_unused.png");
    let g_path = runtime_dir.join(EM_G_NAME);
    clear_evidence(&g_path, SMOKE);

    let (area_x, area_y, area_w, area_h) = preview_theme_pane_area();
    let page_x = pixel_target(
        area_x + area_w * 0.9,
        "a point over the page, right of the popup",
    );
    let page_y = pixel_target(area_y + area_h / 2.0, "the page's middle row");

    let script = format!("{EXTRAS_HELPERS}\n{EM_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env("EM_DOC", EM_DOC_FILE)
        .env("EM_G", &g_path)
        .env("EM_ANCHOR", EM_ANCHOR_LINE.to_string())
        .env("EM_PAGE_SETTLE", EM_PAGE_SETTLE)
        .env("EM_DETENTS", EM_DOWN_DETENTS.to_string())
        .env("EM_AXIS", SCROLL_AXIS_VALUE)
        .env("EM_PAGE_X", page_x.to_string())
        .env("EM_PAGE_Y", page_y.to_string());
    for (n, marker) in EM_MARKERS.iter().enumerate() {
        cmd.env(format!("EM_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place menu scenario");
    if !status.code().is_some_and(|code| EM_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&g_path],
        codes: EM_CODES,
    };
    evidence.require(&[&g_path], "G");
    let win = read_ints(&g_path, 1, SMOKE)[0];
    let log = EmLog::read(SMOKE, &runtime_dir);
    log.print(SMOKE);
    eprintln!("{SMOKE} readings: window {win}");

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    let opened = log.last_before(win, 1).filter(|line| line.of_page());
    let anchored = opened.is_some_and(|line| {
        let same = |a: Option<f64>, b: Option<f64>| {
            a.zip(b)
                .is_some_and(|(a, b)| (a - b).abs() <= EM_TOLERANCE_PX)
        };
        let apart = line
            .view
            .zip(line.cursor("top"))
            .zip(line.cell_height())
            .is_some_and(|(((_, y, _, _), top), cell_h)| (y + top - line.native.1).abs() > cell_h);
        same(line.answer("left"), line.cursor("left"))
            && same(line.answer("top"), line.cursor("top"))
            && line.cursor_in_view()
            && apart
    });
    pt_check(&mut failures, "GM1", anchored, || {
        format!(
            "premise: window {win}'s last menu line to M1 must be a page line whose answer's \
             left and top are its reading's cursor's within {EM_TOLERANCE_PX} px, whose cursor \
             lies inside the view, and whose cursor's top in the container, view y plus cursor \
             top, differs from native's y by more than the reading's cell height. It is {}; its \
             lines to M1 are [{}]",
            em_text(opened.or_else(|| log.last_before(win, 1))),
            log.segment(win, 1)
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        )
    });
    pt_check(
        &mut failures,
        "GM1",
        opened.is_some_and(|line| line.placed_at(line.under_cursor())),
        || {
            format!(
                "with the menu open in Insert mode, the popup must be placed under the cursor's \
                 cell in the page, at the view's origin plus the cursor's bottom-left, {:?}, \
                 within {EM_TOLERANCE_PX} px; the line is {}",
                opened.and_then(MenuLine::under_cursor),
                em_text(opened)
            )
        },
    );

    let first_top = opened.and_then(|line| line.cursor("top"));
    let moved: Vec<&MenuLine> = log
        .segment(win, 2)
        .into_iter()
        .filter(|line| {
            line.of_page()
                && opened.is_some_and(|o| o.cell == line.cell)
                && line
                    .cursor("top")
                    .zip(first_top)
                    .is_some_and(|(now, then)| (now - then).abs() > EM_TOLERANCE_PX)
        })
        .collect();
    let scrolled = moved.last().copied();
    pt_check(
        &mut failures,
        "GM2",
        scrolled.is_some_and(MenuLine::cursor_in_view),
        || {
            format!(
                "premise: after one detent up, some page line must have GM1's cell {:?} and a \
                 cursor top more than {EM_TOLERANCE_PX} px from GM1's {first_top:?}, the last \
                 such with its cursor inside the view; the last is {}. The lines to M2 are [{}]",
                opened.map(|line| line.cell),
                em_text(scrolled),
                log.segment(win, 2)
                    .iter()
                    .map(|line| line.text.as_str())
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        },
    );
    pt_check(
        &mut failures,
        "GM2",
        scrolled.is_some_and(|line| line.placed_at(line.under_cursor())),
        || {
            format!(
                "after the page scrolled, the popup must be placed under the cursor's cell where \
                 the scroll moved it, {:?}, within {EM_TOLERANCE_PX} px; the line is {}",
                scrolled.and_then(MenuLine::under_cursor),
                em_text(scrolled)
            )
        },
    );

    let down = log.lines[..log.ends[2]]
        .iter()
        .rev()
        .find(|line| line.win == win && line.of_page());
    let above = down.is_some_and(|line| {
        line.cursor("top")
            .zip(line.cursor("height"))
            .is_some_and(|(top, height)| top + height <= 0.0)
    });
    pt_check(&mut failures, "GM3", above, || {
        format!(
            "premise: after {EM_DOWN_DETENTS} detents down, window {win}'s last page line to M3 \
             must have its reading's cursor wholly above the view; it is {}",
            em_text(down)
        )
    });
    let top_row = down.and_then(|line| {
        let (x, y, _, _) = line.view?;
        Some((x + line.cursor("left")?, y + line.cursor("height")?))
    });
    pt_check(
        &mut failures,
        "GM3",
        down.is_some_and(|line| line.placed_at(top_row)),
        || {
            format!(
                "with the cursor's cell above the view, the popup must be placed as under a cell \
                 on the view's top row, at the view's origin plus the cursor's left and its \
                 height, {top_row:?}, within {EM_TOLERANCE_PX} px; the line is {}",
                em_text(down)
            )
        },
    );

    let failed = |k: usize| log.failed.iter().filter(|&&at| at == k).count();
    pt_check(
        &mut failures,
        "GM5",
        failed(4) >= 1 && failed(5) >= 1,
        || {
            format!(
                "premise: once the page's web process is killed, the cage log must hold a failed \
                 ask for the menu's cell before M4 and another from M4 to M5, as each Ctrl+N's \
                 present asks again; it holds {} and {}. None before M4 means the kill missed the \
                 web process or nothing asked",
                failed(4),
                failed(5)
            )
        },
    );
    let placed: Vec<&str> = log
        .segment(win, 5)
        .into_iter()
        .map(|line| line.text.as_str())
        .collect();
    pt_check(&mut failures, "GM5", placed.is_empty(), || {
        format!(
            "once an ask for the menu's cell has failed, the popup must stay hidden until an ask \
             answers a box, and a hidden popup writes no menu line, so no line of window {win} \
             may come from M4 to M5; these did: [{}]. A line at GM3's place means the failed ask \
             left the last box held: one with a page took no failure as an answer, and one with \
             `page=none` took it and kept the box",
            placed.join("; ")
        )
    });

    let plain = log.last_before(win, 6);
    pt_check(
        &mut failures,
        "GM4",
        plain.is_some_and(|line| {
            line.view.is_none() && line.page.is_none() && line.placed_at(Some(line.native))
        }),
        || {
            format!(
                "over the plain grid, window {win}'s last menu line to M6 must have no view and \
                 no page, and be placed at native within {EM_TOLERANCE_PX} px; it is {}",
                em_text(plain)
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        log.path.display(),
        failures.join("\n")
    );
}
