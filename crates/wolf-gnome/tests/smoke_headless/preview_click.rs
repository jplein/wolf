//! Clicks in a preview page: one that keeps the window's chords, and one in the page or its
//! margin that activates the preview's pane.

use super::ink::channel_distance;
use super::preview::PREVIEW_READBACK_PREFIX;
use super::preview_appearance::{
    preview_theme_band_rows, preview_theme_pane_area, preview_theme_preview_columns,
};
use super::preview_link::LINK_SEARCH_INSET_X_PX;
use super::*;

// Click-then-chords fixtures: a preview pane that a click lands in, and the chords that follow it.

/// Click-then-chords smoke: the source previewed beside itself. Its name carries no
/// `ASSERTED_OCR_TERMS` entry (`preview` is one), though this smoke OCRs nothing.
pub(crate) const KC_SOURCE_FILE: &str = "kcsrc.md";

/// How many paragraphs [`kc_source_body`] writes under its heading: enough that the
/// rendered page runs past the pane's lower half, where the click lands, so the click
/// meets document text rather than the page's empty tail.
const KC_PARAGRAPHS: usize = 60;

/// Typed into the palette's search entry to reach `Use full width for content`, a command
/// that leaves the preview pane in place, so leg B still has a preview to close.
///
/// It must match exactly ONE command title as a case-insensitive subsequence, which the
/// smoke checks against `wolf_core::COMMAND_SPECS` before it launches anything: `full`
/// then `w` appears in no other title. No ranking is involved, unlike [`PREVIEW_QUERY`].
const KC_PALETTE_QUERY: &str = "fullw";

/// The command MRU key the palette row records on activation, the `CommandSpec::id` of
/// the command [`KC_PALETTE_QUERY`] matches.
const KC_MRU_KEY: &str = "full_width";

/// The window-buffer readback after the preview opens beside its source.
pub(crate) const KC_WINS_BEFORE_NAME: &str = "kcwina.txt";

/// The current window's buffer name after `<C-w>l` moves into the preview.
pub(crate) const KC_CUR_FOCUSED_NAME: &str = "kccura.txt";

/// The current window's buffer name after the click in the preview.
pub(crate) const KC_CUR_CLICKED_NAME: &str = "kccurb.txt";

/// The window-buffer readback after leg B's Ctrl+Shift+W.
pub(crate) const KC_WINS_AFTER_NAME: &str = "kcwinb.txt";

/// The source's contents for [`preview_click_keeps_window_chords_under_cage`] and
/// [`preview_page_click_activates_the_preview_under_cage`]: a heading and
/// [`KC_PARAGRAPHS`] paragraphs of plain prose with no link, so a click anywhere in the page
/// is a click on text and never a navigation.
fn kc_source_body() -> String {
    let mut body = String::from("# Click Then Chords");
    for n in 1..=KC_PARAGRAPHS {
        body.push_str(&format!(
            "\n\nParagraph {n} is plain prose that wraps across the pane and carries no link."
        ));
    }
    body
}

/// The point [`preview_click_keeps_window_chords_under_cage`] and
/// [`preview_page_click_activates_the_preview_under_cage`] click, in absolute output pixels:
/// the centre of the band [`preview_document_follows_the_configured_appearance_under_cage`]
/// samples inside the preview (right) pane, which that smoke measures as the web view's own
/// background.
fn kc_click_point() -> (i64, i64) {
    let (x0, x1) = preview_theme_preview_columns();
    let (y0, y1) = preview_theme_band_rows();
    let x = i64::try_from((x0 + x1) / 2).expect("the click column fits in an i64");
    let y = i64::try_from((y0 + y1) / 2).expect("the click row fits in an i64");
    (x, y)
}

/// Body of [`preview_click_keeps_window_chords_under_cage`], appended to
/// [`POINTER_PREAMBLE`].
///
/// Open the source, put its preview beside it with `:WolfPreviewInOtherPane`, move into
/// the preview with `<C-w>l`, click plain text in it, then run leg A (Ctrl+Shift+P, the
/// query, Return) and leg B (another click, then Ctrl+Shift+W), reading Neovim back
/// between the steps.
///
/// The preview opens through its Ex command rather than the palette, so the only palette
/// activation, and the only chord, before leg A's readback is leg A's own. A chord
/// path that is broken therefore fails leg A, not the set-up.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// None. A missing readback is the preamble's own `exit 14`.
const KC_BODY: &str = r#"
# PREVIEW_SETTLE -- the cold-open budget POINTER_LINK_BODY documents: the blocking
# open RPC, the WebProcess spawn, core's render and the full load.
PREVIEW_SETTLE=2.0

# Every buffer in the current tabpage, comma-joined: a preview scratch's own name
# contains a space. The Rust side splits on the comma and sorts.
read_wins() {
    wtype -- ":call writefile([join(map(tabpagebuflist(), {_, b -> bufname(b)}), ',')], '$1')"
    wtype -k Return
    wait_file "$1" || exit 14
}

# The current window's buffer name.
read_cur() {
    wtype -- ":call writefile([bufname('%')], '$1')"
    wtype -k Return
    wait_file "$1" || exit 14
}

