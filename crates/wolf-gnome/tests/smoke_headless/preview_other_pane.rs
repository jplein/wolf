//! Preview and Edit in Another Pane reusing the other pane, and Edit in Another Pane from a pane
//! that edits in place.

use super::edit_in_place_page::{EP_HEADING, EP_OCR_HEAD, EP_OCR_SOURCE, EP_SOURCE_LINE};
use super::pane_drag::DragModel;
use super::preview::PREVIEW_READBACK_PREFIX;
use super::preview_trust::pt_check;
use super::*;

// Other-pane reuse fixtures: two Markdown files per smoke, and window-handle readbacks.
// No name carries an `ASSERTED_OCR_TERMS` entry, though neither smoke OCRs anything.

/// Preview-reuse smoke: the file opened and previewed first. Its preview is the one
/// the second press must displace.
pub(crate) const OPR_FIRST_FILE: &str = "oprone.md";

/// Preview-reuse smoke: the file opened over the first in the editor pane, and
/// previewed by the second press.
pub(crate) const OPR_SECOND_FILE: &str = "oprtwo.md";

/// Preview-reuse smoke: the readback after the first press.
///
/// Under `XDG_RUNTIME_DIR` as [`NEWVIEW_WINS_BEFORE_NAME`] is. The smoke OCRs nothing, so
/// the name has no `RELAUNCH_FIXTURE_NAMES` row.
pub(crate) const OPR_WINS_1_NAME: &str = "wolf_gnome_opr_wins_1.txt";

/// Preview-reuse smoke: the readback after `:e` opens the second file.
pub(crate) const OPR_WINS_2_NAME: &str = "wolf_gnome_opr_wins_2.txt";

/// Preview-reuse smoke: the readback after the second press.
pub(crate) const OPR_WINS_3_NAME: &str = "wolf_gnome_opr_wins_3.txt";

/// Edit-reuse smoke: the file opened and previewed first, which stays in the editor pane
/// until Edit in Another Pane displaces it.
pub(crate) const OED_FIRST_FILE: &str = "oedone.md";

/// Edit-reuse smoke: the file the preview pane is repointed at, and whose source Edit in
/// Another Pane binds.
pub(crate) const OED_SECOND_FILE: &str = "oedtwo.md";

/// Edit-reuse smoke: the readback after the preview pane is repointed.
pub(crate) const OED_WINS_1_NAME: &str = "wolf_gnome_oed_wins_1.txt";

/// Edit-reuse smoke: the readback after Edit in Another Pane.
pub(crate) const OED_WINS_2_NAME: &str = "wolf_gnome_oed_wins_2.txt";

/// The shell function both other-pane scenarios share, prepended to each body.
///
/// `read_wins <file> <exit>` has the captive Neovim write two lines: every window of
/// the tabpage as `<handle>=<buffer tail>`, comma-joined in no particular order, then
/// the current window's handle. A missing file exits with `<exit>`.
///
/// Windows are named by HANDLE, not by Neovim's window order or a sorted buffer set,
/// because both scenarios' claims are about which existing window a press reused: a
/// sorted set of names cannot tell "the preview moved into the other window" from "it
/// stayed", and init.lua sets no `splitright`, so window order says nothing stable.
const OTHER_PANE_PRELUDE: &str = r#"
set -eu

# SETTLE is the settle between steps; see SCENARIO.
WAIT_INTERVAL=0.2
SETTLE=1.0
FILE_TRIES=100
# PREVIEW_SETTLE -- budgeted FROM THE CALL; PREVIEW_SCENARIO's doc comment carries the
# measurement. Spent after every preview open or repoint.
PREVIEW_SETTLE=2.0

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
    echo "wolf-gnome other-pane smoke: readback file $f never appeared (or stayed empty)." >&2
    return 1
}

# Every window as <handle>=<buffer tail>, then the current window's handle.
read_wins() {
    wtype -- ":call writefile([join(map(nvim_tabpage_list_wins(0), {_, win -> win . '=' . fnamemodify(bufname(winbufnr(win)), ':t')}), ','), string(win_getid())], '$1')"
    wtype -k Return
    wait_file "$1" || exit "$2"
}

"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome other-pane smoke"
"#;

