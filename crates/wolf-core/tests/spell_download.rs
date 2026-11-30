//! Real-Neovim tests of a missing spell file in the captive Neovim: the download prompt shows on
//! the command line and takes an answer, the file lands in the durable `WOLF_SPELL_DIR`, where
//! Neovim finds it, a Neovim with no `curl` toasts instead of prompting, and a restore that sets
//! a missing language prompts once, after the restore has returned.
//!
//! Drives a REAL, hermetic Neovim (via `WOLF_NVIM_BIN`, resolved by `common::require_nvim_bin`),
//! no mocks. No gate has network, so a download is served from a `file://` directory through
//! the real `curl`, by pointing `require('nvim.spellfile').config` at it.
//!
//! ## Premises about Neovim (measured against the pinned 0.12.6, not assumed)
//!
//! - Setting `'spelllang'` to a language with no spell file, while `'spell'` is on and outside
//!   an autocmd, fires `SpellFileMissing`. So does a two-leaf `wolf_rebuild_layout` in a project
//!   whose EditorConfig names such a language, inside the call.
//! - `require('nvim.spellfile').get` prompts with `No spell file found for <lang> (utf-8).
//!   Download? [y/N] ` through `vim.fn.input`, which shows as the active command line's
//!   `prompt`. It downloads synchronously, with `vim.wait`, so it returns once the file is saved.
//! - After a download the plugin runs `setlocal spell!`, which leaves `'spell'` off.
//! - The pinned Neovim ships only `en.utf-8.spl`, so each test's language has none until the
//!   test installs one. Every test uses its own language, since the binary's tests share one
//!   `WOLF_SPELL_DIR`, and each fixture is a copy of `en.utf-8.spl` under that language's name.

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{ch, ex_command, key, poll_until, probe_values, settle_for, FlushWaiter};
use wolf_core::{InputEvent, Key, Snapshot, WolfCore};

/// How long [`a_restore_in_a_project_with_a_missing_language_prompts_afterwards`] waits after
/// its `:edit` for a second prompt to show. Widen it if the case flakes; never tighten it.
const SECOND_PROMPT_SETTLE: Duration = Duration::from_millis(500);

/// What a test reads of the snapshot, as owned values, so no read guard outlives the read.
#[derive(Debug)]
struct Seen {
    cmdline_active: bool,
    cmdline_prompt: String,
    toast_text: String,
}

impl Seen {
    fn read(core: &WolfCore) -> Self {
        let snap = core.read_snapshot();
        Self {
            cmdline_active: snap.cmdline.active,
            cmdline_prompt: snap.cmdline.prompt.clone(),
            toast_text: joined_toast(&snap),
        }
    }

    /// The download prompt for `lang` is up on the command line.
    fn asks_for(&self, lang: &str) -> bool {
        self.cmdline_active
            && self
                .cmdline_prompt
                .contains(&format!("No spell file found for {lang}"))
    }

    /// Any prompt is up on the command line.
    fn prompting(&self) -> bool {
        self.cmdline_active && !self.cmdline_prompt.is_empty()
    }
}

/// Every toast line's text, joined by newlines.
fn joined_toast(snap: &Snapshot) -> String {
    snap.toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Writes `content` to `<dir>/<name>` and returns the path.
fn write_fixture(dir: &Path, name: &str, content: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, content)
        .unwrap_or_else(|e| panic!("failed to write the fixture {}: {e}", path.display()));
    path
}

/// Evaluates `exprs` in the live Neovim, through a probe file of its own.
fn probe(core: &WolfCore, exprs: &[&str]) -> Vec<String> {
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    probe_values(core, exprs, &probe_dir.path().join("probe.txt"))
}

/// Starts a core in a fresh project whose `.editorconfig` is `editorconfig`, with `notes.md`
/// opened in it when `open_notes`.
fn start_in_project(editorconfig: &str, open_notes: bool) -> (WolfCore, FlushWaiter, PathBuf) {
    let cwd = common::fresh_cwd();
    write_fixture(&cwd, ".editorconfig", editorconfig);
    let notes = write_fixture(&cwd, "notes.md", "plain words\n");
    let (core, waiter) = common::start_core_at(cwd.clone());
    if open_notes {
        core.send_input(InputEvent::Open { path: notes });
    }
    (core, waiter, cwd)
}

