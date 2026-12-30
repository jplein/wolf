//! The preview theme label smoke. A preview pane's title strip ends in its theme's name, a
//! primary press on that name starts no pane drag, and the theme chosen from the menu a click on
//! its chevron opens becomes the pane's in core, which its strip then names and its page takes,
//! on the editor's cells.
//!
//! The smoke splits the launch pane with `<C-w>v` into L and R, as the pane drag smokes do, and
//! previews L's source in place, beside R's editor of the same source. Every point is derived
//! from the pane area's constants by [`DragModel`] and from the strip's layout by
//! `wolf_gnome::preview_theme_label`; none is a hardcoded pane pixel.
//!
//! GT1, GT2 and GT3 give the same label, menu and Preview Theme commands to an edit pane that
//! edits in place, whose page loads in its pane's theme (`specs/preview.md#edit-in-place-pages`).
//! They read the page through the test-only page-script action and the active-range log, as
//! `edit_in_place_search` does, and each test's doc tables its own legs.
//!
//! ## The legs of TS
//!
//! | ID | assertion | kind |
//! | --- | --- | --- |
//! | TS0 | two distinct windows side by side; every injected point inside the extents | premise |
//! | TS1 | C1: L's strip band reads Traditional's name, and not Manuscript's | behaviour |
//! | TS2 | G1 equals G0: the press on the label, dragged onto R's bottom zone, moved no pane | behaviour |
//! | TS3 | the saved tab holds L and R, L a preview in Manuscript, the theme chosen from the menu | behaviour |
//! | TS4 | C2: L's strip band reads Manuscript's name, and not Traditional's | behaviour |
//! | TS5 | C2: the first ink run of L's page is at least [`MANUSCRIPT_INK_FLOOR`] of R's first row's | behaviour |

use serde_json::Value;
use wolf_core::markdown::unit_table;
use wolf_core::PreviewTheme;
use wolf_gnome::coordinator::{SMOKE_PAGE_SCRIPT_ACTION, SMOKE_PAGE_SCRIPT_ENV};
use wolf_gnome::editor_inset::{column_cap, grid_rect, GridRect, EDITOR_PADDING_PX};
use wolf_gnome::page_presentation::ACTIVE_RANGE_LOG_ENV;
use wolf_gnome::preview_theme_label::{PreviewThemeLabel, CHEVRON_GAP};

use super::edit_in_place_frames::{
    fr_text, near, FrLine, FrLog, FR_HELPERS, FR_PAGE_SETTLE, FR_TOLERANCE_PX,
};
use super::edit_in_place_view::{SlLog, GK_PAGE_SCRIPT_EXIT, SL_HELPERS, SL_SCRIPT_PREFIX};
use super::extras::{Evidence, EXTRAS_HELPERS};
use super::ink::channel_distance;
use super::pane_drag::{
    assert_side_by_side, read_layout, require, DragModel, Points, DRAG_START_PX, PD_HELPERS,
};
use super::preview_trust::pt_check;
use super::tab_move::{TM_APP_ID, TM_APP_PATH};
use super::*;

/// The Markdown source L previews and R edits. Its name carries no asserted OCR term.
pub(crate) const TL_FILE: &str = "tlhsrc.md";

/// [`TL_FILE`]'s only line: capitals with no descender, so its ink is as tall as its face's cap
/// height, in the page and in the grid alike.
const TL_LINE: &str = "HHHHHHHH";

/// The readback of the layout before the label's press, under the cage's runtime directory.
/// Its path is typed into the command line, which the captures show.
pub(crate) const TL_G0_NAME: &str = "wolf_gnome_theme_label_g0.txt";

/// The readback of the layout after the label's press, as [`TL_G0_NAME`] is.
pub(crate) const TL_G1_NAME: &str = "wolf_gnome_theme_label_g1.txt";

/// What L's strip band reads while L is in Traditional: its title, lowercased as OCR is read.
pub(crate) const TL_OCR_TRADITIONAL: &str = "traditional";

/// What L's strip band reads once L is in Manuscript, as [`TL_OCR_TRADITIONAL`] is.
pub(crate) const TL_OCR_MANUSCRIPT: &str = "manuscript";

/// What the strip band of GT2's pane P reads once P is in Modern, as [`TL_OCR_TRADITIONAL`] is.
pub(crate) const TL_OCR_MODERN: &str = "modern";

/// How far left of the gap before the chevron the label is pressed, in output pixels: inside the
/// label's box for every theme, since the narrowest title is several glyphs of the strip's font.
const LABEL_POINT_INSET_PX: f64 = 8.0;

/// How far below L's strip the page band starts, clearing the strip's bottom row.
const PAGE_TOP_CLEARANCE_PX: f64 = 2.0;

/// The largest channel difference from a band's background its strongest pixel must reach for
/// [`first_ink_run`] to find any ink in it.
const MIN_INK_CONTRAST: u8 = 64;

/// The cells R's ink band skips at the start of its rows: where Neovim's cursor, parked on line
/// 1, and the `~` of each row past the buffer's end are drawn.
const R_SKIPPED_CELLS: f64 = 2.0;

/// The grid rows R's ink band spans: line 1, which holds [`TL_LINE`], and two past the buffer's
/// end, whose last pixel is the band's background.
const R_BAND_ROWS: f64 = 3.0;

/// The least share of the ink height of R's first grid row that the first ink run of L's page
/// must reach.
///
/// Both are [`TL_LINE`], capitals with no descender, so each ink height is its face's cap height.
/// With the editor's cells on its root, Manuscript sets the page at the editor's font size,
/// 37.33 px ([`SMOKE_FONT_PT`] at 96 dpi), in iA Writer Mono S, whose cap height is about 0.70
/// em, against the grid's DejaVu Sans Mono at about 0.73 em: a ratio near 0.96. With none it
/// falls back on `manuscript.css`'s 14 px, a ratio near 0.36. Both cap heights are the faces'
/// figures, not measured here, and the floor lies between the two ratios.
const MANUSCRIPT_INK_FLOOR: f64 = 0.7;

/// What each of [`TL_BODY`]'s exit codes means, for failure messages.
const TL_CODES: &str = "Exit 29: Neovim did not answer after the split, the probe clicks and \
     `:WolfPreview` (G0). 30: Neovim did not answer after the label's press, its drag and the \
     two Escapes (G1).";

/// Body of [`preview_theme_label_chooses_a_theme_under_cage`], appended to [`POINTER_PREAMBLE`]
/// and [`PD_HELPERS`].
///
/// It opens [`TL_FILE`], splits it into L and R with `pd_split`, clicks L and previews it in
/// place. The label's press and drag are followed by two Escapes, which close the menu, before
/// G1; the chevron's click is followed by `TL_DOWNS` Downs and Return, which choose Manuscript.
/// The prelude's `quit_app` ends the run, with its own 241 and 242.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15 and 40
///
/// | code | readback | meaning |
/// | --- | --- | --- |
/// | `29` | G0 | Neovim did not answer after the split, the probe clicks and the preview |
/// | `30` | G1 | Neovim did not answer after the label's press, its drag and the Escapes |
const TL_BODY: &str = r#"
# A cold preview open, and the page's own layout; see PREVIEW_SETTLE in preview.rs.
PREVIEW_SETTLE=3.0
# The menu's popup, before its first key.
MENU_SETTLE=1.0
# The page's reload in the chosen theme; see THEME_SETTLE in extras.rs.
THEME_SETTLE=4.0

nvim_ex "e $TL_SOURCE"
pd_split
click_at "$L_X" "$PROBE_Y"
nvim_ex "WolfPreview"
sleep "$PREVIEW_SETTLE"
pd_layout "$G0" 29 ' %d %d' ', g:pdl, g:pdr'
grim "$C1_PNG"

# --- the label pressed, then dragged onto R's bottom zone -----------------------------------
hstep motion "$TL_LABEL_X" "$TL_LINE_Y"
hstep press "$BTN_LEFT"
hstep motion "$TL_START_X" "$TL_LINE_Y"
hstep motion "$R_X" "$BOTTOM_Y"
hstep release "$BTN_LEFT"
sleep "$MOVE_SETTLE"
wtype -k Escape
sleep "$SETTLE"
wtype -k Escape
sleep "$SETTLE"
pd_layout "$G1" 30

# --- the chevron clicked, and Manuscript chosen from its menu by key ------------------------
hstep motion "$TL_CHEVRON_X" "$TL_LINE_Y"
hstep press "$BTN_LEFT"
hstep release "$BTN_LEFT"
sleep "$MENU_SETTLE"
downs=0
while [ "$downs" -lt "$TL_DOWNS" ]; do
    wtype -k Down
    sleep "$SETTLE"
    downs=$((downs + 1))
done
wtype -k Return
sleep "$THEME_SETTLE"
grim "$OUT_PNG"

quit_app "wolf-gnome preview theme label smoke"
hsend quit
exit 0
"#;

/// Where L's theme label and chevron lie, and the bands the smoke reads, in output pixels.
///
/// L's text span is the grid rect `editor_inset::grid_rect` gives a half of [`DragModel`],
/// offset by the pane area's left edge, and the label's line is the strip's primary line, as
/// `smoke_strip_layout` measures it. The chevron's box is the one [`PreviewThemeLabel`] lays out
/// over that span for a label 1 px wide: its place does not depend on the label's width, which
/// the smoke cannot measure in the strip's font. A press at its centre lies about half a chevron
/// from either edge, which absorbs the few pixels the divider's handle takes from L's width.
#[derive(Clone, Copy, Debug)]
struct LabelModel {
    /// The pane area's top edge, L's and R's.
    y0: f64,
    /// The strip's height.
    strip_h: f64,
    /// L's text span, from the output's left edge.
    span: GridRect,
    /// The primary line's top and height, from the output's top edge.
    line: (f64, f64),
    /// The chevron's box.
    chevron: GridRect,
    /// R's grid rect, from the output's corner.
    r_grid: GridRect,
    /// The cell the app paints with, wide and tall.
    cell: (f64, f64),
}

