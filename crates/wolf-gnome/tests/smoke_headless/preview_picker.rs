//! The file picker drawn over a live preview, read from raw pixels.

use super::config::APPEARANCE_FORCED_DARK;
use super::preview::{PREVIEW_QUERY, PREVIEW_READBACK_PREFIX};
use super::preview_appearance::{
    preview_theme_band_rows, preview_theme_editor_columns, preview_theme_pane_area,
    preview_theme_preview_columns, PREVIEW_DARK_BG,
};
use super::*;

/// Whether every channel of `a` is within `tolerance` steps of the same channel of
/// `b`, in either direction.
///
/// For a colour this binary NAMES but the renderer blends, where GSK's renderers round
/// the blend differently — see [`PICKOVER_ROW_HIGHLIGHT_TOLERANCE`]. A colour read
/// back out of the same capture, or a flat CSS colour no blend reaches, is compared
/// exactly instead; `ADWAITA_ACCENT_RGB` says why for one of them.
pub(crate) fn rgb_within(a: Rgb8, b: Rgb8, tolerance: u8) -> bool {
    a.0.abs_diff(b.0) <= tolerance
        && a.1.abs_diff(b.1) <= tolerance
        && a.2.abs_diff(b.2) <= tolerance
}

// A picker over a live preview: the box is located from pixels, its colour read from the capture.
// notes/crates/wolf-gnome/tests/smoke_headless/preview_picker.rs.md#picker-over-preview-geometry

/// Picker-over-preview smoke: the file opened in the SPLIT pane and then replaced by
/// its own preview.
///
/// A fixture of its own rather than `PREVIEW_SOURCE_FILE`, deliberately. The
/// markdown-preview smoke chooses its heading for `tesseract`'s sake; this smoke's
/// control half counts that heading's WHITE PIXELS. The two answer to different
/// constraints, and sharing one file would let a change made for OCR legibility move
/// a pixel floor a thousand lines away with nothing naming the connection.
///
/// This smoke asserts no OCR term at all, so the name has no `RELAUNCH_FIXTURE_NAMES`
/// row.
pub(crate) const PICKOVER_SOURCE_FILE: &str = "pvovsrc.md";

/// Heading written into [`PICKOVER_SOURCE_FILE`], and the ONLY source of white pixels
/// anywhere in this smoke's sampled rectangle.
///
/// An `h1`, and that is load-bearing rather than stylistic: [`PICKOVER_HEADING_SEED`] gives
/// `h1` the pure white [`PICKOVER_HEADING_INK`] while `body` text is `Normal`'s `#e0e2ea`, so a
/// count of exactly white pixels is a count of rendered heading glyphs and of nothing else on
/// the page.
///
/// ELEVEN capital letters, and the count is part of the measurement: the MEASURED white
/// pixels inside the sampled rectangle, over a thousand, are a reading of that many glyphs
/// at the stylesheet's 32 px. A shorter heading puts fewer pixels there; a longer one runs past
/// the rectangle's right edge and adds none.
pub(crate) const PICKOVER_SOURCE_HEADING: &str = "# ZZOVERROMEO";

/// The paragraph under [`PICKOVER_SOURCE_HEADING`].
///
/// It is `Normal`'s `#e0e2ea` body text, so it contributes no white pixel and cannot help the
/// control's ink floor. What it does is keep the rendered document from being a lone
/// heading on an otherwise blank page, and it is deliberately SHORT so that every row
/// of the sampled rectangle below it is pure background — which is what the dark
/// reading above 0.95 rests on. Lengthen it and that fraction falls; the fix would be a
/// shorter paragraph, never a lower floor.
pub(crate) const PICKOVER_SOURCE_PARAGRAPH: &str = "victor whiskey juliett mike, papa quebec.";

/// Picker-over-preview smoke: the file left in the STARTING pane, which the editor
/// grid draws throughout both captures.
///
/// Nothing asserts on it. It exists so the window holds TWO panes when Preview is
/// driven — which is what puts the preview in the right half, see the smoke's doc
/// comment for that chain — and so [`pickover_fill_reference_band`] has an EDITOR pane
/// under it rather than a second preview.
pub(crate) const PICKOVER_OTHER_FILE: &str = "pvovoth.md";

/// Heading written into [`PICKOVER_OTHER_FILE`]. Drawn by the editor grid, which no
/// rectangle in this smoke samples, so it is asserted on in neither capture.
///
/// Level 2, never 1: the editor draws a level-1 heading in [`PICKOVER_HEADING_SEED`]'s white,
/// and `preview_created_after_launch_renders_without_a_portal_under_cage` counts that white in
/// the pane showing this file, where it needs none.
pub(crate) const PICKOVER_OTHER_HEADING: &str = "## ZZOVERUNIFORM";

/// Typed into the file picker's search entry once Ctrl+Shift+O has opened it.
///
/// A prefix of [`PICKOVER_SOURCE_FILE`] and of nothing else in the temp cwd — not the
/// other fixture, not any [`SIDEBAR_FILLER_FILES`] entry — so the ranked list narrows
/// to exactly ONE row. That is the state the whole-rectangle fill reading was taken in: one row
/// leaves the rest of the box's body empty, while a query matching several files would
/// push row text down it and could put glyphs inside the sampled rectangle, lowering
/// the fill fraction on a perfectly good render.
///
/// **No Enter is ever pressed.** Both `picker_*_under_cage` smokes activate a row and
/// screenshot what Neovim then loaded; this one photographs the picker itself, which
/// is what makes it the first smoke in this binary to capture a transient overlay while
/// it is still up.
const PICKOVER_QUERY: &str = "pvovsrc";

/// File the captive Neovim writes its window/buffer list into, BEFORE either capture.
///
/// Under `XDG_RUNTIME_DIR` rather than in the temp cwd, so the app's own `FileSearch`
/// never lists it: a new sidebar row and a new picker candidate appearing between the
/// two captures would change the page both are read from, and the picker's row count
/// is exactly what [`PICKOVER_QUERY`] is chosen to control.
///
/// Its ABSOLUTE path is echoed in the typed `:call writefile(...)` command line, which the
/// cmdline strip draws in the very capture below. That strip sits outside every rectangle
/// this smoke reads, and the smoke OCRs nothing, so the name has no
/// `RELAUNCH_FIXTURE_NAMES` row.
pub(crate) const PICKOVER_WINS_NAME: &str = "wolf_gnome_pickover_wins.txt";

/// The CONTROL capture — the preview live, no overlay open.
///
/// Under `XDG_RUNTIME_DIR` for [`PICKOVER_WINS_NAME`]'s reason. Retained after the
/// run: every threshold below is a reading of these two files, so a failure is
/// diagnosed by looking at them rather than by re-running.
const PICKOVER_CONTROL_PNG_NAME: &str = "wolf_gnome_pickover_control.png";

/// The SAMPLE capture — the same window with the file picker open over it. See
/// [`PICKOVER_CONTROL_PNG_NAME`].
const PICKOVER_SAMPLE_PNG_NAME: &str = "wolf_gnome_pickover_sample.png";

/// Name suffix of this smoke's config directory sibling.
const PICKOVER_SUFFIX: &str = "-pickover";

/// The `color` of `body.wolf-markdown h1`, as `(r, g, b)`: the heading group's foreground
/// [`PICKOVER_HEADING_SEED`] sets.
///
/// RE-TYPED here as a literal, never imported, for the reason [`PREVIEW_DARK_BG`]'s
/// doc comment gives at length: reading the value out of the crate that produced the
/// pixels would make the assertion a comparison with itself, and would hold for
/// whatever the stylesheet became.
///
/// It is pure white, and nothing else these captures can contain is: the document's
/// background and the editor pane's are [`PREVIEW_DARK_BG`], the document's body text and the
/// editor's level-2 [`PICKOVER_OTHER_HEADING`] `#e0e2ea`, and the picker's own surface the
/// colour [`pickover_fill_reference_band`] reads back. MEASURED inside the rectangle assertions
/// 7 and 8 sample: over a thousand of these pixels on the control capture and none on the
/// sample.
const PICKOVER_HEADING_INK: Rgb8 = (0xff, 0xff, 0xff);

/// The Lua [`seed_pickover_heading`] appends to a smoke's Neovim's `init_user.lua`, through
/// [`seed_smoke_highlights`]: `@markup.heading.1.markdown`'s foreground, which an `h1` takes, as
/// [`PICKOVER_HEADING_INK`]. Under the built-in colorscheme the group reads
/// `Title`'s `#e0e2ea`, the body text's colour.
///
/// Neovim's treesitter highlighter draws an editor's level-1 Markdown heading in the same
/// group, so an editor pane showing one carries the ink too, while a level-2 heading's
/// `@markup.heading.2.markdown` keeps `#e0e2ea`: measured under the app's `init.lua` with this
/// seed applied.
const PICKOVER_HEADING_SEED: &str =
    "vim.api.nvim_set_hl(0, \"@markup.heading.1.markdown\", { fg = 0xffffff })";

/// Appends [`PICKOVER_HEADING_SEED`] to the `init_user.lua` of the smoke whose state dir is
/// `state_dir`, through [`seed_smoke_highlights`], and returns [`PICKOVER_HEADING_INK`], the `h1`
/// colour it gives.
///
/// The colour holds only under the seed, so it is private to this module and a smoke takes it
/// from here, which it cannot do without seeding.
pub(crate) fn seed_pickover_heading(state_dir: &Path) -> Rgb8 {
    seed_smoke_highlights(state_dir, PICKOVER_HEADING_SEED);
    PICKOVER_HEADING_INK
}

