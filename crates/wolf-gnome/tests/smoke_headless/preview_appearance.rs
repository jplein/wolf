//! The preview-appearance smoke, read from raw pixels with nothing OCR'd, and the pane-area
//! geometry its bands give the other preview smokes.

use super::config::{APPEARANCE_FORCED_DARK, APPEARANCE_FORCED_LIGHT};
use super::preview::{PREVIEW_OTHER_PANE_QUERY, PREVIEW_READBACK_PREFIX};
use super::*;

/// The markdown file both launches open and then preview.
///
/// Nothing in this smoke is OCR'd, so this name carries none of the
/// [`SIDEBAR_FILLER_FILES`] hazard and this smoke contributes no row to
/// `RELAUNCH_FIXTURE_NAMES`: a sidebar row is TEXT, and text cannot satisfy an
/// assertion whose subject is the colour of a background.
pub(crate) const PREVIEW_THEME_SOURCE_FILE: &str = "pvtheme.md";

/// The whole body of [`PREVIEW_THEME_SOURCE_FILE`]: ONE paragraph, long enough to
/// soft-wrap across the preview pane's content width, and nothing else.
///
/// ## Why it must WRAP
///
/// `packaged.rs`'s ink band reads [`preview_theme_preview_columns`], a band across the
/// middle of the preview pane, not the whole of it, so a short first line would put its
/// ink to the LEFT of everything that band looks at and it would read empty on a
/// perfectly good render. A paragraph that soft-wraps fills the content width edge to
/// edge.
///
/// ## Why it must stay SHORT overall
///
/// The appearance smoke's assertion 5 samples the lower half of the pane, and its `>= 90%`
/// threshold assumes that region is document BACKGROUND rather than text. Roughly four wrapped
/// lines of 16 px body text is about 96 px of content against a web view some 500 px tall, so the
/// band sits far below the last line. Growing this fixture eats that margin; if more ink is ever
/// needed at the TOP, make the LINE longer, not the document taller. A longer line also wraps
/// further into the band of the appearance smoke's assertion 4 in the editor: see
/// [`CONTROL_MIN_NORMAL_FRACTION`].
pub(crate) const PREVIEW_THEME_SOURCE_BODY: &str =
    "alfa bravo charlie delta echo foxtrot golf hotel india \
                                         juliett kilo lima mike november oscar papa quebec romeo \
                                         sierra tango uniform victor whiskey xray yankee zulu, \
                                         and around again once more.";

/// Name suffix of run 1's config AND state directory siblings.
///
/// One suffix for both so a post-mortem pairs `…-config-preview-dark` with
/// `…-state-preview-dark` by eye. See [`smoke_state_dir_at`] for why the state
/// directories must not be shared between the two launches.
const PREVIEW_THEME_DARK_SUFFIX: &str = "-preview-dark";

/// Name suffix of run 2's config and state directory siblings. See
/// [`PREVIEW_THEME_DARK_SUFFIX`].
const PREVIEW_THEME_LIGHT_SUFFIX: &str = "-preview-light";

/// Run 1's capture, taken with its preview pane live.
///
/// Every capture lives under `XDG_RUNTIME_DIR` rather than in the smoke's cwd, so the
/// app's own `FileSearch` never lists them and none becomes a tree-sidebar row.
/// Nothing here is OCR'd, so that is the sibling smokes' convention rather than a
/// load-bearing property — but a PNG appearing in the sidebar would still change the
/// page the EDITOR pane draws, which assertion 4 samples.
const PREVIEW_THEME_DARK_PNG_NAME: &str = "wolf_gnome_preview_theme_dark.png";

/// Run 2's capture. See [`PREVIEW_THEME_DARK_PNG_NAME`].
const PREVIEW_THEME_LIGHT_PNG_NAME: &str = "wolf_gnome_preview_theme_light.png";

/// Run 1's capture after the live change of `Normal`. See [`PREVIEW_THEME_DARK_PNG_NAME`].
const PREVIEW_THEME_DARK_LIVE_PNG_NAME: &str = "wolf_gnome_preview_theme_dark_live.png";

/// Run 2's capture after the live change of `Normal`. See [`PREVIEW_THEME_DARK_PNG_NAME`].
const PREVIEW_THEME_LIGHT_LIVE_PNG_NAME: &str = "wolf_gnome_preview_theme_light_live.png";

/// File run 1's Neovim writes its window/buffer list into.
const PREVIEW_THEME_DARK_WINS_NAME: &str = "wolf_gnome_preview_theme_wins_1.txt";

/// File run 2's Neovim writes its window/buffer list into.
const PREVIEW_THEME_LIGHT_WINS_NAME: &str = "wolf_gnome_preview_theme_wins_2.txt";

/// The `Normal` background the checkout's captive Neovim reports under `background=dark`, as
/// `(r, g, b)`: the colour its editor grid fills with, and so the preview page's background,
/// which is `Normal`'s.
///
/// RE-TYPED here as a literal, never read out of Neovim or `wolf-core`, and that is the whole
/// point rather than a stylistic preference: a smoke's claim is that the pixels on screen are
/// THIS colour, and reading the value out of what produced them would make the assertion a
/// comparison with itself. [`PREVIEW_OCR_STATUS`] sets the same precedent for a string.
///
/// MEASURED on the Linux devShell: `tools/nvim-probe.sh` printed `#14161b` for
/// `nvim_get_hl(0, {name = 'Normal'}).bg`, and the editor pane of every capture here reads it.
pub(crate) const PREVIEW_DARK_BG: (u8, u8, u8) = (0x14, 0x16, 0x1b);

/// The `Normal` foreground the checkout's captive Neovim reports under `background=dark`,
/// `#e0e2ea`, measured as [`PREVIEW_DARK_BG`] is: the preview page's body text, which is
/// `Normal`'s. Re-typed for the reason [`PREVIEW_DARK_BG`] gives.
pub(crate) const PREVIEW_DARK_FG: (u8, u8, u8) = (0xe0, 0xe2, 0xea);

