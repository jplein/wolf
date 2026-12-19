//! The preview-link smoke: a click on a link the page draws repoints its pane at the linked
//! file.

use super::preview::PREVIEW_READBACK_PREFIX;
use super::preview_appearance::preview_theme_pane_area;
use super::*;

// Preview-link-click fixtures live in a subdirectory, so a relative href cannot resolve by luck.
// See notes/crates/wolf-gnome/tests/smoke_headless/preview_link.rs.md#preview-link-click-fixtures

/// Preview-link smoke: the subdirectory of the temp cwd both fixtures live in.
///
/// **Load-bearing, not tidiness.** It is the one thing that makes the base URI
/// FALSIFIABLE: it puts the directory the link resolves in somewhere other than the
/// captive Neovim's working directory, so a `None` base — which delivers the raw
/// relative href — resolves to a path that does not exist. Moving either fixture back
/// to the project root silently disarms the second falsifier on
/// [`preview_link_click_repoints_the_pane_under_cage`], which is exactly how that
/// falsifier was found to be no falsifier at all.
const LINK_FIXTURE_DIR: &str = "lnkdir";

/// Preview-link smoke: the SOURCE file, whose first line is one wide link, as a path
/// RELATIVE TO THE TEMP CWD.
///
/// It carries the [`LINK_FIXTURE_DIR`] prefix because the readback asserts on this
/// exact string twice over: `:e` is given it verbatim, and
/// `wolf_ensure_preview_buf` names the preview scratch
/// `Preview: <cwd-relative path>`, which for this source is
/// `Preview: lnkdir/lnkfrom.md`.
pub(crate) const LINK_SOURCE_FILE: &str = "lnkdir/lnkfrom.md";

/// Preview-link smoke: the file the link points at, as a path relative to the temp
/// cwd — the answer a CORRECT base URI produces.
pub(crate) const LINK_TARGET_FILE: &str = "lnkdir/lnkinto.md";

/// The href written into [`LINK_SOURCE_LINE`]: the target named RELATIVE TO THE
/// SOURCE, so it carries no directory component at all.
///
/// ## The arithmetic, which is the whole point of the subdirectory
///
/// With the base URI in place, WebKit resolves this against
/// `file://<cwd>/lnkdir/lnkfrom.md` — RFC 3986 replaces the last segment — and the
/// handler is given `<cwd>/lnkdir/lnkinto.md`, which exists.
///
/// With a `None` base the handler is given this string RAW (measured:
/// `uri="lnkinto.md"`), `classify` answers its schemeless row, and Lua's
/// `filereadable` resolves it against the captive Neovim's cwd — `<cwd>/lnkinto.md`,
/// which does NOT exist. `wolf_preview_file` answers 0, the pane is left alone, and
/// the readback assertion reddens.
///
/// Both halves are checked executably in the smoke rather than trusted: this string
/// must appear in [`LINK_SOURCE_LINE`] as a whole markdown destination `](…)`, must
/// carry no path separator, must equal [`LINK_TARGET_FILE`] minus its
/// [`LINK_FIXTURE_DIR`] prefix, and the file the wrong resolution would find must be
/// absent from the temp cwd. Put a directory back into the href and both resolutions
/// succeed again.
const LINK_TARGET_HREF: &str = "lnkinto.md";

/// First line of [`LINK_SOURCE_FILE`], MEASURED as the geometry
/// [`LINK_CLICK_X`] / [`LINK_CLICK_Y`] were derived against.
///
/// The link TEXT is what decides the rendered rectangle; the href is not drawn at
/// all. Twenty-four `L`s at the preview stylesheet's 16 px body size span some two hundred px, and
/// `L` is chosen because it is a tall, unambiguous glyph whose stroke gives the
/// blue-dominant predicate plenty of pixels to find. **Changing the link text moves
/// the cluster and invalidates the click constants**; the calibration assertion is
/// what turns that into a named failure rather than a silent miss.
///
/// The href half is [`LINK_TARGET_HREF`] spelled out, because a const cannot
/// interpolate another; the smoke asserts the two agree.
const LINK_SOURCE_LINE: &str = "[LLLLLLLLLLLLLLLLLLLLLLLL](lnkinto.md)";

/// Body of [`LINK_TARGET_FILE`]. Never OCR'd — the readback is the observable — but
/// non-empty so the followed preview has a document to render.
const LINK_TARGET_BODY: &str = "# ZZTARGETQUEBEC\n\nkilo lima mike, november oscar.";

/// Name of the file the captive Neovim writes its window/buffer list into BEFORE the
/// click.
pub(crate) const LINK_READBACK_BEFORE_NAME: &str = "lnkwina.txt";

/// Name of the same readback taken AFTER the click.
pub(crate) const LINK_READBACK_AFTER_NAME: &str = "lnkwinb.txt";

/// Name of the file the captive Neovim writes its current window's buffer name into BEFORE
/// the click.
pub(crate) const LINK_CUR_BEFORE_NAME: &str = "lnkcura.txt";

/// Name of the same current-window readback taken AFTER the click.
pub(crate) const LINK_CUR_AFTER_NAME: &str = "lnkcurb.txt";

/// The BLUE channel a pixel must exceed to be a candidate for the rendered link
/// colour.
///
/// The link colour is [`LINK_GROUP_FG`], which the smoke gives its Neovim's link group, against
/// `Normal`'s page background of blue channel 27 and `#e0e2ea` body text under
/// [`SMOKE_APPEARANCE`]'s `dark`, so a high blue channel alone already separates the link from
/// everything else on the page but the text.
const LINK_BLUE_MIN_B: u8 = 150;

