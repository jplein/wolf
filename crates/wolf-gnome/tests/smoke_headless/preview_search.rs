//! The preview search smokes: a search in a preview pane paints its scratch's matches on the
//! page, the current one in `wolf-cur-search`, `n` centres a far match, a typed pattern scrolls
//! the page to the match its line would land on and the page goes back exactly where it stood
//! when the typed text matches nothing and at `<Esc>`; a preview beside an editor pane paints
//! a pattern typed in the editor and scrolls nothing (`specs/preview-navigation.md#search`); and
//! a search finds and paints a raw-markup block's text (`specs/raw-markup-text.md`).
//!
//! Each smoke but the raw-markup one, which previews [`QR_DOC_FILE`], previews [`QG_DOC_FILE`],
//! [`PG_PARAGRAPHS`] one-line paragraphs, so paragraph `k` is source lines `2k − 1` to `2k`, the
//! unit `[data-wolf-unit^="2k−1-"]`, and line `k` of the scratch. Paragraphs [`QG_QUOKKA`] alone
//! hold `quokka`, the document's only `q`s, and paragraphs [`QG_ALPHA`] alone hold `alpha`. It
//! reads the page through the test-only [`SMOKE_PAGE_SCRIPT_ACTION`], which answers only the active
//! pane's page, with scripts that `preview_pager`'s `pg_script` builds, each answering `scrollY`,
//! `innerHeight`, `scrollHeight`, the cell, each paragraph's place and, through [`QG_REGISTRIES`],
//! the ranges of the `wolf-search` and `wolf-cur-search` highlights as (unit, text), sorted. `n` is
//! `max(1, floor(innerHeight / cell))`, and every expected scroll is worked out from a reading by
//! the follow rule of `specs/preview-navigation.md#the-cursor-and-the-page`.
//!
//! With `page_presentation::ACTIVE_RANGE_LOG_ENV` set, the app writes a [`PG_PAGER_PREFIX`] line
//! with the window's cursor each time it hands a preview's page a pager presentation, and a
//! [`QG_PAINT_PREFIX`] line each time it hands one a match string, which QG2 reads for the
//! preview beside the editor pane, whose page no script reads while the editor is active.
//! Nothing is captured or OCRed.
//!
//! ## Premises about the components
//!
//! - Those of `preview_pager`'s module doc.
//! - At a key of a `/` line that comes with no other pending, Neovim's incremental search moves
//!   the window's cursor past the end of the match the line would land on, and back where the
//!   line opened once the text matches nothing
//!   (`notes/preview-navigation-measurements-search.md#the-cursor-while-a-pattern-is-typed`).
//!   Each key the scenarios type alone is its own `wtype` and a settle, so it reaches Neovim
//!   alone.
//! - A character's box in a one-line paragraph runs from the top to the bottom of the line's
//!   first character's, the place a reading names, so a match's place is its paragraph's.

use super::edit_in_place_frames::near;
use super::edit_in_place_view::SL_SCRIPT_PREFIX;
use super::extras::EXTRAS_HELPERS;
use super::preview_appearance::preview_theme_pane_area;
use super::preview_pager::{
    pg_env, pg_require_success, pg_script, write_pg_script, PG_HELPERS, PG_PAGER_PREFIX,
    PG_PARAGRAPHS,
};
use super::preview_trust::pt_check;
use super::*;

use serde_json::Value;
use wolf_core::markdown::preview_text::TextRange;
use wolf_core::markdown::{render_body_with_projection, unit_table};

/// The Markdown buffer the smokes here preview. Its name carries no asserted term.
const QG_DOC_FILE: &str = "qgdoc.md";

/// The paragraphs that hold `quokka`: one in the first viewport, one far below it.
const QG_QUOKKA: [usize; 2] = [2, 100];

/// The paragraphs that hold `alpha`, both in the first viewport.
const QG_ALPHA: [usize; 2] = [3, 5];

/// The cells QG1 scrolls down with `j` before its typed lines, so the page stands off its top and
/// the view moves the cursor onto the first paragraph in view, below [`QG_QUOKKA`]'s first.
const QG_DOWN: usize = 20;

/// The start of the line the app writes for each match string it hands a preview's page:
/// `page_presentation::PAGER_PAINT_LOG_PREFIX`, re-typed so the binary builds without it.
const QG_PAINT_PREFIX: &str = "wolf-pager-paint:";

/// What a reading's script does after it reads: names the ranges of the `wolf-search` and the
/// `wolf-cur-search` highlights, each as its unit `F-L`, `?` when its start lies in no tagged
/// element, and its text, sorted, as `search` and `cur`.
const QG_REGISTRIES: &str = r#"var unitOf = function (r) {
    var n = r.startContainer;
    var e = n.nodeType === Node.ELEMENT_NODE ? n : n.parentElement;
    var tagged = e ? e.closest('[data-wolf-unit]') : null;
    var u = tagged ? /^(\d+-\d+) /.exec(tagged.getAttribute('data-wolf-unit')) : null;
    return u ? u[1] : '?';
  };
  var reader = document.createRange();
  var textOf = function (r) {
    reader.setStart(r.startContainer, r.startOffset);
    reader.setEnd(r.endContainer, r.endOffset);
    return reader.toString();
  };
  var registry = function (name) {
    var h = window.CSS && CSS.highlights ? CSS.highlights.get(name) : undefined;
    return h ? Array.from(h, function (r) { return [unitOf(r), textOf(r)]; }).sort() : [];
  };
  reading.search = registry('wolf-search');
  reading.cur = registry('wolf-cur-search');"#;

/// The text of paragraph `k` of [`qg_body`].
fn qg_paragraph(k: usize) -> String {
    if QG_QUOKKA.contains(&k) {
        format!("Paragraph {k} holds a quokka.")
    } else if QG_ALPHA.contains(&k) {
        format!("Paragraph {k} holds alpha.")
    } else {
        format!("Paragraph {k} is one line of the search document.")
    }
}