/// The same under `background=light`: `#e0e2ea`, measured the same way after `set
/// background=light`. See [`PREVIEW_DARK_BG`] for why it is re-typed.
pub(crate) const PREVIEW_LIGHT_BG: (u8, u8, u8) = (0xe0, 0xe2, 0xea);

/// The dark palette's own background in `wolf_core`'s `markdown/themes/default.css`, as
/// `(r, g, b)`: what the page's body shows when its root carries no `Normal` background.
/// Re-typed for the reason [`PREVIEW_DARK_BG`] gives.
///
/// MEASURED against the real WebKitGTK, not read off the CSS:
/// `getComputedStyle(body).backgroundColor` is `rgb(27, 27, 27)` with
/// `StyleManager::set_color_scheme(ForceDark)` applied before any widget exists.
const THEME_DARK_BG: (u8, u8, u8) = (0x1b, 0x1b, 0x1b);

/// The same in LIGHT, from the `@media (prefers-color-scheme: light)` block. See
/// [`THEME_DARK_BG`].
///
/// MEASURED the same way: `rgb(244, 244, 244)` under `ForceLight`, on a desktop that
/// was reading DARK before the call — so the forced value OVERRIDES the ambient one
/// rather than coinciding with it.
const THEME_LIGHT_BG: (u8, u8, u8) = (0xf4, 0xf4, 0xf4);

/// The `Normal` background the theme smoke sets live with a preview open, as `(r, g, b)`:
/// Lighthouse's light one, `#f6f6f6`, which is neither appearance's `Normal` nor either
/// palette's own, so a pane still showing any of those cannot pass for it.
const LIVE_NORMAL_BG: (u8, u8, u8) = (0xf6, 0xf6, 0xf6);

/// The least of the theme smoke's EDITOR band that must be the launch's `Normal`.
///
/// An acceptance criterion: the editor fills the band with its background save where it draws
/// the source's text. The editor wraps [`PREVIEW_THEME_SOURCE_BODY`] in its monospace face down
/// into the band, unlike the preview, so the floor sits well under what a correct editor reads
/// there, and a longer fixture eats that margin. A band reading little of it is over something
/// other than the editor's grid.
const CONTROL_MIN_NORMAL_FRACTION: f64 = 0.75;

/// The least of the theme smoke's PREVIEW band that must be the launch's `Normal`.
///
/// Not 100%: the band is inside the web view, and a document that grew — or a WebKit
/// that drew a scrollbar — would put a little non-background ink in it. With the fixture
/// deliberately short, the band is background almost everywhere.
const SAMPLE_MIN_THEME_FRACTION: f64 = 0.90;

/// The most of the theme smoke's preview band that may be the OTHER appearance's `Normal`, and
/// the most that may be this appearance's palette's own background.
///
/// The half that makes assertion 5 a DISCRIMINATOR rather than a presence check: a page that
/// kept its palette's background, or took the other appearance's, puts that colour at ~100%
/// here, and the floor and this ceiling cannot both be satisfied by one frame.
const SAMPLE_MAX_OTHER_FRACTION: f64 = 0.01;

/// The fewest pixels that are not the launch's `Normal` the theme smoke's ink band must carry.
///
/// An acceptance criterion, as `packaged.rs`'s `PACKAGED_PREVIEW_MIN_DOC_INK_PX` is. The
/// palette's body text alone, counted exactly, reads a few hundred pixels at either appearance,
/// too few to set a floor well under; the antialiased text draws many more pixels that are not
/// the background. A page that drew no document, an empty page, an editor
/// grid and a view that never painted all show `Normal`'s background there and read none.
const THEME_MIN_INK_PX: usize = 200;

/// The pane AREA in absolute output pixels, as `(x, y, w, h)`.
///
/// The same pair [`the_column_cap_cannot_bind_at_the_ocr_smokes_geometry`] reads, and
/// for the same reason: [`OVERLAY_ORIGIN_X_EXPECTED`] / [`OVERLAY_ORIGIN_Y_EXPECTED`]
/// name the WIDGET's corner, which is what a band inside a pane has to be built from.
/// `PANE_ORIGIN_*` names the TEXT GRID's corner and must NOT be substituted: the two
/// differ by a statusbar strip and a padding.
///
/// Derived at the pinned output size: `(251, 47, 1029, 673)`.
pub(crate) fn preview_theme_pane_area() -> (f64, f64, f64, f64) {
    let output_w = exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED");
    let output_h = exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED");
    (
        OVERLAY_ORIGIN_X_EXPECTED,
        OVERLAY_ORIGIN_Y_EXPECTED,
        output_w - OVERLAY_ORIGIN_X_EXPECTED,
        output_h - OVERLAY_ORIGIN_Y_EXPECTED,
    )
}

/// The rows BOTH bands sample, as absolute output pixel indices `y0..y1`.
///
/// It starts at the pane area's vertical MIDPOINT, which puts it below everything the
/// preview renders of [`PREVIEW_THEME_SOURCE_BODY`] (about four wrapped lines, some 96 px,
/// below content that starts about 160 px down the output), and ends
/// [`BAND_BOTTOM_CLEARANCE_PX`] above the output's bottom edge. The editor's monospace copy
/// of the same source wraps into the band: see [`CONTROL_MIN_NORMAL_FRACTION`].
///
/// Derived at the pinned output size: rows 384..600.
pub(crate) fn preview_theme_band_rows() -> (usize, usize) {
    let (_, area_y, _, area_h) = preview_theme_pane_area();
    let output_h = exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED");
    let y0 = pixel_index(area_y + area_h / 2.0, "the sampled band's first row");
    let y1 = pixel_index(
        output_h - BAND_BOTTOM_CLEARANCE_PX,
        "the sampled band's last row",
    );
    (y0, y1)
}