/// Body of [`preview_in_another_pane_reuses_the_other_pane_under_cage`], appended to
/// [`OTHER_PANE_PRELUDE`]: open the first file, preview it in another pane, open the
/// second file over the first, and preview again, reading the windows back after each.
///
/// Every press is the `:WolfPreviewInOtherPane` Ex command, which reaches
/// `shell::perform` through the command drain as the palette row does, with no palette
/// and no command MRU in between.
///
/// ## Exit codes
///
/// * `11` — the app died before it was ready for input (the shared convention).
/// * `14`, `15`, `16` — readback 1, 2 or 3 never appeared, so the leg before it lost the
///   keyboard.
const OPR_BODY: &str = r#"
# --- Step 1: the first file, and its preview in another pane -------------------
wtype -- ":e $OPR_FIRST_FILE"
wtype -k Return
sleep "$SETTLE"
wtype -- ":WolfPreviewInOtherPane"
wtype -k Return
sleep "$PREVIEW_SETTLE"
read_wins "$OPR_WINS_1" 14

# --- Step 2: the second file over the first, in the editor pane ----------------
# Core's other-pane preview leaves focus on the source, so this :e lands in the editor.
wtype -- ":e $OPR_SECOND_FILE"
wtype -k Return
sleep "$SETTLE"
read_wins "$OPR_WINS_2" 15

# --- Step 3: preview again, with the other pane already on screen -------------
wtype -- ":WolfPreviewInOtherPane"
wtype -k Return
sleep "$PREVIEW_SETTLE"
read_wins "$OPR_WINS_3" 16

# Best-effort teardown: the app may already be gone.
set +e
kill "$app_pid" 2>/dev/null
wait "$app_pid" 2>/dev/null
exit 0
"#;

/// Body of [`edit_in_another_pane_reuses_the_other_pane_under_cage`], appended to
/// [`OTHER_PANE_PRELUDE`]: open the first file, preview it in another pane, move into
/// the preview, repoint it at the second file, then Edit in Another Pane from it.
///
/// ## Why the preview is repointed through `wolf_preview_file`
///
/// The user's scenario repoints the preview from the file tree or a picker. Every
/// front-end route that does so ends in core's `preview_file`, which runs this Lua
/// helper on the preview's window; driving a search result or a link click instead
/// would add a page and a pointer to a claim about the shell's choice of target, which
/// depends on the tree and the active pane alone.
///
/// ## Exit codes
///
/// * `11` — the app died before it was ready for input (the shared convention).
/// * `14`, `15` — readback 1 or 2 never appeared, so the leg before it lost the keyboard.
const OED_BODY: &str = r#"
# --- Step 1: the first file, and its preview in another pane -------------------
wtype -- ":e $OED_FIRST_FILE"
wtype -k Return
sleep "$SETTLE"
wtype -- ":WolfPreviewInOtherPane"
wtype -k Return
sleep "$PREVIEW_SETTLE"

# --- Step 2: into the preview, through the front-end's focus resolution --------
# Ctrl+W without Shift is no Wolf chord, so it reaches Neovim as <C-w>.
wtype -M ctrl -k w -m ctrl
wtype -k l
sleep "$SETTLE"

# --- Step 3: repoint the preview at the second file -----------------------------
wtype -- ":lua wolf_preview_file(0, vim.fn.fnamemodify('$OED_SECOND_FILE', ':p'))"
wtype -k Return
sleep "$PREVIEW_SETTLE"
read_wins "$OED_WINS_1" 14

# --- Step 4: Edit in Another Pane, from the preview -----------------------------
wtype -- ":WolfEditInOtherPane"
wtype -k Return
sleep "$SETTLE"
read_wins "$OED_WINS_2" 15

# Best-effort teardown: the app may already be gone.
set +e
kill "$app_pid" 2>/dev/null
wait "$app_pid" 2>/dev/null
exit 0
"#;

/// One [`OTHER_PANE_PRELUDE`] readback: every window as `(handle, buffer tail)`, sorted
/// by handle, and the current window's handle.
#[derive(Debug, PartialEq, Eq)]
struct WinReadback {
    wins: Vec<(i64, String)>,
    current: i64,
}

impl WinReadback {
    /// The buffer tail window `handle` shows, if it is among the windows.
    fn shows(&self, handle: i64) -> Option<&str> {
        self.wins
            .iter()
            .find(|(h, _)| *h == handle)
            .map(|(_, name)| name.as_str())
    }

