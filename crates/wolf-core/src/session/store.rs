//! [`SessionStore`]: the `session_state` table of `wolf.sqlite`, where a session server keeps its
//! session's saved tab (`specs/sessions.md#saved-state`), and the [`SaveWriter`] a server posts
//! each changed tab to, so that no SQLite commit runs on the server's thread.
//!
//! The table is a state table (see the `db` module): one written by a newer build is neither read
//! nor written by this store.

use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior};

use crate::app_state::Tab;
use crate::db::{Table, TablePolicy, TableSpec};
use crate::ids::SessionId;

/// The name of a server's saved-state writer thread.
const SAVER_THREAD_NAME: &str = "wolf-sess-save";

/// How long the writer waits after a post before it writes, so a burst of changes coalesces into
/// one write.
const SAVE_COALESCE_DELAY: Duration = Duration::from_millis(100);

/// The per-session saved state table. `last_used` is a counter, not a clock, as
/// `project_state`'s is.
static SESSION_STATE: TableSpec = TableSpec {
    name: "session_state",
    version: 1,
    columns: "session TEXT PRIMARY KEY, directory TEXT NOT NULL, last_used INTEGER NOT NULL, \
              state TEXT NOT NULL",
    policy: TablePolicy::State { migrations: &[] },
};

/// One session's saved row.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSession {
    /// The session's ID.
    pub session: SessionId,
    /// The session's directory, canonical.
    pub directory: String,
    /// The session's saved tab.
    pub tab: Tab,
}

/// A cloneable handle to the `session_state` table of a state directory's `wolf.sqlite`.
///
/// All operations are infallible: a failure logs at `debug` and reads as nothing saved, or
/// returns `false`.
#[derive(Clone)]
pub struct SessionStore {
    table: Table,
}

impl SessionStore {
    /// Opens the table in `state_dir/wolf.sqlite`, creating the directory, the file and the table
    /// as needed.
    #[must_use]
    pub fn open(state_dir: &Path) -> Self {
        Self {
            table: Table::open(state_dir, &SESSION_STATE),
        }
    }

    /// `session`'s saved row, or `None` when there is none, when its tab does not parse, or when
    /// the table was written by a newer build.
    #[must_use]
    pub fn read(&self, session: SessionId) -> Option<SavedSession> {
        let table = &self.table;
        let (directory, text) = table
            .with_conn(|conn| {
                if table.is_newer(&SESSION_STATE) {
                    return Ok(None);
                }
                conn.query_row(
                    "SELECT directory, state FROM session_state WHERE session = ?1",
                    [session.to_string()],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                )
                .optional()
            })
            .flatten()?;
        let tab = serde_json::from_str(&text)
            .map_err(|e| tracing::debug!(error = %e, "a saved session's tab does not parse"))
            .ok()?;
        Some(SavedSession {
            session,
            directory,
            tab,
        })
    }

    /// Writes `tab` as `session`'s row in `directory`, the most recently used. Returns whether
    /// the write committed.
    pub fn write(&self, session: SessionId, directory: &str, tab: &Tab) -> bool {
        let json = match serde_json::to_string(tab) {
            Ok(json) => json,
            Err(e) => {
                tracing::debug!(error = %e, "could not serialize a session's tab");
                return false;
            }
        };
        let id = session.to_string();
        let table = &self.table;
        let committed = table.with_conn(|conn| {
            if table.is_newer(&SESSION_STATE) {
                return Ok(false);
            }
            let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
            let next: i64 = tx.query_row(
                "SELECT COALESCE(MAX(last_used), 0) + 1 FROM session_state",
                [],
                |row| row.get(0),
            )?;
            tx.execute(
                "INSERT INTO session_state (session, directory, last_used, state) \
                 VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT(session) DO UPDATE SET directory = excluded.directory, \
                 last_used = excluded.last_used, state = excluded.state",
                rusqlite::params![id, directory, next, json],
            )?;
            tx.commit()?;
            Ok(true)
        });
        committed == Some(true)
    }

