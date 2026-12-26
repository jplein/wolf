//! Real-nvim integration test for the pane-layout REBUILD API:
//! `WolfCore::rebuild_layout(spec_json)` realizes a saved pane-split tree in the
//! current tabpage's single starting window (via `:split`/`:vsplit` + `:edit`)
//! and returns the resulting window handles in depth-first leaf order, so the caller can zip
//! each handle to its rebuilt leaf. nvim produces only the WINDOW COUNT + TOPOLOGY +
//! per-window BUFFER; sizes come later from the pane weights.
//!
//! These drive a REAL, hermetic nvim (no mocks) via `WOLF_NVIM_BIN`; the common
//! helpers PANIC loudly if it is unset. Following `pane_buffers.rs` /
//! `layout_intents.rs`: window creation + the `wolf_windows` notification arrive
//! across several flushes, so every assertion POLLS with a generous timeout,
//! draining wakes as it goes. The one exception is
//! `rebuild_reports_every_leaf_window_on_return`, which pins that the rebuild itself
//! waits for that notification, and so reads without polling. We never assert literal handle VALUES — only their
//! count, distinctness, and the per-window buffer each maps to (via
//! `grid_for_win` -> `pane_status`).
//!
//! ## Surface under test
//!
//! `WolfCore::rebuild_layout(&self, spec_json: &str) -> Vec<i64>` and the
//! `runtime/nvim/init.lua` `wolf_rebuild_layout` helper. The
//! `//crates/wolf-core:rebuild_layout` `rust_test` target runs this file.
//!
//! The spec JSON shape is the one `wolf_core::app_state::tab_rebuild_spec` renders,
//! the document's only renderer:
//!   * leaf:  `{ "leaf": true, "path": "<abs path or empty>", "preview": <bool>,
//!     "terminal": <bool>, "zoomed": <bool> }`, plus `"focused": true` on the focused leaf alone
//!   * split: `{ "orientation": "h"|"v", "weights": [...], "children": [...] }`
//!
//! ## Preview leaves
//!
//! A leaf with `"preview": true` carries its SOURCE markdown path; on rebuild the
//! Lua helper turns that leaf's window into a PREVIEW of the source (via
//! `wolf_preview_file`) instead of `:edit`-ing it, so the preview-ness survives
//! restore. The reconstructed preview surfaces in the core's `previews()` snapshot
//! (keyed by the preview WINDOW handle) with the source's absolute path — the same
//! observability path `crates/wolf-ffi/tests/preview.rs` relies on, so the preview
//! binding is asserted directly (not reduced).

//!
//! ## Terminal leaves
//!
//! A leaf with `"terminal": true` gets no `:edit`; once the windows exist, core starts a
//! session for it in the leaf's `path` when that is an existing directory, else in the
//! window's tabpage cwd, and binds it into the leaf's window. The shell is POSIX `sh`
//! (`common::pin_default_shell`), and its cwd is read with `pwd -P`, since macOS temp dirs
//! sit behind the `/var` → `/private/var` link.
//!
//! ## Zoomed leaves
//!
//! A leaf with `"zoomed": true` is the pane the front-end re-zooms. The rebuild returns with
//! Neovim's current window, and the snapshot's `active_win`, on the first such leaf.
//!
//! ## Focused leaves
//!
//! A leaf with `"focused": true` is the tab's focused pane. With no zoomed leaf, the rebuild
//! returns with Neovim's current window on it; a zoomed leaf wins over it.

mod common;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use common::{poll_until, run_line, win_terminal, FlushWaiter, FLUSH_TIMEOUT, POLL_INTERVAL};
use wolf_core::app_state::{
    tab_rebuild_spec, Layout, Node, Pane, PaneOrientation, PaneRef, TabContent,
};
use wolf_core::{SplitOrientation, TerminalId, TerminalTarget, WolfCore};

/// Placeholder content for the temp markdown files these tests open.
const DOC: &str = "# Rebuild Layout\nbody\n";

/// The name of the anonymous startup buffer (this branch names every new/anonymous
/// buffer `Untitled.md` instead of leaving a bare `[No Name]`), which an EMPTY-path
/// rebuilt leaf inherits from the window's current buffer.
const UNTITLED_STARTUP: &str = "Untitled.md";

/// How long the `WinLeave` sleeper of [`rebuild_reports_every_leaf_window_on_return`] holds
/// Neovim's main loop, in milliseconds, which delays the coalesced `wolf_windows` emit queued
/// behind it.
///
/// It must outlast the test's one read after the rebuild returns, so that a removed guarantee
/// is seen every run. It must stay well under `RPC_TIMEOUT_DEFAULT` (5 s), because the test's
/// `list_buffers` RPC queues behind the sleeper too.
const R1_SLEEPER_MS: u64 = 1000;

/// The files of the three-leaf barrier rebuild, in DFS leaf order.
const BARRIER_FILES: [&str; 3] = ["a.md", "b.md", "c.md"];

/// The rebuild document of a tab whose root is `root`, with the pane at depth-first index
/// `zoomed` (if any) zoomed and the one at `focused` (if any) focused.
fn rebuild_spec(root: Node, zoomed: Option<usize>, focused: Option<usize>) -> String {
    let content = TabContent {
        root: Some(root),
        zoomed: zoomed.map(PaneRef::Pane),
        focused: focused.map(PaneRef::Pane),
        ..TabContent::default()
    };
    tab_rebuild_spec(&content).expect("a tab with a root must render a rebuild document")
}

