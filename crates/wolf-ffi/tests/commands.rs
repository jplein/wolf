//! Integration test for the `wolf-ffi` COMMAND CHANNEL bridge surface.
//!
//! This drives the RUST half of the swift-bridge command machinery against a REAL,
//! hermetic Neovim — NO mocks, per the project testing policy. It is the sibling
//! of `panes.rs` (same staging, reusing
//! `tests/common/mod.rs`) but exercises the command surface:
//!
//!   * `WolfCoreHandle::drain_commands() -> Vec<FfiCommand>`
//!   * opaque `FfiCommand` with a `kind() -> u8` accessor
//!   * `wolf_ffi_command_kind(id: String) -> u8`, the bridge's lookup of an id's kind
//!   * `wolf_ffi_command_kind_end() -> u8`, one past the highest `command_kind`, held or retired
//!   * `wolf_ffi_command_kind_retired(kind: u8) -> bool`, whether no command may hold `kind`
//!   * `WolfCoreHandle::request_close_tab() -> u8`, Close Tab's check
//!   * `WolfCoreHandle::request_unsaved() -> u8` and `show_unsaved() -> bool`, the silent ask
//!     and the echo of Close Window's and Quit's check
//!
//! The `//crates/wolf-ffi:commands` `rust_test` target runs this file under Bazel.
//!
//! ## What this asserts
//!
//! The rows of `wolf_core::COMMAND_SPECS` drain as the `command_kind` values in order, from `0`
//! and past each retired one: typing a row's `:<ex_command><CR>` drains an `FfiCommand` whose
//! `kind()` is the row's value, and `wolf_ffi_command_kind` of the row's id is that value too.
//! After the last row, `wolf_ffi_command_kind_end` is the next value past the retired ones. The
//! `command_kind` constants in `src/discriminants.rs` are the Rust side's record of each
//! discriminant, so a moved, reordered or inserted value, or a retired one taken again, fails
//! here, while an appended command passes with no edit to this file. The bridge's record of the
//! retired values must match [`RETIRED_COMMAND_KINDS`].
//!
//! `WolfCoreHandle::request_close_tab() -> u8` answers with `mod close_tab_answer`'s
//! discriminants: CLOSING on an unmodified tab, REFUSED on a modified one, and
//! NO_ANSWER once the core is gone. `request_unsaved() -> u8` answers with `mod
//! unsaved_answer`'s: CLEAN, UNSAVED, and NO_ANSWER once the core is gone, when
//! `show_unsaved()` answers `false`.
//!
//! Typing every command is safe: each Ex face `rpcnotify`s its id, `close_tab`'s once
//! its check passes (`_G.wolf_setup_commands` in `runtime/nvim/init.lua`), core only
//! queues it, and no front-end is present to act on a drain, so nothing closes, quits
//! or splits.

mod common;

use std::thread::sleep;
use std::time::{Duration, Instant};

use common::send_ex_command;
use wolf_core::COMMAND_SPECS;
use wolf_ffi::{
    wolf_ffi_command_kind, wolf_ffi_command_kind_end, wolf_ffi_command_kind_retired, wolf_ffi_start,
};

/// The `command_kind` values a removed command held, which no command may take again. Written
/// out rather than read from the bridge, so that a renumbering that also drops a retired value
/// from the bridge's record fails here rather than moving with it.
const RETIRED_COMMAND_KINDS: &[u8] = &[21];

/// Generous overall timeout for nvim `--embed` startup plus each command to
/// surface on the drain queue. Mirrors `panes.rs`'s `FLUSH_TIMEOUT`.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// Poll cadence while waiting for a command to surface. Mirrors `panes.rs`.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Polls `handle.drain_commands()` until a command drains, and returns the first one's
/// `kind()`, or panics after [`FLUSH_TIMEOUT`]. Returning the first kind, rather than
/// waiting for an expected one, makes a wrong discriminant fail at once. `desc` names
/// the typed command.
fn first_drained_kind(handle: &wolf_ffi::WolfCoreHandle, desc: &str) -> u8 {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while Instant::now() < deadline {
        if let Some(cmd) = handle.drain_commands().first() {
            return cmd.kind();
        }
        sleep(POLL_INTERVAL);
    }
    panic!(
        "timed out after {FLUSH_TIMEOUT:?} waiting for any command after {desc}: the Ex command \
         never reached the channel, so it is not registered or its id is unknown to core"
    );
}

