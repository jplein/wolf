//! Real-Neovim tests that core renders a previewed source's body itself and pushes it, again on
//! each edit and each colour change; that it serves a preview's images from the preview's root
//! alone; and that a Save As of the source repoints its preview at the new name.
//!
//! Most cases start a core in a project directory holding `doc.md`, `img.png` and `link.png`, a
//! symlink to `secret.png` in a directory beside the project ([`pushed`]). A3 and A4 start one in
//! a working directory holding `above.png`, with `doc.md` beside `beside.png` in a repository's
//! `docs/` or in a directory in no repository ([`layered`]). Each opens `doc.md` and previews it
//! in another pane, which leaves the source's window focused. A pushed body is read with
//! `poll_until`, since core renders it on its own runtime after the notification that made it due.
//!
//! ## Premises
//!
//! - No directory at or above the temp dir holds a `.git`, which A4 asserts: A4's source is then in
//!   no repository, and A1's root is its project, so `secret.png` beside it lies outside.
//! - `preview_in_other(0)` splits a pane for the preview and keeps the source's window active, so
//!   a typed edit or `:saveas` acts on the source.
//! - `:doautocmd ColorScheme` makes core drop its cached code highlights, which
//!   `markdown_highlight_cache.rs` asserts through the colours a render carries, and changes no
//!   buffer's `changedtick`.
//! - `:saveas` keeps the source's buffer number and gives the buffer the new name, so its preview
//!   keeps showing it.
//!
//! | ID | Test |
//! | --- | --- |
//! | P1 | [`a_previewed_source_gets_a_pushed_body`] |
//! | P2 | [`an_edit_pushes_a_new_body_with_a_higher_version`] |
//! | P3 | [`a_colour_change_re_pushes_at_the_same_tick`] |
//! | A1 | [`a_previews_image_is_served_and_a_symlink_out_is_not`] |
//! | A2 | [`no_asset_is_served_for_a_window_with_no_preview`] |
//! | A3 | [`images_are_served_from_the_repository_root`] |
//! | A4 | [`a_source_in_no_repository_is_served_its_own_directory`] |
//! | N1 | [`save_as_repoints_the_preview_at_the_new_name`] |
//!
//! Each case's body takes any `CoreApi` and runs twice: `<name>` on a `WolfCore` in process, and
//! `<name>_through_server` on a `SessionClient` through a session server, whose replica takes
//! each pushed body from the server.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{ex_command, poll_until, start_core_at, start_served_at, FlushWaiter, FLUSH_TIMEOUT};
use wolf_core::markdown::{preview_page, PreviewTheme};
use wolf_core::preview::link::base_uri_for;
use wolf_core::{CoreApi, InputEvent};

/// The previewed document.
const DOC: &str = "# Push Heading\n\nFirst words.\n";

/// The bytes of `img.png`, inside the project.
const IMG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\ninside the project";

/// The bytes of `secret.png`, outside it.
const SECRET_BYTES: &[u8] = b"\x89PNG\r\n\x1a\noutside the project";

/// The bytes of [`layered`]'s `beside.png`, in the previewed source's directory.
const BESIDE_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nbeside the source";

/// The bytes of [`layered`]'s `top.png`, at the repository's root above the source's directory.
const TOP_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nat the repository root";

/// The bytes of [`layered`]'s `above.png`, in the tab's working directory above the source.
const ABOVE_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nin the working directory";

/// A core previewing `doc.md` of a project in another pane.
struct Pushed<C> {
    core: C,
    waiter: FlushWaiter,
    /// Holds the project and the directory beside it.
    _dir: tempfile::TempDir,
    /// The tab's working directory.
    proj: PathBuf,
    /// The source's buffer number.
    src: i64,
    /// The preview's window.
    preview_win: i64,
    /// The source's window, the active one.
    source_win: i64,
    /// The source's path as the snapshot's `PreviewInfo` reports it.
    source_path: String,
}

/// Builds the project, starts a core in it by `start`, opens `doc.md` and previews it in another
/// pane.
fn pushed<C: CoreApi>(start: impl FnOnce(PathBuf) -> (C, FlushWaiter)) -> Pushed<C> {
    let dir = tempfile::tempdir().expect("failed to create the temp dir");
    let proj = dir.path().join("proj");
    let outside = dir.path().join("outside");
    fs::create_dir_all(&proj).expect("failed to create proj");
    fs::create_dir_all(&outside).expect("failed to create outside");
    fs::write(proj.join("doc.md"), DOC).expect("failed to write doc.md");
    fs::write(proj.join("img.png"), IMG_BYTES).expect("failed to write img.png");
    fs::write(outside.join("secret.png"), SECRET_BYTES).expect("failed to write secret.png");
    std::os::unix::fs::symlink(outside.join("secret.png"), proj.join("link.png"))
        .expect("failed to link link.png");
    let doc = proj.join("doc.md");
    previewed(start, dir, proj, &doc)
}

