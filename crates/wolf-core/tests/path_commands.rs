//! Real-nvim tests that no file name becomes an Ex command or a shell command: every Ex command
//! core or `runtime/nvim/init.lua` runs on a path reaches exactly the named path and runs nothing.
//!
//! The callers are core's `Open`, `OpenAt`, `SaveAs`, `SaveBufferAs` and `Chdir` input events,
//! and the init.lua helpers `wolf_create_tabpage`, `wolf_rebuild_layout`, `wolf_open_split_left`
//! and the stale-bufnr `:edit` fallbacks of `wolf_edit_source` and `wolf_edit_in_other`. All of
//! them run through init.lua's `wolf_path_cmd`, which passes the path to `nvim_cmd` as an
//! argument; `SaveBufferAs` reaches it through `wolf_buf_path_cmd`, with the pinned buffer
//! current. A failure there is echoed into the message history, so a failed `:tcd` shows as a
//! toast.
//!
//! ## The names are payloads
//!
//! Each test starts its core in a fresh canonical directory holding [`PAYLOAD`], an executable
//! that creates [`MARKER`] beside it. The backtick pair, the newline and the leading `+` names in
//! [`CASES`] run `./x.md` when Ex reads them as text rather than as a name, and the rest name
//! another path. `./x.md` resolves against Neovim's working directory, so every case runs with
//! that directory at the core's own. A case asserts that the marker is still absent before it
//! asserts where the command went, so a name that ran a shell command fails as that, whatever
//! else it did.
//!
//! The order of [`CASES`] is load-bearing. The backtick pair comes first: a command built from the
//! name as text runs `./x.md` on the first case unless its escape covers backticks.
//! `vim.fn.fnameescape` escapes the backtick pair, and a command it builds misreads only the
//! newline, so the init.lua cases fail on the newline case, at the path assertion or, for
//! `create_tabpage`, at its non-zero handle check.
//!
//! The leading `+` case is sent relative, the only form a leading `+` can take. Its name holds a
//! `/`, as do the backtick and newline cases, so each creates its parent directory first.
//!
//! ## Premises about the components
//!
//! - The payload runs and creates the marker when started in the core's directory. [`start`]
//!   checks this before it starts the core, so a marker check cannot pass for want of a payload.
//! - Core reports every path canonicalized. The core's directory is canonical and no name holds
//!   a symlink, so every expected path is the directory joined with the case's name.
//! - Each case names a path no earlier case used, so no expected value can be read from state an
//!   earlier case left.
//! - Wiping a preview's source buffer leaves the preview scratch in its window, so
//!   `wolf_edit_source` and `wolf_edit_in_other` take their `:edit` fallback. The fallback opens
//!   a new buffer, and Neovim never reuses a bufnr, so a window showing a bufnr other than the
//!   source's and the scratch's shows what the fallback opened.
//! - An error `wolf_path_cmd` echoes reaches `Snapshot::toast` from inside an `nvim_exec_lua`
//!   request, as an `nvim_echo` from a typed command does. The toast tests measure it.

mod common;

use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::time::Instant;

use common::{
    ch, ex_command, key, poll_until, type_str, FlushWaiter, FLUSH_TIMEOUT, POLL_INTERVAL,
};
use wolf_core::app_state::{tab_rebuild_spec, Node, Pane, TabContent};
use wolf_core::{InputEvent, Key, WolfCore};

/// The executable in the core's directory that every case's name invokes as `./x.md`.
const PAYLOAD: &str = "x.md";

/// The file [`PAYLOAD`] creates in the core's directory when anything runs it.
const MARKER: &str = "MARKER";

/// What a file a case opens holds. Two lines, so `OpenAt`'s line 2 exists.
const CASE_TEXT: &str = "a hostile name's file\nits second line\n";

/// The line [`save_as_writes_each_hostile_name_literally`] and
/// [`save_buffer_as_writes_each_hostile_name_literally`] type and save under every name.
const SAVE_LINE: &str = "saved under a hostile name";

/// One hostile file name.
struct Case {
    /// What the name holds, for failure messages.
    label: &'static str,
    /// The path below the core's directory.
    name: &'static str,
    /// Whether the case sends `name` relative to Neovim's working directory.
    relative: bool,
    /// What Ex makes of the name when a command is built from it as text.
    misread: &'static str,
}