/// The text of [`QG_DOC_FILE`]: [`PG_PARAGRAPHS`] paragraphs, each followed by a blank line.
fn qg_body() -> String {
    (1..=PG_PARAGRAPHS)
        .map(|k| format!("{}\n\n", qg_paragraph(k)))
        .collect()
}

/// Writes [`qg_body`] into `cwd` as [`QG_DOC_FILE`].
fn write_qg_doc(smoke: &str, cwd: &Path) {
    let body = qg_body();
    // The writer ends the file in a newline of its own, so the body gives it one fewer.
    let body = body.strip_suffix('\n').unwrap_or(&body);
    write_relaunch_fixtures(smoke, cwd, &[(QG_DOC_FILE, body)]);
}

/// Panics as a premise of `smoke` unless [`QG_QUOKKA`]'s paragraphs alone hold a `q`, and
/// [`QG_ALPHA`]'s alone `alpha` and `alp`.
fn assert_qg_doc(smoke: &str) {
    for (needle, want) in [("q", &QG_QUOKKA), ("alp", &QG_ALPHA), ("alpha", &QG_ALPHA)] {
        let holding: Vec<usize> = (1..=PG_PARAGRAPHS)
            .filter(|&k| qg_paragraph(k).contains(needle))
            .collect();
        assert_eq!(
            holding, want,
            "{smoke}: premise: the paragraphs holding {needle:?} must be {want:?}"
        );
    }
}

/// A registry as `(unit, text)` pairs, sorted.
type QgRegistry = Vec<(String, String)>;

/// One page-script answer: the reading's own fields, its registries, and the window it ran in.
#[derive(Debug)]
struct QgReading {
    label: String,
    win: i64,
    scroll_y: f64,
    inner: f64,
    scroll_height: f64,
    cell: f64,
    /// Paragraph `k`'s place, `boxes[k − 1]`, as its top and bottom in the document's
    /// coordinates.
    boxes: Vec<Option<(f64, f64)>>,
    search: QgRegistry,
    cur: QgRegistry,
}

impl QgReading {
    /// Parses what follows [`SL_SCRIPT_PREFIX`] on a page-script line, `win=<win> answer=<JSON>`.
    fn parse(body: &str) -> Result<Self, String> {
        let (head, raw) = body
            .split_once(" answer=")
            .ok_or_else(|| "it has no ` answer=` field".to_owned())?;
        let win = head
            .strip_prefix("win=")
            .and_then(|w| w.parse().ok())
            .ok_or_else(|| format!("{head:?} names no window as `win=<n>`"))?;
        let value: Value = serde_json::from_str(raw).map_err(|e| format!("its answer: {e}"))?;
        let number = |key: &str| {
            value[key]
                .as_f64()
                .ok_or_else(|| format!("its answer has no number {key}"))
        };
        let registry = |key: &str| -> Result<QgRegistry, String> {
            value[key]
                .as_array()
                .ok_or_else(|| format!("its answer has no registry {key}"))?
                .iter()
                .map(|r| Some((r[0].as_str()?.to_owned(), r[1].as_str()?.to_owned())))
                .collect::<Option<_>>()
                .ok_or_else(|| format!("its registry {key} holds a range that is no pair"))
        };
        let boxes = value["boxes"]
            .as_array()
            .ok_or_else(|| "its answer has no boxes".to_owned())?
            .iter()
            .map(|b| Some((b[0].as_f64()?, b[1].as_f64()?)))
            .collect();
        Ok(Self {
            label: value["label"]
                .as_str()
                .ok_or_else(|| "its answer has no label".to_owned())?
                .to_owned(),
            win,
            scroll_y: number("scrollY")?,
            inner: number("inner")?,
            scroll_height: number("scrollHeight")?,
            cell: number("cell")?,
            boxes,
            search: registry("search")?,
            cur: registry("cur")?,
        })
    }

    /// Paragraph `k`'s place, `None` for none.
    fn place(&self, k: usize) -> Option<(f64, f64)> {
        k.checked_sub(1)
            .and_then(|i| self.boxes.get(i).copied().flatten())
    }

    /// The furthest the page scrolls.
    fn scroll_max(&self) -> f64 {
        (self.scroll_height - self.inner).max(0.0)
    }

    /// `y` clamped to the scrolls the page can make.
    fn clamp(&self, y: f64) -> f64 {
        y.max(0.0).min(self.scroll_max())
    }

    /// The scroll that puts paragraph `k`'s place in the viewport's middle, clamped.
    fn centred(&self, k: usize) -> f64 {
        self.place(k).map_or(f64::NAN, |(top, bottom)| {
            self.clamp(((top + bottom - self.inner) / 2.0).round())
        })
    }

    /// The cells paragraph `k`'s place's bottom lies below the viewport, `0` for none.
    fn cells_below(&self, k: usize) -> f64 {
        self.place(k).map_or(0.0, |(_, bottom)| {
            ((bottom - self.scroll_y - self.inner) / self.cell).ceil()
        })
    }

    /// The viewport's whole cells, `n`.
    fn cells(&self) -> f64 {
        (self.inner / self.cell).floor().max(1.0)
    }

    /// The first paragraph whose place lies wholly inside the viewport, `None` for none.
    fn first_in_view(&self) -> Option<usize> {
        (1..=self.boxes.len()).find(|&k| {
            self.place(k).is_some_and(|(top, bottom)| {
                top >= self.scroll_y && bottom <= self.scroll_y + self.inner
            })
        })
    }

    /// The reading without its boxes, for a failure message.
    fn summary(&self) -> String {
        format!(
            "{} of window {} {{scrollY {}, innerHeight {}, scrollHeight {}, cell {}, n {}, {} \
             places, wolf-search {:?}, wolf-cur-search {:?}}}",
            self.label,
            self.win,
            self.scroll_y,
            self.inner,
            self.scroll_height,
            self.cell,
            self.cells(),
            self.boxes.iter().flatten().count(),
            self.search,
            self.cur
        )
    }
}