/// The columns sampled inside the PREVIEW (right) pane, as `x0..x1`.
///
/// Derived at the pinned output size: columns 846..1200.
pub(crate) fn preview_theme_preview_columns() -> (usize, usize) {
    let (area_x, _, area_w, _) = preview_theme_pane_area();
    let output_w = exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED");
    let x0 = pixel_index(
        area_x + area_w / 2.0 + BAND_X_INSET_PX,
        "the preview band's first column",
    );
    let x1 = pixel_index(output_w - BAND_X_INSET_PX, "the preview band's last column");
    (x0, x1)
}

/// The columns sampled inside the EDITOR (left) pane — the control of the appearance smoke's
/// assertion 4 — as `x0..x1`.
///
/// Derived at the pinned output size: columns 331..686.
pub(crate) fn preview_theme_editor_columns() -> (usize, usize) {
    let (area_x, _, area_w, _) = preview_theme_pane_area();
    let x0 = pixel_index(area_x + BAND_X_INSET_PX, "the control band's first column");
    let x1 = pixel_index(
        area_x + area_w / 2.0 - BAND_X_INSET_PX,
        "the control band's last column",
    );
    (x0, x1)
}

/// The rows from the pane area's top edge down to the sampled band's first row, as `y0..y1`.
///
/// `preview_render.rs`'s code-block smokes scan for their blocks from its first row, in the
/// preview pane's statusbar strip, which holds no `pre` colour, rather than from the web view's
/// top: the page's background is the editor's own, so no row of it marks where the view begins.
///
/// Derived at the pinned output size: rows 47..384.
pub(crate) fn preview_theme_scan_rows() -> (usize, usize) {
    let (_, area_y, _, _) = preview_theme_pane_area();
    let y0 = pixel_index(area_y, "the web-view scan's first row");
    let (band_y0, _) = preview_theme_band_rows();
    (y0, band_y0)
}

/// The rectangle inside the preview pane where the rendered document's TEXT is: the preview
/// band's columns, from the pane's text-grid line down to the band's first row.
///
/// ## The premise it rests on, stated rather than assumed
///
/// Its first row is [`PANE_ORIGIN_Y_EXPECTED`] — the EDITOR pane's text-grid corner —
/// used here as a lower bound on where the preview pane's own chrome ends. Both panes
/// carry the same statusbar strip and padding above their content, so the band starts
/// below the web view's top and the page's root padding under it (`EDITOR_PADDING_PX`).
/// That clearance is what keeps the statusbar's own glyphs — which are ink, and would
/// satisfy an ink floor by themselves — out of the rectangle.
///
/// It is derived rather than located from the pixels, because the page's background is the
/// editor's `Normal`, the same colour as the pane's padding around the view, so no colour marks
/// where the view begins.
pub(crate) fn preview_theme_ink_band() -> SampleRect {
    let (x0, x1) = preview_theme_preview_columns();
    let (band_y0, _) = preview_theme_band_rows();
    SampleRect {
        x0,
        x1,
        y0: pixel_index(PANE_ORIGIN_Y_EXPECTED, "the preview ink band's first row"),
        y1: band_y0,
    }
}

/// One launch's evidence, so the per-launch assertions read as ONE loop rather than
/// as two copies that can drift.
///
/// Named fields rather than a tuple: most are `&str` or `Rgb8`, which is exactly the shape a
/// positional literal transposes silently — and a transposed `own` / `other` would turn
/// assertion 5 into its own negation while still compiling.
struct ThemeLaunch<'a> {
    /// How a failure names this launch, matching the scenario's own stderr labels.
    label: &'a str,
    /// The launch's decoded capture, taken with the preview open.
    capture: &'a Capture,
    /// The launch's capture after the live change of `Normal` to [`LIVE_NORMAL_BG`].
    live: &'a Capture,
    /// The `Normal` background this launch's `appearance` should have produced.
    own: Rgb8,
    /// The const name of `own`, for the failure message.
    own_name: &'a str,
    /// The OTHER appearance's `Normal` background.
    other: Rgb8,
    /// The const name of `other`, for the failure message.
    other_name: &'a str,
    /// This appearance's palette's own background, which the page must not show.
    theme: Rgb8,
    /// The const name of `theme`, for the failure message.
    theme_name: &'a str,
}

/// What [`read_preview_theme_launch`] read off one launch's two captures, each a count of
/// exactly one colour.
#[derive(Debug)]
struct ThemeReadings {
    /// The editor band's pixels of the launch's `Normal`.
    control_own: usize,
    /// The preview band's pixels of the launch's `Normal`.
    sample_own: usize,
    /// The preview band's pixels of the other appearance's `Normal`.
    sample_other: usize,
    /// The preview band's pixels of this appearance's palette's own background.
    sample_theme: usize,
    /// The ink band's pixels that are not the launch's `Normal`.
    ink: usize,
    /// The editor band's pixels of [`LIVE_NORMAL_BG`] in the live capture.
    live_control: usize,
    /// The preview band's pixels of [`LIVE_NORMAL_BG`] in the live capture.
    live_sample: usize,
}

