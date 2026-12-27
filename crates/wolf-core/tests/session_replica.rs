//! Real-Neovim tests that a session client's replica holds what its server's core holds: the
//! fold state and the published snapshot a client folds from the server's records equal the
//! server's own after each step of an editing script, a recording of the stream replayed into a
//! fresh `Replica` reaches the same, and a restart of a crashed Neovim leaves both alike.
//!
//! Each case starts a `SessionServer` in a fresh canonical cwd holding `doc.md` and `other.md`,
//! and a `SessionClient` on its first connection. The comparison is `common::poll_states_match`,
//! and for R2's replay `common::poll_replica_states_match`: both sides are read anew on each try,
//! with the published `generation` set to `0`, and the step's own check on the client's published
//! snapshot must pass too, so a step that never took effect cannot pass as a match. A client's
//! comparison also fails once the client counts a divergence, so a replica a resync healed fails.
//!
//! ## Premises about the components
//!
//! - After an `:echomsg`, entering insert mode and typing send no `msg_clear` on the pinned
//!   Neovim, so only core's dismissal hides the toast, as `messages.rs`'s
//!   `a_toast_cleared_by_a_key_stays_cleared_through_the_next_flush` records.
//! - The captive Neovim starts with `background` dark, as `appearance.rs` records, and its
//!   default colours change with `background`: measured on the pinned build under `--clean`,
//!   `Normal` reads `fg` 14738154 and `bg` 1316379 dark and the two swapped light.
//! - `<C-e>` scrolls a window whose document is taller than it, so its viewport's top line
//!   moves: `init.lua` keeps one whose document fits at its first row.

mod common;

use std::path::{Path, PathBuf};

use common::{
    ch, config_in, ctrl, ex_command, key, poll_replica_states_match, poll_states_match, poll_until,
    self_sigkill, serve, type_str, RawConnection, Served, DEFAULT_COLS, DEFAULT_ROWS,
};
use wolf_core::session::Replica;
use wolf_core::{CoreApi, InputEvent, Key, Liveness, ServerOptions, Snapshot};

/// The script's document: more lines than the window has rows, its first a heading no other
/// text on screen holds, and no `q`, which the script types and then looks for.
const DOC: &str = "# Replica heading\n\nline one\nline two\nline three\nline four\n\
    line five\nline six\nline seven\nline eight\nline nine\nline ten\nline eleven\nline twelve\nline thirteen\n\
    line fourteen\nline fifteen\nline sixteen\nline seventeen\nline eighteen\nline nineteen\n\
    line twenty\nline twenty one\nline twenty two\nline twenty three\nline twenty four\n\
    line twenty five\nline twenty six\nline twenty seven\nline twenty eight\nline twenty nine\n\
    line thirty\nline thirty one\nline thirty two\nline thirty three\nline thirty four\n";

/// Text the script types at the start of the document.
const TYPED: &str = "typedmark ";

/// The script's toast.
const TOAST: &str = "replica toast marker";

/// A fresh canonical cwd holding `doc.md`, which it returns too, and `other.md`, so `:e <Tab>`
/// has names to complete.
fn fixture() -> (PathBuf, PathBuf) {
    let cwd = std::fs::canonicalize(common::fresh_cwd()).expect("failed to canonicalize the cwd");
    let doc = cwd.join("doc.md");
    std::fs::write(&doc, DOC).expect("failed to write doc.md");
    std::fs::write(cwd.join("other.md"), "other\n").expect("failed to write other.md");
    (cwd, doc)
}

