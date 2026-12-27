//! Table-driven tests for the application-state seam of `wolf_gnome::state_seam`: the launch plans
//! `restore_plans` makes of a saved `wolf_core::app_state::WindowState`
//! (`specs/application-state.md` §5), and the entries the save side builds of the live windows (§2
//! and §4), each window carrying its ID and each tab named by its core's ID, the schedule
//! `present_after` gives a restore's presents, and the size a new window takes (§7). The per-tab
//! extras are here too: the sidebar and drawer share each tab plans and hands its core, and when a
//! restored search runs. So are the launch's lack of a cap, and the saved tabs that opened no tab,
//! which `unopened_window` carries, `with_orphans` writes with the live windows and `without_tab`
//! gives up once a later attach opened one (§5). So are a saved tab on another machine, planned at
//! its directory with no check of this machine's disk, the tabs a launch leaves out when their
//! machine cannot be reached, and when a launch that opened no window opens the empty state; RT5
//! and RT8 share their ids with the Swift tests of `RestoreSeam`, and LR1 with those of
//! `SessionSeam`.
//!
//! Pure: no display, no Neovim and no filesystem. `is_dir` answers from a fixed list, so a
//! directory is "missing" by not being on it, and every expected value is written out by hand.
//! Tab ids are chosen so no id equals an index of the lists asserted on. Whether the coordinator
//! feeds these functions the live windows, and restores what they plan, is the two-window
//! restore smoke's question, in `smoke_headless/restore.rs`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use wolf_core::app_state::{
    Drawer, Frame, Node, Pane, Sidebar, SidebarMode, Tab, TabContent, TabEntry, Window,
    WindowEntry, WindowState,
};
use wolf_core::{SessionId, TabId as CoreTabId, WindowId as CoreWindowId};
use wolf_gnome::coordinator::WindowId;
use wolf_gnome::drawer::DrawerShare;
use wolf_gnome::search_panel::{SearchFields, SearchToggles};
use wolf_gnome::session_ui::TabSession;
use wolf_gnome::sidebar::SidebarPage;
use wolf_gnome::stacking::{StackingOrder, TabRecency};
use wolf_gnome::state_seam::{
    active_size, new_window_size, on_machine, opens_empty_state, plan_machines, present_after,
    restore_plans, restore_runs_search, restored_sidebar, sidebar_entry, unopened_window,
    window_entry, window_state, with_orphans, without_machines, without_tab, RestorePlan,
};
use wolf_gnome::tabs_ui::TabId;

/// The home directory every plan is made with. A directory, but never a project.
const HOME: &str = "/home/wolf-user";

/// Two saved project directories, both on [`is_dir`]'s list.
const DIR_A: &str = "/p/a";
const DIR_B: &str = "/p/b";

/// A saved directory that is not on [`is_dir`]'s list, so it reads as missing.
const GONE: &str = "/gone";

/// A process cwd on [`is_dir`]'s list that no saved tab holds.
const UNHELD: &str = "/q";

/// Three tab ids. None is 0, 1 or 2, so an index mistaken for an id shows.
const T10: TabId = TabId(10);
const T11: TabId = TabId(11);
const T12: TabId = TabId(12);

/// The directories that exist for these plans.
fn is_dir(path: &Path) -> bool {
    [HOME, DIR_A, DIR_B, UNHELD]
        .iter()
        .any(|dir| path == Path::new(dir))
}

/// A lone edit pane on `path`.
fn edit(path: &str) -> Node {
    Node::Pane(Pane::Edit {
        path: path.to_owned(),
        cursor: None,
        top_line: None,
        in_place: false,
        theme: wolf_core::PreviewTheme::Traditional,
    })
}

/// A saved tab at `directory` whose lone pane shows `<directory>/<marker>.md`, with the sidebar
/// preference `sidebar`.
fn saved_tab(directory: &str, marker: &str, sidebar: bool) -> Tab {
    Tab {
        id: CoreTabId::random(),
        directory: directory.to_owned(),
        content: TabContent {
            root: Some(edit(&format!("{directory}/{marker}.md"))),
            sidebar: Sidebar {
                visible: sidebar,
                ..Sidebar::default()
            },
            ..TabContent::default()
        },
    }
}

/// A frame of `width` by `height` with no position, as this front-end writes one.
fn frame(width: f64, height: f64) -> Frame {
    Frame {
        x: None,
        y: None,
        width,
        height,
    }
}

/// A saved window of `tabs` at `width` by 700, with `active_tab` and `minimized`.
fn saved_window(width: f64, active_tab: usize, minimized: bool, tabs: Vec<Tab>) -> Window {
    Window {
        id: CoreWindowId::random(),
        frame: frame(width, 700.0),
        active_tab,
        tabs,
        minimized,
    }
}

/// The plans of a desktop-launcher start, with no process cwd.
fn plans_of(windows: Vec<Window>) -> Vec<RestorePlan> {
    restore_plans(
        Some(&WindowState { windows }),
        None,
        Some(Path::new(HOME)),
        is_dir,
    )
}

/// The start directory of each plan's first tab, in plan order.
fn first_cwds(plans: &[RestorePlan]) -> Vec<PathBuf> {
    plans.iter().map(|plan| plan.tabs[0].cwd.clone()).collect()
}