    /// The handle of the one window showing `name`; `None` for none or several.
    fn showing(&self, name: &str) -> Option<i64> {
        let mut found = self.wins.iter().filter(|(_, n)| n == name);
        match (found.next(), found.next()) {
            (Some((h, _)), None) => Some(*h),
            _ => None,
        }
    }
}

/// The readback [`WinReadback`] a test expects: `wins` sorted by handle, as the parser
/// sorts them.
fn win_readback(wins: &[(i64, &str)], current: i64) -> WinReadback {
    let mut wins: Vec<(i64, String)> = wins.iter().map(|(h, n)| (*h, (*n).to_string())).collect();
    wins.sort();
    WinReadback { wins, current }
}

/// Parses a `read_wins` readback (see [`OTHER_PANE_PRELUDE`]), panicking with the raw
/// contents when it is not two lines of the written shape.
fn read_window_handles(path: &Path, smoke: &str) -> WinReadback {
    fn malformed(path: &Path, raw: &str, smoke: &str, why: &str) -> ! {
        panic!(
            "{smoke}: the window-handle readback {} is malformed: {why}. Raw contents were \
             {raw:?}. It must be two lines, `<handle>=<tail>` entries comma-joined and then the \
             current window's handle; anything else means the typed `writefile` did not run as \
             written, so suspect a keystroke that landed in a buffer instead of the cmdline.",
            path.display()
        )
    }
    let raw = read_readback(path, smoke);
    let lines: Vec<&str> = raw.lines().collect();
    let [list, current] = lines.as_slice() else {
        malformed(path, &raw, smoke, "not exactly two lines")
    };
    let mut wins = Vec::new();
    for entry in list.split(',') {
        let Some((handle, name)) = entry.split_once('=') else {
            malformed(path, &raw, smoke, "an entry carries no `=`")
        };
        let Ok(handle) = handle.trim().parse::<i64>() else {
            malformed(path, &raw, smoke, "a window handle is not an integer")
        };
        if name.trim().is_empty() {
            malformed(path, &raw, smoke, "a window shows an unnamed buffer");
        }
        wins.push((handle, name.trim().to_string()));
    }
    wins.sort();
    let Ok(current) = current.trim().parse::<i64>() else {
        malformed(
            path,
            &raw,
            smoke,
            "the current window's handle is not an integer",
        )
    };
    WinReadback { wins, current }
}

