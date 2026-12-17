//! The pointer-injection harness: [`POINTER_PREAMBLE`], which every pointer scenario's body
//! follows, the output-resize fragment, and the helpers that run a pointer scenario and
//! report its exit.

use super::*;

/// Width, in characters, of every line the `:put` fixture writes. See the
/// `fill_buffer` comment in [`POINTER_PREAMBLE`] for the three empirical
/// constraints that pin this number.
pub(crate) const FIXTURE_LINE_WIDTH: i64 = 30;

/// The `<linux/input-event-codes.h>` `BTN_LEFT` code, as the helper's `press` /
/// `release` grammar takes it. Passed into every pointer scenario as `$BTN_LEFT` so
/// this const is the single source of truth rather than a `272` retyped four times.
pub(crate) const POINTER_BUTTON_LEFT: &str = "272";

/// Name, under the smoke's temp cwd, of the FIFO the scenario writes helper commands
/// into.
pub(crate) const POINTER_CMD_FIFO_NAME: &str = "wolf-pointer.fifo";

/// Name, under the smoke's temp cwd, of the file the helper's STDOUT (`ready …`,
/// `ok <n>`, `err <n> …`) is redirected to. The scenario polls it for acks.
pub(crate) const POINTER_ACK_NAME: &str = "wolf-pointer.ack";

/// Name, under the smoke's temp cwd, of the file the helper's STDERR is redirected
/// to. Every scenario `exit` echoes it, and the Rust side prints it in the
/// cage-status failure message.
const POINTER_HELPER_ERR_NAME: &str = "wolf-pointer.err";

/// Name, under the smoke's temp cwd, of the file the scenario copies the helper's
/// `ready extents=<W>x<H> …` line into, so the Rust side can assert every injected
/// point really is inside the compositor's reported output rather than assuming it.
const POINTER_READY_NAME: &str = "wolf-pointer.ready";

/// Everything the pointer scenarios have in common, as one `sh` fragment:
/// the teardown trap, the command FIFO, the `wolf-pointer-inject` helper, the
/// poll-for-ack protocol, the readback-file poll, the buffer fixture, the app
/// launch + readiness wait, and one initial in-pane `motion`.
///
/// This is a DELIBERATE deviation from this binary's "one self-contained scenario
/// const per smoke" style. The preamble is ~90 lines of FIFO / ack / poll plumbing,
/// and a copy per smoke would be a place per smoke to fix a poll bug — the exact
/// shape that lets a harness rot in all but one of its instances unnoticed. Each smoke's own
/// body is still a self-contained const; [`pointer_scenario`] concatenates them.
///
/// ## Ordering: helper FIRST, then the app
///
/// The helper is started and confirmed `ready` BEFORE `"$WOLF_BIN"` launches, so the
/// seat already carries `WL_SEAT_CAPABILITY_POINTER` when GTK does its first
/// `wl_seat` roundtrip and calls `get_pointer` at bind time. MEASURED under cage:
/// the seat trace shows `wl_seat#3.capabilities(3)` -> `get_pointer` at bind time,
/// dropping to `2` only when the helper quits, and the GTK client received
/// `wl_pointer#21.enter(…, 640.0, 360.0)` followed by real
/// `wl_pointer#21.button(…, 272, 1)` / `(…, 272, 0)` events. Mid-session capability
/// appearance also works, so this ordering is belt-and-braces rather than a known
/// requirement — but it removes an entire class of question from every failure
/// diagnosis at zero cost.
///
/// ## Teardown: helper, app, cage
///
/// `cleanup` kills the HELPER first — it is the only process that can still inject —
/// so the app's shutdown never races a pointer event; then the app; then the
/// scenario returns and cage exits with its child. The trap is installed before
/// anything is started, so every `exit NN` below runs it.
///
/// ## Exit codes (following the `COLON_QA_SCENARIO` precedent)
///
/// * `11` — the app died before it was ready for input.
/// * `12` — the helper never became ready.
/// * `13` — a helper command was not acked within budget.
/// * `14` — a Neovim readback file never appeared.
/// * `15` — the helper died mid-scenario.
/// * `40` — the app never became ready for input ([`READINESS_PRELUDE`]).
///
/// Every code above but `11` and `40` echoes a one-line reason AND the helper's
/// stderr, because when the helper is the failing party its own message ("no
/// `zwlr_virtual_pointer_manager_v1` in the registry", "more than one `wl_output`") is
/// the whole diagnosis. `11` and `40` come from the shared `wait_ready`, which echoes
/// its own reason only: neither is about the helper.
pub(crate) const POINTER_PREAMBLE: &str = r#"
set -eu

