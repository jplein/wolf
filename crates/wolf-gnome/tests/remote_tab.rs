//! Real-Neovim tests of a tab's core on another machine, `wolf_gnome::tab_core`, against
//! `specs/sessions.md`, "Remote", and `specs/application-state.md` §6: Open Remote Folder finds
//! or starts a typed folder's session there and refuses a file and a machine `ssh` cannot reach;
//! a tab's core attaches through that machine's relay and names the machine; a reconnect reads
//! whether a server still runs the session there; a launch's tab and Start Again start a
//! session there under its ID when no server runs it; and a tab core meeting a server of another
//! protocol version there says so, and attaches once its session is restarted.
//!
//! No `sshd` runs. [`remote_base`] points `WOLF_SSH_BIN`, once per binary, at a stand-in written
//! with `wolf_test_support::ssh_stand_in`, which runs the remote command on this machine in a
//! directory of [`MACHINES`] that is the machine's home, under `env -i`
//! (`notes/crates-wolf-core-tests-decisions.md#a-stand-in-for-ssh`). Each machine's `remote-wolf`
//! path is the `wolf` beside the app, so no login shell runs; wolf-core's `session_remote.rs`
//! covers the login shell. The broker, the relay, the servers and their Neovims run for real.
//!
//! The binary is its own because `WOLF_SSH_BIN` and the working directory are process-global.
//! The binary enters its base once, and every state dir a case names is relative to it, so each
//! socket path stays within its limit
//! (`notes/crates-wolf-core-tests-decisions.md#relative-socket-paths`). Each case uses a machine
//! of its own and holds an [`EndsMachineSessions`], so no server it started outlives the run.
//!
//! ## Premises about the components
//!
//! - `sshd` runs a command as the account's shell with `-c` and the command, in the account's
//!   home; the stand-in runs it with `/bin/sh`. A real `sshd` is a person's check.
//! - `ssh` that cannot resolve a machine's name writes `ssh: Could not resolve hostname
//!   <machine>: …` on stderr and exits 255; the stand-in does the same for a machine with no
//!   directory. The words of a real `ssh` are a person's check.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use common::{
    config_in, init_lua_path, require_nvim_bin, unique_temp_dir, wake_channel, write_executable,
    DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT,
};
use wolf_core::session::protocol::PROTOCOL_VERSION;
use wolf_core::session::remote::{Remote, Remotes, SSH_BIN_ENV};
use wolf_core::session::{end_session, registry, SessionDaemon, SessionListing};
use wolf_core::{ServerOptions, SessionId, TabId};
use wolf_gnome::session_ui::{CoreStart, TabSession};
use wolf_gnome::tab_core::{
    ensure_remote, open_remote_folder, remote_running, restart_session, start, RemoteOpened,
    Started,
};
use wolf_test_support::ssh_stand_in;

/// The machines' directory under the base, each machine's home a directory in it named for it.
const MACHINES: &str = "machines";

/// The stand-in for `ssh`, under the base.
const STAND_IN: &str = "ssh-stand-in";

/// The local state directory every case's [`Remotes`] keeps its control sockets under, under
/// the base.
const LOCAL: &str = "local";

/// A machine's state directory, relative to its home, where the stand-in starts the command.
const REMOTE_STATE: &str = "s";

/// A plain directory under each machine's home, opened by its path relative to the home.
const PROJECT: &str = "project";

/// A file under each machine's home, which Open Remote Folder must refuse.
const NOTE_FILE: &str = "note.md";

/// How long a case waits for a server it ended to leave the broker's listing and stop taking
/// connects, and for a server still starting to accept, when its case panicked.
const SERVER_WAIT: Duration = Duration::from_secs(30);

/// How often a case reads again what it waits on.
const POLL: Duration = Duration::from_millis(100);

/// `path` in POSIX single quotes.
fn quoted(path: &Path) -> String {
    let text = path
        .to_str()
        .unwrap_or_else(|| panic!("{} is not UTF-8", path.display()));
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// `path`, canonical, panicking when it does not resolve.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path)
        .unwrap_or_else(|e| panic!("failed to canonicalize {}: {e}", path.display()))
}

