//! The Close Tab smokes: whether `on_close_page` passes the page's own confirmation, liveness
//! and ask, seen end to end.
//!
//! [`close_tab_asks_the_tabs_neovim_under_cage`]: a tab's close, from its close button or the
//! palette's Close Tab, asks the tab's own Neovim first, refuses while the tab has unsaved
//! changes, and closes it once they are written; Close Tab on the last tab closes the window,
//! and with it the app. Its launch restores one planted window of two tabs, and it pins
//! `gtk-titlebar-style: native`, because its clicks are on the tab bar's own row.
//!
//! [`close_tab_with_no_answer_on_the_last_tab_closes_the_window_under_cage`]: Close Tab on a
//! modified last tab whose Neovim gives no answer closes the window, because the last page's
//! close confirms its tab and the window's check does not ask it again, and the unchecked close
//! kills that Neovim, so the tab's swap file survives. Its launch restores one planted window of
//! one tab, and it clicks nothing.
//!
//! [`a_drained_close_tab_closes_the_tab_that_queued_it_under_cage`]: a background tab's queued
//! New Tab and Close Tab, drained in one batch when the tab is selected, close that tab and not
//! the new one its New Tab selected. Its launch restores the two-tab window of the first smoke.
//!
//! Each launch's tabs are on files of the project. Every observable is a count of the app's live
//! Neovims, a readback a Neovim writes about itself, the app's exit, or whether a file a readback
//! names exists. Nothing is OCRed, so no fixture name can satisfy an assertion. The pointer
//! helper's files and every readback live under the runtime dir, never in the project the tabs
//! are rooted at.

use super::extras::{plant_window_state, planted_window, tab_bar_y, two_tab_x, EXTRAS_HELPERS};
use super::open_folder::canonical;
use super::recovery::with_nvim_pid_helper;
use super::*;
use wolf_core::app_state::{Tab, TabContent};

/// Tab 1's file, selected at launch. Its name is what tab 1's readbacks must report.
const CT_FILE_A: &str = "ctosprey.md";

/// Tab 2's file, the tab every refusal is made in. Its name is what tab 2's readbacks report.
const CT_FILE_B: &str = "ctwren.md";

/// The no-answer smoke's one tab's file. Its name is what the setup readback must report.
const CTN_FILE: &str = "ctgrebe.md";

/// The palette query that selects Close Tab; [`assert_close_tab_query_selects_close_tab`]
/// checks that it ranks Close Tab first.
const CT_QUERY: &str = "close tab";

/// How far left of the output's right edge the second tab's close button has its centre.
///
/// The second of two tabs ends at the bar's right edge, inside the bar's 1 px side padding.
/// The close button is the tab's last child, 24 px wide inside the tab's 4 px padding, so its
/// centre is 1 + 4 + 12 px in. Read from libadwaita 1.9.3's `tabbar .box`, `tabbar tab` and
/// `tabbar tab button.image-button` rules, in the flake's `libadwaita-1.so` stylesheet
/// resource `/org/gnome/Adwaita/styles/gtk.css`.
const CT_CLOSE_BUTTON_INSET_PX: f64 = 17.0;

/// What each of the exit codes in [`CT_EXITS`] means, for the failure message.
const CT_CODES: &str = "Exit 180: the launch did not restore exactly two Neovims, so the planted \
     window was not restored as two tabs.\n\
     Exit 181: setup: after the click on tab 2's entry and `o`, tab 2's readback is missing or \
     is not `1` and tab 2's file, so the click did not select tab 2 or the edit did not modify it.\n\
     Exit 182: setup: after the click on tab 1's entry, the readback is missing or does not name \
     tab 1's file, so keys do not reach tab 1.\n\
     Exit 183: leg A: the click on modified tab 2's close button did not leave two Neovims, so \
     the close-page veto closed the page without asking its Neovim.\n\
     Exit 184: leg A: the readback typed after the click is missing or does not name tab 2's \
     file. Either the ask did not select the background page first, so its refusal shows in a \
     tab nobody sees, or the click hit neither tab 2's entry nor its close button.\n\
     Exit 185: leg A: tab 2's `:messages` holds no E37, so the page was neither closed nor \
     refused by its Neovim: the click landed on the tab's entry rather than its close button. \
     Fix CT_CLOSE_BUTTON_INSET_PX, not the code.\n\
     Exit 186: leg B: Close Tab from the palette did not leave two Neovims, or the readback \
     after it does not name tab 2's file, so the palette's Close Tab closed the modified tab \
     without asking.\n\
     Exit 187: leg B: tab 2's `:messages`, cleared before the palette, holds no fresh E37, so \
     the palette's Close Tab never asked tab 2's Neovim.\n\
     Exit 188: leg C: after `:w` and Close Tab from the palette, the app did not keep one \
     Neovim, died, or keys no longer reach tab 1's file: the drained close_tab asked \
     again instead of closing, or closed the wrong tab.\n\
     Exit 189: leg D: Close Tab on the last tab did not end the app within the wait, or the \
     app exited non-zero; the cage log says which.";