# SETTLE is the settle between steps; see SCENARIO.
WAIT_INTERVAL=0.2
SETTLE=1.0
# How many WAIT_INTERVAL polls to allow for a helper line (`ready ...` or `ok <n>`).
ACK_TRIES=75
# How many WAIT_INTERVAL polls to allow for a readback file the captive Neovim
# writes. Larger than ACK_TRIES: an ack is one compositor roundtrip, whereas a
# readback needs wtype -> GTK -> nvim_input -> Ex execution -> writefile.
FILE_TRIES=100
# Pause between two injected pointer events that belong to the SAME gesture; see
# `hstep`. A timing knob only -- no assertion depends on its value.
POINTER_STEP=0.2

# ---------------------------------------------------------------------------
# Teardown, installed BEFORE anything is started so every `exit NN` below runs it.
#
# The helper dies FIRST: it is the only process that can still inject, so killing
# it first means the app's shutdown is never racing a pointer event. Belt and
# braces, the helper also exits on stdin EOF and on a failed wl_display_roundtrip,
# so an orphan reaps itself when cage tears the socket down.
cleanup() {
    set +e
    if [ -n "${helper_pid:-}" ]; then
        kill "$helper_pid" 2>/dev/null
        wait "$helper_pid" 2>/dev/null
    fi
    if [ -n "${app_pid:-}" ]; then
        kill "$app_pid" 2>/dev/null
        wait "$app_pid" 2>/dev/null
    fi
}
trap cleanup EXIT INT TERM HUP

# ---------------------------------------------------------------------------
# The command channel.
#
# CMD_FIFO / ACK_FILE / HELPER_ERR / READY_FILE are absolute paths handed in by the
# Rust side, all under this run's fresh temp cwd.
mkfifo "$CMD_FIFO"

# Start the helper BEFORE the app (see this const's doc comment). Its stdout
# carries the readiness line and the acks; its stderr carries diagnostics that
# every failure path below echoes.
wolf-pointer-inject < "$CMD_FIFO" > "$ACK_FILE" 2> "$HELPER_ERR" &
helper_pid=$!

# Open the WRITE end of the FIFO and keep fd 3 open for the WHOLE scenario. This
# is load-bearing, not tidiness: without it every `printf ... > "$CMD_FIFO"` would
# open and then CLOSE the FIFO, handing the helper a spurious EOF after the first
# command, and the helper exits on EOF by design.
#
# This `exec` is also what unblocks the helper: its own `< "$CMD_FIFO"` blocks
# until a writer appears. Readiness must therefore be polled AFTER this line.
# (If `wolf-pointer-inject` were missing from PATH entirely this would block
# forever -- which is why `require_smoke_env` checks for it before we get here.)
exec 3>"$CMD_FIFO"

# 1-based command counter; the helper acks `ok <seq>` counting non-blank lines.
seq=0

# True (exit 0) when the helper is no longer running.
hdead() {
    if kill -0 "$helper_pid" 2>/dev/null; then
        return 1
    fi
    return 0
}

