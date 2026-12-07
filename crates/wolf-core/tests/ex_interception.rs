//! Integration tests of `init.lua`'s command-line routing: every spelling of a quit, close or
//! split typed in the captive Neovim takes Wolf's path, whatever its abbreviation, modifiers,
//! count or `|`-joined neighbours. A real, hermetic Neovim runs every case, and each form is
//! typed as keys, as a user's would be.
//!
//! - Each quit spelling on a clean last pane notifies `close_tab`, and Neovim keeps running.
//! - Each quit spelling, the forced ones included, on a last pane beside a hidden modified
//!   buffer refuses with E162 naming it, and keeps the buffer, its changes and the current one.
//! - The window quit chords and `:wincmd q` on the last pane are refused.
//! - Each split command and chord reports a `Split` intent for the window it made, with the
//!   command's file in it, `:tab` dropped and `:new` and `:vnew` empty.
//!
//! ## Premises about the components
//!
//! Measured on the pinned Neovim when the routing was planned, not assumed:
//!
//! - Neovim's own quit of the last window exits Neovim, so a quit that bypasses Wolf leaves
//!   `liveness()` `Dead` and drains no `close_tab`.
//! - Neovim's own `:quit` beside a hidden modified buffer echoes the same E162 Wolf's refusal
//!   does. Measured headless with no UI attached, it makes the hidden buffer current and
//!   unloads the old one. Under core, Neovim's own refusal, on the base code and with the quit
//!   route disabled, echoed the same E162, and the next probe then timed out with the snapshot
//!   still showing the first buffer. So the refusal cases read the current buffer, not the
//!   toast alone.
//! - Neovim's own split commands and chords report no `Split` intent.
//! - `probe_values` types a `:` line, which itself leaves Visual mode, so a probed `mode()`
//!   reads `n` whatever the keys before it left. The Visual forms read the snapshot's cursor
//!   mode instead, before any probe.

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{
    ch, ctrl, ex_command, key, poll_until, probe_values, settle_for, type_str, FlushWaiter,
    FLUSH_TIMEOUT, POLL_INTERVAL,
};
use wolf_core::{Command, Key, LayoutIntent, Liveness, SplitOrientation, WolfCore};

/// Placeholder content for the first file, current in every case.
const DOC: &str = "# Interception\nbody\n";

/// The second file's contents in the cases that hide a modified buffer behind the first.
const SECOND_DOC: &str = "# Second\nother body\n";

/// Text typed into the second file before it is hidden, absent from both files.
const HIDDEN_MARKER: &str = "wolfhiddenmarker";

/// How long a refused close is given to close anyway, and a chord to leave its mode.
const SETTLE: Duration = Duration::from_secs(1);

/// How long a quit's sweep waits, after its `CloseTab`, for a second notification it sent.
const SWEEP_SETTLE: Duration = Duration::from_millis(300);

