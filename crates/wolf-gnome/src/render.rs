//! Cairo/Pango paint seam: turn a [`wolf_core::Snapshot`] into pixels on a Cairo
//! context.
//!
//! [`paint`] is pure and widget-free: tests bind it to an offscreen Cairo
//! `ImageSurface`, and a pane paints its rows through [`paint_row`] into its
//! [`crate::grid_canvas::GridCanvas`]. That keeps the rasterization path verifiable
//! headlessly (no window, no display server).
//!
//! ## Algorithm
//!
//! For every grid row, first for every cell `(row, col)` of it:
//! 1. Resolve its highlight via [`wolf_core::HighlightTable::resolve`] (which has
//!    already applied `reverse` and the editor defaults).
//! 2. Pick fg/bg, falling back to the editor defaults and finally to
//!    [`FALLBACK_FG`]/[`FALLBACK_BG`] if even those are unset.
//! 3. Fill the cell's background rectangle (always — this keeps wide-trailing /
//!    never-painted cells aligned).
//!
//! Then, once the whole row's backgrounds are down, for every cell whose text is
//! not empty (an empty one is a wide-char trailing placeholder or a never-painted
//! cell), left to right:
//! 4. Lay the text out with Pango — the style's bold and italic toggling the
//!    cloned [`pango::FontDescription`], its underline, undercurl and
//!    strikethrough arriving as the Pango attributes [`crate::glyph_style`]
//!    resolves — and draw it in fg, offset down the cell by `baseline - ascent` so
//!    the glyph box sits centred in a cell the configured line-height made taller
//!    than it. A cell holding one character [`wolf_core::cell_shapes()`] draws is
//!    drawn from its shapes instead, to fill the whole cell, with its underline
//!    and undercurl from Pango over a space and its strikethrough a filled band:
//!    Pango strikes nothing over a character without ink, such as a space or a
//!    blank braille pattern.
//!
//! The backgrounds go first so that a glyph wider than its cell, a symbols-face
//! icon or a wide character, is not cut off by the next cell's fill.

use wolf_core::{Grid, HighlightTable, ResolvedStyle, Rgb};

use crate::cell_metrics_math;
use crate::cmdline_ui::{self, CmdlineView};
use crate::glyph_style;
use crate::shape_paint;

/// Divisor to convert an 8-bit channel (0–255) to Cairo's 0.0–1.0 range.
pub(crate) const RGB_MAX: f64 = 255.0;

/// The resolution assumed when the Pango context reports none, in dots per inch.
///
/// **This is the live path on every headless run, not a defensive guard.**
/// `pangocairo::functions::context_get_resolution` returns `-1.0` on a context
/// created over an `ImageSurface` — measured on this host — and the probe surface
/// `app::measure_metrics`, `tests/paint_golden.rs` and
/// `tests/smoke_headless/smoke_geometry.rs::cell_metrics_for_smoke` all measure against is
/// exactly such a surface. `notes/wolf-gnome/present-limitations.md` records that this crate has
/// no HiDPI handling and assumes 96 dpi; this constant is where that assumption
/// stops being implicit.
const PANGO_DEFAULT_DPI: f64 = 96.0;

/// Width of the command-line caret, in pixels.
const CMDLINE_CARET_WIDTH: f64 = 2.0;

/// Points per inch, for converting a point size to device pixels.
const POINTS_PER_INCH: f64 = 72.0;

/// Fallback foreground when neither the highlight nor the editor defaults set one.
pub(crate) const FALLBACK_FG: Rgb = Rgb {
    r: 255,
    g: 255,
    b: 255,
};
/// Fallback background when neither the highlight nor the editor defaults set one.
pub(crate) const FALLBACK_BG: Rgb = Rgb { r: 0, g: 0, b: 0 };

/// The family of the vendored symbols-only icon face, which [`family_list`] names after the
/// configured family.
pub const SYMBOLS_FAMILY: &str = "Symbols Nerd Font Mono";

