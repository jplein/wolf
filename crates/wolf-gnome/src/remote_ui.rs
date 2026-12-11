//! The pure, GTK-free rules of a tab on another machine (`specs/application-state.md` §6): what
//! Open Remote Folder takes from its fields, what Open File and Save As take from a typed path,
//! and the refusals of each. The dialogs are `remote_dialogs.rs`'s, and the broker calls
//! [`crate::tab_core`]'s.
//!
//! Its pure seams are `remote_folder`, `typed_path`, `remote_folder_not_opened` and
//! `machines_not_reached`.

/// Open File's or Save As's refusal of a typed path in a tab on another machine: blank, or from
/// `~`.
pub const TYPED_PATH_REFUSED: &str =
    "File not opened: type a path from / or from the session's folder";

/// A folder on another machine: the machine, by the name given to `ssh`, and the path as typed,
/// which that machine's broker checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteFolder {
    /// The machine, by the name given to `ssh`.
    pub machine: String,
    /// The path as typed: absolute, from `~`, or relative to the machine's home.
    pub path: String,
}

/// The folder Open Remote Folder opens for its fields: each trimmed of spaces and line breaks,
/// as a pasted path ends with one, and `None` when either is blank.
#[must_use]
pub fn remote_folder(machine: &str, path: &str) -> Option<RemoteFolder> {
    let machine = machine.trim();
    let path = path.trim();
    if machine.is_empty() || path.is_empty() {
        return None;
    }
    Some(RemoteFolder {
        machine: machine.to_owned(),
        path: path.to_owned(),
    })
}

/// The path Open File or Save As in a tab on another machine takes, trimmed: absolute, or
/// relative to the session's folder. `None` when blank, or when it starts with `~`, which the
/// session's Neovim takes as a file named `~` under its folder rather than the home directory.
#[must_use]
pub fn typed_path(typed: &str) -> Option<String> {
    let path = typed.trim();
    if path.is_empty() || path.starts_with('~') {
        return None;
    }
    Some(path.to_owned())
}

/// Open Remote Folder's refusal for `path` on `machine`: `error` is why, as `ssh` or the
/// machine's broker gave it.
#[must_use]
pub fn remote_folder_not_opened(machine: &str, path: &str, error: &str) -> String {
    format!("Remote folder not opened for {machine}:{path}: {error}")
}

/// What a launch's toast says when it left out the tabs of `machines`, whose brokers it could not
/// reach, keeping their references for the next launch: the machines sorted, `None` for none.
#[must_use]
pub fn machines_not_reached(machines: &[String]) -> Option<String> {
    if machines.is_empty() {
        return None;
    }
    let mut named = machines.to_vec();
    named.sort();
    Some(format!(
        "Tabs not restored: could not reach {}; the next launch tries again",
        named.join(", ")
    ))
}
