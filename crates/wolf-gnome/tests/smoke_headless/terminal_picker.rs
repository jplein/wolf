//! The terminal-picker smoke: New Terminal, Show Terminal and Kill Terminal run from the
//! palette in the real app, a terminal moved between panes and into the drawer, Close Pane on
//! the pane showing it, and a hidden terminal killed, read back from the shells' pids.

use super::recovery::with_nvim_pid_helper;
use super::terminal::pin_terminal_smoke_shell;
use super::*;

/// Typed into the palette to reach the New Terminal row: a subsequence of its title and of no
/// other, which [`assert_palette_queries_are_unique`] checks before launch.
const TPK_NEW_QUERY: &str = "newterm";

/// Typed into the palette to reach the Show Terminal row, as [`TPK_NEW_QUERY`].
const TPK_SHOW_QUERY: &str = "showterm";

/// Typed into the palette to reach the Kill Terminal row, as [`TPK_NEW_QUERY`].
const TPK_KILL_QUERY: &str = "killterm";

/// Each palette query and the registry id of the command it must select.
const TPK_QUERIES: [(&str, &str); 3] = [
    (TPK_NEW_QUERY, "new_terminal"),
    (TPK_SHOW_QUERY, "show_terminal"),
    (TPK_KILL_QUERY, "kill_terminal"),
];

/// The file New Terminal's shell, T1, writes its pid into.
pub(crate) const TPK_PID_FIRST_NAME: &str = "wolf_gnome_tpk_pid_first.txt";

/// The file the shell of the pane `<C-w>v` opens, T2, writes its pid into.
pub(crate) const TPK_PID_SECOND_NAME: &str = "wolf_gnome_tpk_pid_second.txt";

/// The file the active pane's shell writes its pid into after Show Terminal's top row.
pub(crate) const TPK_PID_SHOWN_NAME: &str = "wolf_gnome_tpk_pid_shown.txt";

/// Neovim's readback after Close Pane on the pane Show Terminal filled.
pub(crate) const TPK_NVIM_CLOSED_NAME: &str = "wolf_gnome_tpk_nvim_closed.txt";

/// The file the drawer's own shell, T3, writes its pid into.
pub(crate) const TPK_PID_DRAWER_NAME: &str = "wolf_gnome_tpk_pid_drawer.txt";

/// The file the drawer's shell writes its pid into after Show Terminal's top row.
pub(crate) const TPK_PID_DRAWER_SHOWN_NAME: &str = "wolf_gnome_tpk_pid_drawer_shown.txt";

/// What the readback after Close Pane must read: one window, and it is no terminal placeholder.
const TPK_NVIM_CLOSED: &str = "1 0";

/// The TERMINAL PICKER scenario for [`terminal_pickers_show_move_and_kill_under_cage`],
/// composed with [`with_nvim_pid_helper`] for its `pid_is_live`, which treats a zombie as gone.
///
/// Readbacks follow the focus as in `terminal::TERMCLOSE_SCENARIO`: a shell readback writes
/// the pid of the shell the keys reach, and a Neovim one writes the expression it is given.
/// Each picker lists the tab's running terminals in id order and opens on its top row, and a
/// later terminal has a higher id, which is what tells which row Return or Down picks.
///
/// ## Exit codes
///
/// * `11` — the app died before it was ready for input (the shared convention).
/// * `232` — no shell answered after New Terminal from the palette.
/// * `233` — no shell answered after `<C-w>v` in New Terminal's pane.
/// * `234` — no shell answered after Show Terminal's top row.
/// * `235` — Neovim did not answer after Close Pane on the pane Show Terminal filled.
/// * `236` — T1's or T2's shell was gone after that Close Pane.
/// * `237` — no shell answered after Ctrl+` opened the drawer.
/// * `238` — no shell answered after Show Terminal's top row with the drawer active.
/// * `239` — T2's shell was still live after Kill Terminal's second row.
/// * `176` — T1's or T3's shell was gone after that kill.
const TPK_SCENARIO: &str = r#"
set -eu