/// The first value from `kind` up that [`RETIRED_COMMAND_KINDS`] does not hold.
fn past_retired(mut kind: u8) -> u8 {
    while RETIRED_COMMAND_KINDS.contains(&kind) {
        kind += 1;
    }
    kind
}

#[test]
fn every_command_drains_as_its_command_kind() {
    // Export the resolved binary so wolf-core launches it.
    let Some(nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };
    std::env::set_var("WOLF_NVIM_BIN", &nvim_bin);

    let init_lua = common::init_lua_path();

    // A fresh temp cwd (it is nvim's working dir + search root, so it must outlive the session), kept
    // alive until after `shutdown()`, then dropped explicitly at the end.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");

    // Argument order mirrors the sibling tests: (init_lua, cwd, cols, rows).
    let handle = wolf_ffi_start(
        init_lua.to_string_lossy().into_owned(),
        tmp.path().to_string_lossy().into_owned(),
        common::DEFAULT_COLS,
        common::DEFAULT_ROWS,
    )
    .expect("wolf_ffi_start should return a handle (is WOLF_NVIM_BIN a valid nvim?)");

    // --- 1. Poll read_frame() until attached (cols > 0) ---------------------
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut frame = handle.read_frame();
    while Instant::now() < deadline {
        frame = handle.read_frame();
        if frame.cols() > 0 {
            break;
        }
        sleep(POLL_INTERVAL);
    }
    assert!(
        frame.cols() > 0,
        "core should attach and report a non-empty active frame (cols, got {})",
        frame.cols()
    );

    // Commands are user-triggered only; discard any accidental startup drain before the real ones.
    let _ = handle.drain_commands();

    // --- 2. Each row's Ex command drains as the row's value ------------------
    let mut expected = 0_u8;
    for (index, spec) in COMMAND_SPECS.iter().enumerate() {
        expected = past_retired(expected);
        let typed = format!(":{}", spec.ex_command);

        send_ex_command(&handle, &typed);
        let kind = first_drained_kind(&handle, &typed);
        assert_eq!(
            kind, expected,
            "{typed} drained kind {kind}, but {:?} is COMMAND_SPECS row {index}, whose value is \
             {expected} counting from 0 past the retired values {RETIRED_COMMAND_KINDS:?}: its \
             command_kind constant moved, a variant was inserted or reordered ahead of it, a \
             retired value was taken again or renumbered away, or a row other than its own \
             drained first",
            spec.command
        );

        let looked_up = wolf_ffi_command_kind(spec.id.to_string());
        assert_eq!(
            looked_up,
            expected,
            "wolf_ffi_command_kind({:?}) is {looked_up}, but the row's value is {expected}; {} \
             means the id is unknown, anything else that the lookup disagrees with the drain",
            spec.id,
            u8::MAX
        );

        expected = expected
            .checked_add(1)
            .expect("COMMAND_SPECS has more rows than a u8 holds");
    }

    let end = wolf_ffi_command_kind_end();
    let expected_end = past_retired(expected);
    assert_eq!(
        end, expected_end,
        "wolf_ffi_command_kind_end() is {end}, but the value after the last row, past the retired \
         values {RETIRED_COMMAND_KINDS:?}, is {expected_end}; 0 means the bridge's computation \
         panicked, and anything else that it disagrees with the values the rows drained as"
    );

    // --- 3. Shutdown: clean teardown ----------------------------------------
    handle.shutdown();
    drop(tmp);
}

