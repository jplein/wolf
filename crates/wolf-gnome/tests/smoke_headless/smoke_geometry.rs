//! The window geometry every pixel target derives from: the cage output, the probe point,
//! the pane and overlay origins, the tab bar's height and the cell the app measures, the
//! checks that a probe click and an injected point agree with them, and the guard that the
//! column cap cannot bind.

use super::*;

/// Cage output WIDTH, in pixels, that smoke B derives its button click against.
///
/// Measured in the run that measured [`PANE_ORIGIN_X_EXPECTED`]. It is pinned here — and NOT merely
/// assumed — because the button point has to be computed BEFORE `cage` is spawned, while the
/// authoritative extents only reach the Rust side afterwards, on the helper's `ready` line. Smoke B
/// therefore reads the real extents with [`read_output_extents`] after the run and asserts they
/// equal these constants, so a changed output size fails loudly with a message that names the
/// consequence instead of silently retargeting a click.
pub(crate) const CAGE_OUTPUT_W_EXPECTED: i64 = 1280;

/// Cage output HEIGHT, in pixels. See [`CAGE_OUTPUT_W_EXPECTED`].
pub(crate) const CAGE_OUTPUT_H_EXPECTED: i64 = 720;

// Pointer smokes: every target is relative to a probed cell and asserted as a delta, so no origin
// constant matters; `assert_probe_cell_and_pane_origin` fails loudly on geometry drift.

/// x of the point every pointer smoke probes first, in absolute OUTPUT pixels
/// (`zwlr_virtual_pointer_v1.motion_absolute` takes output pixels; there is no CSD
/// or surface offset under cage — `motion 640 360` was measured arriving at the GTK
/// client as surface-local `640.00000000, 360.00000000`).
///
/// MEASURED 2026-08-04 on this host at `WOLF_FONT_PT` = [`SMOKE_FONT_PT`] on a
/// 1280x720 cage output: `(640, 360)` maps to Neovim cell `(line 5, col 17)`, against
/// a pane of 11 visible rows. That satisfies every geometry precondition at once —
/// `l0 >= 2 && c0 >= 2` (5 and 17); `c0 + CLICK_DX(7) = 24 <= 30`;
/// `c0 + DRAG_DX(9) = 26 <= 30`; and `l0 + DRAG_DY(5) = 10 <= 11`. It is also
/// comfortably inside the LEFT pane after a 50/50 vertical split, which the wedge
/// smoke depends on.
///
/// **The row budget is the tight one, and it is tighter than it was.** The per-pane
/// chrome costs three rows, so `assert_fixture_fits`'s
/// `probe_line + rows_below <= winheight` clears by a SINGLE row (10 against 11)
/// where it once cleared by one against 14. Anything that grows the statusbar strip
/// or the padding spends that row, and the failure lands on `assert_fixture_fits`
/// with a message naming the row budget — which is the right place, but it is one
/// row away rather than a comfortable margin. The columns are not close: 26 against a
/// 30-character fixture line.
///
/// If a phase ever lands within half a pixel of a cell boundary and skews a delta
/// assertion, the symptom is REPRODUCIBLE, not flaky (fixed output size,
/// `FONTCONFIG_FILE`-pinned DejaVu, pinned GTK/libadwaita): shift this by 2 px and
/// record why.
pub(crate) const PROBE_X: i32 = 640;

/// y of the probe point, in absolute output pixels. See [`PROBE_X`].
pub(crate) const PROBE_Y: i32 = 360;

/// x of the editor pane's TEXT GRID origin in output pixels, as DERIVED from the
/// probe click: `PROBE_X - (c0 - 1) * cell_w`.
///
/// Measured on the pinned cage output at `WOLF_FONT_PT` = [`SMOKE_FONT_PT`]: the probe at
/// [`PROBE_X`], [`PROBE_Y`] lands on Neovim cell `(line 5, col 17)`, and the metrics path's
/// `cell_w` and `cell_h` derive this value and [`PANE_ORIGIN_Y_EXPECTED`]'s from it.
///
/// ## Why it moved, and why the previous value was worse than wrong
///
/// The per-pane chrome — `editor_inset::EDITOR_PADDING_PX` and the statusbar strip —
/// puts the text grid inside the pane widget instead of at its corner. In x that is
/// the padding alone: the previous value, `257.8984375`, differs from this one by
/// exactly `22.4765625`, one whole `cell_w`, because the probe landed one column
/// earlier while the true origin moved 20 px right.
///
/// **The x band did not fail on that**, and that is the point worth recording. The
/// shift was `+22.48` px inside a `+/-34.48` px band (`PANE_ORIGIN_TOLERANCE_PX` plus
/// one `cell_w`), so the old value stayed green while describing a layout that no
/// longer existed — the same class as a test that cannot detect its own failure. It
/// is re-derived here deliberately, from a run, and NOT because anything went red.
/// The y band did fail, loudly, as designed.
///
/// The value carries the probe click's unknown SUB-CELL PHASE, so it OVER-estimates
/// the true origin by up to one cell — which is exactly why the band adds `cell_w` /
/// `cell_h` (see [`PANE_ORIGIN_TOLERANCE_PX`]). `-1.0` is the deliberate impossible
/// placeholder; re-deriving the value is a matter of putting `-1.0` back and reading
/// the band failure's message.
pub(crate) const PANE_ORIGIN_X_EXPECTED: f64 = 280.375;

