//! The `wolf` command, whose command line `specs/wolf-command.md` specifies: `wolf [--wait]
//! [PATH]`, the `VERB-NOUN` commands and `help`. `open-file` and the first form send one
//! [`OpenRequest`] to a running Wolf over the channel of
//! `specs/cli-and-file-open.md#2-the-channel` and exit with the status the replies give. The
//! window and tab commands send a [`WindowQuery`] or a [`WindowCommand`] the same way. With
//! nothing listening, an open, `new-window` and `new-tab` start Wolf through the platform's
//! [`launcher`], when there is one, and retry; a `list-` or `get-` command never launches it, and
//! answers as core's [`answer_query`] does over no window, and a `close-` or `focus-` command
//! fails. The session commands are `wolf`'s own, answered from the sessions' servers and saved
//! state with no application, and a file opened with a `WOLF_SESSION_ID` whose server answers
//! goes to that server ([`sessions`]). A command line with `--host` goes through [`host`].
//! Each request carries the `XDG_ACTIVATION_TOKEN` the command was started with
//! (`specs/cli-and-file-open.md#2-the-channel`).
//!
//! JSON output is one object on stdout and nothing on stderr. Text output prints help on stdout
//! and every message on stderr.
//!
//! The parser, the help and the reserved words all read one table of flags ([`FLAGS`]) and one
//! of commands ([`COMMANDS`]), so a command or a flag is added there alone.
//!
//! `wolf internal-server` runs a session's server ([`server`]), and `wolf internal-broker` and
//! `wolf internal-attach` the remote ends of a channel from another machine ([`remote`]), each
//! outside the grammar and its help.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

mod host;
mod remote;
mod runtime;
mod server;
mod sessions;
#[cfg(target_os = "macos")]
mod versions;

use serde::Serialize;
use wolf_core::session::remote::{ATTACH_COMMAND, BROKER_COMMAND};
use wolf_core::{
    answer_query, state_dir, ErrorCode, OpenChannelError, OpenClient, OpenReply, OpenRequest,
    OpenTarget, SessionId, TabId, WindowCommand, WindowId, WindowQuery, WOLF_SESSION_ID_ENV,
};

/// How long the command waits for Wolf to take the request.
const REPLY_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a window or tab command waits, once taken, for the front-end to carry it out; a cold
/// launch's restore comes first.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a launched Wolf has to start listening.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(30);

/// The first form's usage line, which packaging tests match on a refused first-form command line.
const USAGE: &str = "usage: wolf [--wait] [PATH]";

/// The variable that moves the state directory, and with it the socket.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const STATE_DIR_ENV: &str = "WOLF_STATE_DIR";

/// The variable a launcher hands a program its activation token in, which every request passes
/// on (`specs/cli-and-file-open.md#2-the-channel`).
const ACTIVATION_TOKEN_ENV: &str = "XDG_ACTIVATION_TOKEN";

/// The app the Linux launcher starts, a sibling of this executable in the package's `bin/`.
#[cfg(target_os = "linux")]
const GNOME_BIN: &str = "wolf-gnome";

/// The bundle identifier Launch Services starts Wolf by.
// crates/wolf-macos/Info.plist's CFBundleIdentifier is the same string.
#[cfg(target_os = "macos")]
const BUNDLE_ID: &str = "org.wolf.WolfMacOS";

/// The platform's way to start Wolf when nothing listens, `None` where there is none.
///
/// On macOS it launches `Wolf.app` through Launch Services. A launched app inherits no
/// environment, so it listens in the default state directory only: under a non-empty
/// `WOLF_STATE_DIR` there is no launcher.
///
/// On Linux it starts the `wolf-gnome` beside this executable, and with none there is no
/// launcher. The app inherits the environment, so it listens where the command connects,
/// whatever `WOLF_STATE_DIR` says. Other platforms have none.
#[cfg(target_os = "macos")]
fn launcher() -> Option<fn() -> io::Result<()>> {
    let overridden = std::env::var_os(STATE_DIR_ENV).is_some_and(|dir| !dir.is_empty());
    if overridden {
        return None;
    }
    Some(launch_app)
}

/// See the macOS [`launcher`].
#[cfg(target_os = "linux")]
fn launcher() -> Option<fn() -> io::Result<()>> {
    gnome_beside().map(|_| launch_gnome as fn() -> io::Result<()>)
}

/// See the macOS [`launcher`].
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn launcher() -> Option<fn() -> io::Result<()>> {
    None
}

/// The `wolf-gnome` beside this executable, when that file exists.
#[cfg(target_os = "linux")]
fn gnome_beside() -> Option<std::path::PathBuf> {
    let gnome = std::env::current_exe().ok()?.with_file_name(GNOME_BIN);
    gnome.is_file().then_some(gnome)
}

/// Starts the `wolf-gnome` beside this executable and leaves it running; an `Err` when it
/// cannot be started.
///
/// It starts in `/`, so its restore adds no window for the command's directory and a cold launch
/// restores the session alone; the request carries its own absolute path. Hence a non-empty
/// `WOLF_STATE_DIR` is made absolute against the command's working directory. It belongs to no
/// session, so it gets no `WOLF_SESSION_ID`. Its stdout and stderr are nulled when they are a
/// terminal or a pipe, and inherited otherwise, for the journal or a log ([`hands_over`]). It
/// inherits `XDG_ACTIVATION_TOKEN`, which GDK takes for its first window. Its own process group
/// keeps a hangup from reaching it.
#[cfg(target_os = "linux")]
fn launch_gnome() -> io::Result<()> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    let gnome = gnome_beside()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no wolf-gnome beside wolf"))?;
    let mut command = Command::new(&gnome);
    command
        .current_dir("/")
        .env_remove(WOLF_SESSION_ID_ENV)
        .stdin(Stdio::null())
        .process_group(0);
    if let Some(dir) = std::env::var_os(STATE_DIR_ENV).filter(|dir| !dir.is_empty()) {
        command.env(STATE_DIR_ENV, std::path::absolute(dir)?);
    }
    if !hands_over(&io::stdout()) {
        command.stdout(Stdio::null());
    }
    if !hands_over(&io::stderr()) {
        command.stderr(Stdio::null());
    }
    command.spawn().map(drop)
}

