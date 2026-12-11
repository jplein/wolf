//! The global "recent directories" MRU (most-recently-used) cache.
//!
//! Wolf records every directory the captive Neovim changes into with a typed
//! `:cd`/`:lcd`/`:tcd`, and every folder a front-end opens (through
//! [`crate::WolfCore::record_recent_dir`]), in the `folder_mru` table of the
//! state database `<state_dir>/wolf.sqlite` (macOS
//! `~/Library/Application Support/Wolf/wolf.sqlite`), so Open Recent can offer
//! the user's recent project directories. Unlike the per-project file
//! [`crate::mru`] cache, this store is GLOBAL (one table under
//! [`crate::state::state_dir`]), keyed on the machine and the directory path, and
//! capped at [`RECENT_DIRS_LIMIT`] entries newest-first over every machine. The
//! machine is `''` for this machine, else the name given to `ssh`.
//!
//! The store is deliberately transient/disposable and robust:
//! - [`RecentDirs::record`] and [`RecentDirs::record_remote`] are fire-and-forget:
//!   each upserts a `(machine, path, seq)` row, move-or-add-to-top, prunes beyond
//!   the cap, and swallows every error, so a transient cache problem never blocks a
//!   directory change.
//! - [`RecentDirs::recent`] returns this machine's recorded directories
//!   newest-first, capped, and returns an empty `Vec` on any failure. It returns
//!   vanished directories too; [`crate::api::WolfCore::recent_dirs`] filters them
//!   out on read.
//! - [`RecentDirs::folders`] returns every machine's folders, hiding a vanished
//!   directory of this machine and never checking another machine's.
//! - The open, the table's versioning and the recovery of an unusable file are
//!   the shared ones of `db.rs`.
//!
//! Ordering is a monotonic `seq` column (`MAX(seq)+1` per insert), NOT a
//! timestamp, so move-to-top and the cap are deterministic even for
//! same-millisecond inserts (no sleeps needed in tests).

use std::path::{Path, PathBuf};

use rusqlite::{Transaction, TransactionBehavior};

use crate::db::{Table, TablePolicy, TableSpec};

/// Maximum number of entries [`RecentDirs::recent`] returns (and the on-disk row
/// count [`RecentDirs::record`] prunes down to).
pub const RECENT_DIRS_LIMIT: usize = 20;

/// The store's table in `wolf.sqlite`.
pub(crate) static TABLE: TableSpec = TableSpec {
    name: "folder_mru",
    version: 2,
    columns: "machine TEXT NOT NULL, path TEXT NOT NULL, seq INTEGER NOT NULL, \
              PRIMARY KEY (machine, path)",
    policy: TablePolicy::Cache,
};

/// A recorded folder, as [`RecentDirs::folders`] lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentFolder {
    /// The machine the folder is on, by the name given to `ssh`, or `None` for this machine.
    pub machine: Option<String>,
    /// The folder's path on that machine, as recorded.
    pub path: String,
}

/// The global recent-directories MRU cache: a handle to the `folder_mru` table
/// of `wolf.sqlite`, a silent no-op when disabled (see [`RecentDirs::disabled`]).
#[derive(Clone)]
pub struct RecentDirs {
    table: Table,
}

impl RecentDirs {
    /// Opens (creating if needed) the recent-directories cache in
    /// `dir/wolf.sqlite`.
    ///
    /// Infallible: it eagerly opens or creates the database, so the file exists
    /// right after `open`. A failure to open is silent, and the open is retried
    /// on the next `record`/`recent`.
    #[must_use]
    pub fn open(dir: &Path) -> RecentDirs {
        RecentDirs::with_table(Table::open(dir, &TABLE))
    }

    /// The store on `table`, a handle opened with [`TABLE`] among others, whose connection it
    /// shares with them.
    pub(crate) fn with_table(table: Table) -> RecentDirs {
        RecentDirs { table }
    }

    /// A disabled store: every method is a silent no-op and [`recent`](Self::recent)
    /// is always empty. Used when [`crate::state::state_dir`] cannot be resolved.
    #[must_use]
    pub fn disabled() -> RecentDirs {
        RecentDirs {
            table: Table::disabled(&TABLE),
        }
    }