/// The colour the overlay box reads when `overlay_style::apply` reaches nothing: the
/// `GtkListBox`'s own `@view_bg_color`, as `(r, g, b)`.
///
/// Assertion 4 reads the box's fill EMPIRICALLY and says nothing about which colour it
/// is, which is what keeps a theme literal out of this smoke — and is also what makes it
/// satisfiable by ANY opaque surface. The overlay stylesheet is what turns the list's own
/// background transparent so the box's `@popover_bg_color` surface shows through; with
/// `apply`'s body emptied the band still reads one flat opaque colour, still absent from
/// the control, and every other half of assertion 4 holds. This inequality is the half
/// that does not, and it is the only assertion in this binary that can tell "the overlay
/// stylesheet resolved" from "some widget under it painted something opaque".
///
/// Measured with `overlay_style::apply`'s body emptied: this colour, uniform across the
/// whole of [`pickover_fill_reference_band`] and absent from the control, so that
/// build reaches and passes assertion 8.
///
/// A `!=` against the UNSTYLED value rather than an `==` against the styled one,
/// deliberately, and the cost is stated rather than hidden. Both values belong to
/// libadwaita rather than to this crate, so an `==` would redden on any libadwaita that
/// re-tints `@popover_bg_color` — a failure that says nothing about this front end. The
/// price of the `!=` is that a libadwaita which re-tints `@view_bg_color` degrades this
/// guard to a no-op SILENTLY. That is the accepted weakness of this line, not an
/// oversight: it fails safe rather than loud, and the thing to check when this smoke
/// stops discriminating the stylesheet is whether this literal is still what an unstyled
/// box reads.
const PICKOVER_UNSTYLED_FILL: Rgb8 = (0x1d, 0x1d, 0x20);

/// The least of the SAMPLED rectangle that must be [`PREVIEW_DARK_BG`] in the CONTROL
/// capture.
///
/// S is the page's background save for the heading's and the paragraph's ink, under a
/// twentieth of it, so this floor leaves headroom for a fixture whose paragraph grew by a
/// line. The editor pane reads the same colour, so this floor says S is over the page's or
/// the editor's background and not over WebKit's white or the overlay box's own fill
/// `(54, 54, 58)`; [`PICKOVER_CONTROL_MIN_INK_PX`] is what says it is the preview. The fill is
/// read off the retained captures rather than named anywhere this smoke asserts — see
/// [`pickover_fill_reference_band`] for why it is empirical.
const PICKOVER_CONTROL_MIN_DARK_FRACTION: f64 = 0.80;

/// The fewest [`PICKOVER_HEADING_INK`] pixels the SAMPLED rectangle must carry in the
/// CONTROL capture.
///
/// An ACCEPTANCE CRITERION rather than a tuned number. What it separates is "the web
/// view rendered the document" from "the web view is there and blank", and a blank
/// view reads 0 rather than a smaller positive number — the same shape the code-block
/// smoke's control has.
///
/// MEASURED over a thousand for [`PICKOVER_SOURCE_HEADING`]'s eleven-letter `h1` at the
/// stylesheet's 32 px, more than twice this floor. The un-inset rectangle carries no more:
/// the heading is the document's first block and the corner
/// [`PICKOVER_CORNER_INSET_PX`] trims is at the bottom-right, so the two are nowhere
/// near each other and the inset costs this count nothing.
pub(crate) const PICKOVER_CONTROL_MIN_INK_PX: usize = 500;

/// The least of the SAMPLED rectangle that must be the picker box's own fill colour in
/// the SAMPLE capture.
///
/// The rectangle assertions 7 and 8 read is R inset by [`PICKOVER_CORNER_INSET_PX`] on
/// the right and the bottom, which puts the box's rounded corner outside it altogether,
/// and started below the picker's selected row. Measured off the retained sample capture: the
/// whole rectangle is the box's one fill colour and the histogram of everything else is EMPTY.
///
/// The floor is not raised to that measurement, and the gap is reserved rather than
/// leftover: the slack is for a list row that renders taller than it does today, which
/// would push row text down the box and into the sampled rectangle. It is NOT a tolerance
/// for partial occlusion — that is what the two exact-zero assertions beside this one
/// answer, and neither of them may be softened into a fraction to make a run pass. Nor
/// may this floor be lowered: a fraction down in the nineties is the shadow band or the
/// preview itself inside the sampled rectangle, which is a finding about where R's edges
/// were located rather than a threshold to retune.
const PICKOVER_SAMPLE_MIN_FILL_FRACTION: f64 = 0.98;

/// The fewest columns the picker box's visible surface must span INSIDE the web view.
///
/// About 298: the web view's left edge is its pane's, 767 by derivation, and the box's
/// located right edge sits about one past 1064. So this floor leaves about half again. It
/// is a discriminator and not a sanity check: a box that is on screen but not over the
/// preview reads 0 here, because the only thing that bounds its visible right edge is then
/// the web view's own left edge.
///
/// It measures R's TRUE width, before the [`PICKOVER_CORNER_INSET_PX`] trim assertions 7
/// and 8 sample through — this is the floor that says the box really does cover the
/// preview, so it may not be read on a rectangle the test has already shrunk. Passing it
/// is also what makes that trim safe: a span of at least 200 is over sixteen times the
/// inset, so the subtraction that takes it cannot go negative.
///
/// A box visible nowhere over the web view leaves `box_right` at `web_left`, so R is
/// degenerate at zero area and this width reads 0 against the floor, which is why this
/// floor is a discriminator rather than decoration.
///
/// The fill-side scan that locates `box_right` (see [`PICKOVER_EDGE_MIN_NON_FILL_PX`])
/// preserves that 0, and the reason is worth writing down because it is what stops the
/// scan being a self-fulfilling one. The fill colour a build with no visible box reads
/// back is the EDITOR pane's own `(20, 22, 27)`, and the web view's first column is not
/// that colour on any of the rows sampled — so the scan leaves the fill at its own first
/// column, `box_right` collapses to `web_left`, and this width is 0.
const PICKOVER_MIN_OVERLAP_W_PX: usize = 200;

/// The fewest rows the picker box's visible surface must span inside the web view.
///
/// About 332: the web view's top edge is under the strip, at 139 by derivation, and the
/// box's located bottom edge at about 471. So this floor leaves about half again. See
/// [`PICKOVER_MIN_OVERLAP_W_PX`]; the two are separate constants so a failure names the
/// axis that collapsed, and its last paragraph applies here unchanged — this is R's true
/// height, and clearing the floor is what makes the vertical half of the
/// [`PICKOVER_CORNER_INSET_PX`] subtraction safe.
///
/// A box that got SHORTER is not this floor's to catch, and the smoke does not rely on it
/// for that. The bottom edge is scanned from the reference band's last row downward, so a
/// box ending above that row reddens assertion 4 — the band would straddle the box's own
/// boundary and stop being one flat colour — long before a row scan could report it.
const PICKOVER_MIN_OVERLAP_H_PX: usize = 200;

/// How many pixels of a scanned line must NOT be the box's fill colour before that line
/// counts as PAST the box's opaque surface.
///
/// The two edges read in the sample capture are located from the fill side rather than
/// from the preview's background arriving, and this threshold is the second half of that
/// formulation. Two properties of the box defeat the simpler alternatives:
///
/// * The box carries an outset shadow, drawn OUTSIDE its border box and unclipped. The
///   shadow band is near [`PREVIEW_DARK_BG`] without being exactly it, so a scan for the
///   first line that is exactly the preview's background walks through the band and
///   reports an edge a few columns and rows past the opaque surface — dragging some
///   thousands of pixels the box never painted into R.
/// * The box's corners are rounded, so the rows just above its bottom edge are mostly
///   fill and partly not. A scan that stopped at the first line carrying ANY not-fill
///   pixel would stop on its own first row, because the row scan starts at the reference
///   band's last row and the arc already reaches it — and an edge that reports the scan's
///   own starting row whatever the box does measures nothing at all.
///
/// MEASURED separation off the retained sample capture at the pinned output size. On the
/// row axis, the arc's rows carry about a dozen not-fill pixels at most, while the first row
/// below the box carries all of R's columns. On the column axis it is wider still: every
/// column of the surface carries none across the reference band's 160 rows, and the first
/// column past the surface carries all 160. Any value between those separates both
/// readings.
///
/// The arc this threshold scans PAST is the same one [`PICKOVER_CORNER_INSET_PX`] then
/// removes from the sampled rectangle. The two are not redundant: this one is what lets
/// the edges be located at all, and that one is what lets the readings taken inside them
/// be exact.
const PICKOVER_EDGE_MIN_NON_FILL_PX: usize = 32;

/// How far R is pulled IN from the box's right and bottom edges before assertions 7 and
/// 8 sample it, in output pixels.
///
/// It is the `border-radius` declared for the overlay box in
/// `overlay_style::OVERLAY_CSS_DATA`, re-typed as a literal here — that module is private
/// to the crate, so an integration test cannot import it, and the same re-typing rule
/// [`PREVIEW_DARK_BG`] states would apply anyway. The coupling to a stylesheet number is
/// the point of the constant rather than an accident of it: a radius change that reddened
/// this smoke is a REAL signal, and the number to re-derive it from is named in one place.
///
/// ## Why any inset at all
///
/// R's right and bottom edges name the box's OPAQUE surface, and the box has ROUNDED
/// corners, so a rectangle spanning its full straight extent is genuinely not occluded at
/// the bottom-right one. That is geometry rather than noise: the preview shows through
/// there, and no compositing change can stop it. Insetting by the radius is what makes
/// assertion 8's two exact zeros a statement about OCCLUSION rather than about how the
/// shadow happens to tint the arc.
///
/// ## Why the radius and not one pixel
///
/// MEASURED off the retained sample capture: the arc reaches at most 11 px into R on each
/// axis, a few dozen pixels, of which at most a pixel reads exactly [`PREVIEW_DARK_BG`]. A
/// one-pixel inset therefore passes, and passes for an accidental reason: the arc's other
/// exposed pixels escape the equality only because the shadow tints them a step or two off
/// it, so a change
/// to the shadow's alpha moves them onto or off the preview's exact value and reddens
/// assertion 8 for a cause nobody could attribute to compositing. This
/// inset clears the whole 11 px reach with one pixel of margin per axis, which puts the
/// arc outside the sampled rectangle entirely.
///
/// ## Where it may NOT be applied
///
/// Only after both halves of assertion 6 have run. With the box painted below the window
/// overlay's main child, `box_right == web_left`, so an inset taken first yields `x1 < x0` and panics on the
/// underflow inside [`SampleRect::pixels`] instead of reddening assertion 6 with its own
/// diagnostic. See [`PICKOVER_MIN_OVERLAP_W_PX`] for the span that makes the subtraction
/// unconditionally safe once that assertion has passed.
const PICKOVER_CORNER_INSET_PX: usize = 12;