/// G3a.
#[test]
fn every_tab_restores_at_its_own_directory() {
    let window = saved_window(
        1000.0,
        0,
        false,
        vec![
            saved_tab(DIR_A, "one", true),
            saved_tab(DIR_B, "two", false),
        ],
    );
    let plans = plans_of(vec![window.clone()]);
    assert_eq!(plans.len(), 1, "one saved window must plan one window");
    let tabs = &plans[0].tabs;
    let cwds: Vec<&Path> = tabs.iter().map(|tab| tab.cwd.as_path()).collect();
    assert_eq!(
        cwds,
        [Path::new(DIR_A), Path::new(DIR_B)],
        "each tab must start at its own saved directory. [/p/a, /p/a] means every tab starts at \
         the window's first tab's directory, which the per-tab Neovim model does not need; one \
         entry means a tab was dropped"
    );
    let empties: Vec<bool> = tabs.iter().map(|tab| tab.empty).collect();
    assert_eq!(
        empties,
        [false, false],
        "both directories exist, so neither tab may open in the empty state"
    );
    let saved: Vec<Option<&Tab>> = tabs.iter().map(|tab| tab.saved.as_ref()).collect();
    assert_eq!(
        saved,
        [Some(&window.tabs[0]), Some(&window.tabs[1])],
        "each tab plan must carry its saved tab, as saved, for its rebuild and its seed"
    );
    let sidebars: Vec<bool> = tabs.iter().map(|tab| tab.sidebar_visible).collect();
    assert_eq!(
        sidebars,
        [true, false],
        "each tab must restore its own saved sidebar preference. [true, true] or \
         [false, false] means the preference is read once per window"
    );
}

/// G3b.
#[test]
fn a_tab_whose_directory_is_missing_restores_as_an_empty_tab() {
    assert!(
        !is_dir(Path::new(GONE)),
        "premise: {GONE} must read as missing"
    );
    let window = saved_window(
        1000.0,
        0,
        false,
        vec![saved_tab(DIR_A, "one", true), saved_tab(GONE, "two", true)],
    );
    let plans = plans_of(vec![window.clone()]);
    let tabs = &plans[0].tabs;
    assert_eq!(
        tabs.len(),
        2,
        "both saved tabs must be planned, the missing one included"
    );
    assert!(
        tabs[1].empty,
        "the tab whose directory is missing must restore as an empty tab; it plans a folder at \
         {:?}, so the saved directory is used without the launch rule's existence check",
        tabs[1].cwd
    );
    assert_eq!(
        tabs[1].cwd,
        PathBuf::from(HOME),
        "an empty tab's Neovim must start at the home directory, as the launch rule's empty \
         state does"
    );
    assert_eq!(
        tabs[1].saved.as_ref(),
        Some(&window.tabs[1]),
        "the empty-restored tab must keep its saved tab, so it contributes that tab until its \
         own gather replaces it, and the missing directory's project state is left alone"
    );
    assert!(
        !tabs[0].empty && tabs[0].cwd == Path::new(DIR_A),
        "the tab whose directory exists must still restore as a folder at {DIR_A}; it plans \
         {:?} (empty: {}), so one missing directory emptied the whole window",
        tabs[0].cwd,
        tabs[0].empty
    );
}

/// G3c.
#[test]
fn the_saved_active_tab_is_planned() {
    let window = saved_window(
        1000.0,
        1,
        false,
        vec![saved_tab(DIR_A, "one", true), saved_tab(DIR_A, "two", true)],
    );
    let plans = plans_of(vec![window]);
    assert_eq!(
        plans[0].active_tab, 1,
        "the window was saved with tab 1 active, so its plan must select tab 1. 0 means restore \
         always selects the first tab"
    );
}

/// G3d.
#[test]
fn an_out_of_range_active_tab_plans_the_first() {
    let window = saved_window(
        1000.0,
        9,
        false,
        vec![saved_tab(DIR_A, "one", true), saved_tab(DIR_A, "two", true)],
    );
    let plans = plans_of(vec![window]);
    assert_eq!(
        plans[0].active_tab, 0,
        "a saved active_tab of 9 names no tab of a two-tab window, so the plan must select tab \
         0; 9 means the index is passed through unclamped and the window selects nothing"
    );
}

/// G3e.
#[test]
fn windows_keep_saved_order_size_and_minimized() {
    let front = saved_window(1100.0, 0, false, vec![saved_tab(DIR_A, "one", true)]);
    let back = saved_window(900.0, 0, true, vec![saved_tab(DIR_B, "two", true)]);
    let plans = plans_of(vec![front, back]);
    assert_eq!(
        first_cwds(&plans),
        [PathBuf::from(DIR_A), PathBuf::from(DIR_B)],
        "the plans must follow the saved stacking order, frontmost first"
    );
    let sizes: Vec<Option<(i32, i32)>> = plans.iter().map(|plan| plan.window_size).collect();
    assert_eq!(
        sizes,
        [Some((1100, 700)), Some((900, 700))],
        "each plan must carry its own saved frame's size"
    );
    let minimized: Vec<bool> = plans.iter().map(|plan| plan.minimized).collect();
    assert_eq!(
        minimized,
        [false, true],
        "the second window was saved minimized and must be planned minimized. [false, false] \
         means restore drops the flag; [true, false] means it lands on the wrong window"
    );
}

/// G3f.
#[test]
fn a_terminal_launch_from_an_unheld_project_adds_a_window_in_front() {
    let window = saved_window(1000.0, 0, false, vec![saved_tab(DIR_A, "one", true)]);
    let plans = restore_plans(
        Some(&WindowState {
            windows: vec![window.clone()],
        }),
        Some(Path::new(UNHELD)),
        Some(Path::new(HOME)),
        is_dir,
    );
    assert_eq!(
        first_cwds(&plans),
        [PathBuf::from(UNHELD), PathBuf::from(DIR_A)],
        "a launch from {UNHELD}, which no saved tab holds, must add one window there in front \
         of the saved one. [/p/a] alone means the extra plan is never added and the launch \
         directory is not shown; [/q] alone means the saved window was replaced"
    );
    let fresh = &plans[0];
    assert_eq!(
        (
            fresh.tabs.len(),
            fresh.tabs[0].empty,
            fresh.tabs[0].saved.as_ref()
        ),
        (1, false, None),
        "the added window must hold one fresh folder tab with no saved tab to seed from \
         (tabs, empty, saved)"
    );
    assert_eq!(
        fresh.window_size, None,
        "the added window has no saved frame, so it opens at the default size"
    );
    assert_eq!(
        plans[1].tabs[0].saved.as_ref(),
        Some(&window.tabs[0]),
        "the saved window must still restore its saved tab behind the added one"
    );
}