# Poll the helper's stdout for its readiness line, then copy that line into
# READY_FILE so the Rust side can read the AUTHORITATIVE output extents rather
# than assuming 1280x720 (which is wlroots' headless default, not a contract).
hwait_ready() {
    t=0
    while [ "$t" -lt "$ACK_TRIES" ]; do
        if grep -q '^ready ' "$ACK_FILE" 2>/dev/null; then
            grep '^ready ' "$ACK_FILE" > "$READY_FILE" || true
            return 0
        fi
        if hdead; then
            echo "wolf-gnome pointer smoke: wolf-pointer-inject exited before printing its readiness line." >&2
            echo "  Its exit code names the cause (3 = cage does not advertise zwlr_virtual_pointer_manager_v1," >&2
            echo "  4 = no wl_seat, 5 = no wl_output, 6 = more than one output, 7 = zero extents)." >&2
            echo "  wolf-pointer-inject stderr follows:" >&2
            cat "$HELPER_ERR" >&2
            exit 15
        fi
        t=$((t + 1))
        sleep "$WAIT_INTERVAL"
    done
    echo "wolf-gnome pointer smoke: wolf-pointer-inject never printed 'ready ...' within budget." >&2
    echo "  Check stdout buffering FIRST: without setbuf(stdout, NULL) the readiness line never" >&2
    echo "  reaches a redirected stdout and this poll can only time out." >&2
    echo "  wolf-pointer-inject stderr follows:" >&2
    cat "$HELPER_ERR" >&2
    exit 12
}

# Send one command to the helper and BLOCK until it is acked.
#
# The ack is printed only after a wl_display_roundtrip, so it means "the compositor
# has processed this event", not "the bytes left our buffer" -- that is what makes
# this poll meaningful rather than cosmetic. (`quit` is the one exception: its ack
# follows a flush + disconnect, because a roundtrip during teardown would race the
# compositor and produce a spurious exit 8.)
hsend() {
    seq=$((seq + 1))
    printf '%s\n' "$*" >&3
    t=0
    while [ "$t" -lt "$ACK_TRIES" ]; do
        if grep -qx "ok $seq" "$ACK_FILE" 2>/dev/null; then
            return 0
        fi
        if hdead; then
            # Re-check the ack before declaring death: `quit` prints its ack and
            # then exits, so a liveness check alone would race a perfectly normal
            # teardown into a spurious exit 15.
            if grep -qx "ok $seq" "$ACK_FILE" 2>/dev/null; then
                return 0
            fi
            echo "wolf-gnome pointer smoke: wolf-pointer-inject died while handling command #$seq ($*)." >&2
            echo "  wolf-pointer-inject stderr follows:" >&2
            cat "$HELPER_ERR" >&2
            exit 15
        fi
        t=$((t + 1))
        sleep "$WAIT_INTERVAL"
    done
    echo "wolf-gnome pointer smoke: command #$seq ($*) was never acked within budget." >&2
    echo "  The ack follows a wl_display_roundtrip, so a missing ack means the compositor" >&2
    echo "  never processed the event." >&2
    echo "  wolf-pointer-inject stderr follows:" >&2
    cat "$HELPER_ERR" >&2
    exit 13
}

# `hsend`, then pace before the next pointer event of the SAME gesture.
#
# LOAD-BEARING, and the reason is NEOVIM'S API rather than anything in GTK or in
# this repo. `nvim_input_mouse(button, action, modifier, grid, row, col)` transports
# only the BUTTON CODE through the typeahead; the POSITION rides on the globals
# `mouse_grid` / `mouse_row` / `mouse_col`, which the API handler overwrites the
# moment the call is serviced. Two calls serviced before nvim's main loop has
# CONSUMED the first key therefore both resolve at the SECOND call's position.
#
# MEASURED against the Linux flake's nvim 0.12.6, three back-to-back calls (press at
# one cell, drag and release at another):
#
#     rapid : visualmode="" marks="0 0 0 0" cursor=<the RELEASE cell>
#     paced : visualmode="v" marks=<press cell>..<release cell>
#
# `hsend` acks after one compositor roundtrip and GTK hands a whole button/motion
# group to the app in a single main-loop iteration, so an unpaced press -> drag ->
# release reaches nvim ~0.4 ms apart, collapses onto ONE cell, and Neovim never
# enters visual mode at all -- intermittently, depending on whether its loop happened
# to drain in between. A real drag is spread over tens of milliseconds; this restores
# that, and it also stops GDK's motion compression from folding the intermediate
# waypoints into a single `drag-update`.
#
# This is a PACING knob, not a weakening: every assertion downstream is unchanged and
# still exact.
hstep() {
    hsend "$@"
    sleep "$POINTER_STEP"
}