# A left click at the derived point in the preview. The pointer is parked at (1, 1)
# first so the motion crosses into the pane and delivers a real enter and motion.
click_preview() {
    hsend motion 1 1
    sleep "$SETTLE"
    hsend motion "$KC_CLICK_X" "$KC_CLICK_Y"
    hsend press "$BTN_LEFT"
    hsend release "$BTN_LEFT"
    sleep "$SETTLE"
}

# --- Step 1: the source, and its preview beside it ---------------------------
wtype -- ":e $KC_SOURCE_FILE"
wtype -k Return
sleep "$SETTLE"
wtype -- ":WolfPreviewInOtherPane"
wtype -k Return
sleep "$PREVIEW_SETTLE"
read_wins "$KC_WINS_BEFORE"

# --- Step 2: into the preview -------------------------------------------------
# Ctrl+W without Shift is no Wolf chord, so it reaches Neovim as <C-w>.
wtype -M ctrl -k w -m ctrl
wtype -k l
sleep "$SETTLE"
read_cur "$KC_CUR_FOCUSED"

# --- Step 3: click plain text in the preview ----------------------------------
click_preview
read_cur "$KC_CUR_CLICKED"

# --- Leg A: Ctrl+Shift+P, the query, Return ------------------------------------
wtype -M ctrl -M shift -k p -m shift -m ctrl
sleep "$SETTLE"
wtype -- "$KC_PALETTE_QUERY"
sleep "$SETTLE"
wtype -k Return
sleep "$SETTLE"

# --- Leg B: click the preview again, then Ctrl+Shift+W -------------------------
click_preview
wtype -M ctrl -M shift -k w -m shift -m ctrl
sleep "$SETTLE"
read_wins "$KC_WINS_AFTER"

hsend quit
exit 0
"#;

