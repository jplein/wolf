//! The files the captive Neovim writes about its own state, and the frozen copy of the
//! saved state a smoke reads its windows and projects from.

use super::*;

/// Removes a stale evidence file and asserts it is gone BEFORE the scenario runs.
///
/// The temp cwd is fresh every run, so in practice nothing is ever removed here —
/// but a test whose evidence file could be a previous run's leftover is not
/// evidence, and this is the same clean-slate discipline every existing smoke
/// applies to its PNG. The assertion is what makes it non-vacuous: if the file
/// survives, every later assertion would be reading the wrong run.
pub(crate) fn clear_evidence(path: &Path, smoke: &str) {
    if path.exists() {
        std::fs::remove_file(path).unwrap_or_else(|e| {
            panic!(
                "{smoke}: failed to remove stale evidence file {}: {e}",
                path.display()
            )
        });
    }
    assert!(
        !path.exists(),
        "{smoke}: evidence file {} still exists after removal, so this run would read a PREVIOUS \
         run's evidence and could pass without the app doing anything at all.",
        path.display()
    );
}

/// Reads a file the captive Neovim (or the scenario) wrote, panicking with an
/// actionable message when it cannot be read.
pub(crate) fn read_readback(path: &Path, smoke: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| {
        panic!(
            "{smoke}: could not read the readback file {}: {e}. The scenario polls for this file \
             with `wait_file`, so a cage status of 0 together with an unreadable file here means \
             the file was written and then removed, or was written somewhere else (the path is \
             handed to Neovim as an ABSOLUTE env var, so it does not depend on Neovim's cwd).",
            path.display()
        )
    })
}

/// Reads a file whose whole content is one marker word, trimmed.
pub(crate) fn read_trimmed(path: &Path, smoke: &str) -> String {
    read_readback(path, smoke).trim().to_string()
}

/// Parses one whitespace-separated readback token as an `i64`.
pub(crate) fn parse_readback_int(token: &str, path: &Path, raw: &str, smoke: &str) -> i64 {
    token.parse::<i64>().unwrap_or_else(|e| {
        panic!(
            "{smoke}: readback token {token:?} in {} is not an integer ({e}). Raw file contents \
             were {raw:?}. Every readback integer is produced by a `printf('%d', …)` inside the \
             captive Neovim, so a non-integer means the typed Ex command did not execute as \
             written — check for a stray keystroke landing in the buffer instead of the cmdline.",
            path.display()
        )
    })
}

/// Reads a readback file and parses it into exactly `expected` integers.
///
/// Every integer readback goes through this, so a truncated or malformed file
/// produces ONE good message carrying the raw contents rather than four bespoke
/// ones.
pub(crate) fn read_ints(path: &Path, expected: usize, smoke: &str) -> Vec<i64> {
    let raw = read_readback(path, smoke);
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    assert!(
        tokens.len() == expected,
        "{smoke}: readback file {} holds {} whitespace-separated token(s), expected {expected}. \
         Raw contents were {raw:?}. A SHORT file usually means the `printf` format and its \
         argument list disagree; an EMPTY one means `writefile` ran with an empty list.",
        path.display(),
        tokens.len()
    );
    tokens
        .iter()
        .map(|t| parse_readback_int(t, path, &raw, smoke))
        .collect()
}

/// The fields of a persisted pane the smokes read. A zoom and a focus are not among them:
/// they are the tab's `zoomed` and `focused`, pane indices, not a pane's own fields.
pub(crate) struct LeafFields<'a> {
    /// The buffer path, or the source path of a preview, or a terminal's directory.
    pub(crate) path: &'a str,
    pub(crate) preview: bool,
    pub(crate) terminal: bool,
    /// An edit pane's saved cursor; `None` for any other kind.
    pub(crate) cursor: Option<Cursor>,
    /// An edit pane's saved first visible line; `None` for any other kind.
    pub(crate) top_line: Option<u32>,
    /// A preview pane's saved scroll fraction; `None` for any other kind.
    pub(crate) scroll: Option<f64>,
}

/// A persisted pane's [`LeafFields`].
///
/// Destructures a `Pane` on the smokes' behalf, so a kind or field added to it touches this
/// function and no smoke.
pub(crate) fn pane_fields(pane: &Pane) -> LeafFields<'_> {
    let (cursor, top_line, scroll) = match pane {
        Pane::Edit {
            cursor, top_line, ..
        } => (*cursor, *top_line, None),
        Pane::Preview { scroll, .. } => (None, None, *scroll),
        Pane::Terminal { .. } => (None, None, None),
    };
    LeafFields {
        path: pane.path(),
        preview: matches!(pane, Pane::Preview { .. }),
        terminal: matches!(pane, Pane::Terminal { .. }),
        cursor,
        top_line,
        scroll,
    }
}