/// The family string every grid face paints with: `configured`, then `,` and [`SYMBOLS_FAMILY`].
///
/// `configured` comes back unchanged when one of its comma-separated members already names the
/// symbols face, compared ignoring ASCII case and ASCII whitespace as fontconfig compares family
/// names, so `"symbols nerd font mono"` and `"SymbolsNerdFontMono"` are not named twice.
///
/// Pango splits a description's family on `,` and hands fontconfig every member in order
/// (`pango_fc_make_pattern`). fontconfig's sort ranks named families by that position, and Pango
/// paints each character from the first font of the sorted set that has it. So a character the
/// configured face carries paints from it, one it lacks and the symbols face carries paints from
/// the symbols face, and anything else falls through to fontconfig's own substitutes. A host
/// without the symbols face matches nothing for that member and renders as if it were absent.
#[must_use]
pub fn family_list(configured: &str) -> String {
    let symbols = fontconfig_key(SYMBOLS_FAMILY);
    if configured
        .split(',')
        .any(|member| fontconfig_key(member) == symbols)
    {
        return configured.to_owned();
    }
    format!("{configured},{SYMBOLS_FAMILY}")
}

/// `family` with ASCII whitespace removed and ASCII letters lowered, the form fontconfig compares
/// family names in.
fn fontconfig_key(family: &str) -> String {
    family
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Per-cell geometry plus the base font used to paint a [`Grid`].
///
/// A monospace cell is `cell_w` wide and `cell_h` tall; `baseline` is the text
/// baseline measured from the cell's top edge, and `ascent`/`descent` are the
/// measured glyph box the baseline centres inside that cell. All values are in
/// Cairo device units (pixels for an `ImageSurface`).
pub struct CellMetrics {
    /// Cell advance width, in device units.
    pub cell_w: f64,
    /// Cell height (line height), in device units.
    pub cell_h: f64,
    /// Baseline offset from the cell top, in device units.
    pub baseline: f64,
    /// The measured font ascent, in device units — the glyph box's top half.
    pub ascent: f64,
    /// The measured font descent, in device units — the glyph box's bottom half.
    pub descent: f64,
    /// The face's underline thickness, in device units, which sets the stroke weight of the
    /// characters drawn from code.
    pub underline_thickness: f64,
    /// How far the top of the face's strikethrough lies above the baseline, in device units.
    pub strikethrough_position: f64,
    /// The face's strikethrough thickness, in device units.
    pub strikethrough_thickness: f64,
    /// The configured font size converted to DEVICE PIXELS — the same number the
    /// cell height is derived from, exposed because the per-pane statusbar sizes
    /// its two lines from it (`statusbar_layout` is unit-agnostic and this crate
    /// calls it in device pixels).
    pub size_px: f64,
    /// The paint description, naming [`family_list`] of the configured family; cloned and
    /// toggled for bold/italic per cell. The cell was measured without the list (see
    /// [`CellMetrics::for_font`]).
    pub font: pango::FontDescription,
}

impl CellMetrics {
    /// Measures monospace cell metrics for `family` at `size_pt` points and
    /// `line_height_percent` percent, using `cr` only to obtain a Pango context
    /// (its surface size is irrelevant).
    ///
    /// The advance width comes from Pango's approximate char width, exact for a
    /// monospace font and deliberately UNROUNDED, because rounding it would move
    /// every pointer smoke's pixel targets.
    ///
    /// The cell height and baseline come from [`cell_metrics_math`], which rounds
    /// in the unit its caller uses — so `size_pt` is converted to DEVICE PIXELS
    /// here first, since device pixels are what Cairo paints in.
    ///
    /// **The configured family, then the symbols face, then fontconfig.** The
    /// paint description names [`family_list`]`(family)`, so a glyph `family`
    /// carries paints from it, a Nerd Font icon it lacks paints from
    /// [`SYMBOLS_FAMILY`], and fontconfig substitutes for the rest. The crate
    /// substitutes nothing for `family` itself: `set_family` accepts any string and
    /// fontconfig substitutes per lookup, always yielding usable metrics, so an
    /// unresolvable family measures fine and stays first in the list. A substitute
    /// of this crate's own could only override fontconfig's better answer. See
    /// `notes/crates-wolf-gnome-src-decisions.md#typography`.
    ///
    /// **The cell is measured from `family` alone**, from a description without
    /// the symbols face. Pango measures from the first font of the fontset, which
    /// for an unresolvable family would be the symbols face, and the cell and
    /// every pointer smoke's target must not depend on that.
    #[must_use]
    pub fn for_font(
        cr: &cairo::Context,
        family: &str,
        size_pt: f64,
        line_height_percent: f64,
    ) -> Self {
        let mut measured = pango::FontDescription::new();
        measured.set_family(family);
        // `set_size`, not `set_absolute_size`: the latter changes how the face rasterizes, and every OCR
        // assertion rides on the current rasterization.
        measured.set_size((size_pt * f64::from(pango::SCALE)) as i32);

        let context = pangocairo::functions::create_context(cr);
        let metrics = context.metrics(Some(&measured), None);

        let mut font = measured;
        font.set_family(&family_list(family));

        let scale = f64::from(pango::SCALE);
        let cell_w = f64::from(metrics.approximate_char_width()) / scale;
        let ascent = f64::from(metrics.ascent()) / scale;
        let descent = f64::from(metrics.descent()) / scale;
        let underline_thickness = f64::from(metrics.underline_thickness()) / scale;
        let strikethrough_position = f64::from(metrics.strikethrough_position()) / scale;
        let strikethrough_thickness = f64::from(metrics.strikethrough_thickness()) / scale;
        // `FontMetrics::height` is Pango's recommended line height, clamped so a face whose
        // height is under its glyph box cannot shrink the line.
        let leading = (f64::from(metrics.height()) / scale - ascent - descent).max(0.0);

        let dpi = pangocairo::functions::context_get_resolution(&context);
        let dpi = if dpi.is_finite() && dpi > 0.0 {
            dpi
        } else {
            PANGO_DEFAULT_DPI
        };
        let size_px = size_pt * dpi / POINTS_PER_INCH;

        let cell_h =
            cell_metrics_math::cell_height(size_px, line_height_percent, ascent, descent, leading);
        let baseline = cell_metrics_math::baseline(cell_h, ascent, descent);

        Self {
            cell_w,
            cell_h,
            baseline,
            ascent,
            descent,
            underline_thickness,
            strikethrough_position,
            strikethrough_thickness,
            size_px,
            font,
        }
    }
}

/// Paints `grid` (resolved against `highlights`) onto the Cairo context `cr`
/// using `metrics`.
///
/// Under `ext_multigrid` the front-end paints a single grid at a time (one per
/// pane), so this takes the grid and its highlight table directly rather than a
/// whole `Snapshot`.
///
/// Widget-free: `cr` may be backed by any Cairo surface; a pane paints a row at a time
/// through [`paint_row`] instead. See the module docs for the per-cell algorithm.
///
/// Each row is painted in two passes, every background first and then every
/// glyph, so a glyph wider than its cell keeps the part it draws over the next
/// cell. A symbols-face icon is about one em wide, wider than a monospace cell,
/// and a wide character's right half lies over its trailing placeholder.
pub fn paint(cr: &cairo::Context, grid: &Grid, highlights: &HighlightTable, metrics: &CellMetrics) {
    // ONE layout for the whole grid, re-texted per cell. See `GlyphPainter` for
    // the measurement that put it here rather than inside the loop.
    let mut painter = GlyphPainter::new(cr);
    for row in 0..grid.rows {
        paint_row(cr, &mut painter, grid, row, highlights, metrics);
    }
}

/// Paints row `row` of `grid` as [`paint`] paints each row: every cell's background, then every
/// glyph. `painter` must have been built over `cr`.
pub(crate) fn paint_row(
    cr: &cairo::Context,
    painter: &mut GlyphPainter,
    grid: &Grid,
    row: usize,
    highlights: &HighlightTable,
    metrics: &CellMetrics,
) {
    let y = row as f64 * metrics.cell_h;
    let mut glyphs = Vec::new();
    for col in 0..grid.cols {
        let Some(cell) = grid.cell(row, col) else {
            continue;
        };
        let style = highlights.resolve(cell.hl_id);
        let fg = style.fg.unwrap_or(FALLBACK_FG);
        let bg = style.bg.unwrap_or(FALLBACK_BG);

        let x = col as f64 * metrics.cell_w;

        // Always fill the background rect; this keeps alignment for empty /
        // wide-trailing cells.
        set_source(cr, bg);
        cr.rectangle(x, y, metrics.cell_w, metrics.cell_h);
        cr.fill().expect("cairo background fill failed");

        // Empty text => wide-char trailing placeholder or never-painted cell:
        // background only, no glyph.
        if !cell.text.is_empty() {
            glyphs.push((x, cell.text.as_str(), fg, style));
        }
    }
    for (x, text, fg, style) in glyphs {
        painter.draw(cr, metrics, x, y, text, fg, &style);
    }
}

/// `value` rounded up to whole device pixels, at least 1: the size of a backing surface.
pub(crate) fn device_pixels(value: f64) -> i32 {
    let value = if value.is_finite() { value.ceil() } else { 1.0 };
    #[allow(
        clippy::cast_possible_truncation,
        reason = "value is clamped to [1, i32::MAX] and ceil'd, so the cast is exact and in range"
    )]
    {
        value.clamp(1.0, f64::from(i32::MAX)) as i32
    }
}

