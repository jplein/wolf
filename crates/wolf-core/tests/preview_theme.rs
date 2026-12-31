//! Real-Neovim tests of each pane's preview theme and the stored default
//! (`specs/pane-model.md#preview-themes`): a pane takes the default when it first previews, keeps
//! its theme across a link, a source switch and a return to its source, and a restored preview
//! pane takes and saves the theme its saved pane holds; Set Theme and the Preview Theme commands
//! set a preview pane's theme and the default, and change nothing on a plain editor pane, which
//! shows no page; and the layout publishes the default as core last read or set it, which no pane
//! takes. Every edit pane here is plain.
//!
//! Every case seeds the default in the binary's hermetic `wolf.sqlite` through
//! [`PreviewThemeStore`] before its core starts, and reads it back the same way, so each holds
//! [`STORE_LOCK`]. A case starts its core in a directory of its own holding `a.md` and `b.md`.
//!
//! ## Premises about the components
//!
//! - `open_preview` previews the active source in its own window, so the pane bound to that
//!   window becomes the preview pane; [`preview_active`] asserts it.
//! - A split of a preview pane shows the same preview in the new window. PT2 asserts it.
//! - `preview_file`, `preview_buffer` and `edit_source` change what a window shows and keep the
//!   window, and so its pane. PT4 and PT5 assert it.
//! - A pane op through a client returns once the server has applied it, so the default it stores
//!   reads back at once; the client's layout shows it a `state` later, which the cases poll for.
//!
//! | ID | Test |
//! | --- | --- |
//! | PT1 | [`a_pane_takes_the_default_when_it_first_previews`] |
//! | PT2 | [`setting_a_theme_changes_that_pane_and_the_default_alone`] |
//! | PT3 | [`a_preview_after_a_choice_takes_the_new_default_in_any_core`] |
//! | PT4 | [`a_pane_keeps_its_theme_across_a_link_and_a_source_switch`] |
//! | PT5 | [`a_pane_keeps_its_theme_back_in_its_source_and_previewing_again`] |
//! | PT6 | [`the_preview_theme_commands_set_the_focused_preview_pane`] |
//! | PT7 | [`setting_the_theme_of_a_pane_that_is_no_preview_changes_nothing`] |
//! | PT8 | [`a_restored_preview_pane_takes_its_saved_theme_and_saves_it`] |
//! | PT9 | [`a_core_publishes_no_default_until_its_first_sync`] |
//! | PT10 | [`the_published_default_follows_set_theme_and_each_read`] |
//!
//! Each case's body takes any `CoreApi` and runs twice: `<name>` on a `WolfCore` in process, and
//! `<name>_through_server` on a `SessionClient` through a session server. PT9 runs in process
//! alone: a session server syncs at its own wakes, so its client may never present a layout from
//! before the first sync.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use common::{
    ex_command, hermetic_state_dir, pane_window, poll_until, split_by_op, start_core_at,
    start_served_at, sync_settle, wait_first_pane, FlushWaiter, FLUSH_TIMEOUT,
};
use wolf_core::app_state::{Layout, Node, Pane, PaneOrientation, TabContent};
use wolf_core::{
    Command, CoreApi, InputEvent, PaneId, PaneLayout, PaneOp, PreviewTheme, PreviewThemeStore,
    RestorePhase, SplitOrientation,
};

/// Serializes the cases, each of which writes the default to the binary's one `wolf.sqlite`.
static STORE_LOCK: Mutex<()> = Mutex::new(());

/// How long a change that must not happen is given to happen anyway.
const SETTLE: Duration = Duration::from_millis(1500);

fn lock_store() -> MutexGuard<'static, ()> {
    STORE_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A store over the `wolf.sqlite` every core of this binary opens.
fn theme_store() -> PreviewThemeStore {
    PreviewThemeStore::open(&hermetic_state_dir())
}

/// The stored default.
fn stored_default() -> PreviewTheme {
    theme_store().read_default()
}

/// Stores `theme` as the default, as another tab's choice would, and checks it reads back.
fn write_default(theme: PreviewTheme) {
    theme_store().write_default(theme);
    assert_eq!(
        stored_default(),
        theme,
        "premise: the default written through PreviewThemeStore reads back as {theme:?}"
    );
}