/// How far the blue channel must exceed the RED channel for a pixel to count as link
/// ink.
///
/// This is the half that rejects `Normal`'s near-grey body text: `#e0e2ea` has a
/// blue channel of 234, comfortably over [`LINK_BLUE_MIN_B`], and only the
/// blue-over-red margin tells it apart from the link. `#4ea1ff` clears it by 177.
const LINK_BLUE_MIN_MARGIN: u16 = 60;

/// The foreground the link smoke gives `@markup.link.label.markdown_inline`, the group a
/// preview's link takes its colour from, as a packed `0xRRGGBB`.
///
/// Neovim's built-in colorscheme sets no link foreground, so a link there is drawn in `Normal`'s
/// `#e0e2ea`, whose blue clears red by 10, short of [`LINK_BLUE_MIN_MARGIN`]. Seeded through
/// [`seed_smoke_highlights`], it gives the page the blue [`is_link_blue`] finds.
pub(crate) const LINK_GROUP_FG: u32 = 0x004e_a1ff;

/// How far inside the preview pane's LEFT and RIGHT edges the link search starts.
///
/// It keeps the search off both pane boundaries: the `gtk::Paned` handle and the
/// editor pane beyond it on the left, the window edge on the right. Nothing there is
/// part of the rendered document, and a pane-spanning mark inside the rectangle would
/// swell the located cluster to the whole pane and make the containment assertion below
/// pass for any click point at all — which is what [`LINK_CLUSTER_MAX_W_PX`] fires on.
///
/// **[`BAND_X_INSET_PX`] cannot be reused here**, and the reason is measured: it is 80
/// px, while the link's first glyph sits about twenty px right of the pane boundary, so an
/// 80 px inset would start the search tens of px INSIDE the link and cut the cluster in half. Ten
/// pixels clears the boundary and still leaves the whole link inside.
pub(crate) const LINK_SEARCH_INSET_X_PX: f64 = 10.0;

/// How far below the preview pane's own TOP edge the link search starts.
///
/// The same boundary clearance as [`LINK_SEARCH_INSET_X_PX`], with more room because
/// there is nothing to lose: the pane's top edge is at y = 47 and the link's first row
/// is well over 40 px below it, so 40 px of clearance costs nothing and keeps the pane's own top
/// boundary well outside the rectangle. The search's BOTTOM is
/// [`BAND_BOTTOM_CLEARANCE_PX`] above the output, which that constant's own doc comment
/// explains — it clears the window's full-width command-line strip, where a Neovim
/// message could draw in a colour this binary takes no position on.
const LINK_SEARCH_INSET_Y_PX: f64 = 40.0;

/// x of the point injected at the rendered link, in absolute output pixels.
///
/// With [`LINK_CLICK_Y`], it is the centroid of the rendered link's [`is_link_blue`]
/// cluster inside the preview pane, in capture A at the pinned output. Assertion 3 of
/// [`preview_link_click_repoints_the_pane_under_cage`] re-derives that cluster from every
/// run's own capture and checks that it contains this point, and assertion 4 checks that a
/// click there moves the captive Neovim's `tabpagebuflist()` readback to the target.
///
/// The run that measured the centroid used the fixture FILENAMES `alpha.md` / `beta.md` at
/// the project ROOT rather than [`LINK_SOURCE_FILE`] / [`LINK_TARGET_FILE`] under
/// [`LINK_FIXTURE_DIR`]. Neither difference can move the rectangle, and the reasons
/// are structural rather than hopeful:
///
/// * An href is never drawn — only the link TEXT is — and [`LINK_SOURCE_LINE`]'s text
///   is byte-identical to the measured one, so the rendered document is the same
///   bytes. Core's page holds no filename.
/// * The source's PATH does grow, and it is drawn: the pane's statusbar strip renders
///   it on the secondary line. That strip cannot move the web view's origin, because
///   `statusbar_layout::statusbar_layout` derives its height from the two FONT SIZES
///   alone and never from its text. Its band's lower rows do fall inside the search
///   rectangle, and what they hold there is grey theme text, which [`is_link_blue`]'s
///   blue-over-red margin rejects.
/// * The sidebar gains a directory row. The pane area is built from
///   [`OVERLAY_ORIGIN_X_EXPECTED`], a fixed widget corner every pane smoke shares, so
///   a row's text cannot move it.
///
/// It is recorded rather than smoothed over, because a reader comparing this note with
/// the run log would otherwise wonder which fixture the constants came from — and
/// because the constant is RE-VERIFIED on every run by the calibration assertion,
/// which re-derives the cluster from that run's own capture A. That assertion, not
/// this note, is what makes the claim above checked rather than argued.
///
/// **Do not tune this to make a run pass.** The smoke re-asserts the calibration out
/// of its own capture before it uses the number, so a layout change fails there, with
/// a message naming the layout — which is the failure this binary records at the
/// "stayed green while describing a layout that no longer existed" note.
const LINK_CLICK_X: i64 = 900;

/// y of the same point. See [`LINK_CLICK_X`] for the measurement.
const LINK_CLICK_Y: i64 = 171;

/// The widest the located link cluster may be, in pixels.
///
/// An ACCEPTANCE CRITERION rather than a tuned number, and the half that stops the
/// containment assertion below from holding vacuously: the measured cluster is some two
/// hundred px wide, while any pane-spanning blue would produce something near the search
/// rectangle's own ~484 px. 400 sits far above the one and below the other, so the two
/// readings are never ambiguous.
pub(crate) const LINK_CLUSTER_MAX_W_PX: usize = 400;

/// The tallest the located link cluster may be, in pixels.
///
/// The same criterion on the other axis, and the sharper of the two: the link is ONE
/// line of 16 px body text and measured about a dozen rows tall, while anything spanning
/// the pane's height would be hundreds. 48 is several times the measurement and an order of
/// magnitude below the alternative.
pub(crate) const LINK_CLUSTER_MAX_H_PX: usize = 48;