/// Builds a working directory `work` holding `above.png`, and below it `doc.md` beside
/// `beside.png`: in `repo/docs/`, where `repo` holds a `.git` directory and `top.png`, when
/// `repository`, else in `loose/`. Starts a core in `work` by `start` and previews `doc.md` in
/// another pane.
fn layered<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
    repository: bool,
) -> Pushed<C> {
    let dir = tempfile::tempdir().expect("failed to create the temp dir");
    let work = fs::canonicalize(dir.path())
        .expect("failed to canonicalize the temp dir")
        .join("work");
    let docs = if repository {
        let repo = work.join("repo");
        fs::create_dir_all(repo.join(".git")).expect("failed to create repo/.git");
        fs::write(repo.join("top.png"), TOP_BYTES).expect("failed to write top.png");
        repo.join("docs")
    } else {
        assert_in_no_repository(dir.path());
        work.join("loose")
    };
    fs::create_dir_all(&docs).expect("failed to create the source's directory");
    fs::write(work.join("above.png"), ABOVE_BYTES).expect("failed to write above.png");
    fs::write(docs.join("doc.md"), DOC).expect("failed to write doc.md");
    fs::write(docs.join("beside.png"), BESIDE_BYTES).expect("failed to write beside.png");
    let doc = docs.join("doc.md");
    previewed(start, dir, work, &doc)
}

/// Panics unless no directory at or above `dir` holds a `.git`, a directory or a file.
fn assert_in_no_repository(dir: &Path) {
    let repo = dir
        .ancestors()
        .find(|a| a.join(".git").symlink_metadata().is_ok());
    assert!(
        repo.is_none(),
        "premise: no directory at or above the temp dir {} holds a .git, but {repo:?} does, so a \
         source under it is in a repository; run with TMPDIR outside any repository",
        dir.display()
    );
}

/// Starts a core in `cwd` by `start`, opens `doc` and previews it in another pane. `dir` holds
/// both.
fn previewed<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
    dir: tempfile::TempDir,
    cwd: PathBuf,
    doc: &Path,
) -> Pushed<C> {
    let (core, waiter) = start(cwd.clone());
    assert!(
        !core.list_buffers().is_empty(),
        "the startup barrier request (getbufinfo) failed: list_buffers() answered with an empty \
         list, so the seq baseline would not fence off late startup frames"
    );
    let baseline = core.read_snapshot().seq;
    core.send_input(InputEvent::Open {
        path: doc.to_path_buf(),
    });
    waiter.wait_for_open(&core, doc, baseline, true, FLUSH_TIMEOUT);

    let src = core.preview_in_other(0);
    assert!(
        src > 0,
        "premise: preview_in_other(0) on doc.md returns its source bufnr, but it returned {src}"
    );
    let (preview_win, source_path) = poll_until(
        &waiter,
        &format!("a preview window showing source buffer {src}"),
        || {
            core.read_snapshot()
                .previews
                .iter()
                .find(|(_, p)| p.source_bufnr == src)
                .map(|(win, p)| (*win, p.source_path.to_string_lossy().into_owned()))
        },
        Option::is_some,
    )
    .expect("poll_until returned only once a preview showed the source");
    let source_win = poll_until(
        &waiter,
        "premise: the source's window to stay active beside the preview",
        || core.read_snapshot().active_win,
        |win| win.is_some_and(|w| w != preview_win),
    )
    .expect("poll_until returned only once an active window was set");
    Pushed {
        core,
        waiter,
        _dir: dir,
        proj: cwd,
        src,
        preview_win,
        source_win,
        source_path,
    }
}

/// The source's pushed body as `(version, tick, body)`, or `None` before core pushes one.
fn pushed_body<C: CoreApi>(core: &C, src: i64) -> Option<(u64, u64, String)> {
    core.preview_body(src)
        .map(|b| (b.version, b.tick, b.body.to_string()))
}

/// Polls for a pushed body that `done` accepts, and returns it.
fn wait_for_body<C: CoreApi>(
    p: &Pushed<C>,
    desc: &str,
    done: impl Fn(&(u64, u64, String)) -> bool,
) -> (u64, u64, String) {
    poll_until(
        &p.waiter,
        desc,
        || pushed_body(&p.core, p.src),
        |b| b.as_ref().is_some_and(&done),
    )
    .expect("poll_until returned only once a body was pushed")
}

