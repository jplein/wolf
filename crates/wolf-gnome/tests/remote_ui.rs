//! Tests for the pure rules of a tab on another machine (`specs/application-state.md` §6): what
//! Open Remote Folder takes from its fields and Open File or Save As from a typed path, in
//! `wolf_gnome::remote_ui`, with their refusals and launch's toast for the machines it could not
//! reach; and the palette's Open Recent rows of every machine's folders, in
//! `wolf_gnome::palette`, with the action a row of another machine's folder takes.
//!
//! Pure: no display, no Neovim and no compositor. Every expected value is written out by hand.
//! RT6, RT7 and RT9 share their ids and texts with the Swift tests of `RemoteSeam` and
//! `RefusalSeam`. Whether the dialogs, the shell and the coordinator call these rules is a
//! person's check; `remote_tab.rs` runs the broker calls behind them.

use std::path::{Path, PathBuf};

use wolf_core::{PaletteRowKind, RecentFolder};
use wolf_gnome::palette::{open_recent_folders, palette_action_for, palette_rows, PaletteAction};
use wolf_gnome::remote_ui::{
    machines_not_reached, remote_folder, remote_folder_not_opened, typed_path, RemoteFolder,
    TYPED_PATH_REFUSED,
};

/// RT6.
#[test]
fn a_remote_folders_fields_are_trimmed_and_both_needed() {
    assert_eq!(
        remote_folder(" devbox\n", "\t~/project \n"),
        Some(RemoteFolder {
            machine: "devbox".to_owned(),
            path: "~/project".to_owned(),
        }),
        "a machine and a path typed with spaces, a tab and a pasted newline must open devbox's \
         ~/project; a space or newline left in either means a field was not trimmed, and None \
         that the fields were refused"
    );
    for (machine, path) in [("", "/p"), ("devbox", " \n")] {
        let got = remote_folder(machine, path);
        assert_eq!(
            got, None,
            "machine {machine:?} and path {path:?} must open nothing, since one is blank; it \
             answered {got:?}"
        );
    }
}

/// RT7.
#[test]
fn a_typed_path_is_absolute_or_relative_and_never_from_home() {
    for (typed, want) in [
        ("  /srv/a.md \n", "/srv/a.md"),
        ("notes/a.md", "notes/a.md"),
    ] {
        assert_eq!(
            typed_path(typed).as_deref(),
            Some(want),
            "the typed path {typed:?} must open {want:?}, trimmed; None means it was refused, and \
             a space or newline left that it was not trimmed"
        );
    }
    for typed in ["~/a.md", " "] {
        let got = typed_path(typed);
        assert_eq!(
            got, None,
            "the typed path {typed:?} must be refused: one from ~ opens a file named ~ under the \
             session's folder, and a blank one names nothing; it answered {got:?}"
        );
    }
}

/// RT9.
#[test]
fn launchs_toast_names_the_machines_it_could_not_reach() {
    assert_eq!(
        machines_not_reached(&[]),
        None,
        "a launch that reached every machine must show no toast; a text means every launch says \
         it left tabs out"
    );
    let met = ["zeta", "alpha", "mid"].map(str::to_owned);
    assert_eq!(
        machines_not_reached(&met).as_deref(),
        Some("Tabs not restored: could not reach alpha, mid, zeta; the next launch tries again"),
        "the toast must name the machines sorted, so the same machines read the same on every \
         launch; \"zeta, alpha, mid\" means they are named in the order launch met them"
    );
}

/// RG2.
#[test]
fn remote_refusals_name_the_machine_and_the_path() {
    assert_eq!(
        remote_folder_not_opened("devbox", "~/p", "boom"),
        "Remote folder not opened for devbox:~/p: boom",
        "Open Remote Folder's refusal must name the folder on its machine as devbox:~/p, then \
         why; a path with no machine leaves the user to guess which machine refused"
    );
    assert_eq!(
        TYPED_PATH_REFUSED, "File not opened: type a path from / or from the session's folder",
        "a refused typed path must read as macOS's RefusalSeam.typedPathRefused does"
    );
}

/// A folder of `machine`, `None` for this machine's, at `path`.
fn folder(machine: Option<&str>, path: &str) -> RecentFolder {
    RecentFolder {
        machine: machine.map(str::to_owned),
        path: path.to_owned(),
    }
}