/// A server on a core in `cwd` and a client connected to it.
fn serve_in(cwd: PathBuf) -> Served {
    serve(
        config_in(cwd, DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions::default(),
    )
}

/// Polls until the client's states equal the server's and `done` accepts the client's published
/// snapshot.
fn step(served: &Served, desc: &str, done: impl Fn(&Snapshot) -> bool) {
    poll_states_match(&served.waiter, &served.server, &served.client, desc, done);
}

/// How many windows show `doc` in `snap`.
fn windows_showing(snap: &Snapshot, doc: &Path) -> usize {
    snap.win_buffers
        .values()
        .filter(|buffer| buffer.path.as_deref() == Some(doc))
        .count()
}

/// Whether any row of the active grid holds `needle`.
fn active_grid_holds(snap: &Snapshot, needle: &str) -> bool {
    let grid = snap.active_grid();
    (0..grid.rows).any(|row| grid.row_text(row).contains(needle))
}

/// The toast's text, every chunk of every line joined.
fn toast_text(snap: &Snapshot) -> String {
    snap.toast
        .lines()
        .iter()
        .flatten()
        .map(|chunk| chunk.text.as_str())
        .collect()
}

/// R1's script, through `served`'s client, each step followed by [`step`]: open `doc`, type in
/// insert mode, scroll, split, show and leave the command line's completion menu, show a message
/// and dismiss it by typing, set the background light and dark again, and close the split.
fn run_script(served: &Served, doc: &Path) {
    let client = &served.client;

    client.send_input(InputEvent::Open {
        path: doc.to_path_buf(),
    });
    step(served, "the open of doc.md", |s| {
        s.current_file.as_deref() == Some(doc) && active_grid_holds(s, "# Replica heading")
    });

    client.send_input(ch('i'));
    type_str(client, TYPED);
    client.send_input(key(Key::Esc));
    step(served, "the text typed in insert mode", |s| {
        active_grid_holds(s, TYPED.trim_end()) && !s.cmdline.active
    });

    client.send_input(ctrl(Key::Char('e')));
    step(served, "<C-e>'s scroll", |s| {
        s.windows
            .values()
            .any(|w| !w.hidden && w.viewport.topline >= 1)
    });

    ex_command(client, "vsplit");
    step(served, "the :vsplit's second window on doc.md", |s| {
        windows_showing(s, doc) == 2
    });

    client.send_input(ch(':'));
    type_str(client, "e ");
    client.send_input(key(Key::Tab));
    step(served, "`:e <Tab>`'s command line and menu", |s| {
        s.cmdline.active && s.pum.visible
    });
    client.send_input(key(Key::Esc));
    step(served, "<Esc> leaving the command line and its menu", |s| {
        !s.cmdline.active && !s.pum.visible
    });

    ex_command(client, &format!("echomsg \"{TOAST}\""));
    step(served, "the :echomsg's toast", |s| {
        s.toast.visible && toast_text(s).contains(TOAST)
    });
    client.send_input(ch('i'));
    client.send_input(ch('q'));
    step(
        served,
        "the toast dismissed by insert mode and a typed q",
        |s| !s.toast.visible && s.toast.messages.is_empty() && active_grid_holds(s, "q"),
    );
    client.send_input(key(Key::Esc));

    let dark = client.read_snapshot().highlights.defaults;
    client.set_background(false);
    step(served, "the light background's default colours", |s| {
        s.highlights.defaults != dark
    });
    client.set_background(true);
    step(served, "the dark background's default colours again", |s| {
        s.highlights.defaults == dark
    });

    ex_command(client, "close");
    step(served, "the :close of the split", |s| {
        windows_showing(s, doc) == 1
    });
}

/// R1. After each step of the script, the client's fold state and published snapshot equal the
/// server's.
#[test]
fn the_replica_matches_the_server_through_an_editing_script() {
    let (cwd, doc) = fixture();
    let served = serve_in(cwd);
    run_script(&served, &doc);
    served.end();
}

/// R2. A connection that records every message from its attach on, replayed in order into a
/// `Replica` made from that attach, reaches the server's states after the script.
#[test]
fn a_recorded_stream_replayed_into_a_replica_reaches_the_servers_states() {
    let (cwd, doc) = fixture();
    let served = serve_in(cwd);
    let (raw, _hello, attach) = RawConnection::attach(&served.server, "recorder");
    let recording = raw.into_reader();

    run_script(&served, &doc);

    let mut replica = Replica::new(attach);
    let mut replayed = 0usize;
    poll_replica_states_match(
        &served.waiter,
        &served.server,
        "the replay of the recorded stream to reach the server's states after the script",
        || {
            for message in recording.drain() {
                let _ = replica.apply(message);
                replayed += 1;
            }
            (
                replica.fold_state().clone(),
                Snapshot::clone(&replica.published()),
            )
        },
        |s| windows_showing(s, &doc) == 1 && s.highlights.defaults.bg.is_some(),
    );
    assert!(
        replayed > 0,
        "premise: the recording connection received messages after its attach"
    );
    served.end();
}

/// R3. Neovim killed under a client and restarted through it: once the restart is done, the
/// client's states equal the server's.
#[test]
fn the_replica_matches_the_server_after_a_crash_and_a_restart() {
    let (cwd, doc) = fixture();
    let served = serve_in(cwd);
    let client = &served.client;

    client.send_input(InputEvent::Open {
        path: doc.to_path_buf(),
    });
    ex_command(client, "vsplit");
    step(&served, "doc.md open in two windows", |s| {
        windows_showing(s, &doc) == 2
    });
    poll_until(
        &served.waiter,
        "the open-file mirror to name doc.md before the crash",
        || client.open_files(),
        |files| files.as_ref().is_some_and(|f| f.files.contains(&doc)),
    );

    self_sigkill(client);
    poll_until(
        &served.waiter,
        "liveness() to become Dead after Neovim's SIGKILL",
        || client.liveness(),
        |l| *l == Liveness::Dead,
    );
    let restarted = client.restart_nvim();
    assert!(
        matches!(restarted, Ok(true)),
        "restart_nvim() through the client on a dead Neovim must respawn it and return Ok(true); \
         got {restarted:?}. Ok(false) means the server's core did not read the crash as Dead, \
         Err that the respawn failed or the request found no answer"
    );
    poll_until(
        &served.waiter,
        "liveness() to read Alive after the restart",
        || client.liveness(),
        |l| *l == Liveness::Alive,
    );
    step(&served, "the restarted Neovim with doc.md reopened", |s| {
        s.current_file.as_deref() == Some(doc.as_path())
    });
    served.end();
}