impl LabelModel {
    /// The model at the launch size, on `model`'s halves.
    fn at_launch(model: &DragModel, smoke: &str) -> Self {
        let cell = cell_metrics_for_smoke();
        let strip = smoke_strip_layout(&cell);
        let grid = grid_rect(
            model.half_w(),
            model.h(),
            model.strip_h,
            EDITOR_PADDING_PX,
            column_cap(false, cell.cell_w),
        );
        let span = GridRect {
            x: model.x0 + grid.x,
            y: model.y0 + grid.y,
            w: grid.w,
            h: grid.h,
        };
        let line = (model.y0 + strip.primary_line_top, strip.primary_line_height);
        let layout = PreviewThemeLabel::new(span.x, span.w, line.0, line.1, 1.0, cell.size_px);
        let Some(chevron) = layout.chevron else {
            panic!(
                "{smoke}: premise: a span of {} px from x {} shows a theme label 1 px wide in a \
                 {} px font; the layout is {layout:?}",
                span.w, span.x, cell.size_px
            );
        };
        let labels = Self {
            y0: model.y0,
            strip_h: model.strip_h,
            span,
            line,
            chevron,
            r_grid: GridRect {
                x: model.mid_x + grid.x,
                ..span
            },
            cell: (cell.cell_w, cell.cell_h),
        };
        assert!(
            chevron.x + chevron.w <= model.mid_x && labels.label_x() > span.x + DRAG_START_PX,
            "{smoke}: premise: the chevron at {chevron:?} must end inside L, whose half ends at x \
             {}, and the label's press at x {}, less the drag's first {DRAG_START_PX} px, must \
             lie inside L's span from x {}",
            model.mid_x,
            labels.label_x(),
            span.x
        );
        labels
    }

    /// The column of the label's press.
    fn label_x(&self) -> f64 {
        self.chevron.x - CHEVRON_GAP - LABEL_POINT_INSET_PX
    }

    /// L's strip, across L's text span.
    fn strip_band(&self) -> SampleRect {
        let what = "L's strip band";
        SampleRect {
            x0: pixel_index(self.span.x, what),
            x1: pixel_index(self.span.x + self.span.w, what),
            y0: pixel_index(self.y0, what),
            y1: pixel_index(self.y0 + self.strip_h, what),
        }
    }

    /// L's page below its strip, across L's text span, down to [`BAND_BOTTOM_CLEARANCE_PX`]
    /// above the output's bottom edge.
    fn page_band(&self) -> SampleRect {
        let output_h = exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED");
        let what = "L's page band";
        SampleRect {
            x0: pixel_index(self.span.x, what),
            x1: pixel_index(self.span.x + self.span.w, what),
            y0: pixel_index(self.y0 + self.strip_h + PAGE_TOP_CLEARANCE_PX, what),
            y1: pixel_index(output_h - BAND_BOTTOM_CLEARANCE_PX, what),
        }
    }

    /// R's first [`R_BAND_ROWS`] grid rows, from [`R_SKIPPED_CELLS`] cells in to the end of
    /// [`TL_LINE`].
    fn r_band(&self) -> SampleRect {
        let (cell_w, cell_h) = self.cell;
        let line_cells = TL_LINE.len() as f64;
        let what = "R's first-row band";
        SampleRect {
            x0: pixel_index(self.r_grid.x + R_SKIPPED_CELLS * cell_w, what),
            x1: pixel_index(self.r_grid.x + line_cells * cell_w, what),
            y0: pixel_index(self.r_grid.y, what),
            y1: pixel_index(self.r_grid.y + R_BAND_ROWS * cell_h, what),
        }
    }
}

/// The points [`TL_BODY`] injects on L's strip, in output pixels.
#[derive(Clone, Copy, Debug)]
struct LabelPoints {
    /// The label's press, [`LABEL_POINT_INSET_PX`] left of the gap before the chevron.
    label_x: i64,
    /// The drag's first motion, [`DRAG_START_PX`] left of the press.
    start_x: i64,
    /// The chevron's click, at its centre.
    chevron_x: i64,
    /// The primary line's middle row, which every press is on.
    line_y: i64,
}

impl LabelPoints {
    /// The points of `labels`.
    fn of(labels: &LabelModel) -> Self {
        let (top, height) = labels.line;
        Self {
            label_x: pixel_target(labels.label_x(), "the label's press"),
            start_x: pixel_target(labels.label_x() - DRAG_START_PX, "the drag's first motion"),
            chevron_x: pixel_target(
                labels.chevron.x + labels.chevron.w / 2.0,
                "the chevron's click",
            ),
            line_y: pixel_target(top + height / 2.0, "the primary line's middle"),
        }
    }

    /// Sets the points the body reads on `cmd`.
    fn env<'c>(&self, cmd: &'c mut Command) -> &'c mut Command {
        cmd.env("TL_LABEL_X", self.label_x.to_string())
            .env("TL_START_X", self.start_x.to_string())
            .env("TL_CHEVRON_X", self.chevron_x.to_string())
            .env("TL_LINE_Y", self.line_y.to_string())
    }

    /// Asserts every point lies inside the output's `extents`.
    fn assert_inside(&self, smoke: &str, extents: (i64, i64)) {
        for (label, point) in [
            ("the label's press", (self.label_x, self.line_y)),
            ("the drag's first motion", (self.start_x, self.line_y)),
            ("the chevron's click", (self.chevron_x, self.line_y)),
        ] {
            assert_inside_extents(smoke, label, point, extents);
        }
    }
}

/// The first run of rows of `band` in `capture` that hold ink, as its first row and its height;
/// `None` when the band holds no ink, or the run reaches the band's last row.
///
/// The band's background is its bottom-right pixel. A pixel is ink when its largest channel
/// difference from it is more than half the band's largest, which must reach
/// [`MIN_INK_CONTRAST`], so that a band of one colour holds none.
fn first_ink_run(capture: &Capture, band: SampleRect) -> Option<(usize, usize)> {
    let bg = capture.pixel(band.x1 - 1, band.y1 - 1);
    let distance = |x: usize, y: usize| channel_distance(capture.pixel(x, y), bg);
    let strongest = (band.y0..band.y1)
        .flat_map(|y| (band.x0..band.x1).map(move |x| (x, y)))
        .map(|(x, y)| distance(x, y))
        .max()?;
    if strongest < MIN_INK_CONTRAST {
        return None;
    }
    let inked = |y: usize| (band.x0..band.x1).any(|x| distance(x, y) > strongest / 2);
    let first = (band.y0..band.y1).find(|&y| inked(y))?;
    let end = (first..band.y1).find(|&y| !inked(y))?;
    Some((first, end - first))
}