/// Enters a fresh canonical base, writes the stand-in there and points `WOLF_SSH_BIN` at it,
/// once per binary, and returns the base. Every case calls it first, through [`machine`].
///
/// The stand-in fails a machine with no directory under [`MACHINES`] as `ssh` fails a name it
/// cannot resolve. Otherwise it enters the machine's home and runs the command with `/bin/sh`
/// under `env -i`, with `HOME`, `/bin/sh` as `SHELL`, a system `PATH`, `TMPDIR`,
/// [`REMOTE_STATE`] as `WOLF_STATE_DIR` and the test's Neovim and `init.lua`, canonical.
fn remote_base() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let nvim = canonical(&require_nvim_bin());
        let init_lua = canonical(&init_lua_path());
        let base = canonical(&unique_temp_dir("wolf-rt"));
        std::env::set_current_dir(&base)
            .unwrap_or_else(|e| panic!("failed to enter the base {}: {e}", base.display()));
        let machines = base.join(MACHINES);
        for dir in [&machines, &base.join(LOCAL)] {
            std::fs::create_dir(dir)
                .unwrap_or_else(|e| panic!("failed to create {}: {e}", dir.display()));
        }
        let before = format!("root={}\n", quoted(&machines));
        let after = format!(
            r#"dir="$root/$machine"
if [ ! -d "$dir" ]; then
  printf 'ssh: Could not resolve hostname %s: Name or service not known\n' "$machine" >&2
  exit 255
fi
cd "$dir" || exit 255
exec /usr/bin/env -i HOME="$dir" SHELL=/bin/sh PATH=/usr/bin:/bin TMPDIR="${{TMPDIR:-/tmp}}" \
  WOLF_STATE_DIR={state} WOLF_NVIM_BIN={nvim} WOLF_INIT_LUA={init} /bin/sh -c "$*"
"#,
            state = REMOTE_STATE,
            nvim = quoted(&nvim),
            init = quoted(&init_lua),
        );
        let stand_in = base.join(STAND_IN);
        write_executable(&stand_in, ssh_stand_in(&before, &after).as_bytes());
        std::env::set_var(SSH_BIN_ENV, &stand_in);
        base
    })
}

/// The `wolf` beside the app, which each machine runs as its `remote-wolf` path.
fn remote_wolf() -> String {
    let wolf = Path::new(env!("CARGO_BIN_EXE_wolf-gnome")).with_file_name("wolf");
    assert!(
        wolf.is_file(),
        "premise: no wolf at {}; build it first with `cargo build -p wolf-core --bin wolf`, as \
         gates.sh does before wolf-gnome's tests",
        wolf.display()
    );
    wolf.to_str()
        .unwrap_or_else(|| panic!("{} is not UTF-8", wolf.display()))
        .to_owned()
}

/// A machine the stand-in reaches by its name.
struct Machine {
    /// The name given to `ssh`.
    name: String,
    /// Its home, absolute and canonical.
    home: PathBuf,
    /// Its state directory, relative to the base the test runs in.
    state: PathBuf,
}

impl Machine {
    /// The canonical path of the directory `name` under the machine's home, as text.
    fn dir(&self, name: &str) -> String {
        self.home.join(name).to_string_lossy().into_owned()
    }
}

/// Makes the machine `name`: its home, holding the directory [`PROJECT`] and the file
/// [`NOTE_FILE`].
fn machine(name: &str) -> Machine {
    let home = remote_base().join(MACHINES).join(name);
    let project = home.join(PROJECT);
    std::fs::create_dir_all(&project)
        .unwrap_or_else(|e| panic!("failed to create {}: {e}", project.display()));
    let note = home.join(NOTE_FILE);
    std::fs::write(&note, "# note\n")
        .unwrap_or_else(|e| panic!("failed to write {}: {e}", note.display()));
    Machine {
        name: name.to_owned(),
        home,
        state: Path::new(MACHINES).join(name).join(REMOTE_STATE),
    }
}

/// The channels a case opens to `machine`, which runs [`remote_wolf`]; any other machine runs
/// `wolf` through its login shell.
fn remotes_of(machine: &Machine) -> Remotes {
    Remotes::new(
        remote_base().join(LOCAL),
        BTreeMap::from([(machine.name.clone(), remote_wolf())]),
    )
}

/// The open [`Remote`] of `machine` in `remotes`, panicking when it fails.
fn remote_of(remotes: &Remotes, machine: &Machine) -> Arc<Remote> {
    remotes
        .get(&machine.name)
        .unwrap_or_else(|e| panic!("Remotes::get({}) failed: {e} ({e:?})", machine.name))
}