/// Body of [`preview_link_click_repoints_the_pane_under_cage`], appended to
/// [`POINTER_PREAMBLE`].
///
/// Open the source in the window's ONE pane, open its preview with `:WolfPreview`,
/// capture, read the window list and the current window back, CLICK the rendered link,
/// read both back again, capture again.
///
/// ## Why `:WolfPreview` rather than the command palette
///
/// Of Preview's routes, this one takes the Ex command, unlike its sibling
/// preview smokes. A palette query is matched as a subsequence and can in principle be
/// reordered by ranking (see [`PREVIEW_QUERY`]); the Ex command names one command and
/// cannot be reordered by anything. That matters more here than elsewhere because this
/// smoke's whole geometry — and therefore its measured click point — depends on the
/// preview landing in the RIGHT half, so a palette that activated the other row would
/// fail on a pixel search rather than on something legible. It is also the exact path
/// the click measurement was taken through.
///
/// ## Why the preview is deterministically the RIGHT half
///
/// One pane is open when Preview in Another Pane fires, and it SPLITS: a split of one
/// pane can only produce two, and the new one is the right half. The rest of the chain
/// is written out on
/// [`preview_document_follows_the_configured_appearance_under_cage`] and is not
/// restated here.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// None. A missing readback is the preamble's own `exit 14`, and a `grim` failure
/// aborts under `set -eu` carrying grim's own status.
const POINTER_LINK_BODY: &str = r#"
# PREVIEW_SETTLE -- budgeted FROM THE CALL, not from the web view's Started event, and
# defined HERE because POINTER_PREAMBLE has no preview leg of its own;
# PREVIEW_SCENARIO's doc comment carries the measurement. It is spent TWICE below, and
# both spends are full loads: the follow re-establishes the base URI, so it goes through
# load_html rather than a body swap.
PREVIEW_SETTLE=2.0

# --- Step 1: the source in the window's ONE pane ----------------------------
#
# One pane is what makes the split deterministic, which is what puts the preview
# in the RIGHT half the click constants were measured against.
#
# $LINK_SOURCE_FILE carries its SUBDIRECTORY, and is typed RELATIVE so the buffer's
# name is the cwd-relative path the readback below compares against.
wtype -- ":e $LINK_SOURCE_FILE"
wtype -k Return
sleep "$SETTLE"

# Ask the captive Neovim what its windows hold, into the file named by $1. Joined
# with a COMMA rather than a space because a preview scratch's own name contains one
# (it is "Preview: <cwd-relative path>"); the Rust side splits on the comma and sorts
# before comparing, so window order is not the subject.
#
# `bufname(b)` RAW, deliberately unlike the sibling preview scenarios' `:t`: this
# smoke's fixtures live in a subdirectory, and a tail would drop it -- turning
# "Preview: lnkdir/lnkinto.md" into "lnkinto.md", which is also what the SOURCE
# pane's entry would tail to. That collapse would cost the assertion both its
# "Preview: " prefix (the half no sidebar row or :e toast can forge) and the
# directory (the half that separates the correct resolution from the cwd-relative
# one). PREMISE, and the reason the BEFORE readback is asserted as a precondition:
# a buffer's name is the string it was given -- the relative path typed at `:e` for
# the source, and nvim_buf_set_name's argument for the preview scratch, which
# wolf_ensure_preview_buf builds as "Preview: " .. fnamemodify(abs, ':.').
read_wins() {
    wtype -- ":call writefile([join(map(tabpagebuflist(), {_, b -> bufname(b)}), ',')], '$1')"
    wtype -k Return
    wait_file "$1" || exit 14
}

# The current window's buffer name, raw for the same reason read_wins' are.
read_cur() {
    wtype -- ":call writefile([bufname('%')], '$1')"
    wtype -k Return
    wait_file "$1" || exit 14
}

# --- Step 2: open the preview BESIDE the source, by its Ex command ------------
#
# An Ex command and not the palette: see this const's doc comment. The OTHER-PANE
# one, because `:WolfPreview` binds in place and would leave this one-pane window
# showing only the preview -- with no editor half for the click geometry below.
wtype -- ":WolfPreviewInOtherPane"
wtype -k Return

# The COLD open budget: the blocking open_preview RPC, the wake carrying the
# wolf_windows notification, the lazily-created WebView's WebProcess spawn, core's
# render of the pushed body and the full load_html. PREVIEW_SCENARIO's doc comment
# carries the measurement behind this value.
sleep "$PREVIEW_SETTLE"

# --- Step 3: park the pointer, then capture A --------------------------------
#
# The pointer goes to the far top-left first. grim does not composite the cursor by
# default, so this is belt-and-braces -- but capture A is what the CALIBRATION is read
# out of, and a cursor glyph over the link would be read as link ink.
hsend motion 1 1
sleep "$SETTLE"
grim "$OUT_PNG_BEFORE"

# --- Step 4: the BEFORE readback ---------------------------------------------
#
# Taken AFTER the capture on purpose: the typed command line is drawn by the cmdline
# strip, and capture A must carry no typed text at all.
read_wins "$LINK_WINS_BEFORE"
read_cur "$LINK_CUR_BEFORE"

# --- Step 5: THE CLICK, at the measured centroid of the rendered link --------
#
# The pointer is parked at (1, 1) from step 3, so this motion crosses into the preview
# pane and produces a real leave/enter/motion sequence rather than a no-op
# motion_absolute to a position the pointer already occupies -- the same reason
# POINTER_WEDGE_BODY nudges before its click.
#
# The press makes the preview the active pane through the web view's capture-phase
# click gesture, which claims nothing, so the event still reaches WebKit's DOM hit
# test: the `decide-policy` handler answers the navigation with ignore() and hands the
# resolved URI to core's preview::link::classify. GTK keyboard focus stays off the view, which
# is set_focusable(false)/set_can_focus(false).
hsend motion "$LINK_CLICK_X" "$LINK_CLICK_Y"
hsend press "$BTN_LEFT"
hsend release "$BTN_LEFT"