/// The panes of the one tab the app saved in `state`, as whether each is a preview and its
/// theme, in depth-first order, with the saved windows' and tabs' counts; `None` when `state`
/// holds no database, or one with no window state.
fn saved_panes(state: &Path) -> Option<(usize, usize, Vec<Option<PreviewTheme>>)> {
    if !state.join(STATE_DB_NAME).is_file() {
        return None;
    }
    let saved = AppStateStore::open(state).window_state()?;
    let tabs = saved.windows.first().map_or(0, |window| window.tabs.len());
    let panes = saved
        .windows
        .first()
        .and_then(|window| window.tabs.first())
        .and_then(|tab| tab.content.root.as_ref())
        .map(|root| {
            root.panes()
                .into_iter()
                .map(|pane| match pane {
                    Pane::Preview { theme, .. } => Some(*theme),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    Some((saved.windows.len(), tabs, panes))
}

/// **A preview pane's title strip names its theme, a press on that name starts no pane drag,
/// and the theme chosen from the menu its chevron opens becomes the pane's, which its strip then
/// names and its page takes, on the editor's cells.**
///
/// ## The scenario
///
/// One launch through [`pointer_command`]. [`TL_FILE`] is opened, `<C-w>v` and the probe
/// clicks record L and R, and L is clicked and previewed in place, in Traditional, the theme of
/// a fresh state directory. G0 reads the layout and C1 is captured. L's label is pressed and
/// dragged onto R's bottom zone, the way a strip drag of L would move it under R, then released,
/// and two Escapes close the menu the press opened before G1 reads the layout. L's chevron is
/// clicked with no motion, and keys choose Manuscript from its menu before C2 is captured. The
/// prelude's `quit_app` ends the run, and the state the quit saved is read from the smoke's
/// state directory once the cage is gone.
///
/// TS1 and TS4 read OCR of L's strip, across L's text span, cropped from C1 and C2. A band that
/// reads the file name's `preview` and no theme is a strip that draws no label. TS5 compares the
/// height of the first run of inked rows of L's page, below its strip, with that of R's first
/// grid row, both [`TL_LINE`]; [`MANUSCRIPT_INK_FLOOR`] gives the ratio of each outcome.
///
/// ## Premises
///
/// Captures after the Downs, in runs of this smoke with L in Traditional and in Modern, measured
/// that the menu opens with keyboard focus on its first item, shown unhighlighted. The first Down
/// highlights the second item and each later one the next, and the Down after the last item
/// wraps round to the first. So `TL_DOWNS` is Manuscript's place in core's themes, and Return
/// then chooses it. A probe under `cage` against the pinned GTK measured that a lone Escape did
/// not close a popover menu of the themes, and two did.
///
/// A run on code whose strip draws no label measured that the label's press, dragged as here,
/// reaches a drop target: its G1 read L and R stacked. So an unchanged G1 is a press that moved no
/// pane, and not a drag that missed its target.
///
/// ## Order
///
/// The `readings:` line is printed first, then the legs in the table's order, each once its
/// readbacks exist, then the exit status.
#[test]
fn preview_theme_label_chooses_a_theme_under_cage() {
    const SMOKE: &str = "preview_theme_label_chooses_a_theme_under_cage";

    assert_eq!(
        (TL_OCR_TRADITIONAL, TL_OCR_MANUSCRIPT),
        (
            PreviewTheme::Traditional.title().to_lowercase().as_str(),
            PreviewTheme::Manuscript.title().to_lowercase().as_str()
        ),
        "{SMOKE}: premise: the OCR terms must be the themes' titles, lowercased as OCR is read, \
         or the strip bands are read for words the label never draws; left is the terms"
    );
    let themes = wolf_core::PaneLayout::default().themes();
    let Some(place) = themes.iter().position(|&t| t == PreviewTheme::Manuscript) else {
        panic!("{SMOKE}: premise: core's themes {themes:?} must list Manuscript");
    };
    let downs = place;

    let model = DragModel::at_launch();
    model.assert_zones(SMOKE);
    let points = Points::of(&model);
    let labels = LabelModel::at_launch(&model, SMOKE);
    let label_points = LabelPoints::of(&labels);
    let (strip_band, page_band, r_band) =
        (labels.strip_band(), labels.page_band(), labels.r_band());

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_relaunch_fixtures(SMOKE, &cwd, &[(TL_FILE, TL_LINE)]);
    let g0 = runtime_dir.join(TL_G0_NAME);
    let g1 = runtime_dir.join(TL_G1_NAME);
    let c1_png = runtime_dir.join("wolf_gnome_theme_label_c1.png");
    let out_png = runtime_dir.join("wolf_gnome_theme_label_smoke.png");
    let c1_band_png = runtime_dir.join("wolf_gnome_theme_label_c1_strip.png");
    let c2_band_png = runtime_dir.join("wolf_gnome_theme_label_c2_strip.png");
    for path in [&g0, &g1, &c1_png, &out_png, &c1_band_png, &c2_band_png] {
        clear_evidence(path, SMOKE);
    }

    let body = format!("{PD_HELPERS}\n{TL_BODY}");
    let mut cmd = pointer_command(&body, &cwd, &runtime_dir, &out_png);
    points.env(&mut cmd);
    label_points
        .env(&mut cmd)
        .env("TL_SOURCE", TL_FILE)
        .env("TL_DOWNS", downs.to_string())
        .env("G0", &g0)
        .env("G1", &g1)
        .env("C1_PNG", &c1_png);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless preview theme label scenario");

    // The harness's own failures first: after one, no readback is evidence of anything.
    if !status.code().is_some_and(|code| TL_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }
    let extents = read_output_extents(&cwd, SMOKE);

    let read_g0 = read_layout(&g0, 2, SMOKE);
    let read_g1 = read_layout(&g1, 0, SMOKE).map(|(g, _)| g);
    let ocr = |png: &Path, band_png: &Path| {
        png.exists()
            .then(|| ocr_band_to_lowercase(png, strip_band, band_png, SMOKE))
    };
    let ocr_c1 = ocr(&c1_png, &c1_band_png);
    let ocr_c2 = ocr(&out_png, &c2_band_png);
    let state = smoke_state_dir(&cwd);
    let saved = saved_panes(&state);
    let runs = out_png.exists().then(|| {
        let capture = decode_capture(&out_png, SMOKE, "C2");
        (
            first_ink_run(&capture, page_band),
            first_ink_run(&capture, r_band),
        )
    });
    println!(
        "{SMOKE} readings: G0 {read_g0:?}, G1 {read_g1:?}, C1's strip band {strip_band:?} reads \
         {ocr_c1:?}, C2's {ocr_c2:?}, the saved (windows, tabs, panes' preview themes) {saved:?}, \
         C2's first ink runs (first row, rows) of L's page {page_band:?} and R's first row \
         {r_band:?} {runs:?}, {downs} Downs; model {model:?}, points {points:?}, label model \
         {labels:?}, label points {label_points:?}"
    );

    // --- TS0 ---------------------------------------------------------------------------
    let (g0, ids) = require(read_g0, SMOKE, status, "TS0's G0", TL_CODES);
    assert_side_by_side(SMOKE, "TS0", &g0, &ids);
    points.assert_inside(SMOKE, extents);
    label_points.assert_inside(SMOKE, extents);

    // --- TS1 ---------------------------------------------------------------------------
    let c1 = require(ocr_c1, SMOKE, status, "TS1's C1", TL_CODES);
    assert!(
        c1.contains(TL_OCR_TRADITIONAL) && !c1.contains(TL_OCR_MANUSCRIPT),
        "{SMOKE}: TS1: before any choice, OCR of L's strip band {strip_band:?} reads {c1:?}; \
         want {TL_OCR_TRADITIONAL:?}, L's theme at launch, and no {TL_OCR_MANUSCRIPT:?}. The \
         crop is {}.",
        c1_band_png.display()
    );

    // --- TS2 ---------------------------------------------------------------------------
    let g1 = require(read_g1, SMOKE, status, "TS2's G1", TL_CODES);
    assert!(
        g1 == g0,
        "{SMOKE}: TS2: after a press on L's theme label at ({}, {}) dragged onto R's bottom zone \
         and released there, the layout reads {g1:?}, against {g0:?} before the press; want it \
         unchanged.",
        label_points.label_x,
        label_points.line_y
    );

    // --- TS3 ---------------------------------------------------------------------------
    let (windows, tabs, panes) = require(saved, SMOKE, status, "TS3's saved state", TL_CODES);
    assert!(
        (windows, tabs, panes.as_slice()) == (1, 1, &[Some(PreviewTheme::Manuscript), None][..]),
        "{SMOKE}: TS3: after Manuscript was chosen from L's menu, the quit saved {windows} \
         windows and {tabs} tabs, whose first tab's panes are, in depth-first order, {panes:?} \
         (a preview's theme, or None for any other pane); want one window of one tab whose panes \
         are L, a preview in Manuscript, then R, an editor. The state is {}.",
        state.display()
    );

    // --- TS4 ---------------------------------------------------------------------------
    let c2 = require(ocr_c2, SMOKE, status, "TS4's C2", TL_CODES);
    assert!(
        c2.contains(TL_OCR_MANUSCRIPT) && !c2.contains(TL_OCR_TRADITIONAL),
        "{SMOKE}: TS4: after Manuscript was chosen from L's menu, OCR of L's strip band \
         {strip_band:?} reads {c2:?}; want {TL_OCR_MANUSCRIPT:?} and no \
         {TL_OCR_TRADITIONAL:?}. The crop is {}.",
        c2_band_png.display()
    );

    // --- TS5 ---------------------------------------------------------------------------
    let (page_run, r_run) = require(runs, SMOKE, status, "TS5's C2", TL_CODES);
    let (Some((page_top, page_rows)), Some((r_top, r_rows))) = (page_run, r_run) else {
        panic!(
            "{SMOKE}: TS5: C2's first ink runs (first row, rows) are {page_run:?} over L's page \
             {page_band:?} and {r_run:?} over R's first row {r_band:?}; want a run in each. The \
             capture is {}.",
            out_png.display()
        );
    };
    let ratio = page_rows as f64 / r_rows as f64;
    assert!(
        ratio >= MANUSCRIPT_INK_FLOOR,
        "{SMOKE}: TS5: in Manuscript, the first ink run of L's page is {page_rows} rows from row \
         {page_top}, against {r_rows} rows from row {r_top} in R's first grid row: a ratio of \
         {ratio:.3}; want at least {MANUSCRIPT_INK_FLOOR}. The capture is {}.",
        out_png.display()
    );

    assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
}

// --- An edit-in-place pane's theme -----------------------------------------------------------

/// The Markdown buffer the edit-in-place scenarios edit in place. Its name carries no asserted
/// term.
pub(crate) const EIT_FILE: &str = "eitdoc.md";

/// The line the search starts on, the first of the three paragraphs that hold `quagga`.
const EIT_SEARCH_LINE: u32 = 123;

/// The unit of [`EIT_SEARCH_LINE`]'s paragraph, and its first row.
const EIT_SEARCH_UNIT: &str = "123-124";
const EIT_SEARCH_ROW: &str = "The quagga.";

/// The heading's unit, where the cursor starts, and its row.
const EIT_HEADING_UNIT: &str = "1-2";
const EIT_HEADING: &str = "# Theme probe";

/// What `/quagga` from [`EIT_SEARCH_LINE`] paints outside [`EIT_SEARCH_UNIT`], as (unit, text).
const EIT_PAINTED: [(&str, &str); 2] = [("125-126", "quagga"), ("127-127", "quagga")];

/// The characters GT1 types before `quagga` on [`EIT_SEARCH_LINE`], one at a time.
const EIT_TYPED: &str = "vwxyz";

/// Each theme's body face, which its sheet names first in the body's `font-family`.
const EIT_FACES: [(PreviewTheme, &str); 3] = [
    (PreviewTheme::Traditional, "Source Serif 4"),
    (PreviewTheme::Modern, "Source Sans 3"),
    (PreviewTheme::Manuscript, "iA Writer Mono S"),
];

/// Typed into the palette by GT2 to reach the Preview Theme: Manuscript row: a subsequence of its
/// title and of no other, which [`assert_palette_queries_are_unique`] checks before launch.
const EIT_PALETTE_QUERY: &str = "manuscript";

/// The start of the line GT3 writes to the cage log with the count of the app's web processes it
/// stops.
const EIT_PROCESSES_PREFIX: &str = "eit-web-processes:";

/// The text of [`EIT_FILE`], ending in a newline: a heading, sixty one-line filler paragraphs,
/// then three paragraphs that each hold `quagga` once, the first on [`EIT_SEARCH_LINE`], each
/// paragraph followed by a blank line but the last.
fn eit_body() -> String {
    let mut body = format!("{EIT_HEADING}\n\n");
    for k in 1..=60 {
        body.push_str(&format!("Filler paragraph {k:02}.\n\n"));
    }
    body.push_str(&format!("{EIT_SEARCH_ROW}\n\nA quagga.\n\nLast quagga.\n"));
    body
}

/// Panics as a premise of `smoke` unless [`eit_body`]'s units open with [`EIT_HEADING_UNIT`] and
/// end with [`EIT_SEARCH_UNIT`] and the two units of [`EIT_PAINTED`], and writes it into `cwd`.
fn write_eit_doc(smoke: &str, cwd: &Path) {
    let body = eit_body();
    let units: Vec<String> = unit_table(&body)
        .iter()
        .map(|unit| format!("{}-{}", unit.first_line, unit.last_line))
        .collect();
    let tail: Vec<&str> = units
        .iter()
        .rev()
        .take(3)
        .rev()
        .map(String::as_str)
        .collect();
    assert!(
        units.first().map(String::as_str) == Some(EIT_HEADING_UNIT)
            && tail == [EIT_SEARCH_UNIT, EIT_PAINTED[0].0, EIT_PAINTED[1].0],
        "{smoke}: premise: {EIT_FILE}'s units must open with {EIT_HEADING_UNIT} and end with the \
         units the assertions name; they open with {:?} and end with {tail:?}",
        units.first()
    );
    // The writer ends the file in a newline of its own; one more would be an empty last line.
    write_relaunch_fixtures(smoke, cwd, &[(EIT_FILE, body.trim_end_matches('\n'))]);
}

/// The page script of the reading `@LABEL@`, which answers as one JSON string whether the page
/// holds `window.__wolfThemeProbe`, `kept` or `gone`, the body's computed `fontFamily`, and the
/// registry of the `wolf-search` highlight, each range as its unit `F-L`, `?` when its start lies
/// in no tagged element, and its text, sorted. With `@SET@` true it sets the probe after reading
/// it. A navigation gives the page a new `window`, so a probe that is gone shows a full load.
const EIT_SCRIPT_TEMPLATE: &str = r#"(function () {
  var probe = window.__wolfThemeProbe === undefined ? 'gone' : 'kept';
  if (@SET@) { window.__wolfThemeProbe = 1; }
  var h = window.CSS && CSS.highlights ? CSS.highlights.get('wolf-search') : undefined;
  var unitOf = function (r) {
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
  var registry = h ? Array.from(h, function (r) { return [unitOf(r), textOf(r)]; }).sort() : [];
  return JSON.stringify({ label: '@LABEL@', target: null, reading: { probe: probe,
    face: getComputedStyle(document.body).fontFamily, registry: registry } });
})()"#;

/// One [`EIT_SCRIPT_TEMPLATE`] answer: the probe, `kept` or `gone`, the body's `fontFamily`, and
/// the registry as (unit, text) pairs.
#[derive(Debug)]
struct EitReading {
    probe: String,
    face: String,
    registry: Vec<(String, String)>,
}

impl EitReading {
    /// Parses an answer's raw JSON; `None` when it holds no such reading.
    fn parse(raw: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(raw).ok()?;
        let reading = &value["reading"];
        let string = |v: &Value| v.as_str().map(str::to_owned);
        let registry = reading["registry"]
            .as_array()?
            .iter()
            .map(|range| Some((string(&range[0])?, string(&range[1])?)))
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            probe: string(&reading["probe"])?,
            face: string(&reading["face"])?,
            registry,
        })
    }

    /// The themes whose body face the reading's `fontFamily` names.
    fn themes(&self) -> Vec<PreviewTheme> {
        EIT_FACES
            .iter()
            .filter(|(_, face)| self.face.contains(face))
            .map(|&(theme, _)| theme)
            .collect()
    }
}

/// [`EIT_PAINTED`] as owned pairs, for comparing with a registry.
fn eit_painted() -> Vec<(String, String)> {
    EIT_PAINTED
        .iter()
        .map(|&(unit, text)| (unit.to_owned(), text.to_owned()))
        .collect()
}

/// Writes one [`EIT_SCRIPT_TEMPLATE`] script under `runtime_dir` for each of `readings`, a label
/// and whether it sets the probe, named after `tag` and the label, and sets each on `cmd` as
/// `EIT_<label>`, with the environment the page-script action and the active-range log need.
fn eit_env(
    smoke: &str,
    tag: &str,
    cmd: &mut Command,
    runtime_dir: &Path,
    readings: &[(&str, bool)],
) {
    for &(label, set) in readings {
        let path = runtime_dir.join(format!("wolf_gnome_eit_{tag}_{label}.js"));
        let script = EIT_SCRIPT_TEMPLATE
            .replace("@LABEL@", label)
            .replace("@SET@", if set { "true" } else { "false" });
        std::fs::write(&path, script).unwrap_or_else(|e| {
            panic!(
                "{smoke}: failed to write the script {}: {e}",
                path.display()
            )
        });
        cmd.env(format!("EIT_{label}"), path);
    }
    cmd.env(ACTIVE_RANGE_LOG_ENV, "1")
        .env(SMOKE_PAGE_SCRIPT_ENV, "1")
        .env("SL_APP_ID", TM_APP_ID)
        .env("SL_APP_PATH", TM_APP_PATH)
        .env("SL_ACTION", SMOKE_PAGE_SCRIPT_ACTION)
        .env("SL_PREFIX", SL_SCRIPT_PREFIX)
        .env("SL_LOG", runtime_dir.join(CAGE_LOG_NAME))
        .env("EIT_DOC", EIT_FILE)
        .env("FR_PAGE_SETTLE", FR_PAGE_SETTLE);
}

/// Whether `status` is a code the edit-in-place scenarios' own legs exit with: [`TL_EXITS`]'
/// readbacks and `page_script`'s [`GK_PAGE_SCRIPT_EXIT`].
fn eit_leg_exit(status: ExitStatus) -> bool {
    status
        .code()
        .is_some_and(|code| TL_EXITS.contains(&code) || code == GK_PAGE_SCRIPT_EXIT)
}

/// The reading labelled `label` in `log`, which must have run in window `win`'s page. Panics as a
/// precondition otherwise, or when it holds no [`EitReading`].
fn eit_answer(smoke: &str, log: &SlLog, label: &str, win: i64, whose: &str) -> EitReading {
    let answer = log.answer(smoke, label);
    assert_eq!(
        answer.win, win,
        "{smoke}: premise: {label} must run in {whose}'s page, window {win}, the active pane's; \
         it ran in window {}",
        answer.win
    );
    EitReading::parse(&answer.raw).unwrap_or_else(|| {
        panic!(
            "{smoke}: precondition: {label} must answer its probe, face and registry; it \
             answered {}",
            answer.raw
        )
    })
}

/// The first Neovim window handle of readback `path`.
fn eit_win(path: &Path, smoke: &str) -> i64 {
    read_ints(path, 1, smoke)[0]
}

/// Window `win`'s last active-range line before marker `k` and after marker `k - 1`, described,
/// `none` when there is none.
fn eit_last(log: &SlLog, win: i64, k: usize) -> (Option<&FrLine>, String) {
    let line = log.fr.segment(win, k).into_iter().last();
    let text = line.map_or_else(|| "none".to_owned(), FrLine::text);
    (line, text)
}

/// What GT1's exit codes mean, for failure messages.
const EIT_A_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line. 29: Neovim did not answer readback G0, after the split and the probe \
     clicks, or GB, after Edit in Place. 30: Neovim did not answer readback G1, after the label's \
     press, its drag and the two Escapes, or W, after Manuscript was chosen.";

/// GT1's readings, in order, and whether each sets the probe.
const EIT_A_READINGS: [(&str, bool); 5] = [
    ("R1", true),
    ("R2", true),
    ("R3", false),
    ("R4", false),
    ("R5", false),
];

/// The markers [`EIT_A_BODY`] writes to stderr, in order; each splits the cage log.
const EIT_A_MARKERS: [&str; 10] = [
    "EIT_A_M1_SEARCHED",
    "EIT_A_M2_MANUSCRIPT",
    "EIT_A_T1",
    "EIT_A_T2",
    "EIT_A_T3",
    "EIT_A_T4",
    "EIT_A_T5",
    "EIT_A_M3_TYPED",
    "EIT_A_M4_PREVIEW",
    "EIT_A_M5_EDIT_IN_PLACE",
];

/// Body of [`an_edit_in_place_panes_label_loads_its_page_in_the_chosen_theme_under_cage`],
/// appended to [`POINTER_PREAMBLE`], [`PD_HELPERS`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and
/// [`SL_HELPERS`].
///
/// It opens [`EIT_FILE`], splits it into L and R with `pd_split` and clicks L; G0. It runs
/// `:WolfEditInPlace` on L; GB, C1. The label's press is dragged onto R's bottom zone and two
/// Escapes close the menu; G1. The cursor goes to [`EIT_SEARCH_LINE`] and `/quagga` is searched;
/// R1, M1. The chevron's click and `TL_DOWNS` Downs and Return choose Manuscript; W, R2, M2. `i`,
/// then each of [`EIT_TYPED`] after a settle, a marker after each; Escape, R3, M3. `:WolfPreview`,
/// R4, M4; `:WolfEditInPlace`, R5, M5. `:WolfEdit`, C3, and `:WolfEditInPlace`, C4.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15 and 40
///
/// | code | readback | meaning |
/// | --- | --- | --- |
/// | `16` | a reading | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
/// | `29` | G0, GB | Neovim did not answer after the split and the probe clicks, or Edit in Place |
/// | `30` | G1, W | Neovim did not answer after the label's press, or after Manuscript's load |
const EIT_A_BODY: &str = r#"
# The menu's popup, before its first key.
MENU_SETTLE=1.0
# The page's full load in the chosen theme; see THEME_SETTLE in extras.rs.
THEME_SETTLE=4.0

if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome theme smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $EIT_DOC"
pd_split
click_at "$L_X" "$PROBE_Y"
pd_layout "$G0" 29 ' %d %d' ', g:pdl, g:pdr'
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
pd_layout "$GB" 29
grim "$C1_PNG"

# --- the label pressed, then dragged onto R's bottom zone -----------------------------------
hstep motion "$TL_LABEL_X" "$TL_LINE_Y"
hstep press "$BTN_LEFT"
hstep motion "$TL_START_X" "$TL_LINE_Y"
hstep motion "$R_X" "$BOTTOM_Y"
hstep release "$BTN_LEFT"
sleep "$MOVE_SETTLE"
wtype -k Escape
sleep "$SETTLE"
wtype -k Escape
sleep "$SETTLE"
pd_layout "$G1" 30

# --- the search below the first screen, in Traditional --------------------------------------
nvim_ex "call cursor($EIT_LINE, 1)"
sleep "$MOVE_SETTLE"
wtype -- /quagga
wtype -k Return
sleep "$MOVE_SETTLE"
page_script "$EIT_R1"
echo EIT_A_M1_SEARCHED >&2

# --- the chevron clicked, and Manuscript chosen from its menu by key ------------------------
hstep motion "$TL_CHEVRON_X" "$TL_LINE_Y"
hstep press "$BTN_LEFT"
hstep release "$BTN_LEFT"
sleep "$MENU_SETTLE"
downs=0
while [ "$downs" -lt "$TL_DOWNS" ]; do
    wtype -k Down
    sleep "$SETTLE"
    downs=$((downs + 1))
done
wtype -k Return
sleep "$THEME_SETTLE"
read_back "$EIT_W" "[winwidth(g:pdl), winheight(g:pdl)]" 30
page_script "$EIT_R2"
echo EIT_A_M2_MANUSCRIPT >&2

# --- typing, one character at a time -----------------------------------------------------
wtype -- i
sleep "$MOVE_SETTLE"
n=0
for c in $(echo "$EIT_TYPED" | sed 's/./& /g'); do
    n=$((n + 1))
    wtype -- "$c"
    sleep "$EDIT_SETTLE"
    echo "EIT_A_T$n" >&2
done
wtype -k Escape
sleep "$MOVE_SETTLE"
page_script "$EIT_R3"
echo EIT_A_M3_TYPED >&2

# --- a preview and back ------------------------------------------------------------------
nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
page_script "$EIT_R4"
echo EIT_A_M4_PREVIEW >&2
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
page_script "$EIT_R5"
echo EIT_A_M5_EDIT_IN_PLACE >&2

# --- plain, then in place again -----------------------------------------------------------
nvim_ex "WolfEdit"
sleep "$FR_PAGE_SETTLE"
grim "$C3_PNG"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
grim "$OUT_PNG"

hsend quit
exit 0
"#;

/// GT1: **an edit-in-place pane's title strip names its theme, a press on that name starts no
/// pane drag, and the theme chosen from the menu its chevron opens loads the page in full in that
/// theme, after which the page stands as after any full load; typing then takes no full load, the
/// pane keeps its theme as a preview and back, and the label goes while the pane is plain**
/// (`specs/preview.md#edit-in-place-pages`, `specs/preview.md#loading-a-page`,
/// `specs/edit-in-place.md#presenting-frames`, `specs/edit-in-place.md#the-panes-grid`,
/// `specs/page-search.md#search-matches`).
///
/// ## The scenario
///
/// One launch through [`pointer_command`], with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`EIT_A_BODY`] walks L, which edits in place on [`EIT_FILE`]
/// beside R, a plain editor of it, through TS's label legs and then the theme's load, the page
/// answering [`EIT_A_READINGS`] in turn and [`EIT_A_MARKERS`] splitting the cage log. G0, GB and
/// G1 read the layout as TS's do, G0 before Edit in Place and GB after it, since the grid of a pane
/// that shows its page is in the page's cells. W reads `[winwidth(g:pdl), winheight(g:pdl)]`.
/// "The last line before M" is L's last active-range line between the marker before M and M. C1,
/// C3 and C4 are read by OCR of L's strip band, as TS reads it.
///
/// ## Assertions
///
/// Preconditions panic first, and so does EA2, since every later point is on L's strip where G0
/// modelled it. The other assertions are each evaluated and collected, and the test fails at the
/// end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; G0 holds two distinct windows side by side; every point is inside the extents; the markers are in order; each reading has one answer from L's window | precondition |
/// | — | R1's face is Traditional's and its registry [`EIT_PAINTED`]; the last line before M1 presents [`EIT_SEARCH_UNIT`], in a cell whose height differs from the editor's | premise |
/// | EA1 | C1: L's strip band reads Traditional's name, and not Manuscript's | behaviour |
/// | EA2 | G1 equals GB: the press on the label, dragged onto R's bottom zone, moved no pane | behaviour |
/// | EA3 | R2's probe is gone and its face is Manuscript's alone | behaviour |
/// | EA4 | the last line before M2 answers the editor's cell height | behaviour |
/// | EA5 | W is the last line before M2's `[cell.columns, cell.rows]` | behaviour |
/// | EA6 | the last line before M2 presents [`EIT_SEARCH_UNIT`] with its rows | behaviour |
/// | EA7 | R2's registry is [`EIT_PAINTED`] | behaviour |
/// | EA8 | the last line before M2 has the slot's first row, the cursor's, inside the viewport | behaviour |
/// | EA9 | the last line before each typed character's marker presents the row holding it | behaviour |
/// | EA10 | R3's probe is kept: the typing took no full load | behaviour |
/// | EA11 | R4's face, the preview's, is Manuscript's alone | behaviour |
/// | EA12 | R5's face is Manuscript's alone, and a line between M4 and M5 is a present | behaviour |
/// | EA13 | C3: once L is plain, its strip band reads no Manuscript | behaviour |
/// | EA14 | C4: once L is in place again, its strip band reads Manuscript | behaviour |
///
/// ## Premises
///
/// TS's premises about the menu's keys and the label's drag hold here: the menu and the strip are
/// the preview's. So EA2 shows that the label's press moved no pane, and not that it armed no
/// drag: on code that also handed each press on the label or its chevron to the strip's drag, G1
/// equalled GB and the run exited 30 at W.
///
/// The editor's cell height is [`cell_metrics_for_smoke`]'s, which a Manuscript page takes on its
/// root, and Traditional's is `base.css`'s 24 px `--wolf-baseline`, which the premise row checks
/// differs from it.
#[test]
fn an_edit_in_place_panes_label_loads_its_page_in_the_chosen_theme_under_cage() {
    const SMOKE: &str =
        "an_edit_in_place_panes_label_loads_its_page_in_the_chosen_theme_under_cage";

    let themes = wolf_core::PaneLayout::default().themes();
    let Some(downs) = themes.iter().position(|&t| t == PreviewTheme::Manuscript) else {
        panic!("{SMOKE}: premise: core's themes {themes:?} must list Manuscript");
    };
    let cell_h = cell_metrics_for_smoke().cell_h;
    let model = DragModel::at_launch();
    model.assert_zones(SMOKE);
    let points = Points::of(&model);
    let labels = LabelModel::at_launch(&model, SMOKE);
    let label_points = LabelPoints::of(&labels);
    let strip_band = labels.strip_band();

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_eit_doc(SMOKE, &cwd);
    let g0_path = runtime_dir.join("wolf_gnome_eit_a_g0.txt");
    let gb_path = runtime_dir.join("wolf_gnome_eit_a_gb.txt");
    let g1_path = runtime_dir.join("wolf_gnome_eit_a_g1.txt");
    let w_path = runtime_dir.join("wolf_gnome_eit_a_w.txt");
    let c1_png = runtime_dir.join("wolf_gnome_eit_a_c1.png");
    let c3_png = runtime_dir.join("wolf_gnome_eit_a_c3.png");
    let out_png = runtime_dir.join("wolf_gnome_eit_a_c4.png");
    for path in [
        &g0_path, &gb_path, &g1_path, &w_path, &c1_png, &c3_png, &out_png,
    ] {
        clear_evidence(path, SMOKE);
    }

    let body = format!("{PD_HELPERS}\n{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{EIT_A_BODY}");
    let mut cmd = pointer_command(&body, &cwd, &runtime_dir, &out_png);
    points.env(&mut cmd);
    label_points.env(&mut cmd);
    eit_env(SMOKE, "a", &mut cmd, &runtime_dir, &EIT_A_READINGS);
    cmd.env("TL_DOWNS", downs.to_string())
        .env("EIT_LINE", EIT_SEARCH_LINE.to_string())
        .env("EIT_TYPED", EIT_TYPED)
        .env("G0", &g0_path)
        .env("GB", &gb_path)
        .env("G1", &g1_path)
        .env("EIT_W", &w_path)
        .env("C1_PNG", &c1_png)
        .env("C3_PNG", &c3_png);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place theme label scenario");
    if !eit_leg_exit(status) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }
    let extents = read_output_extents(&cwd, SMOKE);

    // --- Preconditions, then the label's legs ---------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[
            &g0_path, &gb_path, &g1_path, &w_path, &c1_png, &c3_png, &out_png,
        ],
        codes: EIT_A_CODES,
    };
    evidence.require(&[&g0_path, &gb_path, &g1_path, &c1_png], "EA1 and EA2");
    let (g0, ids) = require(
        read_layout(&g0_path, 2, SMOKE),
        SMOKE,
        status,
        "G0",
        EIT_A_CODES,
    );
    assert_side_by_side(SMOKE, "G0", &g0, &ids);
    points.assert_inside(SMOKE, extents);
    label_points.assert_inside(SMOKE, extents);
    let l_win = ids[0];
    let gb = require(
        read_layout(&gb_path, 0, SMOKE),
        SMOKE,
        status,
        "GB",
        EIT_A_CODES,
    )
    .0;
    let g1 = require(
        read_layout(&g1_path, 0, SMOKE),
        SMOKE,
        status,
        "G1",
        EIT_A_CODES,
    )
    .0;
    let ocr = |png: &Path, name: &str| {
        let band_png = runtime_dir.join(format!("wolf_gnome_eit_a_{name}_strip.png"));
        (
            ocr_band_to_lowercase(png, strip_band, &band_png, SMOKE),
            band_png,
        )
    };
    let (c1, c1_band) = ocr(&c1_png, "c1");
    println!(
        "{SMOKE} readings: G0 {g0:?}, GB {gb:?}, G1 {g1:?}, L's strip band {strip_band:?} reads \
         C1 {c1:?}; the editor's cell height {cell_h}"
    );
    let mut failures = Vec::new();
    pt_check(
        &mut failures,
        "EA1",
        c1.contains(TL_OCR_TRADITIONAL) && !c1.contains(TL_OCR_MANUSCRIPT),
        || {
            format!(
                "before any choice, OCR of L's strip band {strip_band:?} reads {c1:?}; want \
                 {TL_OCR_TRADITIONAL:?}, L's theme, and no {TL_OCR_MANUSCRIPT:?}. No theme name \
                 means the strip of a pane that edits in place draws no label. The crop is {}.",
                c1_band.display()
            )
        },
    );
    // Every later point is on L's strip at the place G0 modelled, so a moved pane ends the run.
    assert!(
        g1 == gb,
        "{SMOKE}: EA2: after a press on L's theme label dragged onto R's bottom zone and released \
         there, the layout reads {g1:?}, against {gb:?} before the press; want it unchanged. \
         Failed before it: {failures:?}"
    );

    // --- The theme's legs, collected ------------------------------------------------------
    evidence.require(
        &[
            &g0_path, &gb_path, &g1_path, &w_path, &c1_png, &c3_png, &out_png,
        ],
        "EA3 to EA14",
    );
    let grid = read_ints(&w_path, 2, SMOKE);
    let (c3, c3_band) = ocr(&c3_png, "c3");
    let (c4, c4_band) = ocr(&out_png, "c4");
    let log = SlLog::read(SMOKE, &runtime_dir, &EIT_A_MARKERS);
    log.print(SMOKE);
    let [r1, r2, r3, r4, r5] =
        EIT_A_READINGS.map(|(label, _)| eit_answer(SMOKE, &log, label, l_win, "L"));
    println!(
        "{SMOKE} readings: W {grid:?}, C3 {c3:?}, C4 {c4:?}; R1 {r1:?}; R2 {r2:?}; R3 {r3:?}; R4 \
         {r4:?}; R5 {r5:?}"
    );
    let (searched, searched_text) = eit_last(&log, l_win, 1);
    let traditional_h = searched.and_then(|line| line.cell("height"));
    pt_check(
        &mut failures,
        "premise",
        r1.themes() == [PreviewTheme::Traditional]
            && r1.registry == eit_painted()
            && searched.is_some_and(|line| line.presents(EIT_SEARCH_UNIT, &[EIT_SEARCH_ROW, ""]))
            && traditional_h.is_some_and(|h| !near(h, cell_h)),
        || {
            format!(
                "premise: before the theme's choice R1 must read Traditional's face and the \
                 registry {EIT_PAINTED:?}, and the last line before M1 present {EIT_SEARCH_UNIT} \
                 in a cell whose height differs from the editor's {cell_h} px, or Manuscript's \
                 cell cannot be told from Traditional's; R1 is {r1:?}, the line {searched_text}"
            )
        },
    );
    pt_check(
        &mut failures,
        "EA3",
        r2.probe == "gone" && r2.themes() == [PreviewTheme::Manuscript],
        || {
            format!(
                "after Manuscript was chosen from L's menu, R2 must find the probe gone, a new \
                 document, and the body in Manuscript's face alone; R2 is {r2:?}, whose face \
                 names {:?}. Traditional's face means the page ignored its pane's theme",
                r2.themes()
            )
        },
    );
    let (manuscript, manuscript_text) = eit_last(&log, l_win, 2);
    pt_check(
        &mut failures,
        "EA4",
        manuscript
            .and_then(|line| line.cell("height"))
            .is_some_and(|h| near(h, cell_h)),
        || {
            format!(
                "in Manuscript the page's cell must be the editor's, {cell_h} px tall, where \
                 Traditional's was {traditional_h:?}; the last line before M2 is \
                 {manuscript_text}"
            )
        },
    );
    pt_check(
        &mut failures,
        "EA5",
        manuscript
            .and_then(FrLine::grid)
            .is_some_and(|page| page.as_slice() == grid.as_slice()),
        || {
            format!(
                "in Manuscript Neovim's [winwidth, winheight] for L, {grid:?}, must be the page's \
                 [cell.columns, cell.rows]; the last line before M2 is {manuscript_text}"
            )
        },
    );
    pt_check(
        &mut failures,
        "EA6",
        manuscript.is_some_and(|line| line.presents(EIT_SEARCH_UNIT, &[EIT_SEARCH_ROW, ""])),
        || {
            format!(
                "after the full load in Manuscript the page must present {EIT_SEARCH_UNIT} with \
                 its rows in a slot of their height; the last line before M2 is \
                 {manuscript_text}"
            )
        },
    );
    pt_check(&mut failures, "EA7", r2.registry == eit_painted(), || {
        format!(
            "after the full load in Manuscript the page must paint the matches outside \
             {EIT_SEARCH_UNIT} again, {EIT_PAINTED:?}; R2's registry is {:?}",
            r2.registry
        )
    });
    let in_view = manuscript.and_then(|line| {
        let top = line.slot("top")? - line.number("scroll")?;
        let bottom = top + line.cell("height")?;
        Some((top, bottom, line.number("viewport")?))
    });
    pt_check(
        &mut failures,
        "EA8",
        in_view.is_some_and(|(top, bottom, viewport)| {
            top >= -FR_TOLERANCE_PX && bottom <= viewport + FR_TOLERANCE_PX
        }),
        || {
            format!(
                "after the full load in Manuscript the cursor's row, the slot's first, must lie \
                 in the viewport; (its top, its bottom, the viewport's height) is {in_view:?} and \
                 the last line before M2 {manuscript_text}"
            )
        },
    );
    for k in 1..=EIT_TYPED.len() {
        let row = format!("The {}{}", &EIT_TYPED[..k], &EIT_SEARCH_ROW[4..]);
        let (typed, typed_text) = eit_last(&log, l_win, 2 + k);
        pt_check(
            &mut failures,
            "EA9",
            typed.is_some_and(|line| line.presents(EIT_SEARCH_UNIT, &[row.as_str(), ""])),
            || {
                format!(
                    "in Manuscript, character {k} typed must be presented in the slot's row as \
                     {row:?}; the last line before its marker is {typed_text}"
                )
            },
        );
    }
    pt_check(&mut failures, "EA10", r3.probe == "kept", || {
        format!(
            "typing in Manuscript must take no full load of the page, so R3 keeps the probe R2 \
             set; R3 is {r3:?}"
        )
    });
    pt_check(
        &mut failures,
        "EA11",
        r4.themes() == [PreviewTheme::Manuscript],
        || {
            format!(
                "as a preview, L's page must stay in its pane's theme, Manuscript; R4 is {r4:?}, \
                 whose face names {:?}",
                r4.themes()
            )
        },
    );
    let presents_back = log
        .fr
        .segment(l_win, 10)
        .iter()
        .any(|line| line.call.ends_with("present") && line.slot("height").is_some());
    pt_check(
        &mut failures,
        "EA12",
        r5.themes() == [PreviewTheme::Manuscript] && presents_back,
        || {
            format!(
                "back in place, L's page must stay in Manuscript and be presented a frame; R5 is \
                 {r5:?}, whose face names {:?}, and a present between M4 and M5 is \
                 {presents_back}",
                r5.themes()
            )
        },
    );
    pt_check(
        &mut failures,
        "EA13",
        !c3.contains(TL_OCR_MANUSCRIPT),
        || {
            format!(
                "once L is plain, OCR of its strip band {strip_band:?} reads {c3:?}; want no \
             {TL_OCR_MANUSCRIPT:?}, since the label shows only while the pane shows a page. The \
             crop is {}.",
                c3_band.display()
            )
        },
    );
    pt_check(
        &mut failures,
        "EA14",
        c4.contains(TL_OCR_MANUSCRIPT),
        || {
            format!(
            "once L is in place again, OCR of its strip band {strip_band:?} reads {c4:?}; want \
             {TL_OCR_MANUSCRIPT:?}, L's theme. The crop is {}.",
            c4_band.display()
        )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        log.fr.path.display(),
        failures.join("\n")
    );
}

