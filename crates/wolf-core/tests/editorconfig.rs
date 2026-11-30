//! Real-Neovim tests of a project's EditorConfig in the captive Neovim: its
//! `trim_trailing_whitespace` spares a Markdown save's two-space hard break and still trims
//! other files, and its `spelling_language` wins over the `en` that `WolfSpell` sets on a prose
//! buffer, for an opened file and a new untitled one alike.
//!
//! Drives a REAL, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`),
//! no mocks.
//!
//! ## Premises about Neovim (measured against the pinned 0.12.6, not assumed)
//!
//! - Neovim's built-in EditorConfig plugin applies a `.editorconfig` in the file's directory.
//!   Its `trim_trailing_whitespace = true` strips `hard  ` to `hard` on save.
//! - On `:edit`, EditorConfig's `BufRead` runs after filetype detection, so its
//!   `spelling_language` is set after `WolfSpell`'s FileType callback. A new untitled buffer is
//!   named before its filetype is set, so there `WolfSpell` runs last.
//! - The startup buffer is named inside `VimEnter`, where autocmds do not nest, so EditorConfig
//!   never applies to it, and no `de` buffer exists before a test makes one.
//! - Typing `hard  `, Enter, in insert mode keeps both trailing spaces (Markdown buffer, `init.lua`
//!   loaded).
//!
//! Every test makes a `de` buffer, and the pinned Neovim ships no `de.utf-8.spl`. So each one
//! first installs a copy of the shipped `en.utf-8.spl` as `de` in the durable spell dir, where
//! Neovim finds it, so that no download prompt can take the keys a test types.

mod common;

use std::path::{Path, PathBuf};

use common::{ch, key, poll_until, probe_values, type_str, FlushWaiter};
use wolf_core::{InputEvent, Key, WolfCore};

/// The project's EditorConfig: every file is trimmed and spelled in German. `root = true` stops
/// Neovim's search at the project, so no `.editorconfig` above the temp dir can reach the tests.
const EDITORCONFIG: &str =
    "root = true\n\n[*]\ntrim_trailing_whitespace = true\nspelling_language = de\n";

/// A Markdown line ending in a two-space hard break.
const HARD_BREAK: &str = "hard  ";

/// Starts a core in a fresh project holding [`EDITORCONFIG`], with a `de` spell file installed.
fn start_in_project() -> (WolfCore, FlushWaiter, PathBuf) {
    let cwd = common::fresh_cwd();
    std::fs::write(cwd.join(".editorconfig"), EDITORCONFIG)
        .unwrap_or_else(|e| panic!("failed to write {}/.editorconfig: {e}", cwd.display()));
    let (core, waiter) = common::start_core_at(cwd.clone());
    install_de_spell_file(&core);
    (core, waiter, cwd)
}

/// Copies the shipped `en.utf-8.spl` to `<state_dir>/spell/de.utf-8.spl`, through a temp file
/// and a rename, because the binary's tests share the state dir and may install it at once.
fn install_de_spell_file(core: &WolfCore) {
    let src = common::shipped_en_spell_file(core);
    let spell_dir = common::hermetic_state_dir().join("spell");
    let tmp = tempfile::NamedTempFile::new_in(&spell_dir).unwrap_or_else(|e| {
        panic!(
            "failed to create a temp file in the spell dir {}: {e}",
            spell_dir.display()
        )
    });
    std::fs::copy(&src, tmp.path())
        .unwrap_or_else(|e| panic!("failed to copy {}: {e}", src.display()));
    tmp.persist(spell_dir.join("de.utf-8.spl"))
        .unwrap_or_else(|e| panic!("failed to install de.utf-8.spl: {e}"));
}

/// Writes `content` to `<cwd>/<name>` and returns the path.
fn write_fixture(cwd: &Path, name: &str, content: &str) -> PathBuf {
    let path = cwd.join(name);
    std::fs::write(&path, content)
        .unwrap_or_else(|e| panic!("failed to write the fixture {}: {e}", path.display()));
    path
}

/// Evaluates `exprs` in the live Neovim, through a probe file of its own.
fn probe(core: &WolfCore, exprs: &[&str]) -> Vec<String> {
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    probe_values(core, exprs, &probe_dir.path().join("probe.txt"))
}

/// Saves the current buffer and returns `path`'s text once it contains `marker`, which only the
/// test's own edit wrote.
fn save_and_read(core: &WolfCore, waiter: &FlushWaiter, path: &Path, marker: &str) -> String {
    core.send_input(InputEvent::Save);
    poll_until(
        waiter,
        &format!(
            "{} to hold the edit {marker:?} after Save; a timeout means the save never landed",
            path.display()
        ),
        || std::fs::read_to_string(path).unwrap_or_else(|e| format!("<unreadable: {e}>")),
        |text| text.contains(marker),
    )
}

/// Opens `name` with `content` in the project, types `Go{marker}<Esc>` and saves it, returning
/// the saved text.
fn open_append_and_save(
    core: &WolfCore,
    waiter: &FlushWaiter,
    cwd: &Path,
    name: &str,
    content: &str,
    marker: &str,
) -> String {
    let file = write_fixture(cwd, name, content);
    core.send_input(InputEvent::Open { path: file.clone() });
    type_str(core, "Go");
    type_str(core, marker);
    core.send_input(key(Key::Esc));
    save_and_read(core, waiter, &file, marker)
}