/// After a click in a Markdown preview, the window's chords still fire: Ctrl+Shift+P
/// opens the palette and runs the chosen row, and Ctrl+Shift+W closes the preview pane.
///
/// ## Why it holds on GNOME, and what it checks
///
/// The macOS front-end keeps the keys off a clicked preview by having its `WKWebView`
/// refuse first responder. The GTK front-end keeps them off its own way: the WebKitGTK
/// view is `set_focusable(false)` and `set_can_focus(false)`, so a click never gives it
/// keyboard focus, and Wolf's chord controller runs in the window's CAPTURE phase, before
/// any child widget sees the key. This smoke checks that end to end with a real pointer
/// click into the page, rather than trusting either property.
///
/// ## Assertions, classified
///
/// The Rust side stops at its first failing assertion, so a red leg A hides leg B's
/// result: a build in which no chord fires reddens leg A first.
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | the palette query matches exactly the full-width title | precondition, checked before launch |
/// | 2 | `status.success()`, and the click point inside the reported output | precondition |
/// | 3 | after the open, the tabpage holds the source and its preview | precondition |
/// | 4 | after `<C-w>l` and after the click, the current window is the preview | precondition: the click landed in a focused preview and moved nothing |
/// | 5 | the command MRU holds exactly [`KC_MRU_KEY`] | **discriminator**, leg A: Ctrl+Shift+P opened the palette over the clicked preview and Enter ran the row |
/// | 6 | after Ctrl+Shift+W the tabpage holds the source alone | **discriminator**, leg B: the close chord fired over the clicked preview |
#[test]
fn preview_click_keeps_window_chords_under_cage() {
    const SMOKE: &str = "preview_click_keeps_window_chords_under_cage";

    // --- Assertion 1 (precondition): the query names one command ---------------
    let is_subsequence = |query: &str, title: &str| {
        let mut chars = title.chars().map(|c| c.to_ascii_lowercase());
        query.chars().all(|q| chars.any(|c| c == q))
    };
    let matched: Vec<(&str, &str)> = wolf_core::COMMAND_SPECS
        .iter()
        .filter(|spec| is_subsequence(KC_PALETTE_QUERY, spec.title))
        .map(|spec| (spec.id, spec.title))
        .collect();
    assert!(
        matched.len() == 1 && matched[0].0 == KC_MRU_KEY,
        "{SMOKE}: the palette query {KC_PALETTE_QUERY:?} must match exactly the {KC_MRU_KEY:?} \
         command's title as a case-insensitive subsequence; it matches {matched:?}. With more \
         than one match, which row Enter runs depends on a ranking, and leg A's MRU assertion \
         could fail with the chord working. Pick a query unique in COMMAND_SPECS."
    );

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let body = kc_source_body();
    write_relaunch_fixtures(SMOKE, &cwd, &[(KC_SOURCE_FILE, body.as_str())]);

    let wins_before = cwd.join(KC_WINS_BEFORE_NAME);
    let cur_focused = cwd.join(KC_CUR_FOCUSED_NAME);
    let cur_clicked = cwd.join(KC_CUR_CLICKED_NAME);
    let wins_after = cwd.join(KC_WINS_AFTER_NAME);
    // No assertion reads a capture; the preamble's OUT_PNG is never written.
    let out_png = runtime_dir.join("wolf_gnome_preview_click_chords.png");
    for path in [
        &wins_before,
        &cur_focused,
        &cur_clicked,
        &wins_after,
        &out_png,
    ] {
        clear_evidence(path, SMOKE);
    }

    let (click_x, click_y) = kc_click_point();
    let click_x_arg = click_x.to_string();
    let click_y_arg = click_y.to_string();
    let smoke_state = smoke_state_dir(&cwd);

    let status = run_pointer_scenario(
        KC_BODY,
        &cwd,
        &runtime_dir,
        &out_png,
        &[
            ("KC_SOURCE_FILE", OsStr::new(KC_SOURCE_FILE)),
            ("KC_PALETTE_QUERY", OsStr::new(KC_PALETTE_QUERY)),
            ("KC_WINS_BEFORE", wins_before.as_os_str()),
            ("KC_CUR_FOCUSED", cur_focused.as_os_str()),
            ("KC_CUR_CLICKED", cur_clicked.as_os_str()),
            ("KC_WINS_AFTER", wins_after.as_os_str()),
            ("KC_CLICK_X", OsStr::new(&click_x_arg)),
            ("KC_CLICK_Y", OsStr::new(&click_y_arg)),
        ],
    );

    // --- Assertion 2 (precondition): the scenario ran; the point is on screen ---
    assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    let extents = read_output_extents(&cwd, SMOKE);
    assert_inside_extents(SMOKE, "the preview click", (click_x, click_y), extents);

    // --- Assertion 3 (precondition): the preview opened beside its source ------
    let preview_name = format!("{PREVIEW_READBACK_PREFIX}{KC_SOURCE_FILE}");
    let want_before = {
        let mut want = vec![preview_name.clone(), KC_SOURCE_FILE.to_string()];
        want.sort();
        want
    };
    let got_before = read_window_buffer_names(&wins_before, SMOKE);
    assert_eq!(
        got_before, want_before,
        "{SMOKE}: after `:WolfPreviewInOtherPane` the tabpage holds {got_before:?}, not \
         {want_before:?} (sorted). One entry means no preview opened, so neither leg below \
         has a preview to click in; check the Ex command and the Markdown filetype gate."
    );

    // --- Assertion 4 (precondition): the preview is current, before and after the click
    for (path, when) in [
        (&cur_focused, "after <C-w>l"),
        (&cur_clicked, "after the click"),
    ] {
        let current = read_trimmed(path, SMOKE);
        assert_eq!(
            current, preview_name,
            "{SMOKE}: {when} Neovim's current window shows {current:?}, not the preview \
             {preview_name:?}. After <C-w>l, a miss means the keys never moved focus, and \
             the legs below would run over the source. After the click, it means the click \
             changed Neovim's window, so the chords below would not be measured over a \
             clicked preview: a click on the already active preview moved Neovim's focus, and \
             the web view's click gesture in `pane_view/preview.rs`'s `sync_preview_view` must \
             focus its own pane."
        );
    }

    // --- Assertion 5 (leg A): Ctrl+Shift+P ran the palette row --
    let recent = CommandMru::open(&smoke_state).recent();
    assert_eq!(
        recent,
        vec![KC_MRU_KEY.to_string()],
        "{SMOKE}: leg A: the command MRU at {} holds {recent:?}, not just {KC_MRU_KEY:?}. Only \
         a palette activation writes that store, and this scenario activates the palette \
         once, with Ctrl+Shift+P over the clicked preview. EMPTY means the chord never \
         opened the palette: the key went to the web view or to Neovim instead of the \
         window's capture-phase chord controller, which is the bug this smoke guards \
         against. A DIFFERENT key means the palette opened and Enter ran another row, \
         which assertion 1 should have prevented.",
        smoke_state.join("wolf.sqlite").display()
    );

    // --- Assertion 6 (leg B): Ctrl+Shift+W closed the preview ------------------
    let got_after = read_window_buffer_names(&wins_after, SMOKE);
    assert_eq!(
        got_after,
        vec![KC_SOURCE_FILE.to_string()],
        "{SMOKE}: leg B: after a second click in the preview and Ctrl+Shift+W, the tabpage \
         holds {got_after:?}, not the source alone. Both entries still present means the \
         close chord never fired over the clicked preview. The source gone and the preview \
         kept means the chord closed the wrong pane, so the click moved Neovim's focus after \
         all."
    );
}

// Keys-follow fixtures: the source beside its clicked preview, and the readbacks between keys.
// No name carries an `ASSERTED_OCR_TERMS` entry (`preview` is one); this smoke OCRs nothing.

/// Keys-follow smoke: the source, previewed beside itself: an empty first line, which the keys
/// typed after `<C-w>h` fill, then [`kc_source_body`].
pub(crate) const KF_SOURCE_FILE: &str = "kfsrc.md";

/// The current window's buffer name after the click in the preview.
pub(crate) const KF_READ_A_NAME: &str = "kfreada.txt";

/// The current window's buffer name and cursor column after Right in the clicked preview.
pub(crate) const KF_READ_B_NAME: &str = "kfreadb.txt";

/// The current window's buffer name after `<C-w>h` typed in the clicked preview.
pub(crate) const KF_READ_C_NAME: &str = "kfreadc.txt";

/// The editor buffer's first line after `i`, `a b c` and Escape.
pub(crate) const KF_READ_D_NAME: &str = "kfreadd.txt";

/// The Ex line, without its colon, that gives the current buffer, the preview's scratch, three
/// lines, so a Right on its first has a column to move to. It holds no `|`, which would end
/// `:lua`.
const KF_THREE_LINES: &str = "lua local b = vim.api.nvim_get_current_buf(); \
     vim.bo[b].modifiable = true; \
     vim.api.nvim_buf_set_lines(b, 0, -1, false, {'one', 'two', 'three'}); \
     vim.bo[b].modifiable = false";