/// Sets the Cairo source to an opaque `Rgb` color.
pub(crate) fn set_source(cr: &cairo::Context, color: Rgb) {
    cr.set_source_rgb(
        f64::from(color.r) / RGB_MAX,
        f64::from(color.g) / RGB_MAX,
        f64::from(color.b) / RGB_MAX,
    );
}

/// One Pango layout, reused across the cells of a single paint.
///
/// **`pangocairo::create_layout` is not cheap and it is not just an allocation**:
/// it builds a fresh `PangoContext` behind the layout, and that context is where
/// the font map lookup and the cairo font options live. Measured against the
/// 90x34 grid of the frame-time run — `iA Writer Mono S` at 10 pt, an offscreen
/// image surface — one layout per cell costs 9.30 ms a frame and one layout for
/// the whole grid costs 7.39 ms, so this type is worth about a fifth of the grid
/// paint. That is also why it holds the layout rather than taking one per call.
///
/// It draws each cell at its own origin with its own text: the glyph positions
/// are byte-identical to a per-cell layout's. Laying a whole RUN of cells out as
/// one string would be faster still and is deliberately not done — Pango would
/// then advance by the face's own hinted advance instead of `metrics.cell_w`, and
/// the glyphs would walk off the grid whenever the two differ.
///
/// Two pieces of state exist because a reused layout REMEMBERS what it was last
/// told, which a fresh one cannot: the face, so a run of ordinary cells sets no
/// font description at all, and whether an attribute list is live, so a decorated
/// cell's underline cannot leak onto the cells after it.
pub(crate) struct GlyphPainter {
    /// The layout every cell is drawn through.
    layout: pango::Layout,
    /// The `(bold, italic)` pair the layout's font description currently carries,
    /// or `None` before the first cell has set one. `None` rather than a
    /// `(false, false)` default so that a painter drawing ONE bold string sets the
    /// description once rather than twice.
    face: Option<(bool, bool)>,
    /// Whether the layout currently carries an attribute list.
    decorated: bool,
}