/// The two-launch PREVIEW-APPEARANCE scenario, run as one `sh -c` string inside ONE
/// `cage`: `APPEARANCE_SCENARIO`'s two-launch shape with [`PREVIEW_SCENARIO`]'s
/// preview leg inside each launch.
///
/// Each launch exports its own `WOLF_CONFIG_DIR` **and** its own `WOLF_STATE_DIR`,
/// deliberately overriding both of the ones [`cage_command`] sets. The config one is
/// what makes the appearance the variable; the state one is what keeps launch 1's
/// persisted two-pane layout out of launch 2 — see [`smoke_state_dir_at`], where the
/// consequence of sharing is written out.
///
/// The launch body is a shell FUNCTION rather than two copies, because the two runs
/// must differ in nothing but their paths and their two exit codes: a preview
/// leg duplicated by hand is a preview leg that can be edited on one side only, and
/// this smoke's whole design is that the two launches are the same run at two
/// settings. Its eight positional parameters are saved into named variables
/// immediately, since `wait_ready` and `quit_app` rebind `$1`.
///
/// The eighth, the live capture's path, comes from `LIVE_PNG_DARK` or `LIVE_PNG_LIGHT`. When it
/// is set, the launch then sets `Normal`'s background to `LIVE_NORMAL` with the preview open and
/// captures again; a caller that sets neither runs the launch without that step.
///
/// Exit codes are PER LAUNCH, `APPEARANCE_SCENARIO`'s scheme exactly: `11` run 1's
/// app died before it was ready for input; `14` run 1's window-list readback never
/// appeared; `15` and `18` the same two for run 2. Per-launch codes, for the reason that
/// smoke gives: "an app died before it was ready for input" is a different investigation
/// depending on which appearance it was reading. The prelude's `quit_app` ends each run,
/// with its own 241 and 242, and its stderr label names the run.
///
/// A `grim` failure has no code of its own: it aborts under `set -eu` and the cage
/// status carries grim's own. That is deliberate — a capture that did not happen is
/// not a preview finding, and the appearance smoke's assertion 2 names it anyway.
pub(crate) const PREVIEW_THEME_SCENARIO: &str = r#"
set -eu

# SETTLE is the settle between steps; see SCENARIO.
WAIT_INTERVAL=0.2
SETTLE=1.0
FILE_TRIES=100
# PREVIEW_SETTLE -- budgeted FROM THE CALL, not from the web view's Started event.
# PREVIEW_SCENARIO's doc comment carries the measurement behind it. It is spent TWICE
# here, and BOTH spends are cold opens: run 2 is a brand new process with a brand new
# WebProcess. Do not trim it.
PREVIEW_SETTLE=2.0

cleanup() {
    set +e
    if [ -n "${app_pid:-}" ]; then
        kill "$app_pid" 2>/dev/null
        wait "$app_pid" 2>/dev/null
    fi
}
trap cleanup EXIT INT TERM HUP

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
    echo "wolf-gnome preview-appearance smoke: readback file $f never appeared (or stayed empty)." >&2
    return 1
}

# ONE launch, end to end. The two runs call it with different paths and different
# exit codes and are otherwise the same run -- which is the whole design of this
# smoke, so the body must never be duplicated.
#
# The eight parameters are saved into named variables FIRST: wait_ready and
# quit_app below rebind the positional parameters for their own calls.
run_launch() {
    cfg=$1
    state=$2
    png=$3
    wins=$4
    code_died=$5
    code_file=$6
    label=$7
    live=$8

    # Both exports deliberately override what `cage_command` set: the helper's
    # directories are shared, and this smoke needs the appearance to be the one
    # variable AND each launch's persistence to be its own.
    WOLF_CONFIG_DIR="$cfg"
    WOLF_STATE_DIR="$state"
    export WOLF_CONFIG_DIR WOLF_STATE_DIR

    "$WOLF_BIN" &
    app_pid=$!
    wait_ready "$app_pid" "$code_died" "wolf-gnome preview-appearance smoke $label"

    # --- Step 1: open the SOURCE in the window's ONE pane --------------------
    #
    # One pane is what makes the geometry deterministic: the other-pane Preview in
    # step 2 splits it, and a split of ONE pane can only produce two. See the
    # smoke's doc comment for the rest of that chain.
    wtype -- ":e $SRC_FILE"
    wtype -k Return
    sleep "$SETTLE"

    # --- Step 2: drive PREVIEW IN ANOTHER PANE through the command palette ----
    #
    # Ctrl+Shift+P, the query, Enter. The OTHER-PANE command and not plain Preview:
    # Preview binds in place, so from one pane it would leave no editor pane for
    # the appearance smoke's control band and no right half for its sample band.
    # Neither has an accelerator row of its own, so the palette and the :Wolf* Ex
    # commands are their only two routes.
    wtype -M ctrl -M shift -k p -m shift -m ctrl
    sleep "$SETTLE"
    wtype -- "$PREVIEW_OTHER_PANE_QUERY"
    sleep "$SETTLE"
    wtype -k Return
    sleep "$PREVIEW_SETTLE"

    # --- Step 3: the capture, with the preview pane live ---------------------
    grim "$png"

    # --- Step 4: NEOVIM's own answer about what its windows hold -------------
    #
    # Taken AFTER the capture on purpose: this typed command line is drawn by the
    # cmdline strip, and the capture must not carry it. Joined with a COMMA rather
    # than a space because a preview scratch's own name contains one.
    wtype -- ":call writefile([join(map(tabpagebuflist(), {_, b -> fnamemodify(bufname(b), ':t')}), ',')], '$wins')"
    wtype -k Return
    wait_file "$wins" || exit "$code_file"

    # --- Step 5: a live change of Normal's background, the preview still open --
    if [ -n "$live" ]; then
        wtype -- ":hi Normal guibg=$LIVE_NORMAL"
        wtype -k Return
        sleep "$PREVIEW_SETTLE"
        grim "$live"
    fi

    quit_app "wolf-gnome preview-appearance smoke $label"
}

run_launch "$CONFIG_DIR_DARK" "$STATE_DIR_DARK" "$OUT_PNG_DARK" "$WINS_DARK" \
    11 14 "run 1 (appearance: dark)" "${LIVE_PNG_DARK:-}"