# The follow costs a blocking preview_file, core's render, a wake and a full
# load_html -- the same budget a cold open does.
sleep "$PREVIEW_SETTLE"

# --- Step 6: the AFTER readback ----------------------------------------------
read_wins "$LINK_WINS_AFTER"
read_cur "$LINK_CUR_AFTER"

# --- Step 7: park the pointer again, then capture B --------------------------
#
# No assertion reads capture B; it is retained for post-mortem, so a failing run can
# be looked at rather than re-derived.
hsend motion 1 1
sleep "$SETTLE"
grim "$OUT_PNG"

hsend quit
exit 0
"#;

/// Clicking a LINK inside a rendered preview repoints that pane at the linked file.
///
/// ## What it proves that nothing else can
///
/// That a synthetic `wl_pointer` click reaches WebKit's DOM hit test at all, and that
/// everything downstream of it runs: the `decide-policy` handler filtering on
/// `NavigationAction` + `LinkClicked`, answering the decision with `ignore()` and
/// acting out of band; core's `preview::link::classify` reading a `wolf-preview:` URI WebKit
/// resolved against the base [`wolf_core::preview::link::base_uri_for`] built; the liveness gate
/// in `preview_ui::preview_file_press`; and the blocking `WolfCore::preview_file`
/// rebinding the pane's PREVIEW WINDOW rather than opening a new pane. Every one of
/// those is unreachable from a keyboard: the web view is
/// `set_focusable(false)`/`set_can_focus(false)` and must stay so, or
/// `click_then_close_keeps_keyboard_input_alive_under_cage` breaks.
///
/// Assertions 5 and 6 add that the same press makes the preview the active pane, so one click
/// is shown both to activate the pane and to follow the link.
///
/// ## The two assertions name DIFFERENT causes, which is why there are two
///
/// **Assertion 3 is the CALIBRATION**, re-derived from this run's own capture A: the
/// blue-dominant pixels inside the preview pane must form ONE small cluster, and
/// [`LINK_CLICK_X`] / [`LINK_CLICK_Y`] must fall inside it. Without it the click point
/// is a bare number, and this binary already records what that costs — a smoke that
/// "stayed green while describing a layout that no longer existed". A failure HERE
/// means the rendered link is not where it was measured (a font, a stylesheet, a pane
/// geometry or an output size moved); a failure in assertion 4 means the link is
/// exactly where it was measured and the CLICK did not do its job. Those are different
/// investigations and the messages say so.
///
/// The tightness half of assertion 3 is not decoration. A bounding box is satisfied by
/// any point inside it, so a cluster swollen to the whole pane — which any
/// pane-spanning blue-dominant mark would produce, chrome drawn at the pane's own edge
/// being the obvious way to get one — would contain the click constant whatever it was.
/// The width and height ceilings are what keep "the constant is inside the link" from
/// degenerating into "the constant is inside the pane".
///
/// **Assertion 4 is the EVIDENCE**, and it is a Neovim readback rather than OCR: after
/// a successful follow, `tabpagebuflist()` names a preview scratch
/// `Preview: <target>` where it named `Preview: <source>`. That is an exact string
/// produced by Neovim itself, and no sidebar row, `:e` toast or web-view pixel can
/// satisfy it.
///
/// ## The fixtures live in a SUBDIRECTORY, and that is what makes the BASE URI visible
///
/// Read [`LINK_FIXTURE_DIR`] and [`LINK_TARGET_HREF`] before touching either fixture.
/// The short version: with both files at the project root — where they started — the
/// second falsifier below was **no falsifier at all**. A red run restored
/// `view.load_html(html, None)` and this smoke stayed green, because WebKitGTK then
/// hands the handler the RAW relative href (measured: `uri="lnkinto.md"`),
/// core's `classify` answers its schemeless row, and `WolfCore::preview_file`
/// passes that relative path to Lua's `filereadable`, which resolves it against the
/// captive Neovim's WORKING DIRECTORY — which was the source's directory too. The
/// follow succeeded by coincidence of the cwd and the assertion could not see the base
/// URI at all: a check aimed at the right property, looking somewhere the defect could
/// not appear.
///
/// The subdirectory separates the two answers. `lnkinto.md` against the source's own
/// directory is `<cwd>/lnkdir/lnkinto.md`, which exists; the same string against the
/// cwd is `<cwd>/lnkinto.md`, which does not. **Moving either fixture back to the
/// project root, or putting a directory into the href, silently disarms the falsifier
/// again** — which is why the smoke checks both properties, and the absence of
/// `<cwd>/lnkinto.md`, before it launches anything.
///
/// ## The MEASUREMENT behind the click constants
///
/// The constants are the centroid of the link's [`is_link_blue`] cluster
/// (`b > 150 && b > r + 60`) inside the preview pane; [`LINK_CLICK_X`] records it, with the
/// two differences between the measurement run and this smoke — the fixture FILENAMES and
/// the subdirectory they were moved into — and why neither can move the rectangle. Neither
/// is taken on trust: assertion 3 re-derives the cluster from every run's own capture.
///
/// **Do not tune a constant to make a run pass.** Assertion 3 exists precisely so a
/// moved layout is a named failure rather than a silent miss; if it fires, re-measure
/// and record, do not adjust.
///
/// ## The STATED NON-FALSIFIER — read this before reverting anything
///
/// Forcing `preview_ui::document_update` to answer `InPlaceEligible` unconditionally
/// leaves this smoke **green**. Neovim rebinds the preview window either way, so the
/// readback changes either way; what the guard prevents is the linked document being
/// swapped into a body whose BASE URI still points at the previous file's directory,
/// which is invisible to a readback and to a single click. The guard's only falsifiable
/// evidence is `preview_ui::tests::document_update_table`. This is the same shape as
/// the vacuously-passing checks that
/// `notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#evidence` collects
/// ("A red-run demonstration is a deliverable, not a formality"): **a check aimed at
/// the right property, looking somewhere the defect cannot appear.** Saying so
/// here is what stops a later reader trying that revert, seeing green, and concluding
/// the guard is unnecessary.
///
/// The fragment scroll reaches no assertion here either — a scroll offset is invisible
/// to both OCR and a readback — and neither does the external-link arm, since nothing
/// under `cage` can capture a browser opening. Both are pure-table-only, by
/// construction rather than by omission.
///
/// ## Assertions, classified
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | `status.success()` | precondition — the pointer scenario ran to completion |
/// | 2 | both captures present, and the click point is inside the reported output | precondition — `grim` produced images and the injected point was not clamped |
/// | 3 | capture A's blue cluster is ONE small rectangle and contains the click constant | **calibration** — the constant still names the rendered link |
/// | 4 | the readback goes from `Preview: <source>` to `Preview: <target>` | **discriminator** — the click reached WebKit AND the whole follow path ran |
/// | 5 | before the click, the current window is the source | precondition — the editor was active when the click came |
/// | 6 | after the click, the current window is `Preview: <target>` | **discriminator** — the click that followed the link also made the preview active |
#[test]
fn preview_link_click_repoints_the_pane_under_cage() {
    const SMOKE: &str = "preview_link_click_repoints_the_pane_under_cage";

    let runtime_dir = require_smoke_env();

    // The fixture's link cannot interpolate a const, so this checks it: a renamed target makes
    // `preview_file` answer 0 and assertion 4 fail with no hint at the fixture.
    let markdown_destination = format!("]({LINK_TARGET_HREF})");
    assert!(
        LINK_SOURCE_LINE.contains(&markdown_destination),
        "{SMOKE}: LINK_SOURCE_LINE = {LINK_SOURCE_LINE:?} does not carry the markdown destination \
         {markdown_destination:?}. The link's href is written into the fixture as a literal \
         because a const cannot interpolate another; if the two drift, the click follows a link \
         to a file that was never written, core answers 0, and the readback assertion fails while \
         the calibration passes — which would read as \"the click did not reach WebKit\" when the \
         truth is that the fixture is wrong. The whole destination is matched, parentheses \
         included, rather than the bare name: a bare `contains` would also accept \
         `]({LINK_FIXTURE_DIR}/{LINK_TARGET_HREF})`, which is the one variant that must NOT \
         pass — see below."
    );
    let target_inside_dir = format!("{LINK_FIXTURE_DIR}/{LINK_TARGET_HREF}");
    assert_eq!(
        LINK_TARGET_FILE, target_inside_dir,
        "{SMOKE}: LINK_TARGET_FILE = {LINK_TARGET_FILE:?} is not LINK_TARGET_HREF = \
         {LINK_TARGET_HREF:?} inside LINK_FIXTURE_DIR = {LINK_FIXTURE_DIR:?}. The href is written \
         RELATIVE to the source, so the two must name one file; if they drift, the fixture is \
         written at one path and the link points at another and the click can never follow."
    );
    let dir_prefix = format!("{LINK_FIXTURE_DIR}/");
    assert!(
        LINK_SOURCE_FILE.starts_with(&dir_prefix),
        "{SMOKE}: LINK_SOURCE_FILE = {LINK_SOURCE_FILE:?} is not inside LINK_FIXTURE_DIR = \
         {LINK_FIXTURE_DIR:?}. The source has to sit somewhere OTHER than the captive Neovim's \
         working directory or the base URI stops being falsifiable — see LINK_FIXTURE_DIR."
    );
    // Keeps the base URI falsifiable: `lnkdir/lnkinto.md` resolves both ways, so restoring
    // `load_html(html, None)` would leave this smoke green. Do not tidy this away.
    assert!(
        !LINK_TARGET_HREF.contains('/'),
        "{SMOKE}: LINK_TARGET_HREF = {LINK_TARGET_HREF:?} carries a path separator, so the href \
         is no longer relative to the SOURCE. A directory in the href resolves to the same file \
         whether WebKit applies the base URI or the raw string is handed to Lua's `filereadable` \
         against the cwd — which disarms this smoke's second falsifier (restore \
         `view.load_html(html, None)`) and makes it pass while the base URI does nothing. Keep \
         the href a bare filename and keep the fixtures in {LINK_FIXTURE_DIR:?}."
    );

    let cwd = make_temp_cwd();
    seed_smoke_highlights(
        &smoke_state_dir(&cwd),
        &format!(
            "vim.api.nvim_set_hl(0, \"@markup.link.label.markdown_inline\", \
             {{ fg = {LINK_GROUP_FG} }})"
        ),
    );
    // `write_relaunch_fixtures` creates no parents. Made here, where this layout is load-bearing.
    let fixture_dir = cwd.join(LINK_FIXTURE_DIR);
    std::fs::create_dir_all(&fixture_dir).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: failed to create the fixture subdirectory {}: {e}",
            fixture_dir.display()
        )
    });
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[
            (LINK_SOURCE_FILE, LINK_SOURCE_LINE),
            (LINK_TARGET_FILE, LINK_TARGET_BODY),
        ],
    );

    // The right resolution (against the source's directory) must exist and the wrong one (against
    // Neovim's cwd) must not, or the base URI is unfalsifiable.
    let resolved = cwd.join(LINK_TARGET_FILE);
    assert!(
        resolved.is_file(),
        "{SMOKE}: the link target {} was not written. Assertion 4 expects the click to repoint \
         the pane at it, so without the file on disk `wolf_preview_file`'s `filereadable` gate \
         answers 0 and the smoke could only ever fail.",
        resolved.display()
    );
    let cwd_relative = cwd.join(LINK_TARGET_HREF);
    assert!(
        !cwd_relative.exists(),
        "{SMOKE}: {} exists, so the href {LINK_TARGET_HREF:?} resolves to a real file against the \
         captive Neovim's WORKING DIRECTORY as well as against the source's own. That makes the \
         base URI invisible to this smoke: with `view.load_html(html, None)` restored WebKit \
         hands the handler the raw relative href, `classify` answers its schemeless row, and \
         `filereadable` finds this file — so the follow succeeds and a build that drops the base \
         URI stays green. A SIDEBAR_FILLER_FILES entry or another smoke's fixture renamed to \
         {LINK_TARGET_HREF:?} is the likely cause; rename that, do not move this smoke's \
         fixtures out of {LINK_FIXTURE_DIR:?}.",
        cwd_relative.display()
    );

    let wins_before = cwd.join(LINK_READBACK_BEFORE_NAME);
    let wins_after = cwd.join(LINK_READBACK_AFTER_NAME);
    let cur_before = cwd.join(LINK_CUR_BEFORE_NAME);
    let cur_after = cwd.join(LINK_CUR_AFTER_NAME);
    let out_png_before = runtime_dir.join("wolf_gnome_preview_link_before.png");
    let out_png = runtime_dir.join("wolf_gnome_preview_link_after.png");
    for path in [
        &wins_before,
        &wins_after,
        &cur_before,
        &cur_after,
        &out_png_before,
        &out_png,
    ] {
        clear_evidence(path, SMOKE);
    }

    let click_x = LINK_CLICK_X.to_string();
    let click_y = LINK_CLICK_Y.to_string();

    let status = run_pointer_scenario(
        POINTER_LINK_BODY,
        &cwd,
        &runtime_dir,
        &out_png,
        &[
            ("LINK_SOURCE_FILE", OsStr::new(LINK_SOURCE_FILE)),
            ("LINK_WINS_BEFORE", wins_before.as_os_str()),
            ("LINK_WINS_AFTER", wins_after.as_os_str()),
            ("LINK_CUR_BEFORE", cur_before.as_os_str()),
            ("LINK_CUR_AFTER", cur_after.as_os_str()),
            ("LINK_CLICK_X", OsStr::new(&click_x)),
            ("LINK_CLICK_Y", OsStr::new(&click_y)),
            ("OUT_PNG_BEFORE", out_png_before.as_os_str()),
        ],
    );

    // --- Assertion 1 (precondition): the scenario ran to completion -----------
    assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);

    // --- Assertion 2 (precondition): the captures exist and the point is inside
    assert_png_present(SMOKE, &out_png_before);
    assert_png_present(SMOKE, &out_png);

    let extents = read_output_extents(&cwd, SMOKE);
    assert_inside_extents(
        SMOKE,
        "the measured link point",
        (LINK_CLICK_X, LINK_CLICK_Y),
        extents,
    );

    // Assertion 3 (calibration): read from this run's capture A. A failure is a layout finding, not a
    // click-path one, which is why it comes before assertion 4.
    let before = decode_capture(&out_png_before, SMOKE, "capture A");
    let rect = link_search_rect();
    let cluster = find_link_cluster(&before, rect).unwrap_or_else(|| {
        panic!(
            "{SMOKE}: capture A carries NO blue-dominant pixel at all inside the preview pane \
             (searched x {}..{}, y {}..{}, for `b > {LINK_BLUE_MIN_B} && b > r + \
             {LINK_BLUE_MIN_MARGIN}`). The rendered LINK is the only thing on that page with \
             that colour, so this means one of: (a) the preview never opened, in which case the \
             pane is an ordinary editor and assertion 4 below is red too — check that \
             `:WolfPreviewInOtherPane` still resolves and still splits; (b) the document \
             rendered but the link was not styled \
             as one, i.e. `markdown.rs` stopped emitting an `<a>`, or the link group seeded at \
             LINK_GROUP_FG = {LINK_GROUP_FG:#08x} no longer reaches the page's link colour; (c) \
             the page shows a palette's link colour, so Neovim's colours never reached its root \
             style. PNG kept at {}.",
            rect.x0,
            rect.x1,
            rect.y0,
            rect.y1,
            out_png_before.display()
        )
    });
    eprintln!(
        "{SMOKE} readings: link cluster {}x{} at x [{}, {}], y [{}, {}], {} pixels; click point \
         ({LINK_CLICK_X}, {LINK_CLICK_Y})",
        cluster.width(),
        cluster.height(),
        cluster.x0,
        cluster.x1,
        cluster.y0,
        cluster.y1,
        cluster.count
    );

    assert!(
        cluster.width() <= LINK_CLUSTER_MAX_W_PX && cluster.height() <= LINK_CLUSTER_MAX_H_PX,
        "{SMOKE}: the blue-dominant cluster in capture A spans {}x{} pixels (x [{}, {}], y [{}, \
         {}], {} pixels), which exceeds the {LINK_CLUSTER_MAX_W_PX}x{LINK_CLUSTER_MAX_H_PX} a \
         SINGLE LINE of link text can occupy. The measured cluster is about two hundred px by a dozen rows. A box this large \
         means the search picked up something other than the link: the suspect is a \
         pane-spanning mark satisfying the same blue-dominant predicate — chrome drawn at the \
         pane's own edge, or a second styled element in the document. The containment \
         assertion below would then hold for ANY click point, so this one has to fire first. Fix \
         the search INSET (LINK_SEARCH_INSET_X_PX / LINK_SEARCH_INSET_Y_PX); do NOT raise these \
         ceilings. PNG kept at {}.",
        cluster.width(),
        cluster.height(),
        cluster.x0,
        cluster.x1,
        cluster.y0,
        cluster.y1,
        cluster.count,
        out_png_before.display()
    );

    assert!(
        cluster.contains(LINK_CLICK_X, LINK_CLICK_Y),
        "{SMOKE}: the click constant ({LINK_CLICK_X}, {LINK_CLICK_Y}) is OUTSIDE the rendered \
         link, whose ink in capture A spans x [{}, {}] and y [{}, {}] ({} pixels). The constant \
         was measured at that cluster's centroid at a 1280x720 output; if the two \
         no longer agree, the LAYOUT moved — a font size, the preview stylesheet, the pane \
         geometry or the output — and the click is landing on whatever is now at that pixel. \
         RE-MEASURE and set both constants to the new centroid, as `LINK_CLICK_X`'s doc \
         comment describes; do NOT nudge \
         the constant until a run passes, and do not widen this assertion. Note this failure says \
         NOTHING about whether a click reaches WebKit: that is assertion 4's subject, and it is \
         evaluated after this one precisely so the two causes stay separable. PNG kept at {}.",
        cluster.x0,
        cluster.x1,
        cluster.y0,
        cluster.y1,
        cluster.count,
        out_png_before.display()
    );

    // Assertion 4: Neovim's buffer names before and after the click, cwd-relative. The
    // before readback fails first if `bufname` ever answers an absolute path.
    let want_before = {
        let mut want = vec![
            format!("{PREVIEW_READBACK_PREFIX}{LINK_SOURCE_FILE}"),
            LINK_SOURCE_FILE.to_string(),
        ];
        want.sort();
        want
    };
    let got_before = read_window_buffer_names(&wins_before, SMOKE);
    assert_eq!(
        got_before, want_before,
        "{SMOKE}: BEFORE the click the captive Neovim's windows hold {got_before:?}, not \
         {want_before:?} (both sorted, so window order is not the subject). This is the \
         PRECONDITION for the assertion below: without a preview of {LINK_SOURCE_FILE:?} bound \
         at this point, a changed readback afterwards would not mean the link was followed. ONE \
         entry means `:WolfPreview` opened nothing — check `wolf_open_preview`'s markdown \
         filetype gate and `shell::perform`'s `OpenPreview` arm. A preview scratch already naming \
         {LINK_TARGET_FILE:?} means the click landed before this readback was taken, which would \
         make the pair below vacuous. An ABSOLUTE path in either entry means `bufname()` stopped \
         answering the SHORT name this scenario's premise rests on — the fix is to write \
         `fnamemodify(bufname(b), ':.')` in `read_wins`, and it says nothing about the click \
         path. A TAILED entry ({LINK_TARGET_HREF:?} with no directory) means `read_wins` was \
         \"tidied\" back to `:t`, which collapses the preview scratch's name onto the source \
         pane's and drops the directory this smoke's falsifier depends on."
    );

    let want_after = {
        let mut want = vec![
            format!("{PREVIEW_READBACK_PREFIX}{LINK_TARGET_FILE}"),
            LINK_SOURCE_FILE.to_string(),
        ];
        want.sort();
        want
    };
    let got_after = read_window_buffer_names(&wins_after, SMOKE);
    assert_eq!(
        got_after,
        want_after,
        "{SMOKE}: AFTER the click the captive Neovim's windows hold {got_after:?}, not \
         {want_after:?} (both sorted). An UNCHANGED readback — still \
         `{PREVIEW_READBACK_PREFIX}{LINK_SOURCE_FILE}` — is the headline failure and has three \
         candidate causes, in order: (a) the `decide-policy` handler returned `false` without \
         calling `ignore()`, so WebKit navigated itself and the view is now showing the linked \
         file as a document of its own while Neovim knows nothing about it (the app's stderr \
         carries no refusal line in that case, which is how it is told from the others); (b) the \
         view was loaded with a `None` base URI, so WebKit delivered the RAW relative href \
         {LINK_TARGET_HREF:?}, `classify` answered its schemeless row, and Lua's `filereadable` \
         looked for that name in the captive Neovim's working directory rather than in \
         {LINK_FIXTURE_DIR:?} — stderr then carries \"the captive Neovim declined to preview \
         {LINK_TARGET_HREF:?}\", naming the bare filename, which is the signature; (c) \
         `preview_file_press` refused, which prints \"wolf-gnome: Preview link not followed:\" \
         with a liveness reason. THREE entries mean a new pane was opened rather than \
         the existing preview window rebound, which `WolfCore::preview_file` must never do — it \
         rebinds a window and never creates one. Captures kept at {} and {}.",
        out_png_before.display(),
        out_png.display()
    );

    // --- Assertion 5 (precondition): the source was current before the click ---
    let current_before = read_trimmed(&cur_before, SMOKE);
    assert_eq!(
        current_before, LINK_SOURCE_FILE,
        "{SMOKE}: BEFORE the click Neovim's current window shows {current_before:?}, not the \
         source {LINK_SOURCE_FILE:?}. A preview name means `:WolfPreviewInOtherPane` left focus \
         on the preview, so assertion 6 could hold with the click activating nothing."
    );

    // --- Assertion 6: the click that followed the link activated the preview
    let want_current = format!("{PREVIEW_READBACK_PREFIX}{LINK_TARGET_FILE}");
    let current_after = read_trimmed(&cur_after, SMOKE);
    assert_eq!(
        current_after, want_current,
        "{SMOKE}: AFTER the click Neovim's current window shows {current_after:?}, not the \
         repointed preview {want_current:?}. Assertion 4 passed, so the click reached WebKit and \
         the link was followed. The source {LINK_SOURCE_FILE:?} means one of two things: the \
         press never reached the pane's focus path, as no capture-phase gesture on the web view \
         ran `on_pane_clicked`; or `on_pane_clicked` sent core no `PaneOp::Focus`, a page click's \
         only route to Neovim's window. Any other name means the click focused some other window."
    );
}