/// A core started in a directory holding `a.md` and `b.md`, its first pane bound.
struct Themed<C> {
    core: C,
    waiter: FlushWaiter,
    /// Holds the core's working directory.
    _dir: tempfile::TempDir,
    cwd: PathBuf,
}

/// Seeds `default`, builds the directory and starts a core in it by `start`, then waits for its
/// first pane.
fn themed<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
    default: PreviewTheme,
) -> Themed<C> {
    let t = unsynced(start, default, &["a.md", "b.md"]);
    wait_first_pane(&t.core, &t.waiter);
    t
}

/// [`themed`] with the files `names` and without waiting for any pane.
fn unsynced<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
    default: PreviewTheme,
    names: &[&str],
) -> Themed<C> {
    write_default(default);
    let dir = tempfile::tempdir().expect("failed to create the temp dir");
    let cwd = std::fs::canonicalize(dir.path()).expect("failed to canonicalize the temp dir");
    for name in names {
        std::fs::write(
            cwd.join(name),
            format!("# Heading of {name}\n\nSome words.\n"),
        )
        .unwrap_or_else(|e| panic!("writing {name}: {e}"));
    }
    let (core, waiter) = start(cwd.clone());
    Themed {
        core,
        waiter,
        _dir: dir,
        cwd,
    }
}

impl<C: CoreApi> Themed<C> {
    fn path(&self, name: &str) -> PathBuf {
        self.cwd.join(name)
    }

    /// Opens `name` in the active window and waits until it shows.
    fn open(&self, name: &str) {
        let path = self.path(name);
        assert!(
            !self.core.list_buffers().is_empty(),
            "premise: the startup barrier request (getbufinfo) answers, so the seq baseline \
             fences off late startup frames"
        );
        let baseline = self.core.read_snapshot().seq;
        self.core
            .send_input(InputEvent::Open { path: path.clone() });
        self.waiter
            .wait_for_open(&self.core, &path, baseline, true, FLUSH_TIMEOUT);
    }

    /// The active pane.
    fn active(&self) -> PaneId {
        self.core
            .pane_layout()
            .active
            .expect("premise: the pane model has an active pane")
    }

    /// Advances the model and polls until `done` accepts the layout and the previewed windows,
    /// each window with its source buffer, and returns both.
    fn poll_panes(
        &self,
        desc: &str,
        done: impl Fn(&PaneLayout, &BTreeMap<i64, i64>) -> bool,
    ) -> (Arc<PaneLayout>, BTreeMap<i64, i64>) {
        poll_until(
            &self.waiter,
            desc,
            || {
                self.core.sync_panes();
                (self.core.pane_layout(), previews_now(&self.core))
            },
            |(layout, previews)| done(layout, previews),
        )
    }

    /// Polls, with no sync of the model's own, until the published layout gives `pane` the
    /// theme `want`, as a pane op leaves it. Returns that layout.
    fn poll_published(&self, pane: PaneId, want: PreviewTheme, desc: &str) -> Arc<PaneLayout> {
        poll_until(
            &self.waiter,
            desc,
            || self.core.pane_layout(),
            |layout| theme_of(layout, pane) == Some(want),
        )
    }

    /// Previews the active source in place, as Preview does, and polls until its pane has a
    /// theme. Returns the pane, its window, the source's buffer and the layout.
    fn preview_active(&self) -> (PaneId, i64, i64, Arc<PaneLayout>) {
        let pane = self.active();
        let scratch = self.core.open_preview();
        assert!(
            scratch > 0,
            "premise: open_preview on a Markdown source answers its preview's bufnr, but it \
             answered {scratch}"
        );
        let (layout, previews) = self.poll_panes(
            &format!(
                "pane {pane}'s window to show a preview and the pane to have a theme; a preview \
                 with no theme means the pane never took the default"
            ),
            |l, previews| {
                l.pane(pane)
                    .is_some_and(|b| previews.contains_key(&b.win) && b.theme.is_some())
            },
        );
        let win = pane_window(&layout, pane);
        let src = previews[&win];
        (pane, win, src, layout)
    }

