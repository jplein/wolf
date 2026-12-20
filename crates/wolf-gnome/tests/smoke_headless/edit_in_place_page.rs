//! The edit-in-place page smokes: an edit pane that edits in place shows its Markdown buffer's
//! rendered page and stays an edit pane; the page takes the wheel and a click; and its root
//! carries a preview's width and colours. What the page shows of its cursor's unit, as raw
//! source in its slot, is `edit_in_place_frames`'s question.
//!
//! The observables are OCR of captures, readbacks the captive Neovim writes, a saved file and
//! raw pixels. A page is shown with `:WolfToggleEditInPlace` on the active edit pane, whose
//! setting lands in the smoke's own state directory. The page shows the unit that holds the
//! cursor as raw source in its slot, so each capture that reads a term has the cursor in another
//! unit.

use super::config::FULLWIDTH_SMOKE_FONT_PT;
use super::extras::{Evidence, EXTRAS_HELPERS};
use super::pointer::SCROLL_AXIS_VALUE;
use super::preview_appearance::{preview_theme_pane_area, PREVIEW_DARK_BG};
use super::preview_link::{
    find_link_cluster, link_search_rect, LINK_CLUSTER_MAX_H_PX, LINK_CLUSTER_MAX_W_PX,
    LINK_GROUP_FG,
};
use super::preview_margins::{
    extent_text, on_grid, pm_body, PmGeometry, PM_EXTENT_MIN_RUN_PX, PM_FILE,
};
use super::preview_render::seed_code_block;
use super::preview_trust::pt_check;
use super::*;

use wolf_core::Liveness;
use wolf_gnome::editor_inset::{GridRect, EDITOR_PADDING_PX};
use wolf_gnome::preview_ui::{edit_press, EditPress};

/// A cold page's budget from the toggle: the wake, the web view's WebProcess spawn, core's
/// render and the full load, as the preview smokes' `PREVIEW_SETTLE` is.
const EP_PAGE_SETTLE: &str = "3.0";

/// Panics, as a premise of `smoke`, when fixture text `text`, which the page or the grid draws,
/// spells any of `terms`, each given with its const's name.
fn assert_text_free_of(smoke: &str, label: &str, text: &str, terms: &[(&str, &str)]) {
    for (term, name) in terms {
        assert!(
            !text.to_lowercase().contains(term),
            "{smoke}: premise: {label} = {text:?} spells {name} = {term:?}, so it would draw the \
             term itself and satisfy, or break, an assertion that reads it elsewhere. Reword \
             the fixture."
        );
    }
}

// --- S-A: the page, the grid and the edit pane ------------------------------------------------

/// The Markdown buffer S-A edits in place. Its name carries no asserted term.
pub(crate) const EP_DOC_FILE: &str = "ipdoc.md";

/// The buffer S-A opens that is not Markdown. Its name carries no asserted term.
pub(crate) const EP_NOTE_FILE: &str = "ipnote.txt";

/// The first line of [`EP_DOC_FILE`], an `h1` the page and the grid both draw.
pub(crate) const EP_HEADING: &str = "# ZZHEADLIMA";

/// [`EP_HEADING`]'s word as OCR reads it, lowercased.
pub(crate) const EP_OCR_HEAD: &str = "zzheadlima";

/// The line of [`EP_DOC_FILE`] inside an HTML comment: the grid draws it and the page renders
/// the comment as nothing.
pub(crate) const EP_SOURCE_LINE: &str = "ZZSRCYANKEE";

/// [`EP_SOURCE_LINE`] as OCR reads it, lowercased: present means the grid is on screen.
pub(crate) const EP_OCR_SOURCE: &str = "zzsrcyankee";

/// The paragraph under the comment, for page density. It spells no asserted term.
const EP_PARAGRAPH: &str = "A short paragraph under the heading, kept on one line.";

/// The `h1` typed into the buffer while the page shows it.
pub(crate) const EP_TYPED_MARKER: &str = "# ZZTYPEDZULU";

/// [`EP_TYPED_MARKER`]'s word as OCR reads it, lowercased.
pub(crate) const EP_OCR_TYPED: &str = "zztypedzulu";

/// The line of [`EP_NOTE_FILE`] inside the same comment shape: the grid draws it, and a page
/// would hide it.
pub(crate) const EP_NOTE_LINE: &str = "ZZTXTVICTOR";

/// [`EP_NOTE_LINE`] as OCR reads it, lowercased.
pub(crate) const EP_OCR_NOTE: &str = "zztxtvictor";

/// The word a preview pane's strip leads with, asserted absent from an edit-in-place pane's.
///
/// `preview::PREVIEW_OCR_STATUS`'s literal, re-typed for the reason that constant gives: the
/// crate's own prefix would make the assertion a comparison with itself.
pub(crate) const EP_OCR_STATUS: &str = "preview";

/// The first line of S-A's `:messages` readback, so an empty history still writes the file.
const EP_MESSAGES_MARKER: &str = "ep readback";

/// The prefix of a preview scratch's buffer name, re-typed as `preview.rs`'s
/// `PREVIEW_READBACK_PREFIX` is, for the reason it gives.
const EP_PREVIEW_PREFIX: &str = "Preview: ";

/// The body of [`EP_DOC_FILE`].
fn ep_doc_body() -> String {
    format!("{EP_HEADING}\n\n<!--\n{EP_SOURCE_LINE}\n-->\n\n{EP_PARAGRAPH}")
}

/// The body of [`EP_NOTE_FILE`].
fn ep_note_body() -> String {
    format!("<!--\n{EP_NOTE_LINE}\n-->\n\nThe note is plain text with a comment in it.")
}

/// What each of [`EP_A_BODY`]'s exit codes means, for failure messages.
const EP_A_CODES: &str = "Exit 69: Neovim did not answer the `:messages` readback after \
     `:WolfEdit`. 70: Neovim did not answer the buffer-name readback after `:WolfPreview`.";

/// Body of [`edit_in_place_page_shows_the_rendered_buffer_under_cage`], appended to
/// [`POINTER_PREAMBLE`] and [`EXTRAS_HELPERS`].
///
/// Open [`EP_DOC_FILE`], park the cursor on a new last line and capture P0; toggle in place,
/// capture I1; type [`EP_TYPED_MARKER`] on a new line and move back up a line, capture I2; save
/// with Ctrl+Shift+S; move to the first line, toggle plain, capture P1; move to the last line,
/// toggle in place, capture I3; open [`EP_NOTE_FILE`], capture T; open [`EP_DOC_FILE`] again at
/// its last line, capture I4. Then run `:WolfEdit` and read `:messages` back, and run
/// `:WolfPreview` and read the current buffer's name back.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `69` | Neovim did not answer the `:messages` readback |
/// | `70` | Neovim did not answer the buffer-name readback |
const EP_A_BODY: &str = r#"
# The typed line's way to the page: its flushes, core's render, a wake and the body swap.
RENDER_SETTLE=2.0

# --- P0: the plain grid -------------------------------------------------------
nvim_ex "e $EP_DOC"
wtype -- G
wtype -- o
wtype -k Escape
sleep "$SETTLE"
hsend motion 1 1
sleep "$SETTLE"
grim "$EP_P0"

