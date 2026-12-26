//! Real-Neovim tests of a client's channels to another machine against `specs/sessions.md`,
//! "Remote": the broker lists, opens, checks and ends a machine's sessions; a client attaches
//! through the relay and detaches; a server of another protocol version is ended and started again
//! with its tab, and fails a front-end's attach through `attach::Host`, whose restart of it an
//! unsaved buffer and a running program refuse unless forced; a broker of another version is
//! refused; a client attaches again after its link drops; `wolf` is found through a bash, and on
//! macOS a zsh, login shell, or run from a machine's `remote-wolf` path with none; a login
//! profile's output before the ready line is skipped; every channel runs `ssh` with Wolf's control
//! socket, `BatchMode` and keep-alives; a request whose answer does not decode closes the broker's
//! channel, and `Remotes` hands out one open `Remote` per machine and connects a new one once it
//! closed; the broker's `ensure` starts a session no server runs under its ID and leaves a running
//! one alone; and a client through the relay lists the machine's files and tree and follows a
//! write, lists a git project's files by the git rule, finds a line by content search, reads the
//! machine's recent files, and is served a preview's image.
//!
//! No `sshd` runs. [`remote_base`] points `WOLF_SSH_BIN`, once per binary, at a stand-in that runs
//! the remote command on this machine as `sshd` would, in a directory of [`MACHINES`] that is the
//! machine's home (`notes/crates-wolf-core-tests-decisions.md#a-stand-in-for-ssh`). The binary is
//! its own because that variable and `WOLF_STATE_DIR` are process-global. Each case uses a machine
//! of its own and holds an [`EndsRemoteSessions`], so no server it started outlives the run.
//!
//! ## Premises about the components
//!
//! - `sshd` runs a command as the account's shell with `-c` and the command, in the account's
//!   home, with `HOME`, `SHELL` and a system `PATH` set; the stand-in does the same under `env -i`.
//!   A real `sshd` is a person's check.
//! - A login bash reads `~/.bash_profile` and a login zsh `~/.zprofile`, and neither reads them
//!   without `-l`; neither `/usr/bin` nor `/bin` holds a `wolf`, which [`remote_base`] asserts, so
//!   only a login profile puts the machine's `wolf` on `PATH`.
//! - Every `exec` from the stand-in to `wolf` keeps the stand-in's pid, so the pid its call file
//!   is named by is the `wolf` process's.
//! - The machines share this machine's filesystem, so a client that read its own disk would list,
//!   search and serve the same files as a server; RM14 to RM16 and RM18 tell the two apart only by
//!   their falsifiers. RM17's recent files are the exception, kept in the machine's state
//!   directory.
//! - No directory at or above the base holds a `.git`, which RM16 asserts, so a preview's root is
//!   its project and a file in the machine's home lies outside it.

mod common;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::Instant;

use common::{
    config_in, enter_server_base, ex_command, hermetic_state_dir, insert_text, interactive_sh,
    open_session, poll_until, probe_values, require_nvim_bin, rg_bin_or_skip, run_line, server_cwd,
    server_init_lua, wake_channel, wolf_bin, write_executable, FlushWaiter, DEFAULT_COLS,
    DEFAULT_ROWS, FLUSH_TIMEOUT, POLL_INTERVAL, SERVER_START_WAIT,
};
use rmpv::Value;
use wolf_core::app_state::{Node, Pane, Tab, TabContent};
use wolf_core::preview::link::base_uri_for;
use wolf_core::session::attach::Host;
use wolf_core::session::broker::BrokerReply;
use wolf_core::session::protocol::PROTOCOL_VERSION;
use wolf_core::session::remote::{Remote, RemoteError, Remotes, READY, SSH_BIN_ENV};
use wolf_core::session::{
    end_session, identify, registry, wire, SessionDaemon, SessionListing, SessionStore,
};
use wolf_core::state::swap_dir_name;
use wolf_core::{
    ClientOptions, CoreApi as _, FileSearch, InputEvent, PreviewTheme, SearchOptions,
    SearchSession, ServerOptions, SessionClient, SessionError, SessionId, TabId, TerminalTarget,
    TreeNode, WakeFn,
};
use wolf_test_support::ssh_stand_in;

/// The machines' directory under the base, each machine's home a directory in it named for it.
const MACHINES: &str = "machines";

/// The stand-in for `ssh`, under the base.
const STAND_IN: &str = "ssh-stand-in";

/// The local state directory every case passes, under the base.
const LOCAL: &str = "local";

/// A machine's state directory, relative to its home, where the stand-in starts the command.
const REMOTE_STATE: &str = "s";

/// The prefix of a call file, which the stand-in names `call-<pid>`.
const CALL_PREFIX: &str = "call-";

/// The line a login profile adds, putting the machine's `bin` first on `PATH`.
const PATH_LINE: &str = "PATH=\"$HOME/bin:$PATH\"; export PATH\n";

/// What a noisy login profile writes on stdout before it sets `PATH`: a whole line, then a line
/// cut short, which the ready line then ends.
const NOISE: &str = "echo welcome\nprintf 'no newline'\n";

/// A directory name holding a quote and a shell variable, typed as a user might.
const ODD_DIR: &str = "it's $HOME";

/// A file under a machine's home, which `check_dir` must not take for a directory.
const NOTE_FILE: &str = "note.md";

/// A plain directory under a machine's home, opened by its path relative to the home.
const PROJECT: &str = "project";

/// The line a case types into a session's startup buffer.
const TYPED: &str = "relayed line";

/// The text of the stand-in, with `root` the machines' directory and `rg` the test's ripgrep: it
/// records its arguments in the machine's `call-<pid>` file, one a line, then runs the command as
/// `sshd` would, with `WOLF_RG_BIN` naming `rg`, since a built `wolf` finds none beside itself.
fn stand_in_script(root: &Path, rg: &Path) -> String {
    let before = format!(
        r#"root={root}
printf '%s\n' "$@" > "$root/call-$$"
"#,
        root = quoted(root),
    );
    let after = format!(
        r#"dir="$root/$machine"
mv "$root/call-$$" "$dir/call-$$"
. "$dir/remote.env"
cd "$remote_home" || exit 255
exec /usr/bin/env -i HOME="$remote_home" SHELL="$remote_shell" PATH=/usr/bin:/bin \
  TMPDIR="${{TMPDIR:-/tmp}}" WOLF_STATE_DIR={state} WOLF_NVIM_BIN={nvim} WOLF_INIT_LUA={init} \
  WOLF_RG_BIN={rg} "$remote_shell" -c "$*"
"#,
        state = REMOTE_STATE,
        nvim = quoted(&require_nvim_bin()),
        init = quoted(&server_init_lua()),
        rg = quoted(rg),
    );
    ssh_stand_in(&before, &after)
}