# SETTLE is the settle between steps; see SCENARIO. DRAWER_SETTLE as TERMCLOSE_SCENARIO's.
WAIT_INTERVAL=0.2
SETTLE=1.0
DRAWER_SETTLE=2.0
FILE_TRIES=100

cleanup() {
    set +e
    if [ -n "${app_pid:-}" ]; then
        kill "$app_pid" 2>/dev/null
        wait "$app_pid" 2>/dev/null
    fi
}
trap cleanup EXIT INT TERM HUP

"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome terminal picker smoke"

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
    echo "wolf-gnome terminal picker smoke: readback file $f never appeared." >&2
    return 1
}

# $1 is the readback file, $2 the exit code. Only a shell writes it.
shell_pid() {
    wtype -- "echo \$\$ > '$1'"
    wtype -k Return
    wait_file "$1" || exit "$2"
}

# $1 is the readback file, $2 a Vimscript string expression, $3 the exit code.
nvim_read() {
    wtype -- ":call writefile([$2], '$1')"
    wtype -k Return
    wait_file "$1" || exit "$3"
}

# $1 is the query; Enter runs the palette's top row.
palette() {
    wtype -M ctrl -M shift -k p -m shift -m ctrl
    sleep "$SETTLE"
    wtype -- "$1"
    sleep "$SETTLE"
    wtype -k Return
}

# --- Step 1: New Terminal in the launch pane E: T1 --------------------------
palette "$NEW_QUERY"
sleep "$DRAWER_SETTLE"
shell_pid "$PID_FIRST" 232
read -r first_pid < "$PID_FIRST"

# --- Step 2: <C-w>v in T1's pane: a new pane P2 on a new terminal, T2 -------
wtype -M ctrl -k w -m ctrl
wtype -k v
sleep "$DRAWER_SETTLE"
shell_pid "$PID_SECOND" 233
read -r second_pid < "$PID_SECOND"

# --- Step 3: Show Terminal's top row, T1, into the active pane P2 ------------
palette "$SHOW_QUERY"
sleep "$SETTLE"
wtype -k Return
sleep "$DRAWER_SETTLE"
shell_pid "$PID_SHOWN" 234

# --- Step 4: Close Pane on P2 closes its window and keeps both shells -------
wtype -M ctrl -M shift -k w -m shift -m ctrl
sleep "$DRAWER_SETTLE"
nvim_read "$NVIM_CLOSED" "printf('%d %d', winnr('\$'), getbufvar('%', 'wolf_terminal_id', 0))" 235
sleep "$SETTLE"
for pid in "$first_pid" "$second_pid"; do
    if ! pid_is_live "$pid"; then
        echo "wolf-gnome terminal picker smoke: shell $pid is gone after Close Pane." >&2
        exit 236
    fi
done

# --- Step 5: the drawer on its own terminal T3, then Show Terminal's top row, T1
wtype -M ctrl -k grave -m ctrl
sleep "$DRAWER_SETTLE"
shell_pid "$PID_DRAWER" 237
read -r drawer_pid < "$PID_DRAWER"
palette "$SHOW_QUERY"
sleep "$SETTLE"
wtype -k Return
sleep "$DRAWER_SETTLE"
shell_pid "$PID_DRAWER_SHOWN" 238

# --- Step 6: Kill Terminal's second row, T2 ---------------------------------
palette "$KILL_QUERY"
sleep "$SETTLE"
wtype -k Down
sleep "$SETTLE"
wtype -k Return
t=0
while pid_is_live "$second_pid"; do
    if [ "$t" -ge "$FILE_TRIES" ]; then
        echo "wolf-gnome terminal picker smoke: T2's shell $second_pid outlived Kill Terminal." >&2
        exit 239
    fi
    t=$((t + 1))
    sleep "$WAIT_INTERVAL"
done
for pid in "$first_pid" "$drawer_pid"; do
    if ! pid_is_live "$pid"; then
        echo "wolf-gnome terminal picker smoke: shell $pid is gone after Kill Terminal." >&2
        exit 176
    fi
done

exit 0
"#;

