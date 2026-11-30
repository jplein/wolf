//! The refusal smoke: a Save Neovim fails and an Edit the front-end refuses each say why in the
//! message toast, and the failed Save is logged to stderr through core's `tracing` subscriber.
//!
//! The observables are Neovim's `:messages` and the cage log. Nothing is OCRed, so no fixture
//! name can satisfy an assertion, and no fixture has a `RELAUNCH_FIXTURE_NAMES` row.

use std::os::unix::fs::PermissionsExt;

use super::extras::{Evidence, EXTRAS_HELPERS};
use super::preview_trust::pt_check;
use super::*;
use wolf_core::Liveness;
use wolf_gnome::preview_ui::{edit_press, EditPress};

/// The Markdown file the smoke saves, read-only before the app starts. Its name carries no
/// asserted term.
const RF_FILE: &str = "rfheron.md";

/// The body of [`RF_FILE`].
const RF_BODY_MD: &str = "# Heron\n\nA file the refusal smoke cannot write.";

/// The first line of the `:messages` readback, so an empty history still writes the file.
const RF_MARKER: &str = "rf readback";

/// The Ex error Neovim fails `write` with on a file that was read-only when it was opened, as
/// the plan's probe of the pinned Neovim measured: `'readonly'` is set at the open.
const RF_WRITE_ERROR: &str = "E45";

/// The text `tracing`'s warning for an error answer to `nvim_command` holds.
const RF_LOG_TEXT: &str = "nvim_command failed";

/// What each of [`RF_BODY`]'s exit codes means, for failure messages.
const RF_CODES: &str = "Exit 159: Neovim did not answer the `:messages` readback after the \
     Save and the Edit, so keys did not reach Neovim or Neovim is stuck.";

/// Body of [`failed_save_and_refused_edit_say_why_under_cage`], appended to
/// [`POINTER_PREAMBLE`] and [`EXTRAS_HELPERS`].
///
/// Edit [`RF_FILE`], press Ctrl+Shift+S, run `:WolfEdit` on the edit pane, capture the screen
/// for post-mortem and write Neovim's `:messages` to `$RF_READ` after [`RF_MARKER`].
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `159` | Neovim did not answer the readback |
const RF_BODY: &str = r#"
nvim_ex "e $RF_SOURCE"

# win.save: a named buffer is answered Write, so core sends `write`, which Neovim fails.
wtype -M ctrl -M shift -k s -m shift -m ctrl
sleep "$SETTLE"

# An edit pane is no preview, so the front-end refuses Edit before any RPC.
nvim_ex "WolfEdit"
grim "$OUT_PNG"

wtype -- ":call writefile(['$RF_MARKER'] + split(execute('messages'), \"\\n\"), '$RF_READ')"
wtype -k Return
wait_file "$RF_READ" || exit 159

hsend quit
exit 0
"#;