/// GT2's readback of P's window, under the cage's runtime directory. Its path is typed into the
/// command line.
pub(crate) const EIT_B_P_NAME: &str = "wolf_gnome_eit_b_p.txt";

/// GT2's readback of Q's window, as [`EIT_B_P_NAME`] is.
pub(crate) const EIT_B_Q_NAME: &str = "wolf_gnome_eit_b_q.txt";

/// What GT2's exit codes mean, for failure messages.
const EIT_B_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line. 29: Neovim did not answer readback P, after Edit in Place. 30: Neovim \
     did not answer readback Q, after the split.";

/// GT2's readings, in order, and whether each sets the probe.
const EIT_B_READINGS: [(&str, bool); 7] = [
    ("R1", true),
    ("R2", false),
    ("R3", false),
    ("R4", false),
    ("R5", true),
    ("R6", false),
    ("R7", false),
];

/// The markers [`EIT_B_BODY`] writes to stderr, in order; each splits the cage log.
const EIT_B_MARKERS: [&str; 7] = [
    "EIT_B_M1_LOADED",
    "EIT_B_M2_MODERN",
    "EIT_B_M3_PALETTE",
    "EIT_B_M4_SPLIT",
    "EIT_B_M5_P",
    "EIT_B_M6_Q_MODERN",
    "EIT_B_M7_P_AGAIN",
];

