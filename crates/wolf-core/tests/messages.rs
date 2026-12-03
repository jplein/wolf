//! Integration tests for `wolf-core`'s MESSAGE-TOAST surface: Neovim's
//! `ext_messages` `msg_show` / `msg_history_show` folded into `Snapshot.toast`,
//! with `search_count` suppressed and the toast cleared on the next user input.
//! These drive a REAL, hermetic nvim (no mocks) via `WOLF_NVIM_BIN`; the common
//! helpers panic loudly if it is unset.
//!
//! Attaching with `ext_messages` (which routes messages off the grid) is what makes
//! `nvim_echo` / `:echomsg` / `:messages` populate `Snapshot.toast`. The `api.rs`
//! input pump clears the toast on any `Key` / `Mouse` / `Scroll` input, unless
//! `toast.is_prompt()`, before applying that input.
//!
//! ## Testing conventions (mirroring `theme.rs` / `tabpages.rs`)
//!
//! Message state arrives across redraw flushes, so we POLL with a generous timeout,
//! draining wakes, rather than waiting for a single flush.

mod common;

use std::thread::sleep;
use std::time::Duration;

use common::{ch, ex_command, key, poll_until, type_str};
use wolf_core::{Key, WolfCore};

/// How long to let message activity settle before asserting a NEGATIVE property
/// (e.g. that `search_count` never surfaced). Generous so a late `msg_show`
/// cannot sneak past the assertion.
const SETTLE: Duration = Duration::from_secs(2);

/// The message `kind` Neovim reports for the search-count indicator (`[1/3]`),
/// which the toast fold MUST suppress.
const SEARCH_COUNT_KIND: &str = "search_count";

/// The `kind` requested for the multi-line `nvim_echo` in the first test.
const LIST_CMD_KIND: &str = "list_cmd";

/// The message `kind` Neovim reports for a `confirm()` / `:confirm` dialog under
/// `ext_messages` (documented in `:help ui-messages`). `Toast::is_prompt()` keys
/// on this kind to keep the toast from being dismissed by a passing input.
const CONFIRM_KIND: &str = "confirm";