/// **A Save Neovim fails and an Edit the front-end refuses each say why in the message toast,
/// and the failed Save is logged.**
///
/// ## The scenario
///
/// One launch, in a cwd holding [`RF_FILE`] made read-only before the app starts. [`RF_BODY`]
/// edits it, presses Ctrl+Shift+S, runs `:WolfEdit` on its edit pane, and writes Neovim's
/// `:messages` back. The toast is Neovim's `ext_messages`, and an `ErrorMsg` `nvim_echo` with
/// history on is kept in `:messages`, which RF1 and RF3 read, as LR2 of
/// `preview_trust::refused_preview_link_says_why_in_the_toast_under_cage` reads it.
///
/// ## Assertions
///
/// Preconditions panic first. The three assertions are each evaluated and collected, and the
/// test fails at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran, the readback exists and opens with [`RF_MARKER`] | precondition |
/// | — | this process cannot open [`RF_FILE`] for writing | precondition |
/// | RF1 | the readback holds [`RF_WRITE_ERROR`] | discriminator |
/// | RF2 | a line of the cage log holds both [`RF_LOG_TEXT`] and [`RF_WRITE_ERROR`] | discriminator |
/// | RF3 | the readback holds the reason `edit_press` refuses an edit pane with | discriminator |
///
/// ## Premises
///
/// - Neovim shows no error an RPC request raised, so `write`'s `E45` reaches `:messages` only
///   through core's echo of the error `nvim_command` answered with.
/// - The worker runs the app as a user the permission bits bind, which the second
///   precondition measures, since a process that may write the file anyway makes no error.
#[test]
fn failed_save_and_refused_edit_say_why_under_cage() {
    const SMOKE: &str = "failed_save_and_refused_edit_say_why_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_relaunch_fixtures(SMOKE, &cwd, &[(RF_FILE, RF_BODY_MD)]);
    let source = cwd.join(RF_FILE);
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o444)).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: failed to make {} read-only: {e}",
            source.display()
        )
    });
    let write = std::fs::OpenOptions::new().write(true).open(&source);
    assert!(
        write
            .as_ref()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied),
        "{SMOKE}: premise: opening {} for writing must be refused with PermissionDenied, but it \
         answered {write:?}. A user the permission bits do not bind, such as root, lets Neovim \
         write the file, so there is no failed Save for RF1 and RF2 to see.",
        source.display()
    );

    let png = runtime_dir.join("wolf_gnome_rf.png");
    let read = runtime_dir.join("wolf_gnome_rf_read.txt");
    for path in [&png, &read] {
        clear_evidence(path, SMOKE);
    }

    let script = format!("{EXTRAS_HELPERS}\n{RF_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &png);
    cmd.env("RF_SOURCE", RF_FILE)
        .env("RF_MARKER", RF_MARKER)
        .env("RF_READ", &read);
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless refusal scenario");
    if !status.code().is_some_and(|code| RF_EXITS.contains(&code)) {
        assert_pointer_scenario_succeeded(SMOKE, status, &cwd, &png);
    }

    let evidence = Evidence {
        smoke: SMOKE,
        status,
        files: &[&read],
        codes: RF_CODES,
    };

    // --- Preconditions ----------------------------------------------------------------
    evidence.require(&[&read], "the readback");
    let messages = std::fs::read_to_string(&read).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: could not read the `:messages` readback {}: {e}",
            read.display()
        )
    });
    assert_eq!(
        messages.lines().next(),
        Some(RF_MARKER),
        "{SMOKE}: the readback does not open with its marker line, so it is not the file the \
         scenario's `writefile` wrote; it reads {messages:?}"
    );
    let log_path = runtime_dir.join(CAGE_LOG_NAME);
    let log = std::fs::read_to_string(&log_path).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: could not read the cage log {}: {e}. `cage_command` sends the app's stderr \
             there, so this smoke cannot see what the app logged.",
            log_path.display()
        )
    });
    let reason = match edit_press(Some(Liveness::Alive), false) {
        EditPress::Refuse(reason) => reason,
        EditPress::Edit => panic!(
            "{SMOKE}: premise: edit_press on a live edit pane must refuse, or `:WolfEdit` there \
             has nothing to say why about"
        ),
    };

    // --- The three assertions, collected -----------------------------------------------
    let mut failures = Vec::new();
    pt_check(
        &mut failures,
        "RF1",
        messages.contains(RF_WRITE_ERROR),
        || {
            format!(
                "the `:messages` readback does not hold {RF_WRITE_ERROR}; it reads {messages:?}. \
                 Core dropped the error `nvim_command` answered `write` with, or logged it \
                 without echoing it. With RF2 red too, core reported nothing, or Ctrl+Shift+S \
                 never sent the Save; a \"save not performed\" line in the cage log means the \
                 front-end refused the Save itself."
            )
        },
    );
    pt_check(
        &mut failures,
        "RF2",
        log.lines()
            .any(|line| line.contains(RF_LOG_TEXT) && line.contains(RF_WRITE_ERROR)),
        || {
            format!(
                "no line of the cage log {} holds both {RF_LOG_TEXT:?} and {RF_WRITE_ERROR}. \
                 With RF1 green, core echoed the error but its `tracing::warn!` reached no \
                 stderr: the app installs no `tracing` subscriber, or `WOLF_LOG` filters out \
                 warnings. With RF1 red too, core did not report the error at all.",
                log_path.display()
            )
        },
    );
    pt_check(&mut failures, "RF3", messages.contains(reason), || {
        format!(
            "the `:messages` readback does not hold edit_press's refusal {reason:?}; it reads \
             {messages:?}. With \"source not edited\" in the cage log {}, the front-end \
             refused the Edit and only logged why; with neither, `:WolfEdit` never reached \
             `AppShell::edit_source`.",
            log_path.display()
        )
    });

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} of the three assertions failed. Readback at {}; capture at {}.\n{}",
        failures.len(),
        read.display(),
        png.display(),
        failures.join("\n")
    );
}
