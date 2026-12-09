//! Tests for app-level file semantics delegated to nvim: opening an existing
//! markdown file (with a syntax-highlight smoke check), saving the current
//! buffer, saving to a new path, and a save pinned to its buffer, which writes
//! nothing once Neovim restarted after the pin. Requires a real nvim via `WOLF_NVIM_BIN`.

mod common;

use std::time::Duration;

use common::{ch, key, FLUSH_TIMEOUT};
use wolf_core::{InputEvent, Key, Liveness};

/// Heading content used by the open + highlight test.
const HEADING_DOC: &str = "# Title\nbody text here\n";

/// Text typed into the save tests.
const SAVE_TEXT: &str = "saved content line";

/// How long to wait for a `write`/`saveas` to land on disk before re-checking.
/// Save is delegated to nvim and the file appears asynchronously.
const SAVE_POLL_TIMEOUT: Duration = Duration::from_secs(10);
const SAVE_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Polls `path` until it exists and contains `needle`, or panics after timeout.
fn wait_for_file_contains(path: &std::path::Path, needle: &str) -> String {
    let deadline = std::time::Instant::now() + SAVE_POLL_TIMEOUT;
    loop {
        if let Ok(contents) = std::fs::read_to_string(path) {
            if contents.contains(needle) {
                return contents;
            }
        }
        if std::time::Instant::now() >= deadline {
            let dump =
                std::fs::read_to_string(path).unwrap_or_else(|e| format!("<unreadable: {e}>"));
            panic!(
                "timed out waiting for {} to contain {needle:?}; current contents: {dump:?}",
                path.display()
            );
        }
        std::thread::sleep(SAVE_POLL_INTERVAL);
    }
}