/// G3g.
#[test]
fn a_terminal_launch_from_a_held_project_restores_as_saved() {
    let window = saved_window(1000.0, 0, false, vec![saved_tab(DIR_A, "one", true)]);
    let plans = restore_plans(
        Some(&WindowState {
            windows: vec![window.clone()],
        }),
        Some(Path::new(DIR_A)),
        Some(Path::new(HOME)),
        is_dir,
    );
    assert_eq!(
        plans.len(),
        1,
        "a launch from {DIR_A}, which a saved tab holds, must restore the session exactly as \
         saved; {} plans means a window was added for a directory already open",
        plans.len()
    );
    assert_eq!(
        plans[0].tabs[0].saved.as_ref(),
        Some(&window.tabs[0]),
        "the one plan must be the saved window, with its saved tab"
    );
}

/// G3h.
#[test]
fn a_saved_window_with_no_tabs_is_dropped() {
    let hollow = saved_window(1100.0, 0, false, Vec::new());
    let window = saved_window(900.0, 0, false, vec![saved_tab(DIR_B, "two", true)]);
    let plans = plans_of(vec![hollow, window]);
    assert_eq!(
        first_cwds(&plans),
        [PathBuf::from(DIR_B)],
        "a saved window with no tabs has nothing to restore and must be dropped, leaving the \
         window at {DIR_B}. Two plans means the tab-less window got a fresh tab of its own"
    );
    assert_eq!(
        plans[0].window_size,
        Some((900, 700)),
        "the remaining plan must be the second saved window, at its own size"
    );
}

/// A core tab ID per [`TabId`], so each tab's entry names a distinct core tab.
fn core_id(tab: TabId) -> CoreTabId {
    CoreTabId::parse(&format!("00000000-0000-4000-8000-{:012}", tab.0))
        .expect("a well-formed tab ID")
}

/// A window's live tab `tab`, as the save side lists it: with its core's tab ID.
fn live_tab(tab: TabId) -> (TabId, CoreTabId) {
    (tab, core_id(tab))
}

/// Recency over [`T10`], [`T11`], [`T12`] with `first` the most recent and the rest in order.
fn recency_from(first: usize) -> TabRecency {
    TabRecency::seeded(&[T10, T11, T12], first)
}

/// G4a.
#[test]
fn the_active_tab_is_the_selected_tab() {
    let tabs = vec![live_tab(T10), live_tab(T12)];
    let (window, _) = window_entry(
        1000,
        700,
        CoreWindowId::random(),
        tabs,
        Some(T12),
        &recency_from(0),
    )
    .expect("a window with tabs must contribute");
    assert_eq!(
        window.active_tab, 1,
        "tab 12 is selected and is the window's second tab, so active_tab must be 1. 0 means \
         active_tab is always the first tab, or follows recency, where tab 10 leads"
    );
}

/// G4b.
#[test]
fn a_selected_tab_not_in_the_window_falls_back_to_the_most_recent() {
    let mut recency = recency_from(1);
    recency.select(T12);
    recency.select(T11);
    assert_eq!(
        recency.indices(&[T10, T11, T12]),
        vec![1, 2, 0],
        "premise: the recency must read 11, 12, 10"
    );
    let tabs = vec![live_tab(T10), live_tab(T12)];
    let (window, _) = window_entry(1000, 700, CoreWindowId::random(), tabs, Some(T11), &recency)
        .expect("a window with tabs must contribute");
    assert_eq!(
        window.active_tab, 1,
        "the selected tab 11 is not among the window's tabs, so active_tab must be the most \
         recently selected of them, 12, at index 1. 0 means the fallback is the first tab"
    );
}

/// G4c.
#[test]
fn recency_is_written_as_indices_into_the_window_s_tabs() {
    let tabs = vec![live_tab(T10), live_tab(T12)];
    let (_, recency) = window_entry(
        1000,
        700,
        CoreWindowId::random(),
        tabs,
        Some(T12),
        &recency_from(2),
    )
    .expect("a window with tabs must contribute");
    assert_eq!(
        recency,
        vec![1, 0],
        "the recency 12, 10, 11 over the window's tabs [10, 12] must be written as [1, 0]: \
         indices into the window's tabs, most recent first, the absent 11 skipped. [0, 1] means \
         tab order is written instead"
    );
}

/// G4d.
#[test]
fn a_window_names_its_tabs_and_its_frame_has_no_position() {
    let tabs = vec![live_tab(T10), live_tab(T12)];
    let (window, _) = window_entry(
        1234,
        567,
        CoreWindowId::random(),
        tabs,
        Some(T10),
        &recency_from(0),
    )
    .expect("a window with tabs must contribute");
    assert_eq!(
        window.frame,
        frame(1234.0, 567.0),
        "the frame must carry the size given and no position, since a Wayland client is never \
         told its own; Some(0.0) for x or y would be read back as a real position"
    );
    assert_eq!(
        window.tabs,
        [TabEntry::Core(core_id(T10)), TabEntry::Core(core_id(T12))],
        "the window must name each of its tabs by its core's tab ID, in order; a saved tab means \
         the save side still writes the tab's content itself"
    );
    assert!(
        !window.minimized,
        "a window entry is never minimized; the stacking order sets that"
    );
}

/// N1.
#[test]
fn a_window_entry_carries_its_window_id() {
    let id = CoreWindowId::random();
    let tabs = vec![live_tab(T10), live_tab(T12)];
    let (window, _) = window_entry(1000, 700, id, tabs, Some(T10), &recency_from(0))
        .expect("a window with tabs must contribute");
    assert_eq!(
        window.id, id,
        "the entry must carry the window ID it was given, {id}; another ID means each commit \
         names the window anew, so a relaunch cannot keep it"
    );
}