/// A persisted node's [`LeafFields`] — `None` for a layout.
pub(crate) fn leaf_fields(node: &Node) -> Option<LeafFields<'_>> {
    match node {
        Node::Pane(pane) => Some(pane_fields(pane)),
        Node::Layout(_) => None,
    }
}

/// The file NAME of a persisted pane's path — `None` for a layout, and `None` for a
/// pane whose path is empty or has no final component.
pub(crate) fn leaf_tail(node: &Node) -> Option<&str> {
    leaf_fields(node).and_then(|leaf| Path::new(leaf.path).file_name().and_then(OsStr::to_str))
}

/// The buffer NAMES a `tabpagebuflist()` readback reports, SORTED.
///
/// The scenario joins them with a COMMA rather than a space, because a preview
/// scratch's own name carries one (`Preview: <cwd-relative path>`), and this sorts
/// them so the caller asserts on the SET of buffers rather than on nvim's window
/// order — which for a `:vsplit` depends on `'splitright'` and is not what any
/// assertion here is about.
///
/// WHICH name each scenario writes is the scenario's own choice, not this function's:
/// most reduce it to the tail with `:t`, while `POINTER_LINK_BODY` writes
/// `bufname(b)` raw because its fixtures live in a subdirectory a tail would drop.
/// This only splits, trims and sorts.
pub(crate) fn read_window_buffer_names(path: &Path, smoke: &str) -> Vec<String> {
    let raw = read_readback(path, smoke);
    let mut names: Vec<String> = raw
        .trim()
        .split(',')
        .map(|name| name.trim().to_string())
        .collect();
    assert!(
        names.iter().all(|name| !name.is_empty()),
        "{smoke}: the window-buffer readback {} holds an EMPTY name among {names:?}. Raw contents \
         were {raw:?}. An empty entry means a window is bound to an unnamed buffer, or that the \
         typed `writefile` produced no list at all.",
        path.display()
    );
    names.sort();
    names
}

/// Whether a persisted pane is a Markdown PREVIEW — `None` for a layout.
///
/// Read beside [`leaf_tail`] rather than folded into it: the two answer different
/// questions about one leaf, and a `(tail, preview)` pair is what
/// `preview_pane_renders_and_edit_source_returns_under_cage` compares as a set.
pub(crate) fn leaf_preview(node: &Node) -> Option<bool> {
    leaf_fields(node).map(|leaf| leaf.preview)
}

/// The state database's file name, from `specs/application-state.md` §1.
pub(crate) const STATE_DB_NAME: &str = "wolf.sqlite";

/// The directory under `runtime_dir` the prelude's `freeze_state` copies a state database
/// into, removed first so a copy from an earlier run cannot answer for this one. Under
/// `XDG_RUNTIME_DIR`, so the sidebar never lists it; `freeze_state` creates it.
pub(crate) fn frozen_state_dir(runtime_dir: &Path, name: &str, smoke: &str) -> PathBuf {
    let dir = runtime_dir.join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap_or_else(|e| {
            panic!(
                "{smoke}: failed to remove the stale frozen state dir {}: {e}",
                dir.display()
            )
        });
    }
    dir
}

/// The window state saved in `frozen`, a copy the prelude's `freeze_state` made of a state
/// directory, read through `AppStateStore` as the app reads it at launch.
///
/// Panics naming `what` when the copy holds no `wolf.sqlite`, or one with no window state.
/// The store creates the database at its first open, so the file alone proves no save.
pub(crate) fn frozen_window_state(frozen: &Path, smoke: &str, what: &str) -> WindowState {
    let db = frozen.join(STATE_DB_NAME);
    assert!(
        db.is_file(),
        "{smoke}: {what}: the frozen copy {} holds no {STATE_DB_NAME}, so the scenario never \
         froze one; it exits with its own code when the app wrote none",
        frozen.display()
    );
    AppStateStore::open(frozen)
        .window_state()
        .unwrap_or_else(|| {
            panic!(
            "{smoke}: {what}: the frozen {} holds no window state. The database exists from the \
             store's first open, so this means no write was ever committed: the coordinator \
             submitted nothing, every tab's gather gate stayed shut and no tab had a seed, or the \
             writer was not flushed before the quit. A row that does not parse as \
             `wolf_core::app_state::SavedWindowState` reads the same way.",
            db.display()
        )
        })
}

/// `directory`'s project state in `frozen`, a copy `freeze_state` made, or `None`.
pub(crate) fn frozen_project_state(frozen: &Path, directory: &str) -> Option<ProjectState> {
    AppStateStore::open(frozen).project_state(directory)
}

/// The file name of every pane under `node`, in depth-first order: the order a tab's
/// `zoomed` indexes. `None` for a pane whose path has no file name, such as an empty one.
pub(crate) fn pane_tails(node: &Node) -> Vec<Option<String>> {
    node.panes()
        .into_iter()
        .map(|pane| {
            Path::new(pane.path())
                .file_name()
                .and_then(OsStr::to_str)
                .map(str::to_owned)
        })
        .collect()
}