/// Polls until the pushed body renders the source's current `changedtick`, and returns it.
fn wait_for_current_body<C: CoreApi>(p: &Pushed<C>) -> (u64, u64, String) {
    poll_until(
        &p.waiter,
        "a pushed body rendered at the source's current changedtick",
        || {
            let tick = p.core.read_snapshot().markdown_ticks.get(&p.src).copied();
            (tick, pushed_body(&p.core, p.src))
        },
        |(tick, body)| {
            matches!((tick, body), (Some(t), Some(b)) if b.2.contains("Push Heading") && b.1 == *t)
        },
    )
    .1
    .expect("poll_until returned only once a body was pushed")
}

/// The URI the preview's page asks for `name`, a file beside the source, resolved against the
/// page's base as a web view resolves a relative `src`.
fn sibling_uri<C>(p: &Pushed<C>, name: &str) -> String {
    uri_above(p, 0, name)
}

/// The URI the preview's page asks for `name` in the directory `up` levels above the source's,
/// resolved against the page's base as a web view resolves a relative `src` with `up` leading
/// `../`.
fn uri_above<C>(p: &Pushed<C>, up: usize, name: &str) -> String {
    let base = base_uri_for(&p.source_path)
        .unwrap_or_else(|| panic!("premise: the source path {:?} is absolute", p.source_path));
    let mut dir = base.as_str();
    for _ in 0..=up {
        dir = dir
            .rsplit_once('/')
            .unwrap_or_else(|| panic!("premise: the base {base:?} has {up} directories above it"))
            .0;
    }
    format!("{dir}/{name}")
}

/// Asserts that `uri` is served for the preview's window as `bytes` with `image/png`, and fails
/// with `what`.
fn assert_served<C: CoreApi>(p: &Pushed<C>, uri: &str, bytes: &[u8], what: &str) {
    let asset = p.core.preview_asset(p.preview_win, uri);
    assert!(
        asset
            .as_ref()
            .is_some_and(|a| a.bytes == bytes && a.mime == "image/png"),
        "{what}: {uri} must be served for the preview's window {} as its {} bytes with image/png, \
         but preview_asset answered {}",
        p.preview_win,
        bytes.len(),
        asset.as_ref().map_or_else(
            || "None".to_owned(),
            |a| format!("{} bytes with {}", a.bytes.len(), a.mime)
        )
    );
}

/// Asserts that `uri`, a file holding `bytes`, is not served for the preview's window, and fails
/// with `what`.
fn assert_refused<C: CoreApi>(p: &Pushed<C>, uri: &str, bytes: &[u8], what: &str) {
    let served = p.core.preview_asset(p.preview_win, uri);
    assert!(
        served.is_none(),
        "{what}: {uri} must not be served, but preview_asset answered {} bytes{}",
        served.as_ref().map_or(0, |a| a.bytes.len()),
        if served.as_ref().is_some_and(|a| a.bytes == bytes) {
            ", the file's own"
        } else {
            ""
        }
    );
}

/// P1.
#[test]
fn a_previewed_source_gets_a_pushed_body() {
    a_previewed_source_gets_a_pushed_body_case(pushed(start_core_at));
}

/// P1 through a session server.
#[test]
fn a_previewed_source_gets_a_pushed_body_through_server() {
    a_previewed_source_gets_a_pushed_body_case(pushed(start_served_at));
}