    /// Sends Set Theme for `pane` and polls until the published layout shows `theme` on it.
    fn set_theme(&self, pane: PaneId, theme: PreviewTheme) -> Arc<PaneLayout> {
        self.core.pane_op(PaneOp::SetTheme { pane, theme });
        self.poll_published(
            pane,
            theme,
            &format!(
                "preview pane {pane} to be in {theme:?} after Set Theme; another theme means the \
                 op set none, or the wrong one"
            ),
        )
    }
}

/// Each previewed window, with its source buffer, by the snapshot's `previews`.
fn previews_now<C: CoreApi>(core: &C) -> BTreeMap<i64, i64> {
    core.read_snapshot()
        .previews
        .iter()
        .map(|(win, p)| (*win, p.source_bufnr))
        .collect()
}

/// Pane `pane`'s theme in `layout`. Panics when the layout binds no such pane.
fn theme_of(layout: &PaneLayout, pane: PaneId) -> Option<PreviewTheme> {
    layout
        .pane(pane)
        .unwrap_or_else(|| panic!("pane {pane} is bound to no window in {layout:?}"))
        .theme
}

/// PT1.
#[test]
fn a_pane_takes_the_default_when_it_first_previews() {
    let _lock = lock_store();
    a_pane_takes_the_default_when_it_first_previews_case(start_core_at);
}

/// PT1 through a session server.
#[test]
fn a_pane_takes_the_default_when_it_first_previews_through_server() {
    let _lock = lock_store();
    a_pane_takes_the_default_when_it_first_previews_case(start_served_at);
}

/// PT1's body, on a core `start` starts.
fn a_pane_takes_the_default_when_it_first_previews_case<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
) {
    let t = themed(start, PreviewTheme::Traditional);
    t.open("a.md");
    write_default(PreviewTheme::Modern);
    let pane = t.active();
    let before = theme_of(&t.core.pane_layout(), pane);
    assert_eq!(
        before, None,
        "editor pane {pane}, which has never previewed, must have no theme, but has {before:?}"
    );

    let (_, _, _, layout) = t.preview_active();
    let theme = theme_of(&layout, pane);
    assert_eq!(
        theme,
        Some(PreviewTheme::Modern),
        "pane {pane} must take the default stored when it first previews, Modern, but has \
         {theme:?}; Traditional is the default stored when its core started"
    );
    t.core.shutdown().expect("shutdown should be Ok");
}

/// PT2.
#[test]
fn setting_a_theme_changes_that_pane_and_the_default_alone() {
    let _lock = lock_store();
    setting_a_theme_changes_that_pane_and_the_default_alone_case(start_core_at);
}

/// PT2 through a session server.
#[test]
fn setting_a_theme_changes_that_pane_and_the_default_alone_through_server() {
    let _lock = lock_store();
    setting_a_theme_changes_that_pane_and_the_default_alone_case(start_served_at);
}

/// PT2's body, on a core `start` starts.
fn setting_a_theme_changes_that_pane_and_the_default_alone_case<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
) {
    let t = themed(start, PreviewTheme::Traditional);
    t.open("a.md");
    let (p1, _, src, _) = t.preview_active();
    let (p2, _) = split_by_op(&t.core, &t.waiter, SplitOrientation::Vertical);
    let (layout, _) = t.poll_panes(
        &format!(
            "premise: split pane {p2} to preview source {src} as pane {p1} does, and to have a \
             theme"
        ),
        |l, previews| {
            l.pane(p2)
                .is_some_and(|b| previews.get(&b.win) == Some(&src) && b.theme.is_some())
        },
    );
    assert_eq!(
        theme_of(&layout, p2),
        Some(PreviewTheme::Traditional),
        "split pane {p2}, a new pane, must take the stored default, Traditional"
    );

    let layout = t.set_theme(p1, PreviewTheme::Manuscript);
    let other = theme_of(&layout, p2);
    assert_eq!(
        other,
        Some(PreviewTheme::Traditional),
        "Set Theme on pane {p1} must leave preview pane {p2} in Traditional, but it is in \
         {other:?}"
    );
    let default = stored_default();
    assert_eq!(
        default,
        PreviewTheme::Manuscript,
        "Set Theme on pane {p1} must store Manuscript as the default, but the store reads \
         {default:?}"
    );
    t.core.shutdown().expect("shutdown should be Ok");
}