/// The colour libadwaita paints behind the picker's SELECTED list row, as `(r, g, b)`.
///
/// The picker-over-preview smoke's assertion 9 finds the selected row by this colour and measures
/// how many rows tall the run of it is. That height is the only reading in this binary that can see
/// the `padding: 8px 10px` `overlay_style::OVERLAY_CSS_DATA` puts on `list > row` — the half of the
/// menu appearance [`PICKOVER_UNSTYLED_FILL`] says nothing about, because the box's surface is the
/// same colour whether its rows are menu-sized or packed.
///
/// Measured off the retained sample capture, across the full width of the box's content area and
/// some thirty rows tall. That capture was drawn by GSK's GL renderer; under its cairo renderer,
/// which GTK falls back to where no GL is available, the same row reads one step low on every
/// channel. The picker-over-preview smoke's assertion 9 therefore compares within
/// [`PICKOVER_ROW_HIGHLIGHT_TOLERANCE`] rather than exactly.
///
/// It is a libadwaita value rather than one this crate owns — Adwaita's `:selected`
/// treatment is the accent blended into the popover background — and the cost of naming it
/// is stated rather than hidden, the way [`PICKOVER_UNSTYLED_FILL`]'s is. The degradation
/// runs the OTHER way round from that constant's, which is the useful half of the
/// difference: a libadwaita that re-tints `:selected` by more than the tolerance matches no
/// pixel, so that assertion reddens with a height of ZERO rather than quietly stopping
/// discriminating. Loud, but saying nothing about this front end — which is why zero is the
/// first reading that assertion's message names and tells apart from a padding regression.
pub(crate) const PICKOVER_ROW_HIGHLIGHT: Rgb8 = (0x36, 0x4a, 0x65);

/// How many steps per channel a pixel may differ from [`PICKOVER_ROW_HIGHLIGHT`] and still
/// count as the selected row in the scan of the picker-over-preview smoke's assertion 9, through
/// [`rgb_within`].
///
/// One, because that is the whole of the measured disagreement between GSK's two
/// renderers on this blend: `(54, 74, 101)` under GL and `(53, 73, 100)` under cairo. The
/// highlight is a blend of the accent into the popover background, and the two renderers
/// round it differently; nothing about the row's height depends on which one drew it.
///
/// It may not grow to make a run pass. Nothing else the walk crosses is near the
/// highlight — the box's fill reads `(54, 54, 58)`, twenty steps away on green — but a
/// wider tolerance starts to accept a re-tinted `:selected` as the row, which is the one
/// degradation [`PICKOVER_ROW_HIGHLIGHT`] is written to make loud.
/// [`row_highlight_tolerance_admits_the_cairo_reading_and_nothing_near`] pins both edges.
///
/// The fill side of the scan stays EXACT: that colour is read out of the same capture by the
/// picker-over-preview smoke's assertion 4, so it is already in whichever renderer's rounding drew
/// the frame.
pub(crate) const PICKOVER_ROW_HIGHLIGHT_TOLERANCE: u8 = 1;

/// The fewest rows tall the picker's SELECTED list row may render.
///
/// MEASURED over thirty rows with the shipped `padding: 8px 10px` on `list > row`, and in
/// the low twenties with that one declaration removed from
/// `overlay_style::OVERLAY_CSS_DATA`. The gap is 12 by derivation, not the declaration's
/// own 16, because the 8 px REPLACES the 2 px per side that Adwaita's own `list > row`
/// already carries, so the two builds differ by `2 * (8 - 2)`.
///
/// ## Why a floor and not an equality
///
/// A row's height is its padding plus its label's line height, and a line height is a FONT
/// metric. An equality would therefore redden on any font, scale or theme change that moved
/// the label by a pixel while the padding this smoke is about stayed exactly as declared —
/// a failure nobody could attribute to this front end. What discriminates is a floor placed
/// strictly between the two measured heights, with no reading in between.
///
/// It sits between them with room on both sides, so neither side is favoured: the row may
/// lose several rows to a font metric before this floor speaks, and the padding cannot be
/// dropped without it speaking.
///
/// It may not be lowered to make a run pass. A height in the low twenties is the declaration
/// reaching the row not at all; a height between that and this floor is it reaching the row
/// partially —
/// the wrong axis, or a `list > row` selector that stopped matching.
pub(crate) const PICKOVER_MIN_SELECTED_ROW_H_PX: usize = 28;

/// How many pixels of the scanned column span a row must carry of one colour before the scan
/// of the picker-over-preview smoke's assertion 9 calls the row that colour.
///
/// The span scanned is [`pickover_fill_reference_band`]'s own 200 columns, which that smoke's
/// assertion 4 has already established are inside the box, and which sit inside the selected row's
/// measured extent with room to spare on either side. A row of the box's empty area below
/// the selection reads all 200 as the fill. A row of the selection itself reads those 200
/// minus whatever its LABEL covers — one left-aligned `gtk::Label` holding the entry's
/// display path, so its glyphs sit at the row's left edge and punch holes in the count
/// rather than emptying it.
///
/// ## What the readings are
///
/// MEASURED over the rows the walk examines, off the retained sample capture. The
/// selection's rows carry about three quarters or more of the 200 columns as highlight and
/// no fill. The empty rows carry no highlight and all 200 as fill. The row the walk stops at
/// — the search entry — carries none of either.
///
/// Nothing lands in between: no row reads in the gap, so any threshold inside it classifies
/// every row alike, and 64 is one arbitrary point inside it. A row with no padding holds the
/// same shape.
///
/// ## So it is not load-bearing, and a wider label does not reach it
///
/// Most highlight rows read the full 200, and the rest dip where the label's glyphs are. The
/// thinnest of them clears this threshold by tens of columns, so a label would have to cover
/// tens more of the 200 scanned columns before that row stopped classifying as the
/// selection. A longer display path is not a reason to retune this number.
///
/// The axis says the same. Between the shipped build and one with no row padding the
/// highlight's bounding box keeps its width and moves only vertically: the highlight
/// stretches to the list's width whatever the horizontal padding does, so the count this
/// threshold reads is taken along the axis that does not move.
///
/// The guard stays even so. A count threshold is the right shape for a classifier that has to
/// tell a row of the selection from a row carrying a few stray pixels of its colour, and wide
/// margins on this page are not a reason to compare against zero instead.
pub(crate) const PICKOVER_ROW_CLASSIFY_MIN_PX: usize = 64;

/// The band the picker box's own fill colour is READ OUT OF, in absolute output
/// pixels.
///
/// ## Why the colour is read rather than named
///
/// The box's surface is a theme value this crate does not own — `overlay_style`'s
/// stylesheet names `@popover_bg_color` and libadwaita decides what that resolves to —
/// and its geometry lives in private `overlay_list.rs` constants this binary may not import
/// (see this section's header). Both problems have one answer: take the colour out of
/// the SAMPLE capture at a band that is inside the box, and prove in the CONTROL
/// capture that the same colour is not there when the box is closed. The pair is what
/// makes the reading mean "the picker's surface" rather than "whatever is at (500,
/// 300)".
///
/// What an empirical reading cannot say is WHICH surface it found, so any opaque widget
/// under the box satisfies it. [`PICKOVER_UNSTYLED_FILL`] is the one inequality that
/// closes that, and its doc comment states how far it closes it.
///
/// ## Where the four numbers come from
///
/// MEASURED on this host at the pinned 1280x720 output: all of the band is one colour with
/// the picker open, and none of it is that colour with it closed. Each edge answers to a
/// constraint rather than to a preference. The band is inside the box on both axes. It is
/// LEFT of the pane area's horizontal midpoint, so the EDITOR pane is what lies under it —
/// which is what makes the closed reading none and, under a build that hid the box, makes
/// this the assertion that fires rather than one about the preview. And it starts well
/// below the box's search entry and its first list row, so no widget text falls inside it.
///
/// The smoke checks the two structural halves it can check — that the band is inside
/// the capture, and left of that midpoint — so a change to the output size or the
/// overlay origin is a named failure rather than a silently relocated band.
pub(crate) fn pickover_fill_reference_band() -> SampleRect {
    SampleRect {
        x0: 500,
        x1: 700,
        y0: 300,
        y1: 460,
    }
}