/// Body of [`preview_click_sends_every_key_to_neovim_under_cage`], appended to
/// [`POINTER_PREAMBLE`].
///
/// Open the source and put its preview beside it with `:WolfPreviewInOtherPane`, click plain
/// text in the preview, then type a readback, Right, `<C-w>h` and `i`, `a b c`, Escape over it,
/// reading Neovim back between the steps.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// None. A readback waits with `|| true` rather than the preamble's `exit 14`, so one that
/// never lands is the Rust side's assertion on that readback.
const KF_BODY: &str = r#"
# PREVIEW_SETTLE -- the cold-open budget POINTER_LINK_BODY documents: the blocking
# open RPC, the WebProcess spawn, core's render and the full load.
PREVIEW_SETTLE=2.0

# Writes the Vim expressions $2, one line each, to the file $1.
read_back() {
    wtype -- ":call writefile([$2], '$1')"
    wtype -k Return
    wait_file "$1" || true
}

# A left click at the derived point in the preview. The pointer is parked at (1, 1)
# first so the motion crosses into the pane and delivers a real enter and motion.
click_preview() {
    hsend motion 1 1
    sleep "$SETTLE"
    hsend motion "$KF_CLICK_X" "$KF_CLICK_Y"
    hsend press "$BTN_LEFT"
    hsend release "$BTN_LEFT"
    sleep "$SETTLE"
}

# --- Step 1: the source, and its preview beside it ---------------------------
wtype -- ":e $KF_SOURCE_FILE"
wtype -k Return
sleep "$SETTLE"
wtype -- ":WolfPreviewInOtherPane"
wtype -k Return
sleep "$PREVIEW_SETTLE"

# --- Step 2: click plain text in the preview, then read the window back -------
click_preview
read_back "$KF_READ_A" "bufname('%')"

# --- Step 3: three lines in the preview's scratch, then Right -----------------
wtype -- ":$KF_THREE_LINES"
wtype -k Return
sleep "$SETTLE"
wtype -k Right
read_back "$KF_READ_B" "bufname('%'), string(col('.'))"

# --- Step 4: <C-w>h out of the clicked preview --------------------------------
# Ctrl+W without Shift is no Wolf chord, so it reaches Neovim as <C-w>.
wtype -M ctrl -k w -m ctrl
wtype -k h
sleep "$SETTLE"
read_back "$KF_READ_C" "bufname('%')"

# --- Step 5: type into the editor --------------------------------------------
wtype -k i
wtype -- "a b c"
wtype -k Escape
read_back "$KF_READ_D" "getline(1)"

hsend quit
exit 0
"#;

/// The lines of a readback [`KF_BODY`] wrote, or `None` when it wrote none.
fn kf_readback(path: &Path) -> Option<Vec<String>> {
    std::fs::read_to_string(path)
        .ok()
        .map(|text| text.lines().map(str::to_string).collect())
}