/// A layout of `children` along `orientation`, with weights `weights`.
fn split(orientation: PaneOrientation, weights: Vec<f64>, children: Vec<Node>) -> Node {
    Node::Layout(Layout {
        orientation,
        weights,
        children,
    })
}

/// An edit pane on `path`.
fn edit_pane(path: &str) -> Node {
    Node::Pane(Pane::Edit {
        path: path.to_owned(),
        cursor: None,
        top_line: None,
        in_place: false,
        theme: wolf_core::PreviewTheme::Traditional,
    })
}

/// A terminal pane whose shell starts in `path`.
fn terminal_pane(path: &str) -> Node {
    Node::Pane(Pane::Terminal {
        path: path.to_owned(),
        number: None,
        name: None,
    })
}

/// Resolves a window handle to the base `filename` its pane reports, polling until
/// the handle is bound to a grid and `pane_status` reports the expected name.
fn poll_win_filename(core: &WolfCore, waiter: &FlushWaiter, win: i64, expected: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        if let Some(grid) = core.read_snapshot().grid_for_win(win) {
            if core.pane_status(grid).filename == expected {
                return;
            }
        }
        if Instant::now() >= deadline {
            let observed = core
                .read_snapshot()
                .grid_for_win(win)
                .map(|g| core.pane_status(g).filename);
            panic!(
                "timed out waiting for window {win} to report filename {expected:?}; \
                 last observed {observed:?}"
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Like [`poll_win_filename`], but matches on the reported filename's SUFFIX
/// (basename) rather than by exact equality, so an absolute path or a
/// `/var`<->`/private/var` symlink still matches. Used for the inherited
/// `Untitled.md` startup buffer, whose reported name may be an absolute path.
/// Mirrors the `ends_with` basename match in `wolf-ffi/tests/untitled.rs` and
/// `wolf-core/tests/current_file.rs`.
fn poll_win_filename_suffix(core: &WolfCore, waiter: &FlushWaiter, win: i64, suffix: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        if let Some(grid) = core.read_snapshot().grid_for_win(win) {
            if core.pane_status(grid).filename.ends_with(suffix) {
                return;
            }
        }
        if Instant::now() >= deadline {
            let observed = core
                .read_snapshot()
                .grid_for_win(win)
                .map(|g| core.pane_status(g).filename);
            panic!(
                "timed out waiting for window {win} to report a filename ending with {suffix:?}; \
                 last observed {observed:?}"
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Polls the core's snapshot until the preview WINDOW `win` reports a preview whose
/// SOURCE path basename equals `expected_name`, or panics after [`FLUSH_TIMEOUT`].
///
/// Matches on the source path's BASENAME (not the full absolute path): the temp
/// `.md` lives under `/var/folders/...` which nvim canonicalizes to
/// `/private/var/...`, so an exact absolute compare would spuriously fail (the same
/// `/var`<->`/private/var` reason `preview.rs` uses `ends_with`/basename).
fn poll_preview_source(core: &WolfCore, waiter: &FlushWaiter, win: i64, expected_name: &str) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        if let Some(info) = core.read_snapshot().previews.get(&win) {
            if info.source_path.file_name().and_then(|s| s.to_str()) == Some(expected_name) {
                return;
            }
        }
        if Instant::now() >= deadline {
            let observed: Vec<(i64, String)> = core
                .read_snapshot()
                .previews
                .iter()
                .map(|(w, i)| (*w, i.source_path.display().to_string()))
                .collect();
            panic!(
                "timed out after {FLUSH_TIMEOUT:?} waiting for window {win} to report a preview \
                 of {expected_name:?}; observed previews {observed:?}"
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Asserts every handle is a real (nonzero), distinct i64 window handle.
fn assert_distinct_handles(handles: &[i64]) {
    assert!(
        handles.iter().all(|&h| h != 0),
        "every rebuilt window handle must be a real (nonzero) i64; got {handles:?}"
    );
    let unique: HashSet<i64> = handles.iter().copied().collect();
    assert_eq!(
        unique.len(),
        handles.len(),
        "rebuilt window handles must be DISTINCT; got {handles:?}"
    );
}

/// (a) A vertical split of two real files: two distinct handles, each showing the
/// requested leaf's buffer.
#[test]
fn rebuild_vertical_split_of_two_files() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    let file_a = common::temp_md(DOC);
    let file_b = common::temp_md(DOC);
    let a = file_a.path().to_str().expect("file A path is UTF-8");
    let b = file_b.path().to_str().expect("file B path is UTF-8");
    let name_a = file_a.path().file_name().unwrap().to_str().unwrap();
    let name_b = file_b.path().file_name().unwrap().to_str().unwrap();

    let spec = format!(
        r#"{{"orientation":"v","weights":[0.5,0.5],"children":[{{"leaf":true,"path":"{a}"}},{{"leaf":true,"path":"{b}"}}]}}"#
    );

    let handles = core.rebuild_layout(&spec);
    assert_eq!(
        handles.len(),
        2,
        "a 2-leaf vertical split must return 2 window handles; got {handles:?}"
    );
    assert_distinct_handles(&handles);

    // Two editor windows now exist.
    poll_until(
        &waiter,
        "two editor windows after the rebuild",
        || core.read_snapshot().windows.len() == 2,
        |&ok| ok,
    );

    // Handles are in DFS/leaf order: handle 0 -> file A, handle 1 -> file B.
    poll_win_filename(&core, &waiter, handles[0], name_a);
    poll_win_filename(&core, &waiter, handles[1], name_b);

    core.shutdown().expect("shutdown should be Ok");
}

/// (b) A perpendicular nested tree with THREE leaves, one of which has an EMPTY
/// path: three distinct handles in DFS order [A, inherited, B]. The empty-path leaf
/// carries no file to `:edit`, so its window keeps the buffer it INHERITED from the
/// window it was split off — which on this branch is the named `Untitled.md` startup
/// buffer (our feature names every new/anonymous buffer `Untitled.md`, so there is no
/// longer a bare `[No Name]` startup buffer to inherit).
#[test]
fn rebuild_perpendicular_tree_with_empty_leaf() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    let file_a = common::temp_md(DOC);
    let file_b = common::temp_md(DOC);
    let a = file_a.path().to_str().expect("file A path is UTF-8");
    let b = file_b.path().to_str().expect("file B path is UTF-8");
    let name_a = file_a.path().file_name().unwrap().to_str().unwrap();
    let name_b = file_b.path().file_name().unwrap().to_str().unwrap();

    // Vertical split: [ leaf A, horizontal split[ leaf "", leaf B ] ].
    // DFS leaf order is [A, "", B].
    let spec = format!(
        r#"{{"orientation":"v","weights":[0.5,0.5],"children":[{{"leaf":true,"path":"{a}"}},{{"orientation":"h","weights":[0.5,0.5],"children":[{{"leaf":true,"path":""}},{{"leaf":true,"path":"{b}"}}]}}]}}"#
    );

    let handles = core.rebuild_layout(&spec);
    assert_eq!(
        handles.len(),
        3,
        "a 3-leaf perpendicular tree must return 3 window handles; got {handles:?}"
    );
    assert_distinct_handles(&handles);

    poll_until(
        &waiter,
        "three editor windows after the rebuild",
        || core.read_snapshot().windows.len() == 3,
        |&ok| ok,
    );

    // DFS order [A, inherited, B]: the empty-path leaf keeps the `Untitled.md` startup buffer,
    // matched by suffix to survive relative paths and `/var` vs `/private/var`.
    poll_win_filename(&core, &waiter, handles[0], name_a);
    poll_win_filename_suffix(&core, &waiter, handles[1], UNTITLED_STARTUP);
    poll_win_filename(&core, &waiter, handles[2], name_b);

    core.shutdown().expect("shutdown should be Ok");
}

/// (c) A vertical split of [ EDITOR of a .md, PREVIEW of the SAME .md ]: two
/// distinct handles; the editor pane shows the md file, and the preview leaf is
/// RECONSTRUCTED as a real preview of the md SOURCE (reported by the core's
/// `previews()` at the preview window handle) — NOT a blank/edit buffer.
#[test]
fn rebuild_editor_and_preview_of_same_markdown() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    let file = common::temp_md(DOC);
    let md = file.path().to_str().expect("md path is UTF-8");
    let name = file.path().file_name().unwrap().to_str().unwrap();

    // Leaf 0 = editor of the md (preview: false); leaf 1 = PREVIEW of the SAME md
    // (preview: true, path = the md's abs path). DFS leaf order is [editor, preview].
    let spec = format!(
        r#"{{"orientation":"v","weights":[0.5,0.5],"children":[{{"leaf":true,"path":"{md}","preview":false}},{{"leaf":true,"path":"{md}","preview":true}}]}}"#
    );

    let handles = core.rebuild_layout(&spec);
    assert_eq!(
        handles.len(),
        2,
        "a 2-leaf editor+preview split must return 2 window handles; got {handles:?}"
    );
    assert_distinct_handles(&handles);

    poll_until(
        &waiter,
        "two windows after the editor+preview rebuild",
        || core.read_snapshot().windows.len() == 2,
        |&ok| ok,
    );

    // Handle 0 (the editor leaf) shows the md file.
    poll_win_filename(&core, &waiter, handles[0], name);

    // The preview leaf is a real preview of the md source, keyed by the preview window handle: DFS
    // order holds because preview_file binds the buffer into the existing window.
    poll_preview_source(&core, &waiter, handles[1], name);

    core.shutdown().expect("shutdown should be Ok");
}

/// (d) A LONE editor leaf (single-pane tab): a `{leaf,path,preview:false}` spec with
/// no split returns exactly ONE handle, and that one window shows the requested file.
/// This locks in single-pane persistence — the front-end now emits a single leaf for
/// an unsplit pane and rebuilds it just by opening the file.
#[test]
fn rebuild_single_leaf_editor() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    let file = common::temp_md(DOC);
    let path = file.path().to_str().expect("file path is UTF-8");
    let name = file.path().file_name().unwrap().to_str().unwrap();

    let spec = format!(r#"{{"leaf":true,"path":"{path}","preview":false}}"#);

    let handles = core.rebuild_layout(&spec);
    assert_eq!(
        handles.len(),
        1,
        "a lone editor leaf must return exactly 1 window handle; got {handles:?}"
    );
    assert_distinct_handles(&handles);

    // Still exactly one editor window; the lone leaf reuses the starting window.
    poll_until(
        &waiter,
        "one editor window after the single-leaf rebuild",
        || core.read_snapshot().windows.len() == 1,
        |&ok| ok,
    );

    // That one window shows the requested file.
    poll_win_filename(&core, &waiter, handles[0], name);

    core.shutdown().expect("shutdown should be Ok");
}

/// (e) A LONE PREVIEW leaf (single-pane preview tab): a `{leaf,path,preview:true}`
/// spec with no split returns ONE handle whose window is RECONSTRUCTED as a real
/// preview of the source markdown (surfaced in `previews()` at the window handle) —
/// NOT a plain `:edit` of the file. This preserves preview-ness for a single pane.
#[test]
fn rebuild_single_leaf_preview() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    let file = common::temp_md(DOC);
    let md = file.path().to_str().expect("md path is UTF-8");
    let name = file.path().file_name().unwrap().to_str().unwrap();

    let spec = format!(r#"{{"leaf":true,"path":"{md}","preview":true}}"#);

    let handles = core.rebuild_layout(&spec);
    assert_eq!(
        handles.len(),
        1,
        "a lone preview leaf must return exactly 1 window handle; got {handles:?}"
    );
    assert_distinct_handles(&handles);

    poll_until(
        &waiter,
        "one window after the single-leaf preview rebuild",
        || core.read_snapshot().windows.len() == 1,
        |&ok| ok,
    );

    // The lone window is a reconstructed preview of the md SOURCE (via previews(),
    // keyed by the window handle) — not a plain `:edit`.
    poll_preview_source(&core, &waiter, handles[0], name);

    core.shutdown().expect("shutdown should be Ok");
}

/// (f) A LONE EMPTY leaf (`{leaf,path:"",preview:false}`): one handle, and its window
/// carries no file to `:edit`, so it keeps the buffer it INHERITED from the starting
/// window — the named `Untitled.md` startup buffer (matched by basename/suffix, robust
/// to absolute-vs-relative paths and `/var`<->`/private/var`). Mirrors the empty-leaf
/// assertion in `rebuild_perpendicular_tree_with_empty_leaf`.
#[test]
fn rebuild_single_empty_leaf() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    let spec = r#"{"leaf":true,"path":"","preview":false}"#;

    let handles = core.rebuild_layout(spec);
    assert_eq!(
        handles.len(),
        1,
        "a lone empty leaf must return exactly 1 window handle; got {handles:?}"
    );
    assert_distinct_handles(&handles);

    poll_until(
        &waiter,
        "one window after the single empty-leaf rebuild",
        || core.read_snapshot().windows.len() == 1,
        |&ok| ok,
    );

    // The empty-path leaf has no file to edit, so its window keeps the inherited
    // `Untitled.md` startup buffer (basename/suffix match).
    poll_win_filename_suffix(&core, &waiter, handles[0], UNTITLED_STARTUP);

    core.shutdown().expect("shutdown should be Ok");
}

/// (g) When `rebuild_layout` returns, `win_buffers` already reports every returned window
/// with the buffer its leaf asked for: read once, with no poll and no flush wait.
///
/// This is the guarantee a launch-time state commit relies on. Without it, the first leaf's
/// window still maps to the startup `Untitled.md` and the split windows are absent until the
/// `vim.schedule`-coalesced `wolf_windows` emit is applied, and a commit in that gap persists
/// `Untitled.md` (or nothing) in place of the restored files. The guarantee is unconditional,
/// so the rebuild follows only the sleeper's install, with no front-end gate in its premise.
///
/// The sleeper makes the gap occur every run. In the pinned Neovim, `:rightbelow vsplit` fires
/// `WinLeave` before the `WinNew` and `WinEnter` that arm the coalesced emit, and callbacks
/// scheduled from them run in that order; so the sleeper, scheduled from the first split's
/// `WinLeave`, runs ahead of the emit and holds it back for [`R1_SLEEPER_MS`]. With the
/// guarantee removed, the read therefore sees the startup map.
///
/// It then checks Neovim's own listing, which rules out the other reading of a lost restore:
/// that the `:edit`s themselves raced startup and were dropped.
#[test]
fn rebuild_reports_every_leaf_window_on_return() {
    let (core, _waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    let dir = tempfile::tempdir().expect("failed to create the barrier temp dir");
    let files: Vec<PathBuf> = BARRIER_FILES
        .iter()
        .map(|name| {
            let path = dir.path().join(name);
            std::fs::write(&path, DOC).expect("failed to write a barrier fixture");
            path.canonicalize()
                .expect("a barrier fixture should canonicalize")
        })
        .collect();

    common::ex_command(
        &core,
        &format!(
            "lua vim.api.nvim_create_autocmd('WinLeave', {{ once = true, callback = function() \
             vim.schedule(function() vim.uv.sleep({R1_SLEEPER_MS}) end) end }}) \
             vim.g.wolf_r1_sleeper = 1"
        ),
    );
    let installed = common::probe_values(
        &core,
        &["get(g:, 'wolf_r1_sleeper', 0)"],
        &dir.path().join("probe.txt"),
    );
    assert_eq!(
        installed,
        ["1"],
        "premise: the typed `lua` line must install the WinLeave sleeper before the rebuild; \
         0 means the line raised or never ran, so the rebuild would race the emit by luck"
    );

    let spec = rebuild_spec(
        split(
            PaneOrientation::Vertical,
            vec![1.0 / 3.0; files.len()],
            files
                .iter()
                .map(|path| edit_pane(path.to_str().expect("fixture path is UTF-8")))
                .collect(),
        ),
        None,
        None,
    );

    let handles = core.rebuild_layout(&spec);
    // One read, straight after the return: what a commit at this instant would see.
    let observed: Vec<Option<Option<PathBuf>>> = {
        let snap = core.read_snapshot();
        handles
            .iter()
            .map(|h| snap.win_buffers.get(h).map(|wb| wb.path.clone()))
            .collect()
    };

    assert_eq!(
        handles.len(),
        files.len(),
        "a {}-leaf split must return one handle per leaf; got {handles:?}",
        files.len()
    );
    assert_distinct_handles(&handles);
    for (i, ((win, seen), expected)) in handles.iter().zip(&observed).zip(&files).enumerate() {
        match seen {
            None => panic!(
                "leaf {i}'s window {win} is absent from win_buffers when rebuild_layout \
                 returns: the rebuild returned before the wolf_windows emit reporting its split \
                 windows was applied"
            ),
            Some(path) => assert_eq!(
                path.as_ref(),
                Some(expected),
                "leaf {i}'s window {win} must report {expected:?} when rebuild_layout returns. \
                 A path ending in {UNTITLED_STARTUP:?} is the pre-rebuild startup map, so the \
                 emit was not yet applied; None is an unnamed buffer; another file means \
                 handles and leaves are misordered"
            ),
        }
    }

    let listed: HashSet<PathBuf> = core
        .list_buffers()
        .iter()
        .filter(|b| !b.name.is_empty())
        .filter_map(|b| std::fs::canonicalize(&b.name).ok())
        .collect();
    for expected in &files {
        assert!(
            listed.contains(expected),
            "Neovim must list {expected:?} after the rebuild; its absence means the :edit \
             itself was lost to startup, not only reported late. Listed: {listed:?}"
        );
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// Polls until window `win` carries a session and returns it.
fn poll_win_session(core: &WolfCore, waiter: &FlushWaiter, win: i64, desc: &str) -> TerminalId {
    poll_until(waiter, desc, || win_terminal(core, win), Option::is_some)
        .expect("poll_until returned only once the window carried a session")
}

/// Asserts the session's shell runs in `expected`, a canonical directory.
///
/// The shell prints `in-6` or `out-8`, which the typed line does not contain, so the echo of
/// the command cannot satisfy the wait; on a mismatch it prints its `pwd -P` too.
fn assert_session_cwd(
    core: &WolfCore,
    waiter: &FlushWaiter,
    id: TerminalId,
    expected: &Path,
    why: &str,
) {
    run_line(
        core,
        id,
        &format!(
            "if [ \"$(pwd -P)\" = '{}' ]; then echo in-$((2*3)); else echo out-$((2*4)); pwd -P; fi",
            expected.display()
        ),
    );
    let frame = poll_frame_any(core, waiter, id, &["in-6", "out-8"]);
    assert!(
        frame.contains("in-6"),
        "{why}: the session must start in {}; out-8 means it started elsewhere (its pwd -P \
         follows). The frame reads:\n{frame}",
        expected.display()
    );
}

/// Polls the session's frame until it shows one of `needles`, and returns its text.
fn poll_frame_any(
    core: &WolfCore,
    waiter: &FlushWaiter,
    id: TerminalId,
    needles: &[&str],
) -> String {
    let frame = common::poll_frame(
        core,
        waiter,
        id,
        &format!("the session to print one of {needles:?}"),
        |frame| {
            let text = common::frame_text(frame);
            needles.iter().any(|needle| text.contains(needle))
        },
    );
    common::frame_text(&frame)
}

/// A fresh, empty directory for a terminal leaf, outside the core's cwd so the two cannot be
/// confused, with its canonical path.
fn leaf_dir() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("failed to create the terminal leaf's directory");
    let canon = dir
        .path()
        .canonicalize()
        .expect("the terminal leaf's directory should canonicalize");
    (dir, canon)
}

/// (h) A vertical split of [ a.md, terminal leaf at `D` ]: handle 0 shows a.md, and handle 1
/// carries a session whose shell starts in `D`, a directory that is not the core's cwd.
#[test]
fn a_terminal_leaf_starts_a_session_in_its_directory() {
    common::pin_default_shell();
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = common::start_core_at(cwd.clone());
    let file_a = cwd.join("a.md");
    std::fs::write(&file_a, DOC).expect("failed to write a.md");
    let (_dir, leaf) = leaf_dir();
    assert_ne!(
        leaf, cwd,
        "precondition: the leaf's directory must not be the core's cwd"
    );

    let spec = rebuild_spec(
        split(
            PaneOrientation::Vertical,
            vec![0.5, 0.5],
            vec![
                edit_pane(file_a.to_str().expect("a.md path is UTF-8")),
                terminal_pane(leaf.to_str().expect("leaf dir is UTF-8")),
            ],
        ),
        None,
        None,
    );
    let handles = core.rebuild_layout(&spec);
    assert_eq!(
        handles.len(),
        2,
        "a 2-leaf split with a terminal leaf must return 2 window handles; got {handles:?}"
    );
    assert_distinct_handles(&handles);

    poll_win_filename(&core, &waiter, handles[0], "a.md");
    let id = poll_win_session(
        &core,
        &waiter,
        handles[1],
        "the terminal leaf's window to carry a session; none means core starts no session for a \
         terminal leaf after the rebuild",
    );
    assert_eq!(
        win_terminal(&core, handles[0]),
        None,
        "the editor leaf's window must carry no session."
    );
    assert_eq!(
        core.live_terminals(),
        vec![id],
        "one terminal leaf must start exactly one session."
    );
    assert_session_cwd(
        &core,
        &waiter,
        id,
        &leaf,
        "a terminal leaf whose path is an existing directory",
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// (i) A terminal leaf whose path is not a directory, an empty one or one that no longer
/// exists, starts its session in the window's tabpage cwd, the core's.
#[test]
fn a_terminal_leaf_without_a_directory_starts_in_the_tabpage_cwd() {
    common::pin_default_shell();
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, waiter) = common::start_core_at(cwd.clone());
    let (dir, gone) = leaf_dir();
    drop(dir);
    assert!(
        !gone.exists(),
        "precondition: the removed directory must be gone"
    );

    let spec = rebuild_spec(
        split(
            PaneOrientation::Horizontal,
            vec![0.5, 0.5],
            vec![
                terminal_pane(""),
                terminal_pane(gone.to_str().expect("removed dir is UTF-8")),
            ],
        ),
        None,
        None,
    );
    let handles = core.rebuild_layout(&spec);
    assert_eq!(
        handles.len(),
        2,
        "a 2-leaf split must return 2 window handles; got {handles:?}"
    );
    assert_distinct_handles(&handles);

    for (i, why) in [
        "a terminal leaf with an empty path",
        "a terminal leaf whose directory no longer exists",
    ]
    .into_iter()
    .enumerate()
    {
        let id = poll_win_session(
            &core,
            &waiter,
            handles[i],
            &format!("leaf {i}'s window to carry a session ({why})"),
        );
        assert_session_cwd(&core, &waiter, id, &cwd, why);
    }

    core.shutdown().expect("shutdown should be Ok");
}

/// The window flagged `is_drawer`, with the terminal it shows.
fn drawer_window(core: &WolfCore) -> Option<(i64, Option<TerminalId>)> {
    core.read_snapshot()
        .win_buffers
        .iter()
        .find(|(_, buffer)| buffer.is_drawer)
        .map(|(win, buffer)| (*win, buffer.terminal))
}

/// The tab a front-end saves from `core`'s windows, as `(root, drawer open)`: one leaf per
/// window but the drawer, by ascending handle, under one vertical split. A window showing a
/// terminal is a terminal pane in the directory `terminal_cwd` reports, and any other an edit
/// pane on its file. Both front-ends gather their leaves from their pane trees this way, and
/// only a shown terminal is in a tree.
fn gather_saved_tab(core: &WolfCore) -> (Node, bool) {
    let (windows, drawer_open) = {
        let snap = core.read_snapshot();
        let mut windows: Vec<(i64, Option<TerminalId>, Option<PathBuf>)> = snap
            .win_buffers
            .iter()
            .filter(|(_, buffer)| !buffer.is_drawer)
            .map(|(win, buffer)| (*win, buffer.terminal, buffer.path.clone()))
            .collect();
        windows.sort_by_key(|(win, _, _)| *win);
        let drawer_open = snap.win_buffers.values().any(|buffer| buffer.is_drawer);
        (windows, drawer_open)
    };
    let leaves: Vec<Node> = windows
        .into_iter()
        .map(|(_, terminal, path)| match terminal {
            Some(id) => terminal_pane(
                core.terminal_cwd(id)
                    .as_deref()
                    .and_then(Path::to_str)
                    .unwrap_or(""),
            ),
            None => edit_pane(path.as_deref().and_then(Path::to_str).unwrap_or("")),
        })
        .collect();
    let weights = vec![1.0 / leaves.len() as f64; leaves.len()];
    (
        split(PaneOrientation::Vertical, weights, leaves),
        drawer_open,
    )
}

/// Runs `cd` to `dir` in terminal `id` and waits for its shell to report being there.
fn cd_terminal(core: &WolfCore, waiter: &FlushWaiter, id: TerminalId, dir: &Path) {
    run_line(core, id, &format!("cd '{}'", dir.display()));
    poll_until(
        waiter,
        &format!("terminal {id:?}'s shell to be in {}", dir.display()),
        || core.terminal_cwd(id),
        |cwd| cwd.as_deref() == Some(dir),
    );
}

/// Opens an interactive shell in a vertical split of the current window and waits for that
/// split to be current.
fn open_split_terminal(core: &WolfCore, waiter: &FlushWaiter) -> TerminalId {
    let id = common::open_session(
        core,
        TerminalTarget::Split {
            win: 0,
            orientation: SplitOrientation::Vertical,
        },
        common::interactive_sh(),
    );
    poll_until(
        waiter,
        "the split terminal's window to be current",
        || {
            let active = core.read_snapshot().active_win;
            active.filter(|win| win_terminal(core, *win) == Some(id))
        },
        Option::is_some,
    );
    id
}

/// (l) A cold start restores the terminals the tab showed and its open drawer, with fresh
/// shells, and not a terminal hidden before the save: a core's tab is gathered as a front-end
/// saves it, the core shut down, and the tab rebuilt on a second core.
#[test]
fn a_cold_start_restores_visible_terminals_and_not_hidden_ones() {
    common::pin_default_shell();
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (_shown_guard, shown_dir) = leaf_dir();
    let (_hidden_guard, hidden_dir) = leaf_dir();

    let (core, waiter) = common::start_core_at(cwd.clone());
    let shown = open_split_terminal(&core, &waiter);
    cd_terminal(&core, &waiter, shown, &shown_dir);
    let hidden = open_split_terminal(&core, &waiter);
    cd_terminal(&core, &waiter, hidden, &hidden_dir);
    common::ex_command(&core, "close");
    poll_until(
        &waiter,
        "`:close` to hide the second terminal, so no window shows it",
        || {
            core.read_snapshot()
                .win_buffers
                .values()
                .any(|buffer| buffer.terminal == Some(hidden))
        },
        |any| !*any,
    );
    core.toggle_terminal();
    poll_until(
        &waiter,
        "the drawer to open on a terminal",
        || drawer_window(&core),
        |drawer| matches!(drawer, Some((_, Some(_)))),
    );
    let (root, drawer_open) = gather_saved_tab(&core);
    let mut saved: Vec<&str> = Vec::new();
    collect_terminal_leaves(&root, &mut saved);
    assert!(
        drawer_open && saved == vec![shown_dir.to_str().expect("UTF-8 path")],
        "premise: the saved tab must hold the drawer open and one terminal leaf, in {}; it holds \
         drawer {drawer_open} and terminal leaves {saved:?}",
        shown_dir.display()
    );
    let terminal_leaf = leaf_index_of_terminal(&root);
    let spec = rebuild_spec(root, None, None);
    core.shutdown().expect("shutdown should be Ok");

    let (core, waiter) = common::start_core_at(cwd);
    let handles = core.rebuild_layout(&spec);
    let restored = poll_win_session(
        &core,
        &waiter,
        handles[terminal_leaf],
        "the terminal leaf's window to carry a terminal after the rebuild",
    );
    assert_session_cwd(
        &core,
        &waiter,
        restored,
        &shown_dir,
        "the restored terminal leaf",
    );
    core.toggle_terminal();
    poll_until(
        &waiter,
        "the saved open drawer to reopen on a terminal",
        || drawer_window(&core),
        |drawer| matches!(drawer, Some((_, Some(_)))),
    );
    let live = core.live_terminals();
    let dirs: Vec<Option<PathBuf>> = live.iter().map(|id| core.terminal_cwd(*id)).collect();
    assert!(
        live.len() == 2 && !dirs.contains(&Some(hidden_dir.clone())),
        "the cold start must run two terminals, the leaf's and the drawer's, and none in the \
         hidden terminal's directory {}: live {live:?} in {dirs:?}",
        hidden_dir.display()
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Appends the path of each terminal leaf under `node`, in leaf order.
fn collect_terminal_leaves<'a>(node: &'a Node, out: &mut Vec<&'a str>) {
    match node {
        Node::Pane(Pane::Terminal { path, .. }) => out.push(path.as_str()),
        Node::Pane(_) => {}
        Node::Layout(layout) => {
            for child in &layout.children {
                collect_terminal_leaves(child, out);
            }
        }
    }
}

/// The depth-first index of the first terminal leaf of a one-level split.
fn leaf_index_of_terminal(root: &Node) -> usize {
    match root {
        Node::Layout(layout) => layout
            .children
            .iter()
            .position(|child| matches!(child, Node::Pane(Pane::Terminal { .. })))
            .expect("the saved split holds a terminal leaf"),
        Node::Pane(_) => panic!("the saved tab's root must be a split, not one leaf"),
    }
}

/// Rebuilds `vertical[a, b, c]` over three fresh files on a fresh core, with leaf `zoomed` (if
/// any) marked zoomed and leaf `focused` (if any) marked focused, and returns the handles and the
/// snapshot's `active_win` read at once on return.
fn rebuild_three_and_read_active(
    zoomed: Option<usize>,
    focused: Option<usize>,
) -> (Vec<i64>, Option<i64>) {
    let (core, _waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let files: Vec<tempfile::NamedTempFile> = (0..3).map(|_| common::temp_md(DOC)).collect();
    let spec = rebuild_spec(
        split(
            PaneOrientation::Vertical,
            vec![1.0 / 3.0; files.len()],
            files
                .iter()
                .map(|file| edit_pane(file.path().to_str().expect("temp path is UTF-8")))
                .collect(),
        ),
        zoomed,
        focused,
    );

    let handles = core.rebuild_layout(&spec);
    // One read, straight after the return: what the front-end's restore sees.
    let active = core.read_snapshot().active_win;
    assert_eq!(
        handles.len(),
        3,
        "a 3-leaf split must return 3 window handles; got {handles:?}"
    );
    assert_distinct_handles(&handles);
    core.shutdown().expect("shutdown should be Ok");
    (handles, active)
}

/// (j) When `rebuild_layout` returns, the snapshot's `active_win` is the zoomed leaf's window:
/// read once, with no poll. The macOS restore re-zooms that leaf straight after the rebuild, and
/// a view that sees Neovim on another pane unzooms, so the guarantee has to hold on return.
///
/// A control rebuild of the same layout with no zoom ends on the last leaf, so the zoomed run's
/// `handles[1]` cannot come from where the rebuild happens to leave the cursor.
#[test]
fn rebuild_ends_on_the_zoomed_leaf() {
    let (control, control_active) = rebuild_three_and_read_active(None, None);
    assert_eq!(
        control_active,
        Some(control[2]),
        "premise: an unzoomed rebuild of vertical[a, b, c] must end on its last leaf, the last \
         window it splits off; handles {control:?}. Otherwise the zoomed run below cannot tell \
         the zoom's doing from the rebuild's own order"
    );

    let (handles, active) = rebuild_three_and_read_active(Some(1), None);
    assert_eq!(
        active,
        Some(handles[1]),
        "with leaf b zoomed, active_win must be b's window when rebuild_layout returns; handles \
         {handles:?}. The last handle means init.lua does not make the zoomed leaf's window \
         current, or the spec does not mark it; None means no wolf_active_win reached core \
         before the rebuild's barrier"
    );
}

/// (k) When `rebuild_layout` returns, the snapshot's `active_win` is the focused leaf's window,
/// read once with no poll, unless another leaf is zoomed, which wins. The macOS restore takes the
/// active pane from Neovim's current window, so the focus has to be current on return.
///
/// The control is (j)'s: an unmarked rebuild ends on the last leaf, so neither run's `handles[1]`
/// comes from the rebuild's own order.
#[test]
fn rebuild_ends_on_the_focused_leaf() {
    let (control, control_active) = rebuild_three_and_read_active(None, None);
    assert_eq!(
        control_active,
        Some(control[2]),
        "premise: an unmarked rebuild of vertical[a, b, c] must end on its last leaf; handles \
         {control:?}. Otherwise the focused runs below cannot tell the focus from the order"
    );

    let (handles, active) = rebuild_three_and_read_active(None, Some(1));
    assert_eq!(
        active,
        Some(handles[1]),
        "with leaf b focused, active_win must be b's window when rebuild_layout returns; handles \
         {handles:?}. The last handle means init.lua ignores the focused leaf, or the spec does \
         not mark it; None means no wolf_active_win reached core before the rebuild's barrier"
    );

    let (handles, active) = rebuild_three_and_read_active(Some(1), Some(0));
    assert_eq!(
        active,
        Some(handles[1]),
        "with leaf a focused and leaf b zoomed, the zoom must win and active_win be b's window; \
         handles {handles:?}. The first handle means init.lua makes the focused window current \
         over the zoomed one, which leaves the restored zoom on a pane Neovim is not on"
    );
}

/// (l) A leaf whose load raises keeps its window, and so does every leaf after it: the rebuild
/// returns one distinct, nonzero handle per leaf (C7). The raise is a `BufReadPre` autocmd that
/// calls `error()` for `boom.md`, whose preview loads it; the case counts the autocmd's runs to
/// show that the load did raise.
#[test]
fn a_leaf_whose_load_raises_keeps_every_handle() {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let (core, _waiter) = common::start_core_at(cwd.clone());
    let probe = cwd.join("probe.txt");
    common::ex_command(
        &core,
        "lua vim.api.nvim_create_autocmd('BufReadPre', { pattern = '*/boom.md', callback = \
         function() vim.g.boom_hits = (vim.g.boom_hits or 0) + 1 error('boom') end }) \
         vim.g.boom_ready = 1",
    );
    assert_eq!(
        common::probe_values(&core, &["g:boom_ready"], &probe),
        vec!["1".to_owned()],
        "premise: the raising BufReadPre autocmd must be installed"
    );
    let paths: Vec<String> = ["a.md", "boom.md", "c.md"]
        .iter()
        .map(|name| {
            let path = cwd.join(name);
            std::fs::write(&path, DOC).unwrap_or_else(|e| panic!("writing {name}: {e}"));
            path.to_str().expect("a UTF-8 temp path").to_owned()
        })
        .collect();
    let spec = rebuild_spec(
        split(
            PaneOrientation::Vertical,
            vec![1.0 / 3.0; 3],
            vec![
                edit_pane(&paths[0]),
                Node::Pane(Pane::Preview {
                    path: paths[1].clone(),
                    scroll: None,
                    theme: wolf_core::PreviewTheme::Traditional,
                }),
                edit_pane(&paths[2]),
            ],
        ),
        None,
        None,
    );

    let handles = core.rebuild_layout(&spec);
    let hits: u64 = common::probe_values(&core, &["get(g:, 'boom_hits', 0)"], &probe)[0]
        .parse()
        .expect("a count");
    assert!(
        hits > 0,
        "premise: the preview of boom.md must have run the raising autocmd; it ran {hits} times"
    );
    assert_eq!(
        handles.len(),
        3,
        "a three-leaf rebuild whose middle leaf's load raises must still return three handles, \
         not {handles:?}: an empty list means the raise aborted the whole rebuild"
    );
    assert_distinct_handles(&handles);

    core.shutdown().expect("shutdown should be Ok");
}