run_launch "$CONFIG_DIR_LIGHT" "$STATE_DIR_LIGHT" "$OUT_PNG_LIGHT" "$WINS_LIGHT" \
    15 18 "run 2 (appearance: light)" "${LIVE_PNG_LIGHT:-}"

exit 0
"#;

/// What [`PREVIEW_THEME_SCENARIO`]'s own exit codes mean, for a failure message. It names no
/// path, so each caller prints the two window-list readbacks' paths itself.
pub(crate) const PREVIEW_THEME_EXITS: &str = "Exit 11: run 1's app died before it was ready for \
     input. Exit 14: run 1's window-list readback never appeared. Exit 15 or 18: the same two for \
     run 2.";

/// A preview's page shows the editor's `Normal` background under each configured `appearance`,
/// with text over it, and follows a live change of `Normal`.
///
/// ## The scenario
///
/// Two launches inside ONE `cage`, at the two configured appearances, each opening the same
/// document into a preview pane beside its source and capturing its own PNG, then setting
/// `Normal`'s background to [`LIVE_NORMAL_BG`] with `:hi` and capturing again. This test decodes
/// each with `cairo::ImageSurface::create_from_png` and samples it at derived rectangles.
/// `tesseract` reads no colour, so the evidence is the colour of pixels.
///
/// The appearance reaching Neovim is `configured_appearance_reaches_neovims_background_under_cage`'s
/// claim, and `preview_code_block_background_follows_the_configured_appearance_under_cage` reads
/// Neovim's code-block colour on the page at both appearances. This smoke
/// claims what joins the page to the editor: its background is the `Normal` the grid fills
/// with, not its palette's own, at both appearances and after a change made while it is open.
///
/// ## Why the preview is deterministically the RIGHT half
///
/// The whole geometry rests on this and it is not obvious, so it is written out
/// rather than assumed. Each launch opens the source in the window's ONE pane, so:
///
/// 1. From a one-pane window `WolfCore::other_pane_window` answers `Some(0)`, so the
///    shell passes `0` and core SPLITS rather than reusing a window: there is no other pane
///    to reuse, whatever the one pane holds.
/// 2. The Lua's `wolf_do_split('v')` emits a Split intent naming the ORIGINAL window
///    as `from`.
/// 3. Core's `apply_split` builds `Frame::Split { children: [Leaf(target),
///    Leaf(new_pane)] }` — the target first, the new pane second.
/// 4. Core's `PaneTree::pane_rects` walks a split's children LEFT TO RIGHT.
/// 5. Core's `PaneTree::split` gives that new two-child frame EQUAL weights, half
///    each (`HALF` twice), so the boundary between the two panes lands
///    at the pane area's horizontal MIDPOINT — which is exactly where
///    [`preview_theme_preview_columns`] and [`preview_theme_editor_columns`] cut.
///    A change to those weights would move the boundary and silently eat part of
///    the sample band without reddening anything.
///
/// So the new pane is the right half whatever Neovim's `'splitright'` says, and the
/// source stays in the left one. Assertion 5's ceiling on the palette's own background is
/// what makes that self-checking: the editor never paints that colour, and a page that keeps
/// its palette's background paints the whole band with it.
///
/// ## Why the background alone cannot show a document
///
/// The page's background is the editor's own, and the web view's background before and around
/// the page is too, so a pane showing an editor grid, an empty page or a view that never
/// painted reads the same band as a rendered document. Assertion 5's ceiling on the palette's
/// own background is what the page's background is judged by, and assertion 5c, ink over
/// `Normal`'s background in the band above, is what shows a document rendered there.
///
/// ## Readings first
///
/// Both launches' readings are printed before any assertion runs, so a run red on the first
/// launch still measures the second.
///
/// ## Assertions, classified
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | `status.success()` | precondition — the two-launch cage scenario ran to completion |
/// | 2 | all four PNGs present, each decoding at exactly `CAGE_OUTPUT_W_EXPECTED` x `CAGE_OUTPUT_H_EXPECTED` | precondition — and the one that makes every derived rectangle below mean what it says |
/// | 3 | each launch's `tabpagebuflist()` readback, sorted, is the preview scratch plus the source | precondition — a preview pane exists at all, and exactly two panes do |
/// | 4 | at least [`CONTROL_MIN_NORMAL_FRACTION`] of the EDITOR band is this launch's `Normal` | **control** — the colour assertion 5 wants is the one the editor shows |
/// | 5 | at least [`SAMPLE_MIN_THEME_FRACTION`] of the PREVIEW band is this launch's `Normal`, and at most [`SAMPLE_MAX_OTHER_FRACTION`] each is the other appearance's `Normal` and this palette's own background | **discriminator** — the page's background is `Normal`'s, not its palette's |
/// | 5c | the ink band carries at least [`THEME_MIN_INK_PX`] pixels that are not this launch's `Normal` | **discriminator** — the page rendered its document |
/// | 6 | in the live capture, at least [`SAMPLE_MIN_THEME_FRACTION`] of the preview band and [`CONTROL_MIN_NORMAL_FRACTION`] of the editor band are [`LIVE_NORMAL_BG`] | **discriminator** — an open page follows a change of `Normal` |
///
/// ## The conventions it obeys
///
/// A fresh temp working directory ([`make_temp_cwd`], mandatory — the captive
/// Neovim's swap directory is keyed on it); [`require_smoke_env`]'s cage slot and runtime directory for the whole body; one
/// `sh -c` string through [`cage_command`], the single environment helper and the
/// only place the compositor is spawned; per-launch config AND state directories; and
/// eight exit codes naming eight causes, four per launch.
///
/// It asserts no OCR term, so it contributes no row to `ASSERTED_OCR_TERMS`, and it
/// creates its one fixture only in its own cwd where nothing reads it as text, so it
/// contributes no row to `RELAUNCH_FIXTURE_NAMES` either. That the seeded config
/// really carries an `appearance` key at all — the one field `wolf_core` defaults to
/// `auto`, which under `cage` resolves against a settings portal that does not exist
/// — is guarded once for the whole file by
/// [`the_shared_smoke_config_pins_the_appearance_every_ocr_smoke_assumes`], so it is
/// not restated here.
#[test]
fn preview_document_follows_the_configured_appearance_under_cage() {
    const SMOKE: &str = "preview_document_follows_the_configured_appearance_under_cage";

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");

    // Nothing here is OCR'd; the fillers keep this smoke's page the same shape as the others'.
    let cwd = make_temp_cwd();
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[(PREVIEW_THEME_SOURCE_FILE, PREVIEW_THEME_SOURCE_BODY)],
    );

    // Both launches run at SMOKE_FONT_PT: the appearance is the ONE variable.
    let config_dark = smoke_config_dir_at(
        &cwd,
        PREVIEW_THEME_DARK_SUFFIX,
        SMOKE_FONT_PT,
        APPEARANCE_FORCED_DARK,
        None,
    );
    let config_light = smoke_config_dir_at(
        &cwd,
        PREVIEW_THEME_LIGHT_SUFFIX,
        SMOKE_FONT_PT,
        APPEARANCE_FORCED_LIGHT,
        None,
    );
    let state_dark = smoke_state_dir_at(&cwd, PREVIEW_THEME_DARK_SUFFIX);
    let state_light = smoke_state_dir_at(&cwd, PREVIEW_THEME_LIGHT_SUFFIX);

    assert_ne!(
        config_dark,
        config_light,
        "{SMOKE}: both runs were pointed at the SAME config directory {}, so they would read the \
         same appearance and the two launches would be one run twice. The two suffixes \
         ({PREVIEW_THEME_DARK_SUFFIX:?} and {PREVIEW_THEME_LIGHT_SUFFIX:?}) must differ.",
        config_dark.display()
    );
    assert_ne!(
        state_dark,
        state_light,
        "{SMOKE}: both runs were pointed at the SAME state directory {}. Launch 1 quits with a \
         preview pane open, so its saved window state records a two-pane layout with a live \
         preview pane — which launch 2 would then RESTORE, so its own Preview press would split a SECOND \
         time and put its preview in a pane none of the derived \
         rectangles below is aimed at. See `smoke_state_dir_at`.",
        state_dark.display()
    );

    let png_dark = runtime_dir.join(PREVIEW_THEME_DARK_PNG_NAME);
    let png_light = runtime_dir.join(PREVIEW_THEME_LIGHT_PNG_NAME);
    let live_dark = runtime_dir.join(PREVIEW_THEME_DARK_LIVE_PNG_NAME);
    let live_light = runtime_dir.join(PREVIEW_THEME_LIGHT_LIVE_PNG_NAME);
    let wins_dark = runtime_dir.join(PREVIEW_THEME_DARK_WINS_NAME);
    let wins_light = runtime_dir.join(PREVIEW_THEME_LIGHT_WINS_NAME);
    for path in [
        &png_dark,
        &png_light,
        &live_dark,
        &live_light,
        &wins_dark,
        &wins_light,
    ] {
        clear_evidence(path, SMOKE);
    }
    let (live_r, live_g, live_b) = LIVE_NORMAL_BG;

    let mut cmd = cage_command(PREVIEW_THEME_SCENARIO, &cwd, &runtime_dir);
    cmd.env("WOLF_BIN", bin)
        .env("SRC_FILE", PREVIEW_THEME_SOURCE_FILE)
        .env("PREVIEW_OTHER_PANE_QUERY", PREVIEW_OTHER_PANE_QUERY)
        .env("CONFIG_DIR_DARK", &config_dark)
        .env("CONFIG_DIR_LIGHT", &config_light)
        .env("STATE_DIR_DARK", &state_dark)
        .env("STATE_DIR_LIGHT", &state_light)
        .env("OUT_PNG_DARK", &png_dark)
        .env("OUT_PNG_LIGHT", &png_light)
        .env("LIVE_PNG_DARK", &live_dark)
        .env("LIVE_PNG_LIGHT", &live_light)
        .env(
            "LIVE_NORMAL",
            format!("#{live_r:02x}{live_g:02x}{live_b:02x}"),
        )
        .env("WINS_DARK", &wins_dark)
        .env("WINS_LIGHT", &wins_light);

    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless preview-appearance scenario");

    // --- Assertion 1 (precondition): the scenario ran to completion -----------
    assert!(
        status.success(),
        "{SMOKE}: the cage preview-appearance scenario exited unsuccessfully ({status}). Every \
         code names ONE cause in ONE launch. {PREVIEW_THEME_EXITS} Run 1 (`appearance: \
         {APPEARANCE_FORCED_DARK}`) writes its readback at {}, run 2 (`appearance: \
         {APPEARANCE_FORCED_LIGHT}`) at {}. On an exit 11, look first at \
         `appearance::apply_at_launch`: it runs before any widget is built and takes the whole \
         launch with it. {QUIT_APP_EXITS} The label on stderr names the run. Any \
         OTHER status is `grim` or `wtype` failing under `set -eu`, and a grim failure has no code \
         of its own on purpose: a capture that did not happen is not a preview finding. Note this \
         assertion says nothing about whether a preview ever opened — the scenario exits 0 whatever \
         the palette did.",
        wins_dark.display(),
        wins_light.display()
    );

    // Assertion 2 (precondition): presence first, then `decode_capture`'s checks. Every rectangle here
    // is derived from the size it asserts, so read its doc comment first.
    for path in [&png_dark, &png_light, &live_dark, &live_light] {
        assert_png_present(SMOKE, path);
    }
    let dark = decode_capture(&png_dark, SMOKE, "run 1 (appearance: dark)");
    let light = decode_capture(&png_light, SMOKE, "run 2 (appearance: light)");
    let dark_live = decode_capture(&live_dark, SMOKE, "run 1's live capture");
    let light_live = decode_capture(&live_light, SMOKE, "run 2's live capture");

    // Assertion 3 (precondition): Neovim's own window buffer names, read before any pixel, since a band
    // inside a pane that never became a preview fails assertion 5 for nothing.
    let want_windows = {
        let mut want = vec![
            format!("{PREVIEW_READBACK_PREFIX}{PREVIEW_THEME_SOURCE_FILE}"),
            PREVIEW_THEME_SOURCE_FILE.to_string(),
        ];
        want.sort();
        want
    };
    for (label, path) in [
        ("run 1 (appearance: dark)", &wins_dark),
        ("run 2 (appearance: light)", &wins_light),
    ] {
        let got = read_window_buffer_names(path, SMOKE);
        assert_eq!(
            got, want_windows,
            "{SMOKE}: after {label}'s Preview leg the captive Neovim's windows hold {got:?}, not \
             {want_windows:?} (both sorted, so window order is not the subject). A SINGLE entry \
             naming {PREVIEW_THEME_SOURCE_FILE:?} means no preview was bound at all — the palette \
             dispatched nothing, or `shell::perform` has no `OpenPreview` arm, or the \
             {PREVIEW_OTHER_PANE_QUERY:?} query matched no row. A SINGLE entry naming the \
             preview scratch means the IN-PLACE Preview ran rather than the other-pane one: the \
             preview replaced the \
             window's only pane, so there is no editor pane for assertion 4's control band and no \
             right half for assertion 5's sample band. THREE entries mean it split twice, which \
             also moves the preview out of the right half. Every rectangle below is derived on the \
             assumption of exactly two side-by-side panes, so none of them means anything until \
             this holds."
        );
    }

    let launches = [
        ThemeLaunch {
            label: "run 1 (appearance: dark)",
            capture: &dark,
            live: &dark_live,
            own: PREVIEW_DARK_BG,
            own_name: "PREVIEW_DARK_BG",
            other: PREVIEW_LIGHT_BG,
            other_name: "PREVIEW_LIGHT_BG",
            theme: THEME_DARK_BG,
            theme_name: "THEME_DARK_BG",
        },
        ThemeLaunch {
            label: "run 2 (appearance: light)",
            capture: &light,
            live: &light_live,
            own: PREVIEW_LIGHT_BG,
            own_name: "PREVIEW_LIGHT_BG",
            other: PREVIEW_DARK_BG,
            other_name: "PREVIEW_DARK_BG",
            theme: THEME_LIGHT_BG,
            theme_name: "THEME_LIGHT_BG",
        },
    ];
    let readings: Vec<ThemeReadings> = launches
        .iter()
        .map(|launch| read_preview_theme_launch(SMOKE, launch))
        .collect();
    for (launch, reading) in launches.iter().zip(&readings) {
        assert_preview_theme_launch(SMOKE, launch, reading);
    }
}