/// y of the editor pane's TEXT GRID origin in output pixels, as DERIVED from the
/// probe click: `PROBE_Y - (l0 - 1) * cell_h`. See [`PANE_ORIGIN_X_EXPECTED`] for the
/// measurement and the cage output size it was taken on.
///
/// In y the chrome is the whole statusbar strip plus the top padding, so this is the header
/// bar's height plus the strip plus `EDITOR_PADDING_PX`, plus the probe's sub-cell phase.
///
/// It is the one-tab value under either `gtk-titlebar-style`, and under `tabs` the
/// two-tab value as well, which `titlebar_tabs.rs`'s HT1 checks.
///
/// **This pair is the TEXT GRID's corner, and [`OVERLAY_ORIGIN_X_EXPECTED`] /
/// [`OVERLAY_ORIGIN_Y_EXPECTED`] are the pane AREA's.** They are two different
/// points, measured two different ways — this pair from a click-to-cell readback,
/// that pair from the overlay's own allocation — and the per-pane chrome is the gap
/// between them. They look interchangeable and are not: a derivation that wants the
/// area's corner (the crash overlay's allocation, a divider seed) and reads this pair
/// instead is out by a statusbar strip and a padding, which is enough to put a click
/// outside a 320x64 button. Neither pair may be derived from the other; each is
/// measured, and each carries its own provenance.
///
/// The one place the distinction is currently invisible is the divider smokes' seeds,
/// which read this pair as the area's left edge. They are documented as SEEDS ONLY
/// and the bisection converges from either, so nothing there is wrong today — but the
/// premise is the same one, and if a seed ever stops straddling the divider this is
/// the first place to look.
pub(crate) const PANE_ORIGIN_Y_EXPECTED: f64 = 184.0;

/// Half-width of the band the derived pane origin must fall inside.
///
/// ACCEPTANCE CRITERION: it must be narrow enough that a `+20,+20` surface offset
/// FAILS, so it has to be `< 20.0`. `12.0` also comfortably contains the measured
/// 15.2 px (x) / 16 px (y) spread of derived origins across three probe points —
/// that spread is the SUB-CELL PHASE of the probe click, which is why the band adds
/// `cell_w` / `cell_h` on top. Those two terms are an unavoidable phase allowance,
/// NOT slack, and must not be grown to make a failing run pass.
pub(crate) const PANE_ORIGIN_TOLERANCE_PX: f64 = 12.0;

/// x of the crash OVERLAY's top-left corner in output pixels — the pane area's own
/// left edge, which is the sidebar's right edge plus the `gtk::Paned` handle.
///
/// A SEPARATE measurement from [`PANE_ORIGIN_X_EXPECTED`], and it must stay separate.
/// That constant is derived from a click-to-cell readback, so it names the TEXT
/// GRID's corner; this one names the WIDGET's. The per-pane chrome is the difference,
/// and the two are only ever equal in a build that has none.
///
/// Measured on a **1280x720** cage output through the app's geometry log, which
/// `wolf_gnome::window::GEOMETRY_LOG_ENV` turns on: origin `(251, 47)`, allocation
/// `1029 x 673`. The two agree by construction — `1280 - 251 = 1029` and
/// `720 - 47 = 673` — so they are one measurement, not two. `geometry_log.rs`'s smoke
/// asserts this pair and that allocation against the log on every run.
///
/// ## The cross-check, which is what makes the number trustworthy
///
/// It is confirmed a second, independent way: through
/// `wolf_gnome::restart_button_rect`, against the rendered button as inspected on a
/// retained capture.
///
/// `restart_button_rect(1029, 673)` is `(354.5, 344.5, 320, 64)` —
/// `x = (1029 - 320) / 2`, and `y = (673 - 144) / 2 + 80` where 144 is the fixed
/// message + gap + button block and 80 is the message plus the gap. Offset by the
/// origin that gives absolute `x 605.5..925.5`, `y 391.5..455.5`, against an
/// independently inspected render of `x 605..925`, `y 392..456`. They agree
/// to within the half pixel GTK snaps a centred block of odd leftover height by, which
/// is as close as a pixel-inspected render and a real-valued rect can come.
pub(crate) const OVERLAY_ORIGIN_X_EXPECTED: f64 = 251.0;

