//! A person's timed run against a real machine, for the checks no worker can make (spike 6 and a
//! run each way between two machines): `remote_probe MACHINE DIR [WOLF]`.
//!
//! ```text
//! cargo run -p wolf-core --example remote_probe -- MACHINE DIR      # Linux, in the flake devShell
//! bazel run //crates/wolf-core:remote_probe -- MACHINE DIR          # macOS
//! ```
//!
//! It prints each step's elapsed milliseconds on stdout: `connect` (the first channel), `list`,
//! `check_dir DIR`, `open_dir`, `attach` (a second channel on the same connection) and `client`,
//! then detaches. It ends the session, never forced, only when `open_dir` started it, and prints
//! a refusal. `WOLF` defaults to the machine's `remote-wolf` in `wolf-config.yaml`. The control
//! socket is under the state directory, so a second run within `ControlPersist` reuses the first
//! run's connection. Any error prints on stderr and exits `1`.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use wolf_core::session::remote::Remote;
use wolf_core::{load_or_create, preferences_dir, state_dir, ClientOptions, SessionClient, WakeFn};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("remote_probe: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Runs the steps, printing each one's time.
fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (machine, dir) = match args.as_slice() {
        [machine, dir] | [machine, dir, _] => (machine.as_str(), dir.as_str()),
        _ => return Err("usage: remote_probe MACHINE DIR [WOLF]".to_owned()),
    };
    let wolf = match args.get(2) {
        Some(wolf) => Some(wolf.clone()),
        None => preferences_dir()
            .map(|prefs| load_or_create(&prefs))
            .and_then(|config| config.remote_wolf_for(machine).map(str::to_owned)),
    };
    let state = state_dir().ok_or("no state directory: set WOLF_STATE_DIR or HOME")?;

    let started = Instant::now();
    let remote = Remote::connect(&state, machine, wolf.as_deref()).map_err(|e| e.to_string())?;
    step("connect", started);

    let started = Instant::now();
    let listed = remote.list().map_err(|e| e.to_string())?;
    step(&format!("list ({} sessions)", listed.len()), started);

    let started = Instant::now();
    let checked = remote.check_dir(dir).map_err(|e| e.to_string())?;
    step(&format!("check_dir {dir} ({checked:?})"), started);

    let started = Instant::now();
    let opened = remote.open_dir(dir).map_err(|e| e.to_string())?;
    step(
        &format!("open_dir ({}, fresh {})", opened.session, opened.fresh),
        started,
    );

    let started = Instant::now();
    let stream = remote.attach(opened.session).map_err(|e| e.to_string())?;
    step("attach", started);

    let started = Instant::now();
    let wake: WakeFn = Arc::new(|| {});
    let client = SessionClient::connect(stream, wake, ClientOptions::default())
        .map_err(|e| e.to_string())?;
    step("client", started);
    client.detach();

    if opened.fresh {
        let reply = remote
            .end(opened.session, false)
            .map_err(|e| e.to_string())?;
        if !reply.ended {
            println!("end refused: {reply:?}");
        }
    }
    Ok(())
}

/// Prints `name` and the milliseconds since `started`.
fn step(name: &str, started: Instant) {
    println!("{name}: {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
}
