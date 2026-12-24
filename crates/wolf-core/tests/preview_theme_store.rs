//! Tests of the stored default preview theme, `wolf_core::PreviewThemeStore`, against a real
//! SQLite database in a temp dir of each case's own (`specs/application-state.md` §1): what a
//! fresh store, a written one and a row naming no theme read, and a disabled store. No Neovim.
//!
//! | ID | Test |
//! | --- | --- |
//! | PS1 | [`a_fresh_store_reads_traditional`] |
//! | PS2 | [`the_last_written_theme_reads_back_through_another_store`] |
//! | PS3 | [`a_stored_name_no_theme_has_reads_traditional`] |
//! | PS4 | [`a_disabled_store_reads_traditional_after_a_write`] |

use wolf_core::{PreviewTheme, PreviewThemeStore};

/// The database the store's `preview_theme` table lives in, under the store's dir. Mirrored
/// because it is a private constant of wolf-core's `db.rs`.
const DB_NAME: &str = "wolf.sqlite";

/// PS1.
#[test]
fn a_fresh_store_reads_traditional() {
    let dir = tempfile::tempdir().expect("failed to create tempdir");
    let theme = PreviewThemeStore::open(dir.path()).read_default();
    assert_eq!(
        theme,
        PreviewTheme::Traditional,
        "a store with no default written must read Traditional, but reads {theme:?}"
    );
}

/// PS2.
#[test]
fn the_last_written_theme_reads_back_through_another_store() {
    let dir = tempfile::tempdir().expect("failed to create tempdir");
    let store = PreviewThemeStore::open(dir.path());
    store.write_default(PreviewTheme::Manuscript);
    store.write_default(PreviewTheme::Modern);

    let theme = PreviewThemeStore::open(dir.path()).read_default();
    assert_eq!(
        theme,
        PreviewTheme::Modern,
        "after Manuscript then Modern were written, a second store on the same dir must read \
         Modern, but reads {theme:?}. Manuscript means the second write did not replace the \
         first; Traditional means no write reached the file, or the name read back is lost"
    );
}

/// PS3.
#[test]
fn a_stored_name_no_theme_has_reads_traditional() {
    let dir = tempfile::tempdir().expect("failed to create tempdir");
    let store = PreviewThemeStore::open(dir.path());
    store.write_default(PreviewTheme::Modern);
    let premise = store.read_default();
    assert_eq!(
        premise,
        PreviewTheme::Modern,
        "premise: the store reads back the Modern it wrote, so the row below replaces a real one"
    );

    let conn = rusqlite::Connection::open(dir.path().join(DB_NAME))
        .expect("failed to open the store's database");
    let changed = conn
        .execute("UPDATE preview_theme SET name = 'gothic' WHERE id = 1", [])
        .expect("failed to rewrite the stored name");
    assert_eq!(changed, 1, "premise: the store's one row is rewritten");
    drop(conn);

    let theme = store.read_default();
    assert_eq!(
        theme,
        PreviewTheme::Traditional,
        "a stored name no theme has, 'gothic', must read Traditional, but reads {theme:?}"
    );
}

/// PS4.
#[test]
fn a_disabled_store_reads_traditional_after_a_write() {
    let store = PreviewThemeStore::disabled();
    store.write_default(PreviewTheme::Manuscript);
    let theme = store.read_default();
    assert_eq!(
        theme,
        PreviewTheme::Traditional,
        "a disabled store must keep nothing and read Traditional after a write, but reads \
         {theme:?}"
    );
}
