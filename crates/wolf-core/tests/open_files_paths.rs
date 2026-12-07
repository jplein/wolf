//! Real-nvim tests of the real paths in the Tier-1 open-file mirror
//! ([`wolf_core::WolfCore::open_files_for_tabpage`]): core resolves a listed buffer's real path
//! once, when its name first arrives, and a focus change resolves no listed buffer again, while a
//! buffer renamed to another name takes that name's real path.
//!
//! A re-resolution is made visible by retargeting symlinks after core has resolved them: a buffer
//! named by a link resolves to the link's first target, and a second resolution would give the
//! new one.
//!
//! ## Premises about Neovim
//!
//! Measured on the pinned Neovim, on macOS and Linux. Through `expand('%:p')`, the focus case
//! checks that a buffer listed and edited through a link is named by the link's path, before the
//! retarget, and the rename case checks that `:file b.txt` names the buffer by the link's path.
//!
//! - A buffer listed or edited through a link to a file is named by the link's path, not its
//!   target's, and a listed buffer first loaded after its link is retargeted keeps the link's
//!   name, as the focus case's `:bnext` loads its second buffer.
//! - `:file <link>` renames the current buffer to the link's path and fires `BufFilePost`, so the
//!   mirror gets the new name.
//!
//! The focus case lists only the links and never their targets, because `:badd` of a link to a
//! file another listed buffer already names adds no buffer.

mod common;

use std::fs;
use std::path::PathBuf;

use wolf_core::render::TabFiles;
use wolf_core::WolfCore;

/// How many buffers the focus case lists through links: the "many" listed buffers whose real
/// paths a focus change must not resolve again.
const LISTED: usize = 200;

/// The directory the focus case's links point into while core first resolves them.
const FIRST_TARGETS: &str = "one";

/// The directory the focus case retargets every link into once core has resolved them.
const RETARGETS: &str = "two";

/// The name of the focus case's `i`th link, and of its targets under [`FIRST_TARGETS`] and
/// [`RETARGETS`].
fn listed_name(i: usize) -> String {
    format!("f{i:04}.txt")
}

/// A fresh tempdir and its canonical path, the fixture root `T`, so the real paths asserted on
/// are the ones core resolves.
fn fixture_root() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("failed to create the fixture tempdir");
    let root = fs::canonicalize(dir.path()).expect("failed to canonicalize the fixture tempdir");
    (dir, root)
}

/// The mirror's entry for the core's current tabpage, read by the core's own accessors.
fn current_tab_files(core: &WolfCore) -> Option<TabFiles> {
    core.open_files_for_tabpage(core.current_tabpage())
}

