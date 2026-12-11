//! Table-driven tests for `wolf_gnome::open_request`, the seam that routes a request from
//! outside Wolf (`specs/cli-and-file-open.md` §3, §4 and §5.1): a `WOLF_SESSION_ID` a live tab
//! shows names the current tab, or the tab a file opens in, the frontmost window's active tab
//! when it is one of several and else the first by stacking and tab-bar order, and otherwise the
//! current tab is the frontmost window's active tab and a file goes to its project, which no tab
//! on another machine makes. A path of another machine goes to Open Remote Folder on the nearest
//! directory of that machine's tabs that contains it, else on its own directory.
//!
//! The R cases, RT4 and RF1 are those of
//! `crates/wolf-macos/Tests/WolfKeyMapTests/FileOpenSeamTests.swift` that a pure seam can hold.
//! Pure: no display and no Neovim. Window and tab ids equal no index, and every window list is
//! passed out of stacking order, so only the stacking puts the current tab right. The
//! directories exist on no host and no `.git` lies above them, so `project_directory` answers
//! from the open directories alone. Whether the coordinator feeds the seam its live tabs and acts
//! on the route is `smoke_headless/file_open.rs`'s question.

use std::collections::HashMap;
use std::path::PathBuf;

use wolf_core::{OpenTarget, SessionId};
use wolf_gnome::coordinator::WindowId;
use wolf_gnome::open_folder::LiveWindow;
use wolf_gnome::open_request::{current_tab, remote_route, route, RemoteRoute, Route, TabRef};
use wolf_gnome::stacking::{StackingOrder, TabRecency};
use wolf_gnome::tabs_ui::TabId;

/// The directories tabs are open on. None exists on any host.
const A: &str = "/wolf-open-request-test/alpha";
const B: &str = "/wolf-open-request-test/beta";
const C: &str = "/wolf-open-request-test/gamma";
const E: &str = "/wolf-open-request-test/epsilon";

/// The back window and the front one. Neither is 0 or 1, so an index mistaken for an id shows.
const BACK: WindowId = 7;
const FRONT: WindowId = 8;
/// A window id no live window has.
const GONE: WindowId = 9;

/// A live window `id` of `tabs` in page order, `selected` selected, its recency built by
/// selecting `selections` in order, so the last is the most recent.
fn live(
    id: WindowId,
    tabs: &[(u64, &str)],
    selected: Option<u64>,
    selections: &[u64],
) -> LiveWindow {
    let mut recency = TabRecency::default();
    for &t in selections {
        recency.select(TabId(t));
    }
    LiveWindow {
        id,
        tabs: tabs
            .iter()
            .map(|&(t, dir)| (TabId(t), dir.to_owned()))
            .collect(),
        selected: selected.map(TabId),
        recency,
        machines: HashMap::new(),
    }
}

/// The stacking that focuses `windows` in order, so the last is frontmost.
fn stacking(windows: &[WindowId]) -> StackingOrder {
    let mut order = StackingOrder::default();
    for &w in windows {
        order.focus(w);
    }
    order
}

/// The tabs and sessions most cases route over: the back window holds tab 11 on A, in the
/// background, and tab 12 on E, selected; the front window holds tab 21 on C and tab 22 on B,
/// 22 selected. The list puts the back window first.
struct Fixture {
    windows: Vec<LiveWindow>,
    stacking: StackingOrder,
    sessions: HashMap<TabRef, SessionId>,
    /// The session tab 11 shows.
    of_11: SessionId,
    /// A session no tab shows: an ended session, or one whose tabs have closed.
    unshown: SessionId,
    /// A session the map gives tab 99 of the back window, which that window does not hold.
    missing_tab: SessionId,
    /// A session the map gives tab 11 of a window that is not live, though tab 11 lives in
    /// another.
    missing_window: SessionId,
}

fn fixture() -> Fixture {
    let of_11 = SessionId::random();
    let of_22 = SessionId::random();
    let missing_tab = SessionId::random();
    let missing_window = SessionId::random();
    let sessions = HashMap::from([
        ((BACK, TabId(11)), of_11),
        ((FRONT, TabId(22)), of_22),
        ((BACK, TabId(99)), missing_tab),
        ((GONE, TabId(11)), missing_window),
    ]);
    Fixture {
        windows: vec![
            live(BACK, &[(11, A), (12, E)], Some(12), &[11, 12]),
            live(FRONT, &[(21, C), (22, B)], Some(22), &[21, 22]),
        ],
        stacking: stacking(&[BACK, FRONT]),
        sessions,
        of_11,
        unshown: SessionId::random(),
        missing_tab,
        missing_window,
    }
}