    /// Records `path` as the most-recently-used directory (fire-and-forget).
    ///
    /// `path` is stored as-given via `to_string_lossy` (its callers canonicalize
    /// it, so it is NOT re-canonicalized here). One immediate transaction reads a
    /// monotonic `MAX(seq)+1` stamp, upserts the row with it to the top, and prunes
    /// any rows beyond [`RECENT_DIRS_LIMIT`], so two connections recording at once
    /// never stamp one `seq` twice.
    /// Errors are swallowed (self-healing on corruption); a directory change is
    /// never blocked by a cache hiccup.
    pub fn record(&self, path: &Path) {
        self.insert("", &path.to_string_lossy());
    }

    /// Records `path` on `machine`, the name given to `ssh`, as the most-recently-used
    /// directory, as [`record`](Self::record) records one of this machine's.
    ///
    /// `path` is stored as given: no check reads another machine's disk.
    pub fn record_remote(&self, machine: &str, path: &str) {
        self.insert(machine, path);
    }

    /// Upserts `(machine, path)` to the top and prunes the rows beyond
    /// [`RECENT_DIRS_LIMIT`] over every machine, in one immediate transaction.
    fn insert(&self, machine: &str, path: &str) {
        let limit = i64::try_from(RECENT_DIRS_LIMIT).unwrap_or(i64::MAX);
        let _ = self.table.with_conn(|conn| {
            let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
            let seq: i64 = tx.query_row(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM folder_mru",
                [],
                |row| row.get(0),
            )?;
            tx.execute(
                "INSERT INTO folder_mru (machine, path, seq) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(machine, path) DO UPDATE SET seq = excluded.seq",
                rusqlite::params![machine, path, seq],
            )?;
            tx.execute(
                "DELETE FROM folder_mru WHERE rowid NOT IN \
                 (SELECT rowid FROM folder_mru ORDER BY seq DESC LIMIT ?1)",
                rusqlite::params![limit],
            )?;
            tx.commit()
        });
    }

    /// Returns this machine's recorded directories, newest first, capped at
    /// [`RECENT_DIRS_LIMIT`].
    ///
    /// Returns an empty `Vec` on any failure (disabled store, open/query error).
    /// Unlike [`crate::mru::MruStore::recent`] it neither prunes nor filters paths
    /// whose directory no longer exists: [`crate::api::WolfCore::recent_dirs`]
    /// omits those on read, leaving the row here so a returning folder reappears.
    #[must_use]
    pub fn recent(&self) -> Vec<PathBuf> {
        let limit = i64::try_from(RECENT_DIRS_LIMIT).unwrap_or(i64::MAX);
        self.table
            .with_conn(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT path FROM folder_mru WHERE machine = '' ORDER BY seq DESC LIMIT ?1",
                )?;
                let rows = stmt.query_map([limit], |row| row.get::<_, String>(0))?;
                let mut out = Vec::new();
                for row in rows {
                    out.push(PathBuf::from(row?));
                }
                Ok(out)
            })
            .unwrap_or_default()
    }

    /// Returns every machine's recorded folders, newest first, capped at
    /// [`RECENT_DIRS_LIMIT`], leaving out a folder of this machine that is not a
    /// directory when read. Another machine's folder is never checked.
    ///
    /// Returns an empty `Vec` on any failure, as [`recent`](Self::recent) does.
    #[must_use]
    pub fn folders(&self) -> Vec<RecentFolder> {
        let limit = i64::try_from(RECENT_DIRS_LIMIT).unwrap_or(i64::MAX);
        self.table
            .with_conn(|conn| {
                let mut stmt = conn
                    .prepare("SELECT machine, path FROM folder_mru ORDER BY seq DESC LIMIT ?1")?;
                let rows = stmt.query_map([limit], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?;
                let mut out = Vec::new();
                for row in rows {
                    let (machine, path) = row?;
                    out.push(RecentFolder {
                        machine: (!machine.is_empty()).then_some(machine),
                        path,
                    });
                }
                Ok(out)
            })
            .unwrap_or_default()
            .into_iter()
            .filter(|folder| folder.machine.is_some() || Path::new(&folder.path).is_dir())
            .collect()
    }
}