/// What each of the exit codes in [`CTN_EXITS`] means, for the failure message.
const CTN_CODES: &str = "Exit 220: the launch did not restore exactly one Neovim, so the planted \
     window was not restored as one tab.\n\
     Exit 221: setup: the readback is missing or is not `1`, the tab's file and `string`. Keys \
     do not reach the tab, `o` did not modify it, or the redefinition of `_G.wolf_close_tab` \
     did not hold, so the tab would answer with a boolean. Fix the smoke, not the code.\n\
     Exit 222: Close Tab on the modified last tab, whose `wolf_close_tab` answers no boolean, \
     left the app alive. The window's check asked the tab again and refused, showing E37, so \
     `on_close_page`'s `CloseWindow` arm no longer confirms its tab, or `close_page_now` kept a \
     `NoAnswer` page.\n\
     Exit 223: the app exited non-zero after Close Tab on the last tab; the cage log says why.";

/// What the exit code in [`CTN_SWAP_EXITS`] means, for the failure message.
const CTN_SWAP_CODES: &str = "Exit 231: setup: the swap readback is missing or empty, so the \
     modified tab has no swap file and CW23 has nothing to look for. A deep TMPDIR puts the file \
     past SWAP_NAME_MAX, where Wolf gives it none. Fix the smoke, not the code.";

/// Shell helpers that read a Neovim's state back through files, for [`CLOSE_TAB_BODY`] and
/// `close_pane::CLOSE_PANE_BODY`. They call `nvim_ex` and `wait_file`, so they follow
/// [`EXTRAS_HELPERS`].
///
/// Every messages readback starts with the line `msgs`, so an empty history still writes a file
/// and is told apart from a command that never ran.
pub(crate) const READBACK_HELPERS: &str = r#"
# $1 is the readback, $2 its expected content and $3 the exit code when it differs or is missing.
expect_read() {
    wait_file "$1" || exit "$3"
    _got=$(cat "$1")
    if [ "$_got" != "$2" ]; then
        echo "wolf-gnome smoke: $1 reads '$_got', not '$2'." >&2
        exit "$3"
    fi
}

# $1 is the messages readback and $2 the exit code when it holds no E37.
expect_e37() {
    nvim_ex "call writefile(['msgs'] + split(execute('messages'), '\n'), '$1')"
    wait_file "$1" || exit "$2"
    if ! grep -q 'E37' "$1"; then
        echo "wolf-gnome smoke: $1 holds no E37:" >&2
        cat "$1" >&2
        exit "$2"
    fi
}
"#;

/// `close_tab_from_palette`, the palette's Close Tab through [`CT_QUERY`], for both bodies.
const PALETTE_CLOSE_TAB_HELPER: &str = r#"
close_tab_from_palette() {
    wtype -M ctrl -M shift -k p -m shift -m ctrl
    sleep "$SETTLE"
    wtype -- "$CT_QUERY"
    sleep "$SETTLE"
    wtype -k Return
    sleep "$TABS_BAR_SETTLE"
}
"#;

/// Body of [`close_tab_asks_the_tabs_neovim_under_cage`], appended to [`POINTER_PREAMBLE`],
/// [`EXTRAS_HELPERS`], [`READBACK_HELPERS`], [`PALETTE_CLOSE_TAB_HELPER`] and
/// `recovery::with_nvim_pid_helper`'s helper.
///
/// 1. Two restored Neovims, then the restore's and the bar's settles.
/// 2. A click on tab 2's entry, `o` and Escape, and readback S2 from tab 2; a click on tab 1's
///    entry and readback S1.
/// 3. Leg A: a hover over tab 2's close button, then a click on it; two Neovims, readback A and
///    tab 2's messages.
/// 4. Leg B: `:messages clear`, then Close Tab from the palette; two Neovims, readback B and
///    tab 2's messages.
/// 5. Leg C: `:w`, then Close Tab from the palette; one Neovim, a live app and readback C from
///    tab 1.
/// 6. Leg D: Close Tab from the palette in tab 1, and the app's exit.
const CLOSE_TAB_BODY: &str = r#"
wait_nvim_count 2 180 "at launch, with two restored tabs"
sleep "$RESTORE_SETTLE"
sleep "$TABS_BAR_SETTLE"

