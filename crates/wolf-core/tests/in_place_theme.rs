//! Real-Neovim tests of the theme of a pane that edits in place
//! (`specs/pane-model.md#preview-themes`): such a pane takes the stored default at its first
//! page, keeps one theme from its edit-in-place page to a preview and back, and Set Theme and the
//! Preview Theme commands set its theme and the default; one whose window shows no Markdown
//! buffer shows no page, takes no theme and is left alone by Set Theme; and a restored edit pane
//! that edits in place takes the theme it was saved in, and is saved in its pane's theme.
//!
//! Every core of the binary reads the default theme from the binary's hermetic `wolf.sqlite`, so
//! each case holds [`STORE_LOCK`] for its whole run and writes the default before its core starts.
//! A case starts its core in a directory of its own holding `a.md`, `b.md`, `c.md` and `c.txt`. A
//! window shows an edit-in-place page while it has an entry in `Snapshot.in_place`.
//!
//! IT2 and IT5 run as `<name>` on a `WolfCore` in process and as `<name>_through_server` on a
//! `SessionClient`. The other cases run in process alone: what they assert of a client is what
//! the client relays unchanged of its server's layout, which those two cover, and the negative
//! checks of IT3 and IT6 settle on syncs a client does not make.
//!
//! ## Premises about the components
//!
//! - A pane turned in place on the startup buffer `Untitled.md` shows a page at once, so a case
//!   whose pane must show no page before it acts turns it in place with Edit in Place only then.
//!   IT1 asserts the window has no entry before Edit in Place.
//! - A window in place on `c.txt`, which is no Markdown buffer, has no entry in `Snapshot.in_place`.
//!   IT3 asserts it.
//! - A split of a pane that edits in place edits in place on the same file. IT2 and IT3 assert it.
//! - `open_preview` and Edit in Place from a preview change what a window shows and keep the
//!   window, and so its pane. IT4 asserts it.
//!
//! | ID | Test |
//! | --- | --- |
//! | IT1 | [`a_pane_that_edits_in_place_takes_the_default_at_its_first_page`] |
//! | IT2 | [`set_theme_sets_a_pane_that_edits_in_place_and_the_default_alone`] |
//! | IT3 | [`a_pane_in_place_with_no_page_takes_no_theme_and_set_theme_does_nothing`] |
//! | IT4 | [`a_pane_keeps_its_theme_from_its_page_to_a_preview_and_back`] |
//! | IT5 | [`a_restored_pane_that_edits_in_place_takes_its_saved_theme_and_saves_it`] |
//! | IT6 | [`a_lone_empty_pane_saved_in_place_gives_the_bound_pane_its_theme`] |
//! | IT7 | [`the_preview_theme_commands_set_an_active_pane_that_edits_in_place`] |

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use common::{
    ex_command, hermetic_state_dir, pane_edit_mode, pane_window, poll_until, split_by_op,
    start_core_at, start_served_at, sync_settle, turn_in_place, wait_first_pane, FlushWaiter,
    FLUSH_TIMEOUT,
};
use wolf_core::app_state::{Layout, Node, Pane, PaneOrientation, TabContent};
use wolf_core::{
    Command, CoreApi, EditMode, InputEvent, PaneId, PaneLayout, PaneOp, PreviewTheme,
    PreviewThemeStore, RestorePhase, SplitOrientation,
};

/// How long a change that must not happen is given to happen anyway.
const SETTLE: Duration = Duration::from_millis(1500);

/// Held for its whole run by every case, since every core of the binary reads the default from one
/// `wolf.sqlite`.
static STORE_LOCK: Mutex<()> = Mutex::new(());

/// Takes [`STORE_LOCK`], whether or not a case that held it panicked.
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

/// A core started in a directory holding `a.md`, `b.md`, `c.md` and `c.txt`.
struct Started<C> {
    core: C,
    waiter: FlushWaiter,
    /// Holds the core's working directory.
    _dir: tempfile::TempDir,
    cwd: PathBuf,
}

/// Writes the default `default`, builds the directory and starts a core in it by `start`, without
/// waiting for any pane.
fn unsynced<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
    default: PreviewTheme,
) -> Started<C> {
    write_default(default);
    let dir = tempfile::tempdir().expect("failed to create the temp dir");
    let cwd = std::fs::canonicalize(dir.path()).expect("failed to canonicalize the temp dir");
    for name in ["a.md", "b.md", "c.md", "c.txt"] {
        std::fs::write(
            cwd.join(name),
            format!("# Heading of {name}\n\nSome words.\n"),
        )
        .unwrap_or_else(|e| panic!("writing {name}: {e}"));
    }
    let (core, waiter) = start(cwd.clone());
    Started {
        core,
        waiter,
        _dir: dir,
        cwd,
    }
}