/// y of the crash OVERLAY's top-left corner in output pixels — the `adw::HeaderBar`'s
/// height, and nothing else. See [`OVERLAY_ORIGIN_X_EXPECTED`] for the measurement,
/// its date, the cage output size, and the button cross-check that confirms it.
///
/// This is the ONE-TAB value under either `gtk-titlebar-style`, and it is the value every
/// other smoke here uses, because `adw::TabBar::set_autohide` is left at `true`: at one page
/// the bar allocates zero height and the window's geometry is byte-identical to a build with
/// no tab layer at all. Under `tabs` it is the two-tab value as well, since the bar then sits
/// in the header bar, whose height `titlebar_tabs.rs`'s `TABS_HEADER_GROWTH_PX` checks. Under
/// `native` see [`TAB_BAR_HEIGHT_EXPECTED`] for the two-page figure and for why an
/// `is_visible()` assertion on the bar would say nothing.
pub(crate) const OVERLAY_ORIGIN_Y_EXPECTED: f64 = 47.0;

/// Allocated height, in output pixels, of the `adw::TabBar` once a SECOND page
/// exists under `gtk-titlebar-style: native` — the row between the `adw::HeaderBar`
/// and the `gtk::Paned`. Under `tabs` that row is never shown, so every smoke that
/// reads this constant pins `native` through [`titlebar_pinned_config_dir`].
///
/// MEASURED under `cage` on a 1280x720 output at [`SMOKE_FONT_PT`] through the app's
/// geometry log (`wolf_gnome::window::GEOMETRY_LOG_ENV`), whose `tab-bar=` and
/// `overlay=` fields are the bar's and the window overlay's bounds. Three facts come
/// out of it, and all three are load-bearing for
/// `native_tabs_open_switch_and_close_under_cage`:
///
/// * **The bar is this tall at two pages**, and the pane area's top edge moves down by it
///   from [`OVERLAY_ORIGIN_Y_EXPECTED`], the header bar's height. The two heights are equal
///   by coincidence of theme metrics, not by construction, so neither may be derived from
///   the other.
/// * **The bar spans the FULL output width, not the pane area.** It is appended to
///   the window's vertical `gtk::Box` ABOVE the `gtk::Paned`, so it starts at x = 0
///   and is not inset by the sidebar. A click derived from
///   [`OVERLAY_ORIGIN_X_EXPECTED`] would land that far right of where it was meant to.
///   Two equal tabs split it evenly; see `TABS_FIRST_TAB_CENTRE_FRACTION`.
/// * **The bar ANIMATES in over roughly one second**, its height growing frame by frame
///   from zero. Anything that depends on its final height, whether an injected click
///   or a `winheight(0)` readback, must be taken AFTER it settles; the scenario's
///   `TABS_BAR_SETTLE` is that budget.
///
/// A fourth measurement is recorded here as a NEGATIVE, because it looks like an
/// assertion and is not one: `bar.is_visible()` reads `true` even at ONE page.
/// Autohide works by allocating zero height rather than by hiding the widget, so an
/// `is_visible()` assertion would hold in both builds and discriminate nothing. The
/// autohide guarantee is instead enforced by the OTHER pointer smokes, whose
/// derived targets all rest on [`OVERLAY_ORIGIN_Y_EXPECTED`] and would break loudly
/// through [`assert_probe_cell_and_pane_origin`] if a one-tab window's pane origin
/// ever moved.
///
/// Nothing re-derives this number on a green run. Its only live check is the
/// consequence of the click composed from it: a wrong height puts the injected point
/// off the bar, the tab is never selected, and the scenario exits 25.
pub(crate) const TAB_BAR_HEIGHT_EXPECTED: f64 = 47.0;