impl GlyphPainter {
    /// Builds a painter over `cr`.
    ///
    /// The layout is bound to the Cairo context it is created from, so build one
    /// per paint and never cache it across frames.
    ///
    /// Every [`draw`](Self::draw) must be handed that same context: the layout's
    /// Pango context took its font options and its transform from `cr` here, so a
    /// painter drawn into a different context lays out for one surface and paints
    /// onto another.
    pub(crate) fn new(cr: &cairo::Context) -> Self {
        Self {
            layout: pangocairo::functions::create_layout(cr),
            face: None,
            decorated: false,
        }
    }

    /// Lays out and draws one cell's text in `fg`, toggling bold and italic on a
    /// clone of the base face and asking Pango for the decorations
    /// [`glyph_style`] resolves.
    ///
    /// A cell holding one character [`wolf_core::cell_shapes()`] draws takes its shapes from
    /// [`shape_paint`] instead, snapped to device pixels and filling the cell. Its underline and
    /// undercurl are Pango's, laid out over a space; its strikethrough is a band filled at the
    /// face's own strikethrough metrics, since Pango strikes nothing over a character without ink.
    ///
    /// The undecorated cell — nearly every cell of nearly every frame — builds no
    /// `AttrList` at all, which is what
    /// [`glyph_style::GlyphDecoration::is_empty`]'s early skip is for.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &mut self,
        cr: &cairo::Context,
        metrics: &CellMetrics,
        x: f64,
        y: f64,
        text: &str,
        fg: Rgb,
        style: &ResolvedStyle,
    ) {
        if let Some(shapes) = shape_paint::shapes_for(text, metrics) {
            shape_paint::draw_cell_shapes(cr, &shapes, x, y, metrics, fg);
            if style.strikethrough {
                shape_paint::fill_strikethrough(cr, metrics, x, y, fg);
            }
            if style.underline || style.undercurl {
                let underline = ResolvedStyle {
                    strikethrough: false,
                    ..*style
                };
                self.draw(cr, metrics, x, y, " ", fg, &underline);
            }
            return;
        }
        let face = (style.bold, style.italic);
        if self.face != Some(face) {
            if face == (false, false) {
                // The ordinary cell, and the reason the base description is not
                // cloned on this path at all.
                self.layout.set_font_description(Some(&metrics.font));
            } else {
                let mut font = metrics.font.clone();
                if style.bold {
                    font.set_weight(pango::Weight::Bold);
                }
                if style.italic {
                    font.set_style(pango::Style::Italic);
                }
                self.layout.set_font_description(Some(&font));
            }
            self.face = Some(face);
        }

        self.layout.set_text(text);

        let decoration = glyph_style::glyph_decoration(style);
        if decoration.is_empty() {
            // A reused layout keeps the last decorated cell's attributes, which Pango would apply to this
            // cell's text too.
            if self.decorated {
                self.layout.set_attributes(None);
                self.decorated = false;
            }
        } else {
            let attrs = pango::AttrList::new();
            if decoration.underline != pango::Underline::None {
                attrs.insert(pango::AttrInt::new_underline(decoration.underline));
            }
            if decoration.strikethrough {
                // No `AttrColor::new_strikethrough_color`: without it Pango strikes in the foreground.
                // See `glyph_style`'s module docs.
                attrs.insert(pango::AttrInt::new_strikethrough(true));
            }
            if let Some(color) = decoration.underline_color {
                let (r, g, b) = glyph_style::pango_channels(color);
                attrs.insert(pango::AttrColor::new_underline_color(r, g, b));
            }
            self.layout.set_attributes(Some(&attrs));
            self.decorated = true;
        }

        set_source(cr, fg);
        // Pango puts the layout's top at the move-to point; offsetting by `baseline - ascent` puts the
        // baseline at `metrics.baseline` in a cell taller than its glyphs, and is 0.0 when they match.
        cr.move_to(x, y + metrics.baseline - metrics.ascent);
        pangocairo::functions::show_layout(cr, &self.layout);
    }
}