/// PT9.
#[test]
fn a_core_publishes_no_default_until_its_first_sync() {
    let _lock = lock_store();
    let t = unsynced(start_core_at, PreviewTheme::Modern, &["a.md"]);
    let before = t.core.pane_layout().default_theme;
    assert_eq!(
        before, None,
        "a core that has never synced must publish no default, but its layout holds {before:?}"
    );

    t.core.sync_panes();
    let after = t.core.pane_layout().default_theme;
    assert_eq!(
        after,
        Some(PreviewTheme::Modern),
        "the first sync must read the stored default, Modern, though no pane shows a page, but \
         the layout holds {after:?}"
    );
    t.core.shutdown().expect("shutdown should be Ok");
}

/// PT10.
#[test]
fn the_published_default_follows_set_theme_and_each_read() {
    let _lock = lock_store();
    the_published_default_follows_set_theme_and_each_read_case(start_core_at);
}

/// PT10 through a session server.
#[test]
fn the_published_default_follows_set_theme_and_each_read_through_server() {
    let _lock = lock_store();
    the_published_default_follows_set_theme_and_each_read_case(start_served_at);
}

/// PT10's body, on a core `start` starts.
fn the_published_default_follows_set_theme_and_each_read_case<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
) {
    let t = themed(start, PreviewTheme::Traditional);
    let first = t.core.pane_layout().default_theme;
    assert_eq!(
        first,
        Some(PreviewTheme::Traditional),
        "once the first pane binds, the layout must hold the default its first sync read, \
         Traditional, but holds {first:?}"
    );

    t.open("a.md");
    let (p1, _, src, _) = t.preview_active();
    let chosen = t.set_theme(p1, PreviewTheme::Manuscript).default_theme;
    assert_eq!(
        chosen,
        Some(PreviewTheme::Manuscript),
        "the layout in which Set Theme gives pane {p1} Manuscript must hold Manuscript as the \
         default, but holds {chosen:?}"
    );

    write_default(PreviewTheme::Modern);
    let behind = sync_settle(&t.core, &t.waiter, SETTLE).default_theme;
    assert_eq!(
        behind,
        Some(PreviewTheme::Manuscript),
        "with no pane showing its first page, core must not read the default again, so its \
         layout keeps Manuscript after another core stored Modern, but holds {behind:?}"
    );

    let (p2, _) = split_by_op(&t.core, &t.waiter, SplitOrientation::Vertical);
    let (layout, _) = t.poll_panes(
        &format!(
            "premise: split pane {p2} to preview source {src} as pane {p1} does, and to have a \
             theme"
        ),
        |l, previews| {
            l.pane(p2)
                .is_some_and(|b| previews.get(&b.win) == Some(&src) && b.theme.is_some())
        },
    );
    let taken = theme_of(&layout, p2);
    assert_eq!(
        taken,
        Some(PreviewTheme::Modern),
        "split pane {p2}, showing its first page, must take the default stored since, Modern, \
         and never the layout's Manuscript, but has {taken:?}"
    );
    assert_eq!(
        layout.default_theme,
        Some(PreviewTheme::Modern),
        "the read that gave pane {p2} its theme must become the layout's default, Modern; left \
         is the layout's default"
    );
    t.core.shutdown().expect("shutdown should be Ok");
}

/// PT3.
#[test]
fn a_preview_after_a_choice_takes_the_new_default_in_any_core() {
    let _lock = lock_store();
    a_preview_after_a_choice_takes_the_new_default_in_any_core_case(start_core_at, start_core_at);
}

/// PT3 through session servers.
#[test]
fn a_preview_after_a_choice_takes_the_new_default_in_any_core_through_server() {
    let _lock = lock_store();
    a_preview_after_a_choice_takes_the_new_default_in_any_core_case(
        start_served_at,
        start_served_at,
    );
}