/// Open Remote Folder of `path` on `machine`, panicking when it fails.
fn opened(remotes: &Remotes, machine: &Machine, path: &str) -> RemoteOpened {
    open_remote_folder(remotes, &machine.name, path)
        .unwrap_or_else(|e| panic!("open_remote_folder({}, {path:?}) failed: {e}", machine.name))
}

/// Reads [`remote_running`] of `session` on `machine` until it is not `Some(true)` and no server
/// takes a connect on the session's socket, or [`SERVER_WAIT`] passes, and returns the last
/// reading. A server that answered `end` can be gone from the listing, which needs it to answer
/// `identify`, while its socket still takes a connect; the broker's `ensure` then reads it as
/// running and starts nothing.
fn running_once_ended(remotes: &Remotes, machine: &Machine, session: SessionId) -> Option<bool> {
    let deadline = Instant::now() + SERVER_WAIT;
    loop {
        let seen = remote_running(remotes, &machine.name, session);
        let connects = registry::running(&machine.state, session);
        if (seen != Some(true) && !connects) || Instant::now() >= deadline {
            return seen;
        }
        std::thread::sleep(POLL);
    }
}

/// Force-ends, on drop, every session a listing finds under its machine's state. When its case
/// panics, it first waits up to [`SERVER_WAIT`] for each of `sessions` to accept a connect, and
/// force-ends each that does, since a server still starting is in no listing.
struct EndsMachineSessions {
    state: PathBuf,
    sessions: Vec<SessionId>,
}

impl EndsMachineSessions {
    /// A guard over the sessions of `machine`, which knows no ID yet.
    fn new(machine: &Machine) -> EndsMachineSessions {
        EndsMachineSessions {
            state: machine.state.clone(),
            sessions: Vec::new(),
        }
    }
}

impl Drop for EndsMachineSessions {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let deadline = Instant::now() + SERVER_WAIT;
            for &session in &self.sessions {
                loop {
                    if let Ok(stream) = registry::connect(&self.state, session) {
                        let _ = end_session(stream, true);
                        break;
                    }
                    if Instant::now() >= deadline {
                        break;
                    }
                    std::thread::sleep(POLL);
                }
            }
        }
        for found in registry::list(&self.state) {
            if let Ok(stream) = registry::connect(&self.state, found.hello.session) {
                let _ = end_session(stream, true);
            }
        }
    }
}

/// RG7.
#[test]
fn open_remote_folder_finds_a_directory_and_refuses_a_file() {
    let m = machine("rg7-open");
    let mut ends = EndsMachineSessions::new(&m);
    let remotes = remotes_of(&m);
    let project = m.dir(PROJECT);

    let first = opened(&remotes, &m, PROJECT);
    ends.sessions.push(first.session);
    assert_eq!(
        first.dir, project,
        "Open Remote Folder of {PROJECT:?} must answer the directory under {}'s home, canonical \
         and absolute; the typed path means the broker's check was not taken",
        m.name
    );
    let listed = remote_of(&remotes, &m)
        .list()
        .unwrap_or_else(|e| panic!("list on {} failed: {e} ({e:?})", m.name));
    let running = SessionListing {
        id: first.session,
        dir: project.clone(),
        running: true,
    };
    assert!(
        listed.contains(&running),
        "{}'s broker must list {running:?}, the session Open Remote Folder answered; it lists \
         {listed:?}",
        m.name
    );

    let again = opened(&remotes, &m, "./project/");
    assert_eq!(
        again,
        RemoteOpened {
            dir: project,
            session: first.session,
        },
        "Open Remote Folder of \"./project/\" names the same directory, so it must answer the \
         same canonical directory and running session; another session means a second session \
         was started for one folder"
    );

    assert_eq!(
        open_remote_folder(&remotes, &m.name, NOTE_FILE),
        Err(format!("{NOTE_FILE} is not a directory on {}", m.name)),
        "Open Remote Folder of a file must be refused, naming the path and the machine; Ok \
         means a session was opened on a file"
    );

    let nowhere = open_remote_folder(&remotes, "rg7-nowhere", PROJECT);
    assert!(
        nowhere
            .as_ref()
            .is_err_and(|e| e.contains("Could not resolve hostname")),
        "Open Remote Folder on a machine ssh cannot resolve must be refused with what ssh said; \
         it answered {nowhere:?}"
    );
}