/// [`unsynced`], then waits for the core's first pane, and turns it in place when `on`.
fn started<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
    on: bool,
    default: PreviewTheme,
) -> Started<C> {
    let t = unsynced(start, default);
    let layout = wait_first_pane(&t.core, &t.waiter);
    if on {
        let pane = layout
            .active
            .expect("wait_first_pane returned only with an active first pane");
        turn_in_place(&t.core, &t.waiter, pane, "the first pane");
    }
    t
}

impl<C: CoreApi> Started<C> {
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

    /// The file name of the page window `win` shows in place, by its `Snapshot.in_place` entry;
    /// `None` while it has none.
    fn page_of(&self, win: i64) -> Option<String> {
        self.core
            .read_snapshot()
            .in_place
            .get(&win)
            .and_then(|page| page.source_path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
    }

    /// Advances the model and polls until `pane`, still bound to window `win`, has a theme while
    /// `win` shows the page of `name` in place. Returns the layout. `what` says why it should.
    fn poll_page(&self, pane: PaneId, win: i64, name: &str, what: &str) -> Arc<PaneLayout> {
        let (layout, _) = poll_until(
            &self.waiter,
            &format!(
                "window {win}, pane {pane}'s, to show {name} in place and the pane to have a \
                 theme ({what}); a page with no theme means the pane never took one"
            ),
            || {
                self.core.sync_panes();
                (self.core.pane_layout(), self.page_of(win))
            },
            |(layout, page)| {
                page.as_deref() == Some(name)
                    && layout
                        .pane(pane)
                        .is_some_and(|b| b.win == win && b.theme.is_some())
            },
        );
        layout
    }

    /// Opens `name` in the active pane, which edits in place, and polls until its window shows
    /// that page and the pane has a theme. Returns the pane, its window and the layout.
    fn open_in_place(&self, name: &str) -> (PaneId, i64, Arc<PaneLayout>) {
        self.open(name);
        let pane = self.active();
        let win = pane_window(&self.core.pane_layout(), pane);
        let layout = self.poll_page(pane, win, name, "it edits in place on a Markdown file");
        (pane, win, layout)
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

    /// Sends Set Theme for `pane` and polls until the published layout shows `theme` on it.
    fn set_theme(&self, pane: PaneId, theme: PreviewTheme) -> Arc<PaneLayout> {
        self.core.pane_op(PaneOp::SetTheme { pane, theme });
        self.poll_published(
            pane,
            theme,
            &format!(
                "pane {pane}, which edits in place, to be in {theme:?} after Set Theme; another \
                 theme means the op set none, or the wrong one"
            ),
        )
    }
}

/// Pane `pane`'s theme in `layout`. Panics when the layout binds no such pane.
fn theme_of(layout: &PaneLayout, pane: PaneId) -> Option<PreviewTheme> {
    layout
        .pane(pane)
        .unwrap_or_else(|| panic!("pane {pane} is bound to no window in {layout:?}"))
        .theme
}

/// IT1: a pane that has never shown a page takes the default stored when it first shows its
/// edit-in-place page, read then and not when its core started. In process alone, as the
/// module's doc says.
#[test]
fn a_pane_that_edits_in_place_takes_the_default_at_its_first_page() {
    let _lock = lock_store();
    let t = started(start_core_at, false, PreviewTheme::Traditional);
    t.open("a.md");
    let pane = t.active();
    let layout = sync_settle(&t.core, &t.waiter, SETTLE);
    let win = pane_window(&layout, pane);
    let before = (
        pane_edit_mode(&layout, pane),
        t.page_of(win),
        theme_of(&layout, pane),
    );
    assert_eq!(
        before,
        (Some(EditMode::Plain), None, None),
        "premise: pane {pane} on a.md is plain, its window {win} shows no page and the pane has \
         no theme; read (mode, page, theme)"
    );

    write_default(PreviewTheme::Modern);
    turn_in_place(&t.core, &t.waiter, pane, "on a.md");
    let layout = t.poll_page(pane, win, "a.md", "Edit in Place turned it in place");
    let theme = theme_of(&layout, pane);
    assert_eq!(
        theme,
        Some(PreviewTheme::Modern),
        "pane {pane} must take the default stored when it first shows a page, Modern, but has \
         {theme:?}; Traditional is the default stored when its core started"
    );
    t.core.shutdown().expect("shutdown should be Ok");
}

/// IT2.
#[test]
fn set_theme_sets_a_pane_that_edits_in_place_and_the_default_alone() {
    let _lock = lock_store();
    set_theme_sets_a_pane_that_edits_in_place_and_the_default_alone_case(start_core_at);
}

/// IT2 through a session server.
#[test]
fn set_theme_sets_a_pane_that_edits_in_place_and_the_default_alone_through_server() {
    let _lock = lock_store();
    set_theme_sets_a_pane_that_edits_in_place_and_the_default_alone_case(start_served_at);
}

/// IT2's body, on a core `start` starts: of two panes in place on `a.md`, Set Theme on one sets
/// its theme and the default, and leaves the other in its own.
fn set_theme_sets_a_pane_that_edits_in_place_and_the_default_alone_case<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
) {
    let t = started(start, true, PreviewTheme::Traditional);
    let (p1, _, layout) = t.open_in_place("a.md");
    assert_eq!(
        theme_of(&layout, p1),
        Some(PreviewTheme::Traditional),
        "premise: pane {p1}, in place on a.md, takes the stored default, Traditional"
    );
    let (p2, layout) = split_by_op(&t.core, &t.waiter, SplitOrientation::Vertical);
    let w2 = pane_window(&layout, p2);
    let layout = t.poll_page(p2, w2, "a.md", "a split of a pane in place on a.md");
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
        "Set Theme on pane {p1} must leave pane {p2}, in place beside it, in Traditional, but it \
         is in {other:?}"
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

/// IT3: a pane in place on `c.txt` shows no page, so it takes no theme, and Set Theme sets
/// neither it nor the default. Edit in Place runs on Markdown alone, so the pane is the split of
/// a pane turned in place on `a.md` and then opened on `c.txt`, a new pane that has shown no page.
/// In process alone, as the module's doc says.
#[test]
fn a_pane_in_place_with_no_page_takes_no_theme_and_set_theme_does_nothing() {
    let _lock = lock_store();
    let t = started(start_core_at, false, PreviewTheme::Traditional);
    t.open("a.md");
    let first = t.active();
    turn_in_place(&t.core, &t.waiter, first, "the first pane on a.md");
    t.open("c.txt");
    let (pane, layout) = split_by_op(&t.core, &t.waiter, SplitOrientation::Vertical);
    let win = pane_window(&layout, pane);
    let layout = sync_settle(&t.core, &t.waiter, SETTLE);
    let (mode, page) = (pane_edit_mode(&layout, pane), t.page_of(win));
    assert_eq!(
        (mode, page),
        (Some(EditMode::InPlace), None),
        "premise: pane {pane} on c.txt edits in place and its window {win} shows no page, since \
         c.txt is no Markdown buffer; read (mode, page)"
    );
    let theme = theme_of(&layout, pane);
    assert_eq!(
        theme, None,
        "pane {pane}, in place on c.txt and showing no page, must have no theme, but has \
         {theme:?}"
    );

    t.core.pane_op(PaneOp::SetTheme {
        pane,
        theme: PreviewTheme::Modern,
    });
    let layout = sync_settle(&t.core, &t.waiter, SETTLE);
    let (theme, default) = (theme_of(&layout, pane), stored_default());
    assert_eq!(
        (theme, default),
        (None, PreviewTheme::Traditional),
        "Set Theme Modern on pane {pane}, which shows no page, must leave it with no theme and \
         the default Traditional; they are {theme:?} and {default:?}"
    );
    t.core.shutdown().expect("shutdown should be Ok");
}

/// IT4: a pane in Manuscript keeps it from its edit-in-place page to a preview and back in
/// place, while the stored default is Modern. In process alone, as the module's doc says.
#[test]
fn a_pane_keeps_its_theme_from_its_page_to_a_preview_and_back() {
    let _lock = lock_store();
    let t = started(start_core_at, true, PreviewTheme::Traditional);
    let (pane, win, _) = t.open_in_place("a.md");
    t.set_theme(pane, PreviewTheme::Manuscript);
    write_default(PreviewTheme::Modern);

    let scratch = t.core.open_preview();
    assert!(
        scratch > 0,
        "premise: open_preview on a.md answers its preview's bufnr, but it answered {scratch}"
    );
    let (layout, _) = poll_until(
        &t.waiter,
        &format!(
            "window {win}, still pane {pane}'s, to preview a.md with the pane themed; a preview \
             with the theme None means the pane dropped its theme at the preview"
        ),
        || {
            t.core.sync_panes();
            let previewing = t.core.read_snapshot().previews.contains_key(&win);
            (t.core.pane_layout(), previewing)
        },
        |(l, previewing)| {
            *previewing
                && l.pane(pane)
                    .is_some_and(|b| b.win == win && b.theme.is_some())
        },
    );
    let theme = theme_of(&layout, pane);
    assert_eq!(
        theme,
        Some(PreviewTheme::Manuscript),
        "pane {pane}, previewing a.md after its edit-in-place page, must keep Manuscript, but has \
         {theme:?}; Modern is the stored default"
    );

    let changed = t.core.edit_in_place();
    assert!(
        changed,
        "premise: Edit in Place on the preview edits a.md in place, but it answered false"
    );
    t.poll_page(
        pane,
        win,
        "a.md",
        "Edit in Place returned it to its source in place",
    );
    let layout = sync_settle(&t.core, &t.waiter, SETTLE);
    let theme = theme_of(&layout, pane);
    assert_eq!(
        theme,
        Some(PreviewTheme::Manuscript),
        "pane {pane}, back in place on a.md, must keep Manuscript, but has {theme:?}; Modern is \
         the stored default"
    );
    t.core.shutdown().expect("shutdown should be Ok");
}

/// IT5.
#[test]
fn a_restored_pane_that_edits_in_place_takes_its_saved_theme_and_saves_it() {
    let _lock = lock_store();
    a_restored_pane_that_edits_in_place_takes_its_saved_theme_and_saves_it_case(start_core_at);
}

/// IT5 through a session server.
#[test]
fn a_restored_pane_that_edits_in_place_takes_its_saved_theme_and_saves_it_through_server() {
    let _lock = lock_store();
    a_restored_pane_that_edits_in_place_takes_its_saved_theme_and_saves_it_case(start_served_at);
}

/// A saved edit pane of `path`, in place when `in_place`, in `theme`.
fn edit(path: &Path, in_place: bool, theme: PreviewTheme) -> Node {
    Node::Pane(Pane::Edit {
        path: path.to_str().expect("a UTF-8 temp path").to_owned(),
        cursor: None,
        top_line: None,
        in_place,
        theme,
    })
}

/// A saved leaf as `(file name, in_place, theme)`; `None` for a pane that is no edit pane.
fn saved_edit(pane: &Pane) -> Option<(String, bool, PreviewTheme)> {
    match pane {
        Pane::Edit {
            path,
            in_place,
            theme,
            ..
        } => Some((
            Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            *in_place,
            *theme,
        )),
        Pane::Preview { .. } | Pane::Terminal { .. } => None,
    }
}

/// IT5's body, on a core `start` starts: of `Vertical[a.md in place in Modern, b.md in place in
/// Traditional, c.md plain]` under the default Manuscript, the in-place leaves take their saved
/// themes, the plain one none, and the saved tab holds each in its pane's theme. Leaf 1 is also
/// the in-place pane a tab saved before edit panes carried `theme` holds, Traditional being the
/// theme a missing one reads as (AS6).
fn a_restored_pane_that_edits_in_place_takes_its_saved_theme_and_saves_it_case<C: CoreApi>(
    start: impl FnOnce(PathBuf) -> (C, FlushWaiter),
) {
    let t = unsynced(start, PreviewTheme::Manuscript);
    let root = Node::Layout(Layout {
        orientation: PaneOrientation::Vertical,
        weights: vec![0.25, 0.25, 0.5],
        children: vec![
            edit(&t.path("a.md"), true, PreviewTheme::Modern),
            edit(&t.path("b.md"), true, PreviewTheme::Traditional),
            edit(&t.path("c.md"), false, PreviewTheme::Traditional),
        ],
    });
    t.core.restore_panes(&TabContent {
        root: Some(root),
        ..TabContent::default()
    });
    let (layout, _) = poll_until(
        &t.waiter,
        "the restore to end, Restored or Failed, with leaves 0 and 1 showing a.md and b.md in \
         place",
        || {
            t.core.sync_panes();
            let layout = t.core.pane_layout();
            let pages: Vec<Option<String>> = layout
                .leaves()
                .iter()
                .map(|&p| layout.pane(p).and_then(|b| t.page_of(b.win)))
                .collect();
            (layout, pages)
        },
        |(l, pages)| {
            l.restore == RestorePhase::Failed
                || (l.restore == RestorePhase::Restored
                    && pages.len() == 3
                    && pages[0].as_deref() == Some("a.md")
                    && pages[1].as_deref() == Some("b.md"))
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
            Some(PreviewTheme::Modern),
            Some(PreviewTheme::Traditional),
            None
        ],
        "the restored leaves {leaves:?}, a.md and b.md in place and c.md plain, must be in their \
         saved Modern and Traditional and have no theme; they are {themes:?}, where Manuscript \
         is the stored default, which an in-place leaf given no saved theme takes at its page"
    );

    t.core.set_has_folder(true);
    let want = vec![
        ("a.md".to_owned(), true, PreviewTheme::Modern),
        ("b.md".to_owned(), true, PreviewTheme::Traditional),
        ("c.md".to_owned(), false, PreviewTheme::Traditional),
    ];
    poll_until(
        &t.waiter,
        &format!(
            "the saved tab's leaves to be {want:?}, each (file, in_place, theme), the in-place \
             ones in their panes' themes"
        ),
        || {
            t.core.sync_panes();
            t.core
                .saved_tab()
                .and_then(|tab| tab.content.root)
                .map(|root| {
                    root.panes()
                        .into_iter()
                        .map(saved_edit)
                        .collect::<Option<Vec<_>>>()
                })
        },
        |leaves| leaves.as_ref() == Some(&Some(want.clone())),
    );
    t.core.shutdown().expect("shutdown should be Ok");
}

/// IT6: a saved tab whose root is one edit pane with no file, in place in Manuscript, rebuilds
/// nothing and gives the bound pane its saved mode and its theme. In process alone, as the
/// module's doc says.
#[test]
fn a_lone_empty_pane_saved_in_place_gives_the_bound_pane_its_theme() {
    let _lock = lock_store();
    let t = started(start_core_at, false, PreviewTheme::Traditional);
    let first = t.active();
    t.core.restore_panes(&TabContent {
        root: Some(edit(Path::new(""), true, PreviewTheme::Manuscript)),
        ..TabContent::default()
    });
    let layout = poll_until(
        &t.waiter,
        "the restore of a lone empty edit pane in place to end and the bound pane to have a mode",
        || {
            t.core.sync_panes();
            t.core.pane_layout()
        },
        |l| {
            matches!(l.restore, RestorePhase::Restored | RestorePhase::Failed)
                && pane_edit_mode(l, first).is_some()
        },
    );
    let seen = (
        layout.restore,
        layout.leaves(),
        pane_edit_mode(&layout, first),
    );
    assert_eq!(
        seen,
        (RestorePhase::Restored, vec![first], Some(EditMode::InPlace)),
        "premise: the lone empty edit pane rebuilds nothing, so the restore ends Restored with \
         the bound pane {first} alone, in its saved InPlace; read (phase, leaves, mode)"
    );
    let layout = sync_settle(&t.core, &t.waiter, SETTLE);
    let theme = theme_of(&layout, first);
    assert_eq!(
        theme,
        Some(PreviewTheme::Manuscript),
        "the bound pane {first} must take the lone pane's saved Manuscript, but has {theme:?}: \
         None means the restore gave it none and it showed no page, Traditional that it took the \
         stored default at its page"
    );
    t.core.shutdown().expect("shutdown should be Ok");
}

/// IT7: `:WolfPreviewThemeModern` queues its command, whose theme Set Theme applies to the
/// active pane, which edits in place, setting it and the default. In process alone, as the
/// module's doc says.
#[test]
fn the_preview_theme_commands_set_an_active_pane_that_edits_in_place() {
    let _lock = lock_store();
    let t = started(start_core_at, true, PreviewTheme::Traditional);
    let (pane, _, _) = t.open_in_place("a.md");
    let _ = t.core.drain_commands();

    let (ex, command) = ("WolfPreviewThemeModern", Command::PreviewThemeModern);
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
        Some(PreviewTheme::Modern),
        "premise: {command:?} names Modern, but preview_theme() answers {chosen:?}"
    );
    assert_eq!(
        t.active(),
        pane,
        "premise: pane {pane}, in place on a.md, is still the active pane"
    );
    t.core.pane_op(PaneOp::SetTheme {
        pane,
        theme: chosen.unwrap_or_default(),
    });
    t.poll_published(
        pane,
        PreviewTheme::Modern,
        &format!("the active pane {pane}, in place on a.md, to be in Modern after :{ex}"),
    );
    let default = stored_default();
    assert_eq!(
        default,
        PreviewTheme::Modern,
        ":{ex} must store Modern as the default, but the store reads {default:?}"
    );
    t.core.shutdown().expect("shutdown should be Ok");
}
