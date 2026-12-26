//! The default preview theme, kept in the `preview_theme` table of the state database
//! `<state_dir>/wolf.sqlite` (`specs/application-state.md` §1).
//!
//! A pane takes the default when it first shows a page, a preview or an edit-in-place page, and
//! choosing a theme for a pane that shows one sets it (`specs/pane-model.md#preview-themes`).
//! The store is a silent no-op when disabled, and every read that finds nothing usable answers
//! Traditional.

use std::path::Path;

use crate::db::{Table, TablePolicy, TableSpec};
use crate::markdown::PreviewTheme;

/// The store's one-row table in `wolf.sqlite`.
pub(crate) static TABLE: TableSpec = TableSpec {
    name: "preview_theme",
    version: 1,
    columns: "id INTEGER PRIMARY KEY CHECK (id = 1), name TEXT NOT NULL",
    policy: TablePolicy::State { migrations: &[] },
};

/// The default preview theme: a handle to the `preview_theme` table of `wolf.sqlite`, a silent
/// no-op when disabled (see [`PreviewThemeStore::disabled`]).
#[derive(Clone)]
pub struct PreviewThemeStore {
    table: Table,
}

impl PreviewThemeStore {
    /// Opens (creating if needed) the default preview theme's table in `dir/wolf.sqlite`.
    ///
    /// Infallible: a failure to open is silent, and the open is retried on the next read or
    /// write.
    #[must_use]
    pub fn open(dir: &Path) -> PreviewThemeStore {
        PreviewThemeStore::with_table(Table::open(dir, &TABLE))
    }

    /// The store on `table`, a handle opened with [`TABLE`] among others, whose connection it
    /// shares with them.
    pub(crate) fn with_table(table: Table) -> PreviewThemeStore {
        PreviewThemeStore { table }
    }

    /// A disabled store: a write does nothing and [`read_default`](Self::read_default) is always
    /// Traditional. Used when [`crate::state::state_dir`] cannot be resolved.
    #[must_use]
    pub fn disabled() -> PreviewThemeStore {
        PreviewThemeStore {
            table: Table::disabled(&TABLE),
        }
    }

    /// The stored default theme: Traditional when no default is stored, when it names no theme,
    /// when a newer build wrote the table, or on any failure.
    #[must_use]
    pub fn read_default(&self) -> PreviewTheme {
        if self.table.is_newer(&TABLE) {
            return PreviewTheme::Traditional;
        }
        self.table
            .with_conn(|conn| {
                let mut stmt = conn.prepare("SELECT name FROM preview_theme WHERE id = 1")?;
                let mut rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
                rows.next().transpose()
            })
            .flatten()
            .map_or(PreviewTheme::Traditional, |name| {
                PreviewTheme::from_name(&name)
            })
    }

    /// Stores `theme` as the default, by its [`PreviewTheme::name`]. Errors are swallowed, and a
    /// table a newer build wrote is left alone.
    pub fn write_default(&self, theme: PreviewTheme) {
        if self.table.is_newer(&TABLE) {
            return;
        }
        let _ = self.table.with_conn(|conn| {
            conn.execute(
                "INSERT INTO preview_theme (id, name) VALUES (1, ?1) \
                 ON CONFLICT(id) DO UPDATE SET name = excluded.name",
                [theme.name()],
            )
        });
    }
}