/// Whether the app [`launch_gnome`] starts is handed `stream`: not when it is a terminal, which
/// can close under the app, or a pipe, whose reader waits until every writer has closed it, nor
/// when its kind cannot be read.
#[cfg(target_os = "linux")]
fn hands_over(stream: &impl std::os::fd::AsFd) -> bool {
    use std::os::unix::fs::FileTypeExt;

    let Ok(fd) = stream.as_fd().try_clone_to_owned() else {
        return false;
    };
    std::fs::File::from(fd).metadata().is_ok_and(|meta| {
        let kind = meta.file_type();
        !kind.is_char_device() && !kind.is_fifo()
    })
}

/// Runs `open -b` on Wolf's bundle identifier; an `Err` when `open` fails or exits non-zero.
#[cfg(target_os = "macos")]
fn launch_app() -> io::Result<()> {
    let status = std::process::Command::new("/usr/bin/open")
        .args(["-b", BUNDLE_ID])
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("open -b {BUNDLE_ID} {status}")))
    }
}

/// What a flag's value is.
#[derive(Clone, Copy)]
enum Value {
    /// None: the flag is a switch.
    Switch,
    /// A non-empty path, written in help as the placeholder given.
    Path(&'static str),
    /// A full ID, which the function given accepts.
    Id(fn(&str) -> bool),
    /// `json` or `text`.
    Output,
    /// A non-empty machine name.
    Machine,
}

impl Value {
    /// How help writes the value, empty for a switch.
    fn placeholder(self) -> &'static str {
        match self {
            Value::Switch => "",
            Value::Path(name) => name,
            Value::Id(_) => "ID",
            Value::Output => "json|text",
            Value::Machine => "MACHINE",
        }
    }
}

/// A flag of `specs/wolf-command.md#1-grammar`.
struct Flag {
    long: &'static str,
    letter: char,
    value: Value,
    /// Whether every command and the first form take it.
    global: bool,
    help: &'static str,
}

const HELP: Flag = Flag {
    long: "help",
    letter: 'h',
    value: Value::Switch,
    global: true,
    help: "Print help: a command's after the command, else this",
};

const OUTPUT: Flag = Flag {
    long: "output",
    letter: 'o',
    value: Value::Output,
    global: true,
    help: "Print text, or one JSON object (text when absent)",
};

const HOST: Flag = Flag {
    long: "host",
    letter: 'H',
    value: Value::Machine,
    global: true,
    help: "The machine a session or a path is on, by the name given to ssh",
};

const WAIT: Flag = Flag {
    long: "wait",
    letter: 'w',
    value: Value::Switch,
    global: false,
    help: "Wait until the file's buffer closes",
};

const FILE: Flag = Flag {
    long: "file",
    letter: 'f',
    value: Value::Path("PATH"),
    global: false,
    help: "The file or directory to open",
};

const DIR: Flag = Flag {
    long: "dir",
    letter: 'd',
    value: Value::Path("DIR"),
    global: false,
    help: "The directory whose session to attach to",
};

const SESSION: Flag = Flag {
    long: "session",
    letter: 's',
    value: Value::Id(|text| SessionId::parse(text).is_some()),
    global: false,
    help: "The session's ID",
};

const WINDOW: Flag = Flag {
    long: "window",
    letter: 'W',
    value: Value::Id(|text| WindowId::parse(text).is_some()),
    global: false,
    help: "The window's ID",
};

const TAB: Flag = Flag {
    long: "tab",
    letter: 't',
    value: Value::Id(|text| TabId::parse(text).is_some()),
    global: false,
    help: "The tab's ID",
};

const FORCE: Flag = Flag {
    long: "force",
    letter: 'F',
    value: Value::Switch,
    global: false,
    help: "Delete despite unsaved files, running programs and attached tabs",
};

const NO_FOCUS_WINDOW: Flag = Flag {
    long: "no-focus-window",
    letter: 'n',
    value: Value::Switch,
    global: false,
    help: "Select the tab without focusing its window",
};

/// Every flag, in the order help lists the global ones.
const FLAGS: &[&Flag] = &[
    &HELP,
    &OUTPUT,
    &HOST,
    &WAIT,
    &FILE,
    &DIR,
    &SESSION,
    &WINDOW,
    &TAB,
    &FORCE,
    &NO_FOCUS_WINDOW,
];

/// Whether a command needs a flag.
#[derive(Clone, Copy)]
enum Need {
    Optional,
    Required,
    /// Required, but taken from the variable given when that holds a valid value.
    OrEnv(&'static str),
}

/// A flag a command or the first form takes, beside the global ones.
struct Use {
    flag: &'static Flag,
    need: Need,
}

const fn optional(flag: &'static Flag) -> Use {
    Use {
        flag,
        need: Need::Optional,
    }
}

const fn required(flag: &'static Flag) -> Use {
    Use {
        flag,
        need: Need::Required,
    }
}

/// What a command does once its command line is checked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    /// A session command: answered by `wolf` itself, with no application.
    Session,
    /// Opens `--file` as the first form opens its path.
    Open,
    /// A `list-` or `get-` command: answered by Wolf's listener, never launching it.
    Query,
    /// `new-window` or `new-tab`: carried out by a front-end, launching Wolf.
    Create,
    /// A `close-` or `focus-` command: carried out by a front-end, never launching it.
    Change,
}

/// A command of `specs/wolf-command.md#3-commands`.
struct Command {
    name: &'static str,
    summary: &'static str,
    uses: &'static [Use],
    /// Flags of which at most one may be given.
    exclusive: &'static [&'static Flag],
    action: Action,
}

/// The flags the first form takes beside the global ones.
const FIRST_FORM: &[Use] = &[optional(&WAIT)];

/// The `--session` a command requires, defaulting to `WOLF_SESSION_ID`.
const SESSION_OR_ENV: Use = Use {
    flag: &SESSION,
    need: Need::OrEnv(WOLF_SESSION_ID_ENV),
};

