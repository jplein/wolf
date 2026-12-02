//! Tests for `wolf_gnome::save_ui::save_as_target`'s force rule: a path the save dialog answers
//! with is written with the forcing `saveas!` only when the file existed then, which GTK's
//! chooser has confirmed as an overwrite.
//!
//! Pure: no display, no compositor and no Neovim.

use std::path::{Path, PathBuf};

use wolf_gnome::save_ui::{save_as_target, SaveAsRequest};

/// An absolute path with a file name, which `save_as_target` accepts.
const CHOSEN: &str = "/home/u/proj/notes.md";

/// C4b.
#[test]
fn a_new_path_is_not_forced() {
    let got = save_as_target(Path::new(CHOSEN), false);
    assert_eq!(
        got,
        Some(SaveAsRequest {
            path: PathBuf::from(CHOSEN),
            force: false,
        }),
        "a path that did not exist when the dialog answered must be saved without force, so \
         `saveas` fails E13 over a file created since rather than clobber one nobody confirmed \
         overwriting. `force: true` means the force does not follow `existed`; `None` means the \
         path was refused"
    );
}

/// C4c.
#[test]
fn an_existing_path_is_forced() {
    let got = save_as_target(Path::new(CHOSEN), true);
    assert_eq!(
        got,
        Some(SaveAsRequest {
            path: PathBuf::from(CHOSEN),
            force: true,
        }),
        "a path that existed when the dialog answered, which GTK's chooser confirmed as an \
         overwrite, must be saved with force. `force: false` means the confirmed save fails E13 \
         and only a toast says so; `None` means the path was refused"
    );
}