/// After a click in a Markdown preview beside its source, every key typed reaches Neovim: a
/// readback's spaces and Right over the preview, then `<C-w>h`, and `a b c` in the editor pane.
///
/// ## What it checks
///
/// With a real pointer click into the page and real key presses, that a clicked preview takes
/// neither space nor an arrow from Neovim, and keeps no key once `<C-w>h` has left it. Each
/// readback is typed after the keys it follows, so a readback that lands shows its own keys
/// reached Neovim too.
///
/// A readback that is `None` wrote no file, so its own `:call`, which holds spaces, did not
/// run in Neovim. One that landed with other values ran, and the keys before it did not do
/// what they should: for B a cursor column of `1` means Right reached no Neovim window, and for D
/// `abc` means the spaces were lost while the letters arrived.
///
/// ## Assertions, classified
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | `status.success()`, and the click point inside the reported output | precondition |
/// | 2 | readback A is the preview's name | **discriminator**: a readback typed over the clicked preview, spaces included, reached Neovim |
/// | 3 | readback B is the preview's name and `2` | **discriminator**: Right over the clicked preview, a key that keeps Neovim's own meaning there, moved Neovim's cursor |
/// | 4 | readback C is the source's name | **discriminator**: `<C-w>h` over the clicked preview reached Neovim |
/// | 5 | readback D is `a b c` | **discriminator**: the keys after `<C-w>h` reached the editor, spaces included |
#[test]
fn preview_click_sends_every_key_to_neovim_under_cage() {
    const SMOKE: &str = "preview_click_sends_every_key_to_neovim_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let body = format!("\n{}", kc_source_body());
    write_relaunch_fixtures(SMOKE, &cwd, &[(KF_SOURCE_FILE, body.as_str())]);

    let read_a = cwd.join(KF_READ_A_NAME);
    let read_b = cwd.join(KF_READ_B_NAME);
    let read_c = cwd.join(KF_READ_C_NAME);
    let read_d = cwd.join(KF_READ_D_NAME);
    // No assertion reads a capture; the preamble's OUT_PNG is never written.
    let out_png = runtime_dir.join("wolf_gnome_preview_click_keys.png");
    for path in [&read_a, &read_b, &read_c, &read_d, &out_png] {
        clear_evidence(path, SMOKE);
    }

    let (click_x, click_y) = kc_click_point();
    let click_x_arg = click_x.to_string();
    let click_y_arg = click_y.to_string();

    let status = run_pointer_scenario(
        KF_BODY,
        &cwd,
        &runtime_dir,
        &out_png,
        &[
            ("KF_SOURCE_FILE", OsStr::new(KF_SOURCE_FILE)),
            ("KF_THREE_LINES", OsStr::new(KF_THREE_LINES)),
            ("KF_READ_A", read_a.as_os_str()),
            ("KF_READ_B", read_b.as_os_str()),
            ("KF_READ_C", read_c.as_os_str()),
            ("KF_READ_D", read_d.as_os_str()),
            ("KF_CLICK_X", OsStr::new(&click_x_arg)),
            ("KF_CLICK_Y", OsStr::new(&click_y_arg)),
        ],
    );

    // --- Assertion 1 (precondition): the scenario ran; the point is on screen ---
    assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &out_png);
    let extents = read_output_extents(&cwd, SMOKE);
    assert_inside_extents(SMOKE, "the preview click", (click_x, click_y), extents);

    let preview_name = format!("{PREVIEW_READBACK_PREFIX}{KF_SOURCE_FILE}");

    // --- Assertion 2: a readback typed over the clicked preview reached Neovim --
    let got_a = kf_readback(&read_a);
    assert_eq!(
        got_a,
        Some(vec![preview_name.clone()]),
        "{SMOKE}: readback A, typed after the click in the preview, is {got_a:?}, not the \
         preview's name {preview_name:?}. None is no file written."
    );

    // --- Assertion 3: Right over the clicked preview moved Neovim's cursor -----
    let got_b = kf_readback(&read_b);
    let want_b = vec![preview_name.clone(), "2".to_string()];
    assert_eq!(
        got_b,
        Some(want_b.clone()),
        "{SMOKE}: readback B, typed after three lines were set in the preview's scratch and \
         Right was pressed, is {got_b:?}, not {want_b:?}: the current window's buffer and its \
         cursor column. None is no file written."
    );

    // --- Assertion 4: <C-w>h over the clicked preview reached Neovim ----------
    let got_c = kf_readback(&read_c);
    assert_eq!(
        got_c,
        Some(vec![KF_SOURCE_FILE.to_string()]),
        "{SMOKE}: readback C, typed after <C-w>h in the clicked preview, is {got_c:?}, not the \
         source's name {KF_SOURCE_FILE:?}. The preview's name {preview_name:?} is Neovim's \
         window unmoved. None is no file written."
    );

    // --- Assertion 5: the keys after <C-w>h reached the editor ----------------
    let got_d = kf_readback(&read_d);
    assert_eq!(
        got_d,
        Some(vec!["a b c".to_string()]),
        "{SMOKE}: readback D, the source's first line after `i`, `a b c` and Escape, is \
         {got_d:?}, not \"a b c\". None is no file written."
    );
}

// Page-click fixtures: the source previewed beside itself, and the current-window readbacks.
// No name carries an `ASSERTED_OCR_TERMS` entry (`preview` is one); this smoke OCRs nothing.

/// Page-click smoke: the source, previewed beside itself and drawn from [`kc_source_body`].
pub(crate) const PCA_SOURCE_FILE: &str = "pcasrc.md";

/// The current window's buffer name before the click in the page.
pub(crate) const PCA_CUR_BEFORE_NAME: &str = "pcacura.txt";

/// The current window's buffer name after the click in the page.
pub(crate) const PCA_CUR_AFTER_NAME: &str = "pcacurb.txt";

/// The least ink both strips' primary lines must carry, in channel units, for the ratio in
/// [`assert_strip_states`] to mean anything.
///
/// An acceptance criterion. The smokes' dark appearance draws the editor's default
/// foreground about 200 channel units from its background, so a fully covered glyph pixel
/// of an active line reads about 200 and of an inactive line about 100, while a band that
/// holds no glyph reads near 0. Without this floor a band that missed its strip would read
/// 0, and 0 is at most any multiple of the other strip's ink, so "the other strip is
/// inactive" would hold with no strip in sight. 48 is under half the inactive reading, so
/// antialiasing on a regular-weight glyph cannot take a drawn line below it.
const PCA_INK_FLOOR: u8 = 48;

/// How far above [`wolf_gnome::statusbar_layout::STATUSBAR_INACTIVE_ALPHA`] the inactive
/// strip's ink may sit, as a fraction of the active strip's.
///
/// An acceptance criterion. A fully covered glyph pixel of an inactive line is the active
/// colour blended toward the background by that alpha, so its distance from the background
/// is the alpha times the active line's, plus at most one unit of `blend_channel`'s rounding.
/// The margin covers an active bold line whose darkest pixel is not fully covered, down to
/// about 77% coverage: the alpha over the alpha plus this margin. Two strips drawn in the
/// same state read a ratio near 1, far above the alpha plus this.
const PCA_ALPHA_TOLERANCE: f64 = 0.15;