/// Every command, in the order help lists them.
const COMMANDS: &[Command] = &[
    Command {
        name: "list-sessions",
        summary: "List the machine's sessions, running or saved",
        uses: &[],
        exclusive: &[],
        action: Action::Session,
    },
    Command {
        name: "new-session",
        summary: "Start a session with no window or tab",
        uses: &[required(&DIR)],
        exclusive: &[],
        action: Action::Session,
    },
    Command {
        name: "get-session",
        summary: "Describe a session",
        uses: &[SESSION_OR_ENV],
        exclusive: &[],
        action: Action::Session,
    },
    Command {
        name: "delete-session",
        summary: "End a session",
        uses: &[SESSION_OR_ENV, optional(&FORCE)],
        exclusive: &[],
        action: Action::Session,
    },
    Command {
        name: "list-windows",
        summary: "List every window, frontmost first",
        uses: &[],
        exclusive: &[],
        action: Action::Query,
    },
    Command {
        name: "get-window",
        summary: "Describe a window and its tabs",
        uses: &[required(&WINDOW)],
        exclusive: &[],
        action: Action::Query,
    },
    Command {
        name: "new-window",
        summary: "Open a window with one tab, empty or attached",
        uses: &[optional(&SESSION), optional(&DIR)],
        exclusive: &[&SESSION, &DIR],
        action: Action::Create,
    },
    Command {
        name: "close-window",
        summary: "Close a window",
        uses: &[required(&WINDOW)],
        exclusive: &[],
        action: Action::Change,
    },
    Command {
        name: "focus-window",
        summary: "Raise a window and make it active",
        uses: &[required(&WINDOW)],
        exclusive: &[],
        action: Action::Change,
    },
    Command {
        name: "list-tabs",
        summary: "List every tab, or one window's",
        uses: &[optional(&WINDOW)],
        exclusive: &[],
        action: Action::Query,
    },
    Command {
        name: "get-tab",
        summary: "Describe a tab",
        uses: &[required(&TAB)],
        exclusive: &[],
        action: Action::Query,
    },
    Command {
        name: "new-tab",
        summary: "Open a tab in a window, empty or attached",
        uses: &[optional(&WINDOW), optional(&SESSION), optional(&DIR)],
        exclusive: &[&SESSION, &DIR],
        action: Action::Create,
    },
    Command {
        name: "close-tab",
        summary: "Close a tab",
        uses: &[required(&TAB)],
        exclusive: &[],
        action: Action::Change,
    },
    Command {
        name: "focus-tab",
        summary: "Select a tab and focus its window",
        uses: &[required(&TAB), optional(&NO_FOCUS_WINDOW)],
        exclusive: &[],
        action: Action::Change,
    },
    Command {
        name: "open-file",
        summary: "Open a file or directory, as wolf PATH does",
        uses: &[required(&FILE), optional(&WAIT)],
        exclusive: &[],
        action: Action::Open,
    },
];

/// The verbs of the reserved words.
const VERBS: &[&str] = &["get", "list", "new", "delete", "open", "close", "focus"];

/// The nouns of the reserved words, each also reserved with an `s`.
const NOUNS: &[&str] = &["session", "window", "tab", "file"];

/// Whether `word` is a verb joined to a noun, singular or plural.
fn is_reserved(word: &str) -> bool {
    let Some((verb, noun)) = word.split_once('-') else {
        return false;
    };
    VERBS.contains(&verb)
        && (NOUNS.contains(&noun) || noun.strip_suffix('s').is_some_and(|n| NOUNS.contains(&n)))
}

/// The command line as scanned: what it asks for, and the first rule it breaks.
#[derive(Default)]
struct Parsed {
    command: Option<&'static Command>,
    help: bool,
    json: bool,
    /// Each flag given, by its long name; a switch's value is empty.
    values: BTreeMap<&'static str, OsString>,
    /// The first form's path.
    path: Option<OsString>,
    error: Option<String>,
}

impl Parsed {
    /// Records `message` unless an earlier error is recorded.
    fn fail(&mut self, message: String) {
        self.error.get_or_insert(message);
    }

    /// The flags this command line's form takes beside the global ones.
    fn uses(&self) -> &'static [Use] {
        self.command.map_or(FIRST_FORM, |command| command.uses)
    }

    fn has(&self, flag: &Flag) -> bool {
        self.values.contains_key(flag.long)
    }
}

/// Scans every argument, recording the first error and going on, so that `help` and `--output`
/// count wherever they stand.
fn parse(args: &[OsString]) -> Parsed {
    let mut parsed = Parsed {
        command: args
            .first()
            .and_then(|arg| arg.to_str())
            .and_then(|name| COMMANDS.iter().find(|command| command.name == name)),
        ..Parsed::default()
    };
    let mut rest = args[usize::from(parsed.command.is_some())..].iter();
    let mut paths_only = false;
    while let Some(arg) = rest.next() {
        if paths_only {
            take_path(&mut parsed, arg);
        } else if arg == "--" {
            match parsed.command {
                Some(command) => parsed.fail(format!("{} takes no --", command.name)),
                None => paths_only = true,
            }
        } else if arg == "help" {
            parsed.help = true;
        } else if arg == "-" {
            parsed.fail("a lone - is neither a flag nor a path; write ./- for a file".to_owned());
        } else if arg.as_encoded_bytes().starts_with(b"-") {
            take_flag(&mut parsed, arg, &mut rest);
        } else if let Some(command) = parsed.command {
            parsed.fail(format!(
                "{} takes no bare argument such as {}; every parameter is a flag",
                command.name,
                arg.to_string_lossy()
            ));
        } else if arg.to_str().is_some_and(is_reserved) {
            parsed.fail(format!(
                "{} is a reserved word, not a command or a path; write ./{0} to open a file \
                 of that name",
                arg.to_string_lossy()
            ));
        } else {
            take_path(&mut parsed, arg);
        }
    }
    parsed
}

/// Takes `arg` as the first form's path.
fn take_path(parsed: &mut Parsed, arg: &OsString) {
    if arg.is_empty() {
        parsed.fail("the path is empty".to_owned());
    } else if parsed.path.is_some() {
        parsed.fail("only one path can be opened".to_owned());
    } else {
        parsed.path = Some(arg.clone());
    }
}