/// Asserts that the project's `.editorconfig` reached the current buffer: `b:editorconfig` holds
/// its trim property. Without it, a kept hard break proves nothing about the override.
fn assert_editorconfig_applied(core: &WolfCore, what: &str) {
    let vals = probe(
        core,
        &["get(get(b:, 'editorconfig', {}), 'trim_trailing_whitespace', '')"],
    );
    assert_eq!(
        vals[0], "true",
        "precondition: {what} must carry the project's trim_trailing_whitespace in \
         b:editorconfig; {:?} means Neovim's EditorConfig plugin never applied the project's \
         file to it, so the save below tests no override",
        vals[0]
    );
}

/// Saving an opened Markdown file keeps its two-space hard break.
#[test]
fn an_opened_markdown_file_keeps_its_hard_break_on_save() {
    let (core, waiter, cwd) = start_in_project();
    let text = open_append_and_save(&core, &waiter, &cwd, "notes.md", "hard  \nbreak\n", "end");
    assert_editorconfig_applied(&core, "the opened notes.md");

    assert_eq!(
        text.lines().next(),
        Some(HARD_BREAK),
        "a Markdown save must keep line 1's two trailing spaces, a hard break. `hard` means \
         EditorConfig's trim_trailing_whitespace ran on the Markdown buffer. The file reads \
         {text:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Saving a new untitled Markdown buffer keeps its two-space hard break, though its filetype is
/// set after EditorConfig applies.
#[test]
fn an_untitled_markdown_buffer_keeps_its_hard_break_on_save() {
    let (core, waiter, _cwd) = start_in_project();
    core.send_input(InputEvent::NewBuffer);
    let vals = probe(&core, &["expand('%:p')", "&filetype"]);
    assert_eq!(
        vals[1], "markdown",
        "precondition: InputEvent::NewBuffer must make a Markdown buffer; its filetype is {:?}",
        vals[1]
    );
    let path = PathBuf::from(&vals[0]);
    assert_editorconfig_applied(&core, "the untitled buffer");

    core.send_input(ch('i'));
    type_str(&core, HARD_BREAK);
    core.send_input(key(Key::Enter));
    type_str(&core, "break");
    core.send_input(key(Key::Esc));
    let text = save_and_read(&core, &waiter, &path, "break");

    assert_eq!(
        text.lines().next(),
        Some(HARD_BREAK),
        "an untitled Markdown buffer's save must keep line 1's two trailing spaces. `hard` means \
         EditorConfig's trim ran, as when the Markdown check is made where the property applies, \
         before the buffer's filetype is set. The file reads {text:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// An opened Markdown file takes the project's `spelling_language`.
#[test]
fn an_opened_markdown_file_takes_the_projects_language() {
    let (core, _waiter, cwd) = start_in_project();
    let file = write_fixture(&cwd, "notes.md", "plain words\n");
    core.send_input(InputEvent::Open { path: file });
    let vals = probe(&core, &["&spelllang", "&filetype", "string(&l:spell)"]);

    assert_eq!(
        vals[1], "markdown",
        "precondition: notes.md must open as Markdown; its filetype is {:?}",
        vals[1]
    );
    assert_eq!(
        vals[2], "1",
        "precondition: WolfSpell must turn 'spell' on for the opened Markdown file"
    );
    assert_eq!(
        vals[0], "de",
        "the opened Markdown file's 'spelllang' must be the project's spelling_language. `en` \
         means WolfSpell's default overwrote it, or EditorConfig did not apply; it reads {:?}",
        vals[0]
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A new untitled Markdown buffer takes the project's `spelling_language`, though `WolfSpell`'s
/// FileType callback runs after EditorConfig applies to it.
#[test]
fn an_untitled_markdown_buffer_takes_the_projects_language() {
    let (core, _waiter, _cwd) = start_in_project();
    core.send_input(InputEvent::NewBuffer);
    let vals = probe(
        &core,
        &[
            "&spelllang",
            "&filetype",
            "get(get(b:, 'editorconfig', {}), 'spelling_language', '')",
        ],
    );

    assert_eq!(
        vals[1], "markdown",
        "precondition: InputEvent::NewBuffer must make a Markdown buffer; its filetype is {:?}",
        vals[1]
    );
    assert_eq!(
        vals[2], "de",
        "precondition: the untitled buffer's b:editorconfig must hold the project's \
         spelling_language; {:?} means EditorConfig never applied to the named buffer",
        vals[2]
    );
    assert_eq!(
        vals[0], "de",
        "the untitled Markdown buffer's 'spelllang' must be the project's spelling_language. `en` \
         means WolfSpell's FileType callback, which runs after the buffer is named, overwrote it; \
         it reads {:?}",
        vals[0]
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Saving an opened text file still trims its trailing whitespace: the Markdown exception is
/// Markdown's alone.
#[test]
fn a_text_file_is_still_trimmed_on_save() {
    let (core, waiter, cwd) = start_in_project();
    let text = open_append_and_save(&core, &waiter, &cwd, "notes.txt", "trail  \nbody\n", "end");
    let vals = probe(&core, &["&filetype"]);
    assert_eq!(
        vals[0], "text",
        "precondition: notes.txt must open as filetype text; it is {:?}",
        vals[0]
    );

    assert_eq!(
        text.lines().next(),
        Some("trail"),
        "a text file's save must trim line 1's trailing spaces, as the project's \
         trim_trailing_whitespace asks. `trail  ` means the trim no longer runs on any file, or \
         the Markdown exception covers text too. The file reads {text:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}
