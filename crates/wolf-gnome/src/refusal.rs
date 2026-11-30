//! The surface that says why a user action did not happen.
//!
//! Every site that refuses or fails a user action reports through [`refuse`], which logs the
//! message and shows it in the message toast of the tab the user acted in. A programming error,
//! a broken invariant or a diagnostic for developers writes stderr alone: a user launched from
//! the desktop never sees stderr, and a toast is for what the user can act on.

use std::io::Write;

use wolf_core::Liveness;

use crate::tab_view::CoreCell;

/// Whether a refusal shows in the toast of a tab whose Neovim is `liveness`, `None` when the
/// tab's core is gone.
///
/// Only a live Neovim shows it. A stalled or dead one is under the stall or crash overlay,
/// which already says why, and an echo queued to it is state, not typing, so it would survive
/// a restart and show out of context.
#[must_use]
pub fn shows_in_toast(liveness: Option<Liveness>) -> bool {
    match liveness {
        Some(Liveness::Alive) => true,
        Some(Liveness::NotResponding | Liveness::Dead) | None => false,
    }
}

/// `message` with its first character uppercased: a site's text as the toast shows it.
///
/// Sites keep their lowercase text because the log line `wolf-gnome: <message>` is quoted
/// verbatim by smokes and docs.
#[must_use]
pub fn toast_text(message: &str) -> String {
    let mut chars = message.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Says why a user action did not happen: logs `wolf-gnome: <message>` to stderr, and shows
/// [`toast_text`] of it in `core`'s message toast when [`shows_in_toast`] holds for its Neovim.
///
/// `core` is the cell of the tab the user acted in, `None` when there is none. Every site that
/// refuses or fails a user action reports through here; a programming error or a developer
/// diagnostic writes stderr alone. The log goes through `write_all` with its result discarded,
/// because the standard print macro panics on a failed stderr write.
pub fn refuse(core: Option<&CoreCell>, message: &str) {
    let _ = std::io::stderr().write_all(format!("wolf-gnome: {message}\n").as_bytes());
    let Some(cell) = core else {
        return;
    };
    if let Some(core) = cell.borrow().as_ref() {
        if shows_in_toast(Some(core.liveness())) {
            core.echo_error(&toast_text(message));
        }
    }
}