/// Whether `pixel` is the rendered LINK's ink rather than body text or background.
///
/// Both clauses are load-bearing and each rejects a different thing. `b >
/// [`LINK_BLUE_MIN_B`]` rejects the page's dark background, blue channel 27; the
/// blue-over-red margin rejects its `#e0e2ea` body text, whose blue channel is 234 and
/// would sail past the first clause on its own. The link's [`LINK_GROUP_FG`], `#4ea1ff`,
/// clears the first by 105 and the second by 177.
///
/// The margin is computed in `u16` rather than `u8` so a red channel near 255 cannot
/// wrap the comparison around — an overflow there would silently classify a bright
/// warm pixel as link ink.
fn is_link_blue(pixel: Rgb8) -> bool {
    let (r, _g, b) = pixel;
    b > LINK_BLUE_MIN_B && u16::from(b) > u16::from(r) + LINK_BLUE_MIN_MARGIN
}

/// The bounding box of the link ink [`find_link_cluster`] located, plus how many
/// pixels went into it.
///
/// The bounds are INCLUSIVE on both axes, matching how the measurement recorded them
/// (`x [left, right]`), so [`Self::width`] and [`Self::height`] add one.
pub(crate) struct LinkCluster {
    /// Leftmost column carrying link ink.
    pub(crate) x0: usize,
    /// Rightmost column carrying link ink.
    pub(crate) x1: usize,
    /// Topmost row carrying link ink.
    pub(crate) y0: usize,
    /// Bottommost row carrying link ink.
    pub(crate) y1: usize,
    /// How many pixels inside the search rectangle satisfied [`is_link_blue`].
    pub(crate) count: usize,
}