/// The bridge's record of the retired `command_kind` values is [`RETIRED_COMMAND_KINDS`]: below
/// `wolf_ffi_command_kind_end()`, `wolf_ffi_command_kind_retired` answers `true` for exactly
/// those values, and each of them is below the end, so Swift, which reads them through the
/// bridge, meets each one. Needs no Neovim.
#[test]
fn retired_command_kinds_cross_the_bridge() {
    let end = wolf_ffi_command_kind_end();
    for &kind in RETIRED_COMMAND_KINDS {
        assert!(
            kind < end,
            "retired value {kind} is not below wolf_ffi_command_kind_end() = {end}, so a test \
             that walks the values up to the end never meets it; 0 means the end panicked"
        );
    }
    for kind in 0..end {
        let bridge = wolf_ffi_command_kind_retired(kind);
        let literal = RETIRED_COMMAND_KINDS.contains(&kind);
        assert_eq!(
            bridge, literal,
            "wolf_ffi_command_kind_retired({kind}) is {bridge}, but this test's literal \
             {RETIRED_COMMAND_KINDS:?} says {literal}: true against false means a held value \
             is recorded as retired, false against true that a retired value left the record"
        );
    }
}

/// The buffer text the bridge test writes, built in Neovim from two halves so that the typed
/// command line, which shows the halves apart, can never show it.
const EDIT_MARKER: &str = "wolfclosetabedit";

/// `request_close_tab()` crosses the bridge as `mod close_tab_answer`'s discriminants: `2`
/// (`CLOSING`) on an unmodified tab, which notifies `close_tab`; `1` (`REFUSED`) once the
/// buffer is modified; and `0` (`NO_ANSWER`) once the core is gone. The values are literal
/// here, because the Swift `CloseTabAnswer` mirrors them by value.
#[test]
fn request_close_tab_crosses_the_bridge() {
    let Some(nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };
    std::env::set_var("WOLF_NVIM_BIN", &nvim_bin);

    let init_lua = common::init_lua_path();
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle = wolf_ffi_start(
        init_lua.to_string_lossy().into_owned(),
        tmp.path().to_string_lossy().into_owned(),
        common::DEFAULT_COLS,
        common::DEFAULT_ROWS,
    )
    .expect("wolf_ffi_start should return a handle (is WOLF_NVIM_BIN a valid nvim?)");

    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while handle.read_frame().cols() == 0 && Instant::now() < deadline {
        sleep(POLL_INTERVAL);
    }
    assert!(
        handle.read_frame().cols() > 0,
        "core should attach and report a non-empty active frame within {FLUSH_TIMEOUT:?}"
    );
    let _ = handle.drain_commands();

    let close_tab = wolf_ffi_command_kind("close_tab".to_string());

    let answer = handle.request_close_tab();
    assert_eq!(
        answer, 2,
        "an unmodified tab must answer 2 (CLOSING); 1 means REFUSED and CLOSING trade values or \
         the check counted an unmodified buffer, and 0 that the request failed"
    );
    let kind = first_drained_kind(&handle, "request_close_tab() on an unmodified tab");
    assert_eq!(
        kind, close_tab,
        "the CLOSING answer must come with close_tab's notification, kind {close_tab}; got kind \
         {kind}"
    );

    send_ex_command(&handle, ":call setline(1, 'wolfclose' . 'tabedit')");
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut shown = frame_text(&handle);
    while !shown.contains(EDIT_MARKER) && Instant::now() < deadline {
        sleep(POLL_INTERVAL);
        shown = frame_text(&handle);
    }
    assert!(
        shown.contains(EDIT_MARKER),
        "premise: the typed setline must show {EDIT_MARKER:?} in the frame within \
         {FLUSH_TIMEOUT:?}, so the buffer is modified before the request; the frame reads \
         {shown:?}"
    );

    let answer = handle.request_close_tab();
    assert_eq!(
        answer, 1,
        "a modified buffer must answer 1 (REFUSED); 2 means REFUSED and CLOSING trade values or \
         the check was skipped, and 0 that the request failed"
    );

    handle.shutdown();
    let answer = handle.request_close_tab();
    assert_eq!(
        answer, 0,
        "a shut-down core must answer 0 (NO_ANSWER), so the front-end closes the tab unchecked; \
         2 or 1 means the bridge invents an answer for a gone core"
    );
    drop(tmp);
}