#[test]
fn open_existing_markdown() {
    let (core, waiter, _file) = common::start_core_with_temp_md(HEADING_DOC);

    // Treesitter's highlights can land after the open's frame, so the hl_ids of the first
    // non-space cells of the heading (row 0) and the body (row 1) are polled until they differ.
    let (row0, _, _) = common::poll_until(
        &waiter,
        "the heading's first non-space cell to carry a different hl_id from the body's \
         (markdown syntax highlighting)",
        || {
            let snap = core.read_snapshot();
            let grid = snap.active_grid();
            let row0 = grid.row_text(0);
            let row1 = grid.row_text(1);
            let heading_hl = first_non_space_col(&row0)
                .and_then(|c| grid.cell(0, c))
                .map(|cell| cell.hl_id);
            let body_hl = first_non_space_col(&row1)
                .and_then(|c| grid.cell(1, c))
                .map(|cell| cell.hl_id);
            (row0, heading_hl, body_hl)
        },
        |(_, heading_hl, body_hl)| {
            heading_hl.is_some() && body_hl.is_some() && heading_hl != body_hl
        },
    );

    assert!(
        row0.contains("# Title"),
        "row 0 should contain the heading text; got {row0:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

#[test]
fn save_writes_file() {
    // Open an empty, named .md so `Save` (nvim `write`) has a target path.
    let (core, waiter, file) = common::start_core_with_temp_md("");

    waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || {
        core.send_input(ch('i'));
        common::type_str(&core, SAVE_TEXT);
        core.send_input(key(Key::Esc));
    });

    core.send_input(InputEvent::Save);

    let contents = wait_for_file_contains(file.path(), SAVE_TEXT);
    assert!(
        contents.contains(SAVE_TEXT),
        "saved file should contain the typed text; got {contents:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

#[test]
fn save_as_new_path() {
    // Start with a bare core (no named buffer) and type into it.
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);

    waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || {
        core.send_input(ch('i'));
        common::type_str(&core, SAVE_TEXT);
        core.send_input(key(Key::Esc));
    });

    // SaveAs to a brand-new path that does not yet exist on disk.
    let (_dir, path) = common::temp_md_path();
    assert!(
        !path.exists(),
        "precondition: SaveAs target should not exist yet"
    );

    core.send_input(InputEvent::SaveAs {
        path: path.clone(),
        force: false,
    });

    let contents = wait_for_file_contains(&path, SAVE_TEXT);
    assert!(
        contents.contains(SAVE_TEXT),
        "SaveAs target should contain the typed text; got {contents:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Text seeded into the file a `SaveAs` is aimed at, so the overwrite pair can tell
/// "the file was left alone" from "the file was replaced".
///
/// Deliberately unlike [`SAVE_TEXT`]: the whole discrimination in the tests below is
/// which of the two strings the file holds afterwards, so a needle that appeared in
/// both would make the negative test pass on the positive test's outcome.
const ORIGINAL_TEXT: &str = "original untouched line";

/// How long to let a non-forcing `SaveAs` fail before reading the target back.
///
/// A NEGATIVE assertion needs a settle rather than a poll: there is no file event to
/// wait for, so the only honest way to say "it was not overwritten" is to give the
/// write every chance to land first. Sized generously against the positive test's
/// measured latency — [`save_as_with_force_overwrites`] polls the same round trip and
/// its poll budget is [`SAVE_POLL_TIMEOUT`] — so a green here is not a race won.
const REFUSAL_SETTLE: Duration = Duration::from_secs(3);

/// Polls `read` until it answers `Some`, or panics after [`SAVE_POLL_TIMEOUT`].
///
/// Used for `current_file`, which arrives out of band on the `wolf_current_file`
/// notification and does NOT bump `seq`, so `wait_for_flush` cannot be used for it.
fn wait_for<T>(what: &str, read: impl Fn() -> Option<T>) -> T {
    let deadline = std::time::Instant::now() + SAVE_POLL_TIMEOUT;
    loop {
        if let Some(value) = read() {
            return value;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timed out after {SAVE_POLL_TIMEOUT:?} waiting for {what}"
        );
        std::thread::sleep(SAVE_POLL_INTERVAL);
    }
}

/// The path `Snapshot::current_file` will carry once `path` becomes the buffer's name.
///
/// `wolf_core::redraw::decode` CANONICALIZES every path core stores, while `tempfile`
/// builds its paths out of `TMPDIR` verbatim. On a host whose `TMPDIR` resolves through
/// a symlink the two spellings name one file and never compare equal, so a poll against
/// the raw path spins to its deadline and reports a rename that in fact happened. The
/// fallback matches core's own: a path that cannot be canonicalized is used as it is.
fn as_core_spells_it(path: &std::path::Path) -> std::path::PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Polls `Snapshot::current_file` until it is `want`, and returns the LAST value it
/// read whether or not that ever happened.
///
/// Returning rather than panicking on the deadline is the point: the caller's own
/// `assert_eq!` then names both the value it wanted and the value it actually saw.
/// [`wait_for`]'s timeout panic can say only what it was waiting for, which on this
/// particular wait sends the reader to look at the rename path when the difference may
/// be nothing but a path spelling — see [`as_core_spells_it`].
fn wait_for_current_file(
    core: &wolf_core::WolfCore,
    want: &std::path::Path,
) -> Option<std::path::PathBuf> {
    let deadline = std::time::Instant::now() + SAVE_POLL_TIMEOUT;
    loop {
        let current = core.read_snapshot().current_file.clone();
        if current.as_deref() == Some(want) || std::time::Instant::now() >= deadline {
            return current;
        }
        std::thread::sleep(SAVE_POLL_INTERVAL);
    }
}

/// A live core whose focused buffer holds [`SAVE_TEXT`], plus an EXISTING file on disk
/// holding [`ORIGINAL_TEXT`] for a `SaveAs` to be aimed at.
///
/// The temp guards are held here and never read: dropping either would delete the file
/// out from under the assertions.
struct OverwriteFixture {
    core: wolf_core::WolfCore,
    /// The existing file a `SaveAs` is aimed at.
    target_path: std::path::PathBuf,
    /// The buffer's OWN file, kept so its path can be compared against the target.
    source: tempfile::NamedTempFile,
    _waiter: common::FlushWaiter,
    _target: tempfile::NamedTempFile,
}

/// Builds an [`OverwriteFixture`].
///
/// The two `SaveAs` tests below share this because the interesting difference between
/// them is one boolean, and a setup written twice would let them drift apart.
///
/// TWO files, not one: the buffer being saved must be a DIFFERENT buffer from the one
/// on disk, or `saveas` would be aimed at the buffer's own name and the `E13` arm
/// would never be reached at all.
fn start_core_over_an_existing_target() -> OverwriteFixture {
    let target = common::temp_md(ORIGINAL_TEXT);
    let target_path = target.path().to_path_buf();

    // The buffer that will be saved AS the target: its own separate file, opened
    // through the ordinary path so it carries a real name of its own.
    let (core, waiter, source) = common::start_core_with_temp_md("");

    waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || {
        core.send_input(ch('i'));
        common::type_str(&core, SAVE_TEXT);
        core.send_input(key(Key::Esc));
    });

    OverwriteFixture {
        core,
        target_path,
        source,
        _waiter: waiter,
        _target: target,
    }
}

/// A non-forcing `SaveAs` refuses to clobber an existing file, and leaves the buffer's
/// own name untouched.
///
/// ## What it discriminates
///
/// This is the arm the front end must NOT take, and the reason `force` exists at all:
/// plain `saveas` fails `E13: File exists`, which `runtime/nvim/init.lua`'s
/// `wolf_path_cmd` shows only as a message toast: no return value reports it and no
/// file changes.
///
/// Two observables, and the pair is the point. The NEGATIVE half (the file still holds
/// [`ORIGINAL_TEXT`] and not [`SAVE_TEXT`]) could be satisfied by a write that merely
/// had not landed yet, so the POSITIVE half is what rules that out: `:saveas` fires
/// `BufFilePost`, which `runtime/nvim/init.lua`'s current-file autocmd emits on, so a
/// SUCCESSFUL rename would have moved `Snapshot::current_file` to the target. Reading
/// it back still on the source's own path says the rename did not happen, rather than
/// that it has not happened yet.
#[test]
fn save_as_refuses_to_overwrite_without_force() {
    // Destructured rather than held as one value so `core.shutdown()` can consume the
    // core at the end; the two guard bindings keep both temp files alive until then.
    let OverwriteFixture {
        core,
        target_path,
        source,
        _waiter,
        _target,
    } = start_core_over_an_existing_target();

    // Precondition: the file really is on disk with the original text, and the buffer
    // really is a different one. Without both, the assertions below are about nothing.
    let before = std::fs::read_to_string(&target_path).expect("target file should exist on disk");
    assert!(
        before.contains(ORIGINAL_TEXT),
        "precondition: the SaveAs target should hold {ORIGINAL_TEXT:?} before the save; got \
         {before:?}"
    );
    assert!(
        !before.contains(SAVE_TEXT),
        "precondition: the SaveAs target must NOT already contain {SAVE_TEXT:?}, or the negative \
         assertion below would be satisfied by the fixture rather than by the refusal; got \
         {before:?}"
    );
    assert_ne!(
        target_path,
        source.path(),
        "precondition: the buffer being saved and the SaveAs target must be DIFFERENT files, or \
         `saveas` is aimed at the buffer's own name and the E13 arm is never reached"
    );
    let source_path = wait_for("the source buffer's current_file", || {
        core.read_snapshot().current_file.clone()
    });

    core.send_input(InputEvent::SaveAs {
        path: target_path.clone(),
        force: false,
    });

    // A settle, not a poll: there is no event that says "the write did not happen".
    // See REFUSAL_SETTLE for why this is not a race.
    std::thread::sleep(REFUSAL_SETTLE);

    let after = std::fs::read_to_string(&target_path).expect("target file should still exist");
    assert!(
        after.contains(ORIGINAL_TEXT),
        "a non-forcing SaveAs overwrote an existing file. `saveas` without `!` must fail `E13: \
         File exists` and leave the target alone — that failure is what a caller with its own \
         confirming dialog opts OUT of by passing force: true, and it is why the flag exists at \
         all. If this arm force-overwrites, every SaveAs in the API is destructive by default, \
         including from a front end that never asked the user. Target contents were {after:?}."
    );
    assert!(
        !after.contains(SAVE_TEXT),
        "a non-forcing SaveAs wrote the BUFFER's text into an existing file. Same finding as \
         above, seen from the other side: {SAVE_TEXT:?} exists only in the buffer, so its presence \
         on disk means the write landed. Target contents were {after:?}."
    );

    // The positive half keeps the two negatives from being a timing artefact: a successful
    // `:saveas` renames the buffer and fires `BufFilePost`, moving `current_file` to the target.
    let current = core.read_snapshot().current_file.clone();
    assert_eq!(
        current.as_deref(),
        Some(source_path.as_path()),
        "after a REFUSED SaveAs the buffer's current_file is {current:?}, not the source path it \
         started on. `:saveas` renames the buffer and fires BufFilePost, which init.lua's \
         current-file autocmd emits on, so a moved current_file means the rename SUCCEEDED — which \
         makes the two assertions above a race this run happened to win rather than evidence of a \
         refusal. If current_file has moved to {} while the file on disk is unchanged, the finding \
         is in the rename path rather than in the write.",
        target_path.display()
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A forcing `SaveAs` overwrites an existing file, and renames the buffer to it.
///
/// The positive half of the pair, and the evidence for the whole `force` flag: it is
/// what the GTK front end requests, because its own dialog has already confirmed the
/// overwrite (`wolf_gnome::save_ui::save_as_target` pins the request side; only this
/// test can say the request has the effect it claims).
#[test]
fn save_as_with_force_overwrites() {
    let OverwriteFixture {
        core,
        target_path,
        source,
        _waiter,
        _target,
    } = start_core_over_an_existing_target();

    let before = std::fs::read_to_string(&target_path).expect("target file should exist on disk");
    assert!(
        before.contains(ORIGINAL_TEXT) && !before.contains(SAVE_TEXT),
        "precondition: the SaveAs target should hold {ORIGINAL_TEXT:?} and not {SAVE_TEXT:?} \
         before the save, or the poll below would be satisfied the instant it starts and this test \
         would prove nothing; got {before:?}"
    );
    assert_ne!(
        target_path,
        source.path(),
        "precondition: the buffer being saved and the SaveAs target must be DIFFERENT files, or \
         this test is not an overwrite at all"
    );

    core.send_input(InputEvent::SaveAs {
        path: target_path.clone(),
        force: true,
    });

    let contents = wait_for_file_contains(&target_path, SAVE_TEXT);
    assert!(
        contents.contains(SAVE_TEXT),
        "a forcing SaveAs should have replaced the target's contents with the buffer's; got \
         {contents:?}"
    );
    assert!(
        !contents.contains(ORIGINAL_TEXT),
        "a forcing SaveAs left {ORIGINAL_TEXT:?} in the target, so the buffer was APPENDED to the \
         existing file rather than written over it. `:saveas!` writes the whole buffer, so the \
         original line must be gone; contents were {contents:?}."
    );

    // Rename half: without it, a green above is consistent with a one-off write. Compare against
    // the path as core spells it (see `as_core_spells_it`); the failure names the observed value.
    let expected = as_core_spells_it(&target_path);
    let current = wait_for_current_file(&core, &expected);
    assert_eq!(
        current.as_deref(),
        Some(expected.as_path()),
        "after a forcing SaveAs the buffer's current_file is {current:?}, not the target path \
         {expected:?} (canonicalized from {}). `:saveas!` RENAMES the buffer — that is what \
         distinguishes it from a plain write to another file — and fires BufFilePost, which \
         init.lua's current-file autocmd emits on. A current_file left on the old path means the \
         buffer's later saves would go somewhere the user did not choose, while this test's file \
         assertions above would still be green. If the two paths differ only in spelling, the \
         rename DID happen and the finding is in `as_core_spells_it`.",
        target_path.display()
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Text typed into the unnamed buffer `SaveBufferAs` is pinned to.
const PINNED_TEXT: &str = "pinned buffer sentinel";

/// Text of the named buffer that is current when `SaveBufferAs` runs, unlike [`PINNED_TEXT`]
/// so the new file tells which buffer was written.
const CURRENT_TEXT: &str = "current buffer words";

/// `SaveBufferAs` writes the buffer it names, not the current one: an unnamed buffer A holding
/// [`PINNED_TEXT`] is saved to a new path while a named buffer B is current.
///
/// The new file must hold A's text, A must be named after it, and B must stay current, under
/// its own name, with its file untouched. `'hidden'` is on by default, so `:edit` of B keeps
/// A's unsaved text loaded. A comes from a typed `:enew`, since `runtime/nvim/init.lua` names
/// the startup buffer `Untitled.md`.
#[test]
fn save_buffer_as_writes_the_pinned_buffer() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || {
        common::ex_command(&core, "enew");
        core.send_input(ch('i'));
        common::type_str(&core, PINNED_TEXT);
        core.send_input(key(Key::Esc));
    });
    let pinned = common::poll_until(
        &waiter,
        "premise: the unnamed buffer A of the typed `:enew` in win_buffers. A named buffer means \
         `:enew` did not run, or init.lua named its buffer",
        || {
            let snap = core.read_snapshot();
            snap.active_win
                .and_then(|win| snap.win_buffers.get(&win))
                .filter(|entry| entry.path.is_none())
                .map(|entry| entry.bufnr)
        },
        |bufnr| bufnr.is_some_and(|n| n > 0),
    )
    .unwrap_or_default();

    let other = common::temp_md(CURRENT_TEXT);
    let other_path = as_core_spells_it(other.path());
    core.send_input(InputEvent::Open {
        path: other.path().to_path_buf(),
    });
    let current = wait_for_current_file(&core, &other_path);
    assert_eq!(
        current.as_deref(),
        Some(other_path.as_path()),
        "premise: Open must make B current, or the save below is not aimed past the current \
         buffer"
    );

    let (_dir, path) = common::temp_md_path();
    assert!(
        !path.exists(),
        "premise: the SaveBufferAs target must not exist yet"
    );
    core.send_input(InputEvent::SaveBufferAs {
        buf: pinned,
        path: path.clone(),
        force: false,
    });

    let written = common::poll_until(
        &waiter,
        "the new file to hold buffer A's text. Buffer B's text means SaveBufferAs wrote the \
         current buffer, not the pinned one; no file means the save failed, so the toast or the \
         log holds the error",
        || std::fs::read_to_string(&path).ok(),
        |text| text.as_deref().is_some_and(|t| t.contains(PINNED_TEXT)),
    )
    .unwrap_or_default();
    assert!(
        !written.contains(CURRENT_TEXT),
        "the new file holds both buffers' text, so B was written too: {written:?}"
    );

    let want = as_core_spells_it(&path);
    let renamed = common::poll_until(
        &waiter,
        "buffer A to be named after the new file and unmodified, as `:saveas` leaves it. A \
         still unnamed means the write went through `:write` or `:saveas` was run on another \
         buffer",
        || {
            core.list_buffers()
                .into_iter()
                .find(|info| info.bufnr == pinned)
                .map(|info| {
                    (
                        as_core_spells_it(std::path::Path::new(&info.name)),
                        info.modified,
                    )
                })
        },
        |found| {
            found
                .as_ref()
                .is_some_and(|(name, modified)| *name == want && !modified)
        },
    );
    assert!(
        renamed.is_some(),
        "buffer A must still be listed: {renamed:?}"
    );

    let shown = {
        let snap = core.read_snapshot();
        snap.active_win
            .and_then(|win| snap.win_buffers.get(&win))
            .map(|entry| (entry.bufnr, entry.path.clone()))
    };
    assert_eq!(
        shown.as_ref().map(|(_, path)| path.clone()),
        Some(Some(other_path.clone())),
        "the current window must still show B under its own name; A's number {pinned} or the new \
         path means the save switched the window to A or renamed B, so the user's view moved \
         under them: {shown:?}"
    );
    assert_ne!(
        shown.map(|(bufnr, _)| bufnr),
        Some(pinned),
        "the current window must not show the pinned buffer A"
    );
    assert_eq!(
        std::fs::read_to_string(other.path()).ok().as_deref(),
        Some(CURRENT_TEXT),
        "B's own file must be untouched: other text means the save wrote B too"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Text typed into the fresh Neovim's buffer after a restart, which only a save pinned after
/// that restart may write.
const RESTARTED_TEXT: &str = "typed after the respawn";

/// Text typed into the buffer a save pinned with no restart between writes.
const UNRESTARTED_TEXT: &str = "same instance throughout";

/// Polls the active window's `win_buffers` entry until it names a buffer, and returns its number.
fn focused_bufnr(core: &wolf_core::WolfCore, waiter: &common::FlushWaiter, what: &str) -> i64 {
    common::poll_until(
        waiter,
        &format!("premise: the active window's buffer in win_buffers {what}"),
        || {
            let snap = core.read_snapshot();
            snap.active_win
                .and_then(|win| snap.win_buffers.get(&win))
                .map(|entry| entry.bufnr)
        },
        |bufnr| bufnr.is_some_and(|n| n > 0),
    )
    .unwrap_or_default()
}

/// A `SaveBufferAs` pinned before a restart writes nothing and renames no buffer, and the
/// message toast says the save did not happen.
///
/// A restart renumbers buffers, so the number pinned in the old Neovim can name another buffer
/// in the fresh one. Measured on the pinned Neovim: both instances' startup buffer is `1`, since
/// `runtime/nvim/init.lua` names that buffer rather than making another, so here the stale number
/// names a live buffer, and an unrefused save would write it. A2 confirms this under core.
///
/// The restart reopens the dead Neovim's files, which can leave another buffer current, so the
/// test shows buffer `pinned` again in the active window before it types.
///
/// The last save is pinned after the restart, to the same number and path, and must write. It
/// shows that the fresh buffer was writable there, so the refusal is not a failed write, and
/// that `restart_generation` moved with the restart. The typing before it is asserted only
/// through that write, so that this save is what fails when the generation does not move.
#[test]
fn save_buffer_as_pinned_before_a_restart_writes_nothing() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let pinned = focused_bufnr(&core, &waiter, "before the restart");
    let generation = core.restart_generation();

    common::self_sigkill(&core);
    common::poll_until(
        &waiter,
        "liveness() to become Dead after the self-SIGKILL",
        || core.liveness(),
        |l| *l == Liveness::Dead,
    );
    let restarted = core
        .restart_nvim()
        .unwrap_or_else(|e| panic!("restart_nvim after the SIGKILL must be Ok, got {e:?}"));
    assert!(
        restarted,
        "premise: restart_nvim() after the SIGKILL must report a respawn (Ok(true)); Ok(false) \
         means it left the dead Neovim in place, so no restart came between pin and save"
    );

    // `list_buffers` answers only once the pump applied the restart's reopen, queued before it.
    let _ = core.list_buffers();
    let win = common::active_window(&core, &waiter);
    core.switch_buffer(win, pinned);
    common::poll_until(
        &waiter,
        &format!(
            "A2, a premise: the fresh Neovim's active window {win} to show buffer {pinned}, the \
             number pinned before the restart. A timeout means the stale number names no buffer \
             in the fresh Neovim, so a write refused here would also fail without the \
             generation check"
        ),
        || {
            let snap = core.read_snapshot();
            snap.active_win
                .and_then(|win| snap.win_buffers.get(&win))
                .map(|entry| entry.bufnr)
        },
        |bufnr| *bufnr == Some(pinned),
    );

    core.send_input(ch('i'));
    common::type_str(&core, RESTARTED_TEXT);
    core.send_input(key(Key::Esc));

    let name_before = core
        .list_buffers()
        .into_iter()
        .find(|info| info.bufnr == pinned)
        .map(|info| info.name);
    assert!(
        name_before.is_some(),
        "premise: buffer {pinned} must be listed in the fresh Neovim, or the save below has no \
         buffer to write and A3 holds for that reason alone"
    );

    let (_dir, path) = common::temp_md_path();
    assert!(
        !path.exists(),
        "premise: the SaveBufferAs target must not exist yet"
    );
    core.send_input_pinned(
        generation,
        InputEvent::SaveBufferAs {
            buf: pinned,
            path: path.clone(),
            force: false,
        },
    );

    // `list_buffers` answers only once the input pump applied the save queued before it.
    let after = core.list_buffers();
    let written = std::fs::read_to_string(&path).ok();
    assert!(
        written.is_none(),
        "A3: a SaveBufferAs pinned at generation {generation}, before the restart, wrote {}; \
         it holds {written:?}. Holding {RESTARTED_TEXT:?} means the pump applied the stale save \
         to the fresh Neovim's buffer {pinned}",
        path.display()
    );
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let name_after = after
        .iter()
        .find(|info| info.bufnr == pinned)
        .map(|info| info.name.clone());
    assert_eq!(
        name_after, name_before,
        "A4: buffer {pinned}'s name was {name_before:?} before the stale save and is \
         {name_after:?} after it; a name ending in {file_name:?} means `:saveas` ran on it, \
         None means the buffer is gone from the list"
    );
    let renamed: Vec<_> = after
        .iter()
        .filter(|info| info.name.ends_with(file_name))
        .collect();
    assert!(
        renamed.is_empty(),
        "A4: listed buffers named after the stale save's target {file_name:?}: {renamed:?}"
    );

    let toast = common::poll_until(
        &waiter,
        "A5: the toast to hold SAVE_AS_AFTER_RESTART after the stale save. Without it the save \
         was refused and nobody was told, or it was applied",
        || toast_text(&core),
        |text| text.contains(wolf_core::SAVE_AS_AFTER_RESTART),
    );
    assert!(
        toast.contains(wolf_core::SAVE_AS_AFTER_RESTART),
        "A5: the toast reads {toast:?}"
    );

    let current = core.restart_generation();
    core.send_input_pinned(
        current,
        InputEvent::SaveBufferAs {
            buf: pinned,
            path: path.clone(),
            force: false,
        },
    );
    // A6: a timeout means the save pinned after the restart was refused too.
    let contents = wait_for_file_contains(&path, RESTARTED_TEXT);
    assert!(
        contents.contains(RESTARTED_TEXT),
        "A6: the save pinned at generation {current}, after the restart, must write buffer \
         {pinned}'s text; the file holds {contents:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// A `SaveBufferAs` pinned with no restart before it writes, so the refusal is of a stale pin
/// only, not of every pinned save.
#[test]
fn save_buffer_as_pinned_without_a_restart_writes() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let pinned = focused_bufnr(&core, &waiter, "at startup");
    let generation = core.restart_generation();

    waiter.wait_for_flush(&core, FLUSH_TIMEOUT, || {
        core.send_input(ch('i'));
        common::type_str(&core, UNRESTARTED_TEXT);
        core.send_input(key(Key::Esc));
    });

    let (_dir, path) = common::temp_md_path();
    assert!(
        !path.exists(),
        "premise: the SaveBufferAs target must not exist yet"
    );
    core.send_input_pinned(
        generation,
        InputEvent::SaveBufferAs {
            buf: pinned,
            path: path.clone(),
            force: false,
        },
    );

    // B1: a timeout means a save pinned at the current generation was refused.
    let contents = wait_for_file_contains(&path, UNRESTARTED_TEXT);
    assert!(
        contents.contains(UNRESTARTED_TEXT),
        "B1: the save pinned at generation {generation} must write buffer {pinned}'s text; the \
         file holds {contents:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// The toast's lines, each its chunks' text, joined with `\n`.
fn toast_text(core: &wolf_core::WolfCore) -> String {
    core.read_snapshot()
        .toast
        .lines()
        .iter()
        .map(|line| line.iter().map(|chunk| chunk.text.as_str()).collect())
        .collect::<Vec<String>>()
        .join("\n")
}

/// Sets `path`'s permission bits to `mode`.
fn set_mode(path: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .unwrap_or_else(|e| panic!("failed to chmod {} to {mode:o}: {e}", path.display()));
}

/// Asserts that this process cannot write where `what` says, so that the write Neovim is
/// asked for fails for the permission bits alone.
fn assert_unwritable(write: std::io::Result<()>, what: &str) {
    assert!(
        write
            .as_ref()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied),
        "premise: {what} must be refused with PermissionDenied, but it answered {write:?}. A \
         process that may write it anyway, such as one running as root, gives Neovim's write \
         nothing to fail on, so the toast poll below would time out for the wrong reason."
    );
}

/// `Save` on a file made read-only after it was opened puts Neovim's `E505` in the toast.
///
/// `nvim_command` answers an Ex error to its caller and shows nothing, so the toast holds it
/// only if core echoes the error it was answered with. Measured on the pinned Neovim: a file
/// read-only when it is opened fails `E45` instead, because Neovim sets `'readonly'` on it.
/// The chmod and the `Save` follow each other with no input between, so the autoread
/// `checktime` on `CursorHold`, which would reload the buffer as `'readonly'`, has no idle
/// stretch to fire in.
#[test]
fn save_to_a_read_only_file_shows_its_error_in_the_toast() {
    let (core, waiter, file) = common::start_core_with_temp_md(HEADING_DOC);
    set_mode(file.path(), 0o444);
    assert_unwritable(
        std::fs::OpenOptions::new()
            .write(true)
            .open(file.path())
            .map(drop),
        &format!("opening {} for writing", file.path().display()),
    );

    core.send_input(InputEvent::Save);

    let toast = common::poll_until(
        &waiter,
        "the toast to show E505 after Save on a read-only file. An empty toast means core \
         dropped the error `nvim_command` answered `write` with, or logged it without echoing \
         it; E45 means Neovim reloaded the buffer as 'readonly' before the write; any other text \
         means another error was shown",
        || toast_text(&core),
        |text| text.contains("E505"),
    );
    assert!(
        toast.contains("read-only"),
        "the toast holds E505 but not Neovim's \"read-only\" text, so the echo cut the Ex error \
         short of the end of its line; it reads {toast:?}"
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// `Save` of a new file in a directory nobody may write puts Neovim's `E212` in the toast, and
/// writes nothing.
///
/// The bare core's buffer is named by `Open` first, so a failed `Open` leaves `Save` an
/// unnamed buffer, which fails `E32` and not the `E212` polled for.
#[test]
fn save_into_an_unwritable_directory_shows_its_error_in_the_toast() {
    let (core, waiter) = common::start_core_sized(common::DEFAULT_COLS, common::DEFAULT_ROWS);
    let dir = tempfile::tempdir().expect("failed to create the unwritable dir");
    let path = dir.path().join("new.md");
    set_mode(dir.path(), 0o555);
    assert_unwritable(
        std::fs::write(dir.path().join("probe.md"), "probe"),
        &format!("creating a file in {}", dir.path().display()),
    );

    core.send_input(InputEvent::Open { path: path.clone() });
    core.send_input(InputEvent::Save);

    let toast = common::poll_until(
        &waiter,
        "the toast to show E212 after Save into an unwritable directory. An empty toast means \
         core dropped the error `nvim_command` answered `write` with, or logged it without \
         echoing it; E32 means the Open did not name the buffer; any other text means another \
         error was shown",
        || toast_text(&core),
        |text| text.contains("E212"),
    );
    set_mode(dir.path(), 0o755);
    assert!(
        !path.exists(),
        "the toast shows E212, yet {} exists, so the write the error reports as failed landed; \
         the toast reads {toast:?}",
        path.display()
    );

    core.shutdown().expect("shutdown should be Ok");
}

/// Index of the first non-whitespace character in `s`, if any.
fn first_non_space_col(s: &str) -> Option<usize> {
    s.char_indices()
        .find(|(_, c)| !c.is_whitespace())
        .map(|(i, _)| i)
}