/// PT3's body, on two cores `start_a` and `start_b` start.
fn a_preview_after_a_choice_takes_the_new_default_in_any_core_case<C: CoreApi>(
    start_a: impl FnOnce(PathBuf) -> (C, FlushWaiter),
    start_b: impl FnOnce(PathBuf) -> (C, FlushWaiter),
) {
    let a = themed(start_a, PreviewTheme::Traditional);
    let b = themed(start_b, PreviewTheme::Traditional);
    a.open("a.md");
    b.open("b.md");
    let (p1, _, _, _) = a.preview_active();
    a.set_theme(p1, PreviewTheme::Manuscript);

    let (pb, _, _, layout) = b.preview_active();
    let theme = theme_of(&layout, pb);
    assert_eq!(
        theme,
        Some(PreviewTheme::Manuscript),
        "core B's pane {pb}, previewing after core A set Manuscript, must take Manuscript, but \
         has {theme:?}; Traditional is the default stored before A's choice"
    );

    let (p2, _) = split_by_op(&a.core, &a.waiter, SplitOrientation::Vertical);
    let (layout, _) = a.poll_panes(
        &format!("split pane {p2} of preview pane {p1} to have a theme"),
        |l, _| l.pane(p2).is_some_and(|b| b.theme.is_some()),
    );
    let theme = theme_of(&layout, p2);
    assert_eq!(
        theme,
        Some(PreviewTheme::Manuscript),
        "split pane {p2}, a new pane after Manuscript was chosen, must take Manuscript, but has \
         {theme:?}"
    );
    a.core.shutdown().expect("shutdown should be Ok");
    b.core.shutdown().expect("shutdown should be Ok");
}

/// PT4.
#[test]
fn a_pane_keeps_its_theme_across_a_link_and_a_source_switch() {
    let _lock = lock_store();
    a_pane_keeps_its_theme_across_a_link_and_a_source_switch_case(start_core_at);
}

/// PT4 through a session server.
#[test]
fn a_pane_keeps_its_theme_across_a_link_and_a_source_switch_through_server() {
    let _lock = lock_store();
    a_pane_keeps_its_theme_across_a_link_and_a_source_switch_case(start_served_at);
}

/// PT4's body, on a core `start` starts.
fn a_pane_keeps_its_theme_across_a_link_and_a_source_switch_case<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
) {
    let t = themed(start, PreviewTheme::Traditional);
    t.open("a.md");
    let (p1, win, a_src, _) = t.preview_active();
    t.set_theme(p1, PreviewTheme::Modern);
    write_default(PreviewTheme::Manuscript);

    let b = t.path("b.md");
    let b_src = t
        .core
        .preview_file(win, b.to_str().expect("a UTF-8 temp path"));
    assert!(
        b_src > 0 && b_src != a_src,
        "premise: preview_file of b.md answers b.md's bufnr, not a.md's {a_src}, but it answered \
         {b_src}"
    );
    let layout = poll_source(&t, p1, win, b_src, "b.md, as a followed link previews it");
    let theme = theme_of(&layout, p1);
    assert_eq!(
        theme,
        Some(PreviewTheme::Modern),
        "pane {p1}, previewing b.md by a link, must keep Modern, but has {theme:?}; Manuscript is \
         the stored default"
    );

    let back = t.core.preview_buffer(win, a_src);
    assert_eq!(
        back, a_src,
        "premise: preview_buffer of a.md's buffer {a_src} answers it"
    );
    let layout = poll_source(&t, p1, win, a_src, "a.md, by a source switch");
    let theme = theme_of(&layout, p1);
    assert_eq!(
        theme,
        Some(PreviewTheme::Modern),
        "pane {p1}, switched back to a.md, must keep Modern, but has {theme:?}"
    );

    assert_eq!(
        layout.active,
        Some(p1),
        "premise: pane {p1} is still active, so the split below is its own"
    );
    let (p2, _) = split_by_op(&t.core, &t.waiter, SplitOrientation::Vertical);
    let (layout, _) = t.poll_panes(
        &format!("split pane {p2} of preview pane {p1} to have a theme"),
        |l, _| l.pane(p2).is_some_and(|b| b.theme.is_some()),
    );
    let (kept, new) = (theme_of(&layout, p1), theme_of(&layout, p2));
    assert_eq!(
        (kept, new),
        (Some(PreviewTheme::Modern), Some(PreviewTheme::Manuscript)),
        "after a split, pane {p1} must keep Modern and new pane {p2} take the default, \
         Manuscript; they are {kept:?} and {new:?}"
    );
    t.core.shutdown().expect("shutdown should be Ok");
}