/// The buffer text the unsaved-ask bridge test writes, built in Neovim from two halves as
/// [`EDIT_MARKER`] is.
const UNSAVED_MARKER: &str = "wolfunsavededit";

/// CW7. `request_unsaved()` crosses the bridge as `mod unsaved_answer`'s discriminants: `2`
/// (`CLEAN`) on an unmodified tab, `1` (`UNSAVED`) once the buffer is modified, and `0`
/// (`NO_ANSWER`) once the core is gone. `show_unsaved()` answers `false`, `true`, then `false`
/// for the same three. The values are literal here, because the Swift `UnsavedAnswer` mirrors
/// them by value.
#[test]
fn request_unsaved_and_show_unsaved_cross_the_bridge() {
    let Some(nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };
    std::env::set_var("WOLF_NVIM_BIN", &nvim_bin);

    let init_lua = common::init_lua_path();
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    let handle = wolf_ffi_start(
        init_lua.to_string_lossy().into_owned(),
        tmp.path().to_string_lossy().into_owned(),
        common::DEFAULT_COLS,
        common::DEFAULT_ROWS,
    )
    .expect("wolf_ffi_start should return a handle (is WOLF_NVIM_BIN a valid nvim?)");

    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while handle.read_frame().cols() == 0 && Instant::now() < deadline {
        sleep(POLL_INTERVAL);
    }
    assert!(
        handle.read_frame().cols() > 0,
        "core should attach and report a non-empty active frame within {FLUSH_TIMEOUT:?}"
    );

    let answer = handle.request_unsaved();
    assert_eq!(
        answer, 2,
        "an unmodified tab must answer 2 (CLEAN); 1 means UNSAVED and CLEAN trade values or the \
         ask counted an unmodified buffer, and 0 that the request failed"
    );
    assert!(
        !handle.show_unsaved(),
        "show_unsaved() on an unmodified tab must answer false; true means the bridge or core \
         answers true whatever Neovim found"
    );

    send_ex_command(&handle, ":call setline(1, 'wolfunsaved' . 'edit')");
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut shown = frame_text(&handle);
    while !shown.contains(UNSAVED_MARKER) && Instant::now() < deadline {
        sleep(POLL_INTERVAL);
        shown = frame_text(&handle);
    }
    assert!(
        shown.contains(UNSAVED_MARKER),
        "premise: the typed setline must show {UNSAVED_MARKER:?} in the frame within \
         {FLUSH_TIMEOUT:?}, so the buffer is modified before the request; the frame reads \
         {shown:?}"
    );

    let answer = handle.request_unsaved();
    assert_eq!(
        answer, 1,
        "a modified buffer must answer 1 (UNSAVED); 2 means UNSAVED and CLEAN trade values or \
         the ask was skipped, and 0 that the request failed"
    );
    assert!(
        handle.show_unsaved(),
        "show_unsaved() on a modified buffer must answer true; false means it found nothing \
         unsaved or its request failed"
    );

    handle.shutdown();
    let answer = handle.request_unsaved();
    assert_eq!(
        answer, 0,
        "a shut-down core must answer 0 (NO_ANSWER), so the front-end counts the tab clean; 2 or \
         1 means the bridge invents an answer for a gone core"
    );
    assert!(
        !handle.show_unsaved(),
        "show_unsaved() on a shut-down core must answer false; true means the bridge claims an \
         echo that no Neovim made"
    );
    drop(tmp);
}

/// The active frame's cell texts, row-major, as one string.
fn frame_text(handle: &wolf_ffi::WolfCoreHandle) -> String {
    handle
        .read_frame()
        .cells()
        .into_iter()
        .map(|cell| cell.text)
        .collect()
}