/// The smallest Neovim `line`/`col` the probe click may report. `(1, 1)` is where
/// the cursor already is, so anything below this means the press never landed and
/// every delta downstream would be measuring a no-op.
const MIN_PROBE_CELL: i64 = 2;

/// Upper bound on any pixel the harness will inject, used only as a sanity range in
/// [`pixel_target`]. Far above any plausible cage output; its job is to reject a
/// nonsense value (a NaN cell size, a runaway multiplication) before it is silently
/// narrowed into a plausible-looking coordinate.
const MAX_INJECTED_PIXEL: f64 = 65_535.0;

/// [`SMOKE_FONT_PT`] as an `f64` — PARSED, never re-typed as a literal.
///
/// The app is launched with that same STRING via `WOLF_FONT_PT`, so the two sides
/// cannot be allowed to drift: a re-typed `28.0` here would keep compiling after
/// someone changed `SMOKE_FONT_PT`, and every pixel target would then be computed
/// against a cell size the app does not use.
pub(crate) fn smoke_font_pt() -> f64 {
    SMOKE_FONT_PT.parse::<f64>().unwrap_or_else(|e| {
        panic!(
            "SMOKE_FONT_PT = {SMOKE_FONT_PT:?} does not parse as an f64 ({e}). It is handed to the \
             app verbatim as WOLF_FONT_PT and parsed here to size this test's own cell \
             measurement; the two MUST be the same number, so it has to parse."
        )
    })
}

/// [`SMOKE_LINE_HEIGHT`] as an `f64` — PARSED, never re-typed as a literal, for the
/// same reason [`smoke_font_pt`] is.
///
/// The app reads that same STRING out of the `wolf-config.yaml`
/// [`smoke_config_dir`] seeds, and this file feeds the parsed value to its own
/// `CellMetrics::for_font` call. A re-typed `118.0` here would keep compiling after
/// someone changed the const, and every pixel target in every pointer smoke would
/// then be computed against a cell height the app does not use.
pub(crate) fn smoke_line_height() -> f64 {
    SMOKE_LINE_HEIGHT.parse::<f64>().unwrap_or_else(|e| {
        panic!(
            "SMOKE_LINE_HEIGHT = {SMOKE_LINE_HEIGHT:?} does not parse as an f64 ({e}). It is \
             written verbatim into every smoke's seeded wolf-config.yaml and parsed here to size \
             this test's own cell measurement; the two MUST be the same number, so it has to parse."
        )
    })
}

/// Measures the app's monospace cell size EXACTLY, by making the same call the app
/// makes.
///
/// This is what makes the cell size exact rather than estimated:
/// `wolf_gnome::app::measure_metrics` and this function are the same
/// `CellMetrics::for_font` call, on the same throwaway 1x1 `ImageSurface` probe
/// (whose pixel size is irrelevant — it exists only to obtain a Pango context), with
/// the same family, the same points, the same line-height, and the same
/// `FONTCONFIG_FILE`-pinned DejaVu. `tests/paint_golden.rs::probe_metrics` uses the
/// identical idiom.
///
/// All three inputs reach the app through [`cage_command`]: the family and the
/// line-height through the `wolf-config.yaml` [`smoke_config_dir`] seeds, the
/// points through `WOLF_FONT_PT`, which wins over the file's `font-size`.
pub(crate) fn cell_metrics_for_smoke() -> CellMetrics {
    cell_metrics_at(smoke_font_pt())
}

/// The cell the app measures at `pt` points: its `CellMetrics::for_font` call, as
/// [`cell_metrics_for_smoke`] makes it, in the seeded family and line height at `pt`.
pub(crate) fn cell_metrics_at(pt: f64) -> CellMetrics {
    let probe = ImageSurface::create(Format::ARgb32, 1, 1)
        .expect("failed to create the 1x1 probe surface for cell measurement");
    let cr = Context::new(&probe).expect("failed to create the probe Cairo context");
    let metrics = CellMetrics::for_font(&cr, SMOKE_FONT_FAMILY, pt, smoke_line_height());
    drop(cr);
    assert!(
        metrics.cell_w > 0.0 && metrics.cell_h > 0.0,
        "CellMetrics::for_font({SMOKE_FONT_FAMILY:?}, {pt}, {}) produced a non-positive cell size \
         (cell_w = {}, cell_h = {}). Every pixel target in every pointer smoke is derived from \
         these two numbers, so nothing below can mean anything. The usual cause is a missing \
         FONTCONFIG_FILE (the flake devShell pins DejaVu Sans Mono through it), which leaves Pango \
         resolving the family to nothing.",
        smoke_line_height(),
        metrics.cell_w,
        metrics.cell_h
    );
    metrics
}