/// The Preview in Another Pane command REUSES the other pane: with the editor and a
/// preview side by side, previewing a second file puts its preview into the existing
/// preview pane, the window keeps two panes, and focus stays on the source.
///
/// This is the user's first scenario, end to end through the GTK shell's choice of
/// target window: `WolfCore::other_pane_window` answers the preview pane's window, the shell
/// passes it, and core binds into it rather than splitting.
///
/// ## Assertions, classified
///
/// `E` and `P` are the editor and preview windows' handles, read off readback 1 by the
/// buffer each shows.
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | `status.success()` | precondition — every readback was written |
/// | 2 | readback 1 is two windows, `E` showing the first file and `P` its preview, `E` current | precondition — a press from one pane still splits, and leaves focus on the source |
/// | 3 | readback 2 is `E` showing the second file and `P` still the first preview, `E` current | precondition — the `:e` landed in the editor pane and the layout did not move |
/// | 4 | readback 3 is exactly `{E, P}`, `E` showing the second file and `P` its preview | **discriminator** — the second press reused the other pane |
/// | 5 | readback 3's current window is `E` | end state — focus stays on the source; core's Lua sets it, and `crates/wolf-ffi/tests/other_pane.rs` pins that |
#[test]
fn preview_in_another_pane_reuses_the_other_pane_under_cage() {
    const SMOKE: &str = "preview_in_another_pane_reuses_the_other_pane_under_cage";

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");

    let cwd = make_temp_cwd();
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[
            (OPR_FIRST_FILE, "# Other Pane First"),
            (OPR_SECOND_FILE, "# Other Pane Second"),
        ],
    );

    let wins_1 = runtime_dir.join(OPR_WINS_1_NAME);
    let wins_2 = runtime_dir.join(OPR_WINS_2_NAME);
    let wins_3 = runtime_dir.join(OPR_WINS_3_NAME);
    for path in [&wins_1, &wins_2, &wins_3] {
        clear_evidence(path, SMOKE);
    }

    let scenario = format!("{OTHER_PANE_PRELUDE}{OPR_BODY}");
    let status = cage_command(&scenario, &cwd, &runtime_dir)
        .env("WOLF_BIN", bin)
        .env("OPR_FIRST_FILE", OPR_FIRST_FILE)
        .env("OPR_SECOND_FILE", OPR_SECOND_FILE)
        .env("OPR_WINS_1", &wins_1)
        .env("OPR_WINS_2", &wins_2)
        .env("OPR_WINS_3", &wins_3)
        .status()
        .expect("failed to spawn `cage` for the headless preview-reuse scenario");

    // --- Assertion 1 (precondition): the scenario ran to completion -----------
    assert!(
        status.success(),
        "{SMOKE}: the cage preview-reuse scenario exited unsuccessfully ({status}). Exit 11: the \
         app died before it was ready for input; exit 40: it never became ready. Exit 14, 15 or \
         16: readback 1, 2 or 3 never appeared ({}, {}, {}), so the step before it lost the \
         keyboard or the app died there. Any other status is `wtype` failing under `set -eu`.",
        wins_1.display(),
        wins_2.display(),
        wins_3.display()
    );

    let first_preview = format!("{PREVIEW_READBACK_PREFIX}{OPR_FIRST_FILE}");
    let second_preview = format!("{PREVIEW_READBACK_PREFIX}{OPR_SECOND_FILE}");

    // --- Assertion 2 (precondition): a one-pane press split, focus on the source --
    let r1 = read_window_handles(&wins_1, SMOKE);
    let (editor, preview) = match (r1.showing(OPR_FIRST_FILE), r1.showing(&first_preview)) {
        (Some(editor), Some(preview)) if r1.wins.len() == 2 => (editor, preview),
        _ => panic!(
            "{SMOKE}: after the first `:WolfPreviewInOtherPane` from a one-pane window the \
             captive Neovim's windows are {r1:?}, not two windows showing {OPR_FIRST_FILE:?} and \
             {first_preview:?}. ONE window showing the file means no preview opened: the Ex \
             command never reached the shell, or the shell issued nothing because it found no \
             tree leaf active. ONE window showing the preview means the in-place Preview ran. \
             This is the single-pane case, which must still ask core to split."
        ),
    };
    assert_eq!(
        r1.current, editor,
        "{SMOKE}: after the first press the current window is {}, not the editor {editor} \
         ({r1:?}). Core's other-pane preview hands focus back to the source; the preview's \
         window {preview} current means it no longer does, and the `:e` of step 2 would \
         replace the preview instead of the file.",
        r1.current
    );

    // --- Assertion 3 (precondition): the second file opened in the editor pane ----
    let r2 = read_window_handles(&wins_2, SMOKE);
    let want_2 = win_readback(
        &[(editor, OPR_SECOND_FILE), (preview, first_preview.as_str())],
        editor,
    );
    assert_eq!(
        r2, want_2,
        "{SMOKE}: after `:e {OPR_SECOND_FILE}` the windows are {r2:?}, not {want_2:?} (editor \
         {editor}, preview {preview}). The `:e` must replace the first file in the editor pane \
         and leave the preview and the layout alone, or the second press below starts from the \
         wrong state. The preview window showing {OPR_SECOND_FILE:?} means focus was on the \
         preview; different handles mean a window was closed or opened."
    );

    // --- Assertion 4: the second press reused the preview pane --------------------
    let r3 = read_window_handles(&wins_3, SMOKE);
    let verdict = if r3.wins.len() == 3 {
        "THREE windows: the shell asked core to split (a target of 0) although a pane was \
         already beside the editor — the always-split behaviour this smoke exists to refuse"
    } else if r3 == r2 {
        "the windows are unchanged: the press did nothing, so the shell resolved no target and \
         issued no RPC, or the Ex command never reached it"
    } else if r3.shows(editor) == Some(second_preview.as_str()) {
        "the preview landed in the EDITOR's window: the in-place Preview ran, or the shell \
         passed the editor's own window as the target"
    } else {
        "an unexpected window set"
    };
    let want_3 = win_readback(
        &[
            (editor, OPR_SECOND_FILE),
            (preview, second_preview.as_str()),
        ],
        r3.current,
    );
    assert_eq!(
        r3.wins, want_3.wins,
        "{SMOKE}: after the second `:WolfPreviewInOtherPane` the windows are {r3:?}, not the \
         editor {editor} showing {OPR_SECOND_FILE:?} and the existing preview window {preview} \
         showing {second_preview:?}: {verdict}. Readback 2 was {r2:?}."
    );

    // --- Assertion 5 (end state): focus stayed on the source ----------------------
    assert_eq!(
        r3.current, editor,
        "{SMOKE}: after the second press the current window is {}, not the editor {editor} \
         ({r3:?}). Preview in Another Pane leaves the source focused; {preview} current means \
         focus followed the preview into the reused pane.",
        r3.current
    );
}

