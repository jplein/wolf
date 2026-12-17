//! The readiness prelude every scenario starts with, whose `wait_ready` and `quit_app` give
//! their exit codes, and the guard that every launch waits for readiness before its first
//! input.

use super::cage_guards::{assert_reads_every_module, read_test_sources};

/// The shell every scenario starts with: [`cage_command`] prepends it, so no
/// scenario can forget it and none defines its own copy.
///
/// The prelude's last statement, `prime_seat`, PRIMES the seat with a key-free
/// `wtype ""`, retried every `READY_INTERVAL` until it succeeds (cage may not be up
/// yet). It exits `READY_TIMEOUT_EXIT` (40) when `wtype` never succeeds within
/// `READY_TRIES` tries.
///
/// The priming is load-bearing, not a liveness probe, and so is its place before the
/// scenario's first command. Measured under `cage` 0.3.1 with GTK 4, a toplevel is
/// activated at its map only when the seat already has a keyboard. One that maps
/// first is never activated and receives no key when the later keyboard is a
/// key-free `wtype ""`, with one window or two; when the later keyboard is the first
/// to type, it activates the window and its first key is lost (the `i` of `ihello`).
/// Primed first, the window is active about 3 ms after its map and every key arrives.
/// A prime after a launch therefore races that launch's map. The seat keeps the
/// keyboard after `wtype` exits, and the app's `no-keyboard` condition waits for the
/// client to see it.
///
/// `wait_ready <pid> <died-code> <label>` polls until `$WOLF_READY_FILE` names `<pid>`.
/// The app writes it once its launch windows accept keystrokes (see
/// `notes/crates-wolf-gnome-src-decisions.md#the-readiness-file`).
///
/// It exits `<died-code>` if the app dies first, and `READY_TIMEOUT_EXIT` (40) after
/// `READY_TRIES × READY_INTERVAL` (30 s) — killing the app first, because `cage`
/// outlives its shell while a client is still connected, and a scenario with no
/// teardown trap would otherwise hang the test. There is deliberately no settle
/// after it: a keystroke lost past readiness means the predicate lacks a condition,
/// and a sleep would hide which. Comparing the pid rather than testing for the file
/// is what lets a relaunch scenario's two launches share one path, and its
/// variables are all `_ready_`-prefixed so it cannot clobber a scenario's `tries`.
///
/// `wait_launched_ready <died-code> <label>` is the wait for an app the scenario did not
/// start, such as the one a `wolf` command launches when nothing listens: it takes whatever
/// live pid the ready file names into `app_pid`, exits `<died-code>` when that pid is gone,
/// and exits 40 after the same 30 s. It is no launch line's wait, so the readiness guard
/// does not count it; the scenario that uses it owns the ordering.
///
/// `wait_file_contains <file> <needle> <label>` polls until `<file>` holds `<needle>`
/// and returns 1 after 20 s, leaving the decision to the caller.
///
/// `freeze_state <state dir> <copy dir>` copies the state database into `<copy dir>`
/// for [`frozen_window_state`], and returns 1 when `<state dir>` holds no
/// `wolf.sqlite`. It copies the `-wal` and `-shm` sidecars it finds as well, because
/// the app's connection may never checkpoint, so its committed rows can sit in the
/// `-wal` alone; SQLite replays that file when the copy is opened. The main file is
/// copied first: a checkpoint that lands between the two copies is then covered by
/// the frames the `-wal` still holds.
///
/// `quit_app <label>` ends the app `$app_pid` names, which must be the scenario
/// shell's own child because it reaps that pid with `wait`; it clears `app_pid` once
/// the app is reaped. It types a `:lua` line that clears `modified` on every buffer,
/// then `:WolfQuitApplication`, which is `Coordinator::quit`: it ends
/// the app however many tabs and windows are open, where `:qa` closes only its own tab
/// and Quit asks about unsaved changes (`specs/application-state.md` §9). The discard
/// clears exactly what Quit's check reads (`first_unsaved` in `runtime/nvim/init.lua`),
/// and unlike `:bufdo set nomodified` or `:wa` it leaves the panes and files a save
/// records alone. It reaches only the Neovim of the tab the keys go to, so a
/// modified buffer in another tab still refuses the quit; it does not retry, since a
/// refused quit and a slow one look the same until the budget runs out.
///
/// It exits `QUIT_APP_TIMEOUT_EXIT` (241), killing the app first as `wait_ready`
/// does, when the app outlives `QUIT_APP_TRIES × QUIT_APP_INTERVAL` (15 s), and
/// `QUIT_APP_STATUS_EXIT` (242) when it exits non-zero; [`QUIT_APP_EXITS`] spells both
/// out for a failure message. Its variables are `QUIT_APP_`- and `_quit_`-prefixed so
/// that it cannot clobber a scenario's `QUIT_TRIES`, `tries` or `rc`. A scenario must
/// not use it when its subject is a quit or close route, or when its keys are in a
/// terminal pane, where the typed lines would reach a shell.
pub(crate) const READINESS_PRELUDE: &str = r#"
# A non-interactive bash as sh drops an inherited PS1, so a terminal smoke's prompt
# arrives as SMOKE_PS1 and is exported here for the shells the app starts.
if [ -n "${SMOKE_PS1:-}" ]; then PS1=$SMOKE_PS1; export PS1; fi