/// The theme smoke's rectangles: the editor and preview bands over the pane area's lower
/// half, and the ink band above the preview band.
struct ThemeBands {
    /// The editor band, assertion 4's.
    control: SampleRect,
    /// The preview band, assertion 5's.
    sample: SampleRect,
    /// The ink band, assertion 5c's.
    ink: SampleRect,
}

impl ThemeBands {
    fn derive() -> Self {
        let (band_y0, band_y1) = preview_theme_band_rows();
        let (preview_x0, preview_x1) = preview_theme_preview_columns();
        let (editor_x0, editor_x1) = preview_theme_editor_columns();
        Self {
            control: SampleRect {
                x0: editor_x0,
                x1: editor_x1,
                y0: band_y0,
                y1: band_y1,
            },
            sample: SampleRect {
                x0: preview_x0,
                x1: preview_x1,
                y0: band_y0,
                y1: band_y1,
            },
            ink: preview_theme_ink_band(),
        }
    }
}

/// Reads one launch of [`preview_document_follows_the_configured_appearance_under_cage`] and
/// prints its readings, asserting only that each rectangle lies inside both captures.
fn read_preview_theme_launch(smoke: &str, launch: &ThemeLaunch<'_>) -> ThemeReadings {
    let label = launch.label;
    let bands = ThemeBands::derive();

    // Non-vacuity: a collapsed or off-edge band would panic in the sampler or report clean percentages
    // over nothing.
    for capture in [launch.capture, launch.live] {
        for (what, rect) in [
            ("control", bands.control),
            ("sample", bands.sample),
            ("ink", bands.ink),
        ] {
            assert!(
                rect.x0 < rect.x1
                    && rect.y0 < rect.y1
                    && rect.x1 <= capture.width
                    && rect.y1 <= capture.height,
                "{smoke}: {label}'s {what} band {rect:?} is degenerate or falls outside the \
                 {}x{} capture. The bands are derived from CAGE_OUTPUT_*_EXPECTED, \
                 OVERLAY_ORIGIN_*_EXPECTED, PANE_ORIGIN_Y_EXPECTED, BAND_X_INSET_PX and \
                 BAND_BOTTOM_CLEARANCE_PX, so this means two of those have crossed — most likely \
                 the overlay origin moved right or down past the inset. Re-measure the overlay \
                 origin; do NOT shrink the insets, which are what keep the bands clear of the \
                 `gtk::Paned` handle and the command-line strip.",
                capture.width,
                capture.height
            );
        }
    }

    let capture = launch.capture;
    let reading = ThemeReadings {
        control_own: capture.count_exactly(bands.control, launch.own),
        sample_own: capture.count_exactly(bands.sample, launch.own),
        sample_other: capture.count_exactly(bands.sample, launch.other),
        sample_theme: capture.count_exactly(bands.sample, launch.theme),
        ink: bands.ink.pixels() - capture.count_exactly(bands.ink, launch.own),
        live_control: launch.live.count_exactly(bands.control, LIVE_NORMAL_BG),
        live_sample: launch.live.count_exactly(bands.sample, LIVE_NORMAL_BG),
    };
    eprintln!(
        "{smoke} readings: {label}: control band {} pixels, sample band {} pixels, ink band {} \
         pixels; {reading:?}",
        bands.control.pixels(),
        bands.sample.pixels(),
        bands.ink.pixels()
    );
    reading
}