/// The Edit in Another Pane command REUSES the other pane: with the editor beside a
/// preview of a different file, Edit from the preview puts that file's source into the
/// existing editor pane, the window keeps two panes, and focus moves to the editor.
///
/// This is the user's second scenario, end to end through the GTK shell's choice of
/// target window: from the right-hand preview `WolfCore::other_pane_window` answers the
/// editor's window on its left, the shell passes it, and core binds the source there.
///
/// ## Assertions, classified
///
/// `E` and `P` are the editor and preview windows' handles, read off readback 1 by the
/// buffer each shows.
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | `status.success()` | precondition — both readbacks were written |
/// | 2 | readback 1 is two windows, `E` showing the first file and `P` the second file's preview, `P` current | precondition — the preview was repointed and is the active pane |
/// | 3 | readback 2 is exactly `{E, P}`, `E` showing the second file and `P` still its preview | **discriminator** — Edit reused the editor pane |
/// | 4 | readback 2's current window is `E` | end state — focus moves to the pane that received the source; core's Lua sets it, and `crates/wolf-ffi/tests/other_pane.rs` pins that |
#[test]
fn edit_in_another_pane_reuses_the_other_pane_under_cage() {
    const SMOKE: &str = "edit_in_another_pane_reuses_the_other_pane_under_cage";

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");

    let cwd = make_temp_cwd();
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[
            (OED_FIRST_FILE, "# Edit Pane First"),
            (OED_SECOND_FILE, "# Edit Pane Second"),
        ],
    );

    let wins_1 = runtime_dir.join(OED_WINS_1_NAME);
    let wins_2 = runtime_dir.join(OED_WINS_2_NAME);
    for path in [&wins_1, &wins_2] {
        clear_evidence(path, SMOKE);
    }

    let scenario = format!("{OTHER_PANE_PRELUDE}{OED_BODY}");
    let status = cage_command(&scenario, &cwd, &runtime_dir)
        .env("WOLF_BIN", bin)
        .env("OED_FIRST_FILE", OED_FIRST_FILE)
        .env("OED_SECOND_FILE", OED_SECOND_FILE)
        .env("OED_WINS_1", &wins_1)
        .env("OED_WINS_2", &wins_2)
        .status()
        .expect("failed to spawn `cage` for the headless edit-reuse scenario");

    // --- Assertion 1 (precondition): the scenario ran to completion -----------
    assert!(
        status.success(),
        "{SMOKE}: the cage edit-reuse scenario exited unsuccessfully ({status}). Exit 11: the \
         app died before it was ready for input; exit 40: it never became ready. Exit 14 or 15: \
         readback 1 or 2 never appeared ({}, {}), so the step before it lost the keyboard or the \
         app died there. Any other status is `wtype` failing under `set -eu`.",
        wins_1.display(),
        wins_2.display()
    );

    let second_preview = format!("{PREVIEW_READBACK_PREFIX}{OED_SECOND_FILE}");

    // --- Assertion 2 (precondition): the repointed preview is the active pane -----
    let r1 = read_window_handles(&wins_1, SMOKE);
    let (editor, preview) = match (r1.showing(OED_FIRST_FILE), r1.showing(&second_preview)) {
        (Some(editor), Some(preview)) if r1.wins.len() == 2 && r1.current == preview => {
            (editor, preview)
        }
        _ => panic!(
            "{SMOKE}: before Edit in Another Pane the captive Neovim's windows are {r1:?}, not \
             two windows, one showing {OED_FIRST_FILE:?} and the CURRENT one showing \
             {second_preview:?}. A preview of {OED_FIRST_FILE:?} instead means \
             `wolf_preview_file` did not repoint it — check the helper's Markdown gate. The \
             editor current means `<C-w>l` never moved focus into the preview, so the Edit below \
             would find no preview active. One window means the first preview never opened."
        ),
    };

    // --- Assertion 3: the source went into the existing editor pane --
    let r2 = read_window_handles(&wins_2, SMOKE);
    let verdict = if r2.wins.len() == 3 {
        "THREE windows: the shell asked core to split (a target of 0) although the editor pane \
         was beside the preview — the always-split behaviour this smoke exists to refuse"
    } else if r2 == r1 {
        "the windows are unchanged: the press did nothing, so the shell resolved no target and \
         issued no RPC, `edit_press` refused the preview, or the Ex command never reached it"
    } else if r2.shows(preview) == Some(OED_SECOND_FILE) {
        "the source replaced the PREVIEW: the in-place Edit Source ran, or the shell passed the \
         preview's own window as the target"
    } else {
        "an unexpected window set"
    };
    let want_2 = win_readback(
        &[
            (editor, OED_SECOND_FILE),
            (preview, second_preview.as_str()),
        ],
        r2.current,
    );
    assert_eq!(
        r2.wins, want_2.wins,
        "{SMOKE}: after `:WolfEditInOtherPane` the windows are {r2:?}, not the existing editor \
         window {editor} showing {OED_SECOND_FILE:?} and the preview window {preview} still \
         showing {second_preview:?}: {verdict}. Readback 1 was {r1:?}."
    );

    // --- Assertion 4 (end state): focus moved to the pane that received the source --
    assert_eq!(
        r2.current, editor,
        "{SMOKE}: after Edit in Another Pane the current window is {}, not the editor {editor} \
         that received the source ({r2:?}). Edit in Another Pane moves focus to that pane; the \
         preview {preview} current means focus stayed where the command was fired.",
        r2.current
    );
}

