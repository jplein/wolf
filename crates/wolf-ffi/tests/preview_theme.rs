//! Real-nvim integration test for the bridge to each pane's preview theme
//! (`specs/pane-model.md#preview-themes`): `FfiPaneLayout`'s `pane_themes`, `theme_names` and
//! `theme_titles` columns and its `default_theme`, `apply_preview_theme_command`,
//! `pane_set_theme`, and `FfiPushedBody::page`'s theme by name; and
//! `wolf_ffi_editor_cell_properties`, the editor's cells for a theme by name, and
//! `wolf_ffi_page_zoom`, the zoom of a theme's page by name.
//!
//! Every case with a core seeds the default in the binary's hermetic `wolf.sqlite` through
//! `wolf_core::PreviewThemeStore` and reads it back the same way, so each holds [`STORE_LOCK`].
//! A pane's entry in `pane_themes` is read at its index in `pane_ids`, never by literal handle.
//!
//! | ID | Test |
//! | --- | --- |
//! | W1 | [`a_preview_panes_theme_crosses_in_the_layout_columns`] |
//! | W2 | [`a_preview_theme_command_sets_the_active_preview_pane`] |
//! | W3 | [`preview_page_takes_the_theme_by_name`] |
//! | W4 | [`pane_set_theme_sets_the_pane_it_names`] |
//! | W5 | [`the_editor_cells_cross_by_theme_name`] |
//! | W6 | [`the_page_zoom_crosses_by_theme_name`] |

mod common;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::{
    poll_until, send_ex_command, start_attached, wait_for_current_file, wait_for_previews,
    wait_for_pushed_body, POLL_INTERVAL,
};
use wolf_core::markdown::{editor_cell_properties, page_zoom, preview_head};
use wolf_core::{PreviewTheme, PreviewThemeStore};
use wolf_ffi::{
    wolf_ffi_command_kind, wolf_ffi_editor_cell_properties, wolf_ffi_page_zoom, WolfCoreHandle,
};

/// Serializes the cases, each of which writes the default to the binary's one `wolf.sqlite`.
static STORE_LOCK: Mutex<()> = Mutex::new(());

/// How long a change that must not happen is given to happen anyway.
const SETTLE: Duration = Duration::from_millis(1000);

fn lock_store() -> MutexGuard<'static, ()> {
    STORE_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A store over the `wolf.sqlite` every core of this binary opens.
fn theme_store() -> PreviewThemeStore {
    PreviewThemeStore::open(&wolf_test_support::hermetic_state_dir())
}

/// Stores `theme` as the default and checks it reads back.
fn seed_default(theme: PreviewTheme) {
    theme_store().write_default(theme);
    assert_eq!(
        theme_store().read_default(),
        theme,
        "premise: the default written through PreviewThemeStore reads back as {theme:?}"
    );
}

/// Starts a core in a temp dir holding `a.md`, opens it and waits until it is current. Returns
/// the dir, kept until after `shutdown()`, and the handle.
fn start_on_a_md() -> (tempfile::TempDir, WolfCoreHandle) {
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::write(tmp.path().join("a.md"), "# Theme Heading\n\nSome words.\n")
        .expect("failed to write a.md");
    let handle = start_attached(tmp.path());
    send_ex_command(&handle, ":e a.md");
    wait_for_current_file(&handle, "a.md");
    (tmp, handle)
}

/// The active pane and its `pane_themes` entry, `None` when the layout binds no active pane.
fn active_theme(handle: &WolfCoreHandle) -> Option<(u64, String)> {
    let layout = handle.pane_layout();
    let active = layout.active();
    let index = layout.pane_ids().iter().position(|&id| id == active)?;
    let themes = layout.pane_themes();
    Some((active, themes.get(index)?.clone()))
}

/// Pane `pane`'s `pane_themes` entry, `None` when the layout binds no such pane.
fn theme_of(handle: &WolfCoreHandle, pane: u64) -> Option<String> {
    let layout = handle.pane_layout();
    let index = layout.pane_ids().iter().position(|&id| id == pane)?;
    layout.pane_themes().get(index).cloned()
}

/// Polls, syncing the model, until the active pane's entry is `want`.
fn poll_active_theme(handle: &WolfCoreHandle, want: &str, what: &str) -> (u64, String) {
    poll_until(
        &format!("the active pane's pane_themes entry to be {want:?}: {what}"),
        || {
            handle.sync_panes();
            active_theme(handle)
        },
        |entry| entry.as_ref().is_some_and(|(_, theme)| theme == want),
    )
    .expect("poll_until returned only once the active pane had an entry")
}

/// Previews the active source in place and returns its source bufnr.
fn preview_a_md(handle: &WolfCoreHandle) -> i64 {
    let src = handle.open_preview();
    assert!(
        src > 0,
        "premise: open_preview() on a.md answers a bufnr above 0, got {src}"
    );
    let previews = wait_for_previews(handle, "a preview of a.md", |p| {
        p.iter().any(|row| row.source_name() == "a.md")
    });
    previews
        .iter()
        .find(|row| row.source_name() == "a.md")
        .expect("wait_for_previews returned only once a.md had a row")
        .source_bufnr()
}