/// Body of [`a_new_pane_takes_the_stored_default_and_a_command_sets_one_pane_under_cage`],
/// appended to [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// It opens [`EIT_FILE`] in the lone pane P and runs `:WolfEditInPlace`; P, R1, M1. It types
/// `:WolfPreviewThemeModern`; R2, M2, C1. It runs Preview Theme: Manuscript from the palette,
/// queried as [`EIT_PALETTE_QUERY`]; R3, M3. `<C-w>v` makes Q; Q, R4, M4. `<C-w>w` goes to P;
/// R5, M5. `<C-w>w` goes back to Q and `:WolfPreviewThemeModern` is typed there; R6, M6.
/// `<C-w>w` goes to P; R7, M7.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | readback | meaning |
/// | --- | --- | --- |
/// | `16` | a reading | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
/// | `29` | P | Neovim did not answer after Edit in Place |
/// | `30` | Q | Neovim did not answer after the split |
const EIT_B_BODY: &str = r#"
# The page's full load in the chosen theme; see THEME_SETTLE in extras.rs.
THEME_SETTLE=4.0

if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome theme smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $EIT_DOC"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
read_back "$EIT_P" "[win_getid()]" 29
page_script "$EIT_R1"
echo EIT_B_M1_LOADED >&2

nvim_ex "WolfPreviewThemeModern"
sleep "$THEME_SETTLE"
page_script "$EIT_R2"
echo EIT_B_M2_MODERN >&2
grim "$C1_PNG"