/// Takes the flag `arg`, and its value from `=VALUE` or from `rest`.
fn take_flag<'a>(
    parsed: &mut Parsed,
    arg: &OsString,
    rest: &mut impl Iterator<Item = &'a OsString>,
) {
    let text = arg.to_string_lossy();
    let (flag, inline) = if let Some(long) = text.strip_prefix("--") {
        let (name, inline) = match long.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (long, None),
        };
        (FLAGS.iter().find(|flag| flag.long == name), inline)
    } else {
        let mut letters = text[1..].chars();
        let (Some(letter), None) = (letters.next(), letters.next()) else {
            parsed.fail(format!(
                "{text}: a short flag is one letter, and its value is the next argument"
            ));
            return;
        };
        (FLAGS.iter().find(|flag| flag.letter == letter), None)
    };
    let Some(flag) = flag.copied() else {
        parsed.fail(format!("unknown flag {text}"));
        return;
    };
    let value = match (flag.value, inline) {
        (Value::Switch, Some(_)) => {
            parsed.fail(format!("--{} takes no value", flag.long));
            return;
        }
        (Value::Switch, None) => OsString::new(),
        (_, Some(value)) => OsString::from(value),
        (_, None) => match rest.next() {
            Some(value) => value.clone(),
            None => {
                parsed.fail(format!("--{} needs a value", flag.long));
                return;
            }
        },
    };
    if !flag.global && !parsed.uses().iter().any(|u| u.flag.long == flag.long) {
        let form = parsed
            .command
            .map_or("wolf without a command", |command| command.name);
        parsed.fail(format!("{form} takes no --{}", flag.long));
        return;
    }
    if flag.long == HELP.long {
        parsed.help = true;
        return;
    }
    if parsed.has(flag) {
        parsed.fail(format!("--{} is given twice", flag.long));
        return;
    }
    if let Err(message) = check_value(parsed, flag, &value) {
        parsed.fail(message);
        return;
    }
    parsed.values.insert(flag.long, value);
}

/// Checks `value` against `flag`'s kind, and sets the output from `--output`.
fn check_value(parsed: &mut Parsed, flag: &Flag, value: &OsString) -> Result<(), String> {
    match flag.value {
        Value::Switch => Ok(()),
        Value::Path(_) | Value::Machine if value.is_empty() => {
            Err(format!("--{} needs a non-empty value", flag.long))
        }
        Value::Path(_) => Ok(()),
        Value::Machine if value.to_str().is_none() => {
            Err(format!("--{} takes a UTF-8 machine name", flag.long))
        }
        Value::Machine => Ok(()),
        Value::Id(valid) => match value.to_str() {
            Some(text) if valid(text) => Ok(()),
            _ => Err(format!(
                "--{} takes a full ID in the 8-4-4-4-12 form, not {}",
                flag.long,
                value.to_string_lossy()
            )),
        },
        Value::Output if value == "json" => {
            parsed.json = true;
            Ok(())
        }
        Value::Output if value == "text" => Ok(()),
        Value::Output => Err(format!(
            "--output takes json or text, not {}",
            value.to_string_lossy()
        )),
    }
}

/// What a run that succeeds prints.
enum Answer {
    Help(String),
    /// An open taken, by the session's server it names or else by the application.
    Opened(Option<SessionId>),
    /// A `list-` or `get-` command's reply.
    Queried(OpenReply),
    /// What the named `new-`, `close-` or `focus-` command acted on.
    Done {
        name: &'static str,
        session: Option<SessionId>,
        window: Option<WindowId>,
        tab: Option<TabId>,
    },
    /// `list-sessions` or `get-session`: its JSON object and its text lines.
    Session {
        json: serde_json::Value,
        lines: Vec<String>,
    },
    /// The session `new-session` started.
    NewSession(SessionId),
    /// The session `delete-session` ended or deleted.
    Deleted(SessionId),
}

/// A failed run: its code and message, and the keys a refused `delete-session` adds to its JSON
/// `error`.
struct Failure {
    code: ErrorCode,
    message: String,
    extra: serde_json::Map<String, serde_json::Value>,
}

impl Failure {
    fn new(code: ErrorCode, message: String) -> Failure {
        Failure {
            code,
            message,
            extra: serde_json::Map::new(),
        }
    }
}

impl From<(ErrorCode, String)> for Failure {
    fn from((code, message): (ErrorCode, String)) -> Self {
        Failure::new(code, message)
    }
}

/// A session command, as its flags give it.
enum SessionRequest {
    List,
    New(PathBuf),
    Get(SessionId),
    Delete { session: SessionId, force: bool },
}

/// What a checked command line asks of Wolf.
enum Request {
    Open(OpenRequest),
    Query(WindowQuery),
    /// A command, with its action.
    Command(Action, WindowCommand),
    /// A session command, which `wolf` answers itself.
    Session(SessionRequest),
}

/// The JSON object of a success of `open-file` or the first form.
#[derive(Serialize)]
struct Opened {
    session: Option<SessionId>,
    window: Option<WindowId>,
    tab: Option<TabId>,
}

/// Answers `parsed`: help, a usage error, or the request's outcome.
fn answer(parsed: &Parsed) -> Result<Answer, Failure> {
    if parsed.help {
        return Ok(Answer::Help(match parsed.command {
            Some(command) => command_help(command),
            None => general_help(),
        }));
    }
    let usage = |message: String| Failure::new(ErrorCode::Usage, message);
    if let Some(message) = &parsed.error {
        return Err(usage(message.clone()));
    }
    let machine = parsed.values.get(HOST.long);
    if let Some(machine) = machine.and_then(|value| value.to_str()) {
        let request = host::check(parsed).map_err(usage)?;
        return host::answer(&wolf_state()?, machine, request);
    }
    let request = check(parsed).map_err(usage)?;
    let state = wolf_state()?;
    match request {
        Request::Open(request) => {
            if let Some(opened) = sessions::open(&state, &request)? {
                return Ok(opened);
            }
            let mut client = connect(&state, Action::Open)
                .map_err(|e| (ErrorCode::Unreachable, e.to_string()))?;
            converse(&mut client, &request)?;
            Ok(Answer::Opened(None))
        }
        Request::Query(query) => ask(&state, query)
            .map(Answer::Queried)
            .map_err(Failure::from),
        Request::Command(action, command) => {
            if let Some(session) = command.session() {
                sessions::check_attach(&state, session)?;
            }
            let name = command.name();
            let (session, window, tab) = carry_out(&state, action, &command)?;
            Ok(Answer::Done {
                name,
                session,
                window,
                tab,
            })
        }
        Request::Session(SessionRequest::List) => Ok(sessions::list(&state)),
        Request::Session(SessionRequest::New(dir)) => sessions::new_session(&dir),
        Request::Session(SessionRequest::Get(session)) => sessions::get(&state, session),
        Request::Session(SessionRequest::Delete { session, force }) => {
            sessions::delete(&state, session, force)
        }
    }
}