/// N2.
#[test]
fn a_saved_window_plans_its_saved_id() {
    let front = saved_window(1100.0, 0, false, vec![saved_tab(DIR_A, "one", true)]);
    let back = saved_window(
        900.0,
        0,
        false,
        vec![
            saved_tab(DIR_B, "two", true),
            saved_tab(DIR_A, "three", true),
        ],
    );
    let plans = plans_of(vec![front.clone(), back.clone()]);
    let saved_ids: Vec<Option<CoreWindowId>> = plans.iter().map(|plan| plan.saved_id).collect();
    assert_eq!(
        saved_ids,
        [Some(front.id), Some(back.id)],
        "each saved window's plan must carry its saved ID, in saved order; None means the \
         restored window takes a fresh ID, so a relaunch does not keep it"
    );
    let tab_ids: Vec<Vec<Option<CoreTabId>>> = plans
        .iter()
        .map(|plan| {
            plan.tabs
                .iter()
                .map(|tab| tab.saved.as_ref().map(|saved| saved.id))
                .collect()
        })
        .collect();
    assert_eq!(
        tab_ids,
        [
            vec![Some(front.tabs[0].id)],
            vec![Some(back.tabs[0].id), Some(back.tabs[1].id)]
        ],
        "each tab plan's saved tab must carry its saved tab's ID, which the restored tab keeps"
    );

    let fresh = restore_plans(None, None, Some(Path::new(HOME)), is_dir);
    let fresh_ids: Vec<Option<CoreWindowId>> = fresh.iter().map(|plan| plan.saved_id).collect();
    assert_eq!(
        fresh_ids,
        [None],
        "with no saved state the one window planned has no saved ID; Some means a fresh window \
         is planned under an ID that was never saved"
    );
}

/// One window for the stacking cases, whose frame width and tab count encode `id`, so the
/// written order shows which window is where. Its recency lists its tabs last first, so each
/// window's list differs from every other's.
fn stacked(id: WindowId) -> (WindowId, WindowEntry, Vec<usize>) {
    let count = usize::from(id);
    let window = WindowEntry {
        id: CoreWindowId::random(),
        frame: frame(1000.0 + f64::from(id), 700.0),
        active_tab: 0,
        tabs: (0..count)
            .map(|tab| TabEntry::Core(core_id(TabId(u64::from(id) * 100 + tab as u64))))
            .collect(),
        minimized: false,
    };
    (id, window, (0..count).rev().collect())
}

/// The id each written window came from, read back from the frame [`stacked`] gave it.
fn written_ids(windows: &[WindowEntry]) -> Vec<f64> {
    windows
        .iter()
        .map(|window| window.frame.width - 1000.0)
        .collect()
}

/// G4e.
#[test]
fn windows_are_written_in_stacking_order() {
    let stacking = StackingOrder::seeded(&[(2, false), (3, false), (1, false)]);
    let (windows, recency) = window_state(vec![stacked(1), stacked(2), stacked(3)], &stacking)
        .expect("three windows must commit a window state");
    assert_eq!(
        written_ids(&windows),
        [2.0, 3.0, 1.0],
        "the windows must be written in stacking order, 2, 3, 1, frontmost first. 1, 2, 3 \
         means they are written in registry order, so the saved frontmost window is wrong"
    );
    assert_eq!(
        recency,
        [vec![1, 0], vec![2, 1, 0], vec![0]],
        "each window's recency must move with its window. Lists in input order mean the \
         recency no longer matches the window it belongs to"
    );
}

/// G4f.
#[test]
fn a_minimized_window_is_written_minimized_and_last() {
    let stacking = StackingOrder::seeded(&[(2, false), (3, true), (1, false)]);
    let (windows, _) = window_state(vec![stacked(1), stacked(2), stacked(3)], &stacking)
        .expect("three windows must commit a window state");
    assert_eq!(
        written_ids(&windows),
        [2.0, 1.0, 3.0],
        "the minimized window 3 must be written behind every window that is not"
    );
    let minimized: Vec<bool> = windows.iter().map(|window| window.minimized).collect();
    assert_eq!(
        minimized,
        [false, false, true],
        "window 3 is minimized and must be written so; [false, false, false] means the flag \
         is never written and restore cannot minimize it"
    );
}

/// G4g.
#[test]
fn no_window_commits_nothing() {
    assert_eq!(
        window_state(Vec::new(), &StackingOrder::default()),
        None,
        "with no window there is nothing to commit; Some of an empty state would overwrite a \
         saved session with no window at all"
    );
}

/// G4h.
#[test]
fn a_window_with_no_tab_contributes_nothing() {
    assert_eq!(
        window_entry(
            1000,
            700,
            CoreWindowId::random(),
            Vec::new(),
            Some(T10),
            &recency_from(0)
        ),
        None,
        "a window with no tab must contribute nothing; Some with no tabs is a window §2 does \
         not allow"
    );
}

/// A saved tab at [`DIR_A`] on `marker`, with `sidebar` and `drawer`.
fn saved_with(marker: &str, sidebar: Sidebar, drawer: Option<Drawer>) -> Tab {
    let mut tab = saved_tab(DIR_A, marker, sidebar.visible);
    tab.content.sidebar = sidebar;
    tab.content.drawer = drawer;
    tab
}