click_tab "$TAB1_X" "$TAB_Y"
wtype -- o
wtype -k Escape
sleep "$SETTLE"
nvim_ex "call writefile([&modified . ' ' . expand('%:t')], '$CT_READ_S2')"
expect_read "$CT_READ_S2" "1 $CT_FILE_B" 181

click_tab "$TAB0_X" "$TAB_Y"
nvim_ex "call writefile([expand('%:t')], '$CT_READ_S1')"
expect_read "$CT_READ_S1" "$CT_FILE_A" 182

# --- Leg A: tab 2's close button, while tab 1 is selected ---------------------
# A background tab shows its close button only while hovered.
hsend motion "$CT_CLOSE_X" "$TAB_Y"
sleep "$SETTLE"
hsend press "$BTN_LEFT"
hsend release "$BTN_LEFT"
hsend motion "$PROBE_X" "$PROBE_Y"
sleep "$TABS_BAR_SETTLE"
wait_nvim_count 2 183 "after the click on modified tab 2's close button"
nvim_ex "call writefile([expand('%:t')], '$CT_READ_A')"
expect_read "$CT_READ_A" "$CT_FILE_B" 184
expect_e37 "$CT_MSG_A" 185

# --- Leg B: the palette's Close Tab, in modified tab 2 ------------------------
nvim_ex "messages clear"
close_tab_from_palette
wait_nvim_count 2 186 "after Close Tab from the palette in modified tab 2"
nvim_ex "call writefile([expand('%:t')], '$CT_READ_B')"
expect_read "$CT_READ_B" "$CT_FILE_B" 186
expect_e37 "$CT_MSG_B" 187

# --- Leg C: the palette's Close Tab, once tab 2 is written --------------------
nvim_ex "w"
close_tab_from_palette
wait_nvim_count 1 188 "after :w and Close Tab from the palette in tab 2"
if ! pid_is_live "$app_pid"; then
    echo "wolf-gnome close-tab smoke: the app exited when one of two tabs was closed." >&2
    exit 188
fi
nvim_ex "call writefile([expand('%:t')], '$CT_READ_C')"
expect_read "$CT_READ_C" "$CT_FILE_A" 188

# --- Leg D: the palette's Close Tab, on the last tab ---------------------------
close_tab_from_palette
reap_app 189 189

hsend quit
exit 0
"#;

/// Body of [`close_tab_with_no_answer_on_the_last_tab_closes_the_window_under_cage`], appended
/// to [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`READBACK_HELPERS`],
/// [`PALETTE_CLOSE_TAB_HELPER`] and `recovery::with_nvim_pid_helper`'s helper.
///
/// 1. One restored Neovim, then the restore's settle.
/// 2. `o` and Escape, then `_G.wolf_close_tab` redefined to answer a string, and readback S of
///    `&modified`, the file and the type the helper answers.
/// 3. Readback W of `swapname('%')`, which must not be empty.
/// 4. Close Tab from the palette, and the app's exit.
const CLOSE_TAB_NO_ANSWER_BODY: &str = r#"
wait_nvim_count 1 220 "at launch, with one restored tab"
sleep "$RESTORE_SETTLE"

wtype -- o
wtype -k Escape
sleep "$SETTLE"
nvim_ex "lua _G.wolf_close_tab = function() return 'unanswered' end"
nvim_ex "call writefile([&modified . ' ' . expand('%:t') . ' ' . luaeval('type(_G.wolf_close_tab())')], '$CTN_READ_S')"
expect_read "$CTN_READ_S" "1 $CTN_FILE string" 221
nvim_ex "call writefile([swapname('%')], '$CTN_READ_SWAP')"
wait_file "$CTN_READ_SWAP" || exit 231
if [ -z "$(cat "$CTN_READ_SWAP")" ]; then
    echo "wolf-gnome close-tab smoke: the modified tab has no swap file." >&2
    exit 231
fi

# --- Close Tab on the modified last tab, which answers no boolean -------------
close_tab_from_palette
reap_app 222 223

hsend quit
exit 0
"#;

