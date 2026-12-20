//! Integration tests of the body each frame of an edit pane that edits in place names, by
//! specs/architecture.md#output-preview-core--front-end, against a real, hermetic Neovim: the
//! body published with the table Neovim took, read beside its frame in one read; that body kept
//! named while the tables of newer bodies are dropped, and let go at the next take; the newest
//! body a preview reads meanwhile; a colour change naming the body rendered again, with no
//! refit; two windows naming one body, held once; a session client's frames and bodies; the frame
//! and its body going when the pane flips plain and at a restart, and coming back; and no read of
//! a frame without its body while the user types.
//!
//! Every case writes the edit-in-place setting on, so it holds [`hold_setting`]'s lock for its
//! whole run. It writes [`FRAMES_DOC`] into the cwd as [`DOC`], edits it in the first pane's
//! window, asserts the units its body carries as a premise, and waits for that window's first
//! frame. A wait for a frame reads the snapshot and sends no key, since a key makes Neovim flush,
//! which would publish a frame that no flush of its own carried. A case that needs a table to
//! arrive late types [`DEFER`].
//!
//! A case whose assertions hold for any client takes any `CoreApi` and runs twice: `<name>` on a
//! `WolfCore` in process, and `<name>_through_server` on a `SessionClient` through a session
//! server. B6 compares a client with its server, so it runs served alone, and B8 in process
//! alone, for the reason `edit_in_place_page.rs`'s I11 gives.
//!
//! ## Premises about the components
//!
//! Each was measured on the pinned Neovim running Wolf's `init.lua`.
//!
//! - P1: `o<Esc>` on line 4 of [`FRAMES_DOC`] opens a blank line that ends the paragraph, so the
//!   next body's unit holding line 5 is lines 3 to 5, as `edit_in_place_frames.rs`' P7 says (B1).
//! - P2: `:doautocmd ColorScheme` makes core render every page source again at the tick it
//!   rendered, as `edit_in_place_marks.rs`' P6 says (B4, B6). B4 asserts the tick.
//! - P3: `init.lua`'s `wolf_set_unit_table` handed an offer after the next edit drops it, since
//!   the buffer's `changedtick` has moved past the offer's tick (B2). B2 asserts each answer.
//!
//! | ID | Test |
//! | --- | --- |
//! | B1 | [`a_frame_names_the_body_published_with_its_table`] |
//! | B2 | [`dropped_tables_keep_the_last_taken_body_named_until_the_next_take`] |
//! | B3 | [`a_preview_reads_the_newest_body_while_the_frame_names_an_earlier`] |
//! | B4 | [`a_colour_change_names_the_newer_body_with_no_refit`] |
//! | B5 | [`two_windows_name_one_body_held_once`] |
//! | B6 | [`a_session_clients_snapshot_holds_the_servers_frames_and_bodies`] |
//! | B7 | [`the_frame_and_its_body_go_when_the_pane_flips_plain_and_come_back`] |
//! | B8 | [`the_frame_and_its_body_come_back_after_a_restart`] |
//! | B9 | [`no_read_sees_a_frame_without_its_body_while_typing`] |
//! | B10 | [`no_read_sees_a_frame_without_its_body_while_typing_through_server`] |
//! | B11 | [`a_frame_names_the_body_published_with_its_table_through_server`] |
//! | B12 | [`dropped_tables_keep_the_last_taken_body_named_until_the_next_take_through_server`] |
//! | B13 | [`a_preview_reads_the_newest_body_while_the_frame_names_an_earlier_through_server`] |
//! | B14 | [`a_colour_change_names_the_newer_body_with_no_refit_through_server`] |
//! | B15 | [`two_windows_name_one_body_held_once_through_server`] |
//! | B16 | [`the_frame_and_its_body_go_when_the_pane_flips_plain_and_come_back_through_server`] |

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::{
    config_in, count_notifications, edit_in, ex_command, feed, first_pane, flip, focus_pane_now,
    fresh_cwd, grid_of_win, hold_setting, notification_count, pane_window, poll_states_match,
    poll_synced, poll_until, preview_in_another_pane, probe_values, self_sigkill, serve,
    set_setting, split_by_op, start_panes, start_served_panes, sync_settle, wait_edit_mode,
    wait_first_pane, window_bufnr, window_file, FlushWaiter, DEFAULT_COLS, DEFAULT_ROWS, HOLD,
};
use wolf_core::{
    CoreApi, EditMode, InPlaceFrame, Liveness, PaneId, PaneLayout, PreviewBody, ServerOptions,
    Snapshot, SplitOrientation,
};

/// How long a change that must not happen is given to happen anyway.
const NEGATIVE_SETTLE: Duration = Duration::from_millis(1500);

/// The name every case's document is written under.
const DOC: &str = "doc.md";

/// Every case's document: a heading, two paragraphs of three lines and a last line, every line's
/// text its own, whose units are [`FRAMES_UNITS`]. All its lines fit the default window.
const FRAMES_DOC: &str = "# Frames heading\n\nalpha one\nalpha two\nalpha three\n\nbravo one\n\
                          bravo two\nbravo three\n\nlast line\n";