/// Wolf's state directory, which holds the channel's socket and the sessions'.
fn wolf_state() -> Result<PathBuf, Failure> {
    state_dir().ok_or_else(|| {
        let message = "cannot find Wolf's state directory".to_owned();
        Failure::new(ErrorCode::Unreachable, message)
    })
}

/// Checks the rules of a command or the first form beyond the grammar, and returns what it
/// sends.
fn check(parsed: &Parsed) -> Result<Request, String> {
    let wait = parsed.has(&WAIT);
    let Some(command) = parsed.command else {
        if wait && parsed.path.is_none() {
            return Err("--wait needs a file".to_owned());
        }
        let path = parsed.path.clone();
        return build_request(Invocation { wait, path }).map(Request::Open);
    };
    check_flags(command, parsed)?;
    match command.action {
        Action::Session => session_request(command, parsed).map(Request::Session),
        Action::Open => {
            let path = parsed.values.get(FILE.long).cloned();
            build_request(Invocation { wait, path }).map(Request::Open)
        }
        Action::Query | Action::Change | Action::Create => window_request(command, parsed),
    }
}

/// Checks that `parsed` gives `command` each flag it requires and at most one of its exclusive
/// ones. With `--host`, `--session` is left to [`required_session`], since `WOLF_SESSION_ID`
/// names a session of this machine.
fn check_flags(command: &Command, parsed: &Parsed) -> Result<(), String> {
    for used in command.uses {
        let given = parsed.has(used.flag);
        let long = used.flag.long;
        match used.need {
            Need::Optional => {}
            Need::Required if !given => return Err(format!("{} needs --{long}", command.name)),
            Need::Required => {}
            Need::OrEnv(_) if parsed.has(&HOST) => {}
            Need::OrEnv(env) => {
                let valid = match used.flag.value {
                    Value::Id(valid) => std::env::var(env).is_ok_and(|text| valid(&text)),
                    _ => std::env::var_os(env).is_some_and(|value| !value.is_empty()),
                };
                if !given && !valid {
                    return Err(format!(
                        "{} needs --{long}, or {env} set to a valid one",
                        command.name
                    ));
                }
            }
        }
    }
    let exclusive: Vec<String> = command
        .exclusive
        .iter()
        .map(|flag| format!("--{}", flag.long))
        .collect();
    if command.exclusive.iter().filter(|f| parsed.has(f)).count() > 1 {
        return Err(format!(
            "{} takes at most one of {}",
            command.name,
            exclusive.join(" and ")
        ));
    }
    Ok(())
}

/// The session command `command` asks for, built from its flags.
fn session_request(command: &Command, parsed: &Parsed) -> Result<SessionRequest, String> {
    Ok(match command.name {
        "list-sessions" => SessionRequest::List,
        "new-session" => match dir_flag(parsed)? {
            Some(dir) => SessionRequest::New(dir),
            None => return Err(format!("{} needs --{}", command.name, DIR.long)),
        },
        "get-session" => SessionRequest::Get(required_session(command, parsed)?),
        "delete-session" => SessionRequest::Delete {
            session: required_session(command, parsed)?,
            force: parsed.has(&FORCE),
        },
        other => return Err(format!("{other} is not a session command")),
    })
}

/// The session `--session` names, else `WOLF_SESSION_ID`'s, for a command that requires one.
/// With `--host` the variable is not read: it names a session of this machine.
fn required_session(command: &Command, parsed: &Parsed) -> Result<SessionId, String> {
    let given = parsed.values.get(SESSION.long);
    let given = given.and_then(|value| value.to_str()).map(str::to_owned);
    let inherited = std::env::var(WOLF_SESSION_ID_ENV).ok();
    let inherited = inherited.filter(|_| !parsed.has(&HOST));
    let name = command.name;
    let long = SESSION.long;
    given
        .or(inherited)
        .and_then(|text| SessionId::parse(&text))
        .ok_or_else(|| {
            if parsed.has(&HOST) {
                format!("{name} with --host needs --{long}")
            } else {
                format!("{name} needs --{long}, or {WOLF_SESSION_ID_ENV} set to a valid one")
            }
        })
}

/// `--dir`, when given, made absolute against the working directory. It must name a directory
/// and be UTF-8.
fn dir_flag(parsed: &Parsed) -> Result<Option<PathBuf>, String> {
    let Some(value) = parsed.values.get(DIR.long) else {
        return Ok(None);
    };
    let dir = std::path::absolute(Path::new(value))
        .map_err(|e| format!("cannot resolve {}: {e}", value.to_string_lossy()))?;
    if !dir.is_dir() {
        return Err(format!("{} is not a directory", dir.display()));
    }
    if dir.to_str().is_none() {
        return Err(format!("{} is not a UTF-8 path", dir.display()));
    }
    Ok(Some(dir))
}