/// What each of the exit codes in [`CTB_EXITS`] and [`CTB_SYNC_EXITS`] means, for the failure
/// message.
const CTB_CODES: &str = "Exit 164: the launch did not restore exactly two Neovims, so the planted \
     window was not restored as two tabs.\n\
     Exit 165: setup: tab 1's `getpid()` readback is missing, or names no live process, so keys \
     do not reach tab 1 and there is no pid to watch.\n\
     Exit 31: setup: after the click on tab 2's entry, the readback typed there is missing or does \
     not name tab 2's file, so the click did not select tab 2.\n\
     Exit 32: setup: once the go file existed, tab 1's Neovim wrote no marker within the wait, so \
     its trigger did not run in the background tab or a command it ran failed.\n\
     Exit 166: premise: once tab 1's trigger had run while tab 2 was selected, the app did not \
     hold exactly two Neovims, or tab 1's Neovim was gone. A third Neovim means a background \
     tab's queue drained before its selection, so New Tab and Close Tab were not one batch; a \
     gone tab 1 means its Close Tab drained alone. Fix the smoke's premise, not the code.\n\
     Exit 167: tab 1's Neovim is still alive after the click on tab 1 drained its New Tab and \
     Close Tab together: the drained close_tab closed the tab New Tab selected, not the tab that \
     queued it.\n\
     Exit 168: after tab 1 closed, the app did not hold exactly two Neovims, tab 2's and the new \
     tab's: New Tab opened no tab, or the close took another tab with it.";

/// How often tab 1's Neovim looks for the go file, in milliseconds: a poll interval and no
/// deadline, since its trigger waits for the file however long it takes.
const CTB_POLL_MS: u32 = 100;

/// Body of [`a_drained_close_tab_closes_the_tab_that_queued_it_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`READBACK_HELPERS`] and
/// `recovery::with_nvim_pid_helper`'s helper.
///
/// 1. Two restored Neovims, then the restore's and the bar's settles.
/// 2. Tab 1's `getpid()`, read back.
/// 3. In tab 1, a trigger that looks for the go file every [`CTB_POLL_MS`] and then runs
///    `WolfNewTab` and `WolfCloseTab`; the commands take no `-bar`, so they cannot share one Ex
///    line. A click on tab 2's entry, a readback from tab 2, then the go file and a wait for the
///    trigger's marker.
/// 4. Premise: a settle later, two Neovims, and tab 1's alive, so both commands wait in tab 1's
///    queue.
/// 5. A click on tab 1's entry, which drains both in one batch; tab 1's Neovim must end, and
///    two Neovims remain.
const CLOSE_TAB_BATCH_BODY: &str = r#"
wait_nvim_count 2 164 "at launch, with two restored tabs"
sleep "$RESTORE_SETTLE"
sleep "$TABS_BAR_SETTLE"

nvim_ex "call writefile([string(getpid())], '$CTB_READ_PID')"
wait_file "$CTB_READ_PID" || exit 165
tab1_pid=$(cat "$CTB_READ_PID")
if ! pid_is_live "$tab1_pid"; then
    echo "wolf-gnome close-tab smoke: tab 1's Neovim pid '$tab1_pid' is not a live process." >&2
    exit 165
fi

# Tab 1's trigger waits for $CTB_GO, which exists only once tab 2 answers, so both commands queue.
nvim_ex "lua vim.fn.timer_start($CTB_POLL_MS, function(t) if vim.uv.fs_stat('$CTB_GO') then vim.fn.timer_stop(t) vim.cmd('WolfNewTab') vim.cmd('WolfCloseTab') vim.fn.writefile({ 'queued' }, '$CTB_QUEUED') end end, { ['repeat'] = -1 })"
click_tab "$TAB1_X" "$TAB_Y"
nvim_ex "call writefile([expand('%:t')], '$CTB_READ_SEL')"
expect_read "$CTB_READ_SEL" "$CT_FILE_B" 31
: > "$CTB_GO"
wait_file "$CTB_QUEUED" || exit 32
sleep "$SETTLE"

wait_nvim_count 2 166 "after tab 1's trigger ran with tab 2 selected"
if ! pid_is_live "$tab1_pid"; then
    echo "wolf-gnome close-tab smoke: tab 1's Neovim ended before its tab was selected." >&2
    exit 166
fi

# --- The drain: tab 1's queue holds new_tab, then close_tab -------------------
click_tab "$TAB0_X" "$TAB_Y"
sleep "$TABS_BAR_SETTLE"
_gone_n=0
while pid_is_live "$tab1_pid"; do
    _gone_n=$((_gone_n + 1))
    if [ "$_gone_n" -ge "$FILE_TRIES" ]; then
        echo "wolf-gnome close-tab smoke: tab 1's Neovim (pid $tab1_pid) outlived its drained close_tab." >&2
        exit 167
    fi
    sleep "$WAIT_INTERVAL"