    /// Deletes `session`'s row. Returns whether the delete committed, a missing row included.
    pub fn delete(&self, session: SessionId) -> bool {
        let table = &self.table;
        let id = session.to_string();
        let deleted = table.with_conn(|conn| {
            if table.is_newer(&SESSION_STATE) {
                return Ok(false);
            }
            conn.execute("DELETE FROM session_state WHERE session = ?1", [&id])?;
            Ok(true)
        });
        deleted == Some(true)
    }
}

/// What a [`SaveWriter`]'s thread is to do once nothing more is posted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// Write what is pending, then exit.
    Flush,
    /// Drop what is pending, then exit.
    Discard,
}

/// What a [`SaveWriter`] shares with its thread.
#[derive(Default)]
struct Pending {
    /// The tab posted last and not yet written.
    tab: Option<Tab>,
    /// Set once the writer is to stop.
    stop: Option<Stop>,
}

/// A server's coalescing writer of its session's row, on a thread of its own.
///
/// Dropping it writes what is pending and keeps the row; [`end`](Self::end) drops what is
/// pending and deletes the row.
pub(crate) struct SaveWriter {
    /// The store it writes.
    store: SessionStore,
    /// The session whose row it writes.
    session: SessionId,
    /// What it shares with its thread.
    cell: Arc<(Mutex<Pending>, Condvar)>,
    /// Its thread, until joined.
    thread: Option<JoinHandle<()>>,
}

impl SaveWriter {
    /// Starts the writer of `session`'s row in `store`, in `directory`. `None`, logged, when its
    /// thread cannot be spawned.
    pub(crate) fn start(
        store: SessionStore,
        session: SessionId,
        directory: String,
    ) -> Option<SaveWriter> {
        let cell = Arc::new((Mutex::new(Pending::default()), Condvar::new()));
        let shared = Arc::clone(&cell);
        let written = store.clone();
        let spawned = std::thread::Builder::new()
            .name(SAVER_THREAD_NAME.to_owned())
            .spawn(move || write_loop(&written, session, &directory, &shared));
        match spawned {
            Ok(thread) => Some(SaveWriter {
                store,
                session,
                cell,
                thread: Some(thread),
            }),
            Err(e) => {
                tracing::warn!("the session's saved-state writer did not start: {e}");
                None
            }
        }
    }

    /// The store it writes.
    pub(crate) fn store(&self) -> &SessionStore {
        &self.store
    }

    /// The session whose row it writes.
    pub(crate) fn session(&self) -> SessionId {
        self.session
    }

    /// Posts `tab`, which replaces any tab still pending.
    pub(crate) fn post(&self, tab: Tab) {
        let (pending, cond) = &*self.cell;
        pending.lock().tab = Some(tab);
        cond.notify_one();
    }

    /// Stops the writer, dropping what is pending, then deletes the row.
    pub(crate) fn end(mut self) {
        self.stop(Stop::Discard);
        self.store.delete(self.session);
    }

    /// Tells the thread to stop as `how` says, and joins it.
    fn stop(&mut self, how: Stop) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        let (pending, cond) = &*self.cell;
        pending.lock().stop = Some(how);
        cond.notify_one();
        let _ = thread.join();
    }
}

impl Drop for SaveWriter {
    fn drop(&mut self) {
        self.stop(Stop::Flush);
    }
}

/// The writer's thread: waits for a post, lets later posts replace it for
/// [`SAVE_COALESCE_DELAY`], and writes the last, until it is told to stop.
fn write_loop(
    store: &SessionStore,
    session: SessionId,
    directory: &str,
    cell: &(Mutex<Pending>, Condvar),
) {
    let (pending, cond) = cell;
    loop {
        let (tab, stop) = {
            let mut state = pending.lock();
            while state.tab.is_none() && state.stop.is_none() {
                cond.wait(&mut state);
            }
            let deadline = Instant::now() + SAVE_COALESCE_DELAY;
            while state.stop.is_none() && !cond.wait_until(&mut state, deadline).timed_out() {}
            if state.stop == Some(Stop::Discard) {
                return;
            }
            (state.tab.take(), state.stop)
        };
        if let Some(tab) = tab {
            store.write(session, directory, &tab);
        }
        if stop.is_some() {
            return;
        }
    }
}
