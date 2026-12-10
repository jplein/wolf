//! Integration test of the launch record in a terminal session's environment, from
//! `specs/terminal-panes.md`, "Terminal sessions": each variable `WOLF_LAUNCH_ENV` names takes
//! back the value its `WOLF_LAUNCH_PRIOR_<name>` holds, or is removed when there is none, and the
//! record itself is removed, while a variable the record does not name passes through. A real
//! `/bin/sh` runs in a real pty beside a real, hermetic Neovim, and the shell itself prints what
//! it sees.
//!
//! The binary is its own because it sets the launch record in the process environment, once,
//! before any core starts, as `terminal_session_id.rs` sets its decoy. The variable names are the
//! spec's literals, not crate constants, so a rename goes red.
//!
//! ## Premises about the components
//!
//! - A session's shell inherits the app's environment, so a variable set before any core starts
//!   reaches it unless core sets or removes it, as `terminal_session_id.rs` measures for
//!   `WOLF_SESSION_ID`.
//! - The harness has published `WOLF_NVIM_BIN` in the process environment by the time the core
//!   starts; the test asserts it, since `nvim=[unset]` would otherwise prove nothing.
//! - `printf` and `read` are `/bin/sh` builtins, so the script prints and waits even with an
//!   empty `PATH`.

mod common;

use std::sync::Once;

use common::{fresh_cwd, open_session, sh_script, start_core_at, wait_for_text};
use wolf_core::TerminalTarget;

/// The launcher's value of `FONTCONFIG_FILE`, which had none before it.
const LAUNCHER_FONTCONFIG: &str = "/wolf-launcher/fonts.conf";

/// The user's own `GIO_EXTRA_MODULES`, before the launcher prefixed it.
const USER_GIO: &str = "/user/gio";

/// A variable the record does not name, which must reach the shell unchanged.
const UNLISTED: &str = "WOLF_TEST_UNLISTED";

/// The marker the shell prints after its last line.
const DONE: &str = "|done";

/// The script a pane session runs: each value in brackets, `unset` for an unset variable, then a
/// wait on a builtin read.
const PRINT_ENV: &str = "printf 'fc=[%s]\\n' \"${FONTCONFIG_FILE-unset}\"; \
     printf 'gio=[%s]\\n' \"${GIO_EXTRA_MODULES-unset}\"; \
     printf 'nvim=[%s]\\n' \"${WOLF_NVIM_BIN-unset}\"; \
     printf 'list=[%s]\\n' \"${WOLF_LAUNCH_ENV-unset}\"; \
     printf 'prior=[%s]\\n' \"${WOLF_LAUNCH_PRIOR_GIO_EXTRA_MODULES-unset}\"; \
     printf 'kept=[%s]|done\\n' \"${WOLF_TEST_UNLISTED-unset}\"; \
     read -r _";

/// Sets the launch record once per binary, before any core starts, so no `setenv` races a
/// `getenv` on another thread.
fn set_launch_record() {
    static RECORD: Once = Once::new();
    RECORD.call_once(|| {
        std::env::set_var(
            "WOLF_LAUNCH_ENV",
            "FONTCONFIG_FILE:GIO_EXTRA_MODULES:WOLF_NVIM_BIN",
        );
        std::env::set_var("FONTCONFIG_FILE", LAUNCHER_FONTCONFIG);
        std::env::set_var(
            "GIO_EXTRA_MODULES",
            format!("/wolf-launcher/gio:{USER_GIO}"),
        );
        std::env::set_var("WOLF_LAUNCH_PRIOR_GIO_EXTRA_MODULES", USER_GIO);
        std::env::set_var(UNLISTED, "kept");
    });
}

/// The value the shell printed for `key`, from its `key=[value]` line.
fn printed<'a>(text: &'a str, key: &str) -> &'a str {
    let open = format!("{key}=[");
    let start = text
        .find(&open)
        .unwrap_or_else(|| panic!("the shell printed no {open} line; the frame reads:\n{text}"))
        + open.len();
    let len = text[start..].find(']').unwrap_or_else(|| {
        panic!("the shell's {open} line has no closing bracket; the frame reads:\n{text}")
    });
    &text[start..start + len]
}

#[test]
fn a_shell_gets_the_environment_the_app_was_launched_with() {
    set_launch_record();
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = start_core_at(cwd);
    assert!(
        std::env::var_os("WOLF_NVIM_BIN").is_some_and(|value| !value.is_empty()),
        "premise: WOLF_NVIM_BIN must be set in the test process once a core started, so the \
         shell's nvim=[unset] shows core removed it rather than that it was never there."
    );

    let id = open_session(&core, TerminalTarget::Window(0), sh_script(PRINT_ENV));
    let frame = wait_for_text(&core, &waiter, id, DONE);
    let text = common::frame_text(&frame);

    assert_eq!(
        printed(&text, "fc"),
        "unset",
        "FONTCONFIG_FILE is named in WOLF_LAUNCH_ENV with no prior value, so the shell must not \
         have it. {LAUNCHER_FONTCONFIG} means the launcher's value reached the shell."
    );
    assert_eq!(
        printed(&text, "nvim"),
        "unset",
        "WOLF_NVIM_BIN is named in WOLF_LAUNCH_ENV with no prior value, so the shell must not \
         have it. A path means the launcher's value reached the shell."
    );
    assert_eq!(
        printed(&text, "gio"),
        USER_GIO,
        "GIO_EXTRA_MODULES must take back its prior value {USER_GIO}. The launcher's prefixed \
         value means the record was ignored, unset that the prior was dropped with the variable."
    );
    assert_eq!(
        printed(&text, "list"),
        "unset",
        "the record WOLF_LAUNCH_ENV must not reach the shell, or a launcher started there would \
         take Wolf's record for its own."
    );
    assert_eq!(
        printed(&text, "prior"),
        "unset",
        "WOLF_LAUNCH_PRIOR_GIO_EXTRA_MODULES must not reach the shell once its value is restored. \
         {USER_GIO} means the prior was restored but not removed."
    );
    assert_eq!(
        printed(&text, "kept"),
        "kept",
        "{UNLISTED}, which the record does not name, must reach the shell unchanged. unset means \
         the session's environment was cleared rather than undone by name."
    );

    core.shutdown().expect("shutdown should be Ok");
}