/// Body of [`assert_click_activates_the_preview`], appended to [`POINTER_PREAMBLE`].
///
/// Open the source, put its preview beside it with `:WolfPreviewInOtherPane`, which leaves
/// Neovim's focus on the source, capture and read the current window back, click at
/// `PCA_CLICK_X`, `PCA_CLICK_Y` in the preview pane, then capture and read the current window
/// back again. Each capture
/// is taken before the readback that follows it, so no typed command line is in it.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// None. A missing readback is the preamble's own `exit 14`, and a `grim` failure aborts
/// under `set -eu` carrying grim's own status.
const PCA_BODY: &str = r#"
# PREVIEW_SETTLE -- the cold-open budget POINTER_LINK_BODY documents: the blocking
# open RPC, the WebProcess spawn, core's render and the full load.
PREVIEW_SETTLE=2.0

# The current window's buffer name.
read_cur() {
    wtype -- ":call writefile([bufname('%')], '$1')"
    wtype -k Return
    wait_file "$1" || exit 14
}

# --- Step 1: the source, and its preview beside it ---------------------------
# Core leaves Neovim's focus on the source, so the editor pane is the active one.
wtype -- ":e $PCA_SOURCE_FILE"
wtype -k Return
sleep "$SETTLE"
wtype -- ":WolfPreviewInOtherPane"
wtype -k Return
sleep "$PREVIEW_SETTLE"

# --- Step 2: capture A, then the current window -------------------------------
hsend motion 1 1
sleep "$SETTLE"
grim "$OUT_PNG_BEFORE"
read_cur "$PCA_CUR_BEFORE"

# --- Step 3: click in the preview pane ------------------------------------------
# The pointer is parked at (1, 1), so this motion crosses into the pane and
# delivers a real enter and motion before the press.
hsend motion "$PCA_CLICK_X" "$PCA_CLICK_Y"
hsend press "$BTN_LEFT"
hsend release "$BTN_LEFT"
sleep "$SETTLE"

# --- Step 4: capture B, then the current window -------------------------------
hsend motion 1 1
sleep "$SETTLE"
grim "$OUT_PNG"
read_cur "$PCA_CUR_AFTER"

hsend quit
exit 0
"#;

/// One pane's strip primary line as a capture shows it.
#[derive(Clone, Copy, Debug)]
struct StripInk {
    /// The band's dominant colour, taken for the strip's background.
    background: Rgb8,
    /// The largest per-channel distance of any band pixel from [`Self::background`].
    ink: u8,
}

/// The two panes' strip primary-line bands, in absolute output pixels.
struct StripBands {
    /// The editor (left) pane's.
    editor: SampleRect,
    /// The preview (right) pane's.
    preview: SampleRect,
}

/// Each pane's strip primary line: the rows `statusbar_layout` puts it at below the pane
/// area's top, as `titlebar.rs` derives them, and that pane's half of
/// [`preview_theme_pane_area`], [`LINK_SEARCH_INSET_X_PX`] clear of the window edge and the
/// paned handle.
fn strip_bands() -> StripBands {
    let layout = smoke_strip_layout(&cell_metrics_for_smoke());
    let (area_x, area_y, area_w, _) = preview_theme_pane_area();
    let top = area_y + layout.primary_line_top;
    let y0 = pixel_index(top, "the strip band's first row");
    let y1 = pixel_index(
        top + layout.primary_line_height,
        "the strip band's last row",
    );
    let mid = area_x + area_w / 2.0;
    let editor = SampleRect {
        x0: pixel_index(
            area_x + LINK_SEARCH_INSET_X_PX,
            "the editor strip's first column",
        ),
        x1: pixel_index(
            mid - LINK_SEARCH_INSET_X_PX,
            "the editor strip's last column",
        ),
        y0,
        y1,
    };
    let preview = SampleRect {
        x0: pixel_index(
            mid + LINK_SEARCH_INSET_X_PX,
            "the preview strip's first column",
        ),
        x1: pixel_index(
            area_x + area_w - LINK_SEARCH_INSET_X_PX,
            "the preview strip's last column",
        ),
        y0,
        y1,
    };
    for (rect, what) in [(editor, "editor"), (preview, "preview")] {
        assert!(
            rect.x1 > rect.x0 && rect.y1 > rect.y0,
            "the {what} strip's derived band {rect:?} is empty, so its ink would read 0 and every \
             strip assertion would be vacuous. Re-derive it from CAGE_OUTPUT_*_EXPECTED, \
             OVERLAY_ORIGIN_*_EXPECTED and `statusbar_layout`."
        );
    }
    StripBands { editor, preview }
}

/// Reads `rect` of `capture` as a strip line: its dominant colour and its ink.
fn strip_ink(capture: &Capture, rect: SampleRect) -> StripInk {
    let mut counts: std::collections::BTreeMap<Rgb8, usize> = std::collections::BTreeMap::new();
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            *counts.entry(capture.pixel(x, y)).or_default() += 1;
        }
    }
    let background = counts
        .iter()
        .max_by_key(|(_, count)| **count)
        .map(|(colour, _)| *colour)
        .unwrap_or_else(|| panic!("the strip band {rect:?} holds no pixel"));
    let ink = counts
        .keys()
        .map(|&pixel| channel_distance(pixel, background))
        .max()
        .unwrap_or(0);
    StripInk { background, ink }
}