/// Reads the one pid a shell readback holds, or `None` when the scenario never wrote it.
fn read_pid(path: &Path, smoke: &str) -> Option<i64> {
    path.exists().then(|| read_ints(path, 1, smoke)[0])
}

/// **Show Terminal moves a terminal into the active pane, the drawer included, and Kill
/// Terminal ends the terminal its row names; Close Pane on a pane showing a terminal keeps the
/// terminal running, hidden.**
///
/// One launch on `Untitled.md` in pane E. New Terminal opens T1 in E, and `<C-w>v` in it opens
/// pane P2 on T2. Show Terminal's top row, T1, moves T1 into P2, and E falls back to an editor.
/// Close Pane on P2 leaves E alone. Ctrl+` opens the drawer on T3, and Show Terminal's top row
/// puts T1 there. Kill Terminal's second row, T2, hidden since the move, ends T2's shell.
///
/// The pid readbacks name the shell the keys reach. That the drawer's keys reach the terminal
/// in the drawer rests on core binding Show Terminal's choice into Neovim's current window and
/// leaving it current, which wolf-core's `terminal_show.rs`
/// (`showing_a_terminal_with_the_drawer_active_puts_it_in_the_drawer`) covers. The readback
/// after Close Pane rules out keys that reached T1 in E rather than in P2: had T1 stayed in E,
/// E's keys would reach T1's shell and no Neovim readback would appear.
///
/// ## Assertions
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | each palette query matches exactly its command's title | precondition, before launch |
/// | — | T1 and T2 are distinct shells, and T3 is neither | precondition |
/// | S2 | the shown pid is T1's: Show Terminal moved T1 into the active pane | discriminator |
/// | S3 | the drawer's shown pid is T1's: Show Terminal put T1 in the active drawer | discriminator |
/// | S1 | the scenario exits 0 | discriminator |
/// | — | the readback after Close Pane is [`TPK_NVIM_CLOSED`] | precondition |
///
/// The pid rows are read before the exit status, each guarded on its files existing.
#[test]
fn terminal_pickers_show_move_and_kill_under_cage() {
    const SMOKE: &str = "terminal_pickers_show_move_and_kill_under_cage";

    assert_palette_queries_are_unique(SMOKE, &TPK_QUERIES);

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");
    let cwd = make_temp_cwd();
    write_relaunch_fixtures(SMOKE, &cwd, &[]);

    let pid_first = runtime_dir.join(TPK_PID_FIRST_NAME);
    let pid_second = runtime_dir.join(TPK_PID_SECOND_NAME);
    let pid_shown = runtime_dir.join(TPK_PID_SHOWN_NAME);
    let nvim_closed = runtime_dir.join(TPK_NVIM_CLOSED_NAME);
    let pid_drawer = runtime_dir.join(TPK_PID_DRAWER_NAME);
    let pid_drawer_shown = runtime_dir.join(TPK_PID_DRAWER_SHOWN_NAME);
    for path in [
        &pid_first,
        &pid_second,
        &pid_shown,
        &nvim_closed,
        &pid_drawer,
        &pid_drawer_shown,
    ] {
        clear_evidence(path, SMOKE);
    }

    let mut cmd = cage_command(&with_nvim_pid_helper(TPK_SCENARIO), &cwd, &runtime_dir);
    pin_terminal_smoke_shell(&mut cmd)
        .env("WOLF_BIN", bin)
        .env("NEW_QUERY", TPK_NEW_QUERY)
        .env("SHOW_QUERY", TPK_SHOW_QUERY)
        .env("KILL_QUERY", TPK_KILL_QUERY)
        .env("PID_FIRST", &pid_first)
        .env("PID_SECOND", &pid_second)
        .env("PID_SHOWN", &pid_shown)
        .env("NVIM_CLOSED", &nvim_closed)
        .env("PID_DRAWER", &pid_drawer)
        .env("PID_DRAWER_SHOWN", &pid_drawer_shown);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless terminal picker scenario");

    let first = read_pid(&pid_first, SMOKE);
    let second = read_pid(&pid_second, SMOKE);
    let shown = read_pid(&pid_shown, SMOKE);
    let drawer = read_pid(&pid_drawer, SMOKE);
    let drawer_shown = read_pid(&pid_drawer_shown, SMOKE);
    let closed = nvim_closed
        .exists()
        .then(|| read_trimmed(&nvim_closed, SMOKE));
    eprintln!(
        "{SMOKE} readings: T1 {first:?}, T2 {second:?}, shown {shown:?}, T3 {drawer:?}, drawer \
         shown {drawer_shown:?}, after Close Pane {closed:?}; status {status}"
    );

    // --- Precondition: T1, T2 and T3 are distinct shells ---------------------
    if let (Some(first), Some(second)) = (first, second) {
        assert_ne!(
            first, second,
            "{SMOKE}: the pane `<C-w>v` opened answered with T1's pid {first}, so the keys \
             stayed in T1's pane and Show Terminal's move below would prove nothing."
        );
        if let Some(drawer) = drawer {
            assert!(
                drawer != first && drawer != second,
                "{SMOKE}: the drawer answered with pid {drawer}, T1 {first}, T2 {second}: the \
                 drawer's shell must be a third one, or showing T1 in it changes no reading."
            );
        }
    }

    // --- S2: Show Terminal moved T1 into the active pane -----------------------
    if let (Some(first), Some(second), Some(shown)) = (first, second, shown) {
        assert_eq!(
            shown, first,
            "{SMOKE}: after Show Terminal's top row the active pane's shell is pid {shown}, want \
             T1's {first} (T2's is {second}). T2's pid means the active pane still runs T2: the \
             palette ran no Show Terminal, its picker never opened, its Return chose nothing, or \
             the pane did not follow the move. Any other pid means the keys reached a shell \
             neither terminal runs."
        );
    }

    // --- S3: Show Terminal with the drawer active put T1 in the drawer --------
    if let (Some(first), Some(drawer), Some(drawer_shown)) = (first, drawer, drawer_shown) {
        assert_eq!(
            drawer_shown, first,
            "{SMOKE}: after Show Terminal's top row with the drawer active, the drawer's shell \
             is pid {drawer_shown}, want T1's {first} (T3's is {drawer}). T3's pid means the \
             drawer still runs its own terminal: the choice did not land in the drawer, or the \
             drawer did not follow it. Any other pid means the keys reached another pane."
        );
    }

    // --- S1: the scenario ran to completion ------------------------------------
    assert!(
        status.success(),
        "{SMOKE}: the cage terminal picker scenario exited unsuccessfully ({status}); cage.log's \
         stderr names the step. Exit 11: the app died before it was ready for input. Exit 232: \
         no shell answered after New Terminal from the palette, so the palette ran no New \
         Terminal or its terminal took no keys. Exit 233: no shell answered after `<C-w>v` in \
         T1's pane. Exit 234: no shell answered after Show Terminal's top row. Exit 235: Neovim \
         did not answer after Close Pane on the pane showing T1, so the keys still reach a \
         terminal. Exit 236: T1's or T2's shell died with that Close Pane, so closing the pane \
         ended a terminal rather than hiding it. Exit 237: no shell answered after Ctrl+` \
         opened the drawer. Exit 238: no shell answered in the drawer after Show Terminal's top \
         row. Exit 239: T2's shell outlived Kill Terminal's second row, so the kill reached no \
         terminal or another one. Exit 176: T1's or T3's shell died with that kill, so it ended \
         a terminal its row did not name. Exit 40: the app never became ready."
    );

    // --- Precondition: Close Pane left one editor window -----------------------
    let closed = closed.unwrap_or_default();
    assert_eq!(
        closed, TPK_NVIM_CLOSED,
        "{SMOKE}: after Close Pane on the pane showing T1, Neovim's (window count, \
         b:wolf_terminal_id) reads {closed:?}, want {TPK_NVIM_CLOSED:?}. Two windows mean \
         Close Pane closed none; a nonzero id means the window left shows a terminal, so E \
         never fell back when T1 left it."
    );
}