// --- Edit in Another Pane from a pane in place ----------------------------------------------

/// The in-place smoke's Markdown file. Its name carries no asserted term.
const OIP_FILE: &str = "oipdoc.md";

/// The paragraph under the in-place smoke's comment, for page density. It spells no asserted
/// term.
const OIP_PARAGRAPH: &str = "A paragraph the other pane keeps.";

/// The in-place smoke: the readback after Edit in Place.
const OIP_WINS_1_NAME: &str = "wolf_gnome_oip_wins_1.txt";

/// The in-place smoke: the readback after Edit in Another Pane.
const OIP_WINS_2_NAME: &str = "wolf_gnome_oip_wins_2.txt";

/// The in-place smoke's settle after Edit in Place and after Edit in Another Pane, each of which
/// brings a page: `edit_in_place_page`'s cold page budget, measured here as the smoke's doc says.
const OIP_PAGE_SETTLE: &str = "3.0";

/// How far inside each half's edges a band starts and stops: past the halves' boundary and the
/// pane area's left edge, and short of the root padding, `editor_inset::EDITOR_PADDING_PX`, where
/// each pane's text begins.
const OIP_HALF_CLEARANCE_PX: f64 = 2.0;

/// The body of [`OIP_FILE`]: [`EP_HEADING`], which the page and the grid both draw, and
/// [`EP_SOURCE_LINE`] in an HTML comment, which the grid draws and the page does not.
fn oip_body() -> String {
    format!("{EP_HEADING}\n\n<!--\n{EP_SOURCE_LINE}\n-->\n\n{OIP_PARAGRAPH}")
}

/// Body of [`edit_in_another_pane_from_a_pane_in_place_splits_under_cage`], appended to
/// [`OTHER_PANE_PRELUDE`]: open [`OIP_FILE`], park the cursor on a new last line, turn the lone
/// pane in place, then run Edit in Another Pane from it, reading the windows back after each and
/// capturing the screen at the end.
///
/// The cursor's line is out of the heading's unit and the comment's, so the page renders both.
///
/// ## Exit codes
///
/// * `11` — the app died before it was ready for input (the shared convention).
/// * `14`, `15` — readback 1 or 2 never appeared, so the leg before it lost the keyboard.
const OIP_BODY: &str = r#"
# --- Step 1: the file, the cursor off its units, and the pane in place ---------
wtype -- ":e $OIP_FILE"
wtype -k Return
sleep "$SETTLE"
wtype -- G
wtype -- o
wtype -k Escape
sleep "$SETTLE"
wtype -- ":WolfEditInPlace"
wtype -k Return
sleep "$OIP_PAGE_SETTLE"
read_wins "$OIP_WINS_1" 14