READY_TRIES=600
READY_INTERVAL=0.05
READY_TIMEOUT_EXIT=40

prime_seat() {
    _ready_n=0
    until wtype "" >/dev/null 2>&1; do
        _ready_n=$((_ready_n + 1))
        if [ "$_ready_n" -ge "$READY_TRIES" ]; then
            echo "prelude: wtype could not prime the seat's keyboard within $READY_TRIES x ${READY_INTERVAL}s" >&2
            echo "  (no wtype on PATH, or cage never came up)" >&2
            exit "$READY_TIMEOUT_EXIT"
        fi
        sleep "$READY_INTERVAL"
    done
}

wait_ready() {
    _ready_n=0
    while [ "$_ready_n" -lt "$READY_TRIES" ]; do
        if ! kill -0 "$1" 2>/dev/null; then
            echo "$3 (pid $1) exited before it was ready for input" >&2
            exit "$2"
        fi
        _ready_got=
        read -r _ready_got 2>/dev/null <"$WOLF_READY_FILE" || true
        if [ "$_ready_got" = "$1" ]; then
            return 0
        fi
        _ready_n=$((_ready_n + 1))
        sleep "$READY_INTERVAL"
    done
    echo "$3: $WOLF_READY_FILE did not name pid $1 within $READY_TRIES x ${READY_INTERVAL}s;" >&2
    echo "  the app's 'wolf-ready:' stderr lines name the last unmet condition" >&2
    kill "$1" 2>/dev/null || true
    exit "$READY_TIMEOUT_EXIT"
}

# For an app the scenario did not start, such as one the wolf command launched: polls until
# the ready file names a live pid, and leaves it in app_pid. $1 is the exit code, $2 a label.
wait_launched_ready() {
    _ready_n=0
    while [ "$_ready_n" -lt "$READY_TRIES" ]; do
        _ready_got=
        read -r _ready_got 2>/dev/null <"$WOLF_READY_FILE" || true
        if [ -n "$_ready_got" ]; then
            if kill -0 "$_ready_got" 2>/dev/null; then
                app_pid=$_ready_got
                return 0
            fi
            echo "$2: $WOLF_READY_FILE names pid $_ready_got, which is not alive" >&2
            exit "$1"
        fi
        _ready_n=$((_ready_n + 1))
        sleep "$READY_INTERVAL"
    done
    echo "$2: no app wrote $WOLF_READY_FILE within $READY_TRIES x ${READY_INTERVAL}s" >&2
    exit "$READY_TIMEOUT_EXIT"
}

FILE_CONTAINS_TRIES=200
FILE_CONTAINS_INTERVAL=0.1

wait_file_contains() {
    _wfc_n=0
    while [ "$_wfc_n" -lt "$FILE_CONTAINS_TRIES" ]; do
        if [ -s "$1" ] && grep -qF -- "$2" "$1"; then
            return 0
        fi
        _wfc_n=$((_wfc_n + 1))
        sleep "$FILE_CONTAINS_INTERVAL"
    done
    echo "$3: timed out waiting for $1 to contain $2" >&2
    return 1
}

freeze_state() {
    if [ ! -s "$1/wolf.sqlite" ]; then
        return 1
    fi
    mkdir -p "$2"
    rm -f "$2/wolf.sqlite" "$2/wolf.sqlite-wal" "$2/wolf.sqlite-shm"
    for _fs_name in wolf.sqlite wolf.sqlite-wal wolf.sqlite-shm; do
        if [ -e "$1/$_fs_name" ]; then
            cp "$1/$_fs_name" "$2/$_fs_name"
        fi
    done
}

