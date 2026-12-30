//! The edit-in-place frame smokes: the page of an edit pane that edits in place shows its cursor's
//! unit as raw source in its slot, the rows of its window's frame, which typing changes; the
//! pane's grid is sized in the page's cells while it shows the page, again once a full-width flip
//! widens the page or the cursor moves to a block whose slot fits other columns, and in the native
//! cells otherwise; another pane's page and a preview beside it keep their own; and a window that
//! loses the keyboard draws a hollow cursor.
//!
//! The main observable is the active-range log, `page_presentation::ACTIVE_RANGE_LOG_ENV`, which
//! the app writes to its stderr in the cage log: each script a pane sends that changes its page's
//! active range answers a reading of the page, so the log is the page's own DOM after each send,
//! tagged with the window whose page it is. Readbacks the captive Neovim writes give its windows'
//! sizes and handles, and one band of one capture is OCRed for a preview beside the pane.
//!
//! "Presents `U` with `R`" means a reading with a slot, `hidden` exactly `[U]`, `rows` equal to
//! `R`, and a slot `R.len()` times the reading's `cell.height` tall, within [`FR_TOLERANCE_PX`].

use super::config::FULLWIDTH_SMOKE_FONT_PT;
use super::edit_in_place_page::EP_OCR_STATUS;
use super::extras::{Evidence, EXTRAS_HELPERS};
use super::preview_appearance::preview_theme_pane_area;
use super::preview_trust::pt_check;
use super::*;

use serde_json::Value;
use wolf_core::markdown::unit_table;
use wolf_gnome::page_presentation::{ACTIVE_RANGE_LOG_ENV, ACTIVE_RANGE_LOG_PREFIX};

/// The Markdown buffer every smoke here edits in place. Its name carries no asserted term.
pub(crate) const FR_DOC_FILE: &str = "frdoc.md";

/// A cold page's budget from Edit in Place or a split: the wake, the web view's WebProcess spawn,
/// core's render and the full load, as `edit_in_place_page`'s is.
pub(crate) const FR_PAGE_SETTLE: &str = "3.0";

/// How far two lengths the page lays out may sit apart and still be equal, in CSS pixels: WebKit
/// lays a box out in 1/64 px units.
pub(crate) const FR_TOLERANCE_PX: f64 = 1.0 / 32.0;

/// The computed `backgroundColor` of an element that paints no background.
const FR_TRANSPARENT: &str = "rgba(0, 0, 0, 0)";

/// The rows of the unit `3-5` as [`fr_body`] writes it.
const FR_BRAVO_ROWS: [&str; 3] = ["Bravo paragraph one", "bravo paragraph two", ""];

/// The body of [`FR_DOC_FILE`], ending in a newline: a heading, two paragraphs and a second
/// heading, each with a blank line after it, then 60 filler paragraphs and a last paragraph on
/// line 130.
pub(crate) fn fr_body() -> String {
    let mut body = String::from(
        "# Alpha heading\n\nBravo paragraph one\nbravo paragraph two\n\nCharlie paragraph\n\n\
         ## Delta heading\n\n",
    );
    for k in 1..=60 {
        body.push_str(&format!("Filler paragraph {k:02}.\n\n"));
    }
    body.push_str("Zulu paragraph\n");
    body
}

/// [`fr_body`]'s units, written out by hand: `1-2`, `3-5`, `6-7`, `8-9`, a filler's
/// `(8+2k)-(9+2k)` for k from 1 to 60, and `130-130`.
pub(crate) fn fr_units() -> Vec<(u32, u32)> {
    let mut units = vec![(1, 2), (3, 5), (6, 7), (8, 9)];
    units.extend((1..=60).map(|k| (8 + 2 * k, 9 + 2 * k)));
    units.push((130, 130));
    units
}

/// Panics as a premise of `smoke` when [`fr_body`]'s unit table is not [`fr_units`], which the
/// assertions name.
pub(crate) fn assert_fr_units(smoke: &str) {
    let table: Vec<(u32, u32)> = unit_table(&fr_body())
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect();
    assert_eq!(
        table,
        fr_units(),
        "{smoke}: premise: {FR_DOC_FILE}'s unit table must be the units the assertions name"
    );
}

/// Writes [`fr_body`] into `cwd` as [`FR_DOC_FILE`].
pub(crate) fn write_fr_doc(smoke: &str, cwd: &Path) {
    let body = fr_body();
    // The writer ends the file in a newline of its own; one more would be an empty last line.
    write_relaunch_fixtures(smoke, cwd, &[(FR_DOC_FILE, body.trim_end_matches('\n'))]);
}

/// The rows a line of `count` `x`s and the unit's blank line take on a grid `cols` wide.
fn x_rows(count: usize, cols: usize) -> Vec<String> {
    let mut rows: Vec<String> = (0..count / cols).map(|_| "x".repeat(cols)).collect();
    if !count.is_multiple_of(cols) {
        rows.push("x".repeat(count % cols));
    }
    rows.push(String::new());
    rows
}

/// Whether `a` and `b` are equal within [`FR_TOLERANCE_PX`].
pub(crate) fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= FR_TOLERANCE_PX
}

/// Shell helpers the bodies here share, after [`POINTER_PREAMBLE`] and [`EXTRAS_HELPERS`].
///
/// `read_back <file> <list> <code>` has the captive Neovim write the Vimscript list `<list>` to
/// `<file>`, one item a line, and exits with `<code>` when the file never lands.
pub(crate) const FR_HELPERS: &str = r#"
# A move's wake and the page's script; an edit's flushes, core's render and the body swap.
MOVE_SETTLE=1.5
EDIT_SETTLE=2.0

read_back() {
    wtype -- ":call writefile($2, '$1')"
    wtype -k Return
    wait_file "$1" || exit "$3"
    sleep "$SETTLE"
}
"#;

/// One active-range log line: the window whose page the script went to, the call that sent it,
/// and the page's reading after it.
#[derive(Debug)]
pub(crate) struct FrLine {
    /// The `win=` field, the Neovim window handle.
    pub(crate) win: i64,
    /// The `call=` field.
    pub(crate) call: String,
    /// The `page=` field, the page's reading.
    page: Value,
}

impl FrLine {
    /// The reading's array of strings at `key`, or `None` when it carries none.
    fn strings(&self, key: &str) -> Option<Vec<&str>> {
        self.page[key]
            .as_array()?
            .iter()
            .map(Value::as_str)
            .collect()
    }

    /// The reading's `hidden` units.
    pub(crate) fn hidden(&self) -> Option<Vec<&str>> {
        self.strings("hidden")
    }

    /// The reading's slot rows.
    pub(crate) fn rows(&self) -> Option<Vec<&str>> {
        self.strings("rows")
    }

    /// Whether the reading drew a cursor in the slot.
    pub(crate) fn has_cursor(&self) -> bool {
        self.page["cursor"].is_object()
    }

    /// The reading's number at `key`.
    pub(crate) fn number(&self, key: &str) -> Option<f64> {
        self.page[key].as_f64()
    }

    /// The slot's number at `key`, `None` when there is no slot.
    pub(crate) fn slot(&self, key: &str) -> Option<f64> {
        self.page["slot"][key].as_f64()
    }

    /// The page's cell's number at `key`, `None` when `metrics()` answered none.
    pub(crate) fn cell(&self, key: &str) -> Option<f64> {
        self.page["cell"][key].as_f64()
    }

    /// The top of `unit`'s first laid-out element, in the document's coordinates.
    pub(crate) fn top(&self, unit: &str) -> Option<f64> {
        self.page["tops"][unit].as_f64()
    }

    /// The units the reading gives a top, sorted: those whose element lays out a box.
    pub(crate) fn laid_out(&self) -> Vec<String> {
        let mut units: Vec<String> = self.page["tops"]
            .as_object()
            .map(|tops| tops.keys().cloned().collect())
            .unwrap_or_default();
        units.sort();
        units
    }

    /// The top of `unit`'s first laid-out element in the viewport: its top less the scroll.
    pub(crate) fn view_top(&self, unit: &str) -> Option<f64> {
        Some(self.top(unit)? - self.number("scroll")?)
    }

    /// The page's grid answer, `[cell.columns, cell.rows]`, as whole numbers.
    pub(crate) fn grid(&self) -> Option<[i64; 2]> {
        Some([
            self.page["cell"]["columns"].as_i64()?,
            self.page["cell"]["rows"].as_i64()?,
        ])
    }

    /// Whether the reading presents `unit` with `rows`, as the module's doc defines it.
    pub(crate) fn presents(&self, unit: &str, rows: &[&str]) -> bool {
        let Some(cell_h) = self.cell("height") else {
            return false;
        };
        self.hidden() == Some(vec![unit])
            && self.rows().as_deref() == Some(rows)
            && self
                .slot("height")
                .is_some_and(|h| near(h, rows.len() as f64 * cell_h))
    }

    /// Whether the reading has a slot and hides exactly one of `units`.
    fn holds_one_of(&self, units: &[&str]) -> bool {
        self.page["slot"].is_object()
            && self
                .hidden()
                .is_some_and(|hidden| units.iter().any(|unit| hidden == [*unit]))
    }

    /// Whether the text of `unit`'s hidden elements holds `text`.
    pub(crate) fn hidden_text_holds(&self, unit: &str, text: &str) -> bool {
        match &self.page["hiddenText"][unit] {
            Value::String(s) => s.contains(text),
            Value::Array(parts) => parts
                .iter()
                .filter_map(Value::as_str)
                .any(|part| part.contains(text)),
            _ => false,
        }
    }