# --- Step 2: Edit in Another Pane, from the pane in place ----------------------
wtype -- ":WolfEditInOtherPane"
wtype -k Return
sleep "$OIP_PAGE_SETTLE"
read_wins "$OIP_WINS_2" 15
grim "$OIP_PNG"

# Best-effort teardown: the app may already be gone.
set +e
kill "$app_pid" 2>/dev/null
wait "$app_pid" 2>/dev/null
exit 0
"#;

/// The left or the right half of a two-pane split, below its strip: from
/// [`OIP_HALF_CLEARANCE_PX`] inside the half's edges, and inside the output's right edge by
/// [`BAND_X_INSET_PX`] for the right half, down to [`BAND_BOTTOM_CLEARANCE_PX`] above the output's
/// bottom edge. The strip, which names the file, lies above it.
fn oip_half_band(right: bool) -> SampleRect {
    let model = DragModel::at_launch();
    let output_w = exact_f64(CAGE_OUTPUT_W_EXPECTED, "CAGE_OUTPUT_W_EXPECTED");
    let output_h = exact_f64(CAGE_OUTPUT_H_EXPECTED, "CAGE_OUTPUT_H_EXPECTED");
    let what = "a half of the in-place smoke's split";
    let (x0, x1) = if right {
        (
            model.mid_x + OIP_HALF_CLEARANCE_PX,
            output_w - BAND_X_INSET_PX,
        )
    } else {
        (
            model.x0 + OIP_HALF_CLEARANCE_PX,
            model.mid_x - OIP_HALF_CLEARANCE_PX,
        )
    };
    SampleRect {
        x0: pixel_index(x0, what),
        x1: pixel_index(x1, what),
        y0: pixel_index(model.y0 + model.strip_h + OIP_HALF_CLEARANCE_PX, what),
        y1: pixel_index(output_h - BAND_BOTTOM_CLEARANCE_PX, what),
    }
}