/// Polls until window `win` previews source `src` and is still pane `pane`'s, and returns the
/// layout. `what` names the document and how it got there.
fn poll_source<C: CoreApi>(
    t: &Themed<C>,
    pane: PaneId,
    win: i64,
    src: i64,
    what: &str,
) -> Arc<PaneLayout> {
    let (layout, _) = t.poll_panes(
        &format!("premise: window {win}, still pane {pane}'s, to preview {what}, source {src}"),
        |l, previews| {
            previews.get(&win) == Some(&src) && l.pane(pane).is_some_and(|b| b.win == win)
        },
    );
    layout
}

/// PT5.
#[test]
fn a_pane_keeps_its_theme_back_in_its_source_and_previewing_again() {
    let _lock = lock_store();
    a_pane_keeps_its_theme_back_in_its_source_and_previewing_again_case(start_core_at);
}

/// PT5 through a session server.
#[test]
fn a_pane_keeps_its_theme_back_in_its_source_and_previewing_again_through_server() {
    let _lock = lock_store();
    a_pane_keeps_its_theme_back_in_its_source_and_previewing_again_case(start_served_at);
}

/// PT5's body, on a core `start` starts.
fn a_pane_keeps_its_theme_back_in_its_source_and_previewing_again_case<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
) {
    let t = themed(start, PreviewTheme::Traditional);
    t.open("a.md");
    let (p1, win, src, _) = t.preview_active();
    t.set_theme(p1, PreviewTheme::Modern);
    write_default(PreviewTheme::Manuscript);

    let edited = t.core.edit_source();
    assert_eq!(
        edited, src,
        "premise: edit_source answers the source's bufnr {src}"
    );
    let (layout, _) = editing(&t, p1, win);
    let theme = theme_of(&layout, p1);
    assert_eq!(
        theme,
        Some(PreviewTheme::Modern),
        "pane {p1}, back in its source, must keep Modern while it edits, but has {theme:?}"
    );

    let again = t.core.open_preview();
    assert!(
        again > 0,
        "premise: open_preview on the source answers its preview's bufnr, but it answered \
         {again}"
    );
    poll_source(&t, p1, win, src, "a.md again");
    let layout = sync_settle(&t.core, &t.waiter, SETTLE);
    let theme = theme_of(&layout, p1);
    assert_eq!(
        theme,
        Some(PreviewTheme::Modern),
        "pane {p1}, previewing again, must keep its own Modern, but has {theme:?}; Manuscript is the \
         stored default"
    );
    t.core.shutdown().expect("shutdown should be Ok");
}

/// Polls until window `win` previews nothing and is still pane `pane`'s.
fn editing<C: CoreApi>(
    t: &Themed<C>,
    pane: PaneId,
    win: i64,
) -> (Arc<PaneLayout>, BTreeMap<i64, i64>) {
    t.poll_panes(
        &format!("premise: window {win}, still pane {pane}'s, to edit its source"),
        |l, previews| !previews.contains_key(&win) && l.pane(pane).is_some_and(|b| b.win == win),
    )
}

/// PT6.
#[test]
fn the_preview_theme_commands_set_the_focused_preview_pane() {
    let _lock = lock_store();
    the_preview_theme_commands_set_the_focused_preview_pane_case(start_core_at);
}

/// PT6 through a session server.
#[test]
fn the_preview_theme_commands_set_the_focused_preview_pane_through_server() {
    let _lock = lock_store();
    the_preview_theme_commands_set_the_focused_preview_pane_case(start_served_at);
}