/// The PICKER-OVER-PREVIEW scenario, run as a single `sh -c` string inside ONE `cage`:
/// `PREVIEW_SCENARIO`'s split-and-preview opening, then `PICKER_SCENARIO`'s
/// Ctrl+Shift+O chord and typed query, with a `grim` on EITHER side of that chord.
///
/// ## One launch, two captures, and why the order is fixed
///
/// The control must be taken while the same process, the same web view and the same
/// rendered document are on screen as the sample — otherwise the two readings describe
/// two different windows and the pair proves nothing. So there is one launch, and the
/// only thing that happens between the two `grim` calls is the chord and the query.
///
/// ## The readback comes BEFORE both captures, which is the opposite of every sibling
///
/// `PREVIEW_SCENARIO` and `PREVIEW_THEME_SCENARIO` both take their
/// `tabpagebuflist()` readback AFTER `grim`, because the typed `:call writefile(...)`
/// is drawn by the cmdline strip and their assertions read OCR terms off the whole
/// page. Here nothing is OCRed and every sampled rectangle sits inside the preview
/// pane, far above the strip — so the readback is taken FIRST, where it belongs: it is
/// the precondition that stops both captures being a statement about an empty pane,
/// and a precondition established after the evidence is not a precondition.
///
/// ## The two settles around the chord, and what they measured
///
/// No other smoke in this binary captures a transient overlay while it is open, so there
/// was no sibling whose timing could be copied. The reconnaissance drove this recipe by
/// hand and found one `SETTLE` after the chord (for the box to map and its entry to
/// take focus) and one after the query (for the streamed traversal to rank and the
/// list to settle) sufficient — which is also what `PICKER_SCENARIO` spends before
/// its Enter. MEASURED: that budget held first time and across four executions with no
/// flake, and the symptom a short settle would produce never appeared once — the sample
/// capture's sampled rectangle read no [`PREVIEW_DARK_BG`] every time.
///
/// That symptom is still the one to look for if the budget ever does go short, and it
/// is specific rather than a mystery: that rectangle in the sample capture reads
/// [`PREVIEW_DARK_BG`] rather than the picker's fill — which is also exactly what a
/// paint-order regression reads like, so the two are told apart by re-running rather
/// than by the numbers.
///
/// ## Exit codes
///
/// * `11` — the app died before it was ready for input (the shared convention).
/// * `14` — the window-list readback never appeared, so the precondition that makes
///   both captures mean anything cannot be checked at all.
///
/// `12` and `13` do not exist here, for [`CODEHL_SCENARIO`]'s stated reason: nothing
/// in this smoke depends on a clean exit, so it ends with `PREVIEW_SCENARIO`'s
/// best-effort `kill` + `wait` rather than a `:qa!` handshake. Adding them would mean
/// asserting on a shutdown this smoke makes no claim about — and the picker is still
/// open at that point, which is a state no other smoke quits from.
const PICKOVER_SCENARIO: &str = r#"
set -eu

# SETTLE is the settle between steps; see SCENARIO.
WAIT_INTERVAL=0.2
SETTLE=1.0
FILE_TRIES=100
# PREVIEW_SETTLE -- budgeted FROM THE CALL, not from the web view's Started event;
# PREVIEW_SCENARIO's doc comment carries the measurement behind it. This spend is a
# cold open. Do not trim it.
PREVIEW_SETTLE=2.0

"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome picker-over-preview smoke"

wait_file() {
    f=$1
    t=0
    while [ "$t" -lt "$FILE_TRIES" ]; do
        if [ -s "$f" ]; then
            return 0
        fi
        t=$((t + 1))
        sleep "$WAIT_INTERVAL"
    done
    echo "wolf-gnome picker-over-preview smoke: readback file $f never appeared (or stayed empty)." >&2
    return 1
}

# --- Step 1: the OTHER file in the starting pane -----------------------------
#
# It stays there for the whole run, so the LEFT half of the pane area is an editor
# pane in both captures -- which is what the fill-colour reference band is read over.
#
# The block cursor is deliberately NOT parked. The usual `o` + Escape park exists so
# an inverted block does not corrupt an OCR'd row; nothing here is OCRed, and every
# rectangle this smoke samples is inside the PREVIEW pane, where `draw_pane` skips
# the grid, the scrollbar and the cursor entirely.
wtype -- ":e $OTHER_FILE"
wtype -k Return
sleep "$SETTLE"

# --- Step 2: split, and open the SOURCE in the new pane ----------------------
#
# The `<C-w>v` CHORD, never a typed `:vsplit`: the init.lua keymap is what emits the
# wolf_layout Split intent core's pane model binds a new pane from, and its `apply_split`
# puts the NEW pane second, i.e. on the right, whatever nvim's 'splitright' says.
wtype -M ctrl -k w -m ctrl
wtype -k v
sleep "$SETTLE"

wtype -- ":e $SRC_FILE"
wtype -k Return
sleep "$SETTLE"

# --- Step 3: drive PREVIEW through the command palette -----------------------
#
# Ctrl+Shift+P, the query, Enter. The IN-PLACE Preview here, deliberately: it replaces
# the pane the source is in, which is the RIGHT one. See the smoke's doc comment for
# the whole chain.
wtype -M ctrl -M shift -k p -m shift -m ctrl
sleep "$SETTLE"
wtype -- "$PREVIEW_QUERY"
sleep "$SETTLE"
wtype -k Return

# The COLD open budget: the blocking open_preview RPC, the wake that carries the
# wolf_windows notification, the lazily-created WebView's WebProcess spawn, core's
# render of the pushed body and the full load_html.
sleep "$PREVIEW_SETTLE"

# --- Step 4: NEOVIM's own answer, BEFORE either capture ----------------------
#
# Taken first on purpose, unlike every sibling preview scenario: it is the
# precondition that stops both captures being a statement about an empty pane. The
# typed line is drawn by the cmdline strip, which sits below every rectangle read
# here. Joined with a COMMA rather than a space because a preview scratch's own name
# contains one.
wtype -- ":call writefile([join(map(tabpagebuflist(), {_, b -> fnamemodify(bufname(b), ':t')}), ',')], '$WINS')"
wtype -k Return
wait_file "$WINS" || exit 14

# Let the cmdline strip clear before the control capture, so the two captures differ
# in the overlay and in nothing else.
sleep "$SETTLE"

# --- Step 5: the CONTROL capture, with NO overlay open -----------------------
grim "$OUT_PNG_CONTROL"

# --- Step 6: open the FILE PICKER over it ------------------------------------
#
# Ctrl+Shift+O is the `win.go-to-file` accelerator (Ctrl+Shift+P is the palette).
# `-M <mod>` / `-m <mod>` press and release a modifier and `-k <key>` taps a key
# while they are held, so this is "hold ctrl, hold shift, tap o, release, release".
wtype -M ctrl -M shift -k o -m shift -m ctrl

# One settle for the box to map and its search entry to take focus. MEASURED
# sufficient across four executions with no flake; see the doc comment above.
sleep "$SETTLE"

# The query, so the streamed results rank down to a single row.
wtype -- "$PICKER_QUERY"

# One settle for that ranking to land. MEASURED sufficient, as above.
sleep "$SETTLE"

# --- Step 7: the SAMPLE capture, with the picker STILL OPEN ------------------
#
# No Enter, deliberately: activating a row would close the box, and the box is the
# subject. This is the only `grim` in this binary taken while a transient overlay is
# up on purpose.
grim "$OUT_PNG_SAMPLE"

# Best-effort teardown: the app may already be gone.
set +e
kill "$app_pid" 2>/dev/null
wait "$app_pid" 2>/dev/null
exit 0
"#;