/// A `.editorconfig` that ends Neovim's search at the project and sets nothing, so that no
/// file above the temp dir can name a language.
const ROOT_ONLY: &str = "root = true\n";

/// Copies the shipped `en.utf-8.spl` to `<dir>/<lang>.utf-8.spl` and returns the copy's path.
fn install_spell_file(core: &WolfCore, dir: &Path, lang: &str) -> PathBuf {
    let src = common::shipped_en_spell_file(core);
    let dst = dir.join(format!("{lang}.utf-8.spl"));
    std::fs::copy(&src, &dst)
        .unwrap_or_else(|e| panic!("failed to copy {} to {}: {e}", src.display(), dst.display()));
    dst
}

/// A typed `'spelllang'` with no spell file prompts on the command line, `y` downloads the file
/// into `WOLF_SPELL_DIR`, and the window's `'spell'` is back on afterwards.
#[test]
fn a_typed_missing_language_prompts_and_downloads_into_the_spell_dir() {
    let (core, waiter, _cwd) = start_in_project(ROOT_ONLY, true);
    let served = tempfile::tempdir().expect("failed to create the served dir");
    let fixture = install_spell_file(&core, served.path(), "de");
    let fixture_bytes = std::fs::read(&fixture).expect("failed to read the fixture spell file");

    ex_command(
        &core,
        &format!(
            "lua require('nvim.spellfile').config({{ url = 'file://{}' }})",
            served.path().display()
        ),
    );
    ex_command(&core, "setlocal spelllang=de");

    poll_until(
        &waiter,
        "the command line to ask `No spell file found for de` after a typed `setlocal \
         spelllang=de`. A toast naming curl means Neovim finds no curl on PATH; nothing at all \
         means the prompt never showed, or showed where the snapshot's command line cannot hold \
         it",
        || Seen::read(&core),
        |seen| seen.asks_for("de"),
    );
    core.send_input(ch('y'));
    core.send_input(key(Key::Enter));

    let landed = common::hermetic_state_dir()
        .join("spell")
        .join("de.utf-8.spl");
    poll_until(
        &waiter,
        &format!(
            "{} to reach the served file's {} bytes after `y`. A timeout means the answer never \
             reached the prompt, the download failed (the toast says why), or it was saved \
             outside WOLF_SPELL_DIR, such as in the private stdpath('data')/site/spell, which \
             is lost at quit",
            landed.display(),
            fixture_bytes.len()
        ),
        || std::fs::metadata(&landed).map(|m| m.len()).ok(),
        |len| *len == Some(fixture_bytes.len() as u64),
    );
    assert!(
        std::fs::read(&landed).is_ok_and(|bytes| bytes == fixture_bytes),
        "{} has the served file's length but other bytes, so it is not the download",
        landed.display()
    );

    let vals = probe(&core, &["string(&l:spell)", "&spelllang"]);
    assert_eq!(
        vals[1], "de",
        "precondition: the window's 'spelllang' must still be de after the download; it is {:?}",
        vals[1]
    );
    assert_eq!(
        vals[0], "1",
        "the window's 'spell' must be on after the download. 0 means the plugin's reload, which \
         runs `setlocal spell!`, left spell checking off and nothing put it back"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A spell file in `WOLF_SPELL_DIR` is on Neovim's runtime path, so Neovim finds it.
#[test]
fn a_spell_file_in_the_spell_dir_is_found() {
    let (core, _waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let spell_dir = common::hermetic_state_dir().join("spell");
    let installed = install_spell_file(&core, &spell_dir, "nl");

    let vals = probe(
        &core,
        &["luaeval(\"vim.api.nvim_get_runtime_file('spell/nl.utf-8.spl', false)[1] or ''\")"],
    );
    assert!(
        !vals[0].is_empty(),
        "Neovim must find spell/nl.utf-8.spl on its runtime path once it is in WOLF_SPELL_DIR \
         ({}), but found none: no runtime path entry reaches that dir, so a downloaded spell file \
         would never load",
        installed.display()
    );
    let found = std::fs::canonicalize(&vals[0])
        .unwrap_or_else(|e| panic!("failed to canonicalize the found {:?}: {e}", vals[0]));
    let expected =
        std::fs::canonicalize(&installed).expect("failed to canonicalize the installed file");
    assert_eq!(
        found, expected,
        "the spell/nl.utf-8.spl Neovim finds first must be the one in WOLF_SPELL_DIR; it found \
         {:?}, another copy",
        vals[0]
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// With no `curl` on `PATH`, a missing language toasts a warning naming `curl` and the language,
/// and raises no prompt that could not succeed.
#[test]
fn without_curl_a_missing_language_toasts_instead_of_prompting() {
    let (core, waiter, _cwd) = start_in_project(ROOT_ONLY, true);
    let empty = tempfile::tempdir().expect("failed to create the empty PATH dir");
    ex_command(
        &core,
        &format!("lua vim.env.PATH = '{}'", empty.path().display()),
    );
    ex_command(&core, "setlocal spelllang=fr");

    let seen = poll_until(
        &waiter,
        "a toast naming curl and fr after a typed `setlocal spelllang=fr` with no curl on PATH. \
         The command line asking `No spell file found for fr` means the download was offered \
         without curl to run it; nothing means no handler ran for the missing language",
        || Seen::read(&core),
        |seen| seen.toast_text.contains("curl") && seen.toast_text.contains("fr"),
    );
    assert!(
        !seen.prompting(),
        "with no curl, the missing language must raise no prompt, yet the command line asks \
         {:?}",
        seen.cmdline_prompt
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A two-leaf restore in a project whose EditorConfig names a missing language returns its two
/// windows, then prompts once; a later buffer in that language asks nothing more.
#[test]
fn a_restore_in_a_project_with_a_missing_language_prompts_afterwards() {
    let (core, waiter, cwd) =
        start_in_project("root = true\n\n[*]\nspelling_language = it\n", false);
    let a = write_fixture(&cwd, "a.md", "first leaf\n");
    let b = write_fixture(&cwd, "b.md", "second leaf\n");
    let c = write_fixture(&cwd, "c.md", "later buffer\n");

    let spec = format!(
        r#"{{"orientation":"v","weights":[0.5,0.5],"children":[{{"leaf":true,"path":"{}"}},{{"leaf":true,"path":"{}"}}]}}"#,
        a.display(),
        b.display()
    );
    let handles = core.rebuild_layout(&spec);
    assert_eq!(
        handles.len(),
        2,
        "the two-leaf restore must answer two window handles; it answered {handles:?}. None \
         means the restore timed out, as it does when the download prompt is raised inside it, \
         where the front-end, blocked on the call, cannot answer"
    );

    poll_until(
        &waiter,
        "the command line to ask `No spell file found for it` once the restore returned; a \
         timeout means the missing language raised no prompt after the call",
        || Seen::read(&core),
        |seen| seen.asks_for("it"),
    );
    core.send_input(ch('n'));
    core.send_input(key(Key::Enter));
    poll_until(
        &waiter,
        "the command line to close after `n`; still up means the answer never reached the \
         prompt, or a second prompt followed the first",
        || Seen::read(&core),
        |seen| !seen.cmdline_active,
    );

    ex_command(&core, &format!("edit {}", c.display()));
    settle_for(&waiter, SECOND_PROMPT_SETTLE);
    let seen = Seen::read(&core);
    assert!(
        !seen.prompting(),
        "a later buffer in the declined language must ask nothing, since the language was asked \
         once already; the command line asks {:?}",
        seen.cmdline_prompt
    );
    let vals = probe(&core, &["&spelllang", "expand('%:t')"]);
    assert_eq!(
        vals[1], "c.md",
        "precondition: the typed `:edit` must leave c.md current; it shows {:?}",
        vals[1]
    );
    assert_eq!(
        vals[0], "it",
        "c.md's 'spelllang' must be the project's it; it reads {:?}",
        vals[0]
    );

    core.shutdown().expect("shutdown should be Ok");
}