/// The unit table of [`FRAMES_DOC`], each unit's `(first_line, last_line)`.
const FRAMES_UNITS: [(u32, u32); 4] = [(1, 2), (3, 6), (7, 10), (11, 11)];

/// The `:lua` line that makes every table core offers from here on arrive late: it keeps
/// `init.lua`'s helper as `_G.wolf_test_take`, and a wrapper in its place appends each offer's
/// arguments to `_G.wolf_test_late` and answers `false`, as a dropped table does. Core looks the
/// helper up by its global name at each offer.
///
/// A case waits, through [`late_count`], until an offer has landed, makes the next edit, and only
/// then hands that offer to the real helper with [`deliver`], which drops it because the text
/// has moved past its tick (premise P3). No wait sleeps on a guess: each polls a body's tick or
/// the count of late offers.
const DEFER: &str = "lua _G.wolf_test_take = _G.wolf_test_take or wolf_set_unit_table; \
     _G.wolf_test_late = {}; \
     wolf_set_unit_table = function(...) \
     table.insert(_G.wolf_test_late, { ... }); return false end";

/// The `:lua` line that puts `init.lua`'s helper back after [`DEFER`], leaving every late offer
/// undelivered.
const RESTORE: &str = "lua wolf_set_unit_table = _G.wolf_test_take";

/// How many times B9 reads the snapshot after each key.
const READS_PER_KEY: usize = 4;

/// The gap between two of B9's reads.
const READ_GAP: Duration = Duration::from_millis(5);

/// How many keys each of B9's phases sends.
const TYPED_KEYS: usize = 60;

/// How often one of B9's keys is `<Esc>o`.
const NEW_LINE_EVERY: usize = 12;

/// A core, its waiter, its cwd and its first pane's layout, as `start_panes` returns them.
type Panes<C> = (C, FlushWaiter, PathBuf, Arc<PaneLayout>);

/// Window `win`'s frame in `core`'s snapshot.
fn frame_in<C: CoreApi>(core: &C, win: i64) -> Option<InPlaceFrame> {
    core.read_snapshot().in_place_frames.get(&win).copied()
}

/// A frame's `(table_first, table_last)` and `(first_line, last_line)`.
fn spans(frame: &InPlaceFrame) -> ((u32, u32), (u32, u32)) {
    (
        (frame.table_first, frame.table_last),
        (frame.first_line, frame.last_line),
    )
}

/// Polls, with no key sent, until window `win` has a frame `done` accepts, and returns it.
fn wait_frame<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    win: i64,
    desc: &str,
    done: impl Fn(&InPlaceFrame) -> bool,
) -> InPlaceFrame {
    poll_synced(
        core,
        waiter,
        &format!("window {win}'s frame {desc}; the last observation is its frame"),
        |c| frame_in(c, win),
        |frame| frame.as_ref().is_some_and(&done),
    )
    .expect("the poll returned only once the window had a frame")
}

/// Polls until buffer `buf`'s body carries `units`, as a premise.
fn assert_units<C: CoreApi>(core: &C, waiter: &FlushWaiter, buf: i64, units: &[(u32, u32)]) {
    poll_synced(
        core,
        waiter,
        &format!(
            "premise: buffer {buf}'s body to carry the unit table {units:?}; the last \
             observation is the body's"
        ),
        |c| c.preview_body(buf).map(|body| unit_spans(&body)),
        |body| body.as_deref() == Some(units),
    );
}

/// Each unit of `body`'s table as `(first_line, last_line)`.
fn unit_spans(body: &PreviewBody) -> Vec<(u32, u32)> {
    body.units
        .iter()
        .map(|unit| (unit.first_line, unit.last_line))
        .collect()
}

// --- What one read sees ------------------------------------------------------------------------

/// A body as one read saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct BodySeen {
    version: u64,
    tick: u64,
    units: Vec<(u32, u32)>,
}

impl BodySeen {
    /// What `body` holds.
    fn of(body: &PreviewBody) -> Self {
        Self {
            version: body.version,
            tick: body.tick,
            units: unit_spans(body),
        }
    }
}

/// What one snapshot read held of a case's window and its buffer.
#[derive(Clone, Debug, Default)]
struct Seen {
    /// The window's frame in `in_place_frames`.
    frame: Option<InPlaceFrame>,
    /// The body `Snapshot::in_place_frame` answers beside the frame.
    named: Option<BodySeen>,
    /// The buffer's newest body, its `preview_bodies` entry.
    newest: Option<BodySeen>,
    /// The `marks` of the buffer's `in_place_bodies` entry, `None` when it has no entry.
    marks: Option<u64>,
    /// The version of each body that entry holds, in order.
    held: Vec<u64>,
    /// The body `Snapshot::in_place_body` answers for the version the read asked about.
    asked: Option<BodySeen>,
}