/// PT6's body, on a core `start` starts.
fn the_preview_theme_commands_set_the_focused_preview_pane_case<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
) {
    let t = themed(start, PreviewTheme::Traditional);
    t.open("a.md");
    t.preview_active();
    let _ = t.core.drain_commands();

    for (ex, command, theme) in [
        (
            "WolfPreviewThemeManuscript",
            Command::PreviewThemeManuscript,
            PreviewTheme::Manuscript,
        ),
        (
            "WolfPreviewThemeModern",
            Command::PreviewThemeModern,
            PreviewTheme::Modern,
        ),
        (
            "WolfPreviewThemeTraditional",
            Command::PreviewThemeTraditional,
            PreviewTheme::Traditional,
        ),
    ] {
        ex_command(&t.core, ex);
        let mut drained = Vec::new();
        poll_until(
            &t.waiter,
            &format!(":{ex} to queue {command:?}; never means no such Ex-command runs it"),
            || {
                drained.extend(t.core.drain_commands());
                drained.clone()
            },
            |drained| drained.contains(&command),
        );
        let chosen = command.preview_theme();
        assert_eq!(
            chosen,
            Some(theme),
            "{command:?} must name {theme:?}, but preview_theme() answers {chosen:?}"
        );

        let pane = t.active();
        t.core.pane_op(PaneOp::SetTheme {
            pane,
            theme: chosen.unwrap_or_default(),
        });
        t.poll_published(
            pane,
            theme,
            &format!("the focused preview pane {pane} to be in {theme:?} after :{ex}"),
        );
        let default = stored_default();
        assert_eq!(
            default, theme,
            ":{ex} must store {theme:?} as the default, but the store reads {default:?}"
        );
    }
    t.core.shutdown().expect("shutdown should be Ok");
}

/// PT7.
#[test]
fn setting_the_theme_of_a_pane_that_is_no_preview_changes_nothing() {
    let _lock = lock_store();
    setting_the_theme_of_a_pane_that_is_no_preview_changes_nothing_case(start_core_at);
}

/// PT7 through a session server.
#[test]
fn setting_the_theme_of_a_pane_that_is_no_preview_changes_nothing_through_server() {
    let _lock = lock_store();
    setting_the_theme_of_a_pane_that_is_no_preview_changes_nothing_case(start_served_at);
}

/// PT7's body, on a core `start` starts.
fn setting_the_theme_of_a_pane_that_is_no_preview_changes_nothing_case<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
) {
    let t = themed(start, PreviewTheme::Traditional);
    t.open("a.md");
    let pane = t.active();
    t.core.pane_op(PaneOp::SetTheme {
        pane,
        theme: PreviewTheme::Modern,
    });
    let layout = sync_settle(&t.core, &t.waiter, SETTLE);
    let (theme, default) = (theme_of(&layout, pane), stored_default());
    assert_eq!(
        (theme, default),
        (None, PreviewTheme::Traditional),
        "Set Theme Modern on editor pane {pane}, which never previewed, must leave it with no \
         theme and the default Traditional; they are {theme:?} and {default:?}"
    );

    let (_, win, src, _) = t.preview_active();
    t.set_theme(pane, PreviewTheme::Manuscript);
    write_default(PreviewTheme::Traditional);
    let edited = t.core.edit_source();
    assert_eq!(
        edited, src,
        "premise: edit_source answers the source's bufnr {src}"
    );
    editing(&t, pane, win);
    t.core.pane_op(PaneOp::SetTheme {
        pane,
        theme: PreviewTheme::Modern,
    });
    let layout = sync_settle(&t.core, &t.waiter, SETTLE);
    let (theme, default) = (theme_of(&layout, pane), stored_default());
    assert_eq!(
        (theme, default),
        (Some(PreviewTheme::Manuscript), PreviewTheme::Traditional),
        "Set Theme Modern on pane {pane}, back in its source, must leave it in its Manuscript \
         and the default Traditional; they are {theme:?} and {default:?}"
    );
    t.core.shutdown().expect("shutdown should be Ok");
}

/// PT8.
#[test]
fn a_restored_preview_pane_takes_its_saved_theme_and_saves_it() {
    let _lock = lock_store();
    a_restored_preview_pane_takes_its_saved_theme_and_saves_it_case(start_core_at);
}