    /// The drawn cursor's computed `borderTopStyle` and `backgroundColor`, `None` with no cursor.
    fn cursor_style(&self) -> Option<(&str, &str)> {
        let cursor = &self.page["cursor"];
        Some((cursor["border"].as_str()?, cursor["background"].as_str()?))
    }

    /// Whether the drawn cursor is filled, with no border, and `width` wide.
    fn cursor_is_filled(&self, width: f64) -> bool {
        self.cursor_style()
            .is_some_and(|(border, background)| border == "none" && background != FR_TRANSPARENT)
            && self.page["cursor"]["width"]
                .as_f64()
                .is_some_and(|w| near(w, width))
    }

    /// Whether the drawn cursor is hollow: a solid border and no background.
    fn cursor_is_hollow(&self) -> bool {
        self.cursor_style()
            .is_some_and(|(border, background)| border == "solid" && background == FR_TRANSPARENT)
    }

    /// The line as the readings print it.
    pub(crate) fn text(&self) -> String {
        format!("win={} call={} page={}", self.win, self.call, self.page)
    }
}

/// The readings `lines`, joined for a failure message, or `none`.
pub(crate) fn fr_text(lines: &[&FrLine]) -> String {
    if lines.is_empty() {
        return "none".to_owned();
    }
    lines
        .iter()
        .map(|line| line.text())
        .collect::<Vec<_>>()
        .join("; ")
}

/// Parses a cage-log line that starts with [`ACTIVE_RANGE_LOG_PREFIX`]: `win=<win> call=<call>
/// page=<JSON>`.
pub(crate) fn parse_fr_line(line: &str) -> Result<FrLine, String> {
    let body = line
        .strip_prefix(ACTIVE_RANGE_LOG_PREFIX)
        .ok_or_else(|| format!("it does not start with {ACTIVE_RANGE_LOG_PREFIX:?}"))?;
    let (head, page) = body
        .split_once(" page=")
        .ok_or_else(|| "it has no ` page=` field".to_owned())?;
    let field = |name: &str| {
        head.split_whitespace()
            .find_map(|field| field.strip_prefix(name))
            .ok_or_else(|| format!("{head:?} has no `{name}` field"))
    };
    let win = field("win=")?
        .parse()
        .map_err(|e| format!("its `win=` is no window handle: {e}"))?;
    let call = field("call=")?.to_owned();
    let page = serde_json::from_str(page).map_err(|e| format!("its page {page:?}: {e}"))?;
    Ok(FrLine { win, call, page })
}

/// A smoke's active-range log, split at the markers its scenario wrote to stderr.
pub(crate) struct FrLog {
    /// The cage log's path.
    pub(crate) path: PathBuf,
    /// Every active-range line of the log, in order.
    lines: Vec<FrLine>,
    /// For marker `k`, 1-based, at `k - 1`: how many of `lines` come before it.
    ends: Vec<usize>,
}

impl FrLog {
    /// Reads `smoke`'s cage log in `runtime_dir`. Panics as a precondition unless each of
    /// `markers` is one whole line of it, once and in order, and every active-range line parses.
    pub(crate) fn read(smoke: &str, runtime_dir: &Path, markers: &[&str]) -> Self {
        let path = runtime_dir.join(CAGE_LOG_NAME);
        let log = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "{smoke}: could not read the cage log {}: {e}. `cage_command` sends the app's \
                 stderr there, so this smoke cannot see what the active-range log wrote.",
                path.display()
            )
        });
        let mut lines = Vec::new();
        let mut ends = Vec::new();
        let mut seen: Vec<(usize, &str)> = Vec::new();
        for (n, line) in log.lines().enumerate() {
            if line.starts_with(ACTIVE_RANGE_LOG_PREFIX) {
                lines.push(parse_fr_line(line).unwrap_or_else(|why| {
                    panic!("{smoke}: the active-range line {line:?} does not parse: {why}")
                }));
            } else if markers.contains(&line) {
                seen.push((n, line));
                ends.push(lines.len());
            }
        }
        let order: Vec<&str> = seen.iter().map(|&(_, marker)| marker).collect();
        assert_eq!(
            order,
            markers,
            "{smoke}: the cage log {} carries the markers {seen:?} (0-based line, marker), not \
             each of {markers:?} once and in order. The scenario echoes each once to stderr, so \
             after a clean exit the log is not the cage's stderr.",
            path.display()
        );
        Self { path, lines, ends }
    }

    /// Window `win`'s lines between marker `k - 1`, or the log's start for `k` 1, and marker `k`.
    pub(crate) fn segment(&self, win: i64, k: usize) -> Vec<&FrLine> {
        let start = if k == 1 { 0 } else { self.ends[k - 2] };
        self.lines[start..self.ends[k - 1]]
            .iter()
            .filter(|line| line.win == win)
            .collect()
    }

    /// Window `win`'s last line before marker `k`.
    pub(crate) fn last_before(&self, win: i64, k: usize) -> Option<&FrLine> {
        self.lines[..self.ends[k - 1]]
            .iter()
            .rev()
            .find(|line| line.win == win)
    }

    /// Prints every line on a `<smoke> readings:` line, with the marker it comes before.
    pub(crate) fn print(&self, smoke: &str) {
        for (n, line) in self.lines.iter().enumerate() {
            let k = self.ends.iter().position(|&end| n < end);
            let at = k.map_or_else(
                || "after the last marker".to_owned(),
                |k| format!("to M{}", k + 1),
            );
            eprintln!("{smoke} readings: {at}: {}", line.text());
        }
    }
}

// --- FA: one pane, its frames and its grid -----------------------------------------------------

/// The markers [`FA_BODY`] writes to stderr, in order; each splits the cage log.
const FA_MARKERS: [&str; 11] = [
    "FA_M1_ARRIVED",
    "FA_M2_BEFORE_J",
    "FA_M3_AFTER_J",
    "FA_M4_BEFORE_TYPING",
    "FA_M5_INSERTING",
    "FA_M6_TYPED",
    "FA_M7_NEW_LINE",
    "FA_M8_BEFORE_WRAP",
    "FA_M9_WRAPPED",
    "FA_M10_RETURNED",
    "FA_M11_PREVIEWED",
];

/// What each of [`FA_BODY`]'s exit codes means, for failure messages.
const FA_CODES: &str = "Exit 51: Neovim did not answer readback N, before Edit in Place. 52: G1, \
     after it. 53: P, after Edit to plain. 54: G2, after Edit in Place again.";

/// Body of [`edit_in_place_page_presents_the_cursors_unit_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`] and [`FR_HELPERS`].
///
/// Open [`FR_DOC_FILE`] on line 3 and read N; run `:WolfEditInPlace`, M1, read G1. Move to line 61,
/// then 49, M2, type `j`, M3. Move to line 6, M4, type `A` and `X`, M5, Escape, M6. Type `A`,
/// Return, `Y` and Escape, M7. Set line 6 to a run of `x` one short of the window's width and
/// move to it, M8, type `A`, `y`, `y` and Escape, M9. `:WolfEdit` and read P; move to line 3,
/// `:WolfEditInPlace`, M10, read G2. `:WolfPreview`, M11. Each marker follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `51` to `54` | Neovim did not answer readback N, G1, P or G2 |
const FA_BODY: &str = r#"
nvim_ex "e $FR_DOC"
nvim_ex "call cursor(3, 1)"
read_back "$FA_N" "[winwidth(0), winheight(0)]" 51
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
echo "$FA_M1" >&2
read_back "$FA_G1" "[winwidth(0), winheight(0), win_getid()]" 52

# --- A retarget down, from a unit's last line ----------------------------------
nvim_ex "call cursor(61, 1)"
sleep "$MOVE_SETTLE"
nvim_ex "call cursor(49, 1)"
sleep "$MOVE_SETTLE"
echo "$FA_M2" >&2
wtype -- j
sleep "$MOVE_SETTLE"
echo "$FA_M3" >&2

# --- A typed character ---------------------------------------------------------
nvim_ex "call cursor(6, 1)"
sleep "$MOVE_SETTLE"
echo "$FA_M4" >&2
wtype -- A
wtype -- X
sleep "$EDIT_SETTLE"
echo "$FA_M5" >&2
wtype -k Escape
sleep "$EDIT_SETTLE"
echo "$FA_M6" >&2

# --- A line opened in the unit -------------------------------------------------
wtype -- A
wtype -k Return
wtype -- Y
wtype -k Escape
sleep "$EDIT_SETTLE"
echo "$FA_M7" >&2

# --- A line that wraps ---------------------------------------------------------
nvim_ex "call setline(6, repeat('x', winwidth(0) - 1))"
nvim_ex "call cursor(6, 1)"
sleep "$EDIT_SETTLE"
echo "$FA_M8" >&2
wtype -- A
wtype -- y
wtype -- y
wtype -k Escape
sleep "$EDIT_SETTLE"
echo "$FA_M9" >&2

# --- Plain, then in place again ------------------------------------------------
nvim_ex "WolfEdit"
sleep "$EDIT_SETTLE"
read_back "$FA_P" "[winwidth(0), winheight(0)]" 53
nvim_ex "call cursor(3, 1)"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
echo "$FA_M10" >&2
read_back "$FA_G2" "[winwidth(0), winheight(0)]" 54

# --- A preview of the pane -----------------------------------------------------
nvim_ex "WolfPreview"
sleep "$EDIT_SETTLE"
echo "$FA_M11" >&2

hsend quit
exit 0
"#;