/// P1's body, on `p`.
fn a_previewed_source_gets_a_pushed_body_case<C: CoreApi>(p: Pushed<C>) {
    let (version, _, body) = wait_for_body(
        &p,
        "a pushed body holding the source's heading; never means core pushed no body",
        |b| b.2.contains("Push Heading"),
    );
    assert!(
        version > 0,
        "a pushed body's version must be above 0, got {version}"
    );
    assert!(
        !body.contains("<head") && !body.contains("<body"),
        "the pushed body must carry none of the page around it; it starts {:?}",
        body.chars().take(160).collect::<String>()
    );
    let page = p.core.preview_page(p.src, PreviewTheme::Manuscript, "");
    let expected = preview_page(PreviewTheme::Manuscript, &body, "");
    let traditional = preview_page(PreviewTheme::Traditional, &body, "");
    assert!(
        page == expected,
        "core's page for the source in Manuscript must be markdown::preview_page of its pushed \
         body in Manuscript; core's is {} bytes and the composed one {}{}",
        page.len(),
        expected.len(),
        if page == traditional {
            ", and core's is the page in Traditional"
        } else {
            ""
        }
    );
    let none = p
        .core
        .preview_page(p.src + 1000, PreviewTheme::Traditional, "");
    assert!(
        none.is_empty(),
        "a source with no pushed body must have the empty page, got {} bytes",
        none.len()
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

/// P2.
#[test]
fn an_edit_pushes_a_new_body_with_a_higher_version() {
    an_edit_pushes_a_new_body_with_a_higher_version_case(pushed(start_core_at));
}

/// P2 through a session server.
#[test]
fn an_edit_pushes_a_new_body_with_a_higher_version_through_server() {
    an_edit_pushes_a_new_body_with_a_higher_version_case(pushed(start_served_at));
}

/// P2's body, on `p`.
fn an_edit_pushes_a_new_body_with_a_higher_version_case<C: CoreApi>(p: Pushed<C>) {
    let (version, tick, _) = wait_for_body(&p, "the first pushed body", |b| {
        b.2.contains("Push Heading")
    });
    ex_command(&p.core, "call setline(3, 'Edited words.')");
    let (after, after_tick, _) = wait_for_body(
        &p,
        &format!(
            "a pushed body holding the edit at a version above {version}; never means the edit \
             made the source due for no render"
        ),
        |b| b.2.contains("Edited words.") && b.0 > version,
    );
    assert!(
        after_tick > tick,
        "the body holding the edit must render a later changedtick than the first, {tick}, but \
         it rendered {after_tick} at version {after}"
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

/// P3.
#[test]
fn a_colour_change_re_pushes_at_the_same_tick() {
    a_colour_change_re_pushes_at_the_same_tick_case(pushed(start_core_at));
}

/// P3 through a session server.
#[test]
fn a_colour_change_re_pushes_at_the_same_tick_through_server() {
    a_colour_change_re_pushes_at_the_same_tick_case(pushed(start_served_at));
}

/// P3's body, on `p`.
fn a_colour_change_re_pushes_at_the_same_tick_case<C: CoreApi>(p: Pushed<C>) {
    let (version, tick, _) = wait_for_current_body(&p);
    ex_command(&p.core, "doautocmd ColorScheme");
    let (after, after_tick, _) = wait_for_body(
        &p,
        &format!(
            "a pushed body at a version above {version} after ColorScheme; never means a colour \
             change made the source due for no render"
        ),
        |b| b.0 > version,
    );
    assert_eq!(
        after_tick, tick,
        "the body pushed for the colour change at version {after} must render the same \
         changedtick as before it, {tick}; another means an edit, not the colours, made it due"
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

/// A1.
#[test]
fn a_previews_image_is_served_and_a_symlink_out_is_not() {
    a_previews_image_is_served_and_a_symlink_out_is_not_case(pushed(start_core_at));
}

/// A1 through a session server.
#[test]
fn a_previews_image_is_served_and_a_symlink_out_is_not_through_server() {
    a_previews_image_is_served_and_a_symlink_out_is_not_case(pushed(start_served_at));
}

/// A1's body, on `p`.
fn a_previews_image_is_served_and_a_symlink_out_is_not_case<C: CoreApi>(p: Pushed<C>) {
    let img = sibling_uri(&p, "img.png");
    let asset = p
        .core
        .preview_asset(p.preview_win, &img)
        .unwrap_or_else(|| {
            panic!(
            "{img}, an image beside the previewed source inside the project {}, must be served \
             for the preview's window {}, but preview_asset answered None",
            p.proj.display(),
            p.preview_win
        )
        });
    assert!(
        asset.bytes == IMG_BYTES && asset.mime == "image/png",
        "{img} must be served as img.png's {} bytes with image/png; got {} bytes, {}, with {}",
        IMG_BYTES.len(),
        asset.bytes.len(),
        if asset.bytes == IMG_BYTES {
            "img.png's"
        } else {
            "not img.png's"
        },
        asset.mime
    );
    let link = sibling_uri(&p, "link.png");
    let served = p.core.preview_asset(p.preview_win, &link);
    assert!(
        served.is_none(),
        "{link}, a symlink in the project to a file outside it, must not be served, but \
         preview_asset answered {} bytes{}",
        served.as_ref().map_or(0, |a| a.bytes.len()),
        if served.as_ref().is_some_and(|a| a.bytes == SECRET_BYTES) {
            ", the outside file's"
        } else {
            ""
        }
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

/// A2.
#[test]
fn no_asset_is_served_for_a_window_with_no_preview() {
    no_asset_is_served_for_a_window_with_no_preview_case(pushed(start_core_at));
}

/// A2 through a session server.
#[test]
fn no_asset_is_served_for_a_window_with_no_preview_through_server() {
    no_asset_is_served_for_a_window_with_no_preview_case(pushed(start_served_at));
}

/// A2's body, on `p`.
fn no_asset_is_served_for_a_window_with_no_preview_case<C: CoreApi>(p: Pushed<C>) {
    let img = sibling_uri(&p, "img.png");
    assert!(
        p.core.preview_asset(p.preview_win, &img).is_some(),
        "premise: {img} is served for the preview's window {}",
        p.preview_win
    );
    let served = p.core.preview_asset(p.source_win, &img);
    assert!(
        served.is_none(),
        "{img} must not be served for the source's window {}, which shows no preview, but \
         preview_asset answered {} bytes",
        p.source_win,
        served.as_ref().map_or(0, |a| a.bytes.len())
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

/// A3.
#[test]
fn images_are_served_from_the_repository_root() {
    images_are_served_from_the_repository_root_case(layered(start_core_at, true));
}

/// A3 through a session server.
#[test]
fn images_are_served_from_the_repository_root_through_server() {
    images_are_served_from_the_repository_root_case(layered(start_served_at, true));
}

/// A3's body, on `p`.
fn images_are_served_from_the_repository_root_case<C: CoreApi>(p: Pushed<C>) {
    assert_served(
        &p,
        &sibling_uri(&p, "beside.png"),
        BESIDE_BYTES,
        "beside.png is beside the source, in the repository's docs/",
    );
    assert_served(
        &p,
        &uri_above(&p, 1, "top.png"),
        TOP_BYTES,
        "top.png is at the repository's root, above the source's directory, and refused means \
         the root is the source's directory",
    );
    assert_refused(
        &p,
        &uri_above(&p, 2, "above.png"),
        ABOVE_BYTES,
        "above.png is in the tab's working directory, above the repository's root, and served \
         means the root reaches past the repository",
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

/// A4.
#[test]
fn a_source_in_no_repository_is_served_its_own_directory() {
    a_source_in_no_repository_is_served_its_own_directory_case(layered(start_core_at, false));
}

/// A4 through a session server.
#[test]
fn a_source_in_no_repository_is_served_its_own_directory_through_server() {
    a_source_in_no_repository_is_served_its_own_directory_case(layered(start_served_at, false));
}

/// A4's body, on `p`.
fn a_source_in_no_repository_is_served_its_own_directory_case<C: CoreApi>(p: Pushed<C>) {
    assert_served(
        &p,
        &sibling_uri(&p, "beside.png"),
        BESIDE_BYTES,
        "beside.png is beside a source in no repository, and refused means such a source has no \
         root",
    );
    assert_refused(
        &p,
        &uri_above(&p, 1, "above.png"),
        ABOVE_BYTES,
        "above.png is in the tab's working directory, above the source's, and served means the \
         root of a source in no repository reaches past its own directory",
    );
    p.core.shutdown().expect("shutdown should be Ok");
}

/// N1.
#[test]
fn save_as_repoints_the_preview_at_the_new_name() {
    save_as_repoints_the_preview_at_the_new_name_case(pushed(start_core_at));
}

/// N1 through a session server.
#[test]
fn save_as_repoints_the_preview_at_the_new_name_through_server() {
    save_as_repoints_the_preview_at_the_new_name_case(pushed(start_served_at));
}

/// N1's body, on `p`.
fn save_as_repoints_the_preview_at_the_new_name_case<C: CoreApi>(p: Pushed<C>) {
    assert!(
        p.source_path.ends_with("doc.md"),
        "premise: the preview reports doc.md before the Save As, got {:?}",
        p.source_path
    );
    let new_path = p.proj.join("new.md");
    ex_command(&p.core, &format!("saveas {}", new_path.display()));
    poll_until(
        &p.waiter,
        &format!(
            "the preview window {}'s source path to end in new.md after :saveas; one ending in \
             doc.md means the preview still names the old file",
            p.preview_win
        ),
        || {
            p.core
                .read_snapshot()
                .previews
                .get(&p.preview_win)
                .map(|info| (info.source_bufnr, info.source_path.clone()))
        },
        |info| {
            info.as_ref()
                .is_some_and(|(bufnr, path)| *bufnr == p.src && path.ends_with("new.md"))
        },
    );
    p.core.shutdown().expect("shutdown should be Ok");
}