done
wait_nvim_count 2 168 "after tab 1's drained New Tab and Close Tab"

hsend quit
exit 0
"#;

/// One edit-pane tab on `name`, rooted at `project`.
fn file_tab(project: &str, name: &str) -> Tab {
    Tab {
        id: wolf_core::TabId::random(),
        directory: project.to_string(),
        content: TabContent {
            root: Some(Node::Pane(Pane::Edit {
                path: Path::new(project).join(name).to_string_lossy().into_owned(),
                cursor: None,
                top_line: None,
                in_place: false,
                theme: wolf_core::PreviewTheme::Traditional,
            })),
            ..TabContent::default()
        },
    }
}

/// The second tab's close button's centre x; see [`CT_CLOSE_BUTTON_INSET_PX`].
fn close_button_x() -> i64 {
    let output_w = exact_f64(CAGE_OUTPUT_W_EXPECTED, "the expected cage output width");
    pixel_target(
        output_w - CT_CLOSE_BUTTON_INSET_PX,
        "the second tab's close button's centre x",
    )
}

/// Premise: [`CT_QUERY`] ranks Close Tab first in the palette, whose other rows here are the
/// registry's commands and an Open Recent row for `project`.
fn assert_close_tab_query_selects_close_tab(smoke: &str, project: &str) {
    let folder = wolf_core::RecentFolder {
        machine: None,
        path: project.to_owned(),
    };
    let rows = wolf_core::rank_palette(&[folder], &[], &[], CT_QUERY, 3);
    let first = rows.first().map(|row| (row.kind, row.command));
    assert_eq!(
        first,
        Some((
            wolf_core::PaletteRowKind::Static,
            Some(wolf_core::Command::CloseTab)
        )),
        "{smoke}: premise: the palette query {CT_QUERY:?} must rank Close Tab first, or Return \
         runs another row; it ranks {:?}",
        rows.iter()
            .map(|row| row.display.as_str())
            .collect::<Vec<_>>()
    );
}