QUIT_APP_TRIES=300
QUIT_APP_INTERVAL=0.05
QUIT_APP_TIMEOUT_EXIT=241
QUIT_APP_STATUS_EXIT=242

quit_app() {
    wtype -- ":lua for _, b in ipairs(vim.api.nvim_list_bufs()) do pcall(vim.api.nvim_set_option_value, 'modified', false, { buf = b }) end"
    wtype -k Return
    wtype -- ":WolfQuitApplication"
    wtype -k Return
    _quit_n=0
    while kill -0 "$app_pid" 2>/dev/null; do
        if [ "$_quit_n" -ge "$QUIT_APP_TRIES" ]; then
            echo "$1: the app (pid $app_pid) was still alive $QUIT_APP_TRIES x ${QUIT_APP_INTERVAL}s after :WolfQuitApplication;" >&2
            echo "  no Neovim got the keys, or a modified buffer in a tab they did not reach refused the quit" >&2
            kill "$app_pid" 2>/dev/null || true
            exit "$QUIT_APP_TIMEOUT_EXIT"
        fi
        _quit_n=$((_quit_n + 1))
        sleep "$QUIT_APP_INTERVAL"
    done
    _quit_rc=0
    wait "$app_pid" || _quit_rc=$?
    if [ "$_quit_rc" -ne 0 ]; then
        echo "$1: the app (pid $app_pid) exited $_quit_rc after :WolfQuitApplication, not 0" >&2
        exit "$QUIT_APP_STATUS_EXIT"
    fi
    app_pid=
}

# Last, so the seat has a keyboard before the scenario's first command can map a window.
prime_seat
"#;

/// A failure-message fragment naming the exit codes of the prelude's `quit_app`. It
/// must match [`READINESS_PRELUDE`]'s `QUIT_APP_TIMEOUT_EXIT` and
/// `QUIT_APP_STATUS_EXIT` assignments.
pub(crate) const QUIT_APP_EXITS: &str =
    "Exit 241: the app was still alive after `quit_app`'s wait on \
     `:WolfQuitApplication`: no Neovim got the keys, or a modified buffer in a tab they did not \
     reach refused the quit. Exit 242: it exited non-zero after that quit; suspect a panic in \
     `Coordinator::quit` or in a window's close.";

/// The head of a launch line: a double quote and a `$`, as in `"$WOLF_BIN" &`.
///
/// This and the six needles below are assembled from fragments for the reason
/// [`CAGE_SPAWN_NEEDLE`] is: [`every_launch_waits_for_readiness_before_its_first_input`]
/// scans this binary's own sources, so a needle spelled contiguously could match the
/// line that declares it.
const LAUNCH_HEAD: &str = concat!("\"", "$");

/// The start of the readiness call that must follow every launch.
const READY_CALL_NEEDLE: &str = concat!("wait_ready", " \"$app_pid\"");

/// The start of `wait_ready`'s definition. Matched only at the start of a trimmed
/// line, because the pointer helper's `hwait_ready() {` contains this text.
const READY_DEF_NEEDLE: &str = concat!("wait_", "ready() {");

/// The loop line of the bare `if wtype "" …` launch probe, matched as a whole
/// trimmed line. `wtype ""` itself legitimately appears inside the prelude's priming
/// step, so the bare command is not the needle.
const OLD_PROBE_LINE: &str = concat!("if wtype ", "\"\"", " >/dev/null 2>&1; then");

/// The line that closes every scenario's raw string.
const RAW_STRING_END: &str = concat!("\"", "#;");

/// The end of the line that opens a scenario's raw string, used only to name the
/// scenario in a failure message.
const RAW_STRING_OPEN: &str = concat!("r", "#\"");

/// The first command of each kind of input or capture a scenario sends. A launch's
/// readiness wait must come before the first of these.
const FIRST_INPUT_HEADS: [&str; 4] = ["wtype", "hsend", "hstep", "grim"];

/// The number of launch lines this binary's sources hold, counted against them: every
/// `"$WOLF_BIN" &` in a scenario plus the packaged plugins smoke's `"$app_bin" &`.
/// A floor rather than an exact count, so a new smoke does not have to edit it;
/// deleting a smoke does.
const EXPECT_MIN_LAUNCH_SITES: usize = 62;

/// The line that captures a launch's pid, matched as a whole trimmed line. Every
/// launch line is followed by one, and every one is followed by the readiness call.
const PID_CAPTURE_LINE: &str = concat!("app_pid", "=$!");