# --- I1: the page -------------------------------------------------------------
nvim_ex "WolfToggleEditInPlace"
sleep "$EP_PAGE_SETTLE"
grim "$EP_I1"

# --- I2: typing re-renders it -------------------------------------------------
wtype -- o
wtype -- "$EP_TYPED"
wtype -k Escape
wtype -- k
sleep "$RENDER_SETTLE"
grim "$EP_I2"

# --- Save, as an edit pane ----------------------------------------------------
wtype -M ctrl -M shift -k s -m shift -m ctrl
sleep "$SETTLE"

# --- P1: plain again, then I3: in place again ---------------------------------
# A flip to plain keeps the view the refit pinned to the cursor's unit: P1's starts at line 1.
wtype -- gg
nvim_ex "WolfToggleEditInPlace"
grim "$EP_P1"
# Out of the heading's unit, which the page shows as raw source.
wtype -- G
nvim_ex "WolfToggleEditInPlace"
sleep "$EP_PAGE_SETTLE"
grim "$EP_I3"

# --- T: a buffer that is not Markdown, then I4: back --------------------------
nvim_ex "e $EP_NOTE"
grim "$EP_T"
nvim_ex "e $EP_DOC"
wtype -- G
sleep "$EP_PAGE_SETTLE"
grim "$EP_I4"

# --- Edit refused, Preview offered --------------------------------------------
nvim_ex "WolfEdit"
wtype -- ":call writefile(['$EP_MARKER'] + split(execute('messages'), \"\\n\"), '$EP_MSG')"
wtype -k Return
wait_file "$EP_MSG" || exit 69
nvim_ex "WolfPreview"
sleep "$EP_PAGE_SETTLE"
wtype -- ":call writefile([bufname('%')], '$EP_NAME')"
wtype -k Return
wait_file "$EP_NAME" || exit 70

hsend quit
exit 0
"#;