/// A smoke's cage log: its page-script answers, and its pager and paint lines, each with how many
/// markers come before it.
struct QgLog {
    answers: Vec<QgReading>,
    /// Each pager line's markers before it, window and cursor line.
    pager: Vec<(usize, i64, u32)>,
    /// Each paint line's markers before it, window and match string.
    paints: Vec<(usize, i64, String)>,
    /// How many of the markers the log holds, in order.
    seen: usize,
}

impl QgLog {
    /// Reads `smoke`'s cage log in `runtime_dir`, split at `markers`. Panics as a precondition
    /// unless every page-script, pager and paint line parses.
    fn read(smoke: &str, runtime_dir: &Path, markers: &[&str]) -> Self {
        let path = runtime_dir.join(CAGE_LOG_NAME);
        let log = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "{smoke}: could not read the cage log {}: {e}",
                path.display()
            )
        });
        let (mut answers, mut pager, mut paints, mut seen) =
            (Vec::new(), Vec::new(), Vec::new(), 0);
        let field = |body: &str, name: &str| {
            body.split_whitespace()
                .find_map(|f| f.strip_prefix(name))
                .and_then(|v| v.parse::<i64>().ok())
        };
        for line in log.lines() {
            if seen < markers.len() && line == markers[seen] {
                seen += 1;
            } else if let Some(body) = line.strip_prefix(SL_SCRIPT_PREFIX) {
                answers.push(QgReading::parse(body).unwrap_or_else(|why| {
                    panic!("{smoke}: the page-script line {line:?} does not parse: {why}")
                }));
            } else if let Some(body) = line.strip_prefix(PG_PAGER_PREFIX) {
                let (Some(win), Some(at)) = (field(body, "win="), field(body, "line=")) else {
                    panic!("{smoke}: the pager line {line:?} names no `win=` or no `line=`")
                };
                let at = u32::try_from(at).unwrap_or_else(|_| {
                    panic!("{smoke}: the pager line {line:?}'s line is no line")
                });
                pager.push((seen, win, at));
            } else if let Some(body) = line.strip_prefix(QG_PAINT_PREFIX) {
                let (Some(win), Some((_, paint))) =
                    (field(body, "win="), body.split_once(" paint="))
                else {
                    panic!("{smoke}: the paint line {line:?} names no `win=` or no `paint=`")
                };
                paints.push((seen, win, paint.to_owned()));
            }
        }
        Self {
            answers,
            pager,
            paints,
            seen,
        }
    }

    /// Panics as a precondition of `smoke` unless the log holds each of `markers`, in order.
    fn require_markers(&self, smoke: &str, markers: &[&str]) {
        assert_eq!(
            self.seen,
            markers.len(),
            "{smoke}: precondition: the cage log must hold each of the markers {markers:?} as a \
             whole line, in order; it holds the first {}",
            self.seen
        );
    }

    /// The one answer labelled `label`. Panics as a precondition of `smoke` unless there is one.
    fn reading(&self, smoke: &str, label: &str) -> &QgReading {
        let found: Vec<&QgReading> = self.answers.iter().filter(|r| r.label == label).collect();
        assert_eq!(
            found.len(),
            1,
            "{smoke}: precondition: the cage log must hold one page-script answer labelled \
             {label}; it holds {}",
            found.len()
        );
        found[0]
    }

    /// The cursor lines of window `win`'s pager lines after marker `after` and before `before`.
    fn lines_between(&self, win: i64, after: usize, before: usize) -> Vec<u32> {
        self.pager
            .iter()
            .filter(|&&(seen, w, _)| w == win && seen >= after && seen < before)
            .map(|&(_, _, line)| line)
            .collect()
    }

    /// The match strings of window `win`'s paint lines after marker `after` and before `before`.
    fn paints_between(&self, win: i64, after: usize, before: usize) -> Vec<&str> {
        self.paints
            .iter()
            .filter(|&&(seen, w, _)| w == win && seen >= after && seen < before)
            .map(|(_, _, paint)| paint.as_str())
            .collect()
    }

    /// Prints every answer, pager line and paint line on `<smoke> readings:` lines.
    fn print(&self, smoke: &str) {
        for reading in &self.answers {
            eprintln!("{smoke} readings: {}", reading.summary());
        }
        for (seen, win, line) in &self.pager {
            eprintln!(
                "{smoke} readings: a pager line of window {win} after marker {seen}: line {line}"
            );
        }
        for (seen, win, paint) in &self.paints {
            eprintln!(
                "{smoke} readings: a paint line of window {win} after marker {seen}: {paint}"
            );
        }
    }
}

/// `pairs` as an owned registry.
fn qg_registry(pairs: &[(String, &str)]) -> QgRegistry {
    let mut out: QgRegistry = pairs
        .iter()
        .map(|(unit, text)| (unit.clone(), (*text).to_owned()))
        .collect();
    out.sort();
    out
}

/// Paragraph `k`'s unit as a registry names it, `F-L`.
fn qg_unit(k: usize) -> String {
    format!("{}-{}", 2 * k - 1, 2 * k)
}

/// The `wolf-search` ranges of a match string, as `[first, last, start, end]`, sorted; `None` for
/// a string that is no paint string or names no such set.
fn qg_search_ranges(paint: &str) -> Option<Vec<[u32; 4]>> {
    let value: Value = serde_json::from_str(paint).ok()?;
    let set = value["sets"]
        .as_array()?
        .iter()
        .find(|set| set["name"] == "wolf-search")?;
    let mut ranges: Vec<[u32; 4]> = serde_json::from_value(set["ranges"].clone()).ok()?;
    ranges.sort_unstable();
    Some(ranges)
}