/// Whether `line` launches the app: trimmed and with a trailing ` &` removed, it is
/// a single quoted expansion such as `"$WOLF_BIN"`.
fn is_launch_line(line: &str) -> bool {
    let trimmed = line.trim();
    let command = trimmed.strip_suffix(" &").unwrap_or(trimmed);
    command.len() > LAUNCH_HEAD.len()
        && command.starts_with(LAUNCH_HEAD)
        && command.ends_with('"')
        && !command.contains(' ')
}

/// Whether `line` is a shell command rather than a blank line or a `#` comment.
fn is_shell_command(line: &str) -> bool {
    let trimmed = line.trim();
    !trimmed.is_empty() && !trimmed.starts_with('#')
}

/// The scenario const enclosing the 0-based line `index`, for failure messages:
/// the name of the nearest preceding `const NAME: &str = r#"` line, and its 1-based
/// line number.
fn enclosing_scenario(lines: &[&str], index: usize) -> String {
    lines[..index]
        .iter()
        .enumerate()
        .rev()
        .find(|(_, line)| line.trim_end().ends_with(RAW_STRING_OPEN))
        .map_or_else(
            || "no enclosing raw string found".to_owned(),
            |(i, line)| {
                let trimmed = line.trim();
                let name = trimmed
                    .strip_prefix("const ")
                    .and_then(|rest| rest.split(':').next())
                    .unwrap_or(trimmed);
                format!("{name}, opened at line {}", i + 1)
            },
        )
}