/// **A tab's close asks the tab's own Neovim, and Close Tab on the last tab closes the
/// window.**
///
/// The planted window holds tab 1 on [`CT_FILE_A`] and tab 2 on [`CT_FILE_B`], both rooted at
/// the temp cwd `project`, tab 1 selected. The setup modifies tab 2 and reads back that it is
/// modified, then selects tab 1 again, so leg A's click is on a background tab.
///
/// Each leg's own exit code is in [`CT_CODES`]. A count is read only after the bar's settle, so
/// a close still shutting its Neovim down cannot pass for a refusal.
///
/// Premises, measured by the green run: a background tab shows its close button while hovered,
/// at [`CT_CLOSE_BUTTON_INSET_PX`] from the output's right edge; selecting the page from inside
/// `close-page` makes it the tab keys reach, which leg A's readback reads; and a refusal echoed
/// inside the ask's RPC request lands in that Neovim's `:messages`, which legs A and B read.
///
/// ## Assertions
///
/// | ID | assertion |
/// | --- | --- |
/// | — | precondition: two Neovims at launch, tab 2 modified, keys reach tab 1 |
/// | G3 | leg A: two Neovims, the readback names [`CT_FILE_B`], tab 2's messages hold E37 |
/// | G1 | leg B: two Neovims, the readback names [`CT_FILE_B`], a fresh E37 |
/// | G2 | leg C: one Neovim, the app alive, the readback names [`CT_FILE_A`] |
/// | G4 | leg D: the app exits 0 within the wait |
#[test]
fn close_tab_asks_the_tabs_neovim_under_cage() {
    const SMOKE: &str = "close_tab_asks_the_tabs_neovim_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let project = canonical(SMOKE, &cwd);
    assert_close_tab_query_selects_close_tab(SMOKE, &project);
    for (name, heading) in [(CT_FILE_A, "# CT OSPREY"), (CT_FILE_B, "# CT WREN")] {
        let path = cwd.join(name);
        std::fs::write(&path, format!("{heading}\n"))
            .unwrap_or_else(|e| panic!("{SMOKE}: failed to write {}: {e}", path.display()));
    }
    let planted = WindowState {
        windows: vec![planted_window(
            0,
            vec![file_tab(&project, CT_FILE_A), file_tab(&project, CT_FILE_B)],
        )],
    };
    plant_window_state(SMOKE, &cwd, &planted);

    let rt: &Path = &runtime_dir;
    let read_s1 = rt.join("ct_read_s1.txt");
    let read_s2 = rt.join("ct_read_s2.txt");
    let read_a = rt.join("ct_read_a.txt");
    let read_b = rt.join("ct_read_b.txt");
    let read_c = rt.join("ct_read_c.txt");
    let msg_a = rt.join("ct_msg_a.txt");
    let msg_b = rt.join("ct_msg_b.txt");
    let out_png = rt.join("wolf_gnome_close_tab_unused.png");
    for path in [
        &read_s1, &read_s2, &read_a, &read_b, &read_c, &msg_a, &msg_b,
    ] {
        clear_evidence(path, SMOKE);
    }
    let (tab0_x, tab1_x, tab_y) = (two_tab_x(0), two_tab_x(1), tab_bar_y());
    let close_x = close_button_x();

    let body = with_nvim_pid_helper(&format!(
        "{EXTRAS_HELPERS}\n{READBACK_HELPERS}\n{PALETTE_CLOSE_TAB_HELPER}\n{CLOSE_TAB_BODY}"
    ));
    let status = pointer_command(&body, &cwd, &runtime_dir, &out_png)
        .env(
            "WOLF_CONFIG_DIR",
            titlebar_pinned_config_dir(&cwd, GTK_TITLEBAR_NATIVE),
        )
        .env("CMD_FIFO", rt.join(POINTER_CMD_FIFO_NAME))
        .env("ACK_FILE", rt.join(POINTER_ACK_NAME))
        .env("HELPER_ERR", pointer_err_path(rt))
        .env("READY_FILE", pointer_ready_path(rt))
        .env("TAB0_X", tab0_x.to_string())
        .env("TAB1_X", tab1_x.to_string())
        .env("TAB_Y", tab_y.to_string())
        .env("CT_CLOSE_X", close_x.to_string())
        .env("CT_FILE_A", CT_FILE_A)
        .env("CT_FILE_B", CT_FILE_B)
        .env("CT_QUERY", CT_QUERY)
        .env("CT_READ_S1", &read_s1)
        .env("CT_READ_S2", &read_s2)
        .env("CT_READ_A", &read_a)
        .env("CT_READ_B", &read_b)
        .env("CT_READ_C", &read_c)
        .env("CT_MSG_A", &msg_a)
        .env("CT_MSG_B", &msg_b)
        .status()
        .expect("failed to spawn `cage` for the headless Close Tab scenario");

    assert!(
        !status.code().is_some_and(|code| CT_EXITS.contains(&code)),
        "{SMOKE}: the cage Close Tab scenario exited with one of its own codes ({status}). The \
         cage log in the runtime dir carries the scenario's own lines.\n{CT_CODES}"
    );
    assert_pointer_scenario_succeeded(SMOKE, status, rt, &out_png);
    let extents = read_output_extents(rt, SMOKE);
    for (label, point) in [
        ("tab 1's bar entry", (tab0_x, tab_y)),
        ("tab 2's bar entry", (tab1_x, tab_y)),
        ("tab 2's close button", (close_x, tab_y)),
    ] {
        assert_inside_extents(SMOKE, label, point, extents);
    }
}