/// Asserts that `shot` shows the `active` pane's strip drawn active and the `inactive` pane's
/// drawn inactive: both carry [`PCA_INK_FLOOR`], and the inactive one's ink is at most
/// [`wolf_gnome::statusbar_layout::STATUSBAR_INACTIVE_ALPHA`] plus [`PCA_ALPHA_TOLERANCE`]
/// times the active one's.
///
/// The ratio rests on a premise about `statusbar_text`, which the alpha is read from rather
/// than retyped: an inactive line is the active colour blended toward the background by that
/// alpha, so a fully covered glyph pixel's distance from the background scales by it.
/// `finding` says what a failed ratio means at this point of the smoke.
fn assert_strip_states(
    smoke: &str,
    shot: &str,
    active: (&str, StripInk),
    inactive: (&str, StripInk),
    png: &Path,
    finding: &str,
) {
    let (active_name, active_ink) = active;
    let (inactive_name, inactive_ink) = inactive;
    eprintln!(
        "{smoke} readings: {shot}: {active_name} strip {active_ink:?}; {inactive_name} strip \
         {inactive_ink:?}"
    );
    for (name, reading) in [active, inactive] {
        assert!(
            reading.ink >= PCA_INK_FLOOR,
            "{smoke}: in {shot}, the {name} pane's strip band reads an ink of {} over its \
             background {:?}, under {PCA_INK_FLOOR}, so it holds no strip text and the strip \
             comparison would be vacuous. Either the band missed the primary line, so re-derive \
             it from OVERLAY_ORIGIN_Y_EXPECTED and `statusbar_layout`, or the pane drew no strip \
             at all. The {active_name} strip reads {} and the {inactive_name} strip {}. PNG kept \
             at {}.",
            reading.ink,
            reading.background,
            active_ink.ink,
            inactive_ink.ink,
            png.display()
        );
    }
    let alpha = wolf_gnome::statusbar_layout::STATUSBAR_INACTIVE_ALPHA;
    let ratio = f64::from(inactive_ink.ink) / f64::from(active_ink.ink);
    assert!(
        ratio <= alpha + PCA_ALPHA_TOLERANCE,
        "{smoke}: in {shot}, the {inactive_name} pane's strip ink is {} and the {active_name} \
         pane's {}, a ratio of {ratio:.3}, above STATUSBAR_INACTIVE_ALPHA {alpha} plus \
         {PCA_ALPHA_TOLERANCE}. A ratio near 1 means both strips are drawn in the same state; \
         a ratio above 1 means the {inactive_name} strip is the one drawn active. {finding} \
         PNG kept at {}.",
        inactive_ink.ink,
        active_ink.ink,
        png.display()
    );
}

/// Runs [`PCA_BODY`] with its click at `click`, in absolute output pixels, and asserts the
/// five assertions [`preview_page_click_activates_the_preview_under_cage`] tabulates. `pngs`
/// names captures A and B under the runtime directory.
fn assert_click_activates_the_preview(smoke: &str, click: (i64, i64), pngs: (&str, &str)) {
    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let body = kc_source_body();
    write_relaunch_fixtures(smoke, &cwd, &[(PCA_SOURCE_FILE, body.as_str())]);

    let cur_before = cwd.join(PCA_CUR_BEFORE_NAME);
    let cur_after = cwd.join(PCA_CUR_AFTER_NAME);
    let out_png_before = runtime_dir.join(pngs.0);
    let out_png = runtime_dir.join(pngs.1);
    for path in [&cur_before, &cur_after, &out_png_before, &out_png] {
        clear_evidence(path, smoke);
    }

    let (click_x, click_y) = click;
    let click_x_arg = click_x.to_string();
    let click_y_arg = click_y.to_string();

    let status = run_pointer_scenario(
        PCA_BODY,
        &cwd,
        &runtime_dir,
        &out_png,
        &[
            ("PCA_SOURCE_FILE", OsStr::new(PCA_SOURCE_FILE)),
            ("PCA_CUR_BEFORE", cur_before.as_os_str()),
            ("PCA_CUR_AFTER", cur_after.as_os_str()),
            ("PCA_CLICK_X", OsStr::new(&click_x_arg)),
            ("PCA_CLICK_Y", OsStr::new(&click_y_arg)),
            ("OUT_PNG_BEFORE", out_png_before.as_os_str()),
        ],
    );

    // --- Assertion 1 (precondition): the scenario ran; the point is on screen ---
    assert_pointer_scenario_succeeded(smoke, status, &cwd, &out_png);
    assert_png_present(smoke, &out_png_before);
    assert_png_present(smoke, &out_png);
    let extents = read_output_extents(&cwd, smoke);
    assert_inside_extents(smoke, "the click", (click_x, click_y), extents);

    // --- Assertion 2 (precondition): the editor was active when the click came ---
    let preview_name = format!("{PREVIEW_READBACK_PREFIX}{PCA_SOURCE_FILE}");
    let current_before = read_trimmed(&cur_before, smoke);
    assert_eq!(
        current_before, PCA_SOURCE_FILE,
        "{smoke}: before the click Neovim's current window shows {current_before:?}, not the \
         source {PCA_SOURCE_FILE:?}. {preview_name:?} means `:WolfPreviewInOtherPane` left \
         focus on the preview, so the click below would land in an already active pane and \
         prove nothing; any other name means the `:e` or the preview did not run as typed."
    );

    // --- Assertion 3 (precondition): capture A draws the editor strip active ----
    let bands = strip_bands();
    let capture_a = decode_capture(&out_png_before, smoke, "capture A");
    assert_strip_states(
        smoke,
        "capture A",
        ("editor", strip_ink(&capture_a, bands.editor)),
        ("preview", strip_ink(&capture_a, bands.preview)),
        &out_png_before,
        "Assertion 2 found the source current, so the strips do not follow the active pane \
         before any click, or the alpha premise in `assert_strip_states` is false: re-measure \
         it before reading assertion 5.",
    );

    // --- Assertion 4: the click moved Neovim to the preview ---------------------
    let current_after = read_trimmed(&cur_after, smoke);
    assert_eq!(
        current_after, preview_name,
        "{smoke}: after the click at ({click_x}, {click_y}) Neovim's current window shows \
         {current_after:?}, not the preview {preview_name:?}. The source's name means one of two \
         things: the press never reached the pane's focus path, as WebKit's own click gesture \
         took it and no capture-phase gesture on the web view ran `on_pane_clicked` first; or \
         `on_pane_clicked` sent core no `PaneOp::Focus`, a page click's only route to Neovim's \
         window. Any other name means the click focused some other window."
    );

    // --- Assertion 5: capture B draws the preview strip active -------------------
    let capture_b = decode_capture(&out_png, smoke, "capture B");
    assert_strip_states(
        smoke,
        "capture B",
        ("preview", strip_ink(&capture_b, bands.preview)),
        ("editor", strip_ink(&capture_b, bands.editor)),
        &out_png,
        "Assertion 4 found the preview current in Neovim, so the front-end's active pane did not \
         follow. The editor strip still active means core's pane model never made the preview \
         active; both strips inactive means `draw_pane` does not draw a preview's strip \
         active.",
    );
}