# Poll for a readback file the captive Neovim writes. This replaces every
# assertion-bearing sleep: nothing downstream may read a file we merely hope is
# there. Returns non-zero on timeout so the caller decides what that means.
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
    echo "wolf-gnome pointer smoke: readback file $f never appeared (or stayed empty)." >&2
    echo "  wolf-pointer-inject stderr follows:" >&2
    cat "$HELPER_ERR" >&2
    return 1
}

# Fill the startup buffer with 200 lines of exactly 30 characters and park the
# viewport at the top. Used by the click, drag and scroll bodies; the wedge and
# crash-button bodies open real files instead.
#
# THREE EMPIRICAL CONSTRAINTS, all load-bearing:
#
#  * The lines must be 30 CHARACTERS wide -- not 1, and not 5. This is the trap
#    `crates/wolf-gnome/tests/mouse_nvim.rs` documents: `:put =range(1,200)` yields
#    ONE-character lines, so a click at column N clamps to end-of-line and the
#    exact-column assertion silently degenerates into "the cursor is at the end of
#    a short line", which is true no matter where the click landed.
#  * The lines must be NARROWER THAN THE PANE IN CELLS. This trap is NEW --
#    mouse_nvim.rs never renders, so it never met it. `runtime/nvim/init.lua` sets
#    `opt.wrap = true` and `opt.linebreak = true`, so any line wider than the pane
#    soft-wraps and SCREEN ROW STOPS CORRESPONDING TO BUFFER LINE -- the very
#    correspondence every assertion here rests on. MEASURED at WOLF_FONT_PT=28:
#    winwidth(0) = 45, so 30 characters leaves 15 columns of margin. The click and
#    drag bodies read winwidth(0)/winheight(0) back and the Rust side asserts on
#    them, so a future narrowing fails loudly. If the pane ever narrows below ~35
#    columns this FIXTURE must shrink -- never the assertion.
#  * A literal double quote must NOT appear in any Vimscript typed here. Under
#    `:put =<expr>` Neovim treats a `"` as the start of an Ex comment and strips it
#    BEFORE evaluating the expression (`E115: Missing quote`), so the buffer is
#    never filled. Every string below is SINGLE-quoted, with '' for an embedded
#    single quote. That also removes all shell-quoting and Rust-escaping noise,
#    since these scenarios are r#-raw strings interpolated into double-quoted sh
#    words.
#
# `:1delete` drops the empty line 1 that `:put` leaves above the inserted text, so
# every visible row carries 30 characters; `:1` parks topline at 1. Neither word
# collides with init.lua's `cnoreabbrev` set, which fires only on a whole-line
# exact match.
fill_buffer() {
    wtype -- ":put =map(range(1,200), 'printf(''%03d'', v:val) . repeat(''x'', 27)')"
    wtype -k Return
    sleep "$SETTLE"
    wtype -- ":1delete"
    wtype -k Return
    sleep "$SETTLE"
    wtype -- ":1"
    wtype -k Return
    sleep "$SETTLE"
}

# ---------------------------------------------------------------------------
# Bring the helper up, THEN the app.
hwait_ready

# Launch the real app in the background; remember its pid.
"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome pointer smoke"

# One initial in-pane motion, so wl_pointer.enter and a first motion are delivered
# before anything depends on them. This is also the position `record_pointer`
# stores for the scroll handler, which GTK's coordinate-less `scroll` signal has no
# other way to learn.
hsend motion "$PROBE_X" "$PROBE_Y"
sleep "$SETTLE"
"#;