/// Lays out and draws one cell's text in `fg` through a painter of its own.
///
/// The one-shot form, for the callers that draw a single piece of text per frame
/// — the editor cursor's inverted glyph and a terminal pane's cursor glyph. [`paint`]
/// uses [`GlyphPainter`] directly instead, because the layout is the expensive part
/// and the grid has thousands of cells.
pub(crate) fn draw_glyph(
    cr: &cairo::Context,
    metrics: &CellMetrics,
    x: f64,
    y: f64,
    text: &str,
    fg: Rgb,
    style: &ResolvedStyle,
) {
    GlyphPainter::new(cr).draw(cr, metrics, x, y, text, fg, style);
}

/// Draws `text` on the grid from `(x, y)`, one cluster per cell at
/// `x + col * metrics.cell_w`, and returns the cells it covered.
///
/// The text paint of the surfaces sized in cells by [`crate::cmdline_ui`]: the message
/// toast, the completion popup, and the command-line strip through [`draw_cmdline_row`].
/// A string laid out as one Pango run advances by Pango's whole-pixel-rounded glyph
/// widths rather than `metrics.cell_w`, so where the face's advance rounds up the run
/// outgrows a box sized in cells and its last character is cut off. Drawing cell by cell
/// keeps the text on the cells the box was sized for, as [`paint`] does for the grid.
///
/// Widths follow [`crate::cmdline_ui::text_cells`]: a wide character covers two
/// cells, and a zero-width one is drawn with the character before it.
pub fn draw_cells(
    cr: &cairo::Context,
    metrics: &CellMetrics,
    x: f64,
    y: f64,
    text: &str,
    fg: Rgb,
    style: &ResolvedStyle,
) -> usize {
    let mut painter = GlyphPainter::new(cr);
    for (col, cluster) in cmdline_ui::cell_clusters(text) {
        painter.draw(
            cr,
            metrics,
            (col as f64).mul_add(metrics.cell_w, x),
            y,
            cluster,
            fg,
            style,
        );
    }
    cmdline_ui::text_cells(text)
}