/// The file picker's floating box composites OVER a live Markdown preview: the pixels
/// where the two regions overlap are the picker's, and the preview's are gone.
///
/// ## What it proves that nothing else does
///
/// The three transient overlays are children of the WINDOW-level `gtk::Overlay`
/// (each overlay reaches it through `overlay_list.rs`), while a
/// preview pane's `webkit6::WebView` is added to that PANE's own overlay
/// (`pane_view/preview.rs`). The claim that the first therefore paints above the second was an
/// argument from construction with no test behind it, and
/// `notes/wolf-gnome/window-structure.md` named a residual risk beside it — a WebKit rendering
/// through a Wayland subsurface, which would sit outside GTK's ordering entirely. This smoke is
/// the observation: the same window, photographed twice, with nothing between the two frames but the chord that
/// opens the box.
///
/// MEASURED against that residual risk before this smoke was written, on a fixture
/// that forced an accelerated-compositing layer (`transform: translateZ(0)`,
/// `will-change: transform` and a running `@keyframes` rotation — visibly animating,
/// so unquestionably promoted): the overlap rectangle read about three quarters of the
/// layer's own red with no overlay, and none red with all picker fill with the box open. A
/// promoted compositing layer is inside the GTK scene and is occluded by the sibling
/// overlay child, so the risk does not fire on this stack.
///
/// ## Why the FILE PICKER, and not the palette or the buffer picker
///
/// All three are the same feat-list row and all three are added to the same overlay in the
/// same way, but only the file picker has a deterministic box: it is built with
/// `ListHeight::Fixed`, a height request as well as a width, while the palette and the
/// buffer picker are built with `ListHeight::Natural`, so their boxes grow with their rows.
/// The palette's bottom edge MOVES whenever a command is added — which would make a band
/// derived from it silently wrong rather than loudly wrong. The other two are recorded as
/// sharing the structure rather than asserted separately.
///
/// The macOS half of the same row covers the same three pickers: `PickerPanel`'s own
/// header gives the reason (the window server always composites a child window in
/// front of its parent's content, including the Markdown-preview `WKWebView`), and
/// `WolfWindowController` holds exactly three hosts. Project search is a sidebar panel
/// on both platforms, so it is outside the row.
///
/// ## No OCR, and the trap that rules it out
///
/// "The picker's rows are on screen" looks like the cheap version of this test and is
/// worthless here. The rows are FILENAMES, and the tree sidebar renders every one of
/// them by name on every capture — so that assertion is satisfied with the picker
/// CLOSED, which is precisely the vacuity the fixture-naming rule of
/// `crates/wolf-gnome/tests/smoke_headless/README.md#smoke-conventions` exists to
/// prevent. And OCR cannot say WHERE a word is, so no OCR assertion can distinguish
/// a box drawn over the preview from one drawn beside it. Pixels are the only
/// instrument that answers the question, which is why this smoke asserts no OCR term
/// and contributes no `ASSERTED_OCR_TERMS` row.
///
/// ## The two rectangles, and why every edge of them is located from the pixels
///
/// R is the intersection of the web view with the picker box, and S is R pulled in from
/// the box's right and bottom edges by [`PICKOVER_CORNER_INSET_PX`]. Assertion 6
/// measures R, because "the box covers the preview by at least 200 x 200" is a claim
/// about the real overlap. Assertions 7 and 8 both read S, because the box's corner is
/// ROUNDED and the preview genuinely shows through R at that corner — see that
/// constant for why the inset is the declared radius rather than a tuned number.
///
/// S also starts on the first row at or below `web_top` whose columns carry no pixel of
/// [`PICKOVER_ROW_HIGHLIGHT`], within [`PICKOVER_ROW_HIGHLIGHT_TOLERANCE`]. With the web
/// view reaching its strip, the picker's selected row lies inside R's top rows, and that
/// row is the box's own surface but not its fill. S must hold one colour, so it skips the
/// row. When the preview is painted over the box no highlight reaches S's columns, S starts
/// at `web_top`, and assertion 8's zeros fire as before.
///
/// R's four edges are each read where that boundary is actually known:
///
/// * `web_top` is derived: the web view begins below its pane's statusbar strip, whose height
///   `smoke_strip_layout` gives. The page's background is the editor's `Normal`, the same colour
///   as the pane around the view, so no row of colour marks the view's top.
/// * `web_left` is read from the CONTROL capture, because the box covers it in the sample:
///   the first column right of the `gtk::Paned` separator whose band rows are uniformly the
///   colour the preview shows at the preview band's first column. The separator is what stops
///   the run, since the page's background and the editor's are the same colour.
/// * `box_right` and `box_bottom` can only be read from the SAMPLE capture, because
///   there is no box in the control.
///
/// The two SAMPLE edges are located from the fill side — the first column right of the web
/// view's left edge, and the first row below the reference band, that stops being the box's
/// own fill. That is forced rather than chosen: the box carries an outset shadow which is
/// NEITHER colour, so a scan for the preview's side arriving reports an edge several lines
/// past the surface and puts pixels the box never painted inside R.
/// [`PICKOVER_EDGE_MIN_NON_FILL_PX`] carries the threshold those two scans use and the
/// rounded corner it exists for.
///
/// The fill they scan for is the colour assertion 4 read out of the sample and proved
/// absent from the control, so R's right and bottom edges are where the BOX's surface
/// stops rather than where some flat colour does.
///
/// At the pinned output size, with the web view reaching its pane's left edge and its
/// strip, R's left and top edges are 767 and 139 by derivation, and its located right and
/// bottom edges about 1065 and 471. A row scan of a kept sample capture read the selected
/// row across S's columns in R's top dozen rows or so, so S starts just below it and ends
/// about 1053 and 459. The control's dark fraction and heading ink, under
/// [`PICKOVER_CONTROL_MIN_DARK_FRACTION`] and [`PICKOVER_CONTROL_MIN_INK_PX`], are read on
/// this S.
///
/// S is constructed only AFTER both halves of assertion 6 have passed, and the ordering
/// is load-bearing rather than tidy: with the box painted below the window overlay's main
/// child, `box_right == web_left`, so
/// an inset taken any earlier gives `x1 < x0` and panics on the underflow inside
/// `SampleRect::pixels` in place of assertion 6's diagnostic. Clearing the 200-pixel
/// floors is what makes the two subtractions unconditionally safe.
///
/// Nothing in `overlay_list.rs` is read to get there, and nothing in `src/` changes for this
/// smoke to exist. That property is worth keeping: a test that imported the box's
/// geometry would assert that the box is where its own constants put it.
///
/// Assertion 9 reads neither rectangle, and deliberately: the box measures 600 x 400
/// whatever its rows do, so no reading of R or S is an observable of the row metrics.
/// S's top follows the selected row's bottom, but no reading of S tells the row's height,
/// and with no row padding the row ends above `web_top` by derivation, which leaves S at R's top. It
/// scans [`pickover_fill_reference_band`]'s columns UPWARD from that band instead, and its
/// region is bounded by the box rather than by a literal — see the comment at the
/// assertion for the walk and what stops it.
///
/// ## The pair is what discriminates, and neither capture may be dropped
///
/// The property under test is GTK's composition rather than a line of this crate's
/// code, so no small edit disables it cleanly and there is no clever falsifier to
/// build the smoke around. What there is instead is a control: the SAME rectangle,
/// read on a frame with no overlay open, must be the preview — a floor of the
/// document's background AND a floor of its heading's ink. Without it the sample half
/// is satisfied by any box drawn anywhere over anything, including over a web view
/// that never rendered.
///
/// ## Assertions, classified
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | `status.success()` | precondition — the cage scenario ran to completion |
/// | 2 | both PNGs present, each decoding at exactly `CAGE_OUTPUT_W_EXPECTED` x `CAGE_OUTPUT_H_EXPECTED` | precondition — and what makes every derived rectangle below mean what it says |
/// | 3 | `tabpagebuflist()`, sorted, is the preview scratch plus the other file | precondition — a preview pane exists and exactly two panes do, established BEFORE either capture |
/// | 4 | the reference band is ONE colour in the sample, that colour appears ZERO times in the same band in the control, and it is none of [`PREVIEW_DARK_BG`], [`PICKOVER_HEADING_INK`] or [`PICKOVER_UNSTYLED_FILL`] | precondition in its first two halves — they make the fill EMPIRICAL rather than a pinned theme value, and say the colour belongs to the box rather than to the pane under it — and **discriminator** in the unstyled-fill half, which is the only reading in this binary that separates "the overlay stylesheet resolved" from "an opaque widget under the box painted something" |
/// | 5 | the web view's left edge and the box's right and bottom edges are locatable | precondition — the view's left in the control by the separator ending the preview's colour, the box's right and bottom in the sample by its own fill leaving |
/// | 6 | R — the TRUE overlap, before any inset — spans at least [`PICKOVER_MIN_OVERLAP_W_PX`] columns and [`PICKOVER_MIN_OVERLAP_H_PX`] rows | **discriminator, geometrical** — the box's VISIBLE surface reaches into the web view's own columns and rows at all. Passing it is also what makes S's subtraction safe, which is why S is built after this row rather than before it |
/// | 7 | in the CONTROL, S is at least [`PICKOVER_CONTROL_MIN_DARK_FRACTION`] `PREVIEW_DARK_BG` and carries at least [`PICKOVER_CONTROL_MIN_INK_PX`] [`PICKOVER_HEADING_INK`] pixels | **paired control** — S really is inside a web view that really rendered the document; the editor reads the same background, so the ink floor is what says so. Without it the sample half holds over a blank pane. It reads S and not R because assertion 8 reads S: a control over a different rectangle would not cover the region the discriminator samples. |
/// | 8 | in the SAMPLE, S holds EXACTLY zero `PREVIEW_DARK_BG`, EXACTLY zero [`PICKOVER_HEADING_INK`], and at least [`PICKOVER_SAMPLE_MIN_FILL_FRACTION`] of the fill colour assertion 4 read back | **discriminator** — the fully-occluded part of the overlap is the picker's surface and nothing of the preview survives in it |
/// | 9 | in the SAMPLE, the run of [`PICKOVER_ROW_HIGHLIGHT`] rows inside the box is at least [`PICKOVER_MIN_SELECTED_ROW_H_PX`] rows tall | **discriminator** — the SELECTED ROW is menu-sized, which is the half of the overlay appearance no other assertion here reads. Assertion 4's fill inequality sees the box's surface and is satisfied whatever the rows measure |
///
/// ## The conventions it obeys
///
/// A fresh temp working directory ([`make_temp_cwd`], mandatory — the captive Neovim's
/// swap directory is keyed on it); [`require_smoke_env`]'s cage slot and runtime directory for the whole body; one `sh -c`
/// string through [`cage_command`], the single environment helper and the only place
/// the compositor is spawned; a config directory of its own pinning the appearance the
/// colours it asserts are measured at; and two exit codes naming two causes.
///
/// It asserts no OCR term, so it contributes no row to `ASSERTED_OCR_TERMS`, and its
/// three files have no `RELAUNCH_FIXTURE_NAMES` row.
#[test]
fn file_picker_covers_the_live_preview_under_cage() {
    const SMOKE: &str = "file_picker_covers_the_live_preview_under_cage";
    const CONTROL_LABEL: &str = "the control capture (preview live, no overlay)";
    const SAMPLE_LABEL: &str = "the sample capture (file picker open)";

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");

    // A fresh temp cwd, mandatory: the captive Neovim's swap directory is keyed on it.
    let cwd = make_temp_cwd();
    let source_body = format!("{PICKOVER_SOURCE_HEADING}\n\n{PICKOVER_SOURCE_PARAGRAPH}");
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[
            (PICKOVER_SOURCE_FILE, source_body.as_str()),
            (PICKOVER_OTHER_FILE, PICKOVER_OTHER_HEADING),
        ],
    );
    let heading_ink = seed_pickover_heading(&smoke_state_dir(&cwd));

    // Its own config at a forced dark appearance: the asserted colours are Neovim's dark ones, so a
    // re-pin of the shared seeded value would sample a light document while still finding edges.
    let config = smoke_config_dir_at(
        &cwd,
        PICKOVER_SUFFIX,
        SMOKE_FONT_PT,
        APPEARANCE_FORCED_DARK,
        None,
    );

    let control_png = runtime_dir.join(PICKOVER_CONTROL_PNG_NAME);
    let sample_png = runtime_dir.join(PICKOVER_SAMPLE_PNG_NAME);
    let wins = runtime_dir.join(PICKOVER_WINS_NAME);
    for path in [&control_png, &sample_png, &wins] {
        clear_evidence(path, SMOKE);
    }

    let mut cmd = cage_command(PICKOVER_SCENARIO, &cwd, &runtime_dir);
    cmd.env("WOLF_BIN", bin)
        // Chained AFTER `cage_command`, deliberately winning over the shared config
        // directory it set — the code-highlight smoke's precedent.
        .env("WOLF_CONFIG_DIR", &config)
        .env("SRC_FILE", PICKOVER_SOURCE_FILE)
        .env("OTHER_FILE", PICKOVER_OTHER_FILE)
        .env("PREVIEW_QUERY", PREVIEW_QUERY)
        .env("PICKER_QUERY", PICKOVER_QUERY)
        .env("OUT_PNG_CONTROL", &control_png)
        .env("OUT_PNG_SAMPLE", &sample_png)
        .env("WINS", &wins);

    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless picker-over-preview scenario");

    // --- Assertion 1 (precondition): the scenario ran to completion -----------
    assert!(
        status.success(),
        "{SMOKE}: the cage picker-over-preview scenario exited unsuccessfully ({status}). Exit 11: \
         the app died before it was ready for input, which is a LAUNCH failure and says nothing \
         about the picker or the preview. Exit 14: the window-list readback never appeared at {} — \
         keys are not reaching Neovim, or the typed Ex command did not execute, so this is a \
         keyboard failure rather than a compositing one and the keyboard-only smokes are where to \
         look first. Codes 12 and 13 do not exist here on purpose: nothing in this smoke depends on \
         a clean exit, and the picker is still open when the scenario kills the app. Any OTHER \
         status is `grim` or `wtype` failing under `set -eu`. Note this assertion says nothing \
         about whether a preview ever opened or whether the picker ever appeared — the scenario \
         exits 0 whatever either of them did.",
        wins.display()
    );

    // Assertion 2 (precondition): presence first, so "grim wrote nothing" is not a decode error.
    assert_png_present(SMOKE, &control_png);
    assert_png_present(SMOKE, &sample_png);
    let control = decode_capture(&control_png, SMOKE, CONTROL_LABEL);
    let sample = decode_capture(&sample_png, SMOKE, SAMPLE_LABEL);

    // Assertion 3 (precondition): Neovim's buffer names, written before either `grim` and read before
    // any pixel, since a non-preview pane fails assertion 7 for nothing.
    let want_windows = {
        let mut want = vec![
            format!("{PREVIEW_READBACK_PREFIX}{PICKOVER_SOURCE_FILE}"),
            PICKOVER_OTHER_FILE.to_string(),
        ];
        want.sort();
        want
    };
    let got_windows = read_window_buffer_names(&wins, SMOKE);
    assert_eq!(
        got_windows, want_windows,
        "{SMOKE}: after the Preview leg the captive Neovim's windows hold {got_windows:?}, not \
         {want_windows:?} (both sorted, so window order is not the subject). Entries naming \
         {PICKOVER_SOURCE_FILE:?} and {PICKOVER_OTHER_FILE:?} with NO preview scratch mean no \
         preview was bound at all — the palette dispatched nothing, `shell::perform` has no \
         `OpenPreview` arm, or the {PREVIEW_QUERY:?} query matched no row. A SINGLE entry means the \
         `<C-w>v` split never happened, so the in-place bind replaced the window's only pane \
         and the preview is not where every rectangle below \
         assumes it is. THREE entries mean it split twice. The whole geometry below is derived on \
         the assumption of exactly two side-by-side panes with the preview in the RIGHT one, so \
         none of it means anything until this holds."
    );

    // Assertion 4 (precondition): the fill colour, read from a uniform band absent from the control.
    // See notes/crates/wolf-gnome/tests/smoke_headless/preview_picker.rs.md#picker-fill-colour
    let reference = pickover_fill_reference_band();
    let (area_x, _, area_w, _) = preview_theme_pane_area();
    let pane_left = pixel_index(area_x, "the pane area's left edge");
    let pane_mid_x = pixel_index(area_x + area_w / 2.0, "the pane area's horizontal midpoint");
    assert!(
        reference.x0 >= pane_left
            && reference.x1 <= pane_mid_x
            && reference.x0 < reference.x1
            && reference.y0 < reference.y1
            && reference.x1 <= control.width
            && reference.y1 <= control.height,
        "{SMOKE}: the fill-colour reference band {reference:?} is degenerate, or is no longer \
         inside the EDITOR half of the pane area (columns {pane_left}..{pane_mid_x}, derived from \
         CAGE_OUTPUT_*_EXPECTED and OVERLAY_ORIGIN_*_EXPECTED), or falls outside the {}x{} capture. \
         The band must sit over the editor pane: that is what makes its CLOSED reading zero, and a \
         band that drifted into the preview half would read the document's background as the \
         picker's fill. Re-derive it against a retained capture; do not nudge the literals to make \
         a run pass.",
        control.width,
        control.height
    );

    let fill = sample.pixel(reference.x0, reference.y0);
    let fill_hits = sample.count_exactly(reference, fill);
    let control_fill_hits = control.count_exactly(reference, fill);
    eprintln!(
        "{SMOKE} readings: fill {fill:?}; reference band {reference:?}, {} pixels; fill hits \
         {fill_hits} in the sample, {control_fill_hits} in the control",
        reference.pixels()
    );
    assert_eq!(
        fill_hits,
        reference.pixels(),
        "{SMOKE}: in {SAMPLE_LABEL}, only {fill_hits} of the reference band {reference:?}'s {} \
         pixels are {fill:?} — the colour at its own top-left corner — so the band is not one flat \
         surface and no single pixel of it can stand for the picker's fill. A count near zero means \
         the picker box is not covering this band at all: either the chord never opened it, or the \
         box moved. A count that is a large FRACTION of the band means the band straddles an edge \
         — the box's own boundary, or a list row's highlight reaching further down than it did — \
         and the band is what to re-derive, not this assertion. Captures kept at {} and {}.",
        reference.pixels(),
        control_png.display(),
        sample_png.display()
    );

    assert_eq!(
        control_fill_hits,
        0,
        "{SMOKE}: the colour {fill:?} read out of {SAMPLE_LABEL} also appears {control_fill_hits} \
         times inside the SAME band {reference:?} of {CONTROL_LABEL}, where no overlay is open. It \
         is therefore not the picker's surface but something the window draws either way, and \
         assertion 8 below would be satisfied by a frame in which the picker never appeared. Two \
         causes read IDENTICALLY here, and only the retained PNGs separate them. Either the chord \
         did not open the box in the sample run, so both captures show the editor pane — check \
         that Ctrl+Shift+O still reaches `win.go-to-file`. Or the box opened and is painted under \
         something that hides it everywhere: a box painted below the window overlay's main child \
         reads the editor pane's own `(20, 22, 27)` here in BOTH captures, indistinguishable from a chord that never arrived except by looking for the box in the \
         sample PNG. Captures kept at {} and {}.",
        control_png.display(),
        sample_png.display()
    );

    assert_ne!(
        fill, PREVIEW_DARK_BG,
        "{SMOKE}: the picker's fill colour read back as {fill:?}, which is exactly PREVIEW_DARK_BG \
         — the previewed document's own background. The two colours must differ or assertion 8's \
         'zero PREVIEW_DARK_BG' and 'a floor of fill' halves are the same statement negated, and \
         the smoke could not distinguish a box that covers the preview from one that does not."
    );
    assert_ne!(
        fill, heading_ink,
        "{SMOKE}: the picker's fill colour read back as {fill:?}, which is exactly \
         PICKOVER_HEADING_INK — the rendered heading's own colour. Assertion 8 counts both inside \
         one rectangle, so they must differ for its zero-ink half to mean anything."
    );
    assert_ne!(
        fill,
        PICKOVER_UNSTYLED_FILL,
        "{SMOKE}: the overlay box's surface read back as {fill:?}, which is exactly \
         PICKOVER_UNSTYLED_FILL — the `GtkListBox`'s own `@view_bg_color`, the colour the box \
         paints when `overlay_style::apply` reaches it with nothing. The overlay stylesheet is \
         what turns that list background transparent so the box's own `@popover_bg_color` surface \
         shows through, so reading the list's colour here means the chrome was never applied: the \
         provider did not install, the `wolf-overlay` class did not land on this box, or the \
         stylesheet failed to parse before its background declaration. Every other half of this \
         assertion holds in that state — the band is uniform and the colour is absent from the \
         control, because the list widget is opaque either way — and so does assertion 8, which is \
         why this inequality exists at all: without it the smoke measures 'an opaque box covers \
         the preview' and nothing about the overlay chrome. Read the other way round, this is a \
         libadwaita value rather than one this crate owns, so a libadwaita that re-tinted \
         `@view_bg_color` would make this line stop discriminating rather than fail — check that \
         first if the overlay chrome regresses and this smoke stays green. Captures kept at {} and \
         {}.",
        control_png.display(),
        sample_png.display()
    );

    // Assertion 5 (precondition): each edge of R from the capture where it shows; the sample's by the
    // fill leaving, since the shadow is neither colour. See PICKOVER_EDGE_MIN_NON_FILL_PX.
    let preview_columns = preview_theme_preview_columns();
    let (_, editor_x1) = preview_theme_editor_columns();
    let (band_y0, band_y1) = preview_theme_band_rows();

    // The view's top is its strip's bottom; its left is located, the separator beside it.
    let (_, area_y, _, _) = preview_theme_pane_area();
    let web_top = pixel_index(
        area_y + smoke_strip_layout(&cell_metrics_for_smoke()).height,
        "the web view's top edge",
    );
    let interior = control.pixel(preview_columns.0, band_y0);
    let interior_column = |x: usize| (band_y0..band_y1).all(|y| control.pixel(x, y) == interior);
    let web_left = (editor_x1..=preview_columns.0)
        .rev()
        .take_while(|&x| interior_column(x))
        .last()
        .filter(|&x| x > editor_x1)
        .unwrap_or_else(|| {
            panic!(
                "{SMOKE}: in {CONTROL_LABEL}, no column run leftwards from the preview band's first \
                 column ({}) is uniformly the colour {interior:?} the preview shows there across \
                 rows {band_y0}..{band_y1} and stops at a column that is not, short of the editor \
                 band's last column ({editor_x1}), so the web view's own left edge could not be \
                 located and R has no left. The column at {} itself not uniform: ink reaches the \
                 lower half of the pane, so the document grew — shorten PICKOVER_SOURCE_PARAGRAPH. \
                 The run reaching the editor band: the `gtk::Paned` separator no longer differs \
                 from the colour on both sides of it. Capture kept at {}.",
                preview_columns.0,
                preview_columns.0,
                control_png.display()
            )
        });

    let box_right = sample
        .first_column_past_surface(
            SampleRect {
                x0: web_left,
                x1: sample.width,
                y0: reference.y0,
                y1: reference.y1,
            },
            fill,
            PICKOVER_EDGE_MIN_NON_FILL_PX,
        )
        .unwrap_or_else(|| {
            panic!(
                "{SMOKE}: in {SAMPLE_LABEL}, no column between the web view's left edge \
                 ({web_left}) and the right edge of the {}-wide capture carries as many as \
                 {PICKOVER_EDGE_MIN_NON_FILL_PX} pixels that are not the box's fill {fill:?} \
                 across rows {}..{}, so the box's own right edge could not be located and R has no \
                 right. What that means is that the box's surface never stops before the output \
                 does: it would have to be wide enough to reach the right edge of the screen, \
                 which no `overlay_list::PANEL_WIDTH` this window can be laid out at allows. A colour that \
                 the whole pane paints would read this way too, but assertion 4 above has already \
                 excluded it by finding this colour nowhere in the control. Capture kept at {}.",
                sample.width,
                reference.y0,
                reference.y1,
                sample_png.display()
            )
        });

    // Assertion 6: before the bottom-edge scan, which panics on an empty column range;
    // this width reads 0 when the box is on screen but not over the preview.
    let overlap_w = box_right.saturating_sub(web_left);
    eprintln!(
        "{SMOKE} readings: web top {web_top}; web left {web_left}, the preview interior \
         {interior:?}; box right {box_right}; overlap width {overlap_w}"
    );
    assert!(
        overlap_w >= PICKOVER_MIN_OVERLAP_W_PX,
        "{SMOKE}: the picker box's visible surface spans only {overlap_w} column(s) inside the web \
         view (its right edge located at {box_right}, the view's left edge at {web_left}), fewer \
         than the {PICKOVER_MIN_OVERLAP_W_PX} floor; the derived span is 298. A reading of ZERO is \
         the named one and it means the box's visible right edge coincides with the web view's \
         left edge — the preview is painted OVER the box rather than under it, so the box stops \
         being visible exactly where the view begins. A box that is on screen NOWHERE reads 0 here \
         too, which is why assertion 4 above, where such a build reddens first, is what tells the \
         two apart. A small non-zero reading means the box \
         moved left, or the view moved right, and the two barely meet — or that something inside \
         the box paints across the rows this edge is scanned on, which stops the fill-side scan \
         early and reads as a box narrower than it is. The retained PNG separates the three. None \
         of them is answered by lowering this floor. Captures kept at {} and {}.",
        control_png.display(),
        sample_png.display()
    );

    let box_bottom = sample
        .first_row_past_surface(
            (web_left, box_right),
            (reference.y1, band_y1),
            fill,
            PICKOVER_EDGE_MIN_NON_FILL_PX,
        )
        .unwrap_or_else(|| {
            panic!(
                "{SMOKE}: in {SAMPLE_LABEL}, no row between {} and {band_y1} carries as many as \
                 {PICKOVER_EDGE_MIN_NON_FILL_PX} pixels that are not the box's fill {fill:?} \
                 across columns {web_left}..{box_right}, so the box's own bottom edge could not be \
                 located and R has no bottom. The box would have to extend past row {band_y1} — \
                 well beyond the box's located bottom edge — or the pane below it would have to be painting the \
                 box's own colour. A box whose bottom edge is ABOVE row {} cannot read this way: \
                 the reference band spans rows {}..{}, so a box that short leaves the band \
                 straddling its own boundary and assertion 4 fires on it long before this scan \
                 sees it. Capture kept at {}.",
                reference.y1,
                reference.y1,
                reference.y0,
                reference.y1,
                sample_png.display()
            )
        });

    let overlap_h = box_bottom.saturating_sub(web_top);
    eprintln!("{SMOKE} readings: box bottom {box_bottom}; overlap height {overlap_h}");
    assert!(
        overlap_h >= PICKOVER_MIN_OVERLAP_H_PX,
        "{SMOKE}: the picker box's visible surface spans only {overlap_h} row(s) inside the web \
         view (its bottom edge located at {box_bottom}, the view's top edge at {web_top}), fewer \
         than the {PICKOVER_MIN_OVERLAP_H_PX} floor; the derived span is 332. ZERO means the box \
         ends at or above where the view begins, so the two do not overlap vertically at all. A \
         small non-zero reading means the box got shorter, or the web view starts lower down the \
         pane than it did. Captures kept at {} and {}.",
        control_png.display(),
        sample_png.display()
    );

    // S is R inset past the rounded corner and started below the selected row, so it holds one
    // colour; shared by assertions 7 and 8. Built after 6, whose 200 px spans keep it in range.
    let sampled_x1 = box_right - PICKOVER_CORNER_INSET_PX;
    let sampled_y1 = box_bottom - PICKOVER_CORNER_INSET_PX;
    let sampled_y0 = (web_top..sampled_y1)
        .find(|&y| {
            !(web_left..sampled_x1).any(|x| {
                rgb_within(
                    sample.pixel(x, y),
                    PICKOVER_ROW_HIGHLIGHT,
                    PICKOVER_ROW_HIGHLIGHT_TOLERANCE,
                )
            })
        })
        .unwrap_or(sampled_y1);
    let sampled = SampleRect {
        x0: web_left,
        x1: sampled_x1,
        y0: sampled_y0,
        y1: sampled_y1,
    };
    assert!(
        sampled.y0 < sampled.y1,
        "{SMOKE}: in {SAMPLE_LABEL}, every row of the overlap from the web view's top ({web_top}) \
         down to {sampled_y1} carries a pixel of the selected row's PICKOVER_ROW_HIGHLIGHT = \
         {PICKOVER_ROW_HIGHLIGHT:?} across columns {web_left}..{sampled_x1}, so the sampled \
         rectangle {sampled:?} has no rows. A row scan of a kept sample read the selected row in R's \
         top dozen rows or so, and S starts below it. A whole overlap that scans as the selected row means the box's own fill resolved to \
         the selection colour — the reading assertion 9 calls far above its floor — which is a finding \
         about the overlay stylesheet, not about where the box is painted. Captures kept at {} and \
         {}.",
        control_png.display(),
        sample_png.display()
    );
    assert!(
        sampled.x1 <= control.width
            && sampled.y1 <= control.height
            && sampled.x1 <= sample.width
            && sampled.y1 <= sample.height,
        "{SMOKE}: the sampled rectangle {sampled:?} runs off the edge of a capture (control {}x{}, \
         sample {}x{}). Its top and left are located from the pixels of one capture and its right \
         and bottom from the other's, then pulled in, so this means a located edge is past the far \
         side of the other capture — which cannot happen while both decode at the same pinned \
         size, and assertion 2 has already checked that.",
        control.width,
        control.height,
        sample.width,
        sample.height
    );

    // Assertion 7 (paired control): S is a live preview, so 8 is not vacuous. Two floors, since a blank
    // view and the editor both satisfy "dark"; it reads S because assertion 8 does.
    let control_dark = control.count_exactly(sampled, PREVIEW_DARK_BG);
    let control_dark_fraction = band_fraction(
        control_dark,
        sampled.pixels(),
        "the control capture's dark-background fraction",
    );
    let control_ink = control.count_exactly(sampled, heading_ink);
    eprintln!(
        "{SMOKE} readings: sampled {sampled:?}, {} pixels; control dark fraction \
         {control_dark_fraction:.4}, control ink {control_ink}",
        sampled.pixels()
    );
    assert!(
        control_dark_fraction >= PICKOVER_CONTROL_MIN_DARK_FRACTION,
        "{SMOKE}: in {CONTROL_LABEL}, only {control_dark_fraction:.4} of the sampled rectangle \
         {sampled:?} ({} pixels) is PREVIEW_DARK_BG = {PREVIEW_DARK_BG:?}, below the \
         {PICKOVER_CONTROL_MIN_DARK_FRACTION} floor. This is the CONTROL half of the pair, and \
         its failure means the rectangle is not over the page's background, Normal's — so the \
         sample half below, which was not evaluated, would have proved nothing whatever it read. \
         A rectangle over the editor reads the same background, so this floor does not say the \
         rectangle is the preview; the ink floor below does. Two readings, told apart by the size \
         of the number. Near ZERO: the page or the view shows another colour, such as its \
         palette's own background or WebKit's white. Somewhat below the floor: the document grew \
         and its ink now fills rows this rectangle spans — shorten PICKOVER_SOURCE_PARAGRAPH \
         rather than lowering the floor. Captures kept at {} and {}.",
        sampled.pixels(),
        control_png.display(),
        sample_png.display()
    );

    assert!(
        control_ink >= PICKOVER_CONTROL_MIN_INK_PX,
        "{SMOKE}: in {CONTROL_LABEL}, the sampled rectangle {sampled:?} carries only {control_ink} \
         pixels that are exactly PICKOVER_HEADING_INK = {heading_ink:?}, below the \
         {PICKOVER_CONTROL_MIN_INK_PX} floor; the measurement is over a thousand. The \
         dark-background floor above passed, which a blank view and the editor pane both read, so \
         this count is what says the rectangle is a rendered preview. A count of ZERO is the named \
         reading: core pushed no body, so the pane loaded an empty page, or the document rendered \
         without its heading, or the rectangle is not over the preview at all. That is the state \
         this control exists to rule out, because a picker box drawn over a blank view satisfies \
         every sample-side reading below. A SMALL non-zero count instead means the heading \
         rendered but is narrower or shorter than measured — a fixture change, and the answer is \
         to restore an eleven-letter `h1`, never to lower this floor. Captures kept at {} and {}.",
        control_png.display(),
        sample_png.display()
    );

    // Assertion 8: exact zeros, as S skips the shadow, the corner and the selected
    // row, so it holds one colour. Measured none, none and all fill.
    let sample_dark = sample.count_exactly(sampled, PREVIEW_DARK_BG);
    let sample_ink = sample.count_exactly(sampled, heading_ink);
    let sample_fill = sample.count_exactly(sampled, fill);
    let sample_fill_fraction = band_fraction(
        sample_fill,
        sampled.pixels(),
        "the sample capture's picker-fill fraction",
    );
    eprintln!(
        "{SMOKE} readings: sample dark {sample_dark}, sample ink {sample_ink}, sample fill \
         fraction {sample_fill_fraction:.4}"
    );
    assert!(
        sample_dark == 0
            && sample_ink == 0
            && sample_fill_fraction >= PICKOVER_SAMPLE_MIN_FILL_FRACTION,
        "{SMOKE}: in {SAMPLE_LABEL}, the sampled rectangle {sampled:?} ({} pixels) reads \
         {sample_dark} pixels of PREVIEW_DARK_BG = {PREVIEW_DARK_BG:?} (needs exactly 0), \
         {sample_ink} pixels of PICKOVER_HEADING_INK = {heading_ink:?} (needs exactly 0), \
         and {sample_fill_fraction:.4} of the picker's own fill {fill:?} (needs >= \
         {PICKOVER_SAMPLE_MIN_FILL_FRACTION}). The measurements are none, none and all \
         of it. This rectangle is the overlap trimmed on its right and bottom by \
         PICKOVER_CORNER_INSET_PX = {PICKOVER_CORNER_INSET_PX}, which puts the box's rounded \
         corner outside it, and started below the selected row, whose PICKOVER_ROW_HIGHLIGHT is \
         the box's surface but not its fill. S must hold one colour, and so it holds the fill and \
         nothing else. Assertion 7 \
         above passed, so this rectangle IS a live preview with the document rendered in it, and \
         the only question left is what covers it.\n\
         The named cause is the picker box no longer painting above the preview pane's web view. \
         The three transient overlays are children of the WINDOW-level `gtk::Overlay` while a \
         preview's `webkit6::WebView` is a child of the PANE's own overlay, and it is the ordering \
         between those two that this reading is about — check `OverlayList::build`'s \
         `overlay.add_overlay(&panel)` and `pane_view`'s `p.host.add_overlay(&view)` before \
         anything else.\n\
         Three readings, told apart by which of the three numbers moved. Dark near the rectangle's \
         full size with the fill near zero: the preview is painted over the box entirely. A partial \
         dark count with a partial fill fraction: the box is above the view for part of the \
         rectangle only, which is what a WebKit rendering through its own Wayland SUBSURFACE would \
         look like — that is `notes/wolf-gnome/window-structure.md`'s named residual risk, \
         measured NOT to fire on this \
         stack even against a deliberately promoted compositing layer, so a reading of this shape \
         is a finding worth recording rather than a threshold to retune. Both zeros holding with \
         the fill fraction low: the box is on top but is drawing something other than its flat \
         surface across the rectangle — a second list row below the selected one is one benign \
         version, and PICKOVER_QUERY is what controls the row count; a stylesheet whose `border-radius` grew \
         past PICKOVER_CORNER_INSET_PX is the other, and it shows as a bite out of this \
         rectangle's bottom-right corner in the retained PNG, answered by re-typing that constant \
         from the stylesheet. Neither is answered by lowering \
         PICKOVER_SAMPLE_MIN_FILL_FRACTION. Captures kept at {} and {}.",
        sampled.pixels(),
        control_png.display(),
        sample_png.display()
    );

    // Assertion 9: the selected row is menu-sized, reading `list > row`'s padding.
    // See notes/crates/wolf-gnome/tests/smoke_headless/preview_picker.rs.md#picker-selected-row-scan
    let mut walk_stopped_at = 0;
    let mut selected_row_h = 0;
    let mut run = 0;
    for y in (0..reference.y0).rev() {
        let highlight_px = (reference.x0..reference.x1)
            .filter(|&x| {
                rgb_within(
                    sample.pixel(x, y),
                    PICKOVER_ROW_HIGHLIGHT,
                    PICKOVER_ROW_HIGHLIGHT_TOLERANCE,
                )
            })
            .count();
        let fill_px = (reference.x0..reference.x1)
            .filter(|&x| sample.pixel(x, y) == fill)
            .count();
        // `highlight_px == 0`, not a threshold, so one blended boundary row cannot end the walk early.
        if fill_px < PICKOVER_ROW_CLASSIFY_MIN_PX && highlight_px == 0 {
            walk_stopped_at = y + 1;
            break;
        }
        if highlight_px >= PICKOVER_ROW_CLASSIFY_MIN_PX {
            run += 1;
            selected_row_h = selected_row_h.max(run);
        } else {
            run = 0;
        }
    }

    eprintln!(
        "{SMOKE} readings: selected row {selected_row_h} rows; walk left the box at row \
         {walk_stopped_at}"
    );
    assert!(
        selected_row_h >= PICKOVER_MIN_SELECTED_ROW_H_PX,
        "{SMOKE}: in {SAMPLE_LABEL}, the picker's selected list row measures \
         {selected_row_h} row(s) of PICKOVER_ROW_HIGHLIGHT = {PICKOVER_ROW_HIGHLIGHT:?}, within \
         {PICKOVER_ROW_HIGHLIGHT_TOLERANCE} per channel, across columns {}..{}, below the \
         {PICKOVER_MIN_SELECTED_ROW_H_PX} floor. The measurements are \
         over thirty rows with `padding: 8px 10px` on `list > row` in \
         `overlay_style::OVERLAY_CSS_DATA`, and the low twenties with that one declaration removed. The walk ran up from row {} and left the box \
         at row {walk_stopped_at}. Four readings, told apart by the number.\n\
         ZERO is the reading to check FIRST, because it is the one that is not about this crate: \
         the selection colour belongs to libadwaita, so a release that re-tints `:selected` \
         matches no pixel here while the padding is exactly as declared. Its other causes are a \
         query that matched no file — PICKOVER_QUERY is {PICKOVER_QUERY:?} and must match exactly \
         one — and a list that ended up with no row selected, and the retained PNG separates all \
         three at a glance.\n\
         A reading in the low twenties is the named regression and the only one this assertion exists for: the \
         row is selected and drawn, and only the menu-sized padding is gone, so the list packs \
         its rows the way a plain `GtkListBox` does rather than the way a menu does.\n\
         A reading between that and this floor means the padding reached the row partially — the \
         wrong axis, or a `list > row` selector that stopped matching. A reading far ABOVE thirty-odd \
         means what the run found is not a row at all: if the box's own fill ever resolved to the \
         selection colour the whole empty area below the row would join the run and this would \
         read in the hundreds, which is a finding about the stylesheet rather than about the \
         padding. None of the four is answered by lowering this floor. Captures kept at {} and \
         {}.",
        reference.x0,
        reference.x1,
        reference.y0,
        control_png.display(),
        sample_png.display()
    );
}