/// The shell function a window-resize smoke resizes the window with, as one `sh` fragment
/// placed before its body: `resize_output <w> <h> <no-output-code> <never-current-code>`.
///
/// It resizes the headless OUTPUT, not the window. cage's `view_position` maximizes every
/// parentless toplevel to the output layout's box, on map and on every layout change, so
/// nothing can give the toplevel a size of its own, and an output mode change is what
/// reconfigures it. The function takes the output's name from the first line of
/// `wlr-randr`'s listing rather than assuming `HEADLESS-1`, sets the custom mode, and polls
/// the listing until the `<w>x<h> px` line says `current`. It then sleeps `RESIZE_SETTLE`,
/// which covers the toplevel's configure, the grid resizes and Neovim's answer.
///
/// **No pointer event may follow a resize.** The pointer helper's extents and every pixel model
/// here, [`PANE_ORIGIN_X_EXPECTED`], [`OVERLAY_ORIGIN_Y_EXPECTED`], `drawer_strip_edges`
/// and `tree_handle_x`, hold at the launch size only, so a press after a resize lands on
/// whatever is there instead. `hsend quit` is not a pointer event.
///
/// It reads `WAIT_INTERVAL` and `ACK_TRIES` from [`POINTER_PREAMBLE`], which runs first.
///
/// ## Exit codes
///
/// Each smoke passes two codes of its own band:
///
/// * the third argument: `wlr-randr` lists no output, or refused the mode;
/// * the fourth: the listing never reported the mode as current.
///
/// Both echo `wlr-randr`'s listing.
pub(crate) const RESIZE_OUTPUT_FRAGMENT: &str = r#"
# Settles after the mode is current: the toplevel's configure, the grid resizes and Neovim's answer.
RESIZE_SETTLE=2.0

# $1 and $2 are the new width and height; $3 and $4 the exit codes in RESIZE_OUTPUT_FRAGMENT's doc.
resize_output() {
    out_name=$(wlr-randr | head -n 1 | cut -d ' ' -f 1)
    if [ -z "$out_name" ]; then
        echo "wolf-gnome resize smoke: wlr-randr lists no output to resize to ${1}x${2}." >&2
        wlr-randr >&2 || true
        exit "$3"
    fi
    if ! wlr-randr --output "$out_name" --custom-mode "${1}x${2}"; then
        echo "wolf-gnome resize smoke: wlr-randr refused --custom-mode ${1}x${2} on $out_name." >&2
        wlr-randr >&2 || true
        exit "$3"
    fi
    t=0
    until wlr-randr | grep -q "^ *${1}x${2} px.*current"; do
        t=$((t + 1))
        if [ "$t" -ge "$ACK_TRIES" ]; then
            echo "wolf-gnome resize smoke: $out_name never reported ${1}x${2} as current." >&2
            wlr-randr >&2 || true
            exit "$4"
        fi
        sleep "$WAIT_INTERVAL"
    done
    sleep "$RESIZE_SETTLE"
}
"#;

/// Concatenates [`POINTER_PREAMBLE`] with a per-smoke `body`. `Command::arg`
/// accepts a `String`, so the callers need no signature change.
fn pointer_scenario(body: &str) -> String {
    format!("{POINTER_PREAMBLE}\n{body}\n")
}

/// Absolute path of the file the scenario copies the helper's `ready …` line into.
pub(crate) fn pointer_ready_path(cwd: &Path) -> PathBuf {
    cwd.join(POINTER_READY_NAME)
}

/// Absolute path of the file the helper's stderr is redirected to.
pub(crate) fn pointer_err_path(cwd: &Path) -> PathBuf {
    cwd.join(POINTER_HELPER_ERR_NAME)
}

/// Runs one pointer scenario — [`POINTER_PREAMBLE`] plus `body` — inside `cage` in
/// `runtime`, and returns cage's exit status.
///
/// The per-smoke environment arrives as a SLICE rather than as positional
/// parameters. That is a deliberate lint-shape decision, following the `GridTarget`
/// precedent in `pane_view/pointer.rs`: eight more positional parameters would trip
/// `clippy::too_many_arguments`, which is gating here (`cargo clippy --workspace
/// --all-targets -- -D warnings`), and the only honest fix would be an `#[allow]`.
pub(crate) fn run_pointer_scenario(
    body: &str,
    cwd: &Path,
    runtime: &CageRuntime<'_>,
    out_png: &Path,
    extra_env: &[(&str, &OsStr)],
) -> ExitStatus {
    let mut cmd = pointer_command(body, cwd, runtime, out_png);
    for &(key, value) in extra_env {
        cmd.env(key, value);
    }
    cmd.status()
        .expect("failed to spawn `cage` for a headless pointer smoke scenario")
}