/// A primary click in a preview pane's page makes that pane the active one, as a click on its
/// strip does, and the click still reaches the page.
///
/// ## What it checks
///
/// With the editor pane active beside a preview of its file, one click on plain text in the
/// page. Neovim's current window must move to the preview's scratch buffer, and the strips'
/// raw pixels must swap: the editor's primary line drawn active and the preview's inactive
/// before the click, the other way round after it. OCR reads neither the weight nor the dim
/// of a strip, so the strips are read by [`strip_ink`] and compared by
/// [`assert_strip_states`]. That a click which activates a preview still reaches WebKit is
/// [`preview_link_click_repoints_the_pane_under_cage`]'s to show: its assertion 4 sees the
/// link followed, and its assertion 6 the preview made active by the same click.
///
/// ## Assertions
///
/// A precondition has no ID.
///
/// | # | assertion | kind | ID |
/// | --- | --- | --- | --- |
/// | 1 | `status.success()`, both captures present, and the click point inside the reported output | precondition | — |
/// | 2 | before the click, the current window is the source | precondition: the editor was active when the click came | — |
/// | 3 | capture A shows the editor strip active and the preview strip inactive | precondition | — |
/// | 4 | after the click, the current window is the preview | **discriminator** | C1a |
/// | 5 | capture B shows the preview strip active and the editor strip inactive | **discriminator** | C1b |
#[test]
fn preview_page_click_activates_the_preview_under_cage() {
    assert_click_activates_the_preview(
        "preview_page_click_activates_the_preview_under_cage",
        kc_click_point(),
        (
            "wolf_gnome_preview_page_click_before.png",
            "wolf_gnome_preview_page_click_after.png",
        ),
    );
}

/// The point [`preview_margin_click_activates_the_preview_under_cage`] clicks, in absolute
/// output pixels: centred across the preview (right) pane, `EDITOR_PADDING_PX / 2` below its
/// strip, in the top padding gutter and above any of the page's content.
fn margin_click_point() -> (i64, i64) {
    let layout = smoke_strip_layout(&cell_metrics_for_smoke());
    let (area_x, area_y, area_w, _) = preview_theme_pane_area();
    let padding = wolf_gnome::editor_inset::EDITOR_PADDING_PX;
    (
        pixel_target(area_x + area_w * 3.0 / 4.0, "the margin click's x"),
        pixel_target(
            area_y + layout.height + padding / 2.0,
            "the margin click's y",
        ),
    )
}

/// A primary click in a preview pane's top padding gutter makes that pane the active one, as
/// a click in its page does.
///
/// [`preview_page_click_activates_the_preview_under_cage`]'s scenario and assertions, with
/// the click at [`margin_click_point`]. Below the strip the gutter is the web view's, whose
/// root padding fills it, so the press takes the page's path to the pane's focus.
///
/// ## Assertions
///
/// | # | assertion | kind | ID |
/// | --- | --- | --- | --- |
/// | 1-3 | as in [`preview_page_click_activates_the_preview_under_cage`] | precondition | — |
/// | 4, 5 | after the click, the current window is the preview, and capture B draws its strip active | guard | G10a |
#[test]
fn preview_margin_click_activates_the_preview_under_cage() {
    assert_click_activates_the_preview(
        "preview_margin_click_activates_the_preview_under_cage",
        margin_click_point(),
        (
            "wolf_gnome_preview_margin_click_before.png",
            "wolf_gnome_preview_margin_click_after.png",
        ),
    );
}