/// Which of `folders` are of which machine, as `<machine> <path>` with `L` for this machine.
fn named(folders: &[RecentFolder]) -> Vec<String> {
    folders
        .iter()
        .map(|folder| {
            format!(
                "{} {}",
                folder.machine.as_deref().unwrap_or("L"),
                folder.path
            )
        })
        .collect()
}

/// A row of [`open_recent_offers_every_machines_folders_but_the_tabs_own`]: the case, the live
/// tab's directory and machine, and the folders offered.
type LiveRow<'a> = (&'a str, Option<&'a Path>, Option<&'a str>, [&'a str; 3]);

/// RG3. Only `/w/a` is a directory of this machine, so a folder of another machine kept at
/// `/w/b` shows that no folder of another machine is checked on this machine's disk.
#[test]
fn open_recent_offers_every_machines_folders_but_the_tabs_own() {
    let recorded = [
        folder(None, "/w/a"),
        folder(Some("devbox"), "/w/a"),
        folder(None, "/w/gone"),
        folder(Some("devbox"), "/w/b"),
        folder(None, "w/rel"),
        folder(Some("zeta"), "/w/a"),
    ];
    let is_dir = |path: &Path| path == Path::new("/w/a");
    let rows: [LiveRow<'_>; 2] = [
        (
            "a live tab of this machine on /w/a",
            Some(Path::new("/w/a")),
            None,
            ["devbox /w/a", "devbox /w/b", "zeta /w/a"],
        ),
        (
            "a live tab on devbox's /w/a",
            Some(Path::new("/w/a")),
            Some("devbox"),
            ["L /w/a", "devbox /w/b", "zeta /w/a"],
        ),
    ];
    for (case, live_cwd, live_machine, want) in rows {
        assert_eq!(
            named(&open_recent_folders(
                &recorded,
                live_cwd,
                live_machine,
                is_dir
            )),
            want,
            "from {case}, Open Recent must offer every recorded folder but the tab's own on its \
             machine, a missing one of this machine and a relative one, newest first. Another \
             machine's /w/a dropped means the tab's directory was matched on every machine; \
             this machine's /w/a dropped from devbox's tab the same; devbox /w/b dropped that a \
             folder of another machine was checked on this disk"
        );
    }
    assert_eq!(
        named(&open_recent_folders(&recorded, None, None, is_dir)),
        ["L /w/a", "devbox /w/a", "devbox /w/b", "zeta /w/a"],
        "with no live tab, Open Recent must offer this machine's existing absolute folder and \
         every other machine's, newest first"
    );
}

/// RG4.
#[test]
fn a_remote_recent_row_opens_its_folder_on_its_machine() {
    let devbox = folder(Some("devbox"), "/w/a");
    let zeta = folder(Some("zeta"), "/w/a");
    let folders = [folder(None, "/w/a"), devbox.clone(), zeta.clone()];
    let rows: Vec<_> = palette_rows(&folders, &[], &[], "", usize::MAX)
        .into_iter()
        .filter(|row| row.kind == PaletteRowKind::OpenRecent)
        .collect();
    let labels: Vec<&str> = rows.iter().map(|row| row.display.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Open Recent Folder: /w/a",
            "Open Recent Folder: devbox:/w/a",
            "Open Recent Folder: zeta:/w/a",
        ],
        "a row must show the folder's path on this machine and `<machine>:<path>` on another; \
         /w/a for devbox's means two machines' rows read alike"
    );
    let actions: Vec<PaletteAction> = rows
        .iter()
        .map(|row| {
            palette_action_for(
                row.kind,
                row.command,
                row.window_index,
                row.path.as_deref(),
                row.machine.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        actions,
        [
            PaletteAction::OpenRecentFolder(PathBuf::from("/w/a")),
            PaletteAction::OpenRemoteRecent(devbox),
            PaletteAction::OpenRemoteRecent(zeta),
        ],
        "this machine's /w/a must open as Open Folder and each other machine's as Open Remote \
         Folder of its own folder. OpenRecentFolder(\"/w/a\") for devbox's opens a folder of \
         this machine; OpenRemoteRecent of this machine's opens it over ssh; zeta's as \
         devbox's opens the wrong machine"
    );
    assert_eq!(
        palette_action_for(
            PaletteRowKind::SwitchWindow,
            None,
            Some(3),
            None,
            Some("devbox")
        ),
        PaletteAction::SwitchWindow(3),
        "a Switch to Window row must raise its window whatever machine it is handed; another \
         action means a row that is no recent folder was rewritten"
    );
}