impl Fixture {
    fn route(&self, target: &OpenTarget, session: Option<SessionId>) -> Route {
        route(
            target,
            session,
            &self.windows,
            &self.sessions,
            &self.stacking,
        )
    }
}

/// The front window's selected tab, the current tab whenever no live tab shows the session.
const FRONT_ACTIVE: (WindowId, TabId) = (FRONT, TabId(22));

/// R1.
#[test]
fn an_activate_takes_the_frontmost_windows_selected_tab() {
    let f = fixture();
    assert_eq!(
        current_tab(&f.windows, &f.stacking),
        Some(FRONT_ACTIVE),
        "the current tab is the frontmost window's selected tab, 22 of window 8. Window 7's \
         tab 12 means the first window in list order was taken as frontmost"
    );
    assert_eq!(
        f.route(&OpenTarget::Activate, None),
        Route::Activate {
            current: Some(FRONT_ACTIVE)
        },
        "a bare `wolf` activates the frontmost window's selected tab, 22 of window 8. None means \
         the current tab is dropped; window 7 means list order decided the front"
    );
    assert_eq!(
        current_tab(&[], &StackingOrder::default()),
        None,
        "with no window there is no current tab"
    );
    assert_eq!(
        route(
            &OpenTarget::Activate,
            None,
            &[],
            &HashMap::new(),
            &StackingOrder::default()
        ),
        Route::Activate { current: None },
        "an activate with no window carries no current tab"
    );
}

/// R2.
#[test]
fn a_window_with_no_selected_tab_takes_its_most_recent_tab() {
    let back = live(BACK, &[(11, A)], Some(11), &[11]);
    let front = live(FRONT, &[(21, C), (22, B)], None, &[21, 22]);
    assert_eq!(
        current_tab(&[back, front], &stacking(&[BACK, FRONT])),
        Some((FRONT, TabId(22))),
        "with no selected tab, the frontmost window's active tab is its most recently selected, \
         22. Tab 21 means the first tab in page order was taken; None means a window with no \
         selected tab has no current tab"
    );
}

/// R3.
#[test]
fn a_directory_with_a_shown_session_takes_its_tab_as_current() {
    let f = fixture();
    assert_eq!(
        f.route(&OpenTarget::Directory(PathBuf::from(C)), Some(f.of_11)),
        Route::OpenFolder {
            directory: PathBuf::from(C),
            current: Some((BACK, TabId(11))),
        },
        "a directory sent from tab 11's terminal is Open Folder with tab 11, a background tab of \
         the back window, as the current tab. Tab 22 of window 8 means directories ignore the \
         session; tab 12 means the session's window was taken but not its tab"
    );
}

/// R4.
#[test]
fn a_session_no_live_tab_shows_is_handled_as_unset() {
    let f = fixture();
    let file = PathBuf::from(format!("{B}/notes.md"));
    let stale = [
        ("a session no tab shows", f.unshown),
        (
            "a session the map gives a tab its window does not hold",
            f.missing_tab,
        ),
        (
            "a session the map gives a window that is not live",
            f.missing_window,
        ),
    ];
    for (what, id) in stale {
        assert_eq!(
            f.route(&OpenTarget::Activate, Some(id)),
            Route::Activate {
                current: Some(FRONT_ACTIVE)
            },
            "an activate with {what} must take the frontmost window's selected tab, 22 of \
             window 8. Tab 99, or window 9, means the map was trusted without checking the live \
             windows"
        );
        assert_eq!(
            f.route(&OpenTarget::Directory(PathBuf::from(C)), Some(id)),
            Route::OpenFolder {
                directory: PathBuf::from(C),
                current: Some(FRONT_ACTIVE),
            },
            "a directory with {what} is handled as if none were set, so the current tab is \
             22 of window 8. Tab 99, or window 9, means the map was trusted without checking \
             the live windows"
        );
        assert_eq!(
            f.route(&OpenTarget::File(file.clone()), Some(id)),
            Route::OpenFileInProject {
                file: file.clone(),
                project: PathBuf::from(B),
                current: Some(FRONT_ACTIVE),
            },
            "a file with {what} goes to its project, B, as if none were set. OpenFile means \
             the session was taken as shown, or fell back to the current tab rather than to the \
             project"
        );
    }
}