/// PT8 through a session server.
#[test]
fn a_restored_preview_pane_takes_its_saved_theme_and_saves_it_through_server() {
    let _lock = lock_store();
    a_restored_preview_pane_takes_its_saved_theme_and_saves_it_case(start_served_at);
}

/// A saved preview pane of `path` in `theme`.
fn preview(path: &Path, theme: PreviewTheme) -> Node {
    Node::Pane(Pane::Preview {
        path: path.to_str().expect("a UTF-8 temp path").to_owned(),
        scroll: None,
        theme,
    })
}

/// A saved pane as `(kind, file name, theme)`, the theme `None` for an edit pane.
fn saved_leaf(pane: &Pane) -> (&'static str, String, Option<PreviewTheme>) {
    let name = |path: &str| {
        Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    match pane {
        Pane::Edit { path, .. } => ("edit", name(path), None),
        Pane::Preview { path, theme, .. } => ("preview", name(path), Some(*theme)),
        Pane::Terminal { path, .. } => ("terminal", name(path), None),
    }
}

/// The leaves of a saved tree, depth first.
fn saved_leaves(node: &Node) -> Vec<(&'static str, String, Option<PreviewTheme>)> {
    match node {
        Node::Pane(pane) => vec![saved_leaf(pane)],
        Node::Layout(layout) => layout.children.iter().flat_map(saved_leaves).collect(),
    }
}

/// PT8's body, on a core `start` starts.
fn a_restored_preview_pane_takes_its_saved_theme_and_saves_it_case<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
) {
    let t = unsynced(start, PreviewTheme::Modern, &["a.md", "b.md", "c.md"]);
    let c = t.path("c.md");
    let root = Node::Layout(Layout {
        orientation: PaneOrientation::Vertical,
        weights: vec![0.25, 0.25, 0.5],
        children: vec![
            preview(&t.path("a.md"), PreviewTheme::Manuscript),
            preview(&t.path("b.md"), PreviewTheme::Traditional),
            Node::Pane(Pane::Edit {
                path: c.to_str().expect("a UTF-8 temp path").to_owned(),
                cursor: None,
                top_line: None,
                in_place: false,
                theme: PreviewTheme::Traditional,
            }),
        ],
    });
    t.core.restore_panes(&TabContent {
        root: Some(root),
        ..TabContent::default()
    });
    let (layout, _) = t.poll_panes(
        "the restore to end, Restored or Failed, with both preview leaves previewing",
        |l, previews| {
            l.restore == RestorePhase::Failed
                || (l.restore == RestorePhase::Restored
                    && l.leaves()
                        .iter()
                        .filter(|&&p| l.pane(p).is_some_and(|b| previews.contains_key(&b.win)))
                        .count()
                        == 2)
        },
    );
    assert_eq!(
        layout.restore,
        RestorePhase::Restored,
        "premise: the saved tab restores"
    );
    let layout = sync_settle(&t.core, &t.waiter, SETTLE);
    let leaves = layout.leaves();
    let themes: Vec<_> = leaves.iter().map(|&p| theme_of(&layout, p)).collect();
    assert_eq!(
        themes,
        [
            Some(PreviewTheme::Manuscript),
            Some(PreviewTheme::Traditional),
            None
        ],
        "the restored leaves {leaves:?}, previews of a.md and b.md and an edit of c.md, must \
         be in their saved Manuscript and Traditional and have no theme; they are {themes:?}, \
         where Modern is the stored default"
    );

    t.core.set_has_folder(true);
    let want = vec![
        ("preview", "a.md".to_owned(), Some(PreviewTheme::Manuscript)),
        (
            "preview",
            "b.md".to_owned(),
            Some(PreviewTheme::Traditional),
        ),
        ("edit", "c.md".to_owned(), None),
    ];
    poll_until(
        &t.waiter,
        &format!("the saved tab's leaves to be {want:?}, each preview in its pane's theme"),
        || {
            t.core.sync_panes();
            t.core
                .saved_tab()
                .and_then(|tab| tab.content.root)
                .map(|root| saved_leaves(&root))
        },
        |leaves| leaves.as_ref() == Some(&want),
    );
    t.core.shutdown().expect("shutdown should be Ok");
}