/// [`rgb_within`] at [`PICKOVER_ROW_HIGHLIGHT_TOLERANCE`] admits the selected-row colour
/// GSK's cairo renderer draws, and refuses every colour assertion 9's walk must not
/// count as the row.
///
/// ## What it closes
///
/// [`file_picker_covers_the_live_preview_under_cage`]'s assertion 9 finds the selected
/// row by [`PICKOVER_ROW_HIGHLIGHT`], measured under GL, and a host without GL draws
/// that row one step lower on every channel. An exact comparison fails the smoke there
/// with a height of zero while the padding it is about is exactly as declared; a
/// comparison loose on one channel, or one-sided, counts colours that are not the row.
/// A smoke run sees one renderer per host, so neither edge is visible from it.
///
/// ## What it checks
///
/// A table against [`PICKOVER_ROW_HIGHLIGHT`], every row asserted in both argument
/// orders and every failing row reported together:
///
/// - the cairo reading `(53, 73, 100)` is within;
/// - `(53, 73, 99)`, `(52, 74, 101)` and `(54, 72, 101)`, each two steps off on one
///   channel, are not;
/// - the picker box's fill `(54, 54, 58)` is not.
///
/// ## What it needs
///
/// No environment at all: no compositor, no [`require_smoke_env`], no subprocess.
#[test]
fn row_highlight_tolerance_admits_the_cairo_reading_and_nothing_near() {
    const GUARD: &str = "row_highlight_tolerance_admits_the_cairo_reading_and_nothing_near";
    // (other colour, whether it must count as the selected row, what it is)
    let table: [(Rgb8, bool, &str); 5] = [
        (
            (53, 73, 100),
            true,
            "the row as GSK's cairo renderer draws it",
        ),
        ((53, 73, 99), false, "two steps off on blue"),
        ((52, 74, 101), false, "two steps off on red"),
        ((54, 72, 101), false, "two steps off on green"),
        ((54, 54, 58), false, "the picker box's own fill"),
    ];

    let mut wrong = Vec::new();
    for (other, want, what) in table {
        let forward = rgb_within(
            PICKOVER_ROW_HIGHLIGHT,
            other,
            PICKOVER_ROW_HIGHLIGHT_TOLERANCE,
        );
        let reverse = rgb_within(
            other,
            PICKOVER_ROW_HIGHLIGHT,
            PICKOVER_ROW_HIGHLIGHT_TOLERANCE,
        );
        if forward != want || reverse != want {
            wrong.push(format!(
                "{other:?} ({what}): want {want}, got {forward} as the second argument and \
                 {reverse} as the first"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{GUARD}: rgb_within against PICKOVER_ROW_HIGHLIGHT = {PICKOVER_ROW_HIGHLIGHT:?} at \
         PICKOVER_ROW_HIGHLIGHT_TOLERANCE = {PICKOVER_ROW_HIGHLIGHT_TOLERANCE} classifies these \
         wrongly: {wrong:#?}\n\
         The cairo row refused means the picker-over-preview smoke's assertion 9 reads a height \
         of zero on every host without GL. A two-step row admitted means the tolerance grew or \
         one channel is not compared, so a re-tinted `:selected` would pass as the row. A row \
         right in one order and wrong in the other means the comparison is one-sided. The fill \
         admitted means the box's empty area would join the selected row's run. Fix \
         `rgb_within` or the tolerance; if PICKOVER_ROW_HIGHLIGHT was re-measured, re-derive \
         these rows from the new value."
    );
}
