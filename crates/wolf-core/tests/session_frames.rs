//! Real-Neovim tests of the terminal frames a session server sends a client: a client that reads
//! slowly is sent the newest frame each time it can take one, not every frame the flood made, and
//! a frame carries only the rows that changed since the last one that client was sent.
//!
//! Each case starts a `SessionServer` and a `SessionClient` on it, through which it opens the
//! terminal, and reads the frames on a second, raw connection, rebuilding each row's text from the
//! `changed` rows of each `frame`.
//!
//! ## Premises
//!
//! - A session flooding its pty publishes a frame each `TERMINAL_PUBLISH_INTERVAL`, whether or not
//!   a client reads them; T1 checks it by the version its last frame reaches.
//! - An interactive `/bin/sh` at its prompt echoes one typed character on the prompt's row alone,
//!   in one frame.

mod common;

use std::collections::HashMap;
use std::thread;
use std::time::{Duration, Instant};

use common::{
    config, frame_text, open_session, pin_default_shell, poll_frame, serve, sh_script,
    RawConnection, RawReader, DEFAULT_COLS, DEFAULT_ROWS,
};
use wolf_core::session::protocol::{FrameDelta, ServerMessage};
use wolf_core::{CoreApi, ServerOptions, TerminalCell, TerminalId, TerminalTarget};

/// What T1's script prints once it sees the stop file.
const FLOOD_DONE: &str = "FLOOD-DONE";

/// How long T1's reader sleeps after each frame of the flooding session.
const SLOW_READ: Duration = Duration::from_millis(100);

/// How many of the session's frames T1 reads before it stops the flood.
const FRAMES_BEFORE_STOP: usize = 20;

/// The version T1's last frame must reach: the flood ran past [`FRAMES_BEFORE_STOP`] times
/// [`SLOW_READ`], 2 s, at one publish per `TERMINAL_PUBLISH_INTERVAL`, far more often than this.
const MIN_LAST_VERSION: u64 = 100;

/// T1's bound on the whole read, far past the flood's 2 s and the stop's echo.
const T1_BOUND: Duration = Duration::from_secs(60);

/// How long T2's connection must see no frame for the session to count as settled.
const QUIET: Duration = Duration::from_millis(300);

/// How long T2 waits for the frame after its typed character.
const NEXT_FRAME_WAIT: Duration = Duration::from_secs(10);

/// A row's text as `TerminalFrame::row_text` reads it: an empty cell as a space, trailing
/// spaces trimmed.
fn row_text(cells: &[TerminalCell]) -> String {
    let text: String = cells
        .iter()
        .map(|cell| {
            if cell.text.is_empty() {
                " "
            } else {
                cell.text.as_str()
            }
        })
        .collect();
    text.trim_end_matches(' ').to_owned()
}

/// The rows of each session, rebuilt from the frames read.
#[derive(Default)]
struct Rows(HashMap<TerminalId, Vec<String>>);

impl Rows {
    /// Writes `delta`'s changed rows into its session's rows.
    fn apply(&mut self, delta: &FrameDelta) {
        let rows = self.0.entry(delta.id).or_default();
        rows.resize(usize::from(delta.rows), String::new());
        for (row, cells) in &delta.changed {
            if let Some(slot) = rows.get_mut(usize::from(*row)) {
                *slot = row_text(cells);
            }
        }
    }

    /// Whether any row of `id` holds `needle`.
    fn holds(&self, id: TerminalId, needle: &str) -> bool {
        self.0
            .get(&id)
            .is_some_and(|rows| rows.iter().any(|row| row.contains(needle)))
    }

    /// Row `row` of `id`, empty when it was never sent.
    fn row(&self, id: TerminalId, row: u16) -> String {
        self.0
            .get(&id)
            .and_then(|rows| rows.get(usize::from(row)))
            .cloned()
            .unwrap_or_default()
    }
}