/// `path` in POSIX single quotes.
fn quoted(path: &Path) -> String {
    let text = path
        .to_str()
        .unwrap_or_else(|| panic!("{} is not UTF-8", path.display()));
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Enters the base, points `WOLF_STATE_DIR` at the binary's throwaway directory, writes the
/// stand-in and points `WOLF_SSH_BIN` at it, once per binary, and returns the base. Every case
/// calls it before any other step, through [`machine`].
///
/// The test's `rg` resolves first, since under Bazel `WOLF_RG_BIN` is relative to the directory
/// left. It panics when there is none, since a server's content search would then fail.
fn remote_base() -> &'static Path {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    BASE.get_or_init(|| {
        let rg = rg_bin_or_skip().unwrap_or_else(|| {
            panic!(
                "premise: no rg for the machines' servers; WOLF_RG_BIN must name one, as Bazel's \
                 session_remote target and the dev shell set it"
            )
        });
        let base = enter_server_base().to_path_buf();
        hermetic_state_dir();
        for dir in ["/usr/bin", "/bin"] {
            let wolf = Path::new(dir).join("wolf");
            assert!(
                !wolf.exists(),
                "premise: {} exists, so a remote command finds a wolf with no login profile",
                wolf.display()
            );
        }
        let machines = base.join(MACHINES);
        std::fs::create_dir(&machines)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", machines.display()));
        let stand_in = base.join(STAND_IN);
        write_executable(&stand_in, stand_in_script(&machines, &rg).as_bytes());
        std::env::set_var(SSH_BIN_ENV, &stand_in);
        base
    })
}

/// The local state directory every case passes, absolute.
fn local() -> PathBuf {
    remote_base().join(LOCAL)
}

/// The `bash` on the test's `PATH`, panicking when there is none.
fn bash() -> PathBuf {
    static BASH: OnceLock<PathBuf> = OnceLock::new();
    BASH.get_or_init(|| {
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path)
            .map(|dir| dir.join("bash"))
            .find(|bash| bash.is_file())
            .unwrap_or_else(|| panic!("premise: no bash on PATH {path:?}"))
    })
    .clone()
}

/// macOS's `/bin/zsh`, panicking when it is absent.
#[cfg(target_os = "macos")]
fn zsh() -> PathBuf {
    let zsh = PathBuf::from("/bin/zsh");
    assert!(zsh.is_file(), "premise: {} is absent", zsh.display());
    zsh
}

/// What a machine's home holds besides its `wolf`.
#[derive(Clone, Copy)]
enum Profile {
    /// A bash login profile that puts `wolf` on `PATH`.
    BashLogin,
    /// A zsh login profile that puts `wolf` on `PATH`.
    #[cfg(target_os = "macos")]
    ZshLogin,
    /// A bash login profile that writes [`NOISE`] on stdout, then puts `wolf` on `PATH`.
    Noisy,
    /// No profile, with bash as the account's shell.
    Bare,
}

/// A machine the stand-in reaches by its name.
struct Machine {
    /// The name given to `ssh`.
    name: String,
    /// Its home, absolute.
    home: PathBuf,
    /// Its state directory, relative to the base the test runs in.
    state: PathBuf,
}

/// Makes the machine `name` with `profile`: its home, its `remote.env`, and its `bin/wolf`,
/// which execs the built `wolf` with its arguments.
fn machine(name: &str, profile: Profile) -> Machine {
    let home = remote_base().join(MACHINES).join(name);
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin)
        .unwrap_or_else(|e| panic!("failed to create {}: {e}", bin.display()));
    let (shell, profile_file, text) = match profile {
        Profile::BashLogin => (bash(), Some(".bash_profile"), PATH_LINE.to_owned()),
        #[cfg(target_os = "macos")]
        Profile::ZshLogin => (zsh(), Some(".zprofile"), PATH_LINE.to_owned()),
        Profile::Noisy => (bash(), Some(".bash_profile"), format!("{NOISE}{PATH_LINE}")),
        Profile::Bare => (bash(), None, String::new()),
    };
    if let Some(file) = profile_file {
        write(&home.join(file), &text);
    }
    write(
        &home.join("remote.env"),
        &format!(
            "remote_home={}\nremote_shell={}\n",
            quoted(&home),
            quoted(&shell)
        ),
    );
    let wolf = format!("#!/bin/sh\nexec {} \"$@\"\n", quoted(&wolf_bin()));
    write_executable(&bin.join("wolf"), wolf.as_bytes());
    Machine {
        name: name.to_owned(),
        home,
        state: Path::new(MACHINES).join(name).join(REMOTE_STATE),
    }
}

/// Writes `text` to `path`.
fn write(path: &Path, text: &str) {
    std::fs::write(path, text)
        .unwrap_or_else(|e| panic!("failed to write {}: {e}", path.display()));
}

/// Makes the directory `name` under `machine`'s home and returns its canonical path as text.
fn home_dir(machine: &Machine, name: &str) -> String {
    let dir = machine.home.join(name);
    std::fs::create_dir(&dir).unwrap_or_else(|e| panic!("failed to create {}: {e}", dir.display()));
    let canonical = std::fs::canonicalize(&dir)
        .unwrap_or_else(|e| panic!("failed to canonicalize {}: {e}", dir.display()));
    canonical.to_string_lossy().into_owned()
}

/// One run of the stand-in: the pid its call file is named by, and its arguments.
#[derive(Debug)]
struct Call {
    pid: i32,
    args: Vec<String>,
}

/// Every run of the stand-in for `machine`, by its call files.
fn calls(machine: &Machine) -> Vec<Call> {
    let entries = std::fs::read_dir(&machine.home)
        .unwrap_or_else(|e| panic!("failed to list {}: {e}", machine.home.display()));
    let mut calls = Vec::new();
    for entry in entries {
        let entry = entry.unwrap_or_else(|e| panic!("failed to read an entry: {e}"));
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(pid) = name.strip_prefix(CALL_PREFIX) else {
            continue;
        };
        let pid = pid
            .parse()
            .unwrap_or_else(|e| panic!("call file {name} names no pid: {e}"));
        let text = std::fs::read_to_string(entry.path())
            .unwrap_or_else(|e| panic!("failed to read call file {name}: {e}"));
        let args = text.lines().map(str::to_owned).collect();
        calls.push(Call { pid, args });
    }
    calls
}

/// Force-ends, on drop, every session a listing finds under its machine's state. When its case
/// panics, it first waits up to [`SERVER_START_WAIT`] for each of `sessions` to accept a connect,
/// and force-ends each that does, since a server still starting is in no listing.
struct EndsRemoteSessions {
    state: PathBuf,
    sessions: Vec<SessionId>,
}

impl EndsRemoteSessions {
    /// A guard over the sessions of `machine`, which knows no ID yet.
    fn new(machine: &Machine) -> EndsRemoteSessions {
        EndsRemoteSessions {
            state: machine.state.clone(),
            sessions: Vec::new(),
        }
    }
}