impl Seen {
    /// What `snap` holds of window `win` and buffer `buf`, asking `in_place_body` for version
    /// `ask`, which `0`, never published, leaves unanswered.
    fn in_snapshot(snap: &Snapshot, win: i64, buf: i64, ask: u64) -> Self {
        let entry = snap.in_place_bodies.get(&buf);
        Self {
            frame: snap.in_place_frames.get(&win).copied(),
            named: snap.in_place_frame(win).map(|(_, body)| BodySeen::of(body)),
            newest: snap.preview_bodies.get(&buf).map(BodySeen::of),
            marks: entry.map(|entry| entry.marks),
            held: entry.map_or_else(Vec::new, |entry| {
                entry.bodies.iter().map(|body| body.version).collect()
            }),
            asked: snap.in_place_body(buf, ask).map(BodySeen::of),
        }
    }

    /// Whether the frame's tick is the newest body's.
    fn current(&self) -> bool {
        self.frame
            .zip(self.newest.as_ref())
            .is_some_and(|(frame, newest)| frame.tick == newest.tick)
    }

    /// Whether the frame names the newest body, at that body's tick.
    fn settled(&self) -> bool {
        self.current()
            && self
                .frame
                .zip(self.newest.as_ref())
                .is_some_and(|(frame, newest)| frame.body_version == newest.version)
    }

    /// The frame, which the caller polled for.
    fn frame(&self) -> InPlaceFrame {
        self.frame
            .expect("the poll returned only once the frame was there")
    }

    /// The newest body, which the caller polled for.
    fn newest(&self) -> &BodySeen {
        self.newest
            .as_ref()
            .expect("the poll returned only once the newest body was there")
    }
}

/// What one read of `core`'s snapshot holds of window `win` and buffer `buf`, asking for body
/// `ask` as [`Seen::in_snapshot`] does.
fn seen<C: CoreApi>(core: &C, win: i64, buf: i64, ask: u64) -> Seen {
    Seen::in_snapshot(&core.read_snapshot(), win, buf, ask)
}

/// Polls, with no key sent, until one read of window `win` and buffer `buf` satisfies `done`, and
/// returns that read.
fn wait_seen<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    (win, buf, ask): (i64, i64, u64),
    desc: &str,
    done: impl Fn(&Seen) -> bool,
) -> Seen {
    poll_synced(
        core,
        waiter,
        &format!(
            "{desc}, in one read of window {win} and buffer {buf}; the last observation is that \
             read"
        ),
        |c| seen(c, win, buf, ask),
        done,
    )
}

// --- Late tables -------------------------------------------------------------------------------

/// How many offers [`DEFER`]'s wrapper holds, read through [`probe_values`].
fn late_count<C: CoreApi>(core: &C, probe: &Path) -> usize {
    let value = probe_values(core, &["luaeval(\"#_G.wolf_test_late\")"], probe)
        .pop()
        .expect("probe_values returns one value per expression");
    value
        .parse()
        .unwrap_or_else(|e| panic!("the count of late offers read {value:?}, no count ({e})"))
}

/// Polls until buffer `buf`'s newest body is past tick `after` and [`DEFER`]'s wrapper holds at
/// least `count` offers. Returns the read of window `win` that saw the body.
fn wait_late<C: CoreApi>(
    core: &C,
    waiter: &FlushWaiter,
    (win, buf): (i64, i64),
    (count, after): (usize, u64),
    probe: &Path,
) -> Seen {
    poll_until(
        waiter,
        &format!(
            "buffer {buf}'s newest body to be past tick {after}, and at least {count} offers to \
             have reached the late wrapper; the last observation is a read of window {win} and \
             the count"
        ),
        || {
            core.sync_panes();
            (seen(core, win, buf, 0), late_count(core, probe))
        },
        |(read, held)| read.newest.as_ref().is_some_and(|n| n.tick > after) && *held >= count,
    )
    .0
}

/// Hands late offer `k`, 1-based, to `init.lua`'s helper, and asserts it is dropped (premise P3).
fn deliver<C: CoreApi>(core: &C, k: usize, probe: &Path) {
    let answer = probe_values(
        core,
        &[&format!(
            "luaeval(\"tostring(_G.wolf_test_take(\
             (table.unpack or unpack)(_G.wolf_test_late[{k}])))\")"
        )],
        probe,
    );
    assert_eq!(
        answer,
        ["false"],
        "premise P3: late offer {k}, handed to init.lua's helper after the next edit, is dropped, \
         since the buffer's changedtick has moved past its tick; left is the helper's answer"
    );
}

// --- The cases' start --------------------------------------------------------------------------

/// A started case: its core, its waiter, the first pane and its window, which edits [`DOC`] in
/// place, the document's buffer and a probe file.
struct Case<C> {
    core: C,
    waiter: FlushWaiter,
    pane: PaneId,
    win: i64,
    buf: i64,
    _probe_dir: tempfile::TempDir,
    probe: PathBuf,
}

impl<C: CoreApi> Case<C> {
    /// The case's window, buffer and `ask`, for [`wait_seen`].
    fn at(&self, ask: u64) -> (i64, i64, u64) {
        (self.win, self.buf, ask)
    }

    /// Polls until the frame names the newest body, at that body's tick, and returns the read.
    fn settle(&self, desc: &str) -> Seen {
        wait_seen(
            &self.core,
            &self.waiter,
            self.at(0),
            &format!("{desc}: the frame to name the newest body, at that body's tick"),
            Seen::settled,
        )
    }
}