/// Syncs the model for [`SETTLE`], so a change that must not happen has its chance to.
fn settle(handle: &WolfCoreHandle) {
    let deadline = Instant::now() + SETTLE;
    while Instant::now() < deadline {
        handle.sync_panes();
        sleep(POLL_INTERVAL);
    }
    handle.sync_panes();
}

/// W1.
#[test]
fn a_preview_panes_theme_crosses_in_the_layout_columns() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let _lock = lock_store();
    seed_default(PreviewTheme::Modern);
    let (tmp, handle) = start_on_a_md();

    let (pane, before) = poll_until(
        "the active pane to be bound",
        || {
            handle.sync_panes();
            active_theme(&handle)
        },
        Option::is_some,
    )
    .expect("poll_until returned only once the active pane was bound");
    assert_eq!(
        before, "",
        "editor pane {pane}, which has never previewed, must cross with the empty theme name, \
         but its pane_themes entry is {before:?}"
    );
    assert_eq!(
        handle.pane_layout().default_theme(),
        "modern",
        "with no pane showing a page, the layout must cross the default core's first sync read, \
         Modern, by name; left is default_theme()"
    );

    preview_a_md(&handle);
    poll_active_theme(
        &handle,
        "modern",
        "a pane previewing for the first time takes the stored default, Modern; an entry that \
         stays empty means the column crosses no theme",
    );

    let layout = handle.pane_layout();
    let (names, titles) = (layout.theme_names(), layout.theme_titles());
    assert_eq!(
        (names.as_slice(), titles.as_slice()),
        (
            ["traditional", "modern", "manuscript"]
                .map(str::to_owned)
                .as_slice(),
            ["Traditional", "Modern", "Manuscript"]
                .map(str::to_owned)
                .as_slice()
        ),
        "the layout must cross every theme, Traditional first, by name and by display name; \
         left is theme_names() and theme_titles()"
    );

    handle.shutdown();
    drop(tmp);
}

/// W2.
#[test]
fn a_preview_theme_command_sets_the_active_preview_pane() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let _lock = lock_store();
    seed_default(PreviewTheme::Traditional);
    let (tmp, handle) = start_on_a_md();
    let modern = wolf_ffi_command_kind("preview_theme_modern".to_owned());
    let manuscript = wolf_ffi_command_kind("preview_theme_manuscript".to_owned());
    let zoom = wolf_ffi_command_kind("zoom_pane".to_owned());

    let (pane, _) = poll_active_theme(&handle, "", "premise: the editor pane is bound");
    handle.apply_preview_theme_command(modern);
    settle(&handle);
    let (entry, default) = (active_theme(&handle), theme_store().read_default());
    assert_eq!(
        (entry, default),
        (Some((pane, String::new())), PreviewTheme::Traditional),
        "Preview Theme: Modern on editor pane {pane} must leave its entry empty and the default \
         Traditional; left is the active pane's entry and the stored default"
    );

    preview_a_md(&handle);
    poll_active_theme(
        &handle,
        "traditional",
        "premise: the preview takes Traditional",
    );
    handle.apply_preview_theme_command(manuscript);
    let (entry, default) = (active_theme(&handle), theme_store().read_default());
    assert_eq!(
        (entry, default),
        (
            Some((pane, "manuscript".to_owned())),
            PreviewTheme::Manuscript
        ),
        "Preview Theme: Manuscript on preview pane {pane} must make its entry \"manuscript\" and \
         the default Manuscript at once; left is the active pane's entry and the stored default"
    );

    handle.apply_preview_theme_command(zoom);
    let (entry, default) = (active_theme(&handle), theme_store().read_default());
    assert_eq!(
        (entry, default),
        (
            Some((pane, "manuscript".to_owned())),
            PreviewTheme::Manuscript
        ),
        "apply_preview_theme_command with Zoom Pane's kind {zoom} must change neither pane \
         {pane}'s theme nor the default; left is the active pane's entry and the stored default"
    );

    handle.shutdown();
    drop(tmp);
}

/// W3.
#[test]
fn preview_page_takes_the_theme_by_name() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let _lock = lock_store();
    seed_default(PreviewTheme::Traditional);
    let (tmp, handle) = start_on_a_md();
    let src = preview_a_md(&handle);
    wait_for_pushed_body(&handle, src, "Theme Heading");

    let (manuscript, traditional) = (
        preview_head(PreviewTheme::Manuscript),
        preview_head(PreviewTheme::Traditional),
    );
    let page = handle
        .pushed_body(src)
        .page("manuscript".to_owned(), String::new());
    assert!(
        page.contains(manuscript),
        "the pushed body's page in \"manuscript\" must carry Manuscript's head; the page is {} bytes{}",
        page.len(),
        if page.contains(traditional) {
            " and carries Traditional's"
        } else {
            ""
        }
    );
    let unknown = handle
        .pushed_body(src)
        .page("gothic".to_owned(), String::new());
    assert!(
        unknown.contains(traditional) && !unknown.contains(manuscript),
        "the pushed body's page in \"gothic\", a name no theme has, must carry Traditional's head; the \
         page is {} bytes, with Traditional's head {} and Manuscript's {}",
        unknown.len(),
        unknown.contains(traditional),
        unknown.contains(manuscript)
    );

    handle.shutdown();
    drop(tmp);
}