/// E5a to E5d.
#[test]
fn restore_plans_carry_each_tabs_sidebar_and_drawer_share() {
    let first = Sidebar {
        visible: true,
        mode: Some(SidebarMode::Search),
        query: Some("zz".to_owned()),
        case_sensitive: Some(true),
        use_regex: Some(false),
        all_files: None,
    };
    let window = saved_window(
        1000.0,
        0,
        false,
        vec![
            saved_with(
                "zero",
                first,
                Some(Drawer {
                    open: true,
                    share: 0.6,
                }),
            ),
            saved_with("one", Sidebar::default(), None),
            saved_with(
                "two",
                Sidebar::default(),
                Some(Drawer {
                    open: false,
                    share: f64::NAN,
                }),
            ),
        ],
    );
    let plans = plans_of(vec![window]);
    let tabs = &plans[0].tabs;
    assert_eq!(
        tabs.len(),
        3,
        "premise: all three saved tabs must be planned"
    );

    assert_eq!(
        tabs[0].sidebar_page,
        SidebarPage::Search,
        "tab 0 was saved on its Search page and must plan it; Files means the saved mode is not \
         read into the plan"
    );
    assert_eq!(
        tabs[0].search,
        SearchFields {
            query: "zz".to_owned(),
            toggles: SearchToggles {
                case_sensitive: true,
                use_regex: false,
                all_files: false,
            },
        },
        "tab 0 must plan its saved query and toggles, with the unsaved all-files toggle at the \
         panel's initial value. An empty query means the saved fields are not read into the plan; \
         regex true means the saved regex toggle is ignored"
    );
    assert_eq!(
        tabs[0].drawer_share.get(),
        0.6,
        "tab 0 was saved with a drawer share of 0.6 and must plan it; one third means the saved \
         share is not read into the plan, so every tab's drawer reopens at a new window's share"
    );

    assert_eq!(
        (tabs[1].sidebar_page, &tabs[1].search, tabs[1].drawer_share),
        (
            SidebarPage::Files,
            &SearchFields::default(),
            DrawerShare::new()
        ),
        "tab 1 was saved with a default sidebar and no drawer, so it must plan the Files page, \
         the panel's initial fields and a new share"
    );
    assert_eq!(
        tabs[2].drawer_share,
        DrawerShare::new(),
        "tab 2's saved share is NaN, which names no position, so it must plan a new share; \
         NaN kept means a corrupt saved share reaches the paned"
    );

    let fresh = restore_plans(None, None, Some(Path::new(HOME)), is_dir);
    let tab = &fresh[0].tabs[0];
    assert_eq!(
        (tab.sidebar_page, &tab.search, tab.drawer_share),
        (
            SidebarPage::Files,
            &SearchFields::default(),
            DrawerShare::new()
        ),
        "a launch with nothing saved must plan the Files page, the panel's initial fields and a \
         new share. Search means the fresh plan opens the sidebar on the search panel"
    );
}

/// E6a to E6d.
#[test]
fn sidebar_entry_and_restored_sidebar_round_trip() {
    let initial = SearchToggles::INITIAL;
    let files = sidebar_entry(true, SidebarPage::Files, &SearchFields::default());
    assert_eq!(
        files,
        Sidebar {
            visible: true,
            mode: Some(SidebarMode::Tree),
            query: None,
            case_sensitive: Some(initial.case_sensitive),
            use_regex: Some(initial.use_regex),
            all_files: Some(initial.all_files),
        },
        "a Files page with an empty field must write mode tree, no query and every toggle. \
         query Some(\"\") means an empty field is written as a query; mode None means the page \
         is not written"
    );

    let fields = SearchFields {
        query: "TODO".to_owned(),
        toggles: SearchToggles {
            case_sensitive: true,
            use_regex: false,
            all_files: true,
        },
    };
    let search = sidebar_entry(false, SidebarPage::Search, &fields);
    assert_eq!(
        search,
        Sidebar {
            visible: false,
            mode: Some(SidebarMode::Search),
            query: Some("TODO".to_owned()),
            case_sensitive: Some(true),
            use_regex: Some(false),
            all_files: Some(true),
        },
        "a hidden Search page with a query must write every field as given. visible true means \
         the preference is ignored; a toggle at its initial value means the field's toggles are \
         not read"
    );

    assert_eq!(
        restored_sidebar(&files),
        (SidebarPage::Files, SearchFields::default()),
        "the written Files sidebar must read back as the Files page and the initial fields"
    );
    assert_eq!(
        restored_sidebar(&search),
        (SidebarPage::Search, fields),
        "the written Search sidebar must read back as the Search page with its query and \
         toggles. Files means the saved mode is ignored on the way back"
    );
    assert_eq!(
        restored_sidebar(&Sidebar::default()),
        (SidebarPage::Files, SearchFields::default()),
        "a sidebar with nothing but its visibility must read as the Files page and the panel's \
         initial fields, regex on. Regex off means a missing toggle reads as false rather than \
         as the panel's initial value"
    );
}

/// E7a to E7c.
#[test]
fn a_restored_search_runs_only_on_a_search_page_with_a_query() {
    let cases = [
        (
            SidebarPage::Search,
            false,
            "zz",
            true,
            "a Search page with a query",
        ),
        (SidebarPage::Files, false, "zz", false, "the Files page"),
        (SidebarPage::Search, true, "zz", false, "an empty tab"),
        (SidebarPage::Search, false, "  ", false, "a query of spaces"),
        (SidebarPage::Search, false, "", false, "no query"),
    ];
    for (page, empty, query, want, what) in cases {
        assert_eq!(
            restore_runs_search(page, empty, query),
            want,
            "{what} ({page:?}, empty {empty}, query {query:?}) must {}run the restored search. \
             The Files row running means the page is not consulted; the empty row running means \
             a project-less tab searches its home directory; the spaces row running means the \
             query is not trimmed",
            if want { "" } else { "not " }
        );
    }
}