/// The query or command a window or tab command sends, built from its flags.
fn window_request(command: &Command, parsed: &Parsed) -> Result<Request, String> {
    let id = |flag: &Flag| {
        parsed
            .values
            .get(flag.long)
            .and_then(|value| value.to_str())
    };
    let window = id(&WINDOW).and_then(WindowId::parse);
    let tab = id(&TAB).and_then(TabId::parse);
    let needs = |flag: &Flag| format!("{} needs --{}", command.name, flag.long);
    let window_needed = || window.ok_or_else(|| needs(&WINDOW));
    let tab_needed = || tab.ok_or_else(|| needs(&TAB));
    Ok(match command.name {
        "list-windows" => Request::Query(WindowQuery::ListWindows),
        "get-window" => Request::Query(WindowQuery::GetWindow {
            window: window_needed()?,
        }),
        "list-tabs" => Request::Query(WindowQuery::ListTabs { window }),
        "get-tab" => Request::Query(WindowQuery::GetTab { tab: tab_needed()? }),
        "new-window" => Request::Command(
            command.action,
            WindowCommand::NewWindow {
                session: id(&SESSION).and_then(SessionId::parse),
                dir: dir_flag(parsed)?,
                machine: None,
            },
        ),
        "new-tab" => Request::Command(
            command.action,
            WindowCommand::NewTab {
                window,
                session: id(&SESSION).and_then(SessionId::parse),
                dir: dir_flag(parsed)?,
                machine: None,
            },
        ),
        "close-window" => Request::Command(
            command.action,
            WindowCommand::CloseWindow {
                window: window_needed()?,
            },
        ),
        "close-tab" => Request::Command(
            command.action,
            WindowCommand::CloseTab { tab: tab_needed()? },
        ),
        "focus-window" => Request::Command(
            command.action,
            WindowCommand::FocusWindow {
                window: window_needed()?,
            },
        ),
        "focus-tab" => Request::Command(
            command.action,
            WindowCommand::FocusTab {
                tab: tab_needed()?,
                focus_window: !parsed.has(&NO_FOCUS_WINDOW),
            },
        ),
        other => return Err(format!("{other} sends nothing to Wolf")),
    })
}

/// What a command line that opens asks for.
struct Invocation {
    wait: bool,
    path: Option<OsString>,
}

/// The request `invocation` makes, its path made absolute against the working directory.
fn build_request(invocation: Invocation) -> Result<OpenRequest, String> {
    let path = match invocation.path {
        Some(path) => {
            let path = std::path::absolute(Path::new(&path))
                .map_err(|e| format!("cannot resolve {}: {e}", path.to_string_lossy()))?;
            if path.to_str().is_none() {
                return Err(format!("{} is not a UTF-8 path", path.display()));
            }
            Some(path)
        }
        None => None,
    };
    if invocation.wait {
        if let OpenTarget::Directory(dir) = OpenTarget::of(path.as_deref()) {
            return Err(format!(
                "--wait needs a file, and {} is a directory",
                dir.display()
            ));
        }
    }
    let session_id = std::env::var(WOLF_SESSION_ID_ENV)
        .ok()
        .and_then(|value| SessionId::parse(&value));
    Ok(OpenRequest {
        path,
        wait: invocation.wait,
        session_id,
        ..OpenRequest::default()
    })
}

/// Whether a command whose action is `action` launches Wolf when nothing listens.
fn launches(action: Action) -> bool {
    matches!(action, Action::Open | Action::Create)
}

/// Connects to Wolf, launching it through [`launcher`] only for a command that launches it.
fn connect(state: &Path, action: Action) -> Result<OpenClient, OpenChannelError> {
    let mut client = match launcher().filter(|_| launches(action)) {
        Some(launch) => OpenClient::connect_or_launch(state, launch, LAUNCH_TIMEOUT),
        None => OpenClient::connect(state),
    }?;
    let token = std::env::var(ACTIVATION_TOKEN_ENV).ok();
    client.set_activation_token(token.filter(|token| !token.is_empty()));
    Ok(client)
}

/// The reply Wolf gives `query`, or with nothing listening the one core gives over no window.
fn query_reply(state: &Path, query: WindowQuery) -> Result<OpenReply, (ErrorCode, String)> {
    let unreachable = |message: String| (ErrorCode::Unreachable, message);
    let mut client = match connect(state, Action::Query) {
        Ok(client) => client,
        Err(OpenChannelError::NotListening(_)) => return Ok(answer_query(&[], query)),
        Err(e) => return Err(unreachable(e.to_string())),
    };
    let reply = client
        .set_read_timeout(Some(REPLY_TIMEOUT))
        .and_then(|()| client.send_query(&query))
        .and_then(|()| client.read_reply());
    match reply {
        Ok(Some(reply)) => Ok(reply),
        Ok(None) => Err(unreachable(format!(
            "Wolf closed the connection without answering {}",
            query.name()
        ))),
        Err(e) => Err(unreachable(format!("no answer from Wolf: {e}"))),
    }
}

/// Asks `query`, accepting only the reply that answers it or an error.
fn ask(state: &Path, query: WindowQuery) -> Result<OpenReply, (ErrorCode, String)> {
    let reply = query_reply(state, query)?;
    let answers = matches!(
        (query, &reply),
        (WindowQuery::ListWindows, OpenReply::Windows { .. })
            | (WindowQuery::GetWindow { .. }, OpenReply::Window(_))
            | (WindowQuery::ListTabs { .. }, OpenReply::Tabs { .. })
            | (WindowQuery::GetTab { .. }, OpenReply::Tab { .. })
    );
    match reply {
        OpenReply::Error { code, message } => Err((code, message)),
        reply if answers => Ok(reply),
        reply => Err((
            ErrorCode::Unreachable,
            format!("Wolf replied {reply:?} to {}", query.name()),
        )),
    }
}

/// What a front-end reports a command acted on: the session it attached, its window and its tab.
type Acted = (Option<SessionId>, Option<WindowId>, Option<TabId>);

/// Sends `command`, whose action is `action`, and returns what Wolf's front-end reports it acted
/// on.
fn carry_out(
    state: &Path,
    action: Action,
    command: &WindowCommand,
) -> Result<Acted, (ErrorCode, String)> {
    let unreachable = |message: String| (ErrorCode::Unreachable, message);
    let name = command.name();
    let mut client = connect(state, action).map_err(|e| unreachable(e.to_string()))?;
    let taken = client
        .set_read_timeout(Some(REPLY_TIMEOUT))
        .and_then(|()| client.send_command(command))
        .and_then(|()| client.read_reply());
    match taken {
        Ok(Some(OpenReply::Taken)) => {}
        Ok(Some(OpenReply::Error { code, message })) => return Err((code, message)),
        Ok(Some(reply)) => {
            return Err(unreachable(format!(
                "Wolf replied {reply:?} before taking {name}"
            )))
        }
        Ok(None) => {
            return Err(unreachable(format!(
                "Wolf closed the connection without taking {name}"
            )))
        }
        Err(e) => return Err(unreachable(format!("no answer from Wolf: {e}"))),
    }
    // macOS fails this with EINVAL once Wolf has closed, and the buffered replies still read.
    let _ = client.set_read_timeout(Some(COMMAND_TIMEOUT));
    match client.read_reply() {
        Ok(Some(OpenReply::Done {
            session,
            window,
            tab,
        })) => Ok((session, window, tab)),
        Ok(Some(OpenReply::Error { code, message })) => Err((code, message)),
        Ok(Some(reply)) => Err(unreachable(format!("Wolf replied {reply:?} to {name}"))),
        Ok(None) => Err(unreachable(format!(
            "Wolf closed the connection before carrying out {name}"
        ))),
        Err(e) => Err(unreachable(format!(
            "Wolf did not carry out {name} within {COMMAND_TIMEOUT:?}: {e}"
        ))),
    }
}

