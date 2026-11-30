//! Real-Neovim tests that a document's modelines set no option in the captive Neovim: a file
//! opened, split in or restored keeps its swap file and its `'buftype'`, and prose shaped like a
//! modeline raises nothing.
//!
//! Drives a REAL, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`),
//! no mocks.
//!
//! ## Premises about Neovim (measured against the pinned 0.12.6, not assumed)
//!
//! - With `'modeline'` on, a last line `<!-- vim: set noswapfile buftype=nofile : -->` turns the
//!   buffer's `'swapfile'` off, which deletes the swap file `:edit` made, and makes it `nofile`.
//!   It does so on an `InputEvent::Open` and on the `:edit` of a `rebuild_layout` leaf alike.
//! - With `'modeline'` on, a line `Some notes, ex: buy milk` within the first or last five lines
//!   raises `E518: Unknown option: buy`, and `wolf_open_split_left` then answers `0`.
//! - A fixture has a swap file only under `short_tempdir()`, so each test's cwd is one.
//!
//! The probe (`common::probe_values`) queues behind the input that opened the file, so it reads
//! the window the open left current.

mod common;

use std::path::Path;

use wolf_core::{InputEvent, WolfCore};

/// A document whose last line is a real modeline, which would turn the swap off and make the
/// buffer `nofile`.
const MODELINE_DOC: &str = "body\n<!-- vim: set noswapfile buftype=nofile : -->\n";

/// Prose whose second line parses as a modeline setting an unknown option, `buy`.
const PROSE_DOC: &str = "line one\nSome notes, ex: buy milk\n";

/// Writes `content` to `<cwd>/<name>` and returns the path.
fn write_fixture(cwd: &Path, name: &str, content: &str) -> std::path::PathBuf {
    let path = cwd.join(name);
    std::fs::write(&path, content)
        .unwrap_or_else(|e| panic!("failed to write the fixture {}: {e}", path.display()));
    path
}

/// The current window's `'swapfile'`, `'buftype'`, whether its swap file exists, and its file's
/// name, in that order.
fn swap_state(core: &WolfCore) -> Vec<String> {
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    common::probe_values(
        core,
        &[
            "string(&l:swapfile)",
            "&buftype",
            "filereadable(swapname('%'))",
            "expand('%:t')",
        ],
        &probe_dir.path().join("swap.txt"),
    )
}

/// Asserts what [`swap_state`] read for `name` after `how`: the modeline set neither option.
fn assert_modeline_ignored(vals: &[String], name: &str, how: &str) {
    assert_eq!(
        vals[3], name,
        "precondition: after {how} the current window must show {name}, or the options below \
         are another buffer's; it shows {:?}",
        vals[3]
    );
    assert_eq!(
        vals[0], "1",
        "after {how}, {name}'s 'swapfile' must stay on. 0 means Neovim read the document's \
         `vim: set noswapfile` modeline, so 'modeline' is on and a document can set the editor's \
         options"
    );
    assert_eq!(
        vals[1], "",
        "after {how}, {name}'s 'buftype' must stay empty. `nofile` means Neovim read the \
         document's modeline, so the buffer could no longer be saved"
    );
    assert_eq!(
        vals[2], "1",
        "after {how}, {name}'s swap file must exist. 0 with 'swapfile' on means no swap was made \
         for it, so crash recovery would find nothing; with 'swapfile' off, the modeline deleted it"
    );
}

/// `InputEvent::Open` of a file whose last line is a real modeline leaves its swap on and its
/// `'buftype'` empty.
#[test]
fn an_opened_files_modeline_sets_no_option() {
    let (_dir, cwd) = common::short_tempdir();
    let file = write_fixture(&cwd, "real.md", MODELINE_DOC);
    let (core, _waiter) = common::start_core_at(cwd);

    core.send_input(InputEvent::Open { path: file });
    let vals = swap_state(&core);
    assert_modeline_ignored(&vals, "real.md", "InputEvent::Open");

    core.shutdown().expect("shutdown should be Ok");
}

/// `open_split_left` of prose shaped like a modeline opens the split: with modelines read, its
/// `E518` makes the helper answer `0`.
#[test]
fn prose_shaped_like_a_modeline_opens_a_split() {
    let (_dir, cwd) = common::short_tempdir();
    let file = write_fixture(&cwd, "prose.md", PROSE_DOC);
    let (core, _waiter) = common::start_core_at(cwd);

    let win = core.open_split_left(&file);
    assert!(
        win > 0,
        "open_split_left of {} must answer the new window's handle, but it answered {win}. 0 \
         means the helper raised, as Neovim's `E518: Unknown option: buy` does when it reads the \
         prose line `Some notes, ex: buy milk` as a modeline",
        file.display()
    );

    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let vals = common::probe_values(
        &core,
        &[&format!("fnamemodify(bufname(winbufnr({win})), ':t')")],
        &probe_dir.path().join("split.txt"),
    );
    assert_eq!(
        vals[0], "prose.md",
        "the window open_split_left answered, {win}, must show prose.md; it shows {:?}, so the \
         handle is not the split the file opened in",
        vals[0]
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `rebuild_layout` of one leaf on a file whose last line is a real modeline leaves its swap on
/// and its `'buftype'` empty.
#[test]
fn a_restored_files_modeline_sets_no_option() {
    let (_dir, cwd) = common::short_tempdir();
    let file = write_fixture(&cwd, "real.md", MODELINE_DOC);
    let (core, _waiter) = common::start_core_at(cwd);

    let spec = format!(r#"{{"leaf":true,"path":"{}"}}"#, file.display());
    let handles = core.rebuild_layout(&spec);
    assert_eq!(
        handles.len(),
        1,
        "rebuild_layout of one leaf must answer one window handle; it answered {handles:?}, \
         and none means the rebuild failed"
    );

    let vals = swap_state(&core);
    assert_modeline_ignored(&vals, "real.md", "rebuild_layout");

    core.shutdown().expect("shutdown should be Ok");
}