/// `got`, a match string's `wolf-search` ranges as [`qg_search_ranges`] reads them, as their
/// count and first range, `none` for no string and `no wolf-search` for one that is no paint
/// string.
fn qg_brief(got: Option<&Option<Vec<[u32; 4]>>>) -> String {
    match got {
        None => "none".to_owned(),
        Some(None) => "no wolf-search".to_owned(),
        Some(Some(ranges)) => format!("{} ranges, from {:?}", ranges.len(), ranges.first()),
    }
}

/// The page ranges of the matches of `needle` in [`qg_body`]'s page text, sorted, through the
/// text map of its render, which `markdown_projection.rs` holds against the page.
fn qg_page_matches(needle: &str) -> Vec<[u32; 4]> {
    let rendered = render_body_with_projection(&qg_body(), &[]);
    let mut ranges = Vec::new();
    for (index, line) in rendered.text.lines.iter().enumerate() {
        for (at, found) in line.match_indices(needle) {
            let narrow = |n: usize| u32::try_from(n).expect("the document's lines fit a u32");
            ranges.push(TextRange {
                line: narrow(index + 1),
                start: narrow(at),
                end: narrow(at + found.len()),
            });
        }
    }
    let mut pages: Vec<[u32; 4]> = rendered
        .text
        .map
        .to_page(&rendered.units, &ranges)
        .iter()
        .map(|p| [p.first, p.last, p.start, p.end])
        .collect();
    pages.sort_unstable();
    pages
}

/// What each of the bodies' exit codes means, for failure messages.
const QG_CODES: &str = "Exit 214: gdbus is not on PATH. 215: the page answered no reading, which \
     the scenario's last stderr line names: gdbus's Activate of the page-script action exited \
     non-zero, or the app logged no further answer line. 216: Neovim wrote no current window \
     after the click on the editor pane.";

/// The gdbus check both bodies open with.
const QG_GDBUS: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome preview search smoke: gdbus is not on PATH; pkgs.glib installs it." >&2
    exit 214
fi
"#;

// --- QG1: a search in a lone preview ----------------------------------------------------------

/// The readings [`QG1_BODY`] has the page answer, in order.
const QG1_READINGS: [&str; 12] = [
    "R0", "R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9", "R10", "R11",
];

/// The marker [`QG1_BODY`] writes to stderr once the page stands [`QG_DOWN`] cells down.
const QG1_MARKERS: [&str; 1] = ["QG1_M1_DOWN"];

/// Body of [`a_preview_searches_its_page_under_cage`], appended to [`POINTER_PREAMBLE`],
/// [`EXTRAS_HELPERS`] and [`PG_HELPERS`].
///
/// Open [`QG_DOC_FILE`], preview it in place and click its page; R0. `/quokka` and Return; R1.
/// `n`; R2. `gg`; R3. `20j`; R4, M1. `/` alone, `q` alone; R5. Escape; R6. `/` alone, `q` alone;
/// R7. `x` alone; R8. Escape; R9. `/alpha` and Return; R10. `n`; R11. Each step follows a
/// settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `214` | `gdbus` is not on `PATH` |
/// | `215` | the page answered no reading |
const QG1_BODY: &str = r#"
nvim_ex "e $QG_DOC"
nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
pg_click
pg_read "$QG_R0" 215

# --- A finished search and n -------------------------------------------------------
wtype -- /quokka
wtype -k Return
sleep "$KEY_SETTLE"
pg_read "$QG_R1" 215
wtype -- n
sleep "$KEY_SETTLE"
pg_read "$QG_R2" 215
wtype -- gg
sleep "$KEY_SETTLE"
pg_read "$QG_R3" 215
wtype -- "${QG_DOWN}j"
sleep "$KEY_SETTLE"
pg_read "$QG_R4" 215
echo "$QG_M1" >&2

# --- A typed pattern, then Escape ---------------------------------------------------
wtype -- /
sleep "$KEY_SETTLE"
wtype -- q
sleep "$KEY_SETTLE"
pg_read "$QG_R5" 215
wtype -k Escape
sleep "$KEY_SETTLE"
pg_read "$QG_R6" 215

# --- A typed text that comes to match nothing, then Escape --------------------------
wtype -- /
sleep "$KEY_SETTLE"
wtype -- q
sleep "$KEY_SETTLE"
pg_read "$QG_R7" 215
wtype -- x
sleep "$KEY_SETTLE"
pg_read "$QG_R8" 215
wtype -k Escape
sleep "$KEY_SETTLE"
pg_read "$QG_R9" 215

# --- The current match --------------------------------------------------------------
wtype -- /alpha
wtype -k Return
sleep "$KEY_SETTLE"
pg_read "$QG_R10" 215
wtype -- n
sleep "$KEY_SETTLE"
pg_read "$QG_R11" 215

hsend quit
exit 0
"#;

