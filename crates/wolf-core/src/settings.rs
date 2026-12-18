//! The durable settings in the `settings` table of `state_dir()/wolf.sqlite`, one row each by
//! name: the edit-in-place setting, which decides the mode an edit pane takes as it is made
//! (`specs/pane-model.md#edit-in-place`).
//!
//! Each machine's `wolf.sqlite` holds one value of each, which the application and every session
//! server on that machine share, and another process may change it at any time, so every read
//! takes the stored value and no handle keeps a copy (`specs/application-state.md#1-storage`).
//! The open, the table's versioning and the recovery of an unusable file are the shared ones of
//! `db.rs`; a failure reads as off and drops the write.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};

use crate::db::{Table, TablePolicy, TableSpec};

/// The store's table in `wolf.sqlite`.
pub(crate) static TABLE: TableSpec = TableSpec {
    name: "settings",
    version: 1,
    columns: "name TEXT PRIMARY KEY, value INTEGER NOT NULL",
    policy: TablePolicy::State { migrations: &[] },
};

/// The edit-in-place setting's row.
const EDIT_IN_PLACE: &str = "edit_in_place";

/// A handle to the `settings` table of `wolf.sqlite`, a silent no-op when disabled (see
/// [`SettingsStore::disabled`]).
#[derive(Clone)]
pub struct SettingsStore {
    table: Table,
}

impl SettingsStore {
    /// Opens (creating if needed) the `settings` table in `dir/wolf.sqlite`, on a connection of
    /// its own.
    ///
    /// Infallible: a failure to open is silent, and the open is retried on the next read or
    /// write.
    #[must_use]
    pub fn open(dir: &Path) -> SettingsStore {
        SettingsStore::with_table(Table::open(dir, &TABLE))
    }

    /// The store on `table`, a handle opened with [`TABLE`] among others, whose connection it
    /// shares with them.
    pub(crate) fn with_table(table: Table) -> SettingsStore {
        SettingsStore { table }
    }

    /// A disabled store: every read is off and every write is dropped. Used when
    /// [`crate::state::state_dir`] cannot be resolved.
    #[must_use]
    pub fn disabled() -> SettingsStore {
        SettingsStore {
            table: Table::disabled(&TABLE),
        }
    }

    /// Whether an edit pane edits in place as it is made: the stored value, read now. Off while
    /// no row holds it, and when it cannot be read.
    #[must_use]
    pub fn edit_in_place(&self) -> bool {
        self.read(EDIT_IN_PLACE).unwrap_or(false)
    }

    /// Sets the edit-in-place setting to `on`. A failure drops the write.
    pub fn set_edit_in_place(&self, on: bool) {
        self.write(EDIT_IN_PLACE, on);
    }

    /// Flips the edit-in-place setting, read and written in one immediate transaction, and
    /// answers it after the flip. When the flip fails, it answers the setting as it reads.
    pub fn toggle_edit_in_place(&self) -> bool {
        let table = &self.table;
        let flipped = table.with_conn(|conn| {
            if table.is_newer(&TABLE) {
                return Ok(None);
            }
            let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
            let current = stored(&tx, EDIT_IN_PLACE)?.unwrap_or(false);
            let on = !current;
            store(&tx, EDIT_IN_PLACE, on)?;
            tx.commit()?;
            Ok(Some(on))
        });
        flipped.flatten().unwrap_or_else(|| self.edit_in_place())
    }

    /// The setting `name` holds, `None` while no row holds it or when it cannot be read.
    fn read(&self, name: &str) -> Option<bool> {
        let table = &self.table;
        table
            .with_conn(|conn| {
                if table.is_newer(&TABLE) {
                    return Ok(None);
                }
                stored(conn, name)
            })
            .flatten()
    }

    /// Sets the setting `name` to `on`, dropping the write on a failure.
    fn write(&self, name: &str, on: bool) {
        let table = &self.table;
        let _ = table.with_conn(|conn| {
            if table.is_newer(&TABLE) {
                return Ok(());
            }
            store(conn, name, on).map(|_| ())
        });
    }
}

/// The value of the row `name` on `conn`, `None` when there is none.
fn stored(conn: &Connection, name: &str) -> rusqlite::Result<Option<bool>> {
    conn.query_row(
        "SELECT value FROM settings WHERE name = ?1",
        [name],
        |row| row.get::<_, i64>(0),
    )
    .optional()
    .map(|value| value.map(|v| v != 0))
}

/// Writes `on` into the row `name` on `conn`, inserting the row when there is none.
fn store(conn: &Connection, name: &str, on: bool) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO settings (name, value) VALUES (?1, ?2) \
         ON CONFLICT(name) DO UPDATE SET value = excluded.value",
        rusqlite::params![name, i64::from(on)],
    )
}