/// G7a. Input and output are in build order, backmost first; `Some(j)` waits for window `j`.
#[test]
fn restored_windows_present_backmost_first_each_after_the_one_behind() {
    assert_eq!(
        present_after(&[]),
        Vec::<Option<usize>>::new(),
        "no window has nothing to schedule"
    );
    assert_eq!(
        present_after(&[false]),
        [None],
        "a lone window must be presented at once; Some(0) waits on itself and never maps"
    );
    assert_eq!(
        present_after(&[false, false, false]),
        [None, Some(0), Some(1)],
        "each window must wait for the one built just before it, so the three map backmost \
         first. [None, None, Some(1)] is a burst of the back windows, which map in no promised \
         order; [None, Some(0), Some(0)] lets window 2 map before window 1"
    );
}

/// G7b.
#[test]
fn a_minimized_window_is_presented_at_once_and_nothing_waits_for_it() {
    assert_eq!(
        present_after(&[true, false, false]),
        [None, None, Some(1)],
        "a minimized backmost window must be presented at once, and window 1, the first not \
         minimized, must too; Some(0) for window 1 waits on a minimized window that may never \
         paint, which would keep every window in front of it unmapped"
    );
    assert_eq!(
        present_after(&[false, true, false]),
        [None, None, Some(0)],
        "the minimized window 1 must be presented at once, and window 2 must wait for window 0, \
         the nearest before it that is not minimized; Some(1) for window 2 waits on the \
         minimized window, and Some(0) for window 1 chains a minimized window"
    );
}

/// §7 G1a.
#[test]
fn a_new_window_keeps_its_stored_size() {
    assert_eq!(
        new_window_size(Some((1010, 690)), Some((900, 640))),
        Some((1010, 690)),
        "a window opened from a project state must keep that state's size (§6); (900, 640), the \
         active window's, means the active size wins over the stored one"
    );
}

/// §7 G2a.
#[test]
fn a_new_window_with_no_stored_size_takes_the_active_size() {
    assert_eq!(
        new_window_size(None, Some((900, 640))),
        Some((900, 640)),
        "a new window with no stored size must take the active window's (§7); None means it opens \
         at the default size, inheriting nothing"
    );
}

/// §7 G3a.
#[test]
fn a_new_window_with_no_active_window_opens_at_the_default_size() {
    assert_eq!(
        new_window_size(None, None),
        None,
        "with neither a stored nor an active size, the answer must be None, which leaves \
         `window::build`'s default size; Some means a fixed size of the seam's own replaces it"
    );
}

/// §7 G4a.
#[test]
fn the_active_size_is_the_frontmost_windows() {
    let stacking = StackingOrder::seeded(&[(7, false), (3, false)]);
    assert_eq!(
        active_size(&[(3, (800, 500)), (7, (1010, 690))], &stacking),
        Some((1010, 690)),
        "window 7 is in front, so its (1010, 690) is the active size; (800, 500) means the first \
         listed window is taken and the stacking order is ignored"
    );
}

/// §7 G4b and G4c.
#[test]
fn there_is_no_active_size_without_a_window_of_usable_size() {
    assert_eq!(
        active_size(&[], &StackingOrder::default()),
        None,
        "with no window there is no active size, so a new window keeps the default; Some means a \
         size is made up for a window that does not exist"
    );
    let stacking = StackingOrder::seeded(&[(7, false), (3, false)]);
    assert_eq!(
        active_size(&[(3, (800, 500)), (7, (0, 690))], &stacking),
        None,
        "the frontmost window 7 reports a zero width, the unset sentinel, so there is no usable \
         active size; Some((0, 690)) means the size skips `restored_window_size`, and \
         Some((800, 500)) means an unusable front window is passed over for the next"
    );
}

/// R1.
#[test]
fn every_saved_tab_is_planned_with_no_cap() {
    let dir = |window: usize, tab: usize| format!("/projects/w{window}/t{tab}");
    let window_of = |window: usize, count: usize, active_tab: usize| Window {
        id: CoreWindowId::random(),
        frame: frame(1280.0, 720.0),
        active_tab,
        tabs: (0..count)
            .map(|tab| saved_tab(&dir(window, tab), "note", true))
            .collect(),
        minimized: false,
    };
    let plans = restore_plans(
        Some(&WindowState {
            windows: vec![window_of(0, 20, 15), window_of(1, 3, 0)],
        }),
        None,
        Some(Path::new(HOME)),
        |_: &Path| true,
    );
    let counts: Vec<usize> = plans.iter().map(|plan| plan.tabs.len()).collect();
    assert_eq!(
        counts,
        [20, 3],
        "a saved window of 20 tabs and one of 3, each tab on its own directory, must plan every \
         tab; fewer means a cap still bounds a launch, and fewer plans that a window was dropped"
    );
    assert_eq!(
        plans[0].active_tab, 15,
        "the 20-tab window was saved with tab 15 active and must keep it; 0 means a truncation \
         reset the active tab"
    );
}

/// A saved window of tabs `A`, `B` and `C` on [`DIR_A`], sized 800 by 600, with tab 2 active and
/// not minimized, and its one plan.
fn three_tab_plan() -> (Window, RestorePlan) {
    let window = Window {
        id: CoreWindowId::random(),
        frame: frame(800.0, 600.0),
        active_tab: 2,
        tabs: vec![
            saved_tab(DIR_A, "a", true),
            saved_tab(DIR_A, "b", true),
            saved_tab(DIR_A, "c", true),
        ],
        minimized: false,
    };
    let mut plans = plans_of(vec![window.clone()]);
    assert_eq!(
        plans.len(),
        1,
        "premise: one saved window must plan one window"
    );
    (window, plans.remove(0))
}