/// Enforces mechanically that every launch in every scenario waits for the app's
/// readiness file before its first input, with no fixed sleep standing in for it.
///
/// ## What it checks
///
/// - **Every launch line is followed by `wait_ready "$app_pid"`** before the first
///   line that starts with `wtype`, `hsend`, `hstep` or `grim`, the next launch, or
///   the end of the scenario's raw string. A launch line is one whose trimmed form,
///   minus a trailing ` &`, is a single quoted expansion (`"$WOLF_BIN"`,
///   `"$app_bin"`).
/// - **Nothing sleeps between the launch and that `wait_ready`.** A sleep there is a
///   fixed launch budget standing in for the readiness file, and on a loaded host it
///   is either too short or wasted.
/// - **There are at least [`EXPECT_MIN_LAUNCH_SITES`] launch lines**, so a matcher
///   that stops recognizing launches cannot pass by checking none.
/// - **`wait_ready` is defined exactly once, inside [`READINESS_PRELUDE`]**, so no
///   scenario shadows it with a copy that does not read `WOLF_READY_FILE`.
/// - **The bare `if wtype "" …` probe loop appears nowhere.** It returns as soon as
///   cage accepts a virtual keyboard, before the window maps, and leaves the scenario
///   to type after a fixed settle: the budget this guard exists to keep out.
/// - **The first command after every `app_pid=$!` is `wait_ready "$app_pid"`**, with
///   only blank and `#` comment lines between. The first check's scan stops only at a
///   line that itself starts with an input command, so a scenario helper that wraps
///   input (`fill_buffer`, `probe_winnr`, `wv_chord`, `quit_app`) run before the
///   wait would slip past it.
/// - **There are exactly as many `app_pid=$!` lines as recognised launch lines.**
///   Every launch captures its pid, so a surplus capture is a launch the matcher
///   misses, such as `"$WOLF_BIN" 2>"$LOG" &`, which every other check here then
///   skips. The floor alone catches that only while no new smoke has raised the
///   count above it. This runs before the floor check, so its more specific message
///   is the one a reader sees.
///
/// ## What it deliberately does not cover
///
/// The two-window smoke's mid-run New Window is not a launch line, and the
/// readiness file is written once per process, so nothing here could hold it to a
/// readiness wait; its settles stay. A Neovim restart inside a running app is the
/// same case. The `#[ignore]`d packaged smokes launch through [`cage_command`] too,
/// so their launch lines are checked and counted like any other.
///
/// ## The premise
///
/// The guard reads text, so it trusts that each scenario's launches and inputs are
/// lines of its raw string in execution order. The pointer smokes are the one
/// place where that needs care: their launch and `wait_ready` sit in
/// [`POINTER_PREAMBLE`], whose raw string ends before any body's `hsend`, so the
/// scan stops at that raw string's end rather than reading into the body.
///
/// Pure: no compositor, no cage slot, no environment, no subprocess.
#[test]
fn every_launch_waits_for_readiness_before_its_first_input() {
    let sources = read_test_sources("smoke_headless");
    assert_reads_every_module(
        "every_launch_waits_for_readiness_before_its_first_input",
        &sources,
    );

    let mut launch_sites = Vec::new();
    let mut capture_count = 0;
    let mut unpaired_captures = Vec::new();
    let mut missing_wait = Vec::new();
    let mut sleep_before_wait = Vec::new();
    let mut capture_not_followed_by_wait = Vec::new();
    let mut definitions = Vec::new();
    let mut old_probes = Vec::new();
    for source in &sources {
        let file = source.path.as_str();
        let lines: Vec<&str> = source.text.lines().collect();

        let launches: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| is_launch_line(line))
            .map(|(i, _)| i)
            .collect();
        let pid_captures: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.trim() == PID_CAPTURE_LINE)
            .map(|(i, _)| i)
            .collect();
        launch_sites.extend(launches.iter().map(|i| format!("{file}:{}", i + 1)));
        capture_count += pid_captures.len();

        unpaired_captures.extend(
            pid_captures
                .iter()
                .filter(|&&capture| {
                    !lines[..capture]
                        .iter()
                        .rev()
                        .find(|line| is_shell_command(line))
                        .is_some_and(|line| is_launch_line(line))
                })
                .map(|&capture| {
                    let context = enclosing_scenario(&lines, capture);
                    format!("{file} line {} ({context})", capture + 1)
                }),
        );

        for &launch in &launches {
            let window_end = lines[launch + 1..]
                .iter()
                .position(|line| {
                    let trimmed = line.trim();
                    trimmed == RAW_STRING_END
                        || is_launch_line(line)
                        || FIRST_INPUT_HEADS
                            .iter()
                            .any(|head| trimmed.starts_with(head))
                })
                .map_or(lines.len(), |offset| launch + 1 + offset);
            let context = enclosing_scenario(&lines, launch);
            let stopped_at = lines
                .get(window_end)
                .map_or("end of file", |line| line.trim());

            let Some(ready) =
                (launch + 1..window_end).find(|&i| lines[i].trim().starts_with(READY_CALL_NEEDLE))
            else {
                missing_wait.push(format!(
                    "{file} line {} ({context}): `{}` reaches line {} (`{stopped_at}`) with no \
                     `{READY_CALL_NEEDLE}` in between",
                    launch + 1,
                    lines[launch].trim(),
                    window_end + 1
                ));
                continue;
            };
            for (i, line) in lines.iter().enumerate().take(ready).skip(launch + 1) {
                if line.trim().starts_with("sleep") {
                    sleep_before_wait.push(format!(
                        "{file} line {} ({context}): `{}` between the launch at line {} and its \
                         `{READY_CALL_NEEDLE}` at line {}",
                        i + 1,
                        line.trim(),
                        launch + 1,
                        ready + 1
                    ));
                }
            }
        }

        capture_not_followed_by_wait.extend(pid_captures.iter().filter_map(|&capture| {
            let next = lines[capture + 1..]
                .iter()
                .enumerate()
                .find(|(_, line)| is_shell_command(line))
                .map(|(offset, line)| (capture + 1 + offset, line.trim()));
            let context = enclosing_scenario(&lines, capture);
            match next {
                Some((_, line)) if line.starts_with(READY_CALL_NEEDLE) => None,
                Some((i, line)) => Some(format!(
                    "{file} line {} ({context}): `{PID_CAPTURE_LINE}` is followed at line {} \
                     by `{line}`",
                    capture + 1,
                    i + 1
                )),
                None => Some(format!(
                    "{file} line {} ({context}): `{PID_CAPTURE_LINE}` is followed by no \
                     command at all",
                    capture + 1
                )),
            }
        }));

        definitions.extend(
            lines
                .iter()
                .enumerate()
                .filter(|(_, line)| line.trim().starts_with(READY_DEF_NEEDLE))
                .map(|(i, _)| format!("{file}:{}", i + 1)),
        );

        old_probes.extend(
            lines
                .iter()
                .enumerate()
                .filter(|(_, line)| line.trim() == OLD_PROBE_LINE)
                .map(|(i, _)| format!("{file} line {} ({})", i + 1, enclosing_scenario(&lines, i))),
        );
    }

    assert_eq!(
        capture_count,
        launch_sites.len(),
        "found {} `{PID_CAPTURE_LINE}` lines but {} recognised launch lines. Every launch \
         captures its pid, so a surplus capture is a launch the matcher no longer recognises \
         (a `\"$WOLF_BIN\" &` reworded, e.g. `\"$WOLF_BIN\" 2>\"$LOG\" &`), and every other check \
         here skips it: that launch could type before readiness and stay green. A surplus launch \
         is one whose pid is never captured, so its `wait_ready` waits on another launch's pid \
         or on none. Captures whose preceding command is not a recognised launch: [{}]. Launch \
         lines found: {:?}",
        capture_count,
        launch_sites.len(),
        unpaired_captures.join(", "),
        launch_sites
    );

    assert!(
        launch_sites.len() >= EXPECT_MIN_LAUNCH_SITES,
        "found {} launch lines, expected at least {EXPECT_MIN_LAUNCH_SITES}. Either a smoke was \
         deleted (lower EXPECT_MIN_LAUNCH_SITES to the new count) or the launch matcher no \
         longer recognizes this binary's launches (a `\"$WOLF_BIN\" &` reworded, e.g. with a \
         redirect), in which case every check below is checking fewer launches than exist. \
         Launch lines found: {:?}",
        launch_sites.len(),
        launch_sites
    );

    assert!(
        missing_wait.is_empty(),
        "{} launch(es) send input, capture, relaunch or end the scenario without first calling \
         `{READY_CALL_NEEDLE}`. Such a scenario types into a window that may not have mapped, \
         bound a keyboard or finished its restore, which is the lost-first-keystroke failure \
         `window_renders_typed_text_under_cage` documents as signature (a); it passes or fails \
         with the host's load. Add `{READY_CALL_NEEDLE} <died-code> \"<label>\"` straight after \
         `app_pid=$!`:\n{}",
        missing_wait.len(),
        missing_wait.join("\n")
    );
    assert!(
        sleep_before_wait.is_empty(),
        "{} sleep(s) sit between a launch and its readiness wait. That is a fixed launch \
         budget standing in for `wait_ready`: on an idle host it is time wasted, and it implies \
         a margin the readiness file is meant to make unnecessary. Delete the sleep; if a first \
         key is still lost, the app's readiness predicate lacks a condition:\n{}",
        sleep_before_wait.len(),
        sleep_before_wait.join("\n")
    );

    assert!(
        capture_not_followed_by_wait.is_empty(),
        "{} launch(es) run a command between capturing the pid and `{READY_CALL_NEEDLE}`. The \
         first-input scan above stops only at a line that itself starts with wtype, hsend, hstep \
         or grim, so a scenario helper that wraps input (fill_buffer, probe_winnr, wv_chord, \
         quit_app, ...) placed here sends keys or a capture the scan never sees, into a window \
         that may not accept keystrokes yet. Move `{READY_CALL_NEEDLE} <died-code> \"<label>\"` \
         to the first command after `{PID_CAPTURE_LINE}`; only blank and comment lines may sit \
         between them:\n{}",
        capture_not_followed_by_wait.len(),
        capture_not_followed_by_wait.join("\n")
    );

    assert_eq!(
        definitions.len(),
        1,
        "expected exactly one line starting `{READY_DEF_NEEDLE}` in this binary's sources, the \
         one in READINESS_PRELUDE; found it at {definitions:?}. Zero means the prelude's \
         definition was renamed or reformatted, so this check no longer sees it (and a \
         scenario calling `wait_ready` would exit 127). More than one means a scenario defines \
         its own, which shadows the prelude's for that scenario and need not wait for \
         WOLF_READY_FILE at all."
    );
    let prelude_definitions = READINESS_PRELUDE
        .lines()
        .filter(|line| line.trim().starts_with(READY_DEF_NEEDLE))
        .count();
    assert_eq!(
        prelude_definitions, 1,
        "the one `{READY_DEF_NEEDLE}` definition ({definitions:?}) must be the one in \
         READINESS_PRELUDE, which cage_command prepends to every scenario; READINESS_PRELUDE \
         holds {prelude_definitions}. A definition living in a single scenario leaves every \
         other scenario's `wait_ready` call undefined (exit 127)."
    );

    assert!(
        old_probes.is_empty(),
        "the bare launch-probe loop line `{OLD_PROBE_LINE}` appears at: {}. That loop \
         returns as soon as cage accepts a virtual keyboard, which is before the window maps, \
         and leaves the scenario to rely on a fixed settle. Use `{READY_CALL_NEEDLE} \
         <died-code> \"<label>\"` instead; the prelude already primes the seat with a \
         key-free `wtype \"\"` before the scenario's first command.",
        old_probes.join(", ")
    );
}