/// Assertions 4 to 6 for ONE launch of
/// [`preview_document_follows_the_configured_appearance_under_cage`], on the readings
/// [`read_preview_theme_launch`] took.
///
/// Split out so the two launches run the identical checks: a per-launch block written
/// twice is a per-launch block that can be edited on one side only, and this smoke's
/// whole design is that the two launches differ in exactly one setting.
fn assert_preview_theme_launch(smoke: &str, launch: &ThemeLaunch<'_>, reading: &ThemeReadings) {
    let label = launch.label;
    let bands = ThemeBands::derive();
    let fraction = |count: usize, rect: SampleRect, what: &str| {
        band_fraction(count, rect.pixels(), &format!("{label}: {what}"))
    };

    // --- Assertion 4 (control): the editor shows the Normal assertion 5 wants
    let control_fraction = fraction(reading.control_own, bands.control, "the editor's Normal");
    assert!(
        control_fraction >= CONTROL_MIN_NORMAL_FRACTION,
        "{smoke}: {label}: {control_fraction:.4} of the EDITOR band {:?} — inside the LEFT pane — \
         is {} = {:?}, below the {CONTROL_MIN_NORMAL_FRACTION} floor. That colour is the `Normal` \
         background the captive Neovim reports at this appearance, which assertion 5 wants the \
         page to show, so it must be what the editor fills its grid with. Near zero with the \
         sample band holding the same colour means the panes are the wrong way round — check \
         core's `apply_split`'s child order and `PaneTree::pane_rects`. Near zero everywhere means \
         the captive Neovim's `Normal` is another colour: re-measure PREVIEW_DARK_BG and \
         PREVIEW_LIGHT_BG with `tools/nvim-probe.sh`. Well above zero but under the floor: \
         the source's wrapped text covers more of the band, so shorten \
         `PREVIEW_THEME_SOURCE_BODY` rather than lowering the floor. Captures are retained.",
        bands.control,
        launch.own_name,
        launch.own
    );

    // --- Assertion 5: the page's background is Normal's, not its palette's
    let own_fraction = fraction(reading.sample_own, bands.sample, "the page's Normal");
    let other_fraction = fraction(reading.sample_other, bands.sample, "the other Normal");
    let theme_fraction = fraction(reading.sample_theme, bands.sample, "the palette's own");
    assert!(
        own_fraction >= SAMPLE_MIN_THEME_FRACTION
            && other_fraction <= SAMPLE_MAX_OTHER_FRACTION
            && theme_fraction <= SAMPLE_MAX_OTHER_FRACTION,
        "{smoke}: {label}: the SAMPLE band {:?} — inside the RIGHT, preview pane — is \
         {own_fraction:.4} this appearance's Normal {} = {:?} (needs >= \
         {SAMPLE_MIN_THEME_FRACTION}), {other_fraction:.4} the other appearance's {} = {:?} and \
         {theme_fraction:.4} this palette's own background {} = {:?} (each needs <= \
         {SAMPLE_MAX_OTHER_FRACTION}). The palette's own colour dominant: the page's root carries \
         no `--wolf-normal-bg`, or the theme's body does not read it. The other appearance's \
         Normal dominant: the editor's appearance and the page's disagree. None of the three \
         dominant: the band holds something that is not a page or a pane background, such as \
         WebKit's white, or the fixture grew into the band — shorten \
         `PREVIEW_THEME_SOURCE_BODY` rather than lowering a threshold. Captures are retained; \
         read the band's actual colours out of them before changing any number here.",
        bands.sample,
        launch.own_name,
        launch.own,
        launch.other_name,
        launch.other,
        launch.theme_name,
        launch.theme
    );

    // --- Assertion 5c: the document rendered over Normal's background
    assert!(
        reading.ink >= THEME_MIN_INK_PX,
        "{smoke}: {label}: the ink band {:?}, the preview columns above the sample band, carries \
         {} pixels that are not this appearance's Normal {} = {:?}, below the \
         {THEME_MIN_INK_PX} floor. Assertion 5 passed, so the pane shows Normal's background; \
         this says nothing is drawn on it. An empty page, an editor grid over the preview \
         scratch and a view that never painted all read so. Captures are retained.",
        bands.ink,
        reading.ink,
        launch.own_name,
        launch.own
    );

    // --- Assertion 6: the open page follows a live change of Normal
    let live_sample = fraction(reading.live_sample, bands.sample, "the live page");
    let live_control = fraction(reading.live_control, bands.control, "the live editor");
    assert!(
        live_sample >= SAMPLE_MIN_THEME_FRACTION && live_control >= CONTROL_MIN_NORMAL_FRACTION,
        "{smoke}: {label}: after `:hi Normal guibg=` set LIVE_NORMAL_BG = {LIVE_NORMAL_BG:?} with \
         the preview open, the live capture's preview band is {live_sample:.4} of it (needs >= \
         {SAMPLE_MIN_THEME_FRACTION}) and its editor band {live_control:.4} (needs >= \
         {CONTROL_MIN_NORMAL_FRACTION}). The editor band low too: the change never reached the \
         grid, so the keys or the `:hi` were lost and nothing here is about the preview. The \
         preview band alone low: the open page kept its old background, so the new root style \
         was not sent to it when Normal changed. Captures are retained."
    );
}