/// O1.
#[test]
fn the_unopened_saved_tabs_of_a_plan_are_carried_as_one_window() {
    let (window, plan) = three_tab_plan();
    let [a, b, c] = [0, 1, 2].map(|index| window.tabs[index].clone());

    let partly = unopened_window(&plan, &[b.id])
        .expect("two of three saved tabs opened no tab, so a window must carry them");
    assert_ne!(
        partly.id, window.id,
        "the carried window of a plan whose tab B opened must take a fresh ID, since B's window \
         holds the saved ID {}; the saved ID means two written windows share it",
        window.id
    );
    assert_eq!(
        partly.tabs,
        [TabEntry::Saved(a.clone()), TabEntry::Saved(c.clone())],
        "the carried window must hold the saved tabs A and C that opened no tab, in planned order \
         and as saved; B present means an opened tab is written twice, and a missing one that a \
         saved tab is dropped from every later save"
    );
    assert_eq!(
        partly.active_tab, 1,
        "the saved active tab C is the carried window's second tab, so active_tab must be 1; 0 \
         means the active tab is not looked up among the carried tabs, 2 that the plan's index is \
         copied unmapped"
    );
    assert_eq!(
        (partly.frame, partly.minimized),
        (frame(800.0, 600.0), false),
        "the carried window must keep the plan's 800 by 600 size, with no position, and its \
         minimized flag (frame, minimized)"
    );

    let wholly =
        unopened_window(&plan, &[]).expect("no saved tab opened, so a window must carry all three");
    assert_eq!(
        (wholly.id, wholly.tabs, wholly.active_tab),
        (
            window.id,
            vec![
                TabEntry::Saved(a.clone()),
                TabEntry::Saved(b.clone()),
                TabEntry::Saved(c.clone())
            ],
            2
        ),
        "a plan none of whose saved tabs opened must be carried whole, under its saved ID and \
         with its saved active tab 2 (id, tabs, active_tab); a fresh ID means the window is \
         renamed on every launch that fails to open it"
    );

    assert_eq!(
        unopened_window(&plan, &[a.id, b.id, c.id]),
        None,
        "every saved tab opened, so nothing must be carried; Some means an opened tab is written \
         a second time as saved"
    );
}

/// A window entry with ID `id`, `tabs` tabs and `minimized`, its tabs core tabs from 40 on.
fn entry(id: CoreWindowId, tabs: u64, minimized: bool) -> WindowEntry {
    WindowEntry {
        id,
        frame: frame(1000.0, 700.0),
        active_tab: 0,
        tabs: (0..tabs)
            .map(|tab| TabEntry::Core(core_id(TabId(40 + tab))))
            .collect(),
        minimized,
    }
}

/// O2.
#[test]
fn orphans_merge_after_the_live_windows_of_their_minimized_flag() {
    let [l1, l2, p1, p2] = [(); 4].map(|()| CoreWindowId::random());
    let live = vec![entry(l1, 1, false), entry(l2, 2, true)];
    let orphans = [entry(p1, 2, false), entry(p2, 1, true)];
    let (windows, recency) = with_orphans(live, vec![vec![0], vec![1, 0]], &orphans);
    let order: Vec<CoreWindowId> = windows.iter().map(|window| window.id).collect();
    assert_eq!(
        order,
        [l1, p1, l2, p2],
        "the order must be the live window that is not minimized, then the orphan that is not, \
         then the minimized live window and the minimized orphan, where L1 is {l1}, L2 {l2}, P1 \
         {p1} and P2 {p2}. [L1, L2, P1, P2] means orphans are appended after every live window, \
         and a minimized window first that the minimized pass runs first"
    );
    assert_eq!(
        recency,
        [vec![0], vec![0, 1], vec![1, 0], vec![0]],
        "each live window's recency must move with it, and each orphan's must list its tabs in \
         order; a list in the wrong place means the recency no longer matches its window"
    );
}

/// RT5.
#[test]
fn a_saved_tab_on_another_machine_plans_a_folder_there() {
    let window = saved_window(
        1000.0,
        0,
        false,
        vec![
            saved_tab(GONE, "remote", true),
            saved_tab("", "blank", true),
        ],
    );
    let plans = plans_of(vec![window]);
    let planned = plans[0].tabs[0].clone();
    assert!(
        planned.empty && planned.cwd == Path::new(HOME),
        "premise: a saved tab on {GONE}, which this machine's is_dir refuses, must plan the empty \
         state at {HOME}; it plans {:?} (empty: {})",
        planned.cwd,
        planned.empty
    );
    let blank = plans[0].tabs[1].clone();
    assert_eq!(
        blank.saved.as_ref().map(|saved| saved.directory.as_str()),
        Some(""),
        "premise: the tab saved with no directory must keep its saved tab, so only its empty \
         directory can leave it as planned"
    );

    let x = SessionId::random();
    let mut remote = planned.clone();
    on_machine(&mut remote, "devbox", Some(x));
    assert_eq!(
        (
            remote.cwd.as_path(),
            remote.empty,
            remote.session,
            remote.machine.as_deref()
        ),
        (Path::new(GONE), false, TabSession::Start(x), Some("devbox")),
        "a saved tab whose reference names devbox and session {x} must plan a folder at its \
         saved {GONE}, which this machine need not hold, started there under its ID, as (cwd, \
         empty, session, machine). Empty or {HOME} means this machine's disk decided a path of \
         devbox; Running means a session no server may run is attached to; no machine that the \
         tab attaches on this machine"
    );

    let mut unsessioned = planned.clone();
    on_machine(&mut unsessioned, "devbox", None);
    assert_eq!(
        unsessioned, planned,
        "a reference that names no session must leave the planned tab as it was"
    );
    let mut blank_remote = blank.clone();
    on_machine(&mut blank_remote, "devbox", Some(x));
    assert_eq!(
        blank_remote, blank,
        "a tab saved with no directory must be left as planned; a change means devbox's tab was \
         planned at an empty path"
    );
}

