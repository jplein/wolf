//! Direct integration tests of the durable settings store (`wolf_core::SettingsStore`) against a
//! real SQLite database in a temporary directory: the edit-in-place setting's default, its
//! persistence across a reopen, a second connection reading what the first wrote, and the toggle.
//! No Neovim.
//!
//! Each case opens its stores on a `tempfile::TempDir` of its own, never on `state_dir()`, so no
//! case touches `WOLF_STATE_DIR` or another case's file.

use wolf_core::SettingsStore;

/// S1: a store on a fresh `wolf.sqlite` reads the edit-in-place setting as off.
#[test]
fn the_setting_starts_off() {
    let dir = tempfile::tempdir().expect("failed to create tempdir");
    let store = SettingsStore::open(dir.path());
    assert!(
        !store.edit_in_place(),
        "a fresh wolf.sqlite holds no edit-in-place row, so the setting must read off; it read on"
    );
}

/// S2: a write of either value survives dropping the store and opening another on the same
/// directory.
#[test]
fn a_write_persists_across_a_reopen() {
    let dir = tempfile::tempdir().expect("failed to create tempdir");
    for on in [true, false] {
        SettingsStore::open(dir.path()).set_edit_in_place(on);
        let reopened = SettingsStore::open(dir.path()).edit_in_place();
        assert_eq!(
            reopened, on,
            "after set_edit_in_place({on}) and a reopen, the setting must read {on}; it read \
             {reopened}"
        );
    }
}

/// S3: two stores open on one directory at once: each write of `a` is what `b` reads next, so
/// no store answers from a copy of an earlier read.
#[test]
fn a_second_connection_reads_the_firsts_write() {
    let dir = tempfile::tempdir().expect("failed to create tempdir");
    let a = SettingsStore::open(dir.path());
    let b = SettingsStore::open(dir.path());
    let first = b.edit_in_place();
    assert!(
        !first,
        "b's first read of a fresh wolf.sqlite must be off; it read on"
    );
    for on in [true, false] {
        a.set_edit_in_place(on);
        let read = b.edit_in_place();
        assert_eq!(
            read, on,
            "a set the setting to {on}, so b, open on the same wolf.sqlite all along, must read \
             {on}; it read {read}"
        );
    }
}

/// S4: the toggle flips the stored setting and answers the value after the flip.
#[test]
fn toggle_flips_and_answers_the_setting() {
    let dir = tempfile::tempdir().expect("failed to create tempdir");
    let store = SettingsStore::open(dir.path());
    for after in [true, false] {
        let answered = store.toggle_edit_in_place();
        let stored = SettingsStore::open(dir.path()).edit_in_place();
        assert_eq!(
            (answered, stored),
            (after, after),
            "the toggle from {} must answer {after} and leave a reopened store reading {after}; \
             it answered {answered} and the reopened store read {stored}",
            !after
        );
    }
}