/// Writes the setting on, starts a core from `start`, writes [`FRAMES_DOC`] as [`DOC`] into its
/// cwd, edits it in the first pane's window, which must be in place, asserts as a premise that
/// its body carries [`FRAMES_UNITS`], and waits for the window's first frame. The caller holds
/// [`hold_setting`]'s lock.
fn start_on<C: CoreApi>(start: fn() -> Panes<C>) -> Case<C> {
    set_setting(true);
    let (core, waiter, cwd, layout) = start();
    std::fs::write(cwd.join(DOC), FRAMES_DOC).expect("failed to write the case's document");
    let pane = first_pane(&layout);
    let win = pane_window(&layout, pane);
    let (mode, _) = wait_edit_mode(&core, &waiter, pane, "the first pane");
    assert_eq!(
        mode,
        EditMode::InPlace,
        "premise: the setting on gives the first pane InPlace"
    );
    edit_in(&core, &waiter, win, DOC);
    let buf = window_bufnr(&core, win).expect("edit_in returned only once the window showed it");
    assert_units(&core, &waiter, buf, &FRAMES_UNITS);
    wait_frame(&core, &waiter, win, "to come", |_| true);
    let probe_dir = tempfile::tempdir().expect("failed to create the probe dir");
    let probe = probe_dir.path().join("probe.txt");
    Case {
        core,
        waiter,
        pane,
        win,
        buf,
        _probe_dir: probe_dir,
        probe,
    }
}

// --- B1 ----------------------------------------------------------------------------------------

/// B1.
#[test]
fn a_frame_names_the_body_published_with_its_table() {
    named_body_case(start_panes);
}

/// B1 through a session server.
#[test]
fn a_frame_names_the_body_published_with_its_table_through_server() {
    named_body_case(start_served_panes);
}

/// Asserts that `read`, of window `win`, holds beside the frame the body the frame names, which
/// is the newest body and whose table the frame's table lines run in. `when` says which frame.
fn assert_named(read: &Seen, win: i64, when: &str) {
    let frame = read.frame();
    let newest = read.newest();
    assert_eq!(
        read.named.as_ref().map(|body| (body.version, body.tick)),
        Some((frame.body_version, frame.tick)),
        "{when}: in the read holding window {win}'s frame, in_place_frame must answer the body \
         the frame names, at the frame's tick; left is that body's (version, tick), None when it \
         answers none, right the frame's body_version and tick. The frame is {frame:?}"
    );
    assert_eq!(
        frame.body_version, newest.version,
        "{when}: a frame at the newest body's tick {} must name that body; left is the frame's \
         body_version, right preview_bodies' version",
        newest.tick
    );
    let units = &newest.units;
    let runs = units.iter().any(|unit| unit.0 == frame.table_first)
        && units.iter().any(|unit| unit.1 == frame.table_last);
    assert!(
        runs,
        "{when}: the frame's table lines ({}, {}) must run from a unit's first line to a unit's \
         last line of the body it names, whose table is {units:?}",
        frame.table_first, frame.table_last
    );
}