/// Draws a command-line strip's row from the context's origin: `view.shown` on its cells
/// through [`draw_cells`], and the caret on the cell `view.caret_col`, both in `fg`.
///
/// The caret's cell is the one the character after it is drawn on, since both are counted in
/// cells; a caret placed by cells beside a Pango run would drift from the text it marks.
pub fn draw_cmdline_row(
    cr: &cairo::Context,
    metrics: &CellMetrics,
    view: &CmdlineView<'_>,
    fg: Rgb,
    style: &ResolvedStyle,
) {
    let x = view.shown_col as f64 * metrics.cell_w;
    draw_cells(cr, metrics, x, 0.0, view.shown, fg, style);
    set_source(cr, fg);
    let caret_x = view.caret_col as f64 * metrics.cell_w;
    cr.rectangle(caret_x, 0.0, CMDLINE_CARET_WIDTH, metrics.cell_h);
    cr.fill().expect("cairo cmdline caret fill failed");
}

/// Lays out and draws ONE line of free text in `fg`, with the layout's TOP at `y`.
///
/// A sibling of [`draw_glyph`] rather than a widening of it. `draw_glyph` centres a
/// glyph inside a CELL (`baseline - ascent`) and takes its face from
/// [`CellMetrics::font`]; the per-pane statusbar has no cells, needs two different
/// font sizes, and gets its line tops from `crate::statusbar_layout`, which already
/// reserves a whole line box — so no baseline centring applies here. Widening
/// `draw_glyph` instead would touch [`paint`] and the editor's and a terminal pane's cursor
/// glyphs for nothing.
///
/// Weight and size ride on the caller's `font`, which is why there is no `style`
/// argument: `crate::pane_view` builds its three descriptions once and picks
/// between them per frame.
///
/// `pub(crate)` for the same reason [`draw_glyph`] is: a caller that reimplemented
/// the Pango layout would let the strip's text drift away from the grid paint (see
/// `crates/wolf-gnome/src/README.md#conventions`).
pub(crate) fn draw_text_line(
    cr: &cairo::Context,
    font: &pango::FontDescription,
    x: f64,
    y: f64,
    text: &str,
    fg: Rgb,
) {
    let layout = pangocairo::functions::create_layout(cr);
    layout.set_font_description(Some(font));
    layout.set_text(text);

    set_source(cr, fg);
    // Pango places the LAYOUT'S TOP at the move-to point, which is exactly what the
    // caller's line top means.
    cr.move_to(x, y);
    pangocairo::functions::show_layout(cr, &layout);
}

/// One line of free text as [`draw_text_line`] lays it out, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TextLineExtent {
    /// The line's logical width.
    pub(crate) width: f64,
    /// How far the baseline lies below the layout's top.
    pub(crate) baseline: f64,
    /// How far the ink of an `x` in the line's font rises above the baseline.
    pub(crate) x_height: f64,
}

/// Measures `text` in `font` on `cr` as [`draw_text_line`] lays it out, so that a caller can
/// right-align a line or set it on another line's baseline.
pub(crate) fn text_line_extent(
    cr: &cairo::Context,
    font: &pango::FontDescription,
    text: &str,
) -> TextLineExtent {
    let layout = pangocairo::functions::create_layout(cr);
    layout.set_font_description(Some(font));
    layout.set_text(text);
    let scale = f64::from(pango::SCALE);
    let width = f64::from(layout.extents().1.width()) / scale;
    let baseline = f64::from(layout.baseline()) / scale;
    layout.set_text("x");
    let x_height = f64::from(layout.baseline() - layout.extents().0.y()) / scale;
    TextLineExtent {
        width,
        baseline,
        x_height,
    }
}