/// **Edit in Another Pane from a lone pane that edits in place splits it: the pane it ran from
/// shows the plain grid on the left, focused, and the pane on its right shows the page.**
///
/// ## The scenario
///
/// One launch in a lone pane. [`OIP_BODY`] opens [`OIP_FILE`], turns the pane in place with
/// `:WolfEditInPlace`, then runs `:WolfEditInOtherPane`, which reaches `shell::perform` through
/// the command drain and passes the shell's own gate. The capture is cropped to each half below
/// its strip: [`EP_SOURCE_LINE`], which only the grid draws, tells the grid from the page.
///
/// ## Assertions
///
/// Preconditions panic first. The other assertions are each evaluated and collected, and the test
/// fails at the end listing every failed one by its ID.
///
/// `W` is the window readback 1 names.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran, both readbacks and the capture exist | precondition |
/// | — | readback 1 is the one window `W`, showing [`OIP_FILE`] | precondition |
/// | OIP1 | readback 2 is two windows, both showing [`OIP_FILE`], `W` current | discriminator |
/// | OIP2 | the left half reads [`EP_OCR_SOURCE`] | discriminator |
/// | OIP3 | the right half reads [`EP_OCR_HEAD`] and not [`EP_OCR_SOURCE`] | discriminator |
///
/// ## Premises
///
/// - OCR reads [`EP_OCR_SOURCE`] in a half's grid and [`EP_OCR_HEAD`] in a half's page, which
///   renders the comment as nothing, at these bands and [`OIP_PAGE_SETTLE`]. Measured on a
///   mirrored layout of this scenario, in which a typed `:vsplit`, whose new pane on the right
///   inherits the mode, and `:WolfEdit` take the command's place: the left half, in place, read
///   [`EP_OCR_HEAD`] and not [`EP_OCR_SOURCE`], and the right half, plain, read both.
#[test]
fn edit_in_another_pane_from_a_pane_in_place_splits_under_cage() {
    const SMOKE: &str = "edit_in_another_pane_from_a_pane_in_place_splits_under_cage";

    let body = oip_body();
    let rest = body.replace(EP_HEADING, "").replace(EP_SOURCE_LINE, "");
    for term in [EP_OCR_HEAD, EP_OCR_SOURCE] {
        assert!(
            !rest.to_lowercase().contains(term) && !OIP_FILE.contains(term),
            "{SMOKE}: premise: {OIP_FILE} or its body but the heading and the comment spells \
             {term:?}, so it would draw the term itself. Reword the fixture."
        );
    }

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");

    let cwd = make_temp_cwd();
    write_relaunch_fixtures(SMOKE, &cwd, &[(OIP_FILE, body.as_str())]);

    let wins_1 = runtime_dir.join(OIP_WINS_1_NAME);
    let wins_2 = runtime_dir.join(OIP_WINS_2_NAME);
    let png = runtime_dir.join("wolf_gnome_oip_split.png");
    let (left_png, right_png) = (
        runtime_dir.join("wolf_gnome_oip_left.png"),
        runtime_dir.join("wolf_gnome_oip_right.png"),
    );
    for path in [&wins_1, &wins_2, &png, &left_png, &right_png] {
        clear_evidence(path, SMOKE);
    }

    let scenario = format!("{OTHER_PANE_PRELUDE}{OIP_BODY}");
    let status = cage_command(&scenario, &cwd, &runtime_dir)
        .env("WOLF_BIN", bin)
        .env("OIP_FILE", OIP_FILE)
        .env("OIP_PAGE_SETTLE", OIP_PAGE_SETTLE)
        .env("OIP_WINS_1", &wins_1)
        .env("OIP_WINS_2", &wins_2)
        .env("OIP_PNG", &png)
        .status()
        .expect("failed to spawn `cage` for the headless edit-in-place other-pane scenario");

    // --- Preconditions ----------------------------------------------------------------
    assert!(
        status.success(),
        "{SMOKE}: the cage scenario exited unsuccessfully ({status}). Exit 11: the app died before \
         it was ready for input; exit 40: it never became ready. Exit 14 or 15: readback 1 or 2 \
         never appeared ({}, {}), so the step before it lost the keyboard or the app died there. \
         Any other status is `wtype` or `grim` failing under `set -eu`.",
        wins_1.display(),
        wins_2.display()
    );
    let r1 = read_window_handles(&wins_1, SMOKE);
    let Some(w) = r1.showing(OIP_FILE).filter(|_| r1.wins.len() == 1) else {
        panic!(
            "{SMOKE}: after `:WolfEditInPlace` the captive Neovim's windows are {r1:?}, not the \
             one window showing {OIP_FILE:?}, so the command below would not run from a lone pane \
             on the file"
        )
    };
    let r2 = read_window_handles(&wins_2, SMOKE);
    let left = ocr_band_to_lowercase(&png, oip_half_band(false), &left_png, SMOKE);
    let right = ocr_band_to_lowercase(&png, oip_half_band(true), &right_png, SMOKE);
    eprintln!("{SMOKE} readings: readback 2 {r2:?}; the left half reads {left:?}");
    eprintln!("{SMOKE} readings: the right half reads {right:?}");

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    let split = r2.wins.len() == 2 && r2.wins.iter().all(|(_, name)| name == OIP_FILE);
    pt_check(&mut failures, "OIP1", split && r2.current == w, || {
        format!(
            "after `:WolfEditInOtherPane` the windows are {r2:?}, not two windows showing \
             {OIP_FILE:?} with {w}, the window it ran from, current. Readback 1 unchanged means \
             the command was refused from the pane in place; the new window current means focus \
             did not stay with the pane that edits."
        )
    });
    pt_check(&mut failures, "OIP2", left.contains(EP_OCR_SOURCE), || {
        format!(
            "the left half must read {EP_OCR_SOURCE:?}, which only the grid draws; it reads \
             {left:?}. Crop kept at {}.",
            left_png.display()
        )
    });
    pt_check(
        &mut failures,
        "OIP3",
        right.contains(EP_OCR_HEAD) && !right.contains(EP_OCR_SOURCE),
        || {
            format!(
                "the right half must read {EP_OCR_HEAD:?} and not {EP_OCR_SOURCE:?}, the page; it \
                 reads {right:?}. {EP_OCR_SOURCE:?} present means a grid is on screen there. \
                 Crop kept at {}.",
                right_png.display()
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