/// W4. `pane_set_theme` sets the pane it names, never the active one, and the default with it;
/// a name no theme has changes nothing.
#[test]
fn pane_set_theme_sets_the_pane_it_names() {
    if common::nvim_bin_or_skip().is_none() {
        return;
    }
    let _lock = lock_store();
    seed_default(PreviewTheme::Traditional);
    let (tmp, handle) = start_on_a_md();
    send_ex_command(&handle, ":vsplit");
    poll_until(
        "premise: the :vsplit binds two panes",
        || {
            handle.sync_panes();
            handle.pane_layout().pane_grids()
        },
        |grids| grids.len() == 2 && grids.iter().all(|&grid| grid != 0),
    );

    preview_a_md(&handle);
    let (previewed, _) = poll_active_theme(
        &handle,
        "traditional",
        "premise: the preview takes the stored default, Traditional",
    );
    let other = handle
        .pane_layout()
        .pane_ids()
        .into_iter()
        .find(|&id| id != previewed)
        .expect("premise: the split binds a pane besides the preview");
    handle.pane_focus(other);
    poll_until(
        &format!("premise: pane_focus({other}) makes the editor pane active"),
        || {
            handle.sync_panes();
            handle.pane_layout().active()
        },
        |&active| active == other,
    );

    handle.pane_set_theme(previewed, "modern".to_owned());
    let (entry, default) = (theme_of(&handle, previewed), theme_store().read_default());
    assert_eq!(
        (entry, default),
        (Some("modern".to_owned()), PreviewTheme::Modern),
        "pane_set_theme({previewed}, \"modern\"), with editor pane {other} active, must make \
         preview pane {previewed}'s entry \"modern\" and the default Modern at once; left is \
         that pane's entry and the stored default, and \"traditional\" there means the call set \
         another pane or none"
    );

    handle.pane_set_theme(previewed, "gothic".to_owned());
    settle(&handle);
    let (entry, default) = (theme_of(&handle, previewed), theme_store().read_default());
    assert_eq!(
        (entry, default),
        (Some("modern".to_owned()), PreviewTheme::Modern),
        "pane_set_theme({previewed}, \"gothic\"), a name no theme has, must leave pane \
         {previewed} in Modern and the default Modern; left is that pane's entry and the stored \
         default"
    );

    handle.shutdown();
    drop(tmp);
}

/// W5. The editor's cells cross by theme name as core writes them for the theme: only to a
/// theme that reads them, and a name no theme has reads none.
#[test]
fn the_editor_cells_cross_by_theme_name() {
    let crossed = wolf_ffi_editor_cell_properties("manuscript".to_owned(), 13.0, 21.0);
    let core = editor_cell_properties(PreviewTheme::Manuscript, 13.0, 21.0);
    assert!(
        !crossed.is_empty() && crossed == core,
        "\"manuscript\" at 13 and 21 must cross core's Manuscript cells, {core:?}; it crossed \
         {crossed:?}, and empty means the name read as a theme that reads no cell"
    );
    for name in ["gothic", "traditional"] {
        let crossed = wolf_ffi_editor_cell_properties(name.to_owned(), 13.0, 21.0);
        assert_eq!(
            crossed, "",
            "{name:?}, a theme that reads no cell or a name no theme has, must cross no cell; \
             left is what crossed"
        );
    }
}

/// W6. The zoom of a page crosses by theme name as core answers it for the theme, and a name no
/// theme has reads as Traditional's. Each zoom is compared bit for bit.
#[test]
fn the_page_zoom_crosses_by_theme_name() {
    let scale = 1.25;
    assert_ne!(
        page_zoom(PreviewTheme::Manuscript, scale).to_bits(),
        page_zoom(PreviewTheme::Traditional, scale).to_bits(),
        "premise: core zooms Manuscript and Traditional apart at a font scale of {scale}, or no \
         name below tells one theme from another"
    );
    for (name, theme) in [
        ("traditional", PreviewTheme::Traditional),
        ("modern", PreviewTheme::Modern),
        ("manuscript", PreviewTheme::Manuscript),
        ("gothic", PreviewTheme::Traditional),
    ] {
        let crossed = wolf_ffi_page_zoom(name.to_owned(), scale);
        let core = page_zoom(theme, scale);
        assert_eq!(
            crossed.to_bits(),
            core.to_bits(),
            "{name:?} at a font scale of {scale} must cross core's zoom for {theme:?}, {core}, \
             but crossed {crossed}"
        );
    }
}
