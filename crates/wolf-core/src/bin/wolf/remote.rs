//! `wolf internal-broker` and `wolf internal-attach --session ID`, the remote ends of a client's
//! channels to this machine (`specs/sessions.md#remote`), outside the command line's grammar and
//! its help.
//!
//! Both own their stdout: the ready line, then frames alone. Every diagnostic goes to stderr,
//! which `ssh` carries back to the client.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::process::ExitCode;

use wolf_core::session::remote::{ATTACH_COMMAND, BROKER_COMMAND, READY};
use wolf_core::session::{broker, registry};
use wolf_core::{state_dir, SessionId};

/// The bytes the relay reads from the server at a time.
const PUMP_BUF: usize = 64 * 1024;

/// Runs `wolf internal-broker`, which takes no arguments: [`broker::serve`] on stdin and stdout
/// until stdin ends. A usage error, or no state directory or binary, prints a message on stderr
/// and exits 2 before any ready line.
pub fn broker_main(args: &[OsString]) -> ExitCode {
    if let Some(arg) = args.first() {
        return usage(
            BROKER_COMMAND,
            &format!("unknown argument {arg:?}; it takes none"),
        );
    }
    let Some(state) = state_dir() else {
        return usage(
            BROKER_COMMAND,
            "no state directory: set WOLF_STATE_DIR or HOME",
        );
    };
    let wolf = match std::env::current_exe().and_then(std::fs::canonicalize) {
        Ok(wolf) => wolf,
        Err(e) => {
            return usage(
                BROKER_COMMAND,
                &format!("cannot resolve the wolf binary: {e}"),
            )
        }
    };
    wolf_core::init_tracing();
    let served = broker::serve(
        &mut io::stdin().lock(),
        &mut io::stdout().lock(),
        &state,
        &wolf,
    );
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("wolf {BROKER_COMMAND}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Runs `wolf internal-attach --session ID`: connects to the session's socket, writes the ready
/// line, then relays stdin to the server and the server to stdout until the server closes the
/// connection. With no server on the socket it prints a message on stderr and exits 2 with no
/// ready line.
pub fn attach_main(args: &[OsString]) -> ExitCode {
    let session = match parse_session(args) {
        Ok(session) => session,
        Err(message) => return usage(ATTACH_COMMAND, &message),
    };
    let Some(state) = state_dir() else {
        return usage(
            ATTACH_COMMAND,
            "no state directory: set WOLF_STATE_DIR or HOME",
        );
    };
    let mut from_server = match registry::connect(&state, session) {
        Ok(stream) => stream,
        Err(e) => return usage(ATTACH_COMMAND, &format!("session {session}: {e}")),
    };
    let mut to_server = match from_server.try_clone() {
        Ok(stream) => stream,
        Err(e) => return usage(ATTACH_COMMAND, &e.to_string()),
    };
    let mut stdout = io::stdout().lock();
    if writeln!(stdout, "{READY}")
        .and_then(|()| stdout.flush())
        .is_err()
    {
        return ExitCode::FAILURE;
    }
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut to_server);
        let _ = to_server.shutdown(Shutdown::Write);
    });
    match pump(&mut from_server, &mut stdout) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("wolf {ATTACH_COMMAND}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Parses `--session ID`, the arguments after the command's name.
fn parse_session(args: &[OsString]) -> Result<SessionId, String> {
    let mut session = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.to_str() {
            Some("--session") => {
                let text = rest.next().ok_or("--session takes a value")?;
                let parsed = text.to_str().and_then(SessionId::parse);
                session = Some(parsed.ok_or_else(|| format!("{text:?} is not a session ID"))?);
            }
            _ => {
                return Err(format!(
                    "unknown argument {arg:?}; usage: wolf {ATTACH_COMMAND} --session ID"
                ))
            }
        }
    }
    session.ok_or_else(|| "--session is required".to_owned())
}

/// Copies `from` to `to` until `from` ends, flushing after each read so no frame waits in a
/// buffer.
fn pump(from: &mut impl Read, to: &mut impl Write) -> io::Result<()> {
    let mut buf = vec![0u8; PUMP_BUF];
    loop {
        let n = match from.read(&mut buf) {
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if n == 0 {
            return Ok(());
        }
        to.write_all(&buf[..n])?;
        to.flush()?;
    }
}

/// Prints `wolf <command>: <message>` on stderr and answers exit status 2.
fn usage(command: &str, message: &str) -> ExitCode {
    eprintln!("wolf {command}: {message}");
    ExitCode::from(2)
}