impl LinkCluster {
    /// The bounding box's width in pixels.
    pub(crate) fn width(&self) -> usize {
        self.x1 - self.x0 + 1
    }

    /// The bounding box's height in pixels.
    pub(crate) fn height(&self) -> usize {
        self.y1 - self.y0 + 1
    }

    /// Whether `(x, y)` — an injected pointer coordinate — falls inside the box.
    ///
    /// Takes `i64` because that is what the injector's grammar and
    /// [`assert_inside_extents`] use; a negative coordinate is outside by definition
    /// and is answered without a cast.
    pub(crate) fn contains(&self, x: i64, y: i64) -> bool {
        let Ok(x) = usize::try_from(x) else {
            return false;
        };
        let Ok(y) = usize::try_from(y) else {
            return false;
        };
        (self.x0..=self.x1).contains(&x) && (self.y0..=self.y1).contains(&y)
    }
}

/// The bounding box of every [`is_link_blue`] pixel inside `rect`, or `None` when
/// there is none.
///
/// A bounding box rather than a connected-component search, deliberately: the link is
/// one run of glyphs on one line and its strokes are NOT connected to each other, so a
/// component search would find twenty-four separate `L`s and force this file to decide
/// which one the click belongs on. The box over all of them is exactly the region the
/// click point has to fall inside, and the caller's width and height ceilings are what
/// make "one line of link text" a checked property rather than an assumption.
pub(crate) fn find_link_cluster(capture: &Capture, rect: SampleRect) -> Option<LinkCluster> {
    let mut found: Option<LinkCluster> = None;
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            if !is_link_blue(capture.pixel(x, y)) {
                continue;
            }
            found = Some(match found {
                None => LinkCluster {
                    x0: x,
                    x1: x,
                    y0: y,
                    y1: y,
                    count: 1,
                },
                Some(c) => LinkCluster {
                    x0: c.x0.min(x),
                    x1: c.x1.max(x),
                    y0: c.y0.min(y),
                    y1: c.y1.max(y),
                    count: c.count + 1,
                },
            });
        }
    }
    found
}