/// R5 and SX18a: a file whose session a background tab shows opens in that tab.
#[test]
fn a_session_routes_a_file_to_the_tab_showing_it() {
    let f = fixture();
    let file = PathBuf::from(format!("{B}/notes.md"));
    assert_eq!(
        f.route(&OpenTarget::File(file.clone()), Some(f.of_11)),
        Route::OpenFile {
            file,
            tab: (BACK, TabId(11)),
        },
        "§5.1 rule 1: a file sent from tab 11 opens in tab 11, though it lies in B, open in tab \
         22. OpenFileInProject means the project was resolved ahead of the session"
    );
}

/// R6.
#[test]
fn a_file_without_a_shown_session_goes_to_its_project() {
    let outer = "/wolf-open-request-test/outer";
    let sub = "/wolf-open-request-test/outer/sub";
    let back = live(BACK, &[(31, sub), (32, "")], Some(32), &[31, 32]);
    let front = live(FRONT, &[(41, outer), (42, E)], Some(42), &[41, 42]);
    let file = PathBuf::from(format!("{sub}/deep/f.md"));
    assert_eq!(
        route(
            &OpenTarget::File(file.clone()),
            None,
            &[back, front],
            &HashMap::new(),
            &stacking(&[BACK, FRONT]),
        ),
        Route::OpenFileInProject {
            file,
            project: PathBuf::from(sub),
            current: Some((FRONT, TabId(42))),
        },
        "with tabs open on {outer} and {sub}, the nearest open directory containing the file is \
         {sub}, so it is the project, and the current tab is the front window's selected 42. A \
         project of / means route gave project_directory no open directories, so it fell back \
         to the file's nearest existing ancestor; {outer} means the farthest open directory won"
    );
}

/// SX18b: of two tabs of the frontmost window showing one session, the selected one, second in
/// page order, is the tab a file opens in.
#[test]
fn of_several_tabs_on_a_session_the_frontmost_active_one_wins() {
    let mut f = fixture();
    let shared = SessionId::random();
    f.sessions.insert((FRONT, TabId(21)), shared);
    f.sessions.insert((FRONT, TabId(22)), shared);
    let file = PathBuf::from(format!("{A}/notes.md"));
    assert_eq!(
        f.route(&OpenTarget::File(file.clone()), Some(shared)),
        Route::OpenFile {
            file,
            tab: FRONT_ACTIVE,
        },
        "tabs 21 and 22 of the front window show one session, and 22 is selected, so a file sent \
         with that session opens in 22. Tab 21 means the first in page order won over the \
         frontmost window's active tab"
    );
}

/// SX18d: a session the front window's active tab does not show goes to the first tab showing
/// it by the stacking order of windows, not by the list's order.
#[test]
fn a_session_no_front_tab_shows_goes_to_the_first_by_stacking() {
    const MIDDLE: WindowId = 10;
    let session = SessionId::random();
    let windows = vec![
        live(BACK, &[(11, A), (12, E)], Some(12), &[11, 12]),
        live(MIDDLE, &[(31, C), (32, E)], Some(31), &[32, 31]),
        live(FRONT, &[(21, C), (22, B)], Some(22), &[21, 22]),
    ];
    let sessions = HashMap::from([((BACK, TabId(11)), session), ((MIDDLE, TabId(32)), session)]);
    let file = PathBuf::from(format!("{B}/notes.md"));
    assert_eq!(
        route(
            &OpenTarget::File(file.clone()),
            Some(session),
            &windows,
            &sessions,
            &stacking(&[BACK, MIDDLE, FRONT]),
        ),
        Route::OpenFile {
            file,
            tab: (MIDDLE, TabId(32)),
        },
        "the session is shown by tab 11 of window 7, first in the list and last in stacking \
         order, and by tab 32 of window 10, second in stacking order after the front window 8, \
         which does not show it; the file opens in 32. Tab 11 means the list's order decided; \
         OpenFileInProject means only the front window's tabs were looked at"
    );
}

/// SX18c: a session no live tab shows is as if unset, so a file goes to its project with the
/// frontmost window's active tab as current.
#[test]
fn a_session_no_tab_shows_is_as_if_unset() {
    let f = fixture();
    let file = PathBuf::from(format!("{B}/notes.md"));
    assert_eq!(
        f.route(&OpenTarget::File(file.clone()), Some(f.unshown)),
        Route::OpenFileInProject {
            file,
            project: PathBuf::from(B),
            current: Some(FRONT_ACTIVE),
        },
        "a file sent with a session no tab shows goes to its project B with tab 22 of window 8 \
         current. OpenFile means a tab was taken as showing a session it does not show"
    );
}