/// The file name of the mirror's active path, or `None` when there is no entry or no active path.
fn active_file_name(tab: &Option<TabFiles>) -> Option<String> {
    tab.as_ref()?
        .active
        .as_ref()?
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

/// Neovim's full name for the current buffer, read through `expand('%:p')`.
fn current_buffer_name(core: &WolfCore) -> PathBuf {
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let values = common::probe_values(core, &["expand('%:p')"], &probe_dir.path().join("name"));
    PathBuf::from(&values[0])
}

/// A focus change with [`LISTED`] buffers listed through links resolves none of their real paths
/// again: once every link is retargeted, `:bnext` leaves the mirror on the first targets.
#[test]
fn a_focus_change_resolves_no_listed_buffer_again() {
    let (_dir, root) = fixture_root();
    let first = root.join(FIRST_TARGETS);
    let retargets = root.join(RETARGETS);
    fs::create_dir(&first).expect("failed to create the first targets' dir");
    fs::create_dir(&retargets).expect("failed to create the retargets' dir");
    for i in 0..LISTED {
        let name = listed_name(i);
        fs::write(first.join(&name), "one\n").expect("failed to write a first target");
        fs::write(retargets.join(&name), "two\n").expect("failed to write a retarget");
        std::os::unix::fs::symlink(first.join(&name), root.join(&name))
            .expect("failed to link a listed name to its first target");
    }

    let (core, waiter) = common::start_core_at(root.clone());
    common::ex_command(
        &core,
        &format!(
            "lua for i = 0, {} do vim.cmd.badd(string.format('f%04d.txt', i)) end",
            LISTED - 1
        ),
    );
    common::ex_command(&core, &format!("edit {}", listed_name(0)));

    let named = current_buffer_name(&core);
    assert_eq!(
        named,
        root.join(listed_name(0)),
        "premise: Neovim names a buffer edited through a link by the link's path; it named it \
         {named:?}, so the buffers are not named by the links and a re-resolution cannot show"
    );

    let first_paths: Vec<PathBuf> = (0..LISTED).map(|i| first.join(listed_name(i))).collect();
    let first_active = first.join(listed_name(0));
    common::poll_until(
        &waiter,
        "the mirror to resolve every listed link to its first target, with the edited one active",
        || current_tab_files(&core),
        |tab| {
            tab.as_ref().is_some_and(|tab| {
                tab.active.as_deref() == Some(first_active.as_path())
                    && first_paths.iter().all(|path| tab.files.contains(path))
            })
        },
    );

    for i in 0..LISTED {
        let link = root.join(listed_name(i));
        fs::remove_file(&link).expect("failed to remove a link to retarget it");
        std::os::unix::fs::symlink(retargets.join(listed_name(i)), &link)
            .expect("failed to retarget a link");
    }

    common::ex_command(&core, "bnext");
    let switched = common::poll_until(
        &waiter,
        "the mirror's active file to follow `:bnext` to the second listed buffer",
        || current_tab_files(&core),
        |tab| active_file_name(tab).as_deref() == Some(listed_name(1).as_str()),
    )
    .expect("the poll returned a mirror with an active file");

    let want_active = first.join(listed_name(1));
    assert_eq!(
        switched.active.as_deref(),
        Some(want_active.as_path()),
        "the active buffer's path after `:bnext` must be the real path resolved before the \
         retarget, {want_active:?}; it is {:?}. Under {RETARGETS:?} means core resolved a listed \
         buffer's real path again on a focus change; the link's own path means it did not \
         resolve the name at all",
        switched.active
    );

    let retargeted: Vec<&PathBuf> = switched
        .files
        .iter()
        .filter(|path| path.starts_with(&retargets))
        .collect();
    assert!(
        retargeted.is_empty(),
        "no listed buffer's path may be under {retargets:?} after `:bnext`: {} of the {} files \
         are, the first {:?}, so core resolved those listed buffers' real paths again on a \
         focus change",
        retargeted.len(),
        switched.files.len(),
        retargeted.first()
    );

    let kept = switched
        .files
        .iter()
        .filter(|path| path.starts_with(&first))
        .count();
    assert_eq!(
        kept,
        LISTED,
        "all {LISTED} listed links must keep their first targets' real paths after `:bnext`; \
         {kept} of the {} files are under {first:?}, the first other {:?}, so core resolved \
         listed buffers again on a focus change or dropped them from the mirror",
        switched.files.len(),
        switched.files.iter().find(|path| !path.starts_with(&first))
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A buffer renamed with `:file` to a link takes the link's real path, in the active path and in
/// the listed files.
#[test]
fn a_renamed_buffer_takes_its_new_real_path() {
    let (_dir, root) = fixture_root();
    fs::create_dir(root.join("one")).expect("failed to create one/");
    fs::create_dir(root.join("three")).expect("failed to create three/");
    fs::write(root.join("one").join("a.txt"), "a\n").expect("failed to write one/a.txt");
    let target = root.join("three").join("b.txt");
    fs::write(&target, "b\n").expect("failed to write three/b.txt");
    std::os::unix::fs::symlink(&target, root.join("b.txt")).expect("failed to link b.txt");

    let (core, waiter) = common::start_core_at(root.clone());
    common::ex_command(&core, "edit one/a.txt");
    let plain = root.join("one").join("a.txt");
    common::poll_until(
        &waiter,
        "the mirror's active path to be the plain file one/a.txt",
        || current_tab_files(&core),
        |tab| {
            tab.as_ref()
                .is_some_and(|tab| tab.active.as_deref() == Some(plain.as_path()))
        },
    );

    common::ex_command(&core, "file b.txt");
    let named = current_buffer_name(&core);
    assert_eq!(
        named,
        root.join("b.txt"),
        "premise: `:file b.txt` renames the buffer to the link's path; Neovim named it {named:?}, \
         so the rename does not go through the link and proves nothing about its resolution"
    );

    let renamed = common::poll_until(
        &waiter,
        "the mirror's active file to follow the rename to b.txt",
        || current_tab_files(&core),
        |tab| active_file_name(tab).as_deref() == Some("b.txt"),
    )
    .expect("the poll returned a mirror with an active file");

    assert_eq!(
        renamed.active.as_deref(),
        Some(target.as_path()),
        "the renamed buffer's active path must be its new name's real path {target:?}; it is \
         {:?}. The link's own path means core did not resolve the new name",
        renamed.active
    );
    assert!(
        renamed.files.contains(&target),
        "the listed files must hold the renamed buffer's real path {target:?}; they are {:?}",
        renamed.files
    );

    core.shutdown().expect("shutdown should be Ok");
}