/// **The page of an edit pane that edits in place presents its window's frames: the cursor's
/// unit as its rows in a slot as tall as the frame, typing that reaches the rows with the slot
/// standing, a wrap that grows the slot downward, a retarget that moves nothing above; its
/// cursor takes the mode's shape; the pane's grid is the page's answer while it shows the page
/// and the native one while it does not; and a preview of the pane has nothing active.**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with [`ACTIVE_RANGE_LOG_ENV`] set.
/// [`FA_BODY`] walks [`FR_DOC_FILE`] through its steps, writing [`FA_MARKERS`] in turn to stderr
/// after each step's settle. The cage log, split at the markers, gives each step's segment: the
/// scripts the pane sent and the page's reading after each. Only the lines of the window G1
/// names are read. A readback `[w, h]` is `[winwidth(0), winheight(0)]`.
///
/// "The reading before the keys" of a step is the window's last reading before the step's first
/// marker, and "the readings from the keys" those between that marker and the step's last.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | [`fr_body`]'s unit table is [`fr_units`]; the scenario ran; every readback exists; each marker is one whole line of the cage log, in order; every active-range line parses | precondition |
/// | FR1 | the last reading to M1 presents `3-5` with [`FR_BRAVO_ROWS`] | discriminator |
/// | FR10a | that reading's cursor is filled and `cell.width` wide; the last reading to M5, in Insert mode, has a filled cursor a quarter of `cell.width` wide | discriminator |
/// | FR5a | G1 is `[cell.columns, cell.rows]` of the last reading to M1, and differs from N | discriminator |
/// | FR4 | the last reading to M3 presents `50-51` with `["Filler paragraph 21.", ""]`, so `48-49` is not hidden; in every reading from M2 to M3, each unit whose last line is above 48 keeps the viewport top it had in the last reading to M2 | discriminator |
/// | — | the last reading to M2 hides `48-49`, scrolls past the page's top, and holds the slot whole and `50-51` and three cells below it in the viewport | premise |
/// | FR2 | every reading from M4 to M6 has a slot and hides exactly `6-7`; one has `rows[0]` `Charlie paragraphX` and `6-7`'s hidden text holding it | discriminator |
/// | FR8 | the last reading to M7 presents `6-8` with `["Charlie paragraphX", "Y", ""]`; every reading from M6 to M7 has a slot and hides exactly `6-7` or `6-8` | discriminator |
/// | — | the last reading to M8 has the rows `[x × (c − 1), "Y", ""]`, `c` its `cell.columns` | premise |
/// | FR3 | the last reading to M9 has the rows `[x × (c − 1) + "y", "y", "Y", ""]`, a slot one `cell.height` taller and `9-10`'s top one `cell.height` lower than the last reading to M8 | discriminator |
/// | FR5b | that reading's first row is as many characters as its own `cell.columns`, which are fewer than G1's width | discriminator |
/// | FR7 | P equals N; the last reading to M10 presents `3-5` with [`FR_BRAVO_ROWS`], and G2 is its `[cell.columns, cell.rows]` | discriminator |
/// | FR12 | the last reading to M11 is `deactivate`, with no slot, nothing hidden and no rows | discriminator |
///
/// ## Premises
///
/// - The pinned Neovim's `guicursor` is its default, which `runtime/nvim/init.lua` never sets, so
///   Normal mode draws a block and Insert mode a vertical bar 25% of a cell wide.
///   `nix develop --command tools/nvim-probe.sh --eval '&guicursor'` printed
///   `"n-v-c-sm:block,i-ci-ve:ver25,r-cr-o:hor20,t:block-blinkon500-blinkoff500-TermCursor"`.
/// - `runtime/nvim/init.lua` sets `linebreak`, no `showbreak`, no number column and no sign
///   column, so a run of `x`, which holds no space, wraps at the window's width and every row
///   of the window is text.
/// - `48-49` through `61` fit the viewport together, so the move to 49 after 61 scrolls nothing
///   and `j` needs no scroll. Measured with this document in a lone pane at the default font:
///   the viewport was over 500 px tall and a filler unit some two dozen px. The premise row above
///   checks it on every run.
/// - `:WolfPreview` over the pane keeps its window and its web view: the same run logged the
///   preview's `deactivate` under the window of the page's arrival.
/// - WebKitGTK lays a box out within 1/64 px of the length asked.
#[test]
fn edit_in_place_page_presents_the_cursors_unit_under_cage() {
    const SMOKE: &str = "edit_in_place_page_presents_the_cursors_unit_under_cage";

    assert_fr_units(SMOKE);
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_fr_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_fr_a_unused.png");
    let read = |name: &str| runtime_dir.join(format!("wolf_gnome_fr_a_{name}.txt"));
    let (n_path, g1_path, p_path, g2_path) = (read("n"), read("g1"), read("p"), read("g2"));
    for path in [&n_path, &g1_path, &p_path, &g2_path] {
        clear_evidence(path, SMOKE);
    }

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{FA_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env("FR_DOC", FR_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("FA_N", &n_path)
        .env("FA_G1", &g1_path)
        .env("FA_P", &p_path)
        .env("FA_G2", &g2_path);
    for (n, marker) in FA_MARKERS.iter().enumerate() {
        cmd.env(format!("FA_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place frame scenario");
    if !status.code().is_some_and(|code| FA_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&n_path, &g1_path, &p_path, &g2_path],
        codes: FA_CODES,
    };
    evidence.require(&[&n_path, &g1_path, &p_path, &g2_path], "N to G2");
    let n = read_ints(&n_path, 2, SMOKE);
    let g1 = read_ints(&g1_path, 3, SMOKE);
    let p = read_ints(&p_path, 2, SMOKE);
    let g2 = read_ints(&g2_path, 2, SMOKE);
    let win = g1[2];
    let log = FrLog::read(SMOKE, &runtime_dir, &FA_MARKERS);
    log.print(SMOKE);
    eprintln!("{SMOKE} readings: N {n:?}, G1 {g1:?}, P {p:?}, G2 {g2:?}; window {win}");

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    let arrival = log.last_before(win, 1);
    pt_check(
        &mut failures,
        "FR1",
        arrival.is_some_and(|line| line.presents("3-5", &FR_BRAVO_ROWS)),
        || {
            format!(
                "after Edit in Place with the cursor on line 3, window {win}'s last reading must \
                 present 3-5 with the rows {FR_BRAVO_ROWS:?}; its readings to M1 are [{}]. None \
                 means nothing was presented at the load's finish",
                fr_text(&log.segment(win, 1))
            )
        },
    );
    let block_w = arrival.and_then(|line| line.cell("width"));
    pt_check(
        &mut failures,
        "FR10a",
        arrival
            .zip(block_w)
            .is_some_and(|(line, w)| line.cursor_is_filled(w)),
        || {
            format!(
                "in Normal mode in the focused pane, the arrival reading's cursor must be filled, \
                 border none and a background other than {FR_TRANSPARENT}, and the cell's width \
                 {block_w:?} wide; the reading is {}",
                arrival.map_or_else(|| "none".to_owned(), FrLine::text)
            )
        },
    );
    let inserting = log.last_before(win, 5);
    let bar_w = inserting
        .and_then(|line| line.cell("width"))
        .map(|w| w / 4.0);
    pt_check(
        &mut failures,
        "FR10a",
        inserting
            .zip(bar_w)
            .is_some_and(|(line, w)| line.cursor_is_filled(w)),
        || {
            format!(
                "in Insert mode in the focused pane, the last reading to M5 must have a filled \
                 cursor a quarter of the cell wide, {bar_w:?}; the reading is {}. A cell-wide one \
                 means the mode's shape was not drawn",
                inserting.map_or_else(|| "none".to_owned(), FrLine::text)
            )
        },
    );
    let page_grid = arrival.and_then(FrLine::grid);
    pt_check(
        &mut failures,
        "FR5a",
        page_grid.is_some_and(|grid| g1[..2] == grid) && g1[..2] != n[..],
        || {
            format!(
                "after Edit in Place, G1 [w, h] {:?} must be the page's answer [cell.columns, \
                 cell.rows] {page_grid:?}, and differ from N {n:?}, the size the native cells \
                 gave the plain pane. G1 equal to N means the grid kept the native size; equal \
                 to neither, that it took another size; N equal to the page's answer leaves the \
                 two sizes indistinguishable",
                &g1[..2]
            )
        },
    );

    let before_j = log.last_before(win, 2);
    let above: Vec<String> = fr_units()
        .into_iter()
        .filter(|&(_, last)| last < 48)
        .map(|(first, last)| format!("{first}-{last}"))
        .collect();
    let set_up = before_j.is_some_and(|line| {
        let (Some(scroll), Some(viewport), Some(top), Some(height), Some(cell_h)) = (
            line.number("scroll"),
            line.number("viewport"),
            line.slot("top"),
            line.slot("height"),
            line.cell("height"),
        ) else {
            return false;
        };
        line.hidden() == Some(vec!["48-49"])
            && scroll > 0.0
            && top >= scroll - FR_TOLERANCE_PX
            && top + height <= scroll + viewport + FR_TOLERANCE_PX
            && line
                .top("50-51")
                .is_some_and(|t| t >= scroll - FR_TOLERANCE_PX)
            && line
                .top("52-53")
                .is_some_and(|t| t + 3.0 * cell_h <= scroll + viewport + FR_TOLERANCE_PX)
            && above.iter().all(|unit| line.top(unit).is_some())
    });
    pt_check(&mut failures, "FR4", set_up, || {
        format!(
            "premise: before `j`, window {win}'s last reading must hide 48-49, scroll past the \
             page's top, hold the slot whole and 50-51 and three cells below it in the viewport, \
             and give a top for every unit above line 48, so the retarget needs no scroll and the \
             blocks above it can be followed. It is {}",
            before_j.map_or_else(|| "none".to_owned(), FrLine::text)
        )
    });
    let after_j = log.segment(win, 3);
    let moved: Vec<String> = after_j
        .iter()
        .flat_map(|line| {
            above.iter().filter_map(|unit| {
                let then = before_j.and_then(|b| b.view_top(unit));
                let now = line.view_top(unit);
                (!now.zip(then).is_some_and(|(now, then)| near(now, then)))
                    .then(|| format!("{unit} from {then:?} to {now:?}"))
            })
        })
        .collect();
    let twenty_one = ["Filler paragraph 21.", ""];
    pt_check(
        &mut failures,
        "FR4",
        after_j
            .last()
            .is_some_and(|line| line.presents("50-51", &twenty_one))
            && moved.is_empty(),
        || {
            format!(
                "after `j` from line 49, the last reading must present 50-51 with \
                 {twenty_one:?}, leaving 48-49 rendered, and no unit above line 48 may move in \
                 the viewport at any reading; these moved, each from its viewport top before `j`: \
                 {moved:?}, a move of them all by one amount being a scroll. The readings to M3 \
                 are [{}]",
                fr_text(&after_j)
            )
        },
    );

    let typed: Vec<&FrLine> = [5, 6].iter().flat_map(|&k| log.segment(win, k)).collect();
    let typed_row = "Charlie paragraphX";
    pt_check(
        &mut failures,
        "FR2",
        !typed.is_empty()
            && typed.iter().all(|line| line.holds_one_of(&["6-7"]))
            && typed.iter().any(|line| {
                line.rows().and_then(|rows| rows.first().copied()) == Some(typed_row)
                    && line.hidden_text_holds("6-7", typed_row)
            }),
        || {
            format!(
                "from `A` and `X` on line 6 through Escape, every reading must have a slot and \
                 hide exactly 6-7, and one must show {typed_row:?} as its first row with 6-7's \
                 hidden text holding it, the body that names the unit swapped in. A reading \
                 with no slot or another unit hidden is a frame of the web view showing one body \
                 with the other's range; no reading with the row means typing never reached the \
                 page. The readings are [{}]",
                fr_text(&typed)
            )
        },
    );

    let opened = log.segment(win, 7);
    let charlie_y = [typed_row, "Y", ""];
    pt_check(
        &mut failures,
        "FR8",
        opened
            .last()
            .is_some_and(|line| line.presents("6-8", &charlie_y))
            && opened.iter().all(|line| line.holds_one_of(&["6-7", "6-8"])),
        || {
            format!(
                "after a line opened in the unit 6-7, the last reading must present 6-8 with \
                 {charlie_y:?}, and every reading must have a slot and hide exactly 6-7 or 6-8: \
                 a reading with nothing active, or another unit hidden, means the table taken \
                 after the edit swapped a body in without its frame. The readings are [{}]",
                fr_text(&opened)
            )
        },
    );

    let before_wrap = log.last_before(win, 8);
    let cols = before_wrap
        .and_then(|line| line.cell("columns"))
        .map_or(0, |c| c as usize);
    let short = "x".repeat(cols.saturating_sub(1));
    pt_check(
        &mut failures,
        "FR3",
        cols > 1 && before_wrap.and_then(FrLine::rows) == Some(vec![short.as_str(), "Y", ""]),
        || {
            format!(
                "premise: before the wrap, window {win}'s last reading must show line 6 as one \
                 row of {} `x`s, one short of its cell.columns {cols}, then \"Y\" and \"\". It \
                 is {}",
                cols.saturating_sub(1),
                before_wrap.map_or_else(|| "none".to_owned(), FrLine::text)
            )
        },
    );
    let wrapped = log.last_before(win, 9);
    let long = format!("{short}y");
    let want_rows = [long.as_str(), "y", "Y", ""];
    let grown = |key: fn(&FrLine) -> Option<f64>| {
        let cell_h = before_wrap.and_then(|line| line.cell("height"));
        let then = before_wrap.and_then(key);
        let now = wrapped.and_then(key);
        now.zip(then)
            .zip(cell_h)
            .is_some_and(|((now, then), cell_h)| near(now - then, cell_h))
    };
    pt_check(
        &mut failures,
        "FR3",
        wrapped.and_then(FrLine::rows).as_deref() == Some(&want_rows[..])
            && grown(|line| line.slot("height"))
            && grown(|line| line.top("9-10")),
        || {
            format!(
                "after `y` typed twice at the end of a line one short of the width, the last \
                 reading must show {want_rows:?}, a slot one cell.height taller than before and \
                 9-10's top one cell.height lower. Before: {}. After: {}",
                before_wrap.map_or_else(|| "none".to_owned(), FrLine::text),
                wrapped.map_or_else(|| "none".to_owned(), FrLine::text)
            )
        },
    );
    let first_row = wrapped.and_then(|line| line.rows()?.first().map(|row| row.chars().count()));
    let wrapped_cols = wrapped.and_then(|line| line.page["cell"]["columns"].as_i64());
    pt_check(
        &mut failures,
        "FR5b",
        first_row
            .zip(wrapped_cols)
            .is_some_and(|(len, cols)| i64::try_from(len).is_ok_and(|len| len == cols))
            && wrapped_cols.is_some_and(|cols| cols < g1[0]),
        || {
            format!(
                "the wrapped line's first row is {first_row:?} characters, and must be the \
                 reading's own cell.columns {wrapped_cols:?}, the indented paragraph's, which \
                 must be fewer than G1's width {}, line 3's: a first row of G1's width is a line \
                 wrapped at the grid of the block the cursor left",
                g1[0]
            )
        },
    );

    let returned = log.last_before(win, 10);
    let returned_grid = returned.and_then(FrLine::grid);
    pt_check(
        &mut failures,
        "FR7",
        p == n
            && returned.is_some_and(|line| line.presents("3-5", &FR_BRAVO_ROWS))
            && returned_grid.is_some_and(|grid| g2[..] == grid),
        || {
            format!(
                "plain, the grid P {p:?} must be N {n:?}, the native size; back in place on line \
                 3, the last reading must present 3-5 with {FR_BRAVO_ROWS:?} and G2 {g2:?} be \
                 its [cell.columns, cell.rows] {returned_grid:?}. The reading is {}",
                returned.map_or_else(|| "none".to_owned(), FrLine::text)
            )
        },
    );

    let previewed = log.last_before(win, 11);
    pt_check(
        &mut failures,
        "FR12",
        previewed.is_some_and(|line| {
            line.call == "deactivate"
                && line.page["slot"].is_null()
                && line.hidden() == Some(vec![])
                && line.rows().is_none_or(|rows| rows.is_empty())
        }),
        || {
            format!(
                "after `:WolfPreview`, window {win}'s last reading must be `deactivate` with no \
                 slot, nothing hidden and no rows; it is {}",
                previewed.map_or_else(|| "none".to_owned(), FrLine::text)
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

// --- FB: the grid follows the pane's width, and a preview beside it ----------------------------

/// The heading [`FB_BODY`] types above line 3, which the preview beside the pane draws.
const FB_TYPED_HEADING: &str = "# ZZPREVKILO";

/// [`FB_TYPED_HEADING`]'s word as OCR reads it, lowercased.
pub(crate) const FB_OCR_TYPED: &str = "zzprevkilo";

/// The readback of `[winwidth(0), strlen(getline(6)), win_getid()]` before the preview.
pub(crate) const FB_W0_NAME: &str = "wolf_gnome_fr_b_w0.txt";

/// The readback after it of `[winwidth(0), win_getid()]` and the window of each buffer whose
/// name is a preview scratch's.
pub(crate) const FB_W1_NAME: &str = "wolf_gnome_fr_b_w1.txt";

/// The marker [`FB_BODY`] writes to stderr once the preview stands beside the pane.
const FB_MARKER: &str = "FB_M1_BESIDE";

/// What each of [`FB_BODY`]'s exit codes means, for failure messages.
const FB_CODES: &str = "Exit 55: Neovim did not answer readback W0, before the preview. 56: W1, \
     after it.";

/// Body of [`edit_in_place_grid_follows_the_pane_width_and_a_preview_beside_it_under_cage`],
/// appended to [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`] and [`FR_HELPERS`].
///
/// Open [`FR_DOC_FILE`] on line 6 and run `:WolfEditInPlace`; set line 6 to a run of `x` one longer
/// than the window's width and read W0. `:WolfPreviewInOtherPane` and read W1, then the marker.
/// Move to line 3, open [`FB_TYPED_HEADING`] above it and Escape, park the pointer and capture.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `55`, `56` | Neovim did not answer readback W0 or W1 |
const FB_BODY: &str = r#"
nvim_ex "e $FR_DOC"
nvim_ex "call cursor(6, 1)"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "call setline(6, repeat('x', winwidth(0) + 1))"
sleep "$EDIT_SETTLE"
read_back "$FB_W0" "[winwidth(0), strlen(getline(6)), win_getid()]" 55

nvim_ex "WolfPreviewInOtherPane"
sleep "$FR_PAGE_SETTLE"
read_back "$FB_W1" "[winwidth(0), win_getid()] + filter(nvim_tabpage_list_wins(0), {_, w -> bufname(winbufnr(w)) =~# '^Preview: '})" 56
sleep "$EDIT_SETTLE"
echo "$FB_M1" >&2

nvim_ex "call cursor(3, 1)"
wtype -- O
wtype -- "$FB_TYPED"
wtype -k Escape
sleep "$EDIT_SETTLE"
hsend motion 1 1
sleep "$SETTLE"
grim "$OUT_PNG"

hsend quit
exit 0
"#;

/// The band of the capture the preview pane covers, the right half of the pane area, in absolute
/// output pixels. The edit pane's strip spells no [`EP_OCR_STATUS`], so a band that reads it is
/// the preview's.
fn fb_preview_band() -> SampleRect {
    let (area_x, area_y, area_w, area_h) = preview_theme_pane_area();
    SampleRect {
        x0: pixel_index(area_x + area_w / 2.0, "the preview band's first column"),
        x1: pixel_index(area_x + area_w, "the preview band's last column"),
        y0: pixel_index(area_y, "the preview band's first row"),
        y1: pixel_index(area_y + area_h, "the preview band's last row"),
    }
}

/// **The grid of an edit pane that shows its page follows the page's answer when the pane
/// narrows, and the slot's rows wrap at it; a preview beside the pane is presented nothing and
/// shows the newest body.**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with [`ACTIVE_RANGE_LOG_ENV`] set.
/// [`FB_BODY`] makes line 6 a run of `x` one longer than the page's grid is wide, puts a preview
/// of the buffer in another pane, which narrows the edit pane, then types [`FB_TYPED_HEADING`]
/// above line 3 in the edit pane and captures. The edit pane's slot then holds the heading's raw
/// source, so the OCR reads only [`fb_preview_band`], the pane area's right half, where the
/// preview stands.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; the capture and both readbacks exist; the marker is one whole line of the cage log; every active-range line parses; W1's current window is W0's, and it names one other window, the preview's; the band reads [`EP_OCR_STATUS`], the word the preview's strip leads with | precondition |
/// | FR6 | W1's width is below W0's and equals `cell.columns` of the edit window's last reading to the marker, whose rows are W0's line of `x`s wrapped at W1's width, then `""` | discriminator |
/// | FR11a | no active-range line of the whole log is the preview window's | discriminator |
/// | FR11b | the preview band reads [`FB_OCR_TYPED`] | discriminator |
///
/// ## Premises
///
/// - `:WolfPreviewInOtherPane` leaves the keys in the source's pane and shows the preview in the
///   pane area's right half: W1's current window is W0's, and the band reads the preview's
///   strip, which the preconditions check on every run. Measured by a run of this smoke,
///   Neovim's `winnr('l')` names no window right of the source's, so the preview's window is
///   found by its buffer's name.
/// - A pane's `resize` reaches its page: the narrowed pane's page reports its grid with no ask.
/// - OCR reads [`FB_OCR_TYPED`] in the preview's `h1`, measured on the band in a run of this smoke.
#[test]
fn edit_in_place_grid_follows_the_pane_width_and_a_preview_beside_it_under_cage() {
    const SMOKE: &str =
        "edit_in_place_grid_follows_the_pane_width_and_a_preview_beside_it_under_cage";

    assert_fr_units(SMOKE);
    assert!(
        !fr_body().to_lowercase().contains(FB_OCR_TYPED)
            && FB_TYPED_HEADING.to_lowercase().contains(FB_OCR_TYPED),
        "{SMOKE}: premise: {FR_DOC_FILE} must not spell {FB_OCR_TYPED:?}, which only the typed \
         heading {FB_TYPED_HEADING:?} may, or FR11b holds with no keystroke reaching the preview"
    );
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_fr_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_fr_b.png");
    let band_png = runtime_dir.join("wolf_gnome_fr_b_band.png");
    let w0_path = runtime_dir.join(FB_W0_NAME);
    let w1_path = runtime_dir.join(FB_W1_NAME);
    for path in [&out_png, &band_png, &w0_path, &w1_path] {
        clear_evidence(path, SMOKE);
    }

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{FB_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env("FR_DOC", FR_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("FB_TYPED", FB_TYPED_HEADING)
        .env("FB_W0", &w0_path)
        .env("FB_W1", &w1_path)
        .env("FB_M1", FB_MARKER);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place grid scenario");
    if !status.code().is_some_and(|code| FB_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&w0_path, &w1_path, &out_png],
        codes: FB_CODES,
    };
    evidence.require(&[&w0_path, &w1_path, &out_png], "W0 to the capture");
    let w0 = read_ints(&w0_path, 3, SMOKE);
    let w1 = read_ints(&w1_path, 3, SMOKE);
    let (edit_win, preview_win) = (w0[2], w1[2]);
    let log = FrLog::read(SMOKE, &runtime_dir, &[FB_MARKER]);
    log.print(SMOKE);
    let band_text = ocr_band_to_lowercase(&out_png, fb_preview_band(), &band_png, SMOKE);
    eprintln!(
        "{SMOKE} readings: W0 [width, line 6's length, window] {w0:?}; W1 [width, window, the \
         preview's window] {w1:?}; the preview band reads {band_text:?}"
    );
    assert!(
        w1[1] == edit_win && preview_win != edit_win,
        "{SMOKE}: precondition: after `:WolfPreviewInOtherPane`, W1 {w1:?} must name the edit \
         window {edit_win} as current and another as the preview's. Another current window \
         means the keys left the source's pane"
    );
    assert!(
        band_text.contains(EP_OCR_STATUS),
        "{SMOKE}: precondition: the band {:?} must read {EP_OCR_STATUS:?}, the word the preview's \
         strip leads with, or it is not the preview's pane; it reads {band_text:?}. The crop is \
         kept at {}",
        fb_preview_band(),
        band_png.display()
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let beside = log.last_before(edit_win, 1);
    let (width, length) = (w1[0], w0[1]);
    let want_rows = x_rows(
        usize::try_from(length).unwrap_or(0),
        usize::try_from(width).unwrap_or(1).max(1),
    );
    let cols = beside.and_then(|line| line.page["cell"]["columns"].as_i64());
    pt_check(
        &mut failures,
        "FR6",
        width < w0[0]
            && cols == Some(width)
            && beside.and_then(FrLine::rows)
                == Some(want_rows.iter().map(String::as_str).collect()),
        || {
            format!(
                "with the preview beside it, the edit window's width W1 {width} must be below \
                 W0's {} and be the page's cell.columns {cols:?}, and its last reading's rows the \
                 {length} `x`s of line 6 wrapped at {width}, then \"\": {want_rows:?}. W1 equal \
                 to W0 means the grid kept the wider page's size; another width than \
                 cell.columns, that the grid did not take the narrowed page's answer. The reading \
                 is {}",
                w0[0],
                beside.map_or_else(|| "none".to_owned(), FrLine::text)
            )
        },
    );
    let preview_lines: Vec<&FrLine> = log
        .lines
        .iter()
        .filter(|line| line.win == preview_win)
        .collect();
    pt_check(&mut failures, "FR11a", preview_lines.is_empty(), || {
        format!(
            "the preview's window {preview_win} must be sent no active-range script; it was sent \
             [{}]",
            fr_text(&preview_lines)
        )
    });
    pt_check(
        &mut failures,
        "FR11b",
        band_text.contains(FB_OCR_TYPED),
        || {
            format!(
                "after {FB_TYPED_HEADING:?} was typed in the edit pane, the preview band must \
                 read {FB_OCR_TYPED:?}, the newest body; it reads {band_text:?}. The crop is \
                 kept at {}",
                band_png.display()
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

// --- FC: two panes on one buffer, and a window losing the keyboard -----------------------------

/// The markers [`FC_BODY`] writes to stderr, in order; each splits the cage log.
const FC_MARKERS: [&str; 4] = [
    "FC_M1_SPLIT",
    "FC_M2_TYPED",
    "FC_M3_NEW_WINDOW",
    "FC_M4_CLOSED",
];

/// What each of [`FC_BODY`]'s exit codes means, for failure messages.
const FC_CODES: &str = "Exit 177: Neovim did not answer readback AB, after the split. 178: \
     window 2's Neovim did not answer readback W2. 179: Neovim did not answer readback A2, after \
     window 2 closed.";

/// Body of [`edit_in_place_pages_of_two_panes_and_of_an_unfocused_window_under_cage`], appended
/// to [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`] and [`FR_HELPERS`].
///
/// Open [`FR_DOC_FILE`] on line 130, run `:WolfEditInPlace` and `:vsplit`; read AB, M1. In the new
/// window, move to line 3, open a line under it with `Inserted` and Escape, M2. `:WolfNewWindow`
/// and read W2 from it, M3. `:WolfCloseWindow` and read A2 from window 1, M4.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `177` to `179` | Neovim did not answer readback AB, W2 or A2 |
const FC_BODY: &str = r#"
nvim_ex "e $FR_DOC"
nvim_ex "call cursor(130, 1)"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
nvim_ex "vsplit"
sleep "$FR_PAGE_SETTLE"
read_back "$FC_AB" "[win_getid(), win_getid(winnr('#'))]" 177
echo "$FC_M1" >&2

nvim_ex "call cursor(3, 1)"
wtype -- o
wtype -- Inserted
wtype -k Escape
sleep "$EDIT_SETTLE"
echo "$FC_M2" >&2

nvim_ex "WolfNewWindow"
sleep "$TABS_BAR_SETTLE"
sleep "$RESTORE_SETTLE"
read_back "$FC_W2" "[expand('%:t')]" 178
echo "$FC_M3" >&2

nvim_ex "WolfCloseWindow"
sleep "$TABS_BAR_SETTLE"
read_back "$FC_A2" "[win_getid()]" 179
echo "$FC_M4" >&2

hsend quit
exit 0
"#;

/// **Two panes edit one buffer in place: typing in one moves the other's range with its lines
/// and scrolls nothing in the other's page; the pane typed in draws a filled cursor while its
/// window has the keyboard and a hollow one while another window has it.**
///
/// ## The scenario
///
/// One launch at the default font, with [`ACTIVE_RANGE_LOG_ENV`] set. [`FC_BODY`] turns
/// [`FR_DOC_FILE`] in place on its last line by Edit in Place, in window B, and splits it, the new
/// window A taking the keys. A opens `Inserted` under line 3, so B's cursor line moves from 130 to
/// 131. Then a second application window opens and takes the keyboard, and closes again. AB reads
/// `[A, B]`; W2 reads window 2's buffer name, so the keys reached it; A2 reads the current window
/// once window 2 closed.
///
/// B's presentations after the split carry no cursor, since Neovim's cursor is in A, so its page
/// holds its scroll whatever its slot does.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; every readback exists; each marker is one whole line of the cage log, in order; every active-range line parses; A and B differ; W2 names window 2's untitled buffer; A2 names A | precondition |
/// | FR9 | B's last reading to M2 presents `131-131` with `["Zulu paragraph"]`, and every B reading from M1 to M2 has the scroll of B's last reading to M1 | discriminator |
/// | — | B's last reading to M1 scrolls past the page's top | premise |
/// | FR10b | A's last reading to M2 has a filled cursor a cell wide; its last to M3 a hollow one; its last to M4 a filled one a cell wide | discriminator |
///
/// ## Premises
///
/// - `:vsplit` makes the new window current and leaves the one split from as `winnr('#')`.
/// - A pane a split makes takes the mode of the pane it split, which Edit in Place turned in place.
/// - Unmeasured: cage gives window 2 the keyboard and GTK then reports window 1 inactive. W2
///   checks the first half. If the second is false, FR10b fails at M3 with a filled cursor, or
///   with no reading of A after `:WolfNewWindow`.
/// - Once cage's newest toplevel closes, the one below it takes the keys, as
///   `quit_asks_every_window_under_cage` measured; A2 checks it here.
#[test]
fn edit_in_place_pages_of_two_panes_and_of_an_unfocused_window_under_cage() {
    const SMOKE: &str = "edit_in_place_pages_of_two_panes_and_of_an_unfocused_window_under_cage";

    assert_fr_units(SMOKE);
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_fr_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_fr_c_unused.png");
    let read = |name: &str| runtime_dir.join(format!("wolf_gnome_fr_c_{name}.txt"));
    let (ab_path, w2_path, a2_path) = (read("ab"), read("w2"), read("a2"));
    for path in [&ab_path, &w2_path, &a2_path] {
        clear_evidence(path, SMOKE);
    }

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{FC_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env("FR_DOC", FR_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("FC_AB", &ab_path)
        .env("FC_W2", &w2_path)
        .env("FC_A2", &a2_path);
    for (n, marker) in FC_MARKERS.iter().enumerate() {
        cmd.env(format!("FC_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless two-pane edit-in-place scenario");
    if !status.code().is_some_and(|code| FC_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&ab_path, &w2_path, &a2_path],
        codes: FC_CODES,
    };
    evidence.require(&[&ab_path, &w2_path, &a2_path], "AB to A2");
    let ab = read_ints(&ab_path, 2, SMOKE);
    let (a, b) = (ab[0], ab[1]);
    let w2 = read_trimmed(&w2_path, SMOKE);
    let a2 = read_ints(&a2_path, 1, SMOKE);
    let log = FrLog::read(SMOKE, &runtime_dir, &FC_MARKERS);
    log.print(SMOKE);
    eprintln!("{SMOKE} readings: AB {ab:?}; W2 {w2:?}; A2 {a2:?}");
    assert!(
        a != b,
        "{SMOKE}: precondition: AB {ab:?} names one window twice, so `:vsplit` made no second \
         window, or `winnr('#')` is not the window split from"
    );
    assert_eq!(
        w2,
        wolf_gnome::save_ui::UNTITLED_SAVE_NAME,
        "{SMOKE}: precondition: W2, typed after `:WolfNewWindow`, must name window 2's fresh \
         buffer; another name means window 1's Neovim wrote it, so the keys never left window 1"
    );
    assert_eq!(
        a2,
        [a],
        "{SMOKE}: precondition: A2, typed after `:WolfCloseWindow`, must name window A {a}, so \
         the keys came back to window 1's pane A"
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let held = log.last_before(b, 1);
    let scroll = held.and_then(|line| line.number("scroll"));
    pt_check(
        &mut failures,
        "FR9",
        scroll.is_some_and(|s| s > 0.0),
        || {
            format!(
                "premise: before the keys in A, B's page must be scrolled past its top, its last \
             unit active, so a scroll to its slot would show; B's last reading is {}",
                held.map_or_else(|| "none".to_owned(), FrLine::text)
            )
        },
    );
    let from_keys = log.segment(b, 2);
    let zulu = ["Zulu paragraph"];
    pt_check(
        &mut failures,
        "FR9",
        from_keys
            .last()
            .is_some_and(|line| line.presents("131-131", &zulu))
            && from_keys.iter().all(|line| {
                line.number("scroll")
                    .zip(scroll)
                    .is_some_and(|(now, then)| near(now, then))
            }),
        || {
            format!(
                "a line opened under line 3 in window {a} moves window {b}'s cursor line to 131, \
                 so B's last reading must present 131-131 with {zulu:?}, and every B reading \
                 must keep the scroll {scroll:?} B had before the keys. 130-130 means B's frame \
                 was never presented again; another scroll means B's page moved for an edit in \
                 another pane. B's readings from the keys are [{}]",
                fr_text(&from_keys)
            )
        },
    );
    let cursor_of = |k: usize| log.last_before(a, k);
    let filled = |k: usize| {
        cursor_of(k)
            .is_some_and(|line| line.cell("width").is_some_and(|w| line.cursor_is_filled(w)))
    };
    let hollow_reading = log.segment(a, 3);
    pt_check(
        &mut failures,
        "FR10b",
        filled(2)
            && hollow_reading
                .last()
                .is_some_and(|line| line.cursor_is_hollow())
            && filled(4),
        || {
            format!(
                "window {a}'s cursor must be a filled block while its window has the keyboard, \
                 hollow (border solid, background {FR_TRANSPARENT}) once window 2 takes it, and \
                 filled again once window 2 closes. Before `:WolfNewWindow`: {}. Readings from \
                 it to window 2's readback: [{}], none meaning no present followed window 1's \
                 deactivation. After `:WolfCloseWindow`: {}",
                cursor_of(2).map_or_else(|| "none".to_owned(), FrLine::text),
                fr_text(&hollow_reading),
                cursor_of(4).map_or_else(|| "none".to_owned(), FrLine::text)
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

// --- FD: the grid after a full-width flip ------------------------------------------------------

/// The markers [`FD_BODY`] writes to stderr, in order; each splits the cage log.
const FD_MARKERS: [&str; 2] = ["FD_M1_ARRIVED", "FD_M2_FULL_WIDTH"];

/// What [`FD_BODY`]'s exit code means, for failure messages.
const FD_CODES: &str = "Exit 169: Neovim did not answer readback G, after the full-width flip.";

/// Body of [`edit_in_place_grid_takes_the_wider_pages_answer_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`] and [`FR_HELPERS`].
///
/// Open [`FR_DOC_FILE`] on line 3 and run `:WolfEditInPlace`, M1. `:WolfFullWidth`, then move to
/// line 10, M2, and read G. Each marker follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `169` | Neovim did not answer readback G |
const FD_BODY: &str = r#"
nvim_ex "e $FR_DOC"
nvim_ex "call cursor(3, 1)"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
echo "$FD_M1" >&2

# --- The flip, then a move that presents the wider page ------------------------
nvim_ex "WolfFullWidth"
sleep "$EDIT_SETTLE"
nvim_ex "call cursor(10, 1)"
sleep "$MOVE_SETTLE"
echo "$FD_M2" >&2
read_back "$FD_G" "[winwidth(0), winheight(0), win_getid()]" 169

hsend quit
exit 0
"#;

/// **Once a full-width flip widens an edit-in-place page's content column, the pane's grid takes
/// the wider page's answer, which the pane asks for after it sends the page the changed root
/// style.**
///
/// ## The scenario
///
/// One launch in a lone pane at [`FULLWIDTH_SMOKE_FONT_PT`], where the column cap binds, with
/// [`ACTIVE_RANGE_LOG_ENV`] set. [`FD_BODY`] turns [`FR_DOC_FILE`] in place, flips it to full
/// width and moves the cursor to line 10, `Filler paragraph 01.`, a paragraph after a heading
/// as `3-5` is, so that the page is presented again under the wider root with a slot that starts
/// where `3-5`'s did. G is `[winwidth(0), winheight(0), win_getid()]`, read after the move; only
/// the lines of the window it names are read.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | [`fr_body`]'s unit table is [`fr_units`]; the scenario ran; G exists; each marker is one whole line of the cage log, in order; every active-range line parses | precondition |
/// | — | the last reading to M1 presents `3-5` with [`FR_BRAVO_ROWS`]; the last to M2 presents `10-11` with `["Filler paragraph 01.", ""]` and answers more columns than the last to M1 | premise |
/// | FR13 | G's `[w, h]` is `[cell.columns, cell.rows]` of the last reading to M2 | discriminator |
///
/// ## Premises
///
/// - At [`FULLWIDTH_SMOKE_FONT_PT`] a lone pane is wider than the column cap, as `config.rs`'s
///   column-cap smoke measures of the plain grid, so the flip widens the page's content column.
///   The premise row checks on every run that the page then answers more columns.
#[test]
fn edit_in_place_grid_takes_the_wider_pages_answer_under_cage() {
    const SMOKE: &str = "edit_in_place_grid_takes_the_wider_pages_answer_under_cage";

    assert_fr_units(SMOKE);
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_fr_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_fr_d_unused.png");
    let g_path = runtime_dir.join("wolf_gnome_fr_d_g.txt");
    clear_evidence(&g_path, SMOKE);

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{FD_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env("FR_DOC", FR_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("FD_G", &g_path);
    for (n, marker) in FD_MARKERS.iter().enumerate() {
        cmd.env(format!("FD_M{}", n + 1), marker);
    }
    // Chained after `pointer_command` so it wins, as config.rs's column-cap smoke does.
    cmd.env("WOLF_FONT_PT", FULLWIDTH_SMOKE_FONT_PT);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place full-width scenario");
    if !status.code().is_some_and(|code| FD_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&g_path],
        codes: FD_CODES,
    };
    evidence.require(&[&g_path], "G");
    let g = read_ints(&g_path, 3, SMOKE);
    let win = g[2];
    let log = FrLog::read(SMOKE, &runtime_dir, &FD_MARKERS);
    log.print(SMOKE);
    eprintln!("{SMOKE} readings: G {g:?}; window {win}");

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();

    let capped = log.last_before(win, 1);
    let widened = log.last_before(win, 2);
    let capped_grid = capped.and_then(FrLine::grid);
    let widened_grid = widened.and_then(FrLine::grid);
    let filler = ["Filler paragraph 01.", ""];
    pt_check(
        &mut failures,
        "FR13",
        capped.is_some_and(|line| line.presents("3-5", &FR_BRAVO_ROWS))
            && widened.is_some_and(|line| line.presents("10-11", &filler))
            && capped_grid
                .zip(widened_grid)
                .is_some_and(|(capped, widened)| widened[0] > capped[0]),
        || {
            format!(
                "premise: window {win}'s last reading to M1 must present 3-5 with \
                 {FR_BRAVO_ROWS:?}, and its last to M2, after the flip and the move, 10-11 with \
                 {filler:?} and more columns than the first: they answer {capped_grid:?} and \
                 {widened_grid:?}. The readings are {} and {}",
                capped.map_or_else(|| "none".to_owned(), FrLine::text),
                widened.map_or_else(|| "none".to_owned(), FrLine::text)
            )
        },
    );
    pt_check(
        &mut failures,
        "FR13",
        widened_grid.is_some_and(|grid| g[..2] == grid),
        || {
            format!(
                "after `:WolfFullWidth`, G's [w, h] {:?} must be the wider page's answer \
                 [cell.columns, cell.rows] {widened_grid:?}: the pane asks the page its grid \
                 after it sends a changed root style. The capped page's answer {capped_grid:?} \
                 means the grid kept the size it had before the flip",
                &g[..2]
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

// --- FE: the grid follows the cursor's block ---------------------------------------------------

/// The markers [`FE_BODY`] writes to stderr, in order; each splits the cage log.
const FE_MARKERS: [&str; 9] = [
    "FE_M1_ARRIVED",
    "FE_M2_ON_HEADING",
    "FE_M3_LONG_HEADING",
    "FE_M4_ON_PARAGRAPH",
    "FE_M5_BACK_ON_HEADING",
    "FE_M6_ON_LINE_3",
    "FE_M7_ON_LONG_H2",
    "FE_M8_ON_LINE_122",
    "FE_M9_EDITED_ON_THE_H2",
];

/// What each of [`FE_BODY`]'s exit codes means, for failure messages.
const FE_CODES: &str = "Exit 177: Neovim did not answer readback W1, on the heading. 178: W2, on \
     the paragraph. 179: W3, back on the heading.";

/// Body of [`edit_in_place_grid_follows_the_cursors_block_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`] and [`FR_HELPERS`].
///
/// Open [`FR_DOC_FILE`] on line 3 and run `:WolfEditInPlace`, M1. Move to line 1, M2, read W1; set
/// line 1 to `# ` and as many `x` as the window is wide, M3. Move to line 6, M4, read W2; move to
/// line 1, M5, read W3. Move to line 3, M6; set line 120 to `## ` and three fewer `x` than the
/// window is wide and move to its end, M7. Move to line 122, M8; `x2k` there, which deletes the
/// paragraph's `F` and moves to the `h2` on line 120, M9. Each marker follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `177` to `179` | Neovim did not answer readback W1, W2 or W3 |
const FE_BODY: &str = r#"
nvim_ex "e $FR_DOC"
nvim_ex "call cursor(3, 1)"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
echo "$FE_M1" >&2

# --- The heading, and a heading line as long as its columns ---------------------
nvim_ex "call cursor(1, 1)"
sleep "$MOVE_SETTLE"
echo "$FE_M2" >&2
read_back "$FE_W1" "[winwidth(0), winheight(0), win_getid()]" 177
nvim_ex "call setline(1, '# ' . repeat('x', winwidth(0)))"
sleep "$EDIT_SETTLE"
echo "$FE_M3" >&2

# --- The indented paragraph, and back ------------------------------------------
nvim_ex "call cursor(6, 1)"
sleep "$MOVE_SETTLE"
echo "$FE_M4" >&2
read_back "$FE_W2" "[winwidth(0), winheight(0)]" 178
nvim_ex "call cursor(1, 1)"
sleep "$MOVE_SETTLE"
echo "$FE_M5" >&2
read_back "$FE_W3" "[winwidth(0), winheight(0)]" 179

# --- One move to a long heading below the viewport -----------------------------
nvim_ex "call cursor(3, 1)"
sleep "$MOVE_SETTLE"
echo "$FE_M6" >&2
nvim_ex "call setline(120, '## ' . repeat('x', winwidth(0) - 3))"
nvim_ex "call cursor(120, 9999)"
sleep "$EDIT_SETTLE"
echo "$FE_M7" >&2

# --- A paragraph below it, then a key that edits there and moves to the h2 ------
nvim_ex "call cursor(122, 1)"
sleep "$MOVE_SETTLE"
echo "$FE_M8" >&2
nvim_ex "normal! x2k"
sleep "$EDIT_SETTLE"
echo "$FE_M9" >&2

hsend quit
exit 0
"#;

/// The rows a heading line of `marks`, a space and `count` `x`s, then the unit's blank line, take
/// on a grid `cols` wide: `linebreak` breaks the line after its space when the run does not fit
/// beside the marks, and the run wraps at the width.
fn heading_rows(marks: &str, count: usize, cols: usize) -> Vec<String> {
    if marks.len() + 1 + count <= cols {
        return vec![format!("{marks} {}", "x".repeat(count)), String::new()];
    }
    let mut rows = vec![marks.to_owned()];
    rows.extend(x_rows(count, cols.max(1)));
    rows
}

/// **The grid of an edit pane that shows its page follows the cursor's block: a heading's slot
/// fits fewer columns than an indented paragraph's, the grid takes each block's as the cursor
/// moves between them, and the rows wrap there; once the grid follows one move to a long
/// heading below the viewport, the cursor shows; and no presentation leaves a row past the right
/// edge of the slot that stands.**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with [`ACTIVE_RANGE_LOG_ENV`] set.
/// [`FE_BODY`] moves the cursor from line 3 to the heading on line 1, makes that line a heading
/// as long as the window is wide, moves to the indented paragraph on line 6 and back to the
/// heading, then from line 3 moves once to the end of line 120, made an `h2` exactly as long as
/// line 3's window is wide. It moves to the paragraph on line 122, then gives one key that edits
/// that paragraph and moves to the `h2`, so the frame of the move comes with a new body. A
/// readback `W` is `[winwidth(0), winheight(0)]`, W1 also naming the window whose lines are read.
///
/// Each reading's `reach` is how far the standing slot's rightmost run ends past its right edge,
/// as `PAGE_READING_JS`'s doc defines it. FR16 reads it after every `present` the pane sends, and
/// leaves out a `swap-present` or a `patch-present`: a body brought in can come with a frame of
/// the range that stands wrapped at another count, which the page draws at once by design
/// (specs/edit-in-place-page.md#page-rules).
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | [`fr_body`]'s unit table is [`fr_units`]; the scenario ran; every readback exists; each marker is one whole line of the cage log, in order; every active-range line parses | precondition |
/// | — | the last reading to M2 presents `1-2` with `["# Alpha heading", ""]`; the last to M4 presents `6-7` with `["Charlie paragraph", ""]` | premise |
/// | FR14 | W1 is `[cell.columns, cell.rows]` of the last reading to M2, W2 that of the last to M4, W3 equals W1, and W1's columns are fewer than W2's; the last readings to M3 and to M5 present `1-2` with line 1's `#` and its `x`s wrapped at W1's columns | discriminator |
/// | FR15 | the last reading to M7 presents `120-121` with line 120's `##` and its `x`s wrapped at its own `cell.columns`, on more than one row of text, those columns fewer than the last reading to M6's; its cursor's box lies within the viewport | discriminator |
/// | — | the last reading to each of M2 to M9 carries a numeric `reach` | precondition |
/// | FR16 | every `present` line of window `win` between M1 and M9 has a `reach` that is `null` or at most [`FR_TOLERANCE_PX`] | discriminator |
/// | FR17 | the lines between M8 and M9 hold a `swap-present` or a `patch-present`; the last reading to M8 presents `122-123` with `["Filler paragraph 57.", ""]`, and the last to M9 presents `120-121` with line 120's `##` and its `x`s wrapped at that reading's own `cell.columns` | premise |
///
/// ## Premises
///
/// - `runtime/nvim/init.lua` sets `linebreak`, so a heading line of marks, a space and a run of
///   `x` too long to stand beside them breaks after the space, and the run wraps at the width.
///   `nix develop --command tools/nvim-probe.sh --ui 20x8 --wolf --only grid_line --ex 'edit
///   p.md' --ex 'call setline(1, ["# " . repeat("x", 20), "", "## " . repeat("x", 30), "",
///   "end"])'` drew the rows `#`, twenty `x`, an empty one, `##`, twenty `x` and ten `x`.
/// - In each theme a heading is set larger than a paragraph and the paragraph on line 6 follows
///   one, so its slot fits more columns than the heading's: the premise row and FR14 read both.
/// - Line 120 lies below the viewport while the cursor is on line 3, so the move to it scrolls.
/// - `x` on line 122 changes the buffer, so the frame of the move to line 120 names a new body,
///   which the pane brings in with it: FR17 reads that a body-bringing line came between M8 and
///   M9.
#[test]
fn edit_in_place_grid_follows_the_cursors_block_under_cage() {
    const SMOKE: &str = "edit_in_place_grid_follows_the_cursors_block_under_cage";

    assert_fr_units(SMOKE);
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_fr_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_fr_e_unused.png");
    let read = |name: &str| runtime_dir.join(format!("wolf_gnome_fr_e_{name}.txt"));
    let (w1_path, w2_path, w3_path) = (read("w1"), read("w2"), read("w3"));
    for path in [&w1_path, &w2_path, &w3_path] {
        clear_evidence(path, SMOKE);
    }

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{FE_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env("FR_DOC", FR_DOC_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE)
        .env("FE_W1", &w1_path)
        .env("FE_W2", &w2_path)
        .env("FE_W3", &w3_path);
    for (n, marker) in FE_MARKERS.iter().enumerate() {
        cmd.env(format!("FE_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place block-grid scenario");
    if !status.code().is_some_and(|code| FE_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&w1_path, &w2_path, &w3_path],
        codes: FE_CODES,
    };
    evidence.require(&[&w1_path, &w2_path, &w3_path], "W1 to W3");
    let w1 = read_ints(&w1_path, 3, SMOKE);
    let w2 = read_ints(&w2_path, 2, SMOKE);
    let w3 = read_ints(&w3_path, 2, SMOKE);
    let win = w1[2];
    let log = FrLog::read(SMOKE, &runtime_dir, &FE_MARKERS);
    log.print(SMOKE);
    eprintln!("{SMOKE} readings: W1 {w1:?}, W2 {w2:?}, W3 {w3:?}; window {win}");
    let edited: Vec<String> = log
        .segment(win, 9)
        .iter()
        .map(|line| match line.call.as_str() {
            "present" => line.call.clone(),
            _ => format!("{} hiding {:?}", line.call, line.hidden()),
        })
        .collect();
    eprintln!("{SMOKE} readings: the calls between M8 and M9: {edited:?}");
    for k in 2..=9 {
        let line = log.last_before(win, k);
        assert!(
            line.is_some_and(|line| line.number("reach").is_some()),
            "{SMOKE}: precondition: window {win}'s last reading to M{k} must carry a numeric \
             `reach`, or FR16 passes on readings that lack the key; it is {}",
            line.map_or_else(|| "none".to_owned(), FrLine::text)
        );
    }

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let text = |line: Option<&FrLine>| line.map_or_else(|| "none".to_owned(), FrLine::text);

    let on_heading = log.last_before(win, 2);
    let on_paragraph = log.last_before(win, 4);
    let charlie = ["Charlie paragraph", ""];
    pt_check(
        &mut failures,
        "FR14",
        on_heading.is_some_and(|line| line.presents("1-2", &["# Alpha heading", ""]))
            && on_paragraph.is_some_and(|line| line.presents("6-7", &charlie)),
        || {
            format!(
                "premise: window {win}'s last reading to M2 must present 1-2 with its heading, \
                 and its last to M4 6-7 with {charlie:?}. They are {} and {}",
                text(on_heading),
                text(on_paragraph)
            )
        },
    );
    let (heading_grid, paragraph_grid) = (
        on_heading.and_then(FrLine::grid),
        on_paragraph.and_then(FrLine::grid),
    );
    pt_check(
        &mut failures,
        "FR14",
        heading_grid.is_some_and(|grid| w1[..2] == grid)
            && paragraph_grid.is_some_and(|grid| w2[..] == grid)
            && w3 == w1[..2]
            && w1[0] < w2[0],
        || {
            format!(
                "on the heading W1 {:?} must be the page's [cell.columns, cell.rows] \
                 {heading_grid:?}, on the paragraph W2 {w2:?} its {paragraph_grid:?}, back on the \
                 heading W3 {w3:?} W1 again, and W1's columns fewer than W2's. A W equal to the \
                 W before it is a grid that was not resized for the move",
                &w1[..2]
            )
        },
    );
    let cols = usize::try_from(w1[0]).unwrap_or(0);
    let alpha = heading_rows("#", cols, cols);
    let alpha: Vec<&str> = alpha.iter().map(String::as_str).collect();
    for k in [3, 5] {
        let line = log.last_before(win, k);
        pt_check(
            &mut failures,
            "FR14",
            line.is_some_and(|line| line.presents("1-2", &alpha)),
            || {
                format!(
                    "with line 1 `# ` and {cols} `x`s, window {win}'s last reading to M{k} must \
                     present 1-2 with the rows {alpha:?}, wrapped at the heading's W1 columns; it \
                     is {}",
                    text(line)
                )
            },
        );
    }

    let on_line_3 = log.last_before(win, 6);
    let long = log.last_before(win, 7);
    let start_cols = on_line_3.and_then(|line| line.cell("columns"));
    let long_cols = long.and_then(|line| line.cell("columns"));
    let count = start_cols.map_or(0, |c| (c as usize).saturating_sub(3));
    let want = long_cols.map(|c| heading_rows("##", count, c as usize));
    let presented = long.zip(want.as_ref()).is_some_and(|(line, want)| {
        let want: Vec<&str> = want.iter().map(String::as_str).collect();
        line.presents("120-121", &want) && want.len() > 2
    });
    let cursor_shows = long.is_some_and(|line| {
        let (Some(top), Some(height), Some(viewport)) = (
            line.page["cursor"]["top"].as_f64(),
            line.page["cursor"]["height"].as_f64(),
            line.number("viewport"),
        ) else {
            return false;
        };
        top >= -FR_TOLERANCE_PX && top + height <= viewport + FR_TOLERANCE_PX
    });
    pt_check(
        &mut failures,
        "FR15",
        presented
            && long_cols
                .zip(start_cols)
                .is_some_and(|(long, start)| long < start)
            && cursor_shows,
        || {
            format!(
                "after one move from line 3, at {start_cols:?} columns, to the end of line 120, \
                 `##` and {count} `x`s, window {win}'s last reading must present 120-121 with the \
                 rows {want:?}, wrapped at its own cell.columns {long_cols:?}, fewer than line \
                 3's, on more than one row of text, and its cursor's box must lie within the \
                 viewport. It is {}",
                text(long)
            )
        },
    );

    let past: Vec<String> = (2..=9)
        .flat_map(|k| log.segment(win, k).into_iter().map(move |line| (k, line)))
        .filter(|(_, line)| line.call == "present")
        .filter(|(_, line)| {
            line.number("reach")
                .is_some_and(|reach| reach > FR_TOLERANCE_PX)
        })
        .map(|(k, line)| format!("to M{k}: {}", line.text()))
        .collect();
    pt_check(&mut failures, "FR16", past.is_empty(), || {
        format!(
            "after every `present` window {win}'s pane sent between M1 and M9, the slot that \
             stands must hold no run ending more than {FR_TOLERANCE_PX} px past its right edge; \
             these readings' `reach` is past it: {}",
            past.join("; ")
        )
    });

    let brought = log
        .segment(win, 9)
        .iter()
        .any(|line| matches!(line.call.as_str(), "swap-present" | "patch-present"));
    let on_line_122 = log.last_before(win, 8);
    let filler = ["Filler paragraph 57.", ""];
    let edited_h2 = log.last_before(win, 9);
    let h2_cols = edited_h2.and_then(|line| line.cell("columns"));
    let h2_rows = h2_cols.map(|c| heading_rows("##", count, c as usize));
    let on_h2 = edited_h2.zip(h2_rows.as_ref()).is_some_and(|(line, want)| {
        let want: Vec<&str> = want.iter().map(String::as_str).collect();
        line.presents("120-121", &want)
    });
    pt_check(
        &mut failures,
        "FR17",
        brought && on_line_122.is_some_and(|line| line.presents("122-123", &filler)) && on_h2,
        || {
            format!(
                "premise: the lines between M8 and M9 must hold a swap-present or a \
                 patch-present ({brought}), as `x2k` edits line 122; window {win}'s last reading \
                 to M8 must present 122-123 with {filler:?}, and its last to M9 120-121 with the \
                 rows {h2_rows:?}, `##` and {count} `x`s wrapped at its own cell.columns \
                 {h2_cols:?}. They are {} and {}",
                text(on_line_122),
                text(edited_h2)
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