/// T1. A raw connection that sleeps after each frame of a flooding session is sent the newest
/// frame each time: its versions rise strictly, and it reads far fewer frames than the flood made.
#[test]
fn a_slow_reader_is_sent_the_newest_frame_of_a_flood() {
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (mut raw, _hello, _attach) = RawConnection::attach(&served.server, "slow reader");
    let stop_dir = tempfile::tempdir().expect("failed to create the stop file's dir");
    let stop = stop_dir.path().join("stop");
    let script = format!(
        "while [ ! -e '{}' ]; do echo flood-line; done; echo {FLOOD_DONE}; exec sleep 600",
        stop.display()
    );
    let id = open_session(
        &served.client,
        TerminalTarget::Window(0),
        sh_script(&script),
    );

    let started = Instant::now();
    let mut rows = Rows::default();
    let mut versions: Vec<u64> = Vec::new();
    while !rows.holds(id, FLOOD_DONE) {
        assert!(
            started.elapsed() < T1_BOUND,
            "no frame of session {id:?} showed {FLOOD_DONE} within {T1_BOUND:?}; read {} of its \
             frames, versions {versions:?}",
            versions.len()
        );
        let ServerMessage::Frame(delta) = raw.read() else {
            continue;
        };
        if delta.id != id {
            continue;
        }
        versions.push(delta.version);
        rows.apply(&delta);
        if versions.len() == FRAMES_BEFORE_STOP {
            std::fs::write(&stop, "").expect("failed to create the stop file");
        }
        thread::sleep(SLOW_READ);
    }

    let read = versions.len() as u64;
    let last = *versions
        .last()
        .expect("the loop ends only after a frame was read");
    assert!(
        versions.windows(2).all(|pair| pair[0] < pair[1]),
        "the versions of the frames a client is sent must rise strictly; read {versions:?}"
    );
    assert!(
        last >= MIN_LAST_VERSION,
        "premise: the flood must publish far more frames than the reader takes, its last frame \
         reaching version {MIN_LAST_VERSION} or more; it reached {last} over {read} frames read, \
         so the bound below proves nothing"
    );
    assert!(
        2 * read < last,
        "a slow reader must be sent the newest frame when it can take one, so it reads fewer than \
         half the {last} versions the flood published; it read {read} frames. A count near {last} \
         means each frame waited in the client's queue to be sent in turn"
    );
    drop(raw);
    served.end();
}

/// Reads `reader`'s frames into `rows` until none comes for [`QUIET`].
fn read_until_quiet(reader: &RawReader, rows: &mut Rows) {
    while let Some(message) = reader.recv(QUIET) {
        if let ServerMessage::Frame(delta) = message {
            rows.apply(&delta);
        }
    }
}

/// T2. A character typed at a shell's prompt is sent as a frame that changes that row alone.
#[test]
fn a_frame_carries_only_the_rows_that_changed() {
    pin_default_shell();
    let served = serve(config(DEFAULT_COLS, DEFAULT_ROWS), ServerOptions::default());
    let (raw, _hello, _attach) = RawConnection::attach(&served.server, "row reader");
    let reader = raw.into_reader();
    let id = served
        .client
        .open_terminal(TerminalTarget::Window(0), None)
        .expect("premise: open_terminal through the client starts the default shell");
    poll_frame(
        &served.client,
        &served.waiter,
        id,
        "the shell's prompt",
        |frame| !frame_text(frame).trim().is_empty(),
    );

    let mut rows = Rows::default();
    read_until_quiet(&reader, &mut rows);
    assert!(
        rows.0.contains_key(&id),
        "premise: the raw connection was sent a frame of session {id:?} before it settled"
    );

    served.client.terminal_text(id, "x");
    let deadline = Instant::now() + NEXT_FRAME_WAIT;
    let delta = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match reader.recv(left) {
            Some(ServerMessage::Frame(delta)) if delta.id == id => break delta,
            Some(_) => {}
            None => panic!(
                "no frame of session {id:?} came within {NEXT_FRAME_WAIT:?} of typing x at its \
                 prompt"
            ),
        }
    };
    let before: Vec<String> = delta
        .changed
        .iter()
        .map(|(row, _)| rows.row(id, *row))
        .collect();
    rows.apply(&delta);
    let after: Vec<String> = delta
        .changed
        .iter()
        .map(|(row, _)| rows.row(id, *row))
        .collect();
    let changed: Vec<u16> = delta.changed.iter().map(|(row, _)| *row).collect();
    assert!(
        changed.len() == 1 && after[0].contains('x') && after[0] != before[0],
        "the frame after typing x at the prompt must change exactly the prompt's row, which then \
         holds the x; it changed rows {changed:?} of {}, which read {before:?} before and \
         {after:?} after. Every row means the frame was sent whole",
        delta.rows
    );
    drop(reader);
    served.end();
}