/// **Close Tab on a modified last tab that gives no answer closes the window, and leaves the
/// tab's swap file.**
///
/// The planted window holds one tab on [`CTN_FILE`], rooted at the temp cwd `project`. The setup
/// modifies it and redefines its Neovim's `_G.wolf_close_tab` to answer a string, so the ask in
/// `on_close_page` gets `CloseTabAnswer::NoAnswer` while the tab holds a modified buffer.
/// That page closes unchecked, and as the last page it takes `on_close_page`'s `CloseWindow`
/// arm, whose confirm is what spares the tab the window's own check.
///
/// - With the confirm, the window's check counts the tab `Clean`, so the window closes and the
///   app exits 0.
/// - Without it, the window's check asks `wolf_has_unsaved`, which answers `Unsaved`: it shows
///   E37 and keeps the window, so the app stays alive.
///
/// The page closed unchecked, so the tab's shutdown kills its Neovim rather than sending `qa!`,
/// which would discard the modified buffer and delete its swap file. The setup reads the swap
/// file's path back from that Neovim, and CW23 asserts the file is still there once the app has
/// exited.
///
/// The exit codes are in [`CTN_CODES`] and [`CTN_SWAP_CODES`].
///
/// Premises:
///
/// - Cited from code: a non-boolean answer is `NoAnswer`, since `NvimProcess::bool_helper` makes
///   it an `NvimError::Rpc` and `WolfCore::request_close_tab` maps an error to `NoAnswer`; and
///   `NoAnswer` closes the page, as `tab_close.rs`'s `close_page_now` table asserts.
/// - Measured by the scenario: the redefinition holds, since the original helper answers a
///   boolean (exit 221).
/// - Unmeasured until the green run: the app exits 0 when its window closes over a modified
///   buffer whose Neovim it kills. No other smoke shows an unchecked close end to end.
/// - Measured outside Wolf, on Neovim 0.12.6: Neovim's `qa!` over a modified buffer deletes
///   its swap file, and a SIGKILL leaves it; so on a `qa!` CW23 fails.
///
/// ## Assertions
///
/// | ID | assertion |
/// | --- | --- |
/// | — | precondition: one Neovim at launch, the tab modified, its `wolf_close_tab` answering a string, a swap file named |
/// | CW22 | the app exits 0 within the wait |
/// | CW23 | the swap file the tab's Neovim named still exists after the app's exit |
#[test]
fn close_tab_with_no_answer_on_the_last_tab_closes_the_window_under_cage() {
    const SMOKE: &str = "close_tab_with_no_answer_on_the_last_tab_closes_the_window_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let project = canonical(SMOKE, &cwd);
    assert_close_tab_query_selects_close_tab(SMOKE, &project);
    let path = cwd.join(CTN_FILE);
    std::fs::write(&path, "# CT GREBE\n")
        .unwrap_or_else(|e| panic!("{SMOKE}: failed to write {}: {e}", path.display()));
    let planted = WindowState {
        windows: vec![planted_window(0, vec![file_tab(&project, CTN_FILE)])],
    };
    plant_window_state(SMOKE, &cwd, &planted);

    let rt: &Path = &runtime_dir;
    let read_s = rt.join("ctn_read_s.txt");
    let read_swap = rt.join("ctn_read_swap.txt");
    let out_png = rt.join("wolf_gnome_close_tab_no_answer_unused.png");
    clear_evidence(&read_s, SMOKE);
    clear_evidence(&read_swap, SMOKE);

    let body = with_nvim_pid_helper(&format!(
        "{EXTRAS_HELPERS}\n{READBACK_HELPERS}\n{PALETTE_CLOSE_TAB_HELPER}\n\
         {CLOSE_TAB_NO_ANSWER_BODY}"
    ));
    let status = pointer_command(&body, &cwd, &runtime_dir, &out_png)
        .env("CMD_FIFO", rt.join(POINTER_CMD_FIFO_NAME))
        .env("ACK_FILE", rt.join(POINTER_ACK_NAME))
        .env("HELPER_ERR", pointer_err_path(rt))
        .env("READY_FILE", pointer_ready_path(rt))
        .env("CTN_FILE", CTN_FILE)
        .env("CT_QUERY", CT_QUERY)
        .env("CTN_READ_S", &read_s)
        .env("CTN_READ_SWAP", &read_swap)
        .status()
        .expect("failed to spawn `cage` for the headless Close Tab no-answer scenario");

    assert!(
        !status
            .code()
            .is_some_and(|code| CTN_EXITS.contains(&code) || CTN_SWAP_EXITS.contains(&code)),
        "{SMOKE}: the cage Close Tab no-answer scenario exited with one of its own codes \
         ({status}). The cage log in the runtime dir carries the scenario's own lines.\n\
         {CTN_CODES}\n{CTN_SWAP_CODES}"
    );
    assert_pointer_scenario_succeeded(SMOKE, status, rt, &out_png);

    let named = std::fs::read_to_string(&read_swap).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: the scenario passed, so {} must exist: {e}",
            read_swap.display()
        )
    });
    let swap = Path::new(named.trim_end());
    assert!(
        swap.is_absolute(),
        "{SMOKE}: premise: the tab's Neovim must name its swap file by an absolute path, or it \
         cannot be found from here; it named {named:?}"
    );
    assert!(
        swap.is_file(),
        "{SMOKE}: CW23: the swap file {} of the tab closed without its Neovim's answer must \
         survive the app's exit, so its unsaved edit stays recoverable. It is gone, so the tab's \
         shutdown sent `qa!`, which discards the buffer and deletes its swap, rather than \
         killing its Neovim.",
        swap.display()
    );
}