/// The `cage` command [`run_pointer_scenario`] runs — [`POINTER_PREAMBLE`] plus `body`,
/// with the environment the preamble reads — for a smoke that must chain more onto it
/// than an environment slice carries, such as `pin_terminal_smoke_shell`.
pub(crate) fn pointer_command(
    body: &str,
    cwd: &Path,
    runtime: &CageRuntime<'_>,
    out_png: &Path,
) -> Command {
    // Cargo sets this for integration tests of a crate that declares a `[[bin]]`.
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");
    let mut cmd = cage_command(&pointer_scenario(body), cwd, runtime);
    cmd.env("WOLF_BIN", bin)
        .env("OUT_PNG", out_png)
        .env("CMD_FIFO", cwd.join(POINTER_CMD_FIFO_NAME))
        .env("ACK_FILE", cwd.join(POINTER_ACK_NAME))
        .env("HELPER_ERR", pointer_err_path(cwd))
        .env("READY_FILE", pointer_ready_path(cwd))
        .env("PROBE_X", PROBE_X.to_string())
        .env("PROBE_Y", PROBE_Y.to_string())
        .env("BTN_LEFT", POINTER_BUTTON_LEFT);
    cmd
}

/// Asserts cage exited 0, spelling out the pointer scenarios' exit-code table and
/// echoing the helper's own stderr — which, when the helper is the failing party, is
/// the whole diagnosis.
pub(crate) fn assert_pointer_scenario_succeeded(
    smoke: &str,
    status: ExitStatus,
    cwd: &Path,
    out: &Path,
) {
    let err_path = pointer_err_path(cwd);
    let helper_err = std::fs::read_to_string(&err_path)
        .unwrap_or_else(|e| format!("<could not read {}: {e}>", err_path.display()));
    assert!(
        status.success(),
        "{smoke}: the cage pointer scenario exited unsuccessfully ({status}). Read the exit code \
         FIRST; each one names a different half of the harness.\n\
         Exit 11: the app died before it was ready for input. A LAUNCH failure — no pointer event \
         was ever injected, and nothing below is about pointer input.\n\
         Exit 40: the app stayed up but never wrote its readiness file within `wait_ready`'s \
         budget; the app's `wolf-ready: waiting on …` stderr lines name the unmet condition. \
         Also a launch failure, not a pointer one.\n\
         {QUIT_APP_EXITS}\n\
         Exit 12: `wolf-pointer-inject` never printed its `ready …` line. Check its own exit code \
         in the stderr below: 3 = cage does not advertise `zwlr_virtual_pointer_manager_v1` at \
         all, 4 = no `wl_seat`, 5 = no `wl_output` and no `-e`, 6 = more than one output, 7 = zero \
         extents. If the stderr is EMPTY, suspect stdout buffering in the helper \
         (`setbuf(stdout, NULL)` must be the first statement in `main`), which makes every poll \
         time out with nothing to show.\n\
         Exit 13: a helper command was never acked within budget. The ack is printed only after a \
         `wl_display_roundtrip`, so a missing ack means the compositor never processed the event. \
         The other classic cause is the FIFO write end being closed between commands — the \
         scenario holds fd 3 open for its whole life precisely to prevent that.\n\
         Exit 14: a readback file the captive Neovim was told to write never appeared. Keys are \
         not reaching Neovim, or the typed Ex command did not execute — this is a KEYBOARD \
         failure, not a pointer one, so check the keyboard-only smokes first.\n\
         Exit 15: the helper died mid-scenario.\n\
         A signal/abort status on the CAGE process itself means the compositor died, which is an \
         environment failure.\n\
         Screenshot expected at {}.\n\
         wolf-pointer-inject stderr was:\n{helper_err}",
        out.display()
    );
}