/// The pane statusbar strip's layout for `cell`, measured as `pane_view::build` measures it:
/// in device pixels, from `CellMetrics::size_px`.
pub(crate) fn smoke_strip_layout(
    cell: &CellMetrics,
) -> wolf_gnome::statusbar_layout::StatusbarLayout {
    wolf_gnome::statusbar_layout::statusbar_layout(
        cell.size_px,
        wolf_gnome::statusbar_layout::secondary_font_size(cell.size_px),
        wolf_gnome::statusbar_layout::STATUSBAR_VERTICAL_PADDING,
        wolf_gnome::statusbar_layout::STATUSBAR_LINE_GAP,
    )
}

/// Parses `extents=<W>x<H>` out of the helper's readiness line, which the scenario
/// copies verbatim into `$READY_FILE`.
///
/// The extents are the AUTHORITATIVE output size for the scenario, read rather than
/// assumed: 1280x720 is wlroots' headless default, not a contract.
pub(crate) fn read_output_extents(cwd: &Path, smoke: &str) -> (i64, i64) {
    let path = pointer_ready_path(cwd);
    let raw = read_readback(&path, smoke);
    let field = raw
        .split_whitespace()
        .find_map(|token| token.strip_prefix("extents="))
        .unwrap_or_else(|| {
            panic!(
                "{smoke}: the helper readiness line copied into {} has no `extents=<W>x<H>` \
                 field. Raw contents were {raw:?}. The expected shape is \
                 `ready extents=1280x720 manager_version=2 outputs=1`; see \
                 `tools/wolf-pointer-inject/README.md`.",
                path.display()
            )
        });
    let (w, h) = field.split_once('x').unwrap_or_else(|| {
        panic!(
            "{smoke}: the readiness line's extents field {field:?} in {} is not `<W>x<H>`. Raw \
             contents were {raw:?}.",
            path.display()
        )
    });
    let width = parse_readback_int(w, &path, &raw, smoke);
    let height = parse_readback_int(h, &path, &raw, smoke);
    assert!(
        width > 0 && height > 0,
        "{smoke}: the helper reported a degenerate output extent of {width}x{height} in {}. It \
         exits 7 rather than report zero extents, so this should be unreachable. Raw contents \
         were {raw:?}.",
        path.display()
    );
    (width, height)
}

/// Widens a small readback/geometry integer to `f64` WITHOUT an `as` cast: `i64` ->
/// `i32` through `try_from` (so an absurd value fails loudly instead of silently
/// truncating), then the lossless `f64::from`.
pub(crate) fn exact_f64(value: i64, what: &str) -> f64 {
    let narrowed = i32::try_from(value).unwrap_or_else(|e| {
        panic!(
            "{what} = {value} does not fit in an i32 ({e}), so it cannot be widened losslessly to \
             f64. Every value passed here is a cell count or a Neovim line/column, so this means \
             the readback is nonsense rather than that the bound is too small."
        )
    });
    f64::from(narrowed)
}

/// Converts a derived pixel coordinate into the integer the helper's `motion`
/// grammar takes: `f64::round()` followed by a CHECKED range.
///
/// Never a bare `as` cast on an unchecked value — that would turn a NaN or a runaway
/// multiplication into a plausible-looking coordinate and retarget the injection
/// silently, which is precisely the class of failure these smokes exist to make
/// impossible.
pub(crate) fn pixel_target(value: f64, what: &str) -> i64 {
    assert!(
        value.is_finite(),
        "{what} computed to a non-finite pixel ({value}); `cell_metrics_for_smoke` must have \
         returned a NaN or infinite cell size."
    );
    let rounded = value.round();
    assert!(
        (0.0..=MAX_INJECTED_PIXEL).contains(&rounded),
        "{what} rounded to {rounded}, outside the sane injected-pixel range \
         0.0..={MAX_INJECTED_PIXEL}. Either the measured cell size is wrong or the per-smoke cell \
         delta is far larger than intended."
    );
    // Exact: `rounded` is integral and range-checked above. `as` only saturates, which is no guarantee.
    rounded as i64
}