/// RG8.
#[test]
fn a_tab_core_attaches_through_its_machines_relay() {
    let (wake, _waiter) = wake_channel();
    let cfg = config_in(
        unique_temp_dir("wolf-rt-served"),
        DEFAULT_COLS,
        DEFAULT_ROWS,
    );
    let Started { core: served, .. } = start(CoreStart::Served, cfg, wake, TabId::random(), None)
        .unwrap_or_else(|e| panic!("a served core did not start: {e}"));
    assert_eq!(
        served.machine(),
        None,
        "premise: a core served inside the app is this machine's, naming no machine"
    );
    served.close(false);

    let m = machine("rg8-attach");
    let mut ends = EndsMachineSessions::new(&m);
    let remotes = remotes_of(&m);
    let folder = opened(&remotes, &m, PROJECT);
    ends.sessions.push(folder.session);

    let (wake, waiter) = wake_channel();
    let cfg = config_in(PathBuf::from(&folder.dir), DEFAULT_COLS, DEFAULT_ROWS);
    let how = CoreStart::Attach(TabSession::Running(folder.session));
    let remote = remote_of(&remotes, &m);
    let started = start(how, cfg, wake, TabId::random(), Some(remote)).unwrap_or_else(|e| {
        panic!(
            "a core attached to session {} on {} did not start: {e}",
            folder.session, m.name
        )
    });
    let core = &started.core;
    assert_eq!(
        (
            core.machine(),
            core.session(),
            started.restored,
            core.client.hello().dir.as_str(),
        ),
        (
            Some(m.name.as_str()),
            Some(folder.session),
            true,
            folder.dir.as_str()
        ),
        "a core attached to session {} on {} must name the machine and the session, hold the \
         tab its server has, and be served from the folder's server, as (machine, session, \
         restored, hello's dir). No machine means the tab reads as this machine's",
        folder.session,
        m.name
    );
    waiter.wait_for_initial_flush(&**core, FLUSH_TIMEOUT);
    started.core.close(false);
}

/// RG9.
#[test]
fn a_remote_session_reads_running_until_it_ends() {
    let m = machine("rg9-running");
    let mut ends = EndsMachineSessions::new(&m);
    for name in ["a", "b"] {
        let dir = m.home.join(name);
        std::fs::create_dir(&dir)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", dir.display()));
    }
    let remotes = remotes_of(&m);
    let a = opened(&remotes, &m, "a").session;
    ends.sessions.push(a);
    let b = opened(&remotes, &m, "b").session;
    ends.sessions.push(b);

    assert_eq!(
        remote_running(&remotes, &m.name, a),
        Some(true),
        "a session {}'s broker just opened must read running; None means the machine read as \
         unreachable",
        m.name
    );
    let reply = remote_of(&remotes, &m)
        .end(a, true)
        .unwrap_or_else(|e| panic!("a forced end of session {a} failed: {e} ({e:?})"));
    assert!(
        reply.ended,
        "premise: a forced end of session {a} must answer ended; it answered {reply:?}"
    );
    let ended = running_once_ended(&remotes, &m, a);
    assert_eq!(
        (ended, remote_running(&remotes, &m.name, b)),
        (Some(false), Some(true)),
        "after session a ended, it must read not running within {SERVER_WAIT:?} while b, still \
         running on the same machine, reads running, as (a, b). Some(true) for a means any \
         running session of the machine was read as a's"
    );
    assert_eq!(
        remote_running(&remotes, &m.name, SessionId::random()),
        Some(false),
        "a session no server runs on {} must read not running",
        m.name
    );
    assert_eq!(
        remote_running(&remotes, "rg9-nowhere", a),
        None,
        "a machine ssh cannot reach must read None, so the reconnect tries again; Some(false) \
         means an unreachable machine is taken for a session whose server stopped"
    );
}