/// The hostile names, in the order the module doc says is load-bearing.
const CASES: [Case; 9] = [
    Case {
        label: "a backtick pair",
        name: "b`./x.md`.md",
        relative: false,
        misread: "unescaped, Ex expands the backticks by running `./x.md`",
    },
    Case {
        label: "a newline",
        name: "n\n!./x.md",
        relative: false,
        misread: "unescaped, the newline ends the Ex command and `!./x.md` runs as a shell \
                  command; escaped by `vim.fn.fnameescape` and run through `vim.cmd`, the name \
                  is joined across the newline and `n!./x.md` opens instead",
    },
    Case {
        label: "a leading `+`",
        name: "+!./x.md",
        relative: true,
        misread: "sent bare to `nvim_cmd`, `+!./x.md` is read as a `+cmd` that runs `./x.md` as \
                  a shell command",
    },
    Case {
        label: "a `$`",
        name: "cost$5.md",
        relative: false,
        misread: "unescaped, `$5` expands as an environment variable and `cost.md` opens instead",
    },
    Case {
        label: "a space",
        name: "a b.md",
        relative: false,
        misread: "unescaped, Ex ends the file name at the space",
    },
    Case {
        label: "a `%`",
        name: "a%b.md",
        relative: false,
        misread: "unescaped, `%` expands to the current file's name",
    },
    Case {
        label: "a `#`",
        name: "a#b.md",
        relative: false,
        misread: "unescaped, `#` expands to the alternate file's name",
    },
    Case {
        label: "a `|`",
        name: "a|b.md",
        relative: false,
        misread: "unescaped, `|` ends the command and starts another",
    },
    Case {
        label: "a `!`",
        name: "a!b.md",
        relative: false,
        misread: "`!` is special to Ex after a command name and in `:!`, so the name must reach \
                  the command as it is",
    },
];

/// A live core whose working directory holds [`PAYLOAD`].
struct Fixture {
    core: WolfCore,
    waiter: FlushWaiter,
    /// The core's canonical working directory.
    base: PathBuf,
}

/// Makes a fresh canonical directory holding [`PAYLOAD`], checks that the payload creates
/// [`MARKER`] there, removes the marker, and starts a core in the directory.
fn start() -> Fixture {
    let base = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let payload = base.join(PAYLOAD);
    let marker = base.join(MARKER);
    std::fs::write(
        &payload,
        format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    )
    .expect("failed to write the payload script");
    std::fs::set_permissions(&payload, std::fs::Permissions::from_mode(0o755))
        .expect("failed to make the payload script executable");

    // A sibling test's fork can inherit the payload's write descriptor until it execs: ETXTBSY.
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let status = loop {
        match std::process::Command::new(&payload)
            .current_dir(&base)
            .status()
        {
            Err(err)
                if err.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(POLL_INTERVAL);
            }
            other => break other.expect("failed to start the payload script"),
        }
    };
    assert!(
        status.success() && marker.exists(),
        "precondition: running {} from {} must create {MARKER} there (status {status:?}, marker \
         present: {}). Without it, no case's marker check can see a name that ran a shell \
         command, and every test here would pass against a string-building form.",
        payload.display(),
        base.display(),
        marker.exists()
    );
    std::fs::remove_file(&marker).expect("failed to remove the precondition's marker");

    let (core, waiter) = common::start_core_at(base.clone());
    Fixture { core, waiter, base }
}

impl Fixture {
    /// The canonical path `case` names, which every observable must report.
    fn expected(&self, case: &Case) -> PathBuf {
        self.base.join(case.name)
    }

    /// The path a test sends for `case`: relative when the case says so, else [`Self::expected`].
    fn sent(&self, case: &Case) -> PathBuf {
        if case.relative {
            PathBuf::from(case.name)
        } else {
            self.expected(case)
        }
    }

    /// Writes [`CASE_TEXT`] to `case`'s path, creating its parent directory first.
    fn write_case_file(&self, case: &Case) -> PathBuf {
        let path = self.expected(case);
        let parent = path.parent().expect("a case's path has a parent");
        std::fs::create_dir_all(parent).expect("failed to create a case's parent directory");
        std::fs::write(&path, CASE_TEXT).expect("failed to write a case's file");
        path
    }