/// RT4. The same tab of this machine makes its directory the file's project, so that directory
/// is the answer were the machine ignored, and `/`, the file's nearest existing ancestor, the
/// answer with it counted.
#[test]
fn a_tab_on_another_machine_is_no_project_for_a_file_from_outside() {
    let file = PathBuf::from(format!("{A}/sub/f.md"));
    let route_with = |machine: Option<&str>| {
        let mut back = live(BACK, &[(131, A)], Some(131), &[131]);
        if let Some(machine) = machine {
            back.machines.insert(TabId(131), machine.to_owned());
        }
        let front = live(FRONT, &[(141, E)], Some(141), &[141]);
        route(
            &OpenTarget::File(file.clone()),
            None,
            &[back, front],
            &HashMap::new(),
            &stacking(&[BACK, FRONT]),
        )
    };
    assert_eq!(
        route_with(None),
        Route::OpenFileInProject {
            file: file.clone(),
            project: PathBuf::from(A),
            current: Some((FRONT, TabId(141))),
        },
        "premise: a tab of this machine on {A} makes it the project of a file under it"
    );
    assert_eq!(
        route_with(Some("devbox")),
        Route::OpenFileInProject {
            file: file.clone(),
            project: PathBuf::from("/"),
            current: Some((FRONT, TabId(141))),
        },
        "with tab 131 on devbox's {A}, the file's project must be /, its nearest existing \
         ancestor, as if no tab of this machine contained it; {A} means a tab on another machine \
         was taken for this machine's"
    );
}

/// RF1. A path of machine `m1` routes as Open Remote Folder from the frontmost window's active
/// tab: a file to the nearest directory of an `m1` tab that contains it, by whole components,
/// else to its own directory, and a directory to itself. Tabs of `m2` and of this machine on a
/// nearer directory do not count, and an activate names no route.
#[test]
fn a_path_of_another_machine_routes_to_its_nearest_open_folder() {
    let mut back = live(
        BACK,
        &[(51, "/r/proj"), (52, "/r/proj/docs/sub")],
        Some(51),
        &[51],
    );
    back.machines.insert(TabId(51), "m1".to_owned());
    back.machines.insert(TabId(52), "m2".to_owned());
    let mut front = live(
        FRONT,
        &[
            (61, "/r/proj/docs"),
            (62, "/r/pro"),
            (63, "/r/proj/docs/sub"),
        ],
        Some(62),
        &[61, 63, 62],
    );
    front.machines.insert(TabId(61), "m1".to_owned());
    front.machines.insert(TabId(62), "m1".to_owned());
    let windows = [back, front];
    let order = stacking(&[BACK, FRONT]);
    let current = Some((FRONT, TabId(62)));
    let route_of = |target: OpenTarget| remote_route(&target, "m1", &windows, &order);

    let file_rows = [
        (
            "/r/proj/docs/sub/a.md",
            "/r/proj/docs",
            "m1's nearest folder containing it, past m1's /r/proj; /r/proj/docs/sub means a tab \
             of m2 or of this machine counted, /r/proj that the farthest folder won",
        ),
        (
            "/r/other/b.md",
            "/r/other",
            "its own directory, since no m1 tab contains it; the file itself means its directory \
             was not taken",
        ),
        (
            "/r/project/c.md",
            "/r/project",
            "its own directory; /r/proj or /r/pro means a folder was matched by a prefix of a \
             component",
        ),
    ];
    for (file, folder, why) in file_rows {
        assert_eq!(
            route_of(OpenTarget::File(PathBuf::from(file))),
            Some(RemoteRoute::OpenFile {
                file: PathBuf::from(file),
                folder: PathBuf::from(folder),
                current,
            }),
            "RF1: {file} on m1 must open in {folder}, {why}; current must be tab 62 of window 8"
        );
    }
    assert_eq!(
        route_of(OpenTarget::Directory(PathBuf::from("/r/x"))),
        Some(RemoteRoute::OpenFolder {
            directory: PathBuf::from("/r/x"),
            current,
        }),
        "RF1: the directory /r/x on m1 must be Open Remote Folder from tab 62 of window 8, the \
         frontmost window's selected tab; tab 51 means the first window in list order was taken"
    );
    assert_eq!(
        route_of(OpenTarget::Activate),
        None,
        "RF1: an activate names no path of m1, so it has no remote route"
    );
}