/// Sends `request` and reads the replies, to their end for a wait.
fn converse(client: &mut OpenClient, request: &OpenRequest) -> Result<(), (ErrorCode, String)> {
    let unreachable = |message: String| (ErrorCode::Unreachable, message);
    let taken = client
        .set_read_timeout(Some(REPLY_TIMEOUT))
        .and_then(|()| client.send(request))
        .and_then(|()| client.read_reply());
    match taken {
        Ok(Some(OpenReply::Taken)) => {}
        Ok(Some(OpenReply::Error { code, message })) => return Err((code, message)),
        Ok(Some(reply)) => {
            return Err(unreachable(format!(
                "Wolf replied {reply:?} before taking it"
            )))
        }
        Ok(None) => {
            return Err(unreachable(
                "Wolf closed the connection without taking the request".to_owned(),
            ))
        }
        Err(e) => return Err(unreachable(format!("no answer from Wolf: {e}"))),
    }
    if !request.wait {
        return Ok(());
    }
    let wait_failed = |message: String| (ErrorCode::WaitFailed, message);
    // macOS fails this with EINVAL once Wolf has closed, and the buffered replies still read.
    let _ = client.set_read_timeout(None);
    match client.read_reply() {
        Ok(Some(OpenReply::WaitEnded { status: 0 })) => Ok(()),
        Ok(Some(OpenReply::WaitEnded { status })) => Err(wait_failed(format!(
            "the wait ended without the buffer closing, with status {status}"
        ))),
        Ok(Some(OpenReply::Error { code, message })) => Err((code, message)),
        Ok(Some(OpenReply::Taken)) => Err(wait_failed("Wolf took the request twice".to_owned())),
        Ok(Some(reply)) => Err(wait_failed(format!(
            "Wolf replied {reply:?} during the wait"
        ))),
        Ok(None) => Err(wait_failed(
            "Wolf closed the connection during the wait".to_owned(),
        )),
        Err(e) => Err(wait_failed(format!("the wait failed: {e}"))),
    }
}

/// The exit status of a failure with `code`, as
/// `specs/wolf-command.md#5-exit-statuses-and-error-codes` gives it.
fn exit_status(code: ErrorCode) -> u8 {
    match code {
        ErrorCode::WaitFailed | ErrorCode::NotFound | ErrorCode::Refused => 1,
        ErrorCode::Usage
        | ErrorCode::NotImplemented
        | ErrorCode::Unreachable
        | ErrorCode::BadRequest => 2,
    }
}

/// `-x, --long VALUE`, as help writes a flag.
fn flag_name(flag: &Flag) -> String {
    let value = flag.value.placeholder();
    let space = if value.is_empty() { "" } else { " " };
    format!("-{}, --{}{space}{value}", flag.letter, flag.long)
}

/// One help line per flag, its name padded to one column.
fn flag_lines(help: &mut String, flags: &[(&Flag, String)]) {
    let width = flags
        .iter()
        .map(|(flag, _)| flag_name(flag).len())
        .max()
        .unwrap_or(0);
    for (flag, note) in flags {
        let _ = writeln!(help, "  {:width$}  {}{note}", flag_name(flag), flag.help);
    }
}

/// The global flags, each with no note.
fn global_flags() -> impl Iterator<Item = (&'static Flag, String)> {
    FLAGS
        .iter()
        .copied()
        .filter(|flag| flag.global)
        .map(|flag| (flag, String::new()))
}

/// The general help: the forms, every command and the first form's flags.
fn general_help() -> String {
    let mut help = format!(
        "{USAGE}\n       wolf COMMAND [FLAGS]\n       wolf [COMMAND] help\n\n\
         Opens PATH in Wolf, or launches or activates Wolf with no PATH.\n\nCommands:\n"
    );
    let width = COMMANDS.iter().map(|c| c.name.len()).max().unwrap_or(0);
    for command in COMMANDS {
        let _ = writeln!(help, "  {:width$}  {}", command.name, command.summary);
    }
    help.push_str("\nFlags:\n");
    let flags: Vec<_> = global_flags()
        .chain(FIRST_FORM.iter().map(|u| (u.flag, String::new())))
        .collect();
    flag_lines(&mut help, &flags);
    help.push_str("\nRun `wolf COMMAND help` for a command's flags.\n");
    help
}

/// The usage line of `command`.
fn command_usage(command: &Command) -> String {
    let mut line = format!("usage: wolf {}", command.name);
    for used in command.uses {
        let name = format!("--{} {}", used.flag.long, used.flag.value.placeholder());
        let name = name.trim_end();
        match used.need {
            Need::Required => line.push_str(&format!(" {name}")),
            Need::Optional | Need::OrEnv(_) => line.push_str(&format!(" [{name}]")),
        }
    }
    line.push_str(" [FLAGS]");
    line
}

/// A command's help: its usage line, what it does, and its flags and the global ones.
fn command_help(command: &Command) -> String {
    let mut help = format!(
        "{}\n\n{}.\n\nFlags:\n",
        command_usage(command),
        command.summary
    );
    let flags: Vec<_> = command
        .uses
        .iter()
        .map(|used| {
            let note = match used.need {
                Need::Optional => String::new(),
                Need::Required => " (required)".to_owned(),
                Need::OrEnv(env) => format!(" (required; defaults to {env})"),
            };
            (used.flag, note)
        })
        .chain(global_flags())
        .collect();
    flag_lines(&mut help, &flags);
    if let [first, rest @ ..] = command.exclusive {
        let rest: Vec<String> = rest.iter().map(|f| format!("--{}", f.long)).collect();
        let _ = writeln!(
            help,
            "\nAt most one of --{} and {} may be given.",
            first.long,
            rest.join(" and ")
        );
    }
    help
}