/// RT8.
#[test]
fn launch_opens_the_empty_state_when_no_saved_window_opened() {
    let saved = plans_of(vec![saved_window(
        1000.0,
        0,
        false,
        vec![saved_tab(DIR_A, "one", true)],
    )]);
    assert_eq!(
        (opens_empty_state(&saved, 0), opens_empty_state(&saved, 1)),
        (true, false),
        "a launch of a saved window must open the empty state when no window opened and not when \
         one did, as (0 opened, 1 opened). false at 0 means the app is left with no window and \
         the tabs it left out are never tried again; true at 1 that an empty window shows beside \
         the restored one"
    );
    let fresh = restore_plans(None, None, Some(Path::new(HOME)), is_dir);
    assert_eq!(
        fresh.iter().map(|plan| plan.saved_id).collect::<Vec<_>>(),
        [None],
        "premise: a launch with nothing saved plans one window, with no saved ID"
    );
    assert!(
        !opens_empty_state(&fresh, 0),
        "a launch whose only plan is the empty state must not open it again when it failed; true \
         means a second try of the window that just failed"
    );
}

/// A saved window's plan of a tab on each of `tabs`, a directory and its machine, `None` for this
/// machine's, with `active_tab` active.
fn machine_plan(tabs: &[(&str, Option<&str>)], active_tab: usize) -> RestorePlan {
    let window = Window {
        id: CoreWindowId::random(),
        frame: frame(900.0, 600.0),
        active_tab,
        tabs: tabs
            .iter()
            .map(|(directory, _)| saved_tab(directory, "note", true))
            .collect(),
        minimized: false,
    };
    let mut plans = restore_plans(
        Some(&WindowState {
            windows: vec![window],
        }),
        None,
        Some(Path::new(HOME)),
        |_: &Path| true,
    );
    assert_eq!(plans.len(), 1, "premise: one saved window must plan one");
    let mut plan = plans.remove(0);
    for (tab, (_, machine)) in plan.tabs.iter_mut().zip(tabs) {
        tab.machine = machine.map(str::to_owned);
    }
    plan
}

/// The directory of each tab of `plan`, and its active tab.
fn cwds_and_active(plan: &RestorePlan) -> (Vec<&Path>, usize) {
    let cwds = plan.tabs.iter().map(|tab| tab.cwd.as_path()).collect();
    (cwds, plan.active_tab)
}

/// RG6.
#[test]
fn launch_leaves_out_the_tabs_of_a_machine_it_could_not_reach() {
    let [a, b, c, d] = ["/r/a", "/r/b", "/r/c", "/r/d"];
    let p1 = machine_plan(&[(a, None), (b, Some("devbox")), (c, Some("zeta"))], 1);
    let p2 = machine_plan(&[(d, Some("devbox"))], 0);
    let p3 = machine_plan(&[(b, Some("devbox")), (a, None), (c, None)], 1);
    assert_eq!(
        plan_machines(&[p1.clone(), p2.clone()]),
        ["devbox", "zeta"],
        "the machines a launch asks must be each machine of the plans' tabs once, in plan order; \
         devbox twice means one broker is asked once per tab"
    );

    let unreached = |machine: &str| BTreeSet::from([machine.to_owned()]);
    let rows = [
        ("P1 without zeta", &p1, "zeta", Some((vec![a, b], 1))),
        ("P1 without devbox", &p1, "devbox", Some((vec![a, c], 0))),
        ("P3 without devbox", &p3, "devbox", Some((vec![a, c], 0))),
        ("P2 without devbox", &p2, "devbox", None),
    ];
    for (case, plan, machine, want) in rows {
        let got = without_machines(plan, &unreached(machine));
        let got = got.as_ref().map(cwds_and_active);
        let want = want.map(|(cwds, active)| {
            let cwds: Vec<&Path> = cwds.into_iter().map(Path::new).collect();
            (cwds, active)
        });
        assert_eq!(
            got, want,
            "{case} must keep the tabs of every other machine and select the saved active tab \
             where it stays, else the first, as (cwds, active_tab), and plan no window when no \
             tab is left. A tab of {machine} kept means a launch opens a tab it could not reach; \
             an active tab off by one that the left-out tabs before it were counted; Some with no \
             tab a window with nothing in it"
        );
    }
}

/// LR1.
#[test]
fn a_tab_a_later_attach_opened_leaves_the_orphans() {
    let tabs: Vec<Tab> = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|marker| saved_tab(DIR_A, marker, false))
        .collect();
    let [a, b, c, d, e] = [0, 1, 2, 3, 4].map(|index| tabs[index].clone());
    let saved = |tab: &Tab| TabEntry::Saved(tab.clone());
    let first = WindowEntry {
        id: CoreWindowId::random(),
        frame: frame(1000.0, 700.0),
        active_tab: 2,
        minimized: false,
        tabs: [&a, &b, &c, &d].map(saved).to_vec(),
    };
    let second = WindowEntry {
        id: CoreWindowId::random(),
        frame: frame(900.0, 700.0),
        active_tab: 0,
        minimized: false,
        tabs: vec![saved(&e)],
    };
    let orphans = [first.clone(), second.clone()];

    let without_a = without_tab(&orphans, a.id);
    assert_eq!(
        without_a,
        [
            WindowEntry {
                active_tab: 1,
                tabs: [&b, &c, &d].map(saved).to_vec(),
                ..first.clone()
            },
            second.clone()
        ],
        "the orphans without the opened tab A must keep the first window with B C D and its \
         active tab C at index 1, and the second window as it was; A present means the opened \
         tab is written twice, an active tab of 2 that the active index was not moved with the \
         tabs before it, and a missing second window that a window holding no opened tab was \
         dropped"
    );

    assert_eq!(
        without_tab(&orphans, e.id),
        std::slice::from_ref(&first),
        "the orphans without the opened tab E must drop the second window, left with no tab, and \
         keep the first as it was; a second window with no tab is written as an empty window"
    );

    assert_eq!(
        without_tab(&orphans, CoreTabId::random()),
        orphans,
        "the orphans without a tab none of them holds must be unchanged"
    );
}