wtype -M ctrl -M shift -k p -m shift -m ctrl
sleep "$SETTLE"
wtype -- "$EIT_QUERY"
sleep "$SETTLE"
wtype -k Return
sleep "$THEME_SETTLE"
page_script "$EIT_R3"
echo EIT_B_M3_PALETTE >&2

chord_w v
sleep "$FR_PAGE_SETTLE"
read_back "$EIT_Q" "[win_getid()]" 30
page_script "$EIT_R4"
echo EIT_B_M4_SPLIT >&2

chord_w w
sleep "$MOVE_SETTLE"
page_script "$EIT_R5"
echo EIT_B_M5_P >&2

chord_w w
sleep "$MOVE_SETTLE"
nvim_ex "WolfPreviewThemeModern"
sleep "$THEME_SETTLE"
page_script "$EIT_R6"
echo EIT_B_M6_Q_MODERN >&2

chord_w w
sleep "$MOVE_SETTLE"
page_script "$EIT_R7"
echo EIT_B_M7_P_AGAIN >&2

hsend quit
exit 0
"#;

/// GT2: **a Preview Theme command, typed or run from the palette, loads the page of the active
/// pane that edits in place in that theme and makes it the default, which a new pane that never
/// showed a page takes for its first; and a command on one pane leaves the other's page alone**
/// (`specs/pane-model.md#preview-themes`, `specs/preview.md#loading-a-page`).
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`EIT_B_BODY`] walks P, which edits in place on [`EIT_FILE`],
/// and Q, the split `<C-w>v` makes of it, the page answering [`EIT_B_READINGS`] in turn. P and Q
/// read `[win_getid()]`. C1 is read by OCR of the strip band across the lone pane.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; P and Q each name a window, and they differ; the markers are in order; R1, R2, R3, R5 and R7 answer from P's window and R4 and R6 from Q's | precondition |
/// | — | R1's face is Traditional's alone | premise |
/// | EB1 | R2's probe is gone and its face is Modern's alone | behaviour |
/// | EB2 | C1: the strip band reads Modern's name, and not Traditional's | behaviour |
/// | EB3 | R3's face is Manuscript's alone | behaviour |
/// | EB4 | R4's face, Q's first page's, is Manuscript's alone | behaviour |
/// | EB5 | R6's face, Q's after its command, is Modern's alone | behaviour |
/// | EB6 | R7's probe, which R5 set, is kept and its face is Manuscript's alone | behaviour |
///
/// ## Premises
///
/// - A split of a pane that edits in place edits in place on the same file, as core's IT2 in
///   `crates/wolf-core/tests/in_place_theme.rs` asserts, so Q shows a page.
/// - The window `<C-w>v` makes is the current one, and the page-script action runs in the active
///   pane's page, so R4 reads Q's page; the precondition row checks every answer's window.
/// - [`EIT_PALETTE_QUERY`] is a subsequence of Preview Theme: Manuscript's title and of no other,
///   which [`assert_palette_queries_are_unique`] checks before launch, so Return runs that command.
#[test]
fn a_new_pane_takes_the_stored_default_and_a_command_sets_one_pane_under_cage() {
    const SMOKE: &str =
        "a_new_pane_takes_the_stored_default_and_a_command_sets_one_pane_under_cage";

    assert_palette_queries_are_unique(SMOKE, &[(EIT_PALETTE_QUERY, "preview_theme_manuscript")]);

    let model = DragModel::at_launch();
    let output_w = exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED");
    let what = "the lone pane's strip band";
    let strip_band = SampleRect {
        x0: pixel_index(model.x0, what),
        x1: pixel_index(output_w, what),
        y0: pixel_index(model.y0, what),
        y1: pixel_index(model.y0 + model.strip_h, what),
    };

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_eit_doc(SMOKE, &cwd);
    let p_path = runtime_dir.join(EIT_B_P_NAME);
    let q_path = runtime_dir.join(EIT_B_Q_NAME);
    let c1_png = runtime_dir.join("wolf_gnome_eit_b_c1.png");
    let c1_band = runtime_dir.join("wolf_gnome_eit_b_c1_strip.png");
    let out_png = runtime_dir.join("wolf_gnome_eit_b_unused.png");
    for path in [&p_path, &q_path, &c1_png] {
        clear_evidence(path, SMOKE);
    }

    let body = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{EIT_B_BODY}");
    let mut cmd = pointer_command(&body, &cwd, &runtime_dir, &out_png);
    eit_env(SMOKE, "b", &mut cmd, &runtime_dir, &EIT_B_READINGS);
    cmd.env("EIT_P", &p_path)
        .env("EIT_Q", &q_path)
        .env("EIT_QUERY", EIT_PALETTE_QUERY)
        .env("C1_PNG", &c1_png);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place theme command scenario");
    if !eit_leg_exit(status) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&p_path, &q_path, &c1_png],
        codes: EIT_B_CODES,
    };
    evidence.require(&[&p_path, &q_path, &c1_png], "every leg");
    let (p_win, q_win) = (eit_win(&p_path, SMOKE), eit_win(&q_path, SMOKE));
    assert_ne!(
        p_win, q_win,
        "{SMOKE}: precondition: <C-w>v must make a window other than P's"
    );
    let log = SlLog::read(SMOKE, &runtime_dir, &EIT_B_MARKERS);
    log.print(SMOKE);
    let whose = |label: &str| {
        if matches!(label, "R4" | "R6") {
            (q_win, "Q")
        } else {
            (p_win, "P")
        }
    };
    let [r1, r2, r3, r4, r5, r6, r7] = EIT_B_READINGS.map(|(label, _)| {
        let (win, name) = whose(label);
        eit_answer(SMOKE, &log, label, win, name)
    });
    let c1 = ocr_band_to_lowercase(&c1_png, strip_band, &c1_band, SMOKE);
    println!(
        "{SMOKE} readings: P {p_win}, Q {q_win}; R1 {r1:?}; R2 {r2:?}; R3 {r3:?}; R4 {r4:?}; R5 \
         {r5:?}; R6 {r6:?}; R7 {r7:?}; the strip band {strip_band:?} reads C1 {c1:?}"
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    pt_check(
        &mut failures,
        "premise",
        r1.themes() == [PreviewTheme::Traditional],
        || {
            format!(
                "premise: P's first page must be in Traditional, the stored default of a fresh \
                 state directory; R1 is {r1:?}, whose face names {:?}",
                r1.themes()
            )
        },
    );
    pt_check(
        &mut failures,
        "EB1",
        r2.probe == "gone" && r2.themes() == [PreviewTheme::Modern],
        || {
            format!(
                ":WolfPreviewThemeModern on P must load its page in full in Modern: R2 must find \
                 the probe R1 set gone and the body in Modern's face alone; R2 is {r2:?}, whose \
                 face names {:?}",
                r2.themes()
            )
        },
    );
    pt_check(
        &mut failures,
        "EB2",
        c1.contains(TL_OCR_MODERN) && !c1.contains(TL_OCR_TRADITIONAL),
        || {
            format!(
                "after :WolfPreviewThemeModern, OCR of P's strip band {strip_band:?} reads \
                 {c1:?}; want {TL_OCR_MODERN:?}, P's theme, and no {TL_OCR_TRADITIONAL:?}. The \
                 crop is {}.",
                c1_band.display()
            )
        },
    );
    for (id, reading, theme, what) in [
        (
            "EB3",
            &r3,
            PreviewTheme::Manuscript,
            "Preview Theme: Manuscript from the palette must load P's page in Manuscript",
        ),
        (
            "EB4",
            &r4,
            PreviewTheme::Manuscript,
            "Q, which never showed a page, must load its first in the stored default, \
             Manuscript",
        ),
        (
            "EB5",
            &r6,
            PreviewTheme::Modern,
            ":WolfPreviewThemeModern on Q must load Q's page in Modern",
        ),
    ] {
        pt_check(&mut failures, id, reading.themes() == [theme], || {
            format!(
                "{what}; the reading is {reading:?}, whose face names {:?}",
                reading.themes()
            )
        });
    }
    pt_check(
        &mut failures,
        "EB6",
        r7.probe == "kept" && r7.themes() == [PreviewTheme::Manuscript],
        || {
            format!(
                "a command on Q must leave P's page alone: R7 must keep the probe R5 set, in \
                 Manuscript's face alone; R7 is {r7:?}, whose face names {:?}. A probe gone means \
                 P's page took a full load",
                r7.themes()
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        log.fr.path.display(),
        failures.join("\n")
    );
}

/// What GT3's exit codes mean, for failure messages.
const EIT_C_CODES: &str = "Exit 16: a page script did not run: gdbus is not on PATH, its \
     org.gtk.Actions.Activate of the page-script action exited non-zero, or the app logged no \
     further answer line. 29: Neovim did not answer readback P, after Edit in Place. 30: `pkill \
     -STOP -P $app_pid -f WebKitWebProcess` matched no process of the app.";

/// GT3's readings, in order, and whether each sets the probe.
const EIT_C_READINGS: [(&str, bool); 1] = [("R1", false)];

/// The markers [`EIT_C_BODY`] writes to stderr, in order; each splits the cage log.
const EIT_C_MARKERS: [&str; 3] = ["EIT_C_M1_KILLED", "EIT_C_M2_TYPED", "EIT_C_M3_READ"];

/// Body of [`a_theme_load_whose_web_process_ends_presents_on_the_next_page_under_cage`],
/// appended to [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`SL_HELPERS`].
///
/// It opens [`EIT_FILE`] in the lone pane and runs `:WolfEditInPlace`; P. It writes the count of
/// the app's web processes as an [`EIT_PROCESSES_PREFIX`] line, stops them, types
/// `:WolfPreviewThemeModern`, kills them; M1. It appends `Q` to the heading and leaves insert mode;
/// M2, R1, M3.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | readback | meaning |
/// | --- | --- | --- |
/// | `16` | R1 | a page script did not run, as [`SL_HELPERS`]' `page_script` exits |
/// | `29` | P | Neovim did not answer after Edit in Place |
/// | `30` | — | `pkill -STOP` matched no web process of the app |
const EIT_C_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome theme smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 16
fi

nvim_ex "e $EIT_DOC"
nvim_ex "WolfEditInPlace"
sleep "$FR_PAGE_SETTLE"
read_back "$EIT_P" "[win_getid()]" 29

echo "$EIT_PROCESSES $(pgrep -c -P "$app_pid" -f WebKitWebProcess)" >&2
pkill -STOP -P "$app_pid" -f WebKitWebProcess || exit 30
nvim_ex "WolfPreviewThemeModern"
pkill -KILL -P "$app_pid" -f WebKitWebProcess
echo EIT_C_M1_KILLED >&2
sleep "$SETTLE"

wtype -- A
wtype -- Q
sleep "$EDIT_SETTLE"
wtype -k Escape
sleep "$FR_PAGE_SETTLE"
echo EIT_C_M2_TYPED >&2
page_script "$EIT_R1"
echo EIT_C_M3_READ >&2

hsend quit
exit 0
"#;

/// GT3: **a theme change's full load of an edit-in-place page, whose web process ends while it
/// is in flight, is followed by a load in that theme that a frame is presented to**
/// (`specs/edit-in-place.md#presenting-frames`).
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`] set. [`EIT_C_BODY`] stops the app's web processes, so the full load
/// `:WolfPreviewThemeModern` hands the page's view neither starts nor finishes, then kills them
/// with that load in flight, and types a character into the heading. P reads `[win_getid()]`.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; P names a window; the markers are in order | precondition |
/// | EC1 | a line between M1 and M2 presents [`EIT_HEADING_UNIT`] with the typed `Q` in its row | behaviour |
/// | EC2 | R1 answers from P's window, and its face is Modern's alone | behaviour |
///
/// ## Premises
///
/// - The page's web process is a child of the app, which `pkill -P` reaches, as
///   `edit_in_place_menu` measured; `pkill -STOP` exits 30 when it reaches none, and the
///   [`EIT_PROCESSES_PREFIX`] line, which the readings print, counts them.
/// - A stopped web process holds a load handed to it in flight, unstarted.
/// - The end of a pane's web process with no full load in flight to it is followed by a new one
///   at the next pass, so EC1 tells a load left in flight, which presents nothing again, from one
///   the end ended.
#[test]
fn a_theme_load_whose_web_process_ends_presents_on_the_next_page_under_cage() {
    const SMOKE: &str = "a_theme_load_whose_web_process_ends_presents_on_the_next_page_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_eit_doc(SMOKE, &cwd);
    let p_path = runtime_dir.join("wolf_gnome_eit_c_p.txt");
    let out_png = runtime_dir.join("wolf_gnome_eit_c_unused.png");
    clear_evidence(&p_path, SMOKE);

    let body = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{SL_HELPERS}\n{EIT_C_BODY}");
    let mut cmd = pointer_command(&body, &cwd, &runtime_dir, &out_png);
    eit_env(SMOKE, "c", &mut cmd, &runtime_dir, &EIT_C_READINGS);
    cmd.env("EIT_P", &p_path)
        .env("EIT_PROCESSES", EIT_PROCESSES_PREFIX);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place web-process scenario");
    if !eit_leg_exit(status) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    }

    // --- Preconditions ----------------------------------------------------------------
    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&p_path],
        codes: EIT_C_CODES,
    };
    evidence.require(&[&p_path], "P");
    let p_win = eit_win(&p_path, SMOKE);
    // The page script of a view whose web process ended can fail, which `SlLog` takes for a
    // harness error, so R1 is read here and judged as EC2.
    let fr = FrLog::read(SMOKE, &runtime_dir, &EIT_C_MARKERS);
    fr.print(SMOKE);
    let cage_log = std::fs::read_to_string(&fr.path).unwrap_or_default();
    let processes = cage_log
        .lines()
        .find_map(|line| line.strip_prefix(EIT_PROCESSES_PREFIX).map(str::to_owned));
    let r1_line = cage_log
        .lines()
        .filter_map(|line| line.strip_prefix(SL_SCRIPT_PREFIX))
        .find(|line| line.contains("\"label\":\"R1\""));
    let r1 = r1_line.and_then(|line| {
        let (head, raw) = line.split_once(" answer=")?;
        (head == format!("win={p_win}")).then(|| EitReading::parse(raw))?
    });
    println!(
        "{SMOKE} readings: P {p_win}; the app's web processes before the stop {processes:?}; R1 \
         {r1_line:?}"
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let row = format!("{EIT_HEADING}Q");
    let after = fr.segment(p_win, 2);
    pt_check(
        &mut failures,
        "EC1",
        after
            .iter()
            .any(|line| line.presents(EIT_HEADING_UNIT, &[row.as_str(), ""])),
        || {
            format!(
                "after the web process ended with the theme's full load in flight, the page \
                 loaded after it must be presented the heading's row as {row:?}; P's lines \
                 between M1 and M2 are {}",
                fr_text(&after)
            )
        },
    );
    pt_check(
        &mut failures,
        "EC2",
        r1.as_ref()
            .is_some_and(|r1| r1.themes() == [PreviewTheme::Modern]),
        || {
            format!(
                "the page loaded after the web process ended must answer R1 from P's window \
                 {p_win} in P's theme, Modern; R1 is {r1:?}, from the line {r1_line:?}, None \
                 for none or a script that failed"
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. The cage log is at {}.\n{}",
        failures.len(),
        fr.path.display(),
        failures.join("\n")
    );
}