/// B1's body: the first frame names the body published with the table Neovim took, readable
/// beside it, and so does the frame after an edit whose table Neovim takes.
fn named_body_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start);
    let (core, waiter, win) = (&case.core, &case.waiter, case.win);
    let first = wait_seen(
        core,
        waiter,
        case.at(0),
        "the first frame's tick to be the newest body's",
        Seen::current,
    );
    assert_named(&first, win, "the first frame");
    let t0 = first.frame().tick;

    feed(core, "4G");
    wait_frame(core, waiter, win, "after 4G to name lines 3-6", |f| {
        spans(f).0 == (3, 6)
    });
    feed(core, "o<Esc>");
    let after = wait_seen(
        core,
        waiter,
        case.at(0),
        &format!("after o<Esc>, the frame's tick to be the newest body's, past {t0}"),
        |read| read.current() && read.frame.is_some_and(|f| f.tick > t0),
    );
    assert_named(&after, win, "the frame after o<Esc>");
    let frame = after.frame();
    let units = &after.newest().units;
    assert_eq!(
        (spans(&frame).0, units.contains(&(3, 5))),
        ((3, 5), true),
        "the frame after o<Esc> must name lines 3-5, which premise P1 says is a unit of the body \
         it names; left is its table lines and whether that body's table {units:?} holds (3, 5)"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- B2 ----------------------------------------------------------------------------------------

/// B2.
#[test]
fn dropped_tables_keep_the_last_taken_body_named_until_the_next_take() {
    dropped_tables_case(start_panes);
}

/// B2 through a session server.
#[test]
fn dropped_tables_keep_the_last_taken_body_named_until_the_next_take_through_server() {
    dropped_tables_case(start_served_panes);
}

/// B2's body: while the tables of two newer bodies arrive late and are dropped, the frame names
/// the body whose table Neovim last took, which a reader still gets beside a newer newest body;
/// once Neovim takes a newer table, the frame names its body and the earlier one goes.
fn dropped_tables_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start);
    let (core, waiter, win, b, probe) = (
        &case.core,
        &case.waiter,
        case.win,
        case.buf,
        case.probe.as_path(),
    );
    let start_read = case.settle("before DEFER");
    let (v1, t1) = (start_read.frame().body_version, start_read.frame().tick);
    ex_command(core, DEFER);

    feed(core, "3GAx<Esc>");
    let after_x = wait_late(core, waiter, (win, b), (1, t1), probe);
    feed(core, "3GAy<Esc>");
    let after_y = wait_late(core, waiter, (win, b), (2, after_x.newest().tick), probe);
    deliver(core, 1, probe);
    feed(core, "3GAz<Esc>");
    let after_z = wait_late(core, waiter, (win, b), (3, after_y.newest().tick), probe);
    deliver(core, 2, probe);

    let dropped = seen(core, win, b, v1);
    assert_eq!(
        dropped.frame.map(|f| (f.tick, f.body_version)),
        Some((t1, v1)),
        "with two newer bodies' tables dropped, window {win}'s frame must keep the tick {t1} of \
         the table Neovim last took and name that table's body {v1}; left is the frame's (tick, \
         body_version). The read is {dropped:?}"
    );
    assert_eq!(
        dropped.asked.as_ref().map(|body| body.tick),
        Some(t1),
        "in the same read, in_place_body({b}, {v1}) must answer the named body, at tick {t1}; \
         left is the tick of the body it answered, None when it answered none. The read is \
         {dropped:?}"
    );
    let newest = dropped.newest();
    assert!(
        newest.version != v1 && newest.tick > t1,
        "in the same read, preview_bodies must hold a newer body than the named {v1}, past its \
         tick {t1}; it holds version {} at tick {}",
        newest.version,
        newest.tick
    );

    ex_command(core, RESTORE);
    feed(core, "3GAw<Esc>");
    let t4 = after_z.newest().tick.max(newest.tick);
    let taken = wait_seen(
        core,
        waiter,
        case.at(v1),
        &format!(
            "after RESTORE and 3GAw<Esc>, the frame's tick to be the newest body's, past {t4}, \
             and the marks to be that body's"
        ),
        |read| {
            read.current()
                && read
                    .newest
                    .as_ref()
                    .is_some_and(|n| n.tick > t4 && read.marks == Some(n.version))
        },
    );
    let vn = taken.newest().version;
    assert_eq!(
        taken.frame().body_version,
        vn,
        "once Neovim takes a newer table, the frame must name its body {vn}; left is the frame's \
         body_version. The read is {taken:?}"
    );
    assert_eq!(
        taken.asked, None,
        "once the frame names {vn} and the marks are {vn}, the earlier named body {v1} is neither \
         named, the marks' nor the newest, so in_place_body({b}, {v1}) must answer none; left is \
         what it answered. The read is {taken:?}"
    );
    assert_eq!(
        (taken.marks, taken.held.clone()),
        (Some(vn), vec![vn]),
        "buffer {b}'s held bodies must be the newest body {vn} alone, which the frame names and \
         the marks came from; left is the entry's marks and held versions"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- B3 ----------------------------------------------------------------------------------------

/// B3.
#[test]
fn a_preview_reads_the_newest_body_while_the_frame_names_an_earlier() {
    preview_case(start_panes);
}

/// B3 through a session server.
#[test]
fn a_preview_reads_the_newest_body_while_the_frame_names_an_earlier_through_server() {
    preview_case(start_served_panes);
}

/// B3's body: with a preview and the in-place pane on one buffer, a body whose table is dropped
/// reaches the preview's reader while the frame names the earlier body.
fn preview_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start);
    let (core, waiter, win, b, probe) = (
        &case.core,
        &case.waiter,
        case.win,
        case.buf,
        case.probe.as_path(),
    );
    let start_read = case.settle("before the preview");
    let (v1, t1) = (start_read.frame().body_version, start_read.frame().tick);
    preview_in_another_pane(core, waiter, win, b);
    let active = core.pane_layout().active;
    assert_eq!(
        active,
        Some(case.pane),
        "premise: the in-place pane {} stays active beside the preview it made",
        case.pane
    );
    focus_pane_now(core, waiter, case.pane);

    ex_command(core, DEFER);
    feed(core, "3GAx<Esc>");
    poll_synced(
        core,
        waiter,
        &format!(
            "the preview's reader, preview_body({b}), to answer a body past the named body's tick \
             {t1}; the last observation is its (version, tick)"
        ),
        |c| c.preview_body(b).map(|body| (body.version, body.tick)),
        |body| body.is_some_and(|(_, tick)| tick > t1),
    );
    poll_until(
        waiter,
        "the newer body's offer to reach the late wrapper; the last observation is the count",
        || late_count(core, probe),
        |count| *count >= 1,
    );

    let read = seen(core, win, b, 0);
    assert_eq!(
        (
            read.frame.map(|f| f.body_version),
            read.named.as_ref().map(|body| body.version)
        ),
        (Some(v1), Some(v1)),
        "with the newer body's table dropped, window {win}'s frame must still name {v1}, and \
         in_place_frame answer that body beside it; left is the frame's body_version and the \
         version in_place_frame answered. The read is {read:?}"
    );
    let newest = read.newest.as_ref().map(|body| body.version);
    assert!(
        newest.is_some_and(|version| version != v1),
        "in the same read, preview_bodies, which the preview shows, must hold another body than \
         the named {v1}; it holds {newest:?}"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- B4 ----------------------------------------------------------------------------------------

/// B4.
#[test]
fn a_colour_change_names_the_newer_body_with_no_refit() {
    colour_case(start_panes);
}

/// B4 through a session server.
#[test]
fn a_colour_change_names_the_newer_body_with_no_refit_through_server() {
    colour_case(start_served_panes);
}

/// B4's body: a colour change renders the body again at the same tick, and the first read holding
/// that body has the frame naming it, as it was in all else, while Neovim sends no refit.
fn colour_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start);
    let (core, waiter, win, b, probe) = (
        &case.core,
        &case.waiter,
        case.win,
        case.buf,
        case.probe.as_path(),
    );
    let before = wait_seen(
        core,
        waiter,
        case.at(0),
        "before the colour change, the frame to name the newest body, from whose table the marks \
         came",
        |read| read.settled() && read.marks == read.newest.as_ref().map(|n| n.version),
    );
    let f0 = before.frame();
    let (v0, t0) = (f0.body_version, f0.tick);
    count_notifications(core);
    ex_command(core, "doautocmd ColorScheme");

    let recoloured = wait_seen(
        core,
        waiter,
        case.at(v0),
        &format!("after the colour change, a newest body past {v0}"),
        |read| read.newest.as_ref().is_some_and(|n| n.version > v0),
    );
    let newest = recoloured.newest();
    let frame = recoloured.frame;
    let lines = |f: &InPlaceFrame| (f.tick, spans(f), f.rows);
    assert_eq!(
        (
            frame.map(|f| f.body_version),
            frame.as_ref().map(lines),
            newest.tick
        ),
        (Some(newest.version), Some(lines(&f0)), t0),
        "in the first read holding the body a colour change rendered, window {win}'s frame must \
         name it, its tick, lines and rows as before, and the body must be at the tick {t0} it \
         re-renders (premise P2); left is the frame's body_version, its (tick, spans, rows) and \
         the body's tick, right the new version, the frame's before and {t0}"
    );
    assert_eq!(
        recoloured.asked, None,
        "in the same read, the body {v0} rendered before the colour change is no longer named, \
         the marks' nor the newest, so in_place_body({b}, {v0}) must answer none; left is what \
         it answered. The read is {recoloured:?}"
    );

    sync_settle(core, waiter, NEGATIVE_SETTLE);
    let refits = notification_count(core, "wolf_refit", probe);
    assert_eq!(
        refits, 0,
        "a colour change types nothing and moves no cursor, so Neovim must send no wolf_refit \
         after it; left is how many it sent"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- B5 ----------------------------------------------------------------------------------------

/// B5.
#[test]
fn two_windows_name_one_body_held_once() {
    two_windows_case(start_panes);
}

/// B5 through a session server.
#[test]
fn two_windows_name_one_body_held_once_through_server() {
    two_windows_case(start_served_panes);
}

/// What one read held of two windows on one buffer.
#[derive(Debug)]
struct Pair {
    /// Each window's frame.
    frames: [Option<InPlaceFrame>; 2],
    /// The newest body's `(version, tick)`.
    newest: Option<(u64, u64)>,
    /// The version of each body the buffer's `in_place_bodies` entry holds.
    held: Vec<u64>,
    /// Whether `in_place_frame` answered both windows with one body's HTML.
    shared: Option<bool>,
}

/// B5's body: two windows editing one buffer in place each have a frame, both naming one body,
/// which the snapshot holds once.
fn two_windows_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start);
    let (core, waiter, win, b) = (&case.core, &case.waiter, case.win, case.buf);
    case.settle("before the split");
    let (pane, layout) = split_by_op(core, waiter, SplitOrientation::Vertical);
    let other = pane_window(&layout, pane);

    let pair = poll_synced(
        core,
        waiter,
        &format!(
            "windows {win} and {other} each to have a frame at the newest body's tick; the last \
             observation is one read of both"
        ),
        |c| {
            let snap = c.read_snapshot();
            let named = (snap.in_place_frame(win), snap.in_place_frame(other));
            Pair {
                frames: [win, other].map(|w| snap.in_place_frames.get(&w).copied()),
                newest: snap.preview_bodies.get(&b).map(|n| (n.version, n.tick)),
                held: snap.in_place_bodies.get(&b).map_or_else(Vec::new, |entry| {
                    entry.bodies.iter().map(|body| body.version).collect()
                }),
                shared: match named {
                    (Some((_, one)), Some((_, two))) => Some(Arc::ptr_eq(&one.body, &two.body)),
                    _ => None,
                },
            }
        },
        |pair| {
            pair.frames.iter().all(|frame| {
                frame
                    .zip(pair.newest)
                    .is_some_and(|(f, (_, tick))| f.tick == tick)
            })
        },
    );
    let versions = pair.frames.map(|frame| frame.map(|f| f.body_version));
    assert_eq!(
        versions[0], versions[1],
        "windows {win} and {other}, at one tick of buffer {b}, must name the same body; left is \
         {win}'s body_version, right {other}'s. The read is {pair:?}"
    );
    let v = versions[0].expect("the poll returned only once both frames were there");
    let count = pair.held.iter().filter(|held| **held == v).count();
    assert_eq!(
        count, 1,
        "the body {v} both frames name must be held once in buffer {b}'s in_place_bodies entry; \
         left is how often its version appears among {:?}",
        pair.held
    );
    assert_eq!(
        pair.shared,
        Some(true),
        "in_place_frame must answer both windows with the one body held, its HTML shared; left \
         is whether the two bodies' HTML is one allocation, None when either window had none"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- B6 ----------------------------------------------------------------------------------------

/// B6: a session client's fold state and published snapshot hold the server's frame and the body
/// it names, the take of a table included, after the first frame, a colour change and an edit,
/// folded from the records the client is sent rather than healed by a resync.
#[test]
fn a_session_clients_snapshot_holds_the_servers_frames_and_bodies() {
    let _lock = hold_setting();
    set_setting(true);
    let cwd = std::fs::canonicalize(fresh_cwd()).expect("failed to canonicalize the cwd");
    std::fs::write(cwd.join(DOC), FRAMES_DOC).expect("failed to write the case's document");
    let served = serve(
        config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions::default(),
    );
    let (client, waiter) = (&served.client, &served.waiter);
    let layout = wait_first_pane(client, waiter);
    let win = pane_window(&layout, first_pane(&layout));
    edit_in(client, waiter, win, DOC);
    let b = window_bufnr(client, win).expect("edit_in returned only once the window showed it");
    assert_units(client, waiter, b, &FRAMES_UNITS);

    let named = |s: &Snapshot| s.in_place_frame(win).map(|(f, _)| *f);
    let newest = |s: &Snapshot| s.preview_bodies.get(&b).map(|n| (n.version, n.tick));
    let (_, first) = poll_states_match(
        waiter,
        &served.server,
        &format!("the client's states to equal the server's with window {win}'s frame and body"),
        || client.replica_states(),
        |s| named(s).is_some(),
    );
    let v1 = named(&first).map_or(0, |f| f.body_version);

    ex_command(client, "doautocmd ColorScheme");
    let (_, recoloured) = poll_states_match(
        waiter,
        &served.server,
        &format!(
            "after a colour change, the client's states to equal the server's with window {win}'s \
             frame naming the newest body, past {v1}"
        ),
        || client.replica_states(),
        |s| {
            named(s)
                .zip(newest(s))
                .is_some_and(|(f, (version, _))| f.body_version > v1 && f.body_version == version)
        },
    );
    let t2 = newest(&recoloured).map_or(0, |(_, tick)| tick);

    feed(client, "4Go<Esc>");
    poll_states_match(
        waiter,
        &served.server,
        &format!(
            "after o<Esc> on line 4, the client's states to equal the server's with window {win}'s \
             frame naming the newest body, at its tick past {t2}"
        ),
        || client.replica_states(),
        |s| {
            named(s).zip(newest(s)).is_some_and(|(f, (version, tick))| {
                f.body_version == version && f.tick == tick && tick > t2
            })
        },
    );
    assert_eq!(
        client.divergences(),
        0,
        "the client must fold window {win}'s frames and their bodies from the records it is sent, \
         so no digest may disagree with its replica and resync it; left is its count of \
         divergences"
    );
    served.end();
}

// --- B7 ----------------------------------------------------------------------------------------

/// B7.
#[test]
fn the_frame_and_its_body_go_when_the_pane_flips_plain_and_come_back() {
    flip_case(start_panes);
}

/// B7 through a session server.
#[test]
fn the_frame_and_its_body_go_when_the_pane_flips_plain_and_come_back_through_server() {
    flip_case(start_served_panes);
}

/// B7's body: the pane flipped plain loses the window's frame and the buffer's held bodies, and
/// flipped back has a frame and its body again.
fn flip_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start);
    let (core, waiter, win, b) = (&case.core, &case.waiter, case.win, case.buf);
    let before = case.settle("before the flip");
    assert!(
        before.named.is_some(),
        "premise: window {win}'s frame has its body beside it before the flip; the read is \
         {before:?}"
    );

    flip(core, "the case's pane from in place to plain");
    poll_synced(
        core,
        waiter,
        &format!(
            "once the pane is plain, window {win}'s frame and buffer {b}'s in_place_bodies entry \
             to go; the last observation is whether each stands"
        ),
        |c| {
            let snap = c.read_snapshot();
            (
                snap.in_place_frames.contains_key(&win),
                snap.in_place_bodies.contains_key(&b),
            )
        },
        |stands| *stands == (false, false),
    );

    flip(core, "the case's pane back to in place");
    wait_seen(
        core,
        waiter,
        case.at(0),
        "once the pane is in place again, in_place_frame to answer a frame and its body",
        |read| read.named.is_some(),
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- B8 ----------------------------------------------------------------------------------------

/// B8: after a Neovim restart, the window the restarted Neovim shows the document in has a frame
/// and its body again with no edit, and no body from before the restart is held. In process
/// alone, for I11's reason in `edit_in_place_page.rs`.
#[test]
fn the_frame_and_its_body_come_back_after_a_restart() {
    let _lock = hold_setting();
    let case = start_on(start_panes);
    let (core, waiter) = (&case.core, &case.waiter);
    let before = case.settle("before the restart").newest().version;

    self_sigkill(core);
    poll_until(
        waiter,
        "liveness() to become Dead after the SIGKILL",
        || core.liveness(),
        |l| *l == Liveness::Dead,
    );
    assert!(
        matches!(core.restart_nvim(), Ok(true)),
        "premise: restart_nvim from Dead must respawn Neovim"
    );
    let w = poll_until(
        waiter,
        &format!("premise: the restarted Neovim's active window to have a grid and show {DOC}"),
        || {
            let active = core.read_snapshot().active_win;
            active.filter(|w| window_file(core, *w).as_deref() == Some(DOC))
        },
        |w| w.is_some_and(|w| grid_of_win(core, w).is_some()),
    )
    .expect("poll_until returned only once the active window showed the document");
    let b2 = window_bufnr(core, w).expect("the poll returned only once the window showed a buffer");

    poll_synced(
        core,
        waiter,
        &format!(
            "with no key sent, in_place_frame({w}) in the restarted Neovim to answer a body past \
             {before}, the newest before the restart, and no body of a version at or below it to \
             be held or newest; the last observation is the read of window {w} and buffer {b2} \
             and the old versions held"
        ),
        |c| {
            let snap = c.read_snapshot();
            let old: Vec<u64> = snap
                .in_place_bodies
                .values()
                .flat_map(|entry| entry.bodies.iter())
                .chain(snap.preview_bodies.values())
                .map(|body| body.version)
                .filter(|version| *version <= before)
                .collect();
            (Seen::in_snapshot(&snap, w, b2, 0), old)
        },
        |(read, old)| read.named.as_ref().is_some_and(|n| n.version > before) && old.is_empty(),
    );
    case.core.shutdown().expect("shutdown should be Ok");
}

// --- B9 ----------------------------------------------------------------------------------------

/// B9.
#[test]
fn no_read_sees_a_frame_without_its_body_while_typing() {
    typing_case(start_panes);
}

/// B9 through a session server.
#[test]
fn no_read_sees_a_frame_without_its_body_while_typing_through_server() {
    typing_case(start_served_panes);
}

/// Each frame of `snap` whose body `in_place_body` does not answer at the frame's tick, described
/// with `at`, the phase and key of the read.
fn unnamed_frames(snap: &Snapshot, at: &str) -> Vec<String> {
    snap.in_place_frames
        .iter()
        .filter_map(|(win, frame)| {
            let tick = snap
                .in_place_body(frame.source_bufnr, frame.body_version)
                .map(|body| body.tick);
            (tick != Some(frame.tick)).then(|| {
                format!("{at}: window {win}'s frame {frame:?} beside a body at tick {tick:?}")
            })
        })
        .collect()
}

/// The keys of one of B9's phases, sent from insert mode: letters, and every
/// [`NEW_LINE_EVERY`]th key `<Esc>o`.
fn typed_keys() -> Vec<String> {
    let letters: Vec<char> = "typingpace".chars().collect();
    (1..=TYPED_KEYS)
        .map(|i| {
            if i % NEW_LINE_EVERY == 0 {
                "<Esc>o".to_owned()
            } else {
                letters[i % letters.len()].to_string()
            }
        })
        .collect()
}

/// B9's body: while the user types, plainly and then with [`HOLD`] answering each offer, every
/// read of the snapshot gets each frame's body. A premise at the end: the second phase saw the
/// marks apart from the body the frame names.
fn typing_case<C: CoreApi>(start: fn() -> Panes<C>) {
    let _lock = hold_setting();
    let case = start_on(start);
    let (core, win, b) = (&case.core, case.win, case.buf);
    case.settle("before typing");

    let mut misses = Vec::new();
    let mut apart = false;
    for phase in 1..=2 {
        if phase == 2 {
            feed(core, "<Esc>");
            ex_command(core, HOLD);
        }
        feed(core, "Go");
        for (i, keys) in typed_keys().iter().enumerate() {
            feed(core, keys);
            for _ in 0..READS_PER_KEY {
                let snap = core.read_snapshot();
                misses.extend(unnamed_frames(&snap, &format!("phase {phase}, key {i}")));
                let marks = snap.in_place_bodies.get(&b).map(|entry| entry.marks);
                let named = snap.in_place_frames.get(&win).map(|f| f.body_version);
                if phase == 2 && marks.is_some() && named.is_some() && marks != named {
                    apart = true;
                }
                drop(snap);
                std::thread::sleep(READ_GAP);
            }
        }
    }
    assert!(
        misses.is_empty(),
        "every read while typing must get each frame's body, at the frame's tick, from the read \
         holding the frame; {} reads did not, the first of them: {:?}",
        misses.len(),
        misses.iter().take(5).collect::<Vec<_>>()
    );
    assert!(
        apart,
        "premise: with HOLD answering each offer as taken while Neovim keeps its marks, some read \
         of phase 2 shows buffer {b}'s marks at another version than window {win}'s frame names; \
         none did"
    );
    case.core.shutdown().expect("shutdown should be Ok");
}