/// **A search in a preview pane: `n` from a match in view to one far below centres it; with the
/// page off its top, a typed `q` scrolls the page to the match the line would land on, far
/// below, centring it, and `<Esc>` puts the page back exactly; a typed text that comes to match
/// nothing puts it back exactly too, and `<Esc>` leaves it there; and after `/alpha` and Return
/// the page paints both `alpha`s and the one at the cursor as the current match, which `n`
/// moves to the other.**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`QG1_BODY`] previews [`QG_DOC_FILE`] and walks its keys, the
/// page answering [`QG1_READINGS`] in turn and [`QG1_MARKERS`] splitting the cage log. The window
/// is the one R0's answer names. `y(Rk)` is a reading's `scrollY`, `y0` is `y(R4)`, and
/// `centred(k)` is `round((top(k) + bottom(k) − innerHeight) / 2)`, clamped, of R0's places,
/// which no scroll moves. "The registries" are a reading's `wolf-search` and `wolf-cur-search`
/// ranges as (unit, text).
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the document's `q`s, `alp`s and `alpha`s are where the module's doc says; the scenario ran; the marker is one whole line of the cage log; every page-script, pager and paint line parses; every reading has one answer, all from one window | precondition |
/// | — | R0 stands at 0 with a place for every paragraph, and paragraph 100's lies more than `ceil(n / 2)` cells below it; `y(R1)` is 0; `y(R3)` is 0; `y0` is `round(20 × cell)`, clamped, and the window's last pager line before M1 puts the cursor on R4's first paragraph wholly in view, which lies after paragraph 2, and paragraph 100's place lies more than `ceil(n / 2)` cells below R4's viewport | premise |
/// | PS1 | `y(R2)` is `centred(100)` | discriminator |
/// | PS2 | `y(R5)` is `centred(100)` | discriminator |
/// | PS3 | `y(R6)` is `y0` | discriminator |
/// | — | `y(R7)` is `centred(100)` | premise |
/// | PS4 | `y(R8)` is `y0` and `y(R9)` is `y0` | discriminator |
/// | PS5 | R10's `wolf-search` is paragraphs 3's and 5's `alpha`, its `wolf-cur-search` paragraph 3's; R11's `wolf-search` is the same and its `wolf-cur-search` paragraph 5's | discriminator |
///
/// ## Premises
///
/// - Those of the module's doc.
/// - From R4's first paragraph in view, the only `q` below is paragraph 100's, so the typed `q`
///   lands there, and `/alpha` goes on at the top and lands on paragraph 3.
#[test]
fn a_preview_searches_its_page_under_cage() {
    const SMOKE: &str = "a_preview_searches_its_page_under_cage";

    assert_qg_doc(SMOKE);
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_qg_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_qg1_unused.png");
    let scripts: Vec<(&str, PathBuf)> = QG1_READINGS
        .iter()
        .map(|&label| {
            let script = pg_script(label, "", QG_REGISTRIES);
            (
                label,
                write_pg_script(SMOKE, &runtime_dir, "wolf_gnome_qg1", label, &script),
            )
        })
        .collect();

    let script = format!("{EXTRAS_HELPERS}\n{PG_HELPERS}\n{QG_GDBUS}\n{QG1_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    pg_env(&mut cmd, &runtime_dir);
    cmd.env("QG_DOC", QG_DOC_FILE)
        .env("QG_DOWN", QG_DOWN.to_string());
    for (label, path) in &scripts {
        cmd.env(format!("QG_{label}"), path);
    }
    for (n, marker) in QG1_MARKERS.iter().enumerate() {
        cmd.env(format!("QG_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless preview search scenario");

    // --- Preconditions ----------------------------------------------------------------
    let log = QgLog::read(SMOKE, &runtime_dir, &QG1_MARKERS);
    log.print(SMOKE);
    pg_require_success(SMOKE, status, &QG_EXITS, QG_CODES, &cwd, &out_png);
    log.require_markers(SMOKE, &QG1_MARKERS);
    let r = |label: &str| log.reading(SMOKE, label);
    let win = r("R0").win;
    for label in QG1_READINGS {
        assert_eq!(
            r(label).win,
            win,
            "{SMOKE}: precondition: every reading must come from window {win}'s page, R0's; \
             {label} came from {}",
            r(label).win
        );
    }
    let r0 = r("R0");
    let y = |label: &str| r(label).scroll_y;
    let far = QG_QUOKKA[1];
    let below = (r0.cells() / 2.0).ceil();
    let y0 = y("R4");
    let down = r0.clamp((QG_DOWN as f64 * r0.cell).round());
    let first = r("R4").first_in_view();
    let cursor = log.lines_between(win, 0, 1).last().copied();
    let first_far = r("R4").cells_below(far) > below;
    assert!(
        r0.scroll_y == 0.0
            && r0.boxes.len() == PG_PARAGRAPHS
            && r0.boxes.iter().all(Option::is_some)
            && r0.cells_below(far) > below
            && near(y("R1"), 0.0)
            && near(y("R3"), 0.0)
            && near(y0, down)
            && first.is_some_and(|k| k > QG_QUOKKA[0])
            && cursor.map(|line| line as usize) == first
            && first_far,
        "{SMOKE}: premise: R0 must stand at 0 with a place for every paragraph and paragraph \
         {far}'s more than ceil(n / 2) = {below} cells below it; /quokka must land in view with \
         R1 at 0, gg take R3 to 0, and {QG_DOWN}j take R4 to {down}, the view moving the cursor \
         onto R4's first paragraph wholly in view, {first:?}, past paragraph {}, with paragraph \
         {far}'s place more than {below} cells below R4's viewport; R0 is {}, R1 {}, R3 {}, R4 {}, and the window's \
         last pager line before M1 puts the cursor on {cursor:?}, None for none",
        QG_QUOKKA[0],
        r0.summary(),
        r("R1").summary(),
        r("R3").summary(),
        r("R4").summary()
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let centred = r0.centred(far);
    let at = |id: &str, label: &str, want: f64, what: &str, failures: &mut Vec<String>| {
        pt_check(failures, id, near(y(label), want), || {
            format!(
                "{what} must leave the page at {want}; {label}'s scrollY is {}. {}",
                y(label),
                r(label).summary()
            )
        });
    };
    at(
        "PS1",
        "R2",
        centred,
        &format!("`n` from paragraph 2's quokka to paragraph {far}'s, far below, centring it,"),
        &mut failures,
    );
    at(
        "PS2",
        "R5",
        centred,
        &format!(
            "a typed `q` from y0 {y0}, whose line would land on paragraph {far}, centring it,"
        ),
        &mut failures,
    );
    at(
        "PS3",
        "R6",
        y0,
        "Escape after the typed `q`, back exactly where the line opened,",
        &mut failures,
    );
    pt_check(&mut failures, "premise", near(y("R7"), centred), || {
        format!(
            "premise: a typed `q` again must centre paragraph {far} at {centred}, so the next \
             step's return is a scroll; R7 is {}",
            r("R7").summary()
        )
    });
    pt_check(
        &mut failures,
        "PS4",
        near(y("R8"), y0) && near(y("R9"), y0),
        || {
            format!(
                "`x`, which leaves `qx` matching nothing, and then Escape must each leave the \
                 page exactly at y0 {y0}, where the line opened; R8 is {} and R9 {}",
                r("R8").summary(),
                r("R9").summary()
            )
        },
    );
    let alphas: Vec<(String, &str)> = QG_ALPHA.iter().map(|&k| (qg_unit(k), "alpha")).collect();
    let both = qg_registry(&alphas);
    let (r10, r11) = (r("R10"), r("R11"));
    let want10 = qg_registry(&alphas[..1]);
    let want11 = qg_registry(&alphas[1..]);
    pt_check(
        &mut failures,
        "PS5",
        r10.search == both && r10.cur == want10 && r11.search == both && r11.cur == want11,
        || {
            format!(
                "after /alpha and Return, the page must paint {both:?} in wolf-search and \
                 {want10:?}, the cursor's, in wolf-cur-search, and after `n` the same and \
                 {want11:?}; R10 is {} and R11 {}. Empty registries mean the page was handed no \
                 match string, or painted one for another body",
                r10.summary(),
                r11.summary()
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} assertion(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// --- QG2: a preview beside an editor pane ------------------------------------------------------

/// The readings [`QG2_BODY`] has the preview's page answer, in order.
const QG2_READINGS: [&str; 2] = ["R0", "R1"];

/// The markers [`QG2_BODY`] writes to stderr, in order: once the editor pane is active, then
/// after `/`, `a`, `l` and `p`, each typed alone, and after Return.
const QG2_MARKERS: [&str; 6] = [
    "QG2_M1_EDITOR",
    "QG2_M2_SLASH",
    "QG2_M3_A",
    "QG2_M4_AL",
    "QG2_M5_ALP",
    "QG2_M6_RETURN",
];

/// Body of [`a_preview_beside_an_editor_pane_paints_a_typed_pattern_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`] and [`PG_HELPERS`].
///
/// Open [`QG_DOC_FILE`], `:vsplit`, then `:WolfPreview` in the new window; R0. Click the editor
/// pane; have Neovim write W, M1. `/` alone, M2; `a` alone, M3; `l` alone, M4; `p` alone, M5;
/// Return, M6. Click the preview's page; R1. Each step follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `214` | `gdbus` is not on `PATH` |
/// | `215` | the page answered no reading |
/// | `216` | Neovim wrote no W |
const QG2_BODY: &str = r#"
qg_click() {
    hsend motion 1 1
    sleep "$SETTLE"
    hsend motion "$1" "$2"
    hsend press "$BTN_LEFT"
    hsend release "$BTN_LEFT"
    sleep "$SETTLE"
}

nvim_ex "e $QG_DOC"
nvim_ex "vsplit"
sleep "$FR_PAGE_SETTLE"
nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
pg_read "$QG_R0" 215
qg_click "$QG_EDITOR_X" "$QG_EDITOR_Y"
nvim_ex "call writefile([win_getid()], '$QG_W')"
qg_n=0
while [ ! -s "$QG_W" ]; do
    qg_n=$((qg_n + 1))
    if [ "$qg_n" -ge "$FILE_TRIES" ]; then
        echo "wolf-gnome preview search smoke: Neovim wrote no current window to $QG_W." >&2
        exit 216
    fi
    sleep "$WAIT_INTERVAL"
done
echo "$QG_M1" >&2

wtype -- /
sleep "$KEY_SETTLE"
echo "$QG_M2" >&2
wtype -- a
sleep "$KEY_SETTLE"
echo "$QG_M3" >&2
wtype -- l
sleep "$KEY_SETTLE"
echo "$QG_M4" >&2
wtype -- p
sleep "$KEY_SETTLE"
echo "$QG_M5" >&2
wtype -k Return
sleep "$KEY_SETTLE"
echo "$QG_M6" >&2

qg_click "$QG_PREVIEW_X" "$QG_PREVIEW_Y"
pg_read "$QG_R1" 215

hsend quit
exit 0
"#;

/// **A preview beside an editor pane paints the matches of a pattern typed in the editor over
/// its own text at each key, and scrolls nothing.**
///
/// ## The scenario
///
/// One launch at the default font, with `ACTIVE_RANGE_LOG_ENV` and [`SMOKE_PAGE_SCRIPT_ENV`] set.
/// [`QG2_BODY`] opens [`QG_DOC_FILE`], splits it and previews it in the new window, to the
/// right, then types in the editor pane, the preview's page answering [`QG2_READINGS`] while it
/// is active and [`QG2_MARKERS`] splitting the cage log. The editor pane is clicked at the pane
/// area's quarter column and the preview's page at its three-quarter column, each at its middle
/// row. W reads `win_getid()` once the editor pane is clicked. The preview's window is the one
/// R0's answer names. "Its paint after `Mk`" is the match
/// string of the window's last [`QG_PAINT_PREFIX`] line between `Mk` and the marker after it.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the document's `q`s, `alp`s and `alpha`s are where the module's doc says; the scenario ran; W names a window; each marker is one whole line of the cage log, in order; every page-script, pager and paint line parses; each reading has one answer, from one window | precondition |
/// | — | W is not the preview's window | premise |
/// | PS6 | the window's `wolf-search` ranges of its paint after M2, M3 and M4 are the page ranges of `a`, `al` and `alp` in its text | discriminator |
/// | PS7 | no pager line of the window falls between M1 and M6 | discriminator |
/// | PS8 | R1's `wolf-search` is paragraphs 3's and 5's `alp`, and `y(R1)` is `y(R0)` | discriminator |
///
/// ## Premises
///
/// - Those of the module's doc.
/// - `:vsplit` opens the new pane to the right of the current one, as `edit_in_place_click`'s
///   smoke B relies on, so the preview's page lies at the three-quarter column.
#[test]
fn a_preview_beside_an_editor_pane_paints_a_typed_pattern_under_cage() {
    const SMOKE: &str = "a_preview_beside_an_editor_pane_paints_a_typed_pattern_under_cage";

    assert_qg_doc(SMOKE);
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_qg_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_qg2_unused.png");
    let w_path = runtime_dir.join("wolf_gnome_qg2_w.txt");
    clear_evidence(&w_path, SMOKE);
    let scripts: Vec<(&str, PathBuf)> = QG2_READINGS
        .iter()
        .map(|&label| {
            let script = pg_script(label, "", QG_REGISTRIES);
            (
                label,
                write_pg_script(SMOKE, &runtime_dir, "wolf_gnome_qg2", label, &script),
            )
        })
        .collect();
    let (area_x, area_y, area_w, area_h) = preview_theme_pane_area();
    let row = pixel_target(area_y + area_h / 2.0, "the panes' middle row");
    let editor_x = pixel_target(area_x + area_w / 4.0, "the editor pane's x");
    let preview_x = pixel_target(area_x + area_w * 3.0 / 4.0, "the preview's page x");

    let script = format!("{EXTRAS_HELPERS}\n{PG_HELPERS}\n{QG_GDBUS}\n{QG2_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    pg_env(&mut cmd, &runtime_dir);
    cmd.env("QG_DOC", QG_DOC_FILE)
        .env("QG_EDITOR_X", editor_x.to_string())
        .env("QG_EDITOR_Y", row.to_string())
        .env("QG_PREVIEW_X", preview_x.to_string())
        .env("QG_PREVIEW_Y", row.to_string())
        .env("QG_W", &w_path);
    for (label, path) in &scripts {
        cmd.env(format!("QG_{label}"), path);
    }
    for (n, marker) in QG2_MARKERS.iter().enumerate() {
        cmd.env(format!("QG_M{}", n + 1), marker);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless preview-beside search scenario");

    // --- Preconditions ----------------------------------------------------------------
    let log = QgLog::read(SMOKE, &runtime_dir, &QG2_MARKERS);
    log.print(SMOKE);
    pg_require_success(SMOKE, status, &QG_EXITS, QG_CODES, &cwd, &out_png);
    log.require_markers(SMOKE, &QG2_MARKERS);
    let (r0, r1) = (log.reading(SMOKE, "R0"), log.reading(SMOKE, "R1"));
    let win = r0.win;
    assert_eq!(
        r1.win, win,
        "{SMOKE}: precondition: R1 must come from the preview's page, window {win}, R0's; it came \
         from {}",
        r1.win
    );
    let current = read_readback(&w_path, SMOKE);
    let current: Option<i64> = current.trim().parse().ok();
    assert!(
        current.is_some_and(|w| w != win),
        "{SMOKE}: premise: the click on the editor pane must make its window current, not the \
         preview's {win}, so the line is typed there; W reads {current:?}, None for no window"
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let mut typed = Vec::new();
    for (marker, needle) in [(2, "a"), (3, "al"), (4, "alp")] {
        let paints = log.paints_between(win, marker, marker + 1);
        let got = paints.last().map(|paint| qg_search_ranges(paint));
        let want = qg_page_matches(needle);
        let held = got
            .as_ref()
            .is_some_and(|ranges| ranges.as_ref() == Some(&want));
        typed.push(format!(
            "after M{marker}, {needle:?}: {} paint line(s), the last one's wolf-search {}",
            paints.len(),
            qg_brief(got.as_ref())
        ));
        if !held {
            pt_check(&mut failures, "PS6", false, || {
                format!(
                    "the preview's last match string between M{marker} and M{} must hold in \
                     wolf-search the {} page ranges of {needle:?} in its text, from {:?}; it \
                     holds {}. None means no string was handed the page after the key",
                    marker + 1,
                    want.len(),
                    want.first(),
                    qg_brief(got.as_ref())
                )
            });
        }
    }
    eprintln!("{SMOKE} readings: {}", typed.join("; "));
    let moved = log.lines_between(win, 1, 6);
    pt_check(&mut failures, "PS7", moved.is_empty(), || {
        format!(
            "the preview's page must be handed no pager presentation while the line typed in the \
             editor pane is open, between M1 and M6; the window's pager lines there put its \
             cursor on {moved:?}"
        )
    });
    let alps: Vec<(String, &str)> = QG_ALPHA.iter().map(|&k| (qg_unit(k), "alp")).collect();
    let want = qg_registry(&alps);
    pt_check(
        &mut failures,
        "PS8",
        r1.search == want && near(r1.scroll_y, r0.scroll_y),
        || {
            format!(
                "after Return in the editor pane, the preview's page must paint {want:?} in \
                 wolf-search and stand where R0 read it, {}; R1 is {}",
                r0.scroll_y,
                r1.summary()
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} assertion(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// --- QR: a raw-markup block's text in a lone preview ------------------------------------------

/// The Markdown buffer [`a_preview_finds_and_paints_a_raw_blocks_text_under_cage`] previews. Its
/// name carries no asserted term.
const QR_DOC_FILE: &str = "qrdoc.md";

/// [`QR_DOC_FILE`]'s text: a paragraph, the raw-markup block `<div>foxtrot</div>` and a
/// paragraph, whose units are [`QR_UNITS`].
const QR_BODY_TEXT: &str = "Alpha paragraph.\n\n<div>foxtrot</div>\n\nBravo paragraph.\n";

/// [`QR_BODY_TEXT`]'s units, written out by hand; the block's is the second.
const QR_UNITS: [(u32, u32); 3] = [(1, 2), (3, 4), (5, 5)];

/// What a reading's script does after it reads: names the ranges of the `wolf-search` and the
/// `wolf-cur-search` highlights, each as its text and `in` when its start lies between the
/// opening and the closing comment of unit `3-4`, the block's, else `out`, as `search` and `cur`,
/// since no tagged element holds a raw-markup block's text.
const QR_REGISTRIES: &str = r#"var keyed = document.querySelector('[data-wolf-key]');
  var key = keyed ? keyed.getAttribute('data-wolf-key') : '';
  var walker = document.createTreeWalker(document.body, NodeFilter.SHOW_COMMENT);
  var open = null;
  var close = null;
  for (var c = walker.nextNode(); c; c = walker.nextNode()) {
    if (c.data === 'wolf-unit 3-4 ' + key) { open = c; }
    if (c.data === '/wolf-unit 3-4 ' + key) { close = c; }
  }
  var inside = function (n) {
    return open !== null && close !== null
      && (open.compareDocumentPosition(n) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0
      && (close.compareDocumentPosition(n) & Node.DOCUMENT_POSITION_PRECEDING) !== 0;
  };
  var reader = document.createRange();
  var textOf = function (r) {
    reader.setStart(r.startContainer, r.startOffset);
    reader.setEnd(r.endContainer, r.endOffset);
    return reader.toString();
  };
  var registry = function (name) {
    var h = window.CSS && CSS.highlights ? CSS.highlights.get(name) : undefined;
    return h ? Array.from(h, function (r) {
      return [textOf(r), inside(r.startContainer) ? 'in' : 'out'];
    }).sort() : [];
  };
  reading.search = registry('wolf-search');
  reading.cur = registry('wolf-cur-search');
  reading.comments = [open !== null, close !== null];"#;

/// The readings [`QR_BODY`] has the page answer, in order.
const QR_READINGS: [&str; 2] = ["R0", "R1"];

/// Body of [`a_preview_finds_and_paints_a_raw_blocks_text_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`] and [`PG_HELPERS`].
///
/// Open [`QR_DOC_FILE`], preview it in place and click its page; R0. `/foxtrot` and Return; R1.
/// Each step follows a settle.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `214` | `gdbus` is not on `PATH` |
/// | `215` | the page answered no reading |
const QR_BODY: &str = r#"
nvim_ex "e $QR_DOC"
nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
pg_click
pg_read "$QG_R0" 215

wtype -- /foxtrot
wtype -k Return
sleep "$KEY_SETTLE"
pg_read "$QG_R1" 215

hsend quit
exit 0
"#;

/// **A preview pane's search finds a word in a raw-markup block's text, which its page read and
/// its scratch holds, and its page paints the word there
/// (`specs/raw-markup-text.md#a-previews-lines`).**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`QR_BODY`] previews [`QR_DOC_FILE`], its page answering
/// [`QR_READINGS`] in turn, each with [`QR_REGISTRIES`] after it. The window is the one R0's
/// answer names. "The registry" is a reading's `wolf-search` ranges as (text, `in` or `out` of the
/// block's comments).
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | [`QR_BODY_TEXT`]'s unit table is [`QR_UNITS`]; the scenario ran; every page-script, pager and paint line parses; each reading has one answer, both from one window | precondition |
/// | RQ1 | R1's registry is the one range `foxtrot`, `in` | discriminator |
///
/// ## Premises
///
/// - Those of the module's doc.
/// - The page's text holds `foxtrot` only in the block, so a range reading `foxtrot` between the
///   block's comments is the block's match.
#[test]
fn a_preview_finds_and_paints_a_raw_blocks_text_under_cage() {
    const SMOKE: &str = "a_preview_finds_and_paints_a_raw_blocks_text_under_cage";

    let table: Vec<(u32, u32)> = unit_table(QR_BODY_TEXT)
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect();
    assert_eq!(
        table, QR_UNITS,
        "{SMOKE}: premise: {QR_DOC_FILE}'s unit table must be the units the assertions name"
    );
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    // The writer ends the file in a newline of its own; one more would be an empty last line.
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[(QR_DOC_FILE, QR_BODY_TEXT.trim_end_matches('\n'))],
    );
    let out_png = runtime_dir.join("wolf_gnome_qr_unused.png");
    let scripts: Vec<(&str, PathBuf)> = QR_READINGS
        .iter()
        .map(|&label| {
            let script = pg_script(label, "", QR_REGISTRIES);
            (
                label,
                write_pg_script(SMOKE, &runtime_dir, "wolf_gnome_qr", label, &script),
            )
        })
        .collect();

    let script = format!("{EXTRAS_HELPERS}\n{PG_HELPERS}\n{QG_GDBUS}\n{QR_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    pg_env(&mut cmd, &runtime_dir);
    cmd.env("QR_DOC", QR_DOC_FILE);
    for (label, path) in &scripts {
        cmd.env(format!("QG_{label}"), path);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless raw-markup preview scenario");

    // --- Preconditions ----------------------------------------------------------------
    let log = QgLog::read(SMOKE, &runtime_dir, &[]);
    log.print(SMOKE);
    pg_require_success(SMOKE, status, &QG_EXITS, QG_CODES, &cwd, &out_png);
    let (r0, r1) = (log.reading(SMOKE, "R0"), log.reading(SMOKE, "R1"));
    assert_eq!(
        r1.win, r0.win,
        "{SMOKE}: precondition: R1 must come from window {}'s page, R0's; it came from {}",
        r0.win, r1.win
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let want = vec![("foxtrot".to_owned(), "in".to_owned())];
    pt_check(&mut failures, "RQ1", r1.search == want, || {
        format!(
            "after /foxtrot and Return in the preview, R1's registry must be {want:?}, the \
             block's foxtrot between its comments; it is {:?}, and R0's was {:?}. Empty means \
             the scratch holds no line for the block or the page was handed no match string; \
             `out`, a range on other text",
            r1.search, r0.search
        )
    });

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} assertion(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