/// RG10.
#[test]
fn a_launch_tab_and_start_again_start_the_session_there() {
    let m = machine("rg10-start");
    let mut ends = EndsMachineSessions::new(&m);
    let remotes = remotes_of(&m);
    let project = m.dir(PROJECT);
    let x = SessionId::random();
    ends.sessions.push(x);

    let (wake, _waiter) = wake_channel();
    let cfg = config_in(PathBuf::from(&project), DEFAULT_COLS, DEFAULT_ROWS);
    let how = CoreStart::Attach(TabSession::Start(x));
    let remote = remote_of(&remotes, &m);
    let started = start(how, cfg, wake, TabId::random(), Some(remote)).unwrap_or_else(|e| {
        panic!(
            "a launch's tab on session {x}, which no server runs on {}, did not start: {e}",
            m.name
        )
    });
    assert_eq!(
        remote_running(&remotes, &m.name, x),
        Some(true),
        "a launch's tab must start session {x} on {} under its ID; Some(false) means it was \
         attached to with no server started",
        m.name
    );
    started.core.close(false);

    let reply = remote_of(&remotes, &m)
        .end(x, true)
        .unwrap_or_else(|e| panic!("a forced end of session {x} failed: {e} ({e:?})"));
    let ended = running_once_ended(&remotes, &m, x);
    assert_eq!(
        (reply.ended, ended, registry::running(&m.state, x)),
        (true, Some(false), false),
        "premise: a forced end of session {x} must end it, so within {SERVER_WAIT:?} the broker \
         lists it not running and its socket takes no connect, as (ended, listed running, \
         connects)"
    );

    for attempt in ["first", "second"] {
        assert_eq!(
            ensure_remote(&remotes, &m.name, x, &project),
            Ok(()),
            "the {attempt} Start Again of session {x} on {} must succeed",
            m.name
        );
        let listed = remote_of(&remotes, &m)
            .list()
            .unwrap_or_else(|e| panic!("list on {} failed: {e} ({e:?})", m.name));
        let of_x: Vec<&SessionListing> = listed.iter().filter(|l| l.id == x).collect();
        assert_eq!(
            of_x,
            [&SessionListing {
                id: x,
                dir: project.clone(),
                running: true,
            }],
            "after the {attempt} Start Again, {}'s broker must list session {x} once, running in \
             its folder. Not running means Start Again started nothing; two listings that a \
             second server was started for a running session",
            m.name
        );
    }
}

/// RG11.
#[test]
fn a_tab_core_of_another_version_restarts_its_session_there() {
    let m = machine("rg11-version");
    let mut ends = EndsMachineSessions::new(&m);
    let remotes = remotes_of(&m);
    let project = m.dir(PROJECT);
    let x = SessionId::random();
    ends.sessions.push(x);
    let other = PROTOCOL_VERSION + 1;
    let daemon = SessionDaemon::start(
        &m.state,
        config_in(PathBuf::from(&project), DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions {
            session: x,
            protocol: other,
            ..ServerOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("the daemon of protocol {other} did not start: {e:?}"));
    std::thread::spawn(move || daemon.run());

    let (wake, _waiter) = wake_channel();
    let cfg = config_in(PathBuf::from(&project), DEFAULT_COLS, DEFAULT_ROWS);
    let how = CoreStart::Attach(TabSession::Running(x));
    let refused = start(
        how,
        cfg,
        wake,
        TabId::random(),
        Some(remote_of(&remotes, &m)),
    );
    let Err(not_started) = refused else {
        panic!(
            "a tab core on session {x}, whose server on {} speaks protocol {other}, must not \
             start; it attached a client of protocol {PROTOCOL_VERSION}",
            m.name
        );
    };
    let prefix = format!("Session not opened for {}:{project}: ", m.name);
    assert!(
        not_started.other_version == Some(x) && not_started.message.starts_with(&prefix),
        "a tab core on session {x}, whose server on {} speaks protocol {other}, must fail naming \
         the session as one of another version, with a refusal starting {prefix:?}; it failed \
         with other_version {:?} (None reads as an attach no restart mends) and message {:?}",
        m.name,
        not_started.other_version,
        not_started.message
    );

    let reply = restart_session(Some(&remotes), Some(&m.name), x, false);
    assert!(
        reply.as_ref().is_ok_and(|reply| reply.ended),
        "the unforced restart of session {x} on {}, which holds no unsaved buffer or program, \
         must answer ended; it answered {reply:?}",
        m.name
    );

    let (wake, waiter) = wake_channel();
    let cfg = config_in(PathBuf::from(&project), DEFAULT_COLS, DEFAULT_ROWS);
    let how = CoreStart::Attach(TabSession::Running(x));
    let started = start(
        how,
        cfg,
        wake,
        TabId::random(),
        Some(remote_of(&remotes, &m)),
    )
    .unwrap_or_else(|e| {
        panic!(
            "a tab core on the restarted session {x} on {} did not start: {e}",
            m.name
        )
    });
    assert_eq!(
        (started.core.client.hello().protocol, started.core.session()),
        (PROTOCOL_VERSION, Some(x)),
        "the tab core on the restarted session must be served in protocol {PROTOCOL_VERSION} as \
         session {x}, as (protocol, session)"
    );
    waiter.wait_for_initial_flush(&*started.core, FLUSH_TIMEOUT);
    started.core.close(false);
}