/// Asserts an injected point lies inside the output extents the helper reported.
///
/// A point outside the output would be CLAMPED by the compositor, so the pointer
/// would silently land somewhere other than the cell the smoke computed, and the
/// exact-delta assertion would then fail for a reason that has nothing to do with
/// the code under test. This turns that into a named precondition.
pub(crate) fn assert_inside_extents(
    smoke: &str,
    label: &str,
    point: (i64, i64),
    extents: (i64, i64),
) {
    let (x, y) = point;
    let (width, height) = extents;
    assert!(
        x >= 0 && y >= 0 && x < width && y < height,
        "{smoke}: the injected point {label} = ({x}, {y}) is OUTSIDE the {width}x{height} \
         compositor output `wolf-pointer-inject` reported on its `ready` line. \
         `zwlr_virtual_pointer_v1.motion_absolute` clamps to the output, so this point would land \
         somewhere other than the cell this smoke computed. Either the cage output shrank, or the \
         measured cell size grew (check that WOLF_FONT_PT = {SMOKE_FONT_PT} still reaches the app, \
         and that the wolf-config.yaml `smoke_config_dir` seeds still carries SMOKE_FONT_FAMILY = \
         {SMOKE_FONT_FAMILY:?} and SMOKE_LINE_HEIGHT = {SMOKE_LINE_HEIGHT}). Move PROBE_X/PROBE_Y \
         or shrink the per-smoke cell deltas; do NOT loosen the delta assertion."
    );
}

/// Asserts the probe click moved the cursor off `(1, 1)`, derives the editor pane's
/// on-screen origin from it, and asserts that origin sits inside the measured band.
/// Returns that origin as `(x, y)` in the injected point's own output coordinates;
/// every caller uses it only inside an `assert!` message, and `assert!` formats
/// lazily, so the origin is observable on a FAILING run and never on a green one.
/// Deriving it from a green run instead means reading the smoke's persisted probe
/// readback and crossing it with an independently measured cell — the method
/// `crates/wolf-gnome/tests/smoke_headless/README.md#smoke-conventions` records.
///
/// `probe_cell` is whatever Neovim reported for a gesture whose PRESS was at
/// `(PROBE_X, PROBE_Y)`: the click smoke passes its probe click's `line('.')` /
/// `col('.')`, and the drag smoke passes Drag Z's `'<` — Drag Z presses AND releases
/// at the probe, so its `'<` is the probe cell.
///
/// The band is the CSD / geometry TRIPWIRE. Because the probe lands at an unknown
/// sub-cell phase, the derived origin over-estimates the true origin by that phase,
/// i.e. it lies in `[true_origin, true_origin + cell_w)`. The `+ cell_w` / `+ cell_h`
/// terms below are therefore an unavoidable PHASE ALLOWANCE, not slack, and must not
/// be widened to make a failing run pass; [`PANE_ORIGIN_TOLERANCE_PX`] is what
/// carries the real tolerance, and it is deliberately `< 20.0` so a `+20,+20` surface
/// offset FAILS.
pub(crate) fn assert_probe_cell_and_pane_origin(
    smoke: &str,
    probe_cell: (i64, i64),
    metrics: &CellMetrics,
    extents: (i64, i64),
    out_png: &Path,
    raw: &str,
) -> (f64, f64) {
    assert_probe_cell_and_pane_origin_at(
        smoke,
        probe_cell,
        metrics,
        extents,
        out_png,
        raw,
        PANE_ORIGIN_Y_EXPECTED,
    )
}