/// **An edit pane that edits in place shows its Markdown buffer's page in place of its grid,
/// re-renders it as the buffer is typed into, returns to the grid when its mode is plain or its
/// buffer is not Markdown, and is still an edit pane to Save, Edit and Preview.**
///
/// ## The scenario
///
/// One launch in a lone pane at the default font. [`EP_A_BODY`] walks [`EP_DOC_FILE`] through
/// its plain grid, its page, a typed line, a Save, the two toggles, [`EP_NOTE_FILE`] and back,
/// then runs `:WolfEdit` and `:WolfPreview` on the pane. The fixture's HTML comment holds
/// [`EP_SOURCE_LINE`], which the grid draws and the page does not, so each capture says which of
/// the two is on screen. The cursor is parked off every asserted row of a grid capture, and out of
/// the unit of every heading a page capture reads, which the page shows as raw source.
///
/// The flip to plain that P1 captures is made with the cursor on line 1, since a pane flipped to
/// plain keeps the view `init.lua`'s refit pinned to the first line of the cursor's unit.
///
/// ## Assertions
///
/// Preconditions panic first; EP1 among them, since no change to the pane view moves a plain
/// pane's grid. The other assertions are each evaluated and collected, and the test fails at
/// the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran, every capture and readback exists, the `:messages` readback opens with its marker | precondition |
/// | EP1 | P0, the plain grid, reads [`EP_OCR_SOURCE`] and [`EP_OCR_HEAD`] | precondition |
/// | EP2 | I1 reads [`EP_OCR_HEAD`] and not [`EP_OCR_SOURCE`] | discriminator |
/// | EP3 | I1 does not read [`EP_OCR_STATUS`] | discriminator |
/// | EP4 | I2 reads [`EP_OCR_TYPED`] and not [`EP_OCR_SOURCE`] | discriminator |
/// | EP5 | [`EP_DOC_FILE`] on disk holds [`EP_TYPED_MARKER`] after the run | discriminator |
/// | EP6 | P1 reads [`EP_OCR_SOURCE`] | discriminator |
/// | EP7 | I3 reads [`EP_OCR_HEAD`] and not [`EP_OCR_SOURCE`] | precondition |
/// | EP8 | T reads [`EP_OCR_NOTE`] | discriminator |
/// | EP9 | I4 reads [`EP_OCR_HEAD`] and not [`EP_OCR_SOURCE`] | precondition |
/// | EP10 | the `:messages` readback holds the reason `edit_press` refuses an edit pane with | discriminator |
/// | EP11 | the buffer-name readback starts with [`EP_PREVIEW_PREFIX`] | discriminator |
///
/// ## Premises
///
/// - OCR reads [`EP_OCR_HEAD`] in the page and in the grid, [`EP_OCR_SOURCE`] and
///   [`EP_OCR_NOTE`] in the grid and [`EP_OCR_TYPED`] in the page, and the page renders the
///   comment as nothing. Measured on the base code through a preview of the same fixture in the
///   same lone pane, which shares the page's hosting, root style and stylesheet.
/// - `:WolfToggleEditInPlace` typed in the real window flips the active pane's mode. A pane
///   that stayed plain shows the grid in I1, and EP2 reads [`EP_OCR_SOURCE`] there.
/// - `'hidden'` is on, as the pinned Neovim's default, which `init.lua` keeps, measured with
///   `--clean`: `:e` leaves a modified buffer, so a Save that did not happen still lets the
///   scenario reach T.
/// - A pane flipped to plain keeps the view the refit pinned it to. Measured on this code with
///   the flip made from the blank line under the paragraph: P1 read the grid from the paragraph
///   down, and not [`EP_OCR_SOURCE`] above it.
#[test]
fn edit_in_place_page_shows_the_rendered_buffer_under_cage() {
    const SMOKE: &str = "edit_in_place_page_shows_the_rendered_buffer_under_cage";

    let terms = [
        (EP_OCR_HEAD, "EP_OCR_HEAD"),
        (EP_OCR_SOURCE, "EP_OCR_SOURCE"),
        (EP_OCR_TYPED, "EP_OCR_TYPED"),
        (EP_OCR_NOTE, "EP_OCR_NOTE"),
        (EP_OCR_STATUS, "EP_OCR_STATUS"),
    ];
    let doc = ep_doc_body();
    let note = ep_note_body();
    let doc_rest = doc.replace(EP_HEADING, "").replace(EP_SOURCE_LINE, "");
    assert_text_free_of(
        SMOKE,
        "the doc but its heading and comment",
        &doc_rest,
        &terms,
    );
    let note_rest = note.replace(EP_NOTE_LINE, "");
    assert_text_free_of(SMOKE, "the note but its comment", &note_rest, &terms);
    for (label, text) in [
        ("EP_HEADING", EP_HEADING),
        ("EP_TYPED_MARKER", EP_TYPED_MARKER),
        ("EP_SOURCE_LINE", EP_SOURCE_LINE),
        ("EP_NOTE_LINE", EP_NOTE_LINE),
    ] {
        assert_text_free_of(SMOKE, label, text, &[(EP_OCR_STATUS, "EP_OCR_STATUS")]);
    }
    assert!(
        !doc.contains(EP_TYPED_MARKER),
        "{SMOKE}: premise: {EP_DOC_FILE} already holds {EP_TYPED_MARKER:?}, so EP4 and EP5 \
         would hold with no keystroke reaching the buffer"
    );

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[(EP_DOC_FILE, doc.as_str()), (EP_NOTE_FILE, note.as_str())],
    );

    let png = |name: &str| runtime_dir.join(format!("wolf_gnome_ep_{name}.png"));
    let (p0, i1, i2, p1, i3, t, i4) = (
        png("p0"),
        png("i1"),
        png("i2"),
        png("p1"),
        png("i3"),
        png("t"),
        png("i4"),
    );
    let msg = runtime_dir.join("wolf_gnome_ep_messages.txt");
    let name_read = runtime_dir.join("wolf_gnome_ep_name.txt");
    for path in [&p0, &i1, &i2, &p1, &i3, &t, &i4, &msg, &name_read] {
        clear_evidence(path, SMOKE);
    }

    let script = format!("{EXTRAS_HELPERS}\n{EP_A_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &i1);
    cmd.env("EP_DOC", EP_DOC_FILE)
        .env("EP_NOTE", EP_NOTE_FILE)
        .env("EP_TYPED", EP_TYPED_MARKER)
        .env("EP_MARKER", EP_MESSAGES_MARKER)
        .env("EP_PAGE_SETTLE", EP_PAGE_SETTLE)
        .env("EP_P0", &p0)
        .env("EP_I1", &i1)
        .env("EP_I2", &i2)
        .env("EP_P1", &p1)
        .env("EP_I3", &i3)
        .env("EP_T", &t)
        .env("EP_I4", &i4)
        .env("EP_MSG", &msg)
        .env("EP_NAME", &name_read);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place page scenario");
    if !status.code().is_some_and(|code| EP_A_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &i1);
    }

    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&p0, &i1, &i2, &p1, &i3, &t, &i4, &msg, &name_read],
        codes: EP_A_CODES,
    };

    // --- Preconditions ----------------------------------------------------------------
    evidence.require(
        &[&p0, &i1, &i2, &p1, &i3, &t, &i4, &msg, &name_read],
        "P0 to the buffer-name readback",
    );
    let messages = read_readback(&msg, SMOKE);
    assert_eq!(
        messages.lines().next(),
        Some(EP_MESSAGES_MARKER),
        "{SMOKE}: the `:messages` readback does not open with its marker line, so it is not the \
         file the scenario's `writefile` wrote; it reads {messages:?}"
    );
    let buffer_name = read_trimmed(&name_read, SMOKE);
    let saved = std::fs::read_to_string(cwd.join(EP_DOC_FILE)).unwrap_or_else(|e| {
        panic!("{SMOKE}: could not read {EP_DOC_FILE} back after the run: {e}")
    });
    let reason = match edit_press(Some(Liveness::Alive), false) {
        EditPress::Refuse(reason) => reason,
        EditPress::Edit => panic!(
            "{SMOKE}: premise: edit_press on a live pane that is no preview must refuse, or \
             `:WolfEdit` there has nothing to say why about"
        ),
    };
    let ocr = [&p0, &i1, &i2, &p1, &i3, &t, &i4].map(|path| ocr_to_lowercase(path));
    for (label, text) in ["P0", "I1", "I2", "P1", "I3", "T", "I4"].iter().zip(&ocr) {
        eprintln!("{SMOKE} readings: {label} OCR reads {text:?}");
    }
    eprintln!("{SMOKE} readings: buffer name after `:WolfPreview` {buffer_name:?}");
    let [p0_text, i1_text, i2_text, p1_text, i3_text, t_text, i4_text] = &ocr;
    assert!(
        p0_text.contains(EP_OCR_SOURCE) && p0_text.contains(EP_OCR_HEAD),
        "{SMOKE}: EP1, precondition: P0, the plain grid of {EP_DOC_FILE}, must read both \
         {EP_OCR_SOURCE:?} and {EP_OCR_HEAD:?}, or no later capture can tell the grid from the \
         page by them. It reads {p0_text:?}. P0 kept at {}.",
        p0.display()
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let shows_page = |text: &str| text.contains(EP_OCR_HEAD) && !text.contains(EP_OCR_SOURCE);
    pt_check(&mut failures, "EP2", shows_page(i1_text), || {
        format!(
            "after `:WolfToggleEditInPlace`, I1 must read {EP_OCR_HEAD:?} and not \
             {EP_OCR_SOURCE:?}; it reads {i1_text:?}. {EP_OCR_SOURCE:?} present means the grid \
             is on screen: the pane shows no page. Neither term means the pane shows neither."
        )
    });
    pt_check(
        &mut failures,
        "EP3",
        !i1_text.contains(EP_OCR_STATUS),
        || {
            format!(
                "I1 reads {EP_OCR_STATUS:?}, the word a preview pane's strip leads with, where an \
                 edit pane's strip names its file; it reads {i1_text:?}"
            )
        },
    );
    pt_check(
        &mut failures,
        "EP4",
        i2_text.contains(EP_OCR_TYPED) && !i2_text.contains(EP_OCR_SOURCE),
        || {
            format!(
                "after typing {EP_TYPED_MARKER:?} on the page's pane, I2 must read \
                 {EP_OCR_TYPED:?} and not {EP_OCR_SOURCE:?}; it reads {i2_text:?}. \
                 {EP_OCR_HEAD:?} without {EP_OCR_TYPED:?} means the page shows the buffer as it \
                 was before the typing."
            )
        },
    );
    pt_check(
        &mut failures,
        "EP5",
        saved.contains(EP_TYPED_MARKER),
        || {
            format!(
                "after Ctrl+Shift+S on the page's pane, {EP_DOC_FILE} on disk does not hold \
                 {EP_TYPED_MARKER:?}; it reads {saved:?}. The Save did not write the edit pane's \
                 buffer."
            )
        },
    );
    pt_check(
        &mut failures,
        "EP6",
        p1_text.contains(EP_OCR_SOURCE),
        || {
            format!(
                "after the toggle to plain, P1 must read {EP_OCR_SOURCE:?}, which only the grid \
                 draws; it reads {p1_text:?}. The page still covers the pane, or the grid's view \
                 does not start at line 1, where `gg` left it."
            )
        },
    );
    pt_check(&mut failures, "EP7", shows_page(i3_text), || {
        format!(
            "after the toggle back in place, I3 must read {EP_OCR_HEAD:?} and not \
             {EP_OCR_SOURCE:?}; it reads {i3_text:?}"
        )
    });
    pt_check(&mut failures, "EP8", t_text.contains(EP_OCR_NOTE), || {
        format!(
            "on {EP_NOTE_FILE}, which is not Markdown, T must read {EP_OCR_NOTE:?}, which only \
             the grid draws; it reads {t_text:?}. A page covers a pane whose buffer is not \
             Markdown."
        )
    });
    pt_check(&mut failures, "EP9", shows_page(i4_text), || {
        format!(
            "back on {EP_DOC_FILE}, I4 must read {EP_OCR_HEAD:?} and not {EP_OCR_SOURCE:?}; it \
             reads {i4_text:?}"
        )
    });
    pt_check(&mut failures, "EP10", messages.contains(reason), || {
        format!(
            "after `:WolfEdit` on the page's pane, the `:messages` readback does not hold \
             edit_press's refusal of a pane that is no preview, {reason:?}; it reads \
             {messages:?}"
        )
    });
    pt_check(
        &mut failures,
        "EP11",
        buffer_name.starts_with(EP_PREVIEW_PREFIX),
        || {
            format!(
                "after `:WolfPreview` on the page's pane, the current buffer is {buffer_name:?}, \
                 not a preview scratch named {EP_PREVIEW_PREFIX:?}…: Preview was not carried out \
                 on it"
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. Captures kept in {}.\n{}",
        failures.len(),
        runtime_dir.display(),
        failures.join("\n")
    );
}

// --- S-B: the pointer and the cursor ----------------------------------------------------------

/// The subdirectory S-B's fixtures live in, as the link smoke's do, so the link's href resolves
/// against the page's base alone.
pub(crate) const EP_LINK_DIR: &str = "ipdir";

/// The Markdown buffer S-B edits in place, opened in the right pane.
pub(crate) const EP_FROM_FILE: &str = "ipdir/ipfrom.md";

/// The file [`EP_FROM_FILE`]'s link points at.
pub(crate) const EP_INTO_FILE: &str = "ipdir/ipinto.md";

/// The plain-text buffer of the left pane.
pub(crate) const EP_LEFT_FILE: &str = "ipdir/ipleft.txt";

/// The first line of [`EP_FROM_FILE`]: the link smoke's link text, which the page draws at
/// [`EP_LINK_CLICK_X`], [`EP_LINK_CLICK_Y`], pointing at [`EP_INTO_FILE`] relative to the source.
const EP_LINK_LINE: &str = "[LLLLLLLLLLLLLLLLLLLLLLLL](ipinto.md)";

/// The `h1` under the link, at the page's top.
pub(crate) const EP_TOP_HEADING: &str = "# ZZTOPHOTEL";

/// [`EP_TOP_HEADING`]'s word as OCR reads it, lowercased.
pub(crate) const EP_OCR_TOP: &str = "zztophotel";

/// The `h1` after [`EP_NEAR_PARAGRAPHS`] paragraphs, on [`ep_far_line`], which the wheel must not
/// reach.
pub(crate) const EP_FAR_HEADING: &str = "# ZZFARGOLF";

/// [`EP_FAR_HEADING`]'s word as OCR reads it, lowercased.
pub(crate) const EP_OCR_FAR: &str = "zzfargolf";

/// The line inside the HTML comment after each heading: the grid draws it and the page does
/// not, so a capture holding it shows the grid.
pub(crate) const EP_HIDDEN_LINE: &str = "ZZHIDEROMEO";

/// [`EP_HIDDEN_LINE`] as OCR reads it, lowercased.
pub(crate) const EP_OCR_HIDDEN: &str = "zzhideromeo";

/// How many one-line paragraphs stand between the two headings: some 9,600 px of page, far
/// past what [`EP_WHEEL_DETENTS`] scroll.
const EP_NEAR_PARAGRAPHS: usize = 400;

/// How many follow [`EP_FAR_HEADING`], so it is not the buffer's last line.
const EP_FAR_PARAGRAPHS: usize = 160;

/// How many wheel detents each wheel leg sends.
///
/// Set from a run on the base code, a preview of [`EP_FROM_FILE`] in the same pane: half as
/// many took [`EP_OCR_TOP`] off the page, and this many scrolled some two dozen paragraphs, tens
/// of px a detent, so the page stops hundreds of paragraphs short of [`EP_FAR_HEADING`].
const EP_WHEEL_DETENTS: usize = 10;

/// x of the link click, in absolute output pixels: the centroid of the link's ink in the right
/// pane, set from a run on the base code, which read a cluster some two hundred px wide and a
/// dozen rows tall through a preview of [`EP_FROM_FILE`] in the same pane. The calibration
/// re-derives the cluster from each run's capture B4.
const EP_LINK_CLICK_X: i64 = 897;

/// y of the link click. See [`EP_LINK_CLICK_X`].
const EP_LINK_CLICK_Y: i64 = 171;

/// The readback of `[line('.'), line('w0')]` before the wheel.
pub(crate) const EP_R0_NAME: &str = "wolf_gnome_ep_r0.txt";

/// The same readback after the wheel over the page.
pub(crate) const EP_R1_NAME: &str = "wolf_gnome_ep_r1.txt";

/// The same readback after the wheel over the strip.
pub(crate) const EP_R2_NAME: &str = "wolf_gnome_ep_r2.txt";

/// The same readback after the cursor moved under the far heading and the page returned.
pub(crate) const EP_R3_NAME: &str = "wolf_gnome_ep_r3.txt";

/// The readback of `[bufname('%'), line('.')]` after the press on the strip.
pub(crate) const EP_R4_NAME: &str = "wolf_gnome_ep_r4.txt";

/// The readback of `bufname('%')` and `:messages` after the link click.
pub(crate) const EP_R5_NAME: &str = "wolf_gnome_ep_r5.txt";

/// The comment block written after each heading, so the grid at either end of the buffer draws
/// [`EP_HIDDEN_LINE`].
const EP_HIDDEN_BLOCK: &str = concat!("<!--\n", "ZZHIDEROMEO", "\n-->");

/// The body of [`EP_FROM_FILE`]: [`EP_LINK_LINE`], [`EP_TOP_HEADING`] and its comment,
/// [`EP_NEAR_PARAGRAPHS`] paragraphs, [`EP_FAR_HEADING`] and its comment, and
/// [`EP_FAR_PARAGRAPHS`] more.
fn ep_from_body() -> String {
    let mut body = format!("{EP_LINK_LINE}\n\n{EP_TOP_HEADING}\n\n{EP_HIDDEN_BLOCK}");
    for n in 1..=EP_NEAR_PARAGRAPHS {
        body.push_str(&format!("\n\nParagraph {n:03} of the near half."));
    }
    body.push_str(&format!("\n\n{EP_FAR_HEADING}\n\n{EP_HIDDEN_BLOCK}"));
    for n in 1..=EP_FAR_PARAGRAPHS {
        body.push_str(&format!("\n\nParagraph {n:03} of the far half."));
    }
    body
}

/// The 1-based line of [`EP_FAR_HEADING`] in `body`.
fn ep_far_line(body: &str) -> usize {
    body.lines()
        .position(|line| line == EP_FAR_HEADING)
        .map(|index| index + 1)
        .expect("ep_from_body writes EP_FAR_HEADING on a line of its own")
}

/// What each of [`EP_B_BODY`]'s exit codes means, for failure messages.
const EP_B_CODES: &str = "Exit 45: Neovim did not answer readback R0, before the wheel. 46: R1, \
     after the wheel over the page. 47: R2, after the wheel over the strip. 48: R3, after the \
     page returned. 49: R4, after the press on the strip. 50: R5, after the link click.";

/// Body of [`edit_in_place_page_pointer_and_cursor_under_cage`], appended to
/// [`POINTER_PREAMBLE`] and [`EXTRAS_HELPERS`].
///
/// Open [`EP_LEFT_FILE`], split [`EP_FROM_FILE`] off to its right and toggle it in place;
/// capture B0 and read R0. Wheel over the page, capture B1, read R1; wheel over the right
/// pane's strip, read R2. Move the cursor to the line under [`ep_far_line`], toggle plain and in
/// place, read R3. Move to the left pane, press the right pane's strip, read R4. Move the cursor to
/// [`EP_TOP_HEADING`]'s line and toggle plain and in place, so the page arrives at its top with
/// the link shown; move to the left pane, capture B4, click the link, read R5.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `45` to `50` | Neovim did not answer readback R0 to R5 |
const EP_B_BODY: &str = r#"
# The wheel's scroll, smooth or not, and a move's.
SCROLL_SETTLE=2.0

# $1 the readback, $2 its exit code: the current window's line and top line.
read_lines() {
    wtype -- ":call writefile([line('.'), line('w0')], '$1')"
    wtype -k Return
    wait_file "$1" || exit "$2"
}

# $1 is the point to wheel over.
wheel_at() {
    hsend motion "$1" "$2"
    sleep "$SETTLE"
    n=0
    while [ "$n" -lt "$EP_DETENTS" ]; do
        hstep axis "$EP_AXIS" 1
        n=$((n + 1))
    done
    sleep "$SCROLL_SETTLE"
    hsend motion 1 1
    sleep "$SETTLE"
}

# --- B0: the page in the right pane --------------------------------------------
nvim_ex "e $EP_LEFT"
nvim_ex "vsplit $EP_FROM"
nvim_ex "WolfToggleEditInPlace"
sleep "$EP_PAGE_SETTLE"
hsend motion 1 1
sleep "$SETTLE"
grim "$EP_B0"
read_lines "$EP_R0" 45

# --- B1: the wheel over the page, then over the strip --------------------------
wheel_at "$EP_PAGE_X" "$EP_PAGE_Y"
grim "$EP_B1"
read_lines "$EP_R1" 46
wheel_at "$EP_STRIP_X" "$EP_STRIP_Y"
read_lines "$EP_R2" 47

# --- R3: a move, then a return -------------------------------------------------
# The far heading's unit owns the blank line under it, so the refit pins the top line above.
nvim_ex "call cursor($EP_UNDER_FAR, 1)"
sleep "$SCROLL_SETTLE"
nvim_ex "WolfToggleEditInPlace"
nvim_ex "WolfToggleEditInPlace"
sleep "$EP_PAGE_SETTLE"
read_lines "$EP_R3" 48

# --- A press on the strip from the left pane -----------------------------------
chord_w h
hsend motion "$EP_STRIP_X" "$EP_STRIP_Y"
hsend press "$BTN_LEFT"
hsend release "$BTN_LEFT"
sleep "$SETTLE"
wtype -- ":call writefile([bufname('%'), line('.')], '$EP_R4')"
wtype -k Return
wait_file "$EP_R4" || exit 49

# --- B4: the link, clicked from the left pane ----------------------------------
nvim_ex "call cursor($EP_TOP, 1)"
nvim_ex "WolfToggleEditInPlace"
nvim_ex "WolfToggleEditInPlace"
sleep "$EP_PAGE_SETTLE"
chord_w h
hsend motion 1 1
sleep "$SETTLE"
grim "$EP_B4"
hsend motion "$EP_LINK_X" "$EP_LINK_Y"
hsend press "$BTN_LEFT"
hsend release "$BTN_LEFT"
sleep "$EP_PAGE_SETTLE"
wtype -- ":call writefile([bufname('%')] + split(execute('messages'), \"\\n\"), '$EP_R5')"
wtype -k Return
wait_file "$EP_R5" || exit 50

hsend quit
exit 0
"#;

/// The text the page's toast gives a clicked local file, as `:messages` holds it: the start of
/// `preview_link::IN_PLACE_LINKED_FILE_REFUSAL` as the toast capitalizes it, re-typed so the
/// assertion is no comparison with the crate's own constant.
const EP_LINK_REFUSAL: &str = "Link not followed: an edit pane's page opens no linked file";

/// **An edit-in-place page scrolls under the wheel with no Neovim input, its strip forwards no
/// wheel or press, and a click on it makes its pane active and refuses a local link.**
///
/// ## The scenario
///
/// One launch at the default font, two panes: [`EP_LEFT_FILE`] on the left and
/// [`EP_FROM_FILE`] split off to its right and toggled in place, the window the split makes
/// being the right one. [`EP_B_BODY`] wheels [`EP_WHEEL_DETENTS`] detents over the page's
/// middle and then over the right pane's strip, moves the cursor to the blank line under
/// [`ep_far_line`], toggles the pane plain and back, presses the strip from the left pane, and
/// clicks the page's link from the left pane, reading the right window's lines back between the
/// legs. Points come from [`preview_theme_pane_area`] and the strip's derived height. The page
/// shows the unit that holds the cursor as raw source, so before B4 reads the link's ink the
/// cursor moves out of the link's unit to [`EP_TOP_HEADING`]'s line, and the two toggles bring the
/// page back at its top.
///
/// `init.lua`'s refit pins the right window's top line to the first line of a cursor's unit that
/// fits the window. So R3's cursor is on the blank line the far heading's unit owns, a line below
/// that top line, where a press placing the cursor at the top line would move it.
///
/// ## Assertions
///
/// Every assertion, the preconditions included, is evaluated and collected, and the test fails
/// at the end listing every failed one by its ID, so a precondition later in the scenario never
/// hides an earlier discriminator.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran and every capture and readback exists | precondition |
/// | B0 | B0 reads [`EP_OCR_TOP`], not [`EP_OCR_FAR`] and not [`EP_OCR_HIDDEN`]; R0 is `[1, 1]` | precondition |
/// | EP12 | B1, after the wheel over the page, does not read [`EP_OCR_TOP`] | discriminator |
/// | B1 | B1 does not read [`EP_OCR_FAR`] | precondition |
/// | EP13 | R1 equals R0 | precondition |
/// | EP14 | R2, after the wheel over the strip, equals R0 | discriminator |
/// | R3 | R3's line is the one under [`ep_far_line`] and its top line another | precondition |
/// | EP17 | R4 is [`EP_FROM_FILE`] at the line under [`ep_far_line`] | discriminator |
/// | B4 | B4's link ink is one small cluster holding the click point | calibration |
/// | EP18 | R5's buffer is not [`EP_LEFT_FILE`] | discriminator |
/// | EP19 | R5's buffer is [`EP_FROM_FILE`], and its messages hold [`EP_LINK_REFUSAL`] | discriminator |
///
/// ## Premises
///
/// - Measured on the base code, through a preview of [`EP_FROM_FILE`] in the same right pane:
///   OCR reads [`EP_OCR_TOP`] and [`EP_OCR_FAR`] in the page and not [`EP_OCR_HIDDEN`];
///   [`EP_WHEEL_DETENTS`] scroll [`EP_OCR_TOP`] off and stop far short of [`ep_far_line`]; the
///   link's ink is where [`EP_LINK_CLICK_X`] says.
/// - Measured on the base code over a plain pane: three detents over its strip moved its top
///   line from 1 to 10, and a press there moved its cursor from line 150 to its top line, 145.
///   So the strip is the drawing area's, and EP14 and EP17 see what it forwards.
/// - `:vsplit <file>` opens the new window to the right of the current one, as the base run
///   measured.
/// - A heading's unit owns the blank line under it, as wolf-core's `edit_in_place_frames.rs`
///   asserts of its own fixture's heading, so with R3's cursor there the refit pins the top line
///   to the heading. Measured on this code with the cursor on the far heading itself: R3 read the
///   heading's line as both its line and its top line.
#[test]
fn edit_in_place_page_pointer_and_cursor_under_cage() {
    const SMOKE: &str = "edit_in_place_page_pointer_and_cursor_under_cage";

    let from = ep_from_body();
    let far = ep_far_line(&from);
    let top = from
        .lines()
        .position(|line| line == EP_TOP_HEADING)
        .map(|index| index + 1)
        .expect("ep_from_body writes EP_TOP_HEADING on a line of its own");
    let from_rest = from
        .replace(EP_TOP_HEADING, "")
        .replace(EP_FAR_HEADING, "")
        .replace(EP_HIDDEN_LINE, "");
    let into_body = "# Into\n\nThe linked file, never shown.";
    let left: String = (1..=40)
        .map(|n| format!("Left pane line {n:02}."))
        .collect::<Vec<_>>()
        .join("\n");
    let terms = [
        (EP_OCR_TOP, "EP_OCR_TOP"),
        (EP_OCR_FAR, "EP_OCR_FAR"),
        (EP_OCR_HIDDEN, "EP_OCR_HIDDEN"),
    ];
    assert_text_free_of(SMOKE, "the left pane's text", &left, &terms);
    assert_text_free_of(
        SMOKE,
        "the source but its headings and comments",
        &from_rest,
        &terms,
    );
    assert!(
        EP_LINK_LINE.ends_with("](ipinto.md)")
            && EP_INTO_FILE == format!("{EP_LINK_DIR}/ipinto.md"),
        "{SMOKE}: premise: EP_LINK_LINE = {EP_LINK_LINE:?} must point at EP_INTO_FILE = \
         {EP_INTO_FILE:?} relative to the source, or the click follows a link to no file"
    );
    assert!(
        EP_HIDDEN_BLOCK.contains(EP_HIDDEN_LINE),
        "{SMOKE}: premise: EP_HIDDEN_BLOCK = {EP_HIDDEN_BLOCK:?} must hold EP_HIDDEN_LINE"
    );
    let under_far = far + 1;
    assert_eq!(
        from.lines().nth(far),
        Some(""),
        "{SMOKE}: premise: line {under_far}, under EP_FAR_HEADING, must be blank, so the \
         heading's unit owns it and R3's top line is the heading's, a line above"
    );

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    seed_smoke_highlights(
        &smoke_state_dir(&cwd),
        &format!(
            "vim.api.nvim_set_hl(0, \"@markup.link.label.markdown_inline\", \
             {{ fg = {LINK_GROUP_FG} }})"
        ),
    );
    let dir = cwd.join(EP_LINK_DIR);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: failed to create the fixture subdirectory {}: {e}",
            dir.display()
        )
    });
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[
            (EP_FROM_FILE, from.as_str()),
            (EP_INTO_FILE, into_body),
            (EP_LEFT_FILE, left.as_str()),
        ],
    );

    let png = |name: &str| runtime_dir.join(format!("wolf_gnome_ep_{name}.png"));
    let (b0, b1, b4) = (png("b0"), png("b1"), png("b4"));
    let [r0, r1, r2, r3, r4, r5] = [
        EP_R0_NAME, EP_R1_NAME, EP_R2_NAME, EP_R3_NAME, EP_R4_NAME, EP_R5_NAME,
    ]
    .map(|name| runtime_dir.join(name));
    for path in [&b0, &b1, &b4, &r0, &r1, &r2, &r3, &r4, &r5] {
        clear_evidence(path, SMOKE);
    }

    let (area_x, area_y, area_w, area_h) = preview_theme_pane_area();
    let strip_h = smoke_strip_layout(&cell_metrics_for_smoke()).height;
    let right_x = pixel_target(area_x + area_w * 3.0 / 4.0, "the right pane's x");
    let page_y = pixel_target(area_y + area_h / 2.0, "the page's middle row");
    let strip_y = pixel_target(area_y + strip_h / 2.0, "the strip's middle row");

    let script = format!("{EXTRAS_HELPERS}\n{EP_B_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &b0);
    cmd.env("EP_LEFT", EP_LEFT_FILE)
        .env("EP_FROM", EP_FROM_FILE)
        .env("EP_UNDER_FAR", under_far.to_string())
        .env("EP_TOP", top.to_string())
        .env("EP_PAGE_SETTLE", EP_PAGE_SETTLE)
        .env("EP_DETENTS", EP_WHEEL_DETENTS.to_string())
        .env("EP_AXIS", SCROLL_AXIS_VALUE)
        .env("EP_PAGE_X", right_x.to_string())
        .env("EP_PAGE_Y", page_y.to_string())
        .env("EP_STRIP_X", right_x.to_string())
        .env("EP_STRIP_Y", strip_y.to_string())
        .env("EP_LINK_X", EP_LINK_CLICK_X.to_string())
        .env("EP_LINK_Y", EP_LINK_CLICK_Y.to_string())
        .env("EP_B0", &b0)
        .env("EP_B1", &b1)
        .env("EP_B4", &b4)
        .env("EP_R0", &r0)
        .env("EP_R1", &r1)
        .env("EP_R2", &r2)
        .env("EP_R3", &r3)
        .env("EP_R4", &r4)
        .env("EP_R5", &r5);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place pointer scenario");
    if !status.code().is_some_and(|code| EP_B_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &b0);
    }

    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&b0, &b1, &b4, &r0, &r1, &r2, &r3, &r4, &r5],
        codes: EP_B_CODES,
    };
    evidence.require(&[&b0, &b1, &b4, &r0, &r1, &r2, &r3, &r4, &r5], "B0 to R5");
    let extents = read_output_extents(&cwd, SMOKE);
    for (what, point) in [
        ("the page point", (right_x, page_y)),
        ("the strip point", (right_x, strip_y)),
        ("the link point", (EP_LINK_CLICK_X, EP_LINK_CLICK_Y)),
    ] {
        assert_inside_extents(SMOKE, what, point, extents);
    }

    let [b0_text, b1_text] = [&b0, &b1].map(|path| ocr_to_lowercase(path));
    let [lines0, lines1, lines2, lines3] =
        [&r0, &r1, &r2, &r3].map(|path| read_ints(path, 2, SMOKE));
    let r4_text = read_readback(&r4, SMOKE);
    let r4_lines: Vec<&str> = r4_text.lines().collect();
    let r5_text = read_readback(&r5, SMOKE);
    let r5_buffer = r5_text.lines().next().unwrap_or_default();
    let under_far_line =
        i64::try_from(under_far).expect("the line under the far heading fits in an i64");
    let cluster = find_link_cluster(&decode_capture(&b4, SMOKE, "B4"), link_search_rect());
    for (label, text) in [("B0", &b0_text), ("B1", &b1_text)] {
        eprintln!("{SMOKE} readings: {label} OCR reads {text:?}");
    }
    eprintln!(
        "{SMOKE} readings: [line, top line] R0 {lines0:?}, R1 {lines1:?}, R2 {lines2:?}, R3 \
         {lines3:?}; the far heading is on line {far}, R3's cursor on {under_far}; R4 \
         {r4_lines:?}; R5's buffer {r5_buffer:?}; B4's link cluster {}",
        cluster.as_ref().map_or_else(
            || "none".to_owned(),
            |c| format!(
                "x {}..={} y {}..={}, {}x{}",
                c.x0,
                c.x1,
                c.y0,
                c.y1,
                c.width(),
                c.height()
            )
        )
    );

    let mut failures = Vec::new();
    let page_at_top = b0_text.contains(EP_OCR_TOP)
        && !b0_text.contains(EP_OCR_FAR)
        && !b0_text.contains(EP_OCR_HIDDEN);
    pt_check(&mut failures, "B0", page_at_top && lines0 == [1, 1], || {
        format!(
            "precondition: B0 must show the page at its top, reading {EP_OCR_TOP:?} and neither \
             {EP_OCR_FAR:?} nor {EP_OCR_HIDDEN:?}, with R0 [1, 1]; B0 reads {b0_text:?} and R0 \
             is {lines0:?}. {EP_OCR_HIDDEN:?} means the grid is on screen."
        )
    });
    pt_check(&mut failures, "EP12", !b1_text.contains(EP_OCR_TOP), || {
        format!(
            "after {EP_WHEEL_DETENTS} detents over the page, B1 still reads {EP_OCR_TOP:?}, the page's \
             top; B1 reads {b1_text:?}"
        )
    });
    pt_check(&mut failures, "B1", !b1_text.contains(EP_OCR_FAR), || {
        format!(
            "precondition: B1 reads {EP_OCR_FAR:?} after the wheel alone, so the wheel scrolled \
             hundreds of paragraphs where {EP_WHEEL_DETENTS} detents were set to scroll a few \
             dozen; B1 reads {b1_text:?}"
        )
    });
    pt_check(&mut failures, "EP13", lines1 == lines0, || {
        format!(
            "after the wheel over the page, R1 is {lines1:?} where R0 was {lines0:?}: Neovim's \
             cursor or top line moved"
        )
    });
    pt_check(&mut failures, "EP14", lines2 == lines0, || {
        format!(
            "after {EP_WHEEL_DETENTS} detents over the page's strip, R2 is {lines2:?} where R0 \
             was {lines0:?}: the strip forwarded the wheel to Neovim"
        )
    });
    pt_check(
        &mut failures,
        "R3",
        lines3[0] == under_far_line && lines3[1] != under_far_line,
        || {
            format!(
                "precondition: R3 is {lines3:?}, not line {under_far}, under the far heading, \
                 with another top line, so a press placing the cursor at the top line would not \
                 move it"
            )
        },
    );
    let under_far_text = under_far.to_string();
    pt_check(
        &mut failures,
        "EP17",
        r4_lines == [EP_FROM_FILE, under_far_text.as_str()],
        || {
            format!(
                "after a press on the page's strip from the left pane, R4 is {r4_lines:?}, not \
                 [{EP_FROM_FILE:?}, {under_far}]. Another line means the cursor moved; \
                 {EP_LEFT_FILE:?} means the pane did not become active."
            )
        },
    );
    pt_check(
        &mut failures,
        "B4",
        cluster.as_ref().is_some_and(|c| {
            c.width() <= LINK_CLUSTER_MAX_W_PX
                && c.height() <= LINK_CLUSTER_MAX_H_PX
                && c.contains(EP_LINK_CLICK_X, EP_LINK_CLICK_Y)
        }),
        || {
            format!(
                "calibration: B4's link ink must be one cluster within \
                 {LINK_CLUSTER_MAX_W_PX}x{LINK_CLUSTER_MAX_H_PX} px holding the click point \
                 ({EP_LINK_CLICK_X}, {EP_LINK_CLICK_Y}); it is {}. No cluster means the page \
                 was not at its top or shows no link.",
                cluster.as_ref().map_or_else(
                    || "none".to_owned(),
                    |c| format!("x {}..={} y {}..={}", c.x0, c.x1, c.y0, c.y1)
                )
            )
        },
    );
    pt_check(&mut failures, "EP18", r5_buffer != EP_LEFT_FILE, || {
        format!(
            "after a click on the page from the left pane, the current buffer is still \
             {r5_buffer:?}: the click did not make the page's pane active"
        )
    });
    pt_check(
        &mut failures,
        "EP19",
        r5_buffer == EP_FROM_FILE && r5_text.contains(EP_LINK_REFUSAL),
        || {
            format!(
                "after the click on the link to {EP_INTO_FILE:?}, the current buffer must stay \
                 {EP_FROM_FILE:?} and `:messages` hold {EP_LINK_REFUSAL:?}; R5 reads \
                 {r5_text:?}. A {EP_PREVIEW_PREFIX:?} buffer means the link was previewed in \
                 the pane."
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. Captures and readbacks kept in {}.\n{}",
        failures.len(),
        runtime_dir.display(),
        failures.join("\n")
    );
}

// --- S-C: the page's width and colours --------------------------------------------------------

/// The height of the `pre` box of `preview_margins`'s fixture: four 24 px lines and 24 px of
/// padding above and below, exact from the stylesheet, as a run on the base code read it.
const EP_PRE_HEIGHT_PX: usize = 144;

/// How far the `pre` extent's height may sit from [`EP_PRE_HEIGHT_PX`]: WebKit snaps each edge
/// of the box to a whole pixel.
const EP_PRE_HEIGHT_TOLERANCE_PX: usize = 1;

/// Body of [`edit_in_place_page_width_and_colours_under_cage`], appended to [`POINTER_PREAMBLE`]
/// and [`EXTRAS_HELPERS`].
///
/// Open `preview_margins`'s fixture, put the cursor on its first paragraph, toggle it in place,
/// park the pointer and capture A; `:WolfFullWidth`, capture C.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// None: it reads nothing back.
const EP_C_BODY: &str = r#"
# The toggle's wake, the root style's script and the page's relayout.
TOGGLE_SETTLE=2.0

nvim_ex "e $EP_SOURCE"
nvim_ex "call cursor($EP_PARA, 1)"
nvim_ex "WolfToggleEditInPlace"
sleep "$EP_PAGE_SETTLE"
hsend motion 1 1
sleep "$SETTLE"
grim "$OUT_PNG"

nvim_ex "WolfFullWidth"
sleep "$TOGGLE_SETTLE"
grim "$EP_C"

hsend quit
exit 0
"#;

/// **An edit-in-place page's root carries a preview's column cap, re-caps live from its buffer's
/// full-width flag, and takes a preview's colours.**
///
/// ## The scenario
///
/// `preview_margins_frame_and_scroll_the_page_under_cage`'s fixture, font and code-block seed, with
/// the page shown by `:WolfToggleEditInPlace` in place of `:WolfPreview` and the cursor on the
/// first paragraph, so the code block the probes sample is not the unit the page shows as raw
/// source.
/// [`EP_C_BODY`] captures A capped and C after `:WolfFullWidth`. The geometry and the `pre` extents
/// are [`PmGeometry`]'s and `preview_margins`'s helpers', each capture's `pre` colour read from
/// that capture at [`PmGeometry::pre_probe`].
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran, both captures exist, the cap binds | precondition |
/// | — | in each capture the `pre` probe is not the colour A's margin reads, and in A the `pre` extent is [`EP_PRE_HEIGHT_PX`] tall | precondition |
/// | EP20 | in A, the `pre` extent's columns are the capped grid rect's | discriminator |
/// | EP21 | in C, the `pre` extent's columns are the uncapped grid rect's | discriminator |
/// | EP22 | in A, the margin probe reads [`PREVIEW_DARK_BG`] and the `pre` probe the seeded dark `pre` background | discriminator |
///
/// ## Premises
///
/// - The page, not the grid, is on screen when the `pre` probe differs from the margin. On the
///   base code at this font, the plain grid of the fixture read `Normal`'s background at both
///   probes and drew no row of the seeded `pre` colour, while a preview of it read the seeded
///   colour in a box [`EP_PRE_HEIGHT_PX`] tall on the capped columns.
#[test]
fn edit_in_place_page_width_and_colours_under_cage() {
    const SMOKE: &str = "edit_in_place_page_width_and_colours_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let body = pm_body();
    let para = body
        .lines()
        .position(|line| line.starts_with("Paragraph 01 "))
        .map(|index| index + 1)
        .expect("pm_body writes `Paragraph 01` at the start of a line");
    write_relaunch_fixtures(SMOKE, &cwd, &[(PM_FILE, body.as_str())]);
    let seeded = seed_code_block(&smoke_state_dir(&cwd));

    let png_a = runtime_dir.join("wolf_gnome_ep_a.png");
    let png_c = runtime_dir.join("wolf_gnome_ep_c.png");
    for path in [&png_a, &png_c] {
        clear_evidence(path, SMOKE);
    }

    let geometry = PmGeometry::derive();
    let script = format!("{EXTRAS_HELPERS}\n{EP_C_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &png_a);
    cmd.env("EP_SOURCE", PM_FILE)
        .env("EP_PARA", para.to_string())
        .env("EP_PAGE_SETTLE", EP_PAGE_SETTLE)
        .env("EP_C", &png_c);
    // Chained after `pointer_command` so it wins, as config.rs's column-cap smoke does.
    cmd.env("WOLF_FONT_PT", FULLWIDTH_SMOKE_FONT_PT);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place width scenario");
    assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &png_a);

    // --- Preconditions ----------------------------------------------------------------
    assert_png_present(SMOKE, &png_a);
    assert_png_present(SMOKE, &png_c);
    let (area_x, _, area_w, _) = geometry.area;
    assert!(
        geometry.capped.w < area_w - 2.0 * EDITOR_PADDING_PX,
        "{SMOKE}: precondition: at {FULLWIDTH_SMOKE_FONT_PT} pt the capped grid {:?} must be \
         narrower than the pane less its padding, or EP20 and EP21 cannot differ",
        geometry.capped
    );
    let (margin_x, margin_y) = geometry.margin_probe();
    let margin_px = (
        pixel_index(exact_f64(margin_x, "the margin's x"), "the margin's column"),
        pixel_index(exact_f64(margin_y, "the margin's y"), "the margin's row"),
    );
    let (pre_x, pre_y) = geometry.pre_probe();
    let below = geometry.below_strip();
    let capture_a = decode_capture(&png_a, SMOKE, "capture A");
    let capture_c = decode_capture(&png_c, SMOKE, "capture C");
    let margin_a = capture_a.pixel(margin_px.0, margin_px.1);
    let [pre_a, pre_c] = [&capture_a, &capture_c].map(|capture| capture.pixel(pre_x, pre_y));
    let extent_a = colour_extent(&capture_a, below, pre_a, PM_EXTENT_MIN_RUN_PX);
    let extent_c = colour_extent(&capture_c, below, pre_c, PM_EXTENT_MIN_RUN_PX);
    eprintln!(
        "{SMOKE} readings: A's margin {margin_a:?}; A's pre {pre_a:?}, extent {}; C's pre \
         {pre_c:?}, extent {}; seeded dark pre {:?}",
        extent_text(extent_a),
        extent_text(extent_c),
        seeded.dark
    );
    for (label, pre) in [("A", pre_a), ("C", pre_c)] {
        assert_ne!(
            pre, margin_a,
            "{SMOKE}: precondition: in capture {label} the `pre` probe ({pre_x}, {pre_y}) reads \
             the colour A's margin reads, {margin_a:?}, so no `pre` box is on screen: the pane \
             shows its grid, or the seed did not reach the page's code background"
        );
    }
    let height_a = extent_a.map(|e| e.y1 - e.y0);
    assert!(
        height_a.is_some_and(|h| h.abs_diff(EP_PRE_HEIGHT_PX) <= EP_PRE_HEIGHT_TOLERANCE_PX),
        "{SMOKE}: precondition: in A the `pre` extent is {height_a:?} rows tall, not the page's \
         {EP_PRE_HEIGHT_PX}, so it is no `pre` box of the page"
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let cols = |grid: GridRect| (area_x + grid.x, area_x + grid.x + grid.w);
    pt_check(
        &mut failures,
        "EP20",
        on_grid(extent_a, geometry.capped, area_x),
        || {
            format!(
                "in A the `pre` extent is {}, not on the capped grid's columns {:?}; the \
                 uncapped columns are {:?}",
                extent_text(extent_a),
                cols(geometry.capped),
                cols(geometry.full)
            )
        },
    );
    pt_check(
        &mut failures,
        "EP21",
        on_grid(extent_c, geometry.full, area_x),
        || {
            format!(
                "in C, after `:WolfFullWidth`, the `pre` extent is {}, not on the uncapped \
                 columns {:?}; the capped columns are {:?}",
                extent_text(extent_c),
                cols(geometry.full),
                cols(geometry.capped)
            )
        },
    );
    pt_check(
        &mut failures,
        "EP22",
        margin_a == PREVIEW_DARK_BG && pre_a == seeded.dark,
        || {
            format!(
                "in A the margin reads {margin_a:?} and the `pre` probe {pre_a:?}, not \
                 `Normal`'s {PREVIEW_DARK_BG:?} and the seeded {:?}",
                seeded.dark
            )
        },
    );

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the assertions failed. Captures kept at {} and {}.\n{}",
        failures.len(),
        png_a.display(),
        png_c.display(),
        failures.join("\n")
    );
}