/// Flattens the current toast into one newline-joined string: each line is the
/// concatenation of its chunk texts, and lines are joined with `\n`. Used for
/// substring assertions on the visible message content.
fn toast_text(core: &WolfCore) -> String {
    let snap = core.read_snapshot();
    snap.toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A multi-line `nvim_echo` with an explicit `kind` populates `Snapshot.toast`:
/// `visible == true`, `kind()` reflects the requested kind, and the flattened
/// `lines()` contain BOTH echoed lines.
#[test]
fn multiline_echo_populates_toast_with_kind() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    // A two-line nvim_echo with a `kind`: the Lua `\n` becomes a real newline that the fold splits
    // into two toast lines.
    ex_command(
        &core,
        r#"lua vim.api.nvim_echo({{"line one\n"},{"line two"}}, false, { kind = "list_cmd" })"#,
    );

    poll_until(
        &waiter,
        "the two-line nvim_echo to surface in Snapshot.toast",
        || {
            let snap = core.read_snapshot();
            if !snap.toast.visible {
                return false;
            }
            let text = toast_text(&core);
            text.contains("line one") && text.contains("line two")
        },
        |&ok| ok,
    );

    let text = toast_text(&core);
    assert!(
        text.contains("line one") && text.contains("line two"),
        "the toast should carry BOTH echoed lines; got {text:?}"
    );

    let snap = core.read_snapshot();
    assert_eq!(
        snap.toast.kind(),
        LIST_CMD_KIND,
        "the toast kind() should reflect the requested `{LIST_CMD_KIND}` kind"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `:messages` populates the toast from message HISTORY (`msg_history_show`): an
/// earlier `:echomsg` is recalled into `Snapshot.toast` when `:messages` runs.
#[test]
fn messages_command_populates_toast_from_history() {
    const MARKER: &str = "history marker alpha";

    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    // `:echomsg` both shows the message AND records it in history.
    ex_command(&core, &format!("echomsg \"{MARKER}\""));
    poll_until(
        &waiter,
        "the :echomsg to surface in the toast",
        || {
            let snap = core.read_snapshot();
            snap.toast.visible && toast_text(&core).contains(MARKER)
        },
        |&ok| ok,
    );

    // Typing `:` is itself a dismissing key, so a match proves `:messages` (`msg_history_show`)
    // repopulated the toast from history rather than leaving the earlier echomsg up.
    ex_command(&core, "messages");
    poll_until(
        &waiter,
        "`:messages` to repopulate the toast from history",
        || {
            let snap = core.read_snapshot();
            snap.toast.visible && toast_text(&core).contains(MARKER)
        },
        |&ok| ok,
    );

    assert!(
        toast_text(&core).contains(MARKER),
        "`:messages` should show the historical `{MARKER}` message; got {:?}",
        toast_text(&core)
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// C1: `WolfCore::echo_error` shows its message in the toast, which is how a front-end says
/// why it refused what the user asked. The core is fresh, so no earlier toast can hold it.
#[test]
fn echo_error_shows_its_message_in_the_toast() {
    const MARKER: &str = "echo error marker kilo";

    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    core.echo_error(MARKER);
    let shown = poll_until(
        &waiter,
        "the echo_error message to surface in Snapshot.toast",
        || toast_text(&core),
        |text| text.contains(MARKER),
    );
    assert!(
        shown.contains(MARKER),
        "echo_error({MARKER:?}) must put its message in the toast; it reads {shown:?}. Empty \
         means the input was never dispatched to `nvim_echo`, or Neovim refused its arguments"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The toast is cleared on the next user input: once a message is visible, a plain
/// movement key dismisses it (`Snapshot.toast.visible` -> false).
#[test]
fn toast_clears_on_next_input() {
    const MARKER: &str = "dismiss me please";

    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    ex_command(&core, &format!("echomsg \"{MARKER}\""));
    poll_until(
        &waiter,
        "the message to become visible before dismissing",
        || {
            let snap = core.read_snapshot();
            snap.toast.visible && toast_text(&core).contains(MARKER)
        },
        |&ok| ok,
    );

    // A movement key is a dismissing `Key` input; the input pump clears the toast
    // before applying it (and nothing new repopulates), so `visible` goes false.
    core.send_input(key(Key::Left));
    poll_until(
        &waiter,
        "the toast to clear on the next input",
        || !core.read_snapshot().toast.visible,
        |&ok| ok,
    );

    assert!(
        !core.read_snapshot().toast.visible,
        "the toast should be cleared after a movement key"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Consecutive user-initiated messages do NOT accumulate: because typing `:` for
/// the second command is itself a dismissing key that clears the live toast BEFORE
/// the new message lands, the toast reflects only the LATEST message — the
/// non-accumulation behavior the `replace_last` handling targets.
///
/// NOTE: a true `msg_show.replace_last` (same-keystroke in-place
/// replacement) cannot be reliably triggered from real headless nvim via the
/// keystroke-only driving surface, so this asserts the equivalent observable
/// contract — the clear-on-input path yields a replaced, non-accumulated toast.
#[test]
fn consecutive_messages_do_not_accumulate() {
    const FIRST: &str = "first message zzz";
    const SECOND: &str = "second message yyy";

    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    ex_command(&core, &format!("echomsg \"{FIRST}\""));
    poll_until(
        &waiter,
        "the first message to become visible",
        || {
            let snap = core.read_snapshot();
            snap.toast.visible && toast_text(&core).contains(FIRST)
        },
        |&ok| ok,
    );

    ex_command(&core, &format!("echomsg \"{SECOND}\""));
    poll_until(
        &waiter,
        "the toast to show the second message without the first",
        || {
            let snap = core.read_snapshot();
            let text = toast_text(&core);
            snap.toast.visible && text.contains(SECOND) && !text.contains(FIRST)
        },
        |&ok| ok,
    );

    let text = toast_text(&core);
    assert!(
        text.contains(SECOND),
        "the toast should reflect the latest message; got {text:?}"
    );
    assert!(
        !text.contains(FIRST),
        "the earlier message must NOT accumulate in the toast; got {text:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A real `confirm` prompt is NOT dismissed by a passing input (the prompt gate). The
/// input pump clears the toast on the next Key/Mouse/Scroll UNLESS
/// `toast.is_prompt()` (last kind == `"confirm"`); this drives a live
/// `confirm()` dialog, sends a non-answering key, and asserts the prompt toast
/// SURVIVES — proving the `!is_prompt()` gate prevented the dismissal.
///
/// NOTE: this drives a REAL nvim `confirm()` (per CLAUDE.md's
/// prefer-real-nvim policy), which emits `msg_show` kind `"confirm"` and then
/// blocks reading a char (our async-sent keys still reach it). The benign key
/// (`z`) is not a valid accelerator, so nvim keeps prompting; we then press
/// `<Esc>` to abort the dialog so the process is not left wedged.
#[test]
fn confirm_prompt_is_not_dismissed_by_input() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    // Drive a confirm() dialog: it surfaces as a `msg_show` kind "confirm" and
    // then blocks awaiting an answer key.
    ex_command(&core, r#"call confirm("Really do it?", "&yes\n&no")"#);

    poll_until(
        &waiter,
        "the confirm() dialog to surface as a prompt toast (kind `confirm`)",
        || {
            let snap = core.read_snapshot();
            snap.toast.visible && snap.toast.is_prompt()
        },
        |&ok| ok,
    );
    {
        let snap = core.read_snapshot();
        assert!(
            snap.toast.is_prompt(),
            "the confirm dialog should be a prompt toast"
        );
        assert_eq!(
            snap.toast.kind(),
            CONFIRM_KIND,
            "the prompt toast kind() should be `{CONFIRM_KIND}`"
        );
    }

    // Send a benign, NON-answering key. Were the pump to dismiss on this input,
    // the toast would clear; the `!is_prompt()` gate must prevent that.
    core.send_input(ch('z'));

    // Let the pump process the key (and nvim keep prompting), then assert the
    // prompt toast is STILL visible.
    sleep(SETTLE);
    waiter.drain();
    {
        let snap = core.read_snapshot();
        assert!(
            snap.toast.visible,
            "a confirm prompt must survive a passing input (the is_prompt gate)"
        );
        assert!(
            snap.toast.is_prompt(),
            "the surviving toast should still be the confirm prompt"
        );
    }

    // Abort the dialog so nvim unblocks for a clean shutdown.
    core.send_input(key(Key::Esc));
    core.shutdown().expect("shutdown should be Ok");
}

/// A real `confirm` prompt IS cleared once the dialog is ANSWERED. A `confirm()`
/// dialog is two coupled surfaces: the prompt text arrives as a `msg_show` kind
/// `"confirm"` (into `toast`) and the options line as a `cmdline_show` prompt
/// (into `cmdline`). When the user answers with a valid accelerator, Neovim
/// emits ONLY `cmdline_hide` (never `msg_clear`), so the fold must clear the
/// lingering confirm prompt toast on that hide. This drives a live `confirm()`,
/// answers with the valid accelerator `y`, and asserts the toast is gone —
/// `!toast.is_prompt()` being the primary contract.
///
/// NOTE: this is the positive complement to
/// `confirm_prompt_is_not_dismissed_by_input`, which sends the INVALID `z` (so
/// the prompt survives). Here the valid `y` resolves the dialog, so no trailing
/// `<Esc>` is needed — nvim unblocks on the answer.
#[test]
fn confirm_prompt_cleared_when_answered() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    // confirm() surfaces as a `msg_show` of kind "confirm" and blocks for an answer; `&yes`/`&no`
    // define the accelerators `y`/`n`.
    ex_command(&core, r#"call confirm("Really do it?", "&yes\n&no")"#);

    poll_until(
        &waiter,
        "the confirm() dialog to surface as a prompt toast (kind `confirm`)",
        || {
            let snap = core.read_snapshot();
            snap.toast.visible && snap.toast.is_prompt()
        },
        |&ok| ok,
    );
    {
        let snap = core.read_snapshot();
        assert!(
            snap.toast.is_prompt(),
            "the confirm dialog should be a prompt toast"
        );
        assert_eq!(
            snap.toast.kind(),
            CONFIRM_KIND,
            "the prompt toast kind() should be `{CONFIRM_KIND}`"
        );
    }

    // The valid accelerator `y` resolves the dialog, which nvim reports with `cmdline_hide` and no
    // `msg_clear`; the fold must clear the lingering prompt toast on that hide.
    core.send_input(ch('y'));

    poll_until(
        &waiter,
        "the confirm prompt toast to clear once the dialog is answered",
        || !core.read_snapshot().toast.visible,
        |&ok| ok,
    );

    // Let any trailing message activity settle so a late redraw cannot re-show
    // the prompt after the assertion.
    sleep(SETTLE);
    waiter.drain();
    {
        let snap = core.read_snapshot();
        assert!(
            !snap.toast.visible,
            "the confirm prompt toast must clear once the dialog is answered"
        );
        assert!(
            !snap.toast.is_prompt(),
            "the answered dialog must leave no lingering confirm prompt toast"
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// Staleness guard for the stash-on-hide design: after a confirm dialog is
/// answered (its prompt stashed then dropped), a subsequent UNRELATED message
/// must NOT resurrect the stale prompt. This answers a live `confirm()` with the
/// valid accelerator `y`, then drives an `:echomsg`; the new message supersedes
/// any stashed confirm (the `msg_show`-drops-stash path). Asserts the toast
/// shows only the new message, is no longer a prompt, and never re-shows the
/// original confirm text.
///
/// NOTE: the `msg_show`-drop path is exercised here (less
/// timing-sensitive than driving a fresh `input()` cmdline); the cmdline
/// prompt-mismatch drop path is covered deterministically by the inline
/// `cmdline_show_nonmatching_prompt_drops_stashed_confirm` unit test.
#[test]
fn confirm_answer_then_message_does_not_resurrect_prompt() {
    const AFTER: &str = "after confirm zzz";

    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    // Drive and answer a confirm() dialog with the valid accelerator `y`.
    ex_command(&core, r#"call confirm("Really do it?", "&yes\n&no")"#);
    poll_until(
        &waiter,
        "the confirm() dialog to surface as a prompt toast (kind `confirm`)",
        || {
            let snap = core.read_snapshot();
            snap.toast.visible && snap.toast.is_prompt()
        },
        |&ok| ok,
    );
    core.send_input(ch('y'));
    poll_until(
        &waiter,
        "the confirm prompt toast to clear once the dialog is answered",
        || !core.read_snapshot().toast.visible,
        |&ok| ok,
    );

    // A fresh, unrelated message must supersede any stashed confirm, not
    // resurrect it.
    ex_command(&core, &format!("echomsg \"{AFTER}\""));
    poll_until(
        &waiter,
        "the new message to surface without resurrecting the confirm prompt",
        || {
            let snap = core.read_snapshot();
            snap.toast.visible && !snap.toast.is_prompt() && toast_text(&core).contains(AFTER)
        },
        |&ok| ok,
    );

    let text = toast_text(&core);
    let snap = core.read_snapshot();
    assert!(
        text.contains(AFTER),
        "the toast should show the new message; got {text:?}"
    );
    assert!(
        !snap.toast.is_prompt(),
        "the new message must not be treated as a confirm prompt"
    );
    assert!(
        !text.contains("Really do it?"),
        "the answered confirm prompt must NOT resurrect in the toast; got {text:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A `search_count` message (`[1/3]`) is SUPPRESSED — it never surfaces in the
/// toast. Tolerant by design: if the headless nvim does not emit `search_count`
/// at all, the negative assertion still holds (the point is that the toast is
/// NEVER driven by a search-count kind).
#[test]
fn search_count_is_suppressed() {
    // Content with repeated matches so `/alpha` yields a "[1/3]"-style count. The
    // temp file guard is kept alive for the test's duration.
    let (core, waiter, _file) =
        common::start_core_with_temp_md("alpha beta\nalpha beta\nalpha beta\n");

    // Ensure the search-count indicator is enabled (it rides `shortmess` flag S).
    ex_command(&core, "set shortmess-=S");

    // Run a search that has multiple matches: `/alpha<CR>`. If nvim emits a
    // search-count message it will carry kind `search_count`, which the fold drops.
    core.send_input(ch('/'));
    type_str(&core, "alpha");
    core.send_input(key(Key::Enter));

    // Let any message activity settle, then assert the toast was never driven by a
    // search-count kind (and does not display a `/3]`-style count).
    sleep(SETTLE);
    // Drain any wakes accumulated during the settle so the channel does not back up.
    waiter.drain();

    let snap = core.read_snapshot();
    assert_ne!(
        snap.toast.kind(),
        SEARCH_COUNT_KIND,
        "a `{SEARCH_COUNT_KIND}` message must never surface as a toast kind"
    );
    let text = toast_text(&core);
    assert!(
        !text.contains("/3]"),
        "the suppressed search count `[1/3]` must not appear in the toast; got {text:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A toast that a key dismissed stays dismissed through the flushes that key's own redraw
/// brings, and after them.
///
/// Rests on a premise about Neovim, measured against the pinned build: after an `:echomsg`,
/// entering insert mode and typing send no `msg_clear`, so only Wolf's dismissal hides the toast.
#[test]
fn a_toast_cleared_by_a_key_stays_cleared_through_the_next_flush() {
    const MARKER: &str = "dismissed toast marker lima";

    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    ex_command(&core, &format!("echomsg \"{MARKER}\""));
    poll_until(
        &waiter,
        "the :echomsg to surface in the toast",
        || {
            let snap = core.read_snapshot();
            snap.toast.visible && toast_text(&core).contains(MARKER)
        },
        |&ok| ok,
    );

    core.send_input(ch('i'));
    core.send_input(ch('q'));
    // The row and the toast come from one read, so they belong to one published flush.
    let (_, visible, messages) = poll_until(
        &waiter,
        "the active grid's row 0 to start with the typed \"q\"",
        || {
            let snap = core.read_snapshot();
            let typed = snap.active_grid().row_text(0).trim_start().starts_with('q');
            (typed, snap.toast.visible, snap.toast.messages.len())
        },
        |(typed, _, _)| *typed,
    );
    assert!(
        !visible && messages == 0,
        "the flush that drew the typed \"q\" must keep the toast hidden, as 'i' left it; the \
         toast is visible: {visible}, with {messages} message(s)"
    );

    sleep(SETTLE);
    waiter.drain();
    let (visible, messages) = {
        let snap = core.read_snapshot();
        (snap.toast.visible, snap.toast.messages.len())
    };
    assert!(
        !visible && messages == 0,
        "the dismissed toast must stay hidden after the typing settles; it is visible: {visible}, \
         with {messages} message(s), reading {:?}",
        toast_text(&core)
    );

    core.shutdown().expect("shutdown should be Ok");
}