/// [`assert_probe_cell_and_pane_origin`] against `expected_y` in place of
/// [`PANE_ORIGIN_Y_EXPECTED`], for a window whose grid starts at a measured offset from the
/// one-tab origin, such as `titlebar_tabs.rs`'s two tabs in the header bar. The x band and
/// every message are the same.
pub(crate) fn assert_probe_cell_and_pane_origin_at(
    smoke: &str,
    probe_cell: (i64, i64),
    metrics: &CellMetrics,
    extents: (i64, i64),
    out_png: &Path,
    raw: &str,
    expected_y: f64,
) -> (f64, f64) {
    let (line, col) = probe_cell;
    assert!(
        line >= MIN_PROBE_CELL && col >= MIN_PROBE_CELL,
        "{smoke}: the probe click at ({PROBE_X}, {PROBE_Y}) left the Neovim cursor at line {line}, \
         column {col}, but both must be >= {MIN_PROBE_CELL}. `(1, 1)` is exactly where the cursor \
         already was, so a `(1, 1)` readback means THE PRESS NEVER REACHED NEOVIM and every delta \
         below would be measuring a no-op. Check, in order: (1) \
         `pane_view/pointer.rs::press_pane` still calls \
         `self.send_pane_mouse(target, MouseAction::Press, button, at.0, at.1, state)`; (2) \
         the `gtk::GestureDrag` built in `pane_view.rs::make_pane_area` still takes every \
         button, `set_button(0)`, and the injected button is still \
         {POINTER_BUTTON_LEFT}; (3) \
         `pane_view/pointer.rs::grid_and_dims` resolved a grid at all (an \
         unbound pane sends nothing); (4) the helper really delivered — its stderr is echoed by \
         the scenario, and every command is acked only after a `wl_display_roundtrip`. Raw \
         readback was {raw:?}. PNG kept at {}.",
        out_png.display()
    );

    let origin_x = f64::from(PROBE_X) - exact_f64(col - 1, "the probe column") * metrics.cell_w;
    let origin_y = f64::from(PROBE_Y) - exact_f64(line - 1, "the probe line") * metrics.cell_h;
    let (width, height) = extents;

    assert!(
        (origin_x - PANE_ORIGIN_X_EXPECTED).abs() <= PANE_ORIGIN_TOLERANCE_PX + metrics.cell_w,
        "{smoke}: the editor pane's derived X ORIGIN is {origin_x}, outside the band \
         {PANE_ORIGIN_X_EXPECTED} +/- ({PANE_ORIGIN_TOLERANCE_PX} + cell_w). The five candidate \
         causes, in order of likelihood: (1) the PER-PANE CHROME changed — \
         `editor_inset::EDITOR_PADDING_PX` or the statusbar strip's height — since this origin is \
         the TEXT GRID's corner, which sits inside the pane widget by exactly that chrome; (2) a \
         GTK4 client-side-decoration / shadow-margin offset \
         has appeared under cage (there was none: `motion 640 360` was measured arriving as \
         surface-local `640.00000000, 360.00000000`); (3) the `adw::HeaderBar` height changed — a \
         libadwaita/GTK bump; (4) `window::TREE_PANE_WIDTH` or the `gtk::Paned` divider width \
         changed; (5) the cage output size changed. Derived origin ({origin_x}, {origin_y}); \
         expected ({PANE_ORIGIN_X_EXPECTED}, {expected_y}); cell_w {}, cell_h {}; \
         probe ({PROBE_X}, {PROBE_Y}) -> (line {line}, col {col}); reported output extents \
         {width}x{height}. Raw readback was {raw:?}. PNG kept at {}. If \
         PANE_ORIGIN_X_EXPECTED is still the -1.0 placeholder this failure is EXPECTED and is how \
         the constant is obtained: paste the derived origin above into the const, record it with \
         the date and the output size, and re-run.",
        metrics.cell_w,
        metrics.cell_h,
        out_png.display()
    );
    assert!(
        (origin_y - expected_y).abs() <= PANE_ORIGIN_TOLERANCE_PX + metrics.cell_h,
        "{smoke}: the editor pane's derived Y ORIGIN is {origin_y}, outside the band \
         {expected_y} +/- ({PANE_ORIGIN_TOLERANCE_PX} + cell_h). Same five candidate \
         causes as the X band, in the same order, but a Y-only shift points hardest at (1) and (3) \
         — the STATUSBAR STRIP's height and the `adw::HeaderBar`'s — because those two are the \
         whole of what sits above the grid, and only the strip is ours. The strip is a value: \
         `statusbar_layout(metrics.size_px, secondary_font_size(..), ..)`, so a font-size change \
         moves it too. Derived \
         origin ({origin_x}, {origin_y}); expected ({PANE_ORIGIN_X_EXPECTED}, \
         {expected_y}); cell_w {}, cell_h {}; probe ({PROBE_X}, {PROBE_Y}) -> \
         (line {line}, col {col}); reported output extents {width}x{height}. Raw readback was \
         {raw:?}. PNG kept at {}. If PANE_ORIGIN_Y_EXPECTED is still the -1.0 placeholder this \
         failure is EXPECTED and is how the constant is obtained.",
        metrics.cell_w,
        metrics.cell_h,
        out_png.display()
    );

    (origin_x, origin_y)
}

