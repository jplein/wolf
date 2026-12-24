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
//! ## The legs
//!
//! | ID | assertion | kind |
//! | --- | --- | --- |
//! | TS0 | two distinct windows side by side; every injected point inside the extents | premise |
//! | TS1 | C1: L's strip band reads Traditional's name, and not Manuscript's | behaviour |
//! | TS2 | G1 equals G0: the press on the label, dragged onto R's bottom zone, moved no pane | behaviour |
//! | TS3 | the saved tab holds L and R, L a preview in Manuscript, the theme chosen from the menu | behaviour |
//! | TS4 | C2: L's strip band reads Manuscript's name, and not Traditional's | behaviour |
//! | TS5 | C2: the first ink run of L's page is at least [`MANUSCRIPT_INK_FLOOR`] of R's first row's | behaviour |

use wolf_core::PreviewTheme;
use wolf_gnome::editor_inset::{column_cap, grid_rect, GridRect, EDITOR_PADDING_PX};
use wolf_gnome::preview_theme_label::{PreviewThemeLabel, CHEVRON_GAP};

use super::ink::channel_distance;
use super::pane_drag::{
    assert_side_by_side, read_layout, require, DragModel, Points, DRAG_START_PX, PD_HELPERS,
};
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
/// reaches a drop target: its G1 read L and R stacked. So an unchanged G1 is the label's press
/// arming no drag, and not a drag that missed its target.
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