/// The rectangle inside the PREVIEW (right) pane that
/// [`preview_link_click_repoints_the_pane_under_cage`] searches for link ink, in
/// absolute output pixels.
///
/// Built from the same pane area [`preview_theme_pane_area`] gives, because the two
/// smokes put their preview in the same half by the same other-pane split and
/// duplicating that arithmetic would be two things to keep in step. It is inset from
/// ALL FOUR of the preview pane's edges — see [`LINK_SEARCH_INSET_X_PX`] for what the
/// horizontal inset clears, and [`BAND_BOTTOM_CLEARANCE_PX`] for what the bottom one
/// does.
///
/// Derived at the pinned output size: `x 776..1270`, `y 87..600`. The MEASURED link
/// cluster sits inside it with room on every side.
pub(crate) fn link_search_rect() -> SampleRect {
    let (area_x, area_y, area_w, _) = preview_theme_pane_area();
    let output_w = exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED");
    let output_h = exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED");
    SampleRect {
        x0: pixel_index(
            area_x + area_w / 2.0 + LINK_SEARCH_INSET_X_PX,
            "the link search's first column",
        ),
        x1: pixel_index(
            output_w - LINK_SEARCH_INSET_X_PX,
            "the link search's last column",
        ),
        y0: pixel_index(
            area_y + LINK_SEARCH_INSET_Y_PX,
            "the link search's first row",
        ),
        y1: pixel_index(
            output_h - BAND_BOTTOM_CLEARANCE_PX,
            "the link search's last row",
        ),
    }
}