    /// Creates `case`'s path as a directory.
    fn make_case_dir(&self, case: &Case) -> PathBuf {
        let path = self.expected(case);
        std::fs::create_dir_all(&path).expect("failed to create a case's directory");
        path
    }

    /// Asserts that [`MARKER`] is absent after `action` on `case`.
    fn assert_ran_nothing(&self, case: &Case, action: &str) {
        let marker = self.base.join(MARKER);
        assert!(
            !marker.exists(),
            "{action} on a name with {} ({:?}) ran a shell command: {} exists, and only running \
             ./{PAYLOAD} creates it. A file name became Ex text: {}.",
            case.label,
            case.name,
            marker.display(),
            case.misread
        );
    }

    /// Makes a new tabpage rooted at the core's directory current and returns its handle.
    fn fresh_tab(&self) -> i64 {
        let tab = self.core.create_tabpage(Some(&self.base));
        assert_ne!(
            tab,
            0,
            "create_tabpage at the core's own directory {} returned 0, so the case has no tab to \
             run in: the helper raised or the RPC timed out on a name with no hostile character",
            self.base.display()
        );
        tab
    }

    fn finish(self) {
        self.core.shutdown().expect("shutdown should be Ok");
    }
}

/// Re-runs `observe` every [`POLL_INTERVAL`], draining `waiter`, until `accept` takes what it
/// returned or [`FLUSH_TIMEOUT`] passes, and returns the last value either way.
///
/// It never panics, so a case can assert that nothing ran before it asserts the value it saw.
fn last_seen<T>(
    waiter: &FlushWaiter,
    mut observe: impl FnMut() -> T,
    accept: impl Fn(&T) -> bool,
) -> T {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let seen = observe();
        if accept(&seen) || Instant::now() >= deadline {
            return seen;
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The path `win_buffers` reports for window `win`, `None` when the window is absent or unnamed.
fn window_path(core: &WolfCore, win: i64) -> Option<PathBuf> {
    core.read_snapshot()
        .win_buffers
        .get(&win)
        .and_then(|buffer| buffer.path.clone())
}

/// The bufnr and path `win_buffers` reports for the active window, if the snapshot has one.
fn shown_in_active(core: &WolfCore) -> Option<(i64, Option<PathBuf>)> {
    let snap = core.read_snapshot();
    let win = snap.active_win?;
    snap.win_buffers
        .get(&win)
        .map(|buffer| (buffer.bufnr, buffer.path.clone()))
}

/// The current toast's lines, each its chunks' text, joined with `\n`.
fn toast_joined(core: &WolfCore) -> String {
    let snap = core.read_snapshot();
    snap.toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|c| c.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `Open` edits exactly the named file for every hostile name.
#[test]
fn open_takes_each_hostile_name_literally() {
    let fx = start();
    for case in &CASES {
        let want = fx.write_case_file(case);
        fx.core.send_input(InputEvent::Open {
            path: fx.sent(case),
        });
        let seen = last_seen(
            &fx.waiter,
            || fx.core.read_snapshot().current_file.clone(),
            |file| file.as_deref() == Some(want.as_path()),
        );
        fx.assert_ran_nothing(case, "Open");
        assert_eq!(
            seen.as_deref(),
            Some(want.as_path()),
            "Open on a name with {} ({:?}) left current_file at {seen:?}, not the named file. \
             Another path means the name was read as Ex text ({}); the previous case's file, or \
             None on the first case, means the open failed or never ran.",
            case.label,
            case.name,
            case.misread
        );
    }
    fx.finish();
}

/// `OpenAt`, the search result's open, edits exactly the named file for every hostile name.
#[test]
fn open_at_takes_each_hostile_name_literally() {
    let fx = start();
    for case in &CASES {
        let want = fx.write_case_file(case);
        fx.core.open_at(fx.sent(case), 2, 0);
        let seen = last_seen(
            &fx.waiter,
            || fx.core.read_snapshot().current_file.clone(),
            |file| file.as_deref() == Some(want.as_path()),
        );
        fx.assert_ran_nothing(case, "OpenAt");
        assert_eq!(
            seen.as_deref(),
            Some(want.as_path()),
            "OpenAt on a name with {} ({:?}) left current_file at {seen:?}, not the named file. \
             Another path means the name was read as Ex text ({}); the previous case's file, or \
             None on the first case, means the open failed or never ran.",
            case.label,
            case.name,
            case.misread
        );
    }
    fx.finish();
}

/// Types [`SAVE_LINE`] into the startup buffer and waits for row 0 to show it.
fn type_save_line(fx: &Fixture, action: &str) {
    fx.core.send_input(ch('i'));
    type_str(&fx.core, SAVE_LINE);
    fx.core.send_input(key(Key::Esc));
    poll_until(
        &fx.waiter,
        &format!("row 0 to show the typed line before the first {action}"),
        || fx.core.read_snapshot().active_grid().row_text(0),
        |row0| row0.contains(SAVE_LINE),
    );
}

/// Sends `save(case)` for every case and asserts that it wrote [`SAVE_LINE`] to exactly the named
/// file and renamed the current buffer to it, running nothing.
fn assert_saves_each_case(fx: &Fixture, action: &str, save: impl Fn(&Case) -> InputEvent) {
    for case in &CASES {
        let want = fx.expected(case);
        let parent = want.parent().expect("a case's path has a parent");
        std::fs::create_dir_all(parent).expect("failed to create a case's parent directory");
        assert!(
            !want.exists(),
            "precondition: the {action} target {want:?} must not exist yet, or its contents could \
             come from the fixture rather than from the save"
        );
        fx.core.send_input(save(case));
        let seen = last_seen(
            &fx.waiter,
            || {
                let file = fx.core.read_snapshot().current_file.clone();
                let text = std::fs::read_to_string(&want)
                    .ok()
                    .map(|text| text.trim_end().to_owned());
                (file, text)
            },
            |(file, text)| {
                file.as_deref() == Some(want.as_path()) && text.as_deref() == Some(SAVE_LINE)
            },
        );
        fx.assert_ran_nothing(case, action);
        assert_eq!(
            seen,
            (Some(want.clone()), Some(SAVE_LINE.to_owned())),
            "{action} on a name with {} ({:?}) left (current_file, the named file's text) at \
             {seen:?}. No file at the named path means the buffer was written elsewhere or not \
             at all, as when the name is read as Ex text ({}); the file written but current_file \
             elsewhere means `:saveas` wrote without renaming the buffer.",
            case.label,
            case.name,
            case.misread
        );
    }
}

/// `SaveAs` writes the buffer to exactly the named file, and renames the buffer to it, for every
/// hostile name.
#[test]
fn save_as_writes_each_hostile_name_literally() {
    let fx = start();
    type_save_line(&fx, "SaveAs");
    assert_saves_each_case(&fx, "SaveAs", |case| InputEvent::SaveAs {
        path: fx.sent(case),
        force: false,
    });
    fx.finish();
}

/// `SaveBufferAs`, pinned to the current buffer, writes it to exactly the named file, and renames
/// the buffer to it, for every hostile name.
///
/// The buffer is pinned by its bufnr, never `0`, so every save goes through `nvim_buf_call`. It
/// stays current, so `current_file` follows its rename.
#[test]
fn save_buffer_as_writes_each_hostile_name_literally() {
    let fx = start();
    type_save_line(&fx, "SaveBufferAs");
    let pinned = shown_in_active(&fx.core).map(|(bufnr, _)| bufnr);
    assert!(
        pinned.is_some_and(|bufnr| bufnr > 0),
        "premise: the active window must report a real bufnr to pin, so SaveBufferAs runs through \
         nvim_buf_call on a named buffer rather than on `0`, the current one; it reported \
         {pinned:?}"
    );
    let buf = pinned.unwrap_or_default();
    assert_saves_each_case(&fx, "SaveBufferAs", |case| InputEvent::SaveBufferAs {
        buf,
        path: fx.sent(case),
        force: false,
    });
    fx.finish();
}

/// `Chdir`, Open Folder's change of directory, enters exactly the named directory for every
/// hostile name.
#[test]
fn chdir_enters_each_hostile_name_literally() {
    let fx = start();
    for case in &CASES {
        let want = fx.make_case_dir(case);
        fx.core.send_input(InputEvent::Chdir {
            path: fx.sent(case),
        });
        let seen = last_seen(
            &fx.waiter,
            || fx.core.live_cwd(),
            |cwd| cwd.as_deref() == Some(want.as_path()),
        );
        fx.assert_ran_nothing(case, "Chdir");
        assert_eq!(
            seen.as_deref(),
            Some(want.as_path()),
            "Chdir on a name with {} ({:?}) left the live cwd at {seen:?}, not the named \
             directory. Another directory means the name was read as Ex text ({}); the core's \
             own directory {} means `:tcd` failed, as it does on a name it cannot find.",
            case.label,
            case.name,
            case.misread,
            fx.base.display()
        );

        // The next case's payload and relative name resolve against the core's own directory.
        fx.core.send_input(InputEvent::Chdir {
            path: fx.base.clone(),
        });
        poll_until(
            &fx.waiter,
            "the live cwd to return to the core's directory between cases",
            || fx.core.live_cwd(),
            |cwd| cwd.as_deref() == Some(fx.base.as_path()),
        );
    }
    fx.finish();
}

/// `create_tabpage` roots the new tab at exactly the named directory for every hostile name.
#[test]
fn create_tabpage_roots_each_hostile_name_literally() {
    let fx = start();
    for case in &CASES {
        fx.fresh_tab();
        let want = fx.make_case_dir(case);
        let tab = fx.core.create_tabpage(Some(&fx.sent(case)));
        fx.assert_ran_nothing(case, "create_tabpage");
        assert_ne!(
            tab, 0,
            "create_tabpage on a name with {} ({:?}) returned 0: the helper raised, as a `:tcd` \
             built from the name as text does on a name it cannot find ({}), or the RPC timed out",
            case.label, case.name, case.misread
        );
        let seen = last_seen(
            &fx.waiter,
            || fx.core.cwd_for_tabpage(tab),
            |cwd| cwd.as_deref() == Some(want.as_path()),
        );
        assert_eq!(
            seen.as_deref(),
            Some(want.as_path()),
            "create_tabpage on a name with {} ({:?}) rooted tab {tab} at {seen:?}, not the named \
             directory. Another directory means the name was read as Ex text ({}); the core's \
             own directory {} means `:tcd` failed and the tab kept the directory of the tab it \
             was made from.",
            case.label,
            case.name,
            case.misread,
            fx.base.display()
        );
    }
    fx.finish();
}

/// `rebuild_layout` edits exactly the named file in an edit leaf for every hostile name.
#[test]
fn rebuild_layout_edits_each_hostile_name_literally() {
    let fx = start();
    for case in &CASES {
        fx.fresh_tab();
        let want = fx.write_case_file(case);
        let content = TabContent {
            root: Some(Node::Pane(Pane::Edit {
                path: fx.sent(case).to_string_lossy().into_owned(),
                cursor: None,
                top_line: None,
            })),
            ..TabContent::default()
        };
        let spec = tab_rebuild_spec(&content).expect("a tab with a root renders a document");
        let handles = fx.core.rebuild_layout(&spec);
        fx.assert_ran_nothing(case, "rebuild_layout");
        assert_eq!(
            handles.len(),
            1,
            "rebuild_layout of a one-leaf tab on a name with {} ({:?}) returned {handles:?}, not \
             one window handle: an empty list means the helper raised or the RPC timed out",
            case.label,
            case.name
        );
        let win = handles[0];
        let seen = last_seen(
            &fx.waiter,
            || window_path(&fx.core, win),
            |path| path.as_deref() == Some(want.as_path()),
        );
        assert_eq!(
            seen.as_deref(),
            Some(want.as_path()),
            "rebuild_layout's leaf on a name with {} ({:?}) shows {seen:?} in window {win}, not \
             the named file. Another path means the name was read as Ex text ({}); the startup \
             buffer, or None, means the leaf's `:edit` failed.",
            case.label,
            case.name,
            case.misread
        );
    }
    fx.finish();
}

/// What [`preview_with_stale_source`] leaves behind for one case.
struct StalePreview {
    /// The case's canonical path.
    want: PathBuf,
    /// The wiped source buffer's number.
    source: i64,
    /// The preview scratch's buffer number, which the active window shows.
    preview: i64,
}

/// In a fresh tab, opens `case`'s file, previews it in place, and wipes the source buffer, so
/// the active window shows a preview whose source bufnr is stale.
fn preview_with_stale_source(fx: &Fixture, case: &Case) -> StalePreview {
    fx.fresh_tab();
    let want = fx.write_case_file(case);
    fx.core.send_input(InputEvent::Open {
        path: fx.sent(case),
    });
    let opened = last_seen(
        &fx.waiter,
        || shown_in_active(&fx.core),
        |shown| matches!(shown, Some((_, Some(path))) if *path == want),
    );
    fx.assert_ran_nothing(case, "Open, before the preview");
    let source = match opened {
        Some((bufnr, Some(path))) if path == want => bufnr,
        other => panic!(
            "precondition: Open on a name with {} ({:?}) must show the named file in the active \
             window before it is previewed; the active window shows {other:?}",
            case.label, case.name
        ),
    };

    let preview = fx.core.open_preview();
    assert!(
        preview > 0,
        "precondition: open_preview on {want:?} returned {preview}, so the case has no preview to \
         leave its source from; 0 means the active buffer was not Markdown or the RPC failed"
    );
    assert!(
        fx.core.list_buffers().iter().any(|b| b.bufnr == source),
        "precondition: the source buffer {source} must be listed before it is wiped, or the wait \
         for it to leave the list below would pass before the wipe ran"
    );
    ex_command(
        &fx.core,
        &format!("lua vim.api.nvim_buf_delete({source}, {{ force = true }})"),
    );
    poll_until(
        &fx.waiter,
        "the wiped source buffer to leave the buffer list",
        || fx.core.list_buffers().iter().any(|b| b.bufnr == source),
        |listed| !listed,
    );
    // `win_buffers` leaves out a window showing a preview scratch; only `previews` has it.
    poll_until(
        &fx.waiter,
        "the active window to show the wiped source's preview, not the named path",
        || {
            let snap = fx.core.read_snapshot();
            let win = snap.active_win;
            let preview_of = win
                .and_then(|w| snap.previews.get(&w))
                .map(|info| info.source_bufnr);
            let shown = win
                .and_then(|w| snap.win_buffers.get(&w))
                .map(|buffer| (buffer.bufnr, buffer.path.clone()));
            (preview_of, shown)
        },
        |(preview_of, shown)| {
            *preview_of == Some(source) && !matches!(shown, Some((_, Some(path))) if *path == want)
        },
    );
    StalePreview {
        want,
        source,
        preview,
    }
}

/// `edit_source`'s fallback for a wiped source `:edit`s exactly the named file in place for
/// every hostile name.
#[test]
fn edit_source_fallback_edits_each_hostile_name_literally() {
    let fx = start();
    for case in &CASES {
        let stale = preview_with_stale_source(&fx, case);
        let _ = fx.core.edit_source();
        let seen = last_seen(
            &fx.waiter,
            || shown_in_active(&fx.core),
            |shown| {
                matches!(shown, Some((bufnr, Some(path)))
                    if *path == stale.want && *bufnr != stale.preview && *bufnr != stale.source)
            },
        );
        fx.assert_ran_nothing(case, "edit_source");
        assert!(
            matches!(&seen, Some((bufnr, Some(path)))
                if *path == stale.want && *bufnr != stale.preview && *bufnr != stale.source),
            "edit_source's fallback on a name with {} ({:?}) left the active window showing \
             (bufnr, path) {seen:?}, not a new buffer on {:?}. Another path means the name was \
             read as Ex text ({}); the preview scratch {} means the `:edit` failed; the wiped \
             source's bufnr {} means the fallback never ran.",
            case.label,
            case.name,
            stale.want,
            case.misread,
            stale.preview,
            stale.source
        );
    }
    fx.finish();
}

/// `edit_in_other`'s fallback for a wiped source `:edit`s exactly the named file in the pane it
/// binds for every hostile name.
#[test]
fn edit_in_other_fallback_edits_each_hostile_name_literally() {
    let fx = start();
    for case in &CASES {
        let stale = preview_with_stale_source(&fx, case);
        let before: Vec<_> = fx
            .core
            .read_snapshot()
            .win_buffers
            .iter()
            .filter(|(_, buffer)| buffer.path.as_deref() == Some(stale.want.as_path()))
            .map(|(win, _)| *win)
            .collect();
        assert!(
            before.is_empty(),
            "precondition: no window may show {:?} before edit_in_other, or the path assertion \
             could read a window the call never touched; windows {before:?} do",
            stale.want
        );

        let bound = fx.core.edit_in_other(0);
        fx.assert_ran_nothing(case, "edit_in_other");
        assert!(
            bound != 0 && bound != stale.source,
            "edit_in_other on a name with {} ({:?}) returned bufnr {bound}: 0 means the helper \
             raised or the RPC failed, and the wiped source's bufnr {} means the fallback never \
             ran",
            case.label,
            case.name,
            stale.source
        );
        let seen = last_seen(
            &fx.waiter,
            || {
                let snap = fx.core.read_snapshot();
                snap.win_buffers
                    .values()
                    .find(|buffer| buffer.bufnr == bound)
                    .map(|buffer| buffer.path.clone())
            },
            |path| matches!(path, Some(Some(path)) if *path == stale.want),
        );
        assert_eq!(
            seen,
            Some(Some(stale.want.clone())),
            "edit_in_other's fallback on a name with {} ({:?}) bound bufnr {bound}, which \
             win_buffers shows as {seen:?}, not the named file. Another path means the name was \
             read as Ex text ({}); None means no window shows the buffer it returned.",
            case.label,
            case.name,
            case.misread
        );
    }
    fx.finish();
}

/// `open_split_left` opens exactly the named file in its new window for every hostile name.
#[test]
fn open_split_left_opens_each_hostile_name_literally() {
    let fx = start();
    for case in &CASES {
        fx.fresh_tab();
        let want = fx.write_case_file(case);
        let win = fx.core.open_split_left(&fx.sent(case));
        fx.assert_ran_nothing(case, "open_split_left");
        assert_ne!(
            win, 0,
            "open_split_left on a name with {} ({:?}) returned 0: the split failed, the helper \
             raised or the RPC timed out",
            case.label, case.name
        );
        let seen = last_seen(
            &fx.waiter,
            || window_path(&fx.core, win),
            |path| path.as_deref() == Some(want.as_path()),
        );
        assert_eq!(
            seen.as_deref(),
            Some(want.as_path()),
            "open_split_left on a name with {} ({:?}) shows {seen:?} in window {win}, not the \
             named file. Another path means the name was read as Ex text ({}); the buffer of the \
             window it split from means the split opened no file.",
            case.label,
            case.name,
            case.misread
        );
    }
    fx.finish();
}

/// A `Chdir` into a missing directory shows its `E344` as a message toast.
#[test]
fn a_failed_chdir_shows_its_error_as_a_toast() {
    let fx = start();
    let missing = fx.base.join("missing");
    fx.core.send_input(InputEvent::Chdir {
        path: missing.clone(),
    });
    let seen = last_seen(
        &fx.waiter,
        || toast_joined(&fx.core),
        |text| text.contains("E344"),
    );
    assert!(
        seen.contains("E344"),
        "a Chdir into the missing {} left the toast at {seen:?}, without E344: an empty toast \
         means the `:tcd` error was dropped, or was never echoed into the message history; \
         other text means another error was shown",
        missing.display()
    );
    fx.finish();
}

/// `create_tabpage` into a missing directory still returns the tab it made, and shows the
/// `:tcd` error as a message toast.
#[test]
fn create_tabpage_into_a_missing_directory_keeps_the_tab() {
    let fx = start();
    let missing = fx.base.join("missing");
    let tab = fx.core.create_tabpage(Some(&missing));
    assert_ne!(
        tab,
        0,
        "create_tabpage into the missing {} returned 0, though `:tabnew` had already made the \
         tabpage: the `:tcd` error raised out of the helper, leaving Neovim a tabpage no \
         front-end holds",
        missing.display()
    );
    let seen = last_seen(
        &fx.waiter,
        || toast_joined(&fx.core),
        |text| text.contains("E344"),
    );
    assert!(
        seen.contains("E344"),
        "create_tabpage into the missing {} left the toast at {seen:?}, without E344: an empty \
         toast means the `:tcd` error was swallowed or never echoed into the message history; \
         other text means another error was shown",
        missing.display()
    );
    fx.finish();
}