/// Polls `core.drain_commands()` until it yields a non-empty batch and returns it, panicking
/// with `desc` after `timeout`.
fn drain_until_command(core: &WolfCore, timeout: Duration, desc: &str) -> Vec<Command> {
    let deadline = Instant::now() + timeout;
    loop {
        let commands = core.drain_commands();
        if !commands.is_empty() {
            return commands;
        }
        if Instant::now() >= deadline {
            panic!("timed out after {timeout:?} waiting for command: {desc}");
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Polls `core.drain_intents()` until it yields a non-empty batch and returns it, panicking
/// with `desc` after `timeout`.
fn drain_until_intent(core: &WolfCore, timeout: Duration, desc: &str) -> Vec<LayoutIntent> {
    let deadline = Instant::now() + timeout;
    loop {
        let intents = core.drain_intents();
        if !intents.is_empty() {
            return intents;
        }
        if Instant::now() >= deadline {
            panic!("timed out after {timeout:?} waiting for intent: {desc}");
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Returns the first `Split` intent in `intents` as `(orientation, from, win)`, or panics.
fn expect_split(intents: &[LayoutIntent], desc: &str) -> (SplitOrientation, i64, i64) {
    for i in intents {
        if let LayoutIntent::Split {
            orientation,
            from,
            win,
        } = i
        {
            return (*orientation, *from, *win);
        }
    }
    panic!("expected a Split intent ({desc}); got {intents:?}");
}

/// Vim's refusal of a quit that would lose the changes of another buffer, the one Vim names
/// `name`.
fn e162(name: &str) -> String {
    format!("E162: No write since last change for buffer \"{name}\"")
}

/// Evaluates `exprs` in Neovim, behind every input sent before. Its typed command clears the
/// toast, so a case reads the toast before it probes.
fn probe(core: &WolfCore, exprs: &[&str]) -> Vec<String> {
    let dir = tempfile::tempdir().expect("failed to create the probe dir");
    probe_values(core, exprs, &dir.path().join("probe.txt"))
}

/// The toast's lines, each its chunks joined, joined with newlines.
fn toast_text(core: &WolfCore) -> String {
    core.read_snapshot()
        .toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|chunk| chunk.text.as_str()).collect())
        .collect::<Vec<String>>()
        .join("\n")
}

/// Waits for the toast to show `want` after the quit `what`, then drains commands for
/// [`SETTLE`]. Returns the toast's text and every command drained since the quit was typed.
fn refused(
    core: &WolfCore,
    waiter: &FlushWaiter,
    what: &str,
    want: &str,
) -> (String, Vec<Command>) {
    let toast = poll_until(
        waiter,
        &format!(
            "the toast to show {want:?} after {what}; another message means the refusal named \
             the wrong buffer, and none means the quit was not refused"
        ),
        || toast_text(core),
        |text| text.contains(want),
    );
    let mut drained = core.drain_commands();
    let deadline = Instant::now() + SETTLE;
    while Instant::now() < deadline {
        drained.extend(core.drain_commands());
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
    (toast, drained)
}

/// Inserts `text` at the cursor, returns to normal mode and waits for the edit's flush.
fn insert_text(core: &WolfCore, waiter: &FlushWaiter, text: &str) {
    waiter.wait_for_flush(core, FLUSH_TIMEOUT, || {
        core.send_input(ch('i'));
        type_str(core, text);
        core.send_input(key(Key::Esc));
    });
}

/// Edits a new second file, types [`HIDDEN_MARKER`] into it, then edits `first` again, which
/// leaves the second buffer modified and in no window. Returns the second file, kept alive, its
/// buffer number and its `bufname()`.
fn hide_a_modified_second_file(
    core: &WolfCore,
    waiter: &FlushWaiter,
    first: &Path,
) -> (tempfile::NamedTempFile, String, String) {
    let second = common::temp_md(SECOND_DOC);
    let first_buf = probe(core, &["bufnr()"]).remove(0);
    ex_command(core, &format!("e {}", second.path().display()));
    insert_text(core, waiter, HIDDEN_MARKER);
    let shown = probe(core, &["bufnr()", "bufname('%')", "&modified"]);
    assert!(
        shown[0] != first_buf && shown[2] == "1",
        "premise: `:e` of the second file must make a buffer other than the first file's \
         ({first_buf}) current, and the typed marker must leave it modified; (bufnr, bufname, \
         &modified) reads {shown:?}"
    );
    ex_command(core, &format!("e {}", first.display()));
    let second_modified = format!("getbufvar({}, '&modified')", shown[0]);
    let second_win = format!("bufwinnr({})", shown[0]);
    let back = probe(
        core,
        &["bufnr()", second_modified.as_str(), second_win.as_str()],
    );
    assert_eq!(
        back,
        [first_buf.clone(), "1".to_owned(), "-1".to_owned()],
        "premise: `:e` of the first file must make buffer {first_buf} current again and leave \
         the second, buffer {}, modified and in no window: (bufnr, its &modified, its \
         bufwinnr). The second buffer still current means `:e` was refused with E37, because \
         'hidden' is off.",
        shown[0]
    );
    (second, shown[0].clone(), shown[1].clone())
}

/// Sends one form's keys to Neovim.
type Keys = fn(&WolfCore);

/// Sends `name`: an Ex line when it starts with `:`, else keys typed in normal mode.
fn send_form(core: &WolfCore, name: &str) {
    match name.strip_prefix(':') {
        Some(line) => ex_command(core, line),
        None => type_str(core, name),
    }
}

/// Sends `<C-w>` then `next` in normal mode.
fn ctrl_w_then(core: &WolfCore, next: char) {
    core.send_input(ctrl(Key::Char('w')));
    core.send_input(ch(next));
}

/// Sends `<C-w>` then `<C-next>` in normal mode.
fn ctrl_w_ctrl(core: &WolfCore, next: char) {
    core.send_input(ctrl(Key::Char('w')));
    core.send_input(ctrl(Key::Char(next)));
}

/// Enters Visual mode with `v`, then sends `<C-w>` and `next`.
fn visual_ctrl_w_then(core: &WolfCore, next: char) {
    core.send_input(ch('v'));
    ctrl_w_then(core, next);
}

/// `path` as typed on a command line, with each space and backslash escaped.
fn cmdline_path(path: &Path) -> String {
    path.display()
        .to_string()
        .replace('\\', "\\\\")
        .replace(' ', "\\ ")
}

/// The path of the buffer `win` shows, as the snapshot's `win_buffers` holds it, `None` inside
/// for an unnamed buffer; `None` while the snapshot has no entry for `win`.
fn shown_path(core: &WolfCore, win: i64) -> Option<Option<PathBuf>> {
    core.read_snapshot()
        .win_buffers
        .get(&win)
        .map(|buffer| buffer.path.clone())
}

/// Q1: every spelling of the `:q` and `:qa` families the review found reaching Neovim's own
/// quit, on a clean last pane, notifies `close_tab` and never `close_window`, and Neovim keeps
/// running. Nothing in core acts on `close_tab`, so one Neovim serves every form in turn.
#[test]
fn every_spelling_of_quit_closes_a_clean_last_pane_through_close_tab() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    assert!(
        core.drain_commands().is_empty(),
        "a freshly attached core must have no queued commands before the sweep"
    );

    let forms = [
        ":qu",
        ":qui",
        ":exi",
        ":wqal",
        ":conf q",
        ":w|q",
        ":w | q",
        ":silent! q",
        ":quita",
        ":wq!",
        ":q|",
    ];
    for name in forms {
        send_form(&core, name);
        let mut drained = drain_until_command(
            &core,
            FLUSH_TIMEOUT,
            &format!(
                "a command from {name}; a timeout means it notified nothing, as when the line \
                 reached Neovim's own quit and Neovim exited"
            ),
        );
        let deadline = Instant::now() + SWEEP_SETTLE;
        while Instant::now() < deadline {
            drained.extend(core.drain_commands());
            waiter.drain();
            std::thread::sleep(POLL_INTERVAL);
        }
        assert!(
            drained.contains(&Command::CloseTab) && !drained.contains(&Command::CloseWindow),
            "{name} on a clean last pane must notify close_tab and never close_window; got \
             {drained:?}. CloseWindow alone means the form closes the window; both mean it \
             notifies close_window after close_tab."
        );
        assert_eq!(
            core.liveness(),
            Liveness::Alive,
            "{name} must leave Neovim running after its close_tab. Dead means Neovim's own quit \
             ran as well; NotResponding means it hung."
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// Q2: every quit spelling on the last pane, the forced `:q!`, `:wq!` and `ZQ` included, refuses
/// while a hidden buffer is modified: E162 names it, nothing is notified, and the current buffer,
/// the hidden one and its changes all stay as they were.
#[test]
fn every_quit_on_the_last_pane_refuses_a_hidden_modified_buffer_and_keeps_it() {
    let (core, waiter, file) = common::start_core_with_temp_md(DOC);
    let first = probe(&core, &["bufnr()"]).remove(0);
    let (_second, hidden, hidden_name) = hide_a_modified_second_file(&core, &waiter, file.path());
    let want = e162(&hidden_name);
    let modified = format!("getbufvar({hidden}, '&modified')");
    let loaded = format!("bufloaded({hidden})");
    let window = format!("bufwinnr({hidden})");
    let marked = format!("get(getbufline({hidden}, 1), 0, '') =~# '^{HIDDEN_MARKER}'");

    let forms = [
        ":qu", ":qui", ":exi", ":conf q", ":w|q", ":quita", ":q!", ":wq!", "ZQ",
    ];
    for name in forms {
        poll_until(
            &waiter,
            &format!(
                "the toast to be empty before {name}, as the last probe's typed line leaves it; \
                 a stale E162 would otherwise pass for this form's"
            ),
            || toast_text(&core),
            String::is_empty,
        );
        let _ = core.drain_commands();

        send_form(&core, name);
        let (toast, drained) = refused(&core, &waiter, name, &want);
        assert!(
            drained.is_empty(),
            "{name} beside the hidden modified buffer {hidden} must be refused and notify \
             nothing; got {drained:?}, with the toast reading {toast:?}. CloseTab means the \
             check skipped the hidden buffer, as a forced quit that checks nothing does."
        );
        assert_eq!(
            probe(
                &core,
                &[
                    "bufnr()",
                    modified.as_str(),
                    loaded.as_str(),
                    window.as_str(),
                    marked.as_str(),
                ],
            ),
            [
                first.clone(),
                "1".to_owned(),
                "1".to_owned(),
                "-1".to_owned(),
                "1".to_owned(),
            ],
            "after the refused {name}, (current buffer, the hidden buffer's &modified, loaded, \
             bufwinnr, line 1 holding {HIDDEN_MARKER:?}) must read ({first}, 1, 1, -1, 1). The \
             hidden buffer {hidden} current means Neovim's own quit refused, which shows the \
             buffer it names; 0 for &modified or the marker means its changes were discarded."
        );
        assert_eq!(
            core.liveness(),
            Liveness::Alive,
            "a refused {name} must leave Neovim running; Dead means Neovim's own quit ran."
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// Q4: the window quit chords and `:wincmd q` on a clean last pane are refused, as `<C-w>q` is:
/// Neovim keeps running and its one window, nothing is notified, and the Visual form ends in
/// normal mode.
#[test]
fn window_quit_chords_refuse_the_clean_last_pane() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    let _ = core.drain_commands();

    let forms: [(&str, Keys); 3] = [
        ("<C-w><C-q>", |core| ctrl_w_ctrl(core, 'q')),
        (":wincmd q", |core| ex_command(core, "wincmd q")),
        ("v<C-w>q", |core| visual_ctrl_w_then(core, 'q')),
    ];
    for (name, send) in forms {
        send(&core);
        let mut drained = Vec::new();
        let deadline = Instant::now() + SETTLE;
        while Instant::now() < deadline {
            drained.extend(core.drain_commands());
            waiter.drain();
            std::thread::sleep(POLL_INTERVAL);
        }
        assert_eq!(
            core.liveness(),
            Liveness::Alive,
            "{name} on the last pane must leave Neovim running. Dead means it reached Neovim's \
             own window quit, which exits Neovim on its last window."
        );
        assert!(
            !drained.contains(&Command::CloseTab),
            "{name} closes a window, never the tab, so on the last pane it must be refused; got \
             {drained:?}"
        );
        assert!(
            !core.read_snapshot().is_visual_mode(),
            "{name} must leave Neovim in normal mode; Visual means a window chord ran without \
             leaving Visual mode first"
        );
        assert_eq!(
            probe(&core, &["winnr('$')"]),
            ["1"],
            "{name} on the last pane must keep its one window"
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// S1: each split command, with a file, without one, with a modifier or as `:vnew`, opens one
/// new window in the same tabpage showing what the command names, and reports a `Split` intent
/// for it from the window it was typed in.
#[test]
fn split_commands_open_their_file_in_a_new_pane() {
    let (dir, dir_path) = {
        let dir = tempfile::tempdir().expect("failed to create the fixture dir");
        let path = std::fs::canonicalize(dir.path()).expect("failed to canonicalize the dir");
        (dir, path)
    };
    let b = dir_path.join("b.md");
    let spaced = dir_path.join("two words.md");
    for path in [&b, &spaced] {
        std::fs::write(path, "# fixture\n")
            .unwrap_or_else(|e| panic!("failed to write {}: {e}", path.display()));
    }
    let (core, waiter, file) = common::start_core_with_temp_md(DOC);
    let a = std::fs::canonicalize(file.path()).expect("failed to canonicalize the first file");
    let orig = common::active_window(&core, &waiter);
    let base = core.read_snapshot().windows.len();
    let wins: usize = probe(&core, &["winnr('$')"])[0]
        .parse()
        .expect("winnr('$') is a number");

    let typed_b = cmdline_path(&b);
    let forms: [(String, SplitOrientation, Option<&Path>); 8] = [
        (
            format!("vs {typed_b}"),
            SplitOrientation::Vertical,
            Some(&b),
        ),
        (
            format!("vsp {typed_b}"),
            SplitOrientation::Vertical,
            Some(&b),
        ),
        (
            format!("sp {typed_b}"),
            SplitOrientation::Horizontal,
            Some(&b),
        ),
        ("spl".to_owned(), SplitOrientation::Horizontal, Some(&a)),
        (
            format!("vsplit {}", cmdline_path(&spaced)),
            SplitOrientation::Vertical,
            Some(&spaced),
        ),
        (
            format!("vert sp {typed_b}"),
            SplitOrientation::Vertical,
            Some(&b),
        ),
        (
            format!("tab sp {typed_b}"),
            SplitOrientation::Horizontal,
            Some(&b),
        ),
        ("vnew".to_owned(), SplitOrientation::Vertical, None),
    ];
    for (form, want, path) in forms {
        let name = format!(":{form}");
        let _ = core.drain_intents();

        ex_command(&core, &form);
        let intents = drain_until_intent(
            &core,
            FLUSH_TIMEOUT,
            &format!("Split from {name}; a timeout means Neovim split natively"),
        );
        let (orientation, from, win) = expect_split(&intents, &name);
        assert_eq!(
            (orientation, from),
            (want, orig),
            "{name} must report a {want:?} split from the window {orig} it was typed in"
        );
        assert_eq!(
            probe(&core, &["win_getid()", "tabpagenr('$')", "winnr('$')"]),
            [win.to_string(), "1".to_owned(), (wins + 1).to_string()],
            "after {name}, (current window, tabpages, windows) must read ({win}, 1, {}): the \
             reported window current, in the one tabpage, beside the first. Two tabpages mean \
             `:tab` was kept; another current window means the intent named the wrong one.",
            wins + 1
        );
        let expected = path.map(Path::to_path_buf);
        poll_until(
            &waiter,
            &format!(
                "the new window {win} after {name} to show {expected:?}; the first file {a:?} \
                 means the command split without opening its argument"
            ),
            || shown_path(&core, win),
            |shown| shown.as_ref() == Some(&expected),
        );

        ctrl_w_then(&core, 'c');
        poll_until(
            &waiter,
            &format!("the window {win} {name} made to close on <C-w>c (cleanup)"),
            || core.read_snapshot().windows.len(),
            |&len| len == base,
        );
        assert_eq!(
            probe(&core, &["win_getid()"]),
            [orig.to_string()],
            "after closing the window {name} made, the window {orig} must be current again"
        );
    }

    drop(dir);
    core.shutdown().expect("shutdown should be Ok");
}

/// S2: each split chord, and `:wincmd v`, reports a `Split` intent for the one window it makes,
/// and `<C-w>n` and `<C-w><C-n>` show an empty buffer in it, as Neovim's own `:new` does.
#[test]
fn split_chords_report_their_pane() {
    let (core, waiter, _file) = common::start_core_with_temp_md(DOC);
    let orig = common::active_window(&core, &waiter);
    let base = core.read_snapshot().windows.len();

    // (form, its keys, orientation, whether the new window shows an empty buffer)
    let forms: [(&str, Keys, SplitOrientation, bool); 5] = [
        (
            "<C-w>S",
            |core| ctrl_w_then(core, 'S'),
            SplitOrientation::Horizontal,
            false,
        ),
        (
            "<C-w>n",
            |core| ctrl_w_then(core, 'n'),
            SplitOrientation::Horizontal,
            true,
        ),
        (
            "<C-w><C-n>",
            |core| ctrl_w_ctrl(core, 'n'),
            SplitOrientation::Horizontal,
            true,
        ),
        (
            ":wincmd v",
            |core| ex_command(core, "wincmd v"),
            SplitOrientation::Vertical,
            false,
        ),
        (
            "v<C-w>v",
            |core| visual_ctrl_w_then(core, 'v'),
            SplitOrientation::Vertical,
            false,
        ),
    ];
    for (name, send, want, empty) in forms {
        let _ = core.drain_intents();

        send(&core);
        let intents = drain_until_intent(
            &core,
            FLUSH_TIMEOUT,
            &format!("Split from {name}; a timeout means Neovim split natively"),
        );
        let (orientation, from, win) = expect_split(&intents, name);
        assert_eq!(
            (orientation, from),
            (want, orig),
            "{name} must report a {want:?} split from the window {orig}"
        );
        poll_until(
            &waiter,
            &format!("windows.len() to grow by one after {name}"),
            || core.read_snapshot().windows.len(),
            |&len| len == base + 1,
        );
        if empty {
            poll_until(
                &waiter,
                &format!(
                    "the new window {win} after {name} to show an unnamed buffer; the first \
                     file's path means a plain split rather than `:new`"
                ),
                || shown_path(&core, win),
                |shown| *shown == Some(None),
            );
        }
        settle_for(&waiter, SETTLE);
        assert!(
            !core.read_snapshot().is_visual_mode(),
            "{name} must leave Neovim in normal mode; Visual means the split ran inside Visual \
             mode, which a Visual-mode callback map does"
        );

        ctrl_w_then(&core, 'c');
        poll_until(
            &waiter,
            &format!("the window {win} {name} made to close on <C-w>c (cleanup)"),
            || core.read_snapshot().windows.len(),
            |&len| len == base,
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}