/// A compositor-free guard: `editor_inset`'s content-width cap CANNOT bind
/// at the geometry the OCR smokes run at, which is the unstated premise every one of
/// them rests on.
///
/// ## Why a premise needs a guard
///
/// `editor_inset::grid_rect` caps a pane's grid at
/// `wolf_gnome::editor_inset::MAX_GRID_COLS` columns and CENTRES what is left, so a
/// pane wide enough for the cap draws its first glyph at
/// `EDITOR_PADDING_PX + (inset_w - cap_w) / 2` instead of at `EDITOR_PADDING_PX`.
/// Every pointer smoke's derived origin, every derived click target, and the position
/// of every glyph on every OCR page assume that offset is zero.
///
/// It is zero today by arithmetic and not by design: one pane at the pinned output
/// size leaves 989 px of grid, while `MAX_GRID_COLS` columns of the measured 28 pt cell need
/// 2022.89 px. The margin is a factor of two, so this suite's own settings cannot reach it —
/// but the font size, the output size and the header bar's width are all things a
/// later change touches routinely, and the first symptom of the cap binding would be
/// every OCR assertion failing at once for no visible reason.
///
/// ## What this guard reads, and what it therefore needs
///
/// The pane area's width from [`CAGE_OUTPUT_W_EXPECTED`] and
/// [`OVERLAY_ORIGIN_X_EXPECTED`], the padding and the cap from the production
/// constants, and the cell from [`cell_metrics_for_smoke`] — the same
/// `CellMetrics::for_font` call the app itself makes.
///
/// That last one is why this guard, ALONE among the guards, needs the devShell's pinned
/// `FONTCONFIG_FILE`: with no pinned DejaVu, Pango resolves the family to something
/// else and the cell width is not the one the app measures.
/// [`cell_metrics_for_smoke`] fails loudly on a non-positive cell, so an
/// unprovisioned host fails there rather than here. It still needs no compositor, no
/// [`require_smoke_env`], no cage slot and no subprocess.
///
/// ## What it does not cover
///
/// One pane only. A split makes each pane NARROWER, so it can only widen the margin,
/// and no smoke ever gives a pane more room than an unsplit one has.
#[test]
fn the_column_cap_cannot_bind_at_the_ocr_smokes_geometry() {
    let cell = cell_metrics_for_smoke();

    // The pane area's width, as OVERLAY_ORIGIN_X_EXPECTED measures; not derived from
    // PANE_ORIGIN_X_EXPECTED, which is the text grid's corner, not the widget's.
    let pane_area_w =
        exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED") - OVERLAY_ORIGIN_X_EXPECTED;
    let inset_w = pane_area_w - 2.0 * wolf_gnome::editor_inset::EDITOR_PADDING_PX;
    let cap_w = f64::from(wolf_gnome::editor_inset::MAX_GRID_COLS) * cell.cell_w;

    // Non-vacuity: a non-positive inset satisfies the comparison for any cap, and means the two pinned
    // constants crossed.
    assert!(
        inset_w > 0.0,
        "the pane area derived from CAGE_OUTPUT_W_EXPECTED ({CAGE_OUTPUT_W_EXPECTED}) and \
         OVERLAY_ORIGIN_X_EXPECTED ({OVERLAY_ORIGIN_X_EXPECTED}) leaves {inset_w} px of grid once \
         both editor paddings are removed. A non-positive width means those two constants have \
         crossed, at which point the cap comparison below holds for ANY cap and proves nothing. \
         Re-measure the overlay origin before reading anything else in this binary."
    );

    assert!(
        inset_w < cap_w,
        "THE COLUMN CAP HAS STARTED TO BIND IN THE OCR SMOKES. One pane leaves {inset_w} px of \
         grid ({pane_area_w} px of pane area, less two {} px paddings), while {} columns of the \
         measured {} px cell need only {cap_w} px — so `editor_inset::grid_rect` caps that \
         grid and CENTRES it, moving every glyph in every capture right by half the difference. \
         What that means, in order: every OCR assertion is reading a page laid out differently \
         from the one it was calibrated against; PANE_ORIGIN_X_EXPECTED = \
         {PANE_ORIGIN_X_EXPECTED} is stale, because the text grid starts at the centred origin \
         rather than at the padding; and every pointer smoke's derived click target moves with it. DO NOT relax this guard and \
         DO NOT widen PANE_ORIGIN_TOLERANCE_PX to absorb it — re-derive the pane origin from a \
         probe click the way its own doc comment describes, and decide deliberately whether the \
         smokes should keep running at a size where the cap binds. Likely causes, in order: \
         SMOKE_FONT_PT was lowered (a smaller cell fits more columns in the same pane), the cage \
         output was widened, the sidebar narrowed, or MAX_GRID_COLS was raised.",
        wolf_gnome::editor_inset::EDITOR_PADDING_PX,
        wolf_gnome::editor_inset::MAX_GRID_COLS,
        cell.cell_w
    );
}