/// **A drained `close_tab` closes the tab whose Neovim queued it, even when a New Tab earlier
/// in its batch selected another tab.**
///
/// The planted window holds tab 1 on [`CT_FILE_A`] and tab 2 on [`CT_FILE_B`], tab 1 selected.
/// Tab 1's Neovim arms a trigger that runs `WolfNewTab` and then `WolfCloseTab` once a go file
/// exists, and the scenario makes the file only after a readback from tab 2 shows tab 2
/// selected, so both notifications wait in tab 1's queue. Selecting tab 1 drains them in one
/// batch: New Tab opens and selects a third tab, and Close Tab must then close tab 1, whose
/// buffer is unmodified, so its Neovim passed its own check.
///
/// The observable is tab 1's Neovim pid, read back from that Neovim, and the app's count of
/// Neovims. Closing the selected tab instead closes the new tab, which leaves two Neovims as
/// well, so the count alone cannot tell the two apart; the pid does.
///
/// Premises: a background tab's queue drains only on its selection, as `shell.rs`'s module doc
/// states, which exit 166 measures; and a timer in a background tab's Neovim runs, which exit 32
/// measures.
///
/// ## Assertions
///
/// | ID | assertion |
/// | --- | --- |
/// | — | precondition: two Neovims at launch, tab 1's pid live, tab 2 selected by its click; after the trigger, two Neovims and tab 1's pid live |
/// | C1c | after the click on tab 1, tab 1's pid is gone, polled, and two Neovims remain |
#[test]
fn a_drained_close_tab_closes_the_tab_that_queued_it_under_cage() {
    const SMOKE: &str = "a_drained_close_tab_closes_the_tab_that_queued_it_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    let project = canonical(SMOKE, &cwd);
    for (name, heading) in [(CT_FILE_A, "# CT OSPREY"), (CT_FILE_B, "# CT WREN")] {
        let path = cwd.join(name);
        std::fs::write(&path, format!("{heading}\n"))
            .unwrap_or_else(|e| panic!("{SMOKE}: failed to write {}: {e}", path.display()));
    }
    let planted = WindowState {
        windows: vec![planted_window(
            0,
            vec![file_tab(&project, CT_FILE_A), file_tab(&project, CT_FILE_B)],
        )],
    };
    plant_window_state(SMOKE, &cwd, &planted);

    let rt: &Path = &runtime_dir;
    let read_pid = rt.join("ctb_read_pid.txt");
    let read_sel = rt.join("ctb_read_sel.txt");
    let go = rt.join("ctb_go");
    let queued = rt.join("ctb_queued.txt");
    let out_png = rt.join("wolf_gnome_close_tab_batch_unused.png");
    for path in [&read_pid, &read_sel, &go, &queued] {
        clear_evidence(path, SMOKE);
    }
    let (tab0_x, tab1_x, tab_y) = (two_tab_x(0), two_tab_x(1), tab_bar_y());

    let body = with_nvim_pid_helper(&format!(
        "{EXTRAS_HELPERS}\n{READBACK_HELPERS}\n{CLOSE_TAB_BATCH_BODY}"
    ));
    let status = pointer_command(&body, &cwd, &runtime_dir, &out_png)
        .env(
            "WOLF_CONFIG_DIR",
            titlebar_pinned_config_dir(&cwd, GTK_TITLEBAR_NATIVE),
        )
        .env("CMD_FIFO", rt.join(POINTER_CMD_FIFO_NAME))
        .env("ACK_FILE", rt.join(POINTER_ACK_NAME))
        .env("HELPER_ERR", pointer_err_path(rt))
        .env("READY_FILE", pointer_ready_path(rt))
        .env("TAB0_X", tab0_x.to_string())
        .env("TAB1_X", tab1_x.to_string())
        .env("TAB_Y", tab_y.to_string())
        .env("CT_FILE_B", CT_FILE_B)
        .env("CTB_READ_PID", &read_pid)
        .env("CTB_READ_SEL", &read_sel)
        .env("CTB_GO", &go)
        .env("CTB_QUEUED", &queued)
        .env("CTB_POLL_MS", CTB_POLL_MS.to_string())
        .status()
        .expect("failed to spawn `cage` for the headless Close Tab batch scenario");

    assert!(
        !status
            .code()
            .is_some_and(|code| CTB_EXITS.contains(&code) || CTB_SYNC_EXITS.contains(&code)),
        "{SMOKE}: the cage Close Tab batch scenario exited with one of its own codes ({status}). \
         The cage log in the runtime dir carries the scenario's own lines.\n{CTB_CODES}"
    );
    assert_pointer_scenario_succeeded(SMOKE, status, rt, &out_png);
    let extents = read_output_extents(rt, SMOKE);
    for (label, point) in [
        ("tab 1's bar entry", (tab0_x, tab_y)),
        ("tab 2's bar entry", (tab1_x, tab_y)),
    ] {
        assert_inside_extents(SMOKE, label, point, extents);
    }
}