/// Prints `value` as two-space indented JSON on stdout.
fn print_json(value: &impl Serialize) {
    if let Ok(text) = serde_json::to_string_pretty(value) {
        let _ = writeln!(io::stdout(), "{text}");
    }
}

/// The JSON object a `list-` or `get-` command prints: its reply's keys but `reply`.
fn query_json(reply: &OpenReply) -> serde_json::Value {
    let mut value = serde_json::to_value(reply).unwrap_or_default();
    if let Some(object) = value.as_object_mut() {
        object.remove("reply");
    }
    value
}

/// The JSON object a `new-`, `close-` or `focus-` command prints, with the keys
/// `specs/wolf-command.md#4-output` gives its command.
fn done_json(name: &str, (session, window, tab): Acted) -> serde_json::Value {
    match name {
        "close-window" | "focus-window" => serde_json::json!({ "window": window }),
        "close-tab" | "focus-tab" => serde_json::json!({ "window": window, "tab": tab }),
        _ => serde_json::json!({ "session": session, "window": window, "tab": tab }),
    }
}

/// The text a `new-` command prints: the new window's ID or the new tab's.
fn done_text(name: &str, window: Option<WindowId>, tab: Option<TabId>) -> Option<String> {
    match name {
        "new-window" => window.map(|id| id.to_string()),
        "new-tab" => tab.map(|id| id.to_string()),
        _ => None,
    }
}

/// One text line of a row: its ID, then each of `marks` that holds.
fn row_line(id: &dyn std::fmt::Display, marks: &[(&str, bool)]) -> String {
    let mut line = id.to_string();
    for (mark, _) in marks.iter().filter(|(_, holds)| *holds) {
        line.push(' ');
        line.push_str(mark);
    }
    line
}

/// The text lines of a `list-` or `get-` command's reply.
fn query_lines(reply: &OpenReply) -> Vec<String> {
    match reply {
        OpenReply::Windows { windows } => windows
            .iter()
            .map(|row| {
                row_line(
                    &row.id,
                    &[("frontmost", row.frontmost), ("focused", row.focused)],
                )
            })
            .collect(),
        OpenReply::Window(open) => {
            let marks = [("frontmost", open.frontmost), ("focused", open.focused)];
            std::iter::once(row_line(&open.id, &marks))
                .chain(
                    open.tabs
                        .iter()
                        .map(|tab| format!("  {}", row_line(&tab.id, &[("active", tab.active)]))),
                )
                .collect()
        }
        OpenReply::Tabs { tabs } => tabs.iter().map(|row| row_line(&row.id, &[])).collect(),
        OpenReply::Tab {
            id,
            session,
            window,
            active,
        } => {
            let mut lines = vec![
                row_line(id, &[("active", *active)]),
                format!("window {window}"),
            ];
            lines.extend(session.map(|session| format!("session {session}")));
            lines
        }
        _ => Vec::new(),
    }
}

/// Prints `outcome` in the output `parsed` asks for, and returns the exit status.
fn print(parsed: &Parsed, outcome: Result<Answer, Failure>) -> u8 {
    match outcome {
        Ok(Answer::Help(help)) => {
            if parsed.json {
                print_json(&serde_json::json!({ "help": help }));
            } else {
                let _ = write!(io::stdout(), "{help}");
            }
            0
        }
        Ok(Answer::Opened(session)) => {
            if parsed.json {
                print_json(&Opened {
                    session,
                    window: None,
                    tab: None,
                });
            }
            0
        }
        Ok(Answer::Queried(reply)) => {
            if parsed.json {
                print_json(&query_json(&reply));
            } else {
                let mut out = io::stdout().lock();
                for line in query_lines(&reply) {
                    let _ = writeln!(out, "{line}");
                }
            }
            0
        }
        Ok(Answer::Done {
            name,
            session,
            window,
            tab,
        }) => {
            if parsed.json {
                print_json(&done_json(name, (session, window, tab)));
            } else if let Some(text) = done_text(name, window, tab) {
                let _ = writeln!(io::stdout(), "{text}");
            }
            0
        }
        Ok(Answer::Session { json, lines }) => {
            if parsed.json {
                print_json(&json);
            } else {
                let mut out = io::stdout().lock();
                for line in lines {
                    let _ = writeln!(out, "{line}");
                }
            }
            0
        }
        Ok(Answer::NewSession(session)) => {
            if parsed.json {
                print_json(&serde_json::json!({ "session": session }));
            } else {
                let _ = writeln!(io::stdout(), "{session}");
            }
            0
        }
        Ok(Answer::Deleted(session)) => {
            if parsed.json {
                print_json(&serde_json::json!({ "session": session }));
            }
            0
        }
        Err(Failure {
            code,
            message,
            mut extra,
        }) => {
            if parsed.json {
                extra.insert("code".to_owned(), serde_json::json!(code));
                extra.insert("message".to_owned(), serde_json::json!(message));
                print_json(&serde_json::json!({ "error": extra }));
            } else if code == ErrorCode::Usage {
                let (usage, help) = match parsed.command {
                    Some(command) => (
                        command_usage(command),
                        format!("wolf {} help", command.name),
                    ),
                    None => (USAGE.to_owned(), "wolf help".to_owned()),
                };
                eprintln!("wolf: {message}\n{usage}\nRun `{help}` for help.");
            } else {
                eprintln!("wolf: {message}");
            }
            exit_status(code)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match args.first().and_then(|first| first.to_str()) {
        Some(server::COMMAND) => return server::main(&args[1..]),
        Some(BROKER_COMMAND) => return remote::broker_main(&args[1..]),
        Some(ATTACH_COMMAND) => return remote::attach_main(&args[1..]),
        _ => {}
    }
    let parsed = parse(&args);
    let outcome = answer(&parsed);
    ExitCode::from(print(&parsed, outcome))
}