impl Drop for EndsRemoteSessions {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let deadline = Instant::now() + SERVER_START_WAIT;
            for &session in &self.sessions {
                loop {
                    if let Ok(stream) = registry::connect(&self.state, session) {
                        let _ = end_session(stream, true);
                        break;
                    }
                    if Instant::now() >= deadline {
                        break;
                    }
                    std::thread::sleep(POLL_INTERVAL);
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

/// A [`Remote`] to `machine` with `wolf` as its remote path, panicking when it fails.
fn connect(machine: &Machine, wolf: Option<&str>) -> Remote {
    Remote::connect(&local(), &machine.name, wolf).unwrap_or_else(|e| {
        panic!(
            "Remote::connect to {} with remote wolf {wolf:?} failed: {e} ({e:?})",
            machine.name
        )
    })
}

/// A client attached to `session` over a channel `remote` opens for it, once its first frame has
/// flushed.
fn attached_client(remote: &Remote, session: SessionId) -> (SessionClient, FlushWaiter) {
    let stream = remote
        .attach(session)
        .unwrap_or_else(|e| panic!("Remote::attach of session {session} failed: {e} ({e:?})"));
    let (wake, waiter) = wake_channel();
    let client =
        SessionClient::connect(stream, wake, ClientOptions::default()).unwrap_or_else(|e| {
            panic!("SessionClient::connect through the relay to session {session} failed: {e:?}")
        });
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    (client, waiter)
}

/// The first line of `client`'s current buffer, read by its Neovim.
fn first_line(client: &SessionClient) -> Vec<String> {
    probe_values(client, &["getline(1)"], &server_cwd().join("probe"))
}

/// How many clients `session`'s server under `state` lists, `None` when no listing finds it.
fn attached_clients(state: &Path, session: SessionId) -> Option<usize> {
    registry::list(state)
        .into_iter()
        .find(|found| found.hello.session == session)
        .map(|found| found.hello.clients.len())
}

/// Re-runs `observe` every [`POLL_INTERVAL`] until `done` accepts what it returned, and returns
/// that value, panicking with `desc` and the last value after [`FLUSH_TIMEOUT`].
fn poll_state<T: std::fmt::Debug>(
    desc: &str,
    observe: impl Fn() -> T,
    done: impl Fn(&T) -> bool,
) -> T {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let seen = observe();
        if done(&seen) {
            return seen;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {FLUSH_TIMEOUT:?} waiting for {desc}; last observed: {seen:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// A saved tab whose one pane edits `file` in `dir`.
fn lone_pane_tab(dir: &str, file: &Path) -> Tab {
    Tab {
        id: TabId::random(),
        directory: dir.to_owned(),
        content: TabContent {
            root: Some(Node::Pane(Pane::Edit {
                path: file.to_string_lossy().into_owned(),
                cursor: None,
                top_line: None,
                in_place: false,
                theme: PreviewTheme::Traditional,
            })),
            ..TabContent::default()
        },
    }
}

/// RM1. The broker answers `check_dir` with a typed directory canonical and a file or a missing
/// name with none, opens a directory's session once, lists running and saved sessions, and ends
/// a saved session by deleting its row and a running one through its server.
#[test]
fn the_broker_lists_opens_checks_and_ends_sessions() {
    let m = machine("rm1-broker", Profile::BashLogin);
    let mut ends = EndsRemoteSessions::new(&m);
    let odd = home_dir(&m, ODD_DIR);
    write(&m.home.join(NOTE_FILE), "# note\n");
    let remote = connect(&m, None);

    for typed in [ODD_DIR.to_owned(), format!("~/{ODD_DIR}")] {
        let answer = remote
            .check_dir(&typed)
            .unwrap_or_else(|e| panic!("check_dir({typed:?}) failed: {e} ({e:?})"));
        assert_eq!(
            answer.as_deref(),
            Some(odd.as_str()),
            "check_dir({typed:?}) must answer the directory under the remote home, canonical; \
             None means the broker found no directory there"
        );
    }
    for (typed, what) in [(NOTE_FILE, "a file"), ("missing", "nothing")] {
        let answer = remote
            .check_dir(typed)
            .unwrap_or_else(|e| panic!("check_dir({typed:?}) failed: {e} ({e:?})"));
        assert_eq!(
            answer, None,
            "check_dir({typed:?}), which names {what} under the remote home, must answer None"
        );
    }

    let opened = remote
        .open_dir(&odd)
        .unwrap_or_else(|e| panic!("open_dir({odd:?}) failed: {e} ({e:?})"));
    ends.sessions.push(opened.session);
    assert!(
        opened.fresh,
        "open_dir of a directory with no session must say the session {} is new",
        opened.session
    );
    let again = remote
        .open_dir(&odd)
        .unwrap_or_else(|e| panic!("a second open_dir({odd:?}) failed: {e} ({e:?})"));
    assert_eq!(
        (again.session, again.fresh),
        (opened.session, false),
        "a second open_dir must find the running session {}, not new, as (session, fresh)",
        opened.session
    );
    let running = SessionListing {
        id: opened.session,
        dir: odd.clone(),
        running: true,
    };
    let listed = remote
        .list()
        .unwrap_or_else(|e| panic!("list failed: {e} ({e:?})"));
    assert!(
        listed.contains(&running),
        "list must hold {running:?}; it answered {listed:?}"
    );

    let saved_dir = home_dir(&m, "saved");
    let saved = SessionId::random();
    let tab = lone_pane_tab(&saved_dir, &Path::new(&saved_dir).join("saved.md"));
    assert!(
        SessionStore::open(&m.state).write(saved, &saved_dir, &tab),
        "premise: session {saved}'s row must be written under {}",
        m.state.display()
    );
    let saved_listing = SessionListing {
        id: saved,
        dir: saved_dir,
        running: false,
    };
    let listed = remote
        .list()
        .unwrap_or_else(|e| panic!("list failed: {e} ({e:?})"));
    assert!(
        listed.contains(&saved_listing),
        "list must hold the saved session as {saved_listing:?}; it answered {listed:?}"
    );

    let reply = remote
        .end(saved, false)
        .unwrap_or_else(|e| panic!("end of the saved session {saved} failed: {e} ({e:?})"));
    assert!(
        reply.ended,
        "end of the saved session {saved} must answer ended; it answered {reply:?}"
    );
    let listed = remote
        .list()
        .unwrap_or_else(|e| panic!("list failed: {e} ({e:?})"));
    assert!(
        !listed.iter().any(|listing| listing.id == saved),
        "list must no longer hold the ended saved session {saved}; it answered {listed:?}"
    );

    let reply = remote.end(opened.session, true).unwrap_or_else(|e| {
        panic!(
            "a forced end of session {} failed: {e} ({e:?})",
            opened.session
        )
    });
    assert!(
        reply.ended,
        "a forced end of the running session {} must answer ended; it answered {reply:?}",
        opened.session
    );
}

/// RM2. A client attaches through the relay, edits the session, and its detach leaves the
/// session running with no client.
#[test]
fn a_client_attaches_through_the_relay() {
    let m = machine("rm2-relay", Profile::BashLogin);
    let mut ends = EndsRemoteSessions::new(&m);
    home_dir(&m, PROJECT);
    let remote = connect(&m, None);
    let opened = remote
        .open_dir(PROJECT)
        .unwrap_or_else(|e| panic!("open_dir({PROJECT:?}) failed: {e} ({e:?})"));
    ends.sessions.push(opened.session);
    let session = opened.session;

    let (client, waiter) = attached_client(&remote, session);
    assert_eq!(
        client.hello().session,
        session,
        "the server reached through the relay must answer as the session attached"
    );
    insert_text(&client, &waiter, TYPED);
    assert_eq!(
        first_line(&client),
        vec![TYPED.to_owned()],
        "the session's Neovim must read the line typed through the relay in its startup buffer"
    );
    poll_state(
        "the server to list the relayed client, as Some(1)",
        || attached_clients(&m.state, session),
        |clients| *clients == Some(1),
    );

    client.detach();
    drop(waiter);
    poll_state(
        "the server to list no client once the relayed one detached, as Some(0); Some(1) means \
         it still holds the client, None that no server answers as the session",
        || attached_clients(&m.state, session),
        |clients| *clients == Some(0),
    );
}

/// RM3. A session whose server speaks another protocol version refuses a client through the
/// relay; the broker's `restart` ends it and starts it again under its ID in this version, with
/// its saved tab.
#[test]
fn a_server_of_another_version_is_ended_and_restarted_with_its_tab() {
    let m = machine("rm3-version", Profile::BashLogin);
    let mut ends = EndsRemoteSessions::new(&m);
    let dir = server_cwd();
    let dir_text = dir.to_string_lossy().into_owned();
    let file = dir.join("saved.md");
    write(&file, "# saved\n");
    let session = SessionId::random();
    ends.sessions.push(session);
    assert!(
        SessionStore::open(&m.state).write(session, &dir_text, &lone_pane_tab(&dir_text, &file)),
        "premise: session {session}'s row must be written under {}",
        m.state.display()
    );
    let other = PROTOCOL_VERSION + 1;
    let daemon = SessionDaemon::start(
        &m.state,
        config_in(dir.clone(), DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions {
            session,
            protocol: other,
            ..ServerOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("the daemon of protocol {other} did not start: {e:?}"));
    let (ran_tx, ran) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = ran_tx.send(daemon.run());
    });

    let remote = connect(&m, None);
    let stream = remote
        .attach(session)
        .unwrap_or_else(|e| panic!("Remote::attach of session {session} failed: {e} ({e:?})"));
    let (wake, _waiter) = wake_channel();
    let refused = SessionClient::connect(stream, wake, ClientOptions::default());
    assert!(
        matches!(refused, Err(SessionError::Version { server }) if server == other),
        "premise: a client of protocol {PROTOCOL_VERSION} through the relay must fail Version \
         with the server's {other}; it got {}",
        match &refused {
            Ok(client) => format!("a client of protocol {}", client.hello().protocol),
            Err(e) => format!("{e:?}"),
        }
    );
    drop(refused);

    let reply = remote
        .restart(session, false)
        .unwrap_or_else(|e| panic!("restart of session {session} failed: {e} ({e:?})"));
    assert!(
        reply.ended,
        "restart of session {session}, which holds no unsaved buffer or program, must answer \
         ended; it answered {reply:?}"
    );
    assert!(
        ran.recv_timeout(FLUSH_TIMEOUT).is_ok(),
        "the daemon of protocol {other} must stop serving once restart answered ended; its run \
         had not returned {FLUSH_TIMEOUT:?} later"
    );

    let (client, waiter) = attached_client(&remote, session);
    assert_eq!(
        (client.hello().protocol, client.hello().session),
        (PROTOCOL_VERSION, session),
        "the restarted server must speak protocol {PROTOCOL_VERSION} as session {session}, as \
         (protocol, session)"
    );
    poll_until(
        &waiter,
        "the restarted session to reopen its saved tab's file saved.md",
        || client.open_files().map(|files| files.files),
        |files| files.as_ref().is_some_and(|files| files.contains(&file)),
    );
}

/// RS2. A front-end's attach through a machine's relay to a session whose server speaks another
/// protocol version fails as one of another version. The unforced restart of the session, whose
/// Neovim holds an unsaved buffer and whose terminal runs `sleep`, is refused, naming both; the
/// forced restart ends it, and the attach then reaches the session in this version.
#[test]
fn an_attach_restarts_a_session_of_another_version_with_unsaved_work_only_forced() {
    let m = machine("rs2-version", Profile::BashLogin);
    let mut ends = EndsRemoteSessions::new(&m);
    let dir = server_cwd();
    let dir_text = dir.to_string_lossy().into_owned();
    let file = dir.join("saved.md");
    write(&file, "# saved\n");
    let session = SessionId::random();
    ends.sessions.push(session);
    assert!(
        SessionStore::open(&m.state).write(session, &dir_text, &lone_pane_tab(&dir_text, &file)),
        "premise: session {session}'s row must be written under {}",
        m.state.display()
    );
    let other = PROTOCOL_VERSION + 1;
    let daemon = SessionDaemon::start(
        &m.state,
        config_in(dir.clone(), DEFAULT_COLS, DEFAULT_ROWS),
        ServerOptions {
            session,
            protocol: other,
            ..ServerOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("the daemon of protocol {other} did not start: {e:?}"));
    let (ran_tx, ran) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = ran_tx.send(daemon.run());
    });

    let stream = registry::connect(&m.state, session)
        .unwrap_or_else(|e| panic!("registry::connect to session {session} failed: {e:?}"));
    let (wake, waiter) = wake_channel();
    let worker = SessionClient::connect(
        stream,
        wake,
        ClientOptions {
            protocol: other,
            ..ClientOptions::default()
        },
    )
    .unwrap_or_else(|e| panic!("premise: a client of protocol {other} must attach: {e:?}"));
    waiter.wait_for_initial_flush(&worker, FLUSH_TIMEOUT);
    insert_text(&worker, &waiter, TYPED);
    poll_until(
        &waiter,
        &format!("premise: the typed {TYPED} to show on row 0 before the terminal opens"),
        || worker.read_snapshot().active_grid().row_text(0),
        |row| row.contains(TYPED),
    );
    let terminal = open_session(&worker, TerminalTarget::Window(0), interactive_sh());
    run_line(&worker, terminal, "sleep 300");
    let _programs = poll_state(
        "premise: the server to name the running sleep, as its hello's programs",
        || {
            registry::connect(&m.state, session)
                .map_err(|e| format!("{e:?}"))
                .and_then(|stream| identify(stream).map_err(|e| format!("{e:?}")))
                .map(|hello| hello.programs)
        },
        |programs| {
            programs
                .as_ref()
                .is_ok_and(|p| p.iter().any(|p| p == "sleep"))
        },
    );
    worker.detach();
    drop(waiter);
    poll_state(
        &format!(
            "premise: the server to list no client once the client of protocol {other} detached"
        ),
        || attached_clients(&m.state, session),
        |clients| *clients == Some(0),
    );

    let remote = connect(&m, None);
    let host = Host::Remote(&remote);
    let (wake, _refused_waiter) = wake_channel();
    let Err(error) = host.connect(session, wake, ClientOptions::default()) else {
        panic!(
            "Host::connect through the relay to session {session}, whose server speaks protocol \
             {other}, must fail; it attached a client of protocol {PROTOCOL_VERSION}"
        );
    };
    assert!(
        error.other_version(),
        "Host::connect through the relay to a server of protocol {other} must fail as one of \
         another version; it failed with {error} ({error:?})"
    );

    let reply = host.restart(session, false).unwrap_or_else(|e| {
        panic!("the unforced restart of session {session} failed: {e} ({e:?})")
    });
    assert_eq!(
        (
            reply.ended,
            reply.unsaved,
            reply.waiting,
            reply.programs.clone()
        ),
        (false, true, false, vec!["sleep".to_owned()]),
        "the unforced restart of session {session}, whose Neovim holds an unsaved buffer and whose \
         terminal runs sleep, must be refused naming both, as (ended, unsaved, waiting, programs); \
         it answered {reply:?}"
    );

    let reply = host
        .restart(session, true)
        .unwrap_or_else(|e| panic!("the forced restart of session {session} failed: {e} ({e:?})"));
    assert!(
        reply.ended,
        "the forced restart of session {session} must answer ended; it answered {reply:?}"
    );
    assert!(
        ran.recv_timeout(FLUSH_TIMEOUT).is_ok(),
        "the daemon of protocol {other} must stop serving once the forced restart answered ended; \
         its run had not returned {FLUSH_TIMEOUT:?} later"
    );

    let (wake, waiter) = wake_channel();
    let client = host
        .connect(session, wake, ClientOptions::default())
        .unwrap_or_else(|e| {
            panic!("Host::connect to the restarted session {session} failed: {e} ({e:?})")
        });
    waiter.wait_for_initial_flush(&client, FLUSH_TIMEOUT);
    assert_eq!(
        (client.hello().protocol, client.hello().session),
        (PROTOCOL_VERSION, session),
        "the restarted server must speak protocol {PROTOCOL_VERSION} as session {session}, as \
         (protocol, session)"
    );
}

/// `reply` as a broker sends it.
fn encoded(reply: &BrokerReply) -> Value {
    reply
        .encode()
        .unwrap_or_else(|e| panic!("the broker reply {reply:?} did not encode: {e:?}"))
}

/// Writes a broker `name` in `machine`'s `bin` that writes its ready line and `frames`, whatever
/// it is sent, then reads its stdin to the end, and returns its path, for `remote-wolf`.
fn scripted_broker(machine: &Machine, name: &str, frames: &[Value]) -> String {
    let mut bytes = Vec::new();
    for frame in frames {
        wire::write_frame(&mut bytes, frame)
            .unwrap_or_else(|e| panic!("failed to frame {frame:?}: {e}"));
    }
    let sent = machine.home.join(format!("{name}.frames"));
    std::fs::write(&sent, bytes)
        .unwrap_or_else(|e| panic!("failed to write {}: {e}", sent.display()));
    let broker = machine.home.join("bin").join(name);
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' '{READY}'\ncat {}\nexec cat > /dev/null\n",
        quoted(&sent)
    );
    write_executable(&broker, script.as_bytes());
    broker.to_string_lossy().into_owned()
}

/// RM4. A broker that answers a hello of another protocol version is refused.
#[test]
fn a_broker_of_another_version_is_refused() {
    let m = machine("rm4-broker-version", Profile::Bare);
    let other = PROTOCOL_VERSION + 1;
    let broker = scripted_broker(
        &m,
        "versioned-broker",
        &[encoded(&BrokerReply::Hello { protocol: other })],
    );

    let result = Remote::connect(&local(), &m.name, Some(&broker));
    assert!(
        matches!(result, Err(RemoteError::Version { remote }) if remote == other),
        "Remote::connect to a broker of protocol {other} must fail Version naming it; it got {}",
        match &result {
            Ok(_) => "a connected Remote".to_owned(),
            Err(e) => format!("{e:?}"),
        }
    );
}

/// RM5. When the link drops, the client reads its connection gone but not the session ended, and
/// a new connection attaches to the session as it was.
#[test]
fn a_client_reattaches_after_the_link_drops() {
    let m = machine("rm5-reconnect", Profile::BashLogin);
    let mut ends = EndsRemoteSessions::new(&m);
    home_dir(&m, PROJECT);
    let remote = connect(&m, None);
    let opened = remote
        .open_dir(PROJECT)
        .unwrap_or_else(|e| panic!("open_dir({PROJECT:?}) failed: {e} ({e:?})"));
    ends.sessions.push(opened.session);
    let (client, waiter) = attached_client(&remote, opened.session);
    insert_text(&client, &waiter, TYPED);

    let pids: Vec<i32> = calls(&m).iter().map(|call| call.pid).collect();
    assert_eq!(
        pids.len(),
        2,
        "premise: the broker's channel and the relay's each leave a call file; found pids {pids:?}"
    );
    for &pid in &pids {
        // SAFETY: kill takes no pointer.
        let rc = unsafe { libc::kill(pid, libc::SIGKILL) };
        assert!(
            rc == 0,
            "kill({pid}, SIGKILL) failed: {}",
            std::io::Error::last_os_error()
        );
    }
    poll_state(
        "the client's connected() to read false once the broker and relay were killed",
        || client.connected(),
        |connected| !*connected,
    );
    assert!(
        !client.ended(),
        "a client whose link dropped must not read the session ended; nothing ended it"
    );
    drop(client);
    drop(waiter);

    let remote = connect(&m, None);
    let (client, _waiter) = attached_client(&remote, opened.session);
    assert_eq!(
        first_line(&client),
        vec![TYPED.to_owned()],
        "a client attached again after the link dropped must find the line typed before it"
    );
}

/// Connects to `machine` with `wolf` as its remote path and asserts that `list` answers.
fn assert_lists(machine: &Machine, wolf: Option<&str>) {
    let remote = connect(machine, wolf);
    let listed = remote.list();
    assert!(
        listed.is_ok(),
        "list on {} must answer once connected; it failed: {:?}",
        machine.name,
        listed.err()
    );
}

/// RM6. With no path for the machine, `wolf` is found through a bash login shell's profile.
#[test]
fn wolf_is_found_through_a_bash_login_shell() {
    let m = machine("rm6-bash", Profile::BashLogin);
    assert_lists(&m, None);
}

/// RM7. With no path for the machine, `wolf` is found through a zsh login shell's profile.
#[cfg(target_os = "macos")]
#[test]
fn wolf_is_found_through_a_zsh_login_shell() {
    let m = machine("rm7-zsh", Profile::ZshLogin);
    assert_lists(&m, None);
}

/// RM8. A machine's `wolf` path runs with no profile to find it.
#[test]
fn a_machines_wolf_path_runs_without_the_login_shell() {
    let m = machine("rm8-path", Profile::Bare);
    let wolf = m.home.join("bin").join("wolf");
    assert_lists(&m, Some(&wolf.to_string_lossy()));
}

/// RM9. What a login profile writes before the ready line, a line cut short among it, is skipped.
#[test]
fn a_login_profiles_output_before_the_ready_line_is_skipped() {
    let m = machine("rm9-noisy", Profile::Noisy);
    assert_lists(&m, None);
}

/// Whether `args` holds `flag` directly followed by `value`.
fn follows(args: &[String], flag: &str, value: &str) -> bool {
    args.windows(2)
        .any(|pair| pair[0] == flag && pair[1] == value)
}

/// RM10. The broker's channel and an attach's each run `ssh` with the machine's control socket
/// under the local state, the control master, batch mode, the timeouts and keep-alives, no
/// terminal, and the machine then the command after `--`.
#[test]
fn every_channel_runs_ssh_with_the_control_socket_batch_mode_and_keep_alives() {
    let m = machine("rm10-options", Profile::BashLogin);
    let remote = connect(&m, None);
    let missing = SessionId::random();
    let attached = remote.attach(missing);
    assert!(
        matches!(attached, Err(RemoteError::Unreachable(_))),
        "attach of session {missing}, which no server runs, must fail Unreachable; it got \
         {attached:?}"
    );

    let ssh_dir = local().join("ssh");
    let mode = std::fs::metadata(&ssh_dir)
        .ok()
        .filter(std::fs::Metadata::is_dir)
        .map(|meta| meta.permissions().mode() & 0o777);
    assert_eq!(
        mode,
        Some(0o700),
        "{} must be a directory of mode 0o700, as Some(mode); None means no such directory",
        ssh_dir.display()
    );

    let control = ssh_dir.join(swap_dir_name(Path::new(&m.name)));
    let control = control.to_string_lossy();
    let calls = calls(&m);
    assert_eq!(
        calls.len(),
        2,
        "the broker's channel and the attach's must each run the stand-in once; calls: {calls:?}"
    );
    let mut commands = Vec::new();
    for call in &calls {
        let args = &call.args;
        assert!(
            follows(args, "-S", &control),
            "every channel must pass -S {control}; call {} passed {args:?}",
            call.pid
        );
        for option in ["ControlMaster=auto", "BatchMode=yes"] {
            assert!(
                follows(args, "-o", option),
                "every channel must pass -o {option}; call {} passed {args:?}",
                call.pid
            );
        }
        for prefix in [
            "ControlPersist=",
            "ConnectTimeout=",
            "ServerAliveInterval=",
            "ServerAliveCountMax=",
        ] {
            assert!(
                args.windows(2)
                    .any(|pair| pair[0] == "-o" && pair[1].starts_with(prefix)),
                "every channel must pass -o {prefix}…; call {} passed {args:?}",
                call.pid
            );
        }
        assert!(
            args.iter().any(|arg| arg == "-T"),
            "every channel must pass -T; call {} passed {args:?}",
            call.pid
        );
        let rest = args
            .iter()
            .position(|arg| arg == "--")
            .map(|dash| &args[dash + 1..]);
        assert!(
            rest.is_some_and(|rest| rest.len() == 2 && rest[0] == m.name),
            "every channel must end with --, the machine {} and one command; call {} passed \
             {args:?}",
            m.name,
            call.pid
        );
        commands.push(args[args.len() - 1].clone());
    }
    let attach = format!("internal-attach --session {missing}");
    let broker = commands
        .iter()
        .filter(|c| c.contains("internal-broker"))
        .count();
    let attaches = commands.iter().filter(|c| c.contains(&attach)).count();
    assert_eq!(
        (broker, attaches),
        (1, 1),
        "one command must run internal-broker and the other {attach:?}, as (broker, attach) \
         counts; the commands were {commands:?}"
    );
}

/// What [`scripted_broker`] sends for RM11 and RM12: its hello, a frame that is no broker reply,
/// then a `listed` answer, which a request that read past the bad frame would take for its own.
fn hello_bogus_listed() -> Vec<Value> {
    vec![
        encoded(&BrokerReply::Hello {
            protocol: PROTOCOL_VERSION,
        }),
        Value::Array(vec![Value::from("bogus"), Value::Nil]),
        encoded(&BrokerReply::Listed {
            sessions: Vec::new(),
        }),
    ]
}

/// RM11. A request whose answer does not decode closes the broker's channel: `is_open` reads
/// false, and the next request fails `Unreachable` rather than read the answer queued behind.
/// An `Ok` from that request is the queued `listed` frame, and an `Io` error a write to a channel
/// shut down while `Remote` still counted it open.
#[test]
fn a_failed_request_closes_the_brokers_channel() {
    let m = machine("rm11-closed", Profile::Bare);
    let broker = scripted_broker(&m, "bogus-broker", &hello_bogus_listed());
    let remote = Remote::connect(&local(), &m.name, Some(&broker))
        .unwrap_or_else(|e| panic!("Remote::connect to the scripted broker failed: {e} ({e:?})"));
    assert!(
        remote.is_open(),
        "premise: a Remote whose connect answered must read open"
    );

    let first = remote.list();
    assert!(
        matches!(first, Err(RemoteError::Session(_))),
        "premise: list must fail Session on a frame that is no broker reply; it got {first:?}"
    );
    assert!(
        !remote.is_open(),
        "a Remote whose request read an answer that does not decode must read closed; it reads \
         open"
    );
    let second = remote.list();
    assert!(
        matches!(second, Err(RemoteError::Unreachable(_))),
        "a request after the channel closed must fail Unreachable at once; it got {second:?}"
    );
}

/// RM12. `Remotes` hands every caller a machine's one `Remote` while it is open, and connects a
/// new one once its channel closed.
#[test]
fn remotes_share_a_machines_remote_until_its_channel_closes() {
    let m = machine("rm12-remotes", Profile::Bare);
    let broker = scripted_broker(&m, "bogus-broker", &hello_bogus_listed());
    let remotes = Remotes::new(local(), BTreeMap::from([(m.name.clone(), broker)]));
    let get = || {
        remotes
            .get(&m.name)
            .unwrap_or_else(|e| panic!("Remotes::get({}) failed: {e} ({e:?})", m.name))
    };

    let first = get();
    let again = get();
    assert!(
        Arc::ptr_eq(&first, &again),
        "two gets of {} while its Remote is open must answer one Remote; they answered two",
        m.name
    );
    let failed = first.list();
    assert!(
        matches!(failed, Err(RemoteError::Session(_))) && !first.is_open(),
        "premise: list must fail Session on the bad frame and close the Remote; it got {failed:?} \
         and is_open {}",
        first.is_open()
    );
    let next = get();
    assert_eq!(
        (Arc::ptr_eq(&first, &next), next.is_open()),
        (false, true),
        "a get after the Remote of {} closed must answer a new, open Remote, as (the closed one, \
         open)",
        m.name
    );
}

/// RM13. The broker's `ensure` leaves a session a server runs alone, answering `false`, and
/// starts a session no server runs under its ID, answering `true`.
#[test]
fn ensure_starts_a_session_no_server_runs_and_leaves_a_running_one() {
    let m = machine("rm13-ensure", Profile::BashLogin);
    let mut ends = EndsRemoteSessions::new(&m);
    let dir = home_dir(&m, PROJECT);
    let remote = connect(&m, None);
    let opened = remote
        .open_dir(&dir)
        .unwrap_or_else(|e| panic!("open_dir({dir:?}) failed: {e} ({e:?})"));
    ends.sessions.push(opened.session);
    let running = opened.session;

    let started = remote
        .ensure(running, &dir)
        .unwrap_or_else(|e| panic!("ensure of the running session {running} failed: {e} ({e:?})"));
    assert!(
        !started,
        "ensure of session {running}, which a server runs, must answer false; it answered true"
    );
    let listed = remote
        .list()
        .unwrap_or_else(|e| panic!("list failed: {e} ({e:?})"));
    let servers = listed
        .iter()
        .filter(|listing| listing.id == running && listing.running)
        .count();
    assert_eq!(
        servers, 1,
        "the listing must hold session {running} running once after its ensure; it answered \
         {listed:?}"
    );

    let fresh = SessionId::random();
    ends.sessions.push(fresh);
    let started = remote
        .ensure(fresh, &dir)
        .unwrap_or_else(|e| panic!("ensure of session {fresh} failed: {e} ({e:?})"));
    assert!(
        started,
        "ensure of session {fresh}, which no server runs, must answer true; it answered false"
    );
    let listed = remote
        .list()
        .unwrap_or_else(|e| panic!("list failed: {e} ({e:?})"));
    assert!(
        listed
            .iter()
            .any(|listing| listing.id == fresh && listing.running),
        "the listing must hold session {fresh} running once ensure answered true; it answered \
         {listed:?}"
    );
}

/// A client attached to the session of [`PROJECT`] on a machine, which the case opened through
/// its broker. The fields drop in order, so the client closes before its channel's `Remote`.
struct Attached {
    client: SessionClient,
    waiter: FlushWaiter,
    /// The project, absolute and canonical.
    project: PathBuf,
    _remote: Remote,
}

/// Makes [`PROJECT`] under `machine`'s home holding `files`, each a path relative to it and its
/// text, opens its session through the broker, recording it in `ends`, and attaches a client.
fn attached_project(
    machine: &Machine,
    ends: &mut EndsRemoteSessions,
    files: &[(&str, &[u8])],
) -> Attached {
    let project = PathBuf::from(home_dir(machine, PROJECT));
    for (name, text) in files {
        let path = project.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .unwrap_or_else(|e| panic!("failed to create {}: {e}", parent.display()));
        }
        std::fs::write(&path, text)
            .unwrap_or_else(|e| panic!("failed to write {}: {e}", path.display()));
    }
    attach_to_project(machine, ends, project)
}

/// Opens the session of `project`, [`PROJECT`] under `machine`'s home as the case made it, through
/// the broker, recording it in `ends`, and attaches a client.
fn attach_to_project(
    machine: &Machine,
    ends: &mut EndsRemoteSessions,
    project: PathBuf,
) -> Attached {
    let remote = connect(machine, None);
    let opened = remote
        .open_dir(PROJECT)
        .unwrap_or_else(|e| panic!("open_dir({PROJECT:?}) failed: {e} ({e:?})"));
    ends.sessions.push(opened.session);
    let (client, waiter) = attached_client(&remote, opened.session);
    Attached {
        client,
        waiter,
        project,
        _remote: remote,
    }
}

/// A wake that does nothing, for a search whose state a case reads by polling.
fn no_wake() -> WakeFn {
    Arc::new(|| {})
}

/// Whether `search` is complete, and the displays of its entries outside [`REMOTE_STATE`], sorted.
///
/// A server hands its relative state directory to Neovim, which resolves the swap directory in
/// it against the session's directory, so a session's file search lists its swap files there.
fn listing(search: &FileSearch) -> (bool, Vec<String>) {
    let state = search.read();
    let swap = format!("{REMOTE_STATE}/");
    let mut displays: Vec<String> = state
        .entries
        .iter()
        .map(|e| e.display.clone())
        .filter(|display| !display.starts_with(&swap))
        .collect();
    displays.sort();
    (state.complete, displays)
}

/// The children of `dir` in `search`'s tree index but [`REMOTE_STATE`], each as whether it is a
/// directory and its path relative to the root, for the reason [`listing`] gives.
fn tree_children(search: &FileSearch, dir: &str) -> Vec<(bool, String)> {
    search
        .read()
        .tree
        .children_of(dir)
        .iter()
        .map(|node| match node {
            TreeNode::Dir { rel_path, .. } => (true, rel_path.clone()),
            TreeNode::File { rel_path, .. } => (false, rel_path.clone()),
        })
        .filter(|(_, rel_path)| rel_path != REMOTE_STATE)
        .collect()
}

/// RM14. A client through the relay lists the machine's files and their tree, and the same
/// search lists a file the session's Neovim writes, once.
#[test]
fn a_client_through_the_relay_lists_the_machines_files_and_follows_a_write() {
    let m = machine("rm14-files", Profile::BashLogin);
    let mut ends = EndsRemoteSessions::new(&m);
    let a = attached_project(
        &m,
        &mut ends,
        &[("top.md", b"# top\n"), ("docs/guide.md", b"# guide\n")],
    );
    let search = a.client.start_file_search(no_wake());
    poll_state(
        "the file search to complete, as (complete, sorted displays)",
        || listing(&search),
        |(complete, _)| *complete,
    );
    assert_eq!(
        listing(&search).1,
        ["docs/guide.md", "top.md"],
        "the complete file search must list the project's two files, sorted; the left is what \
         it lists"
    );
    assert_eq!(
        (tree_children(&search, ""), tree_children(&search, "docs")),
        (
            vec![(true, "docs".to_owned()), (false, "top.md".to_owned())],
            vec![(false, "docs/guide.md".to_owned())],
        ),
        "the search's tree must hold docs then top.md at the root and guide.md under docs, each \
         as (is a directory, path); the left is the tree it holds"
    );

    ex_command(&a.client, "e fresh.md");
    insert_text(&a.client, &a.waiter, "fresh line");
    ex_command(&a.client, "w");
    poll_state(
        "the file search to list fresh.md, which the session's Neovim wrote, once among the \
         project's files, as (complete, sorted displays). The two files alone are a listing that \
         never followed the write; a display twice, a listing that holds an entry twice",
        || listing(&search),
        |(_, displays)| displays == &["docs/guide.md", "fresh.md", "top.md"],
    );
}

/// RM15. A client through the relay finds a line by content search on the machine, with the
/// search's options: a case-sensitive query skips a line that differs only in case.
#[test]
fn a_client_through_the_relay_finds_a_line_by_content_search() {
    let m = machine("rm15-search", Profile::BashLogin);
    let mut ends = EndsRemoteSessions::new(&m);
    let a = attached_project(
        &m,
        &mut ends,
        &[
            ("docs/guide.md", b"# guide\n\nneedle here\n"),
            ("top.md", b"# top\n\nNEEDLE in capitals\n"),
        ],
    );
    let search: SearchSession = a.client.start_search(
        SearchOptions {
            query: "needle".to_owned(),
            use_regex: false,
            case_sensitive: true,
            all_files: true,
        },
        no_wake(),
    );
    poll_state(
        "the content search to complete, as (complete, error, matches)",
        || {
            let state = search.read();
            (state.complete, state.error.clone(), state.matches.len())
        },
        |(complete, _, _)| *complete,
    );
    let state = search.read();
    let found: Vec<(String, u64)> = state
        .matches
        .iter()
        .map(|found| (found.rel_path.clone(), found.line_number))
        .collect();
    assert_eq!(
        (state.error.clone(), found),
        (None, vec![("docs/guide.md".to_owned(), 3)]),
        "the complete search must find needle once, at docs/guide.md line 3, with no error, as \
         (error, matches as (file, line)). top.md's line too is a search run \
         case-insensitively"
    );
}

/// RM16. A client through the relay is served an image beside a previewed source on the machine,
/// and refused one in the machine's home, outside the preview's root.
#[test]
fn a_client_through_the_relay_is_served_a_previews_image() {
    const IMG: &[u8] = b"\x89PNG\r\n\x1a\nin the remote project";
    const SECRET: &[u8] = b"\x89PNG\r\n\x1a\nin the remote home";
    let m = machine("rm16-image", Profile::BashLogin);
    let repo = m
        .home
        .ancestors()
        .find(|dir| dir.join(".git").symlink_metadata().is_ok());
    assert!(
        repo.is_none(),
        "premise: no directory at or above {} holds a .git, but {repo:?} does, so the preview's \
         root would take in the machine's home; run with TMPDIR outside any repository",
        m.home.display()
    );
    let secret = m.home.join("secret.png");
    write_bytes(&secret, SECRET);
    let mut ends = EndsRemoteSessions::new(&m);
    let a = attached_project(
        &m,
        &mut ends,
        &[("doc.md", b"# doc\n\n![](img.png)\n"), ("img.png", IMG)],
    );
    let doc = a.project.join("doc.md");
    let baseline = a.client.read_snapshot().seq;
    a.client.send_input(InputEvent::Open { path: doc.clone() });
    a.waiter
        .wait_for_open(&a.client, &doc, baseline, true, FLUSH_TIMEOUT);
    let preview = a.client.open_preview();
    assert!(
        preview > 0,
        "premise: open_preview on doc.md answers its preview buffer; it answered {preview}"
    );
    let win = poll_state(
        "a preview window whose source is doc.md in the client's snapshot, as its window",
        || {
            a.client
                .read_snapshot()
                .previews
                .iter()
                .find(|(_, info)| info.source_path == doc)
                .map(|(win, _)| *win)
        },
        Option::is_some,
    )
    .expect("poll_state returned only once a preview showed doc.md");

    let img_uri = file_uri(&a.project.join("img.png"));
    let served = a.client.preview_asset(win, &img_uri);
    assert_eq!(
        served
            .as_ref()
            .map(|asset| (asset.bytes.as_slice(), asset.mime)),
        Some((IMG, "image/png")),
        "{img_uri}, beside the previewed doc.md in the project, must be served for window {win} \
         as img.png's bytes with image/png, as Some((bytes, mime)); None means no image came \
         back"
    );
    let secret_uri = file_uri(&secret);
    let refused = a.client.preview_asset(win, &secret_uri);
    assert!(
        refused.is_none(),
        "{secret_uri}, in the machine's home outside the preview's root, must not be served; it \
         was served as {} bytes with {}",
        refused.as_ref().map_or(0, |asset| asset.bytes.len()),
        refused.as_ref().map_or("", |asset| asset.mime)
    );
}

/// Writes `bytes` to `path`.
fn write_bytes(path: &Path, bytes: &[u8]) {
    std::fs::write(path, bytes)
        .unwrap_or_else(|e| panic!("failed to write {}: {e}", path.display()));
}

/// The preview URI that names the file at `path`, as a page resolves an image's `src`.
fn file_uri(path: &Path) -> String {
    base_uri_for(&path.to_string_lossy())
        .unwrap_or_else(|| panic!("premise: {} is absolute", path.display()))
}

/// RM17. A client through the relay reads the machine's recent files, which an open through it
/// records, and a file search it starts ranks the recent file first.
#[test]
fn a_client_through_the_relay_reads_the_machines_recent_files() {
    let m = machine("rm17-recent", Profile::BashLogin);
    let mut ends = EndsRemoteSessions::new(&m);
    let a = attached_project(
        &m,
        &mut ends,
        &[("top.md", b"# top\n"), ("other.md", b"# other\n")],
    );
    let top = a.project.join("top.md");
    let baseline = a.client.read_snapshot().seq;
    a.client.send_input(InputEvent::Open { path: top.clone() });
    a.waiter
        .wait_for_open(&a.client, &top, baseline, true, FLUSH_TIMEOUT);
    poll_state(
        "premise: the client's recent files to list top.md, as their displays. The server's \
         core records an open in its own state directory's recent files, as a core's input pump \
         does (mru_open_records.rs); through a server this poll is the first measurement",
        || {
            a.client
                .mru_recent()
                .into_iter()
                .map(|entry| entry.display)
                .collect::<Vec<_>>()
        },
        |displays| displays.iter().any(|display| display == "top.md"),
    );

    let search = a.client.start_file_search(no_wake());
    poll_state(
        "the file search to complete, as (complete, sorted displays)",
        || listing(&search),
        |(complete, _)| *complete,
    );
    let top_rank = {
        let view = search.read();
        view.entries
            .iter()
            .position(|entry| entry.display == "top.md")
            .map(|index| (index, view.ranks.get(index)))
    };
    assert!(
        matches!(top_rank, Some((_, Some(0)))),
        "the file search must rank the recent top.md 0, as Some((its index in the entries, its \
         rank)); it gives {top_rank:?}. None is a search that does not list top.md, and a rank \
         of None or another number is one whose ranks do not put the recent file first"
    );
}

/// Runs `git` with `args` in `dir`, with the developer's configuration shut out on the command and
/// a fixed author, and panics with its output when it fails.
fn git_in(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Wolf Test")
        .env("GIT_AUTHOR_EMAIL", "wolf-test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Wolf Test")
        .env("GIT_COMMITTER_EMAIL", "wolf-test@example.invalid")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "premise: could not run git {args:?} in {}: {e}",
                dir.display()
            )
        });
    assert!(
        out.status.success(),
        "premise: git {args:?} in {} exited with {}; stderr: {}",
        dir.display(),
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
}

/// RM18. A client through the relay lists a git project's files by the git rule of
/// `specs/project-files.md`: a tracked file that an ignore rule matches is listed, and an untracked
/// one is not.
#[test]
fn a_client_through_the_relay_lists_a_git_projects_files() {
    let m = machine("rm18-git", Profile::BashLogin);
    let mut ends = EndsRemoteSessions::new(&m);
    let project = PathBuf::from(home_dir(&m, PROJECT));
    git_in(&project, &["init", "-q", "-b", "main"]);
    write(&project.join(".gitignore"), "*.log\n");
    write(&project.join("kept.log"), "tracked though ignored\n");
    std::fs::create_dir(project.join(".circleci")).expect("failed to create .circleci/");
    write(&project.join(".circleci/config.yml"), "version: 2\n");
    git_in(&project, &["add", "-A"]);
    git_in(&project, &["add", "-f", "kept.log"]);
    git_in(&project, &["commit", "-q", "-m", "fixture"]);
    std::fs::create_dir(project.join("notes")).expect("failed to create notes/");
    write(&project.join("notes/untracked.md"), "untracked\n");
    write(&project.join("debug.log"), "ignored\n");

    let a = attach_to_project(&m, &mut ends, project);
    let search = a.client.start_file_search(no_wake());
    poll_state(
        "the file search to complete, as (complete, sorted displays)",
        || listing(&search),
        |(complete, _)| *complete,
    );
    assert_eq!(
        listing(&search).1,
        [
            ".circleci/config.yml",
            ".gitignore",
            "kept.log",
            "notes/untracked.md"
        ],
        "the complete file search of a git project must list its tracked files, kept.log \
         though `*.log` matches it, and the untracked notes/untracked.md, sorted; the left is \
         what it lists. kept.log missing is a listing that applied the ignore rule to a tracked \
         file; debug.log listed, one that applied no ignore rule"
    );
}
