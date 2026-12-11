//! Spike 1, the local hop: times keystroke to flush in process and through a session server on
//! one machine, and prints both and the difference of their medians, the hop. It measures again,
//! up to [`ATTEMPTS`] runs in all, while the hop is over [`HOP_LIMIT`], and exits `1` when every
//! run's is. The gates' `local-hop` step runs it optimized:
//!
//! ```text
//! cargo run --release -p wolf-core --example local_hop   # Linux, in the flake devShell
//! bazel run -c opt //crates/wolf-core:local_hop          # macOS, with staged runfiles
//! ```
//!
//! Each route starts a core on a temp Markdown file of its own and enters insert mode, then the
//! routes take turns, one key each, so a load on the worker reaches both alike. A key is timed,
//! after a warm-up, from the `send_input` call to the wake after which the published snapshot
//! shows its effect. The keys alternate a character and a backspace, so the line stays short.
//! `WOLF_STATE_DIR` is pointed at a temp directory unless it is set, so no run touches the user's
//! state. The paths are found as `grid_dump`'s are.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use wolf_core::{
    ClientOptions, CoreApi, CoreConfig, InputEvent, Key, KeyEvent, SessionClient, WakeFn, WolfCore,
};

/// The grid width.
const COLS: u16 = 80;
/// The grid height.
const ROWS: u16 = 24;
/// How long any one wait for a flush may take.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);
/// The keys sent before timing starts.
const WARM_UP: usize = 50;
/// The keys timed per route.
const SAMPLES: usize = 400;
/// The temp file's text, on its first line.
const LINE: &str = "local hop";
/// The hop the session plan holds a local session to, under which spike 1 measured it on both
/// platforms (`notes/crates-wolf-core-src-session-decisions.md#spike-1-the-local-hop`).
const HOP_BUDGET: Duration = Duration::from_millis(1);
/// The hop past which a run fails: [`HOP_BUDGET`] with room for a worker loaded throughout a run
/// (`notes/gates.sh.md#local-hop`).
const HOP_LIMIT: Duration = HOP_BUDGET.saturating_mul(2);
/// The runs made before the hop fails, so a worker loaded for part of one is measured again.
const ATTEMPTS: usize = 3;

/// Prefers `WOLF_TEST_INIT_LUA`, set by the Bazel target, for the reason `grid_dump` gives.
fn init_lua_path() -> PathBuf {
    if let Some(p) = env_path("WOLF_TEST_INIT_LUA") {
        return p;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("runtime")
        .join("nvim")
        .join("init.lua")
}

/// Reads a non-empty path from `var`, made absolute against the current directory.
fn env_path(var: &str) -> Option<PathBuf> {
    let raw = std::env::var_os(var).filter(|v| !v.is_empty())?;
    let path = PathBuf::from(raw);
    Some(std::fs::canonicalize(&path).unwrap_or(path))
}

/// A plain key press of `key`.
fn key(key: Key) -> InputEvent {
    InputEvent::Key(KeyEvent {
        key,
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    })
}

/// A wake that signals on a channel, and its receiver.
fn wake_channel() -> (WakeFn, Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    let wake: WakeFn = Arc::new(move || {
        let _ = tx.send(());
    });
    (wake, rx)
}

/// Waits on `rx` until `done` holds for `core`'s published snapshot, and returns when it did.
fn wait_until<C: CoreApi + ?Sized>(
    core: &C,
    rx: &Receiver<()>,
    what: &str,
    done: impl Fn(&C) -> bool,
) -> Instant {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        if done(core) {
            return Instant::now();
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(
            rx.recv_timeout(left).is_ok(),
            "timed out after {FLUSH_TIMEOUT:?} waiting for {what}"
        );
    }
}

/// The text of row 0 of `core`'s active grid.
fn row0<C: CoreApi + ?Sized>(core: &C) -> String {
    core.read_snapshot().active_grid().row_text(0)
}

/// One route: its core, the receiver its wake signals, and its temp file.
type Route<'a> = (&'a dyn CoreApi, &'a Receiver<()>, &'a Path);

/// Opens each route's file in its core and enters insert mode at the start of the line, then
/// times one key per route in turn, and returns each route's samples in `routes`' order.
fn measure(routes: [Route<'_>; 2]) -> [Vec<Duration>; 2] {
    for (core, rx, file) in routes {
        wait_until(core, rx, "the first flush", |c| c.read_snapshot().seq >= 1);
        core.send_input(InputEvent::Open {
            path: file.to_path_buf(),
        });
        wait_until(core, rx, "the file to show", |c| row0(c).contains(LINE));
        core.send_input(key(Key::Char('i')));
    }
    let mut samples = [Vec::with_capacity(SAMPLES), Vec::with_capacity(SAMPLES)];
    for n in 0..WARM_UP + SAMPLES {
        let typed = if n % 2 == 0 {
            Key::Char('x')
        } else {
            Key::Backspace
        };
        for ((core, rx, _), route) in routes.into_iter().zip(&mut samples) {
            let before = row0(core);
            while rx.try_recv().is_ok() {}
            let start = Instant::now();
            core.send_input(key(typed));
            let shown = wait_until(core, rx, "a key's effect", |c| row0(c) != before);
            if n >= WARM_UP {
                route.push(shown - start);
            }
        }
    }
    for (core, ..) in routes {
        core.send_input(key(Key::Esc));
    }
    samples
}

/// Measures `routes` up to [`ATTEMPTS`] times, reporting each run, and returns whether one run's
/// hop was within [`HOP_LIMIT`].
fn within_limit(routes: [Route<'_>; 2]) -> bool {
    for attempt in 1..=ATTEMPTS {
        let [in_process, served] = measure(routes);
        let in_process = report("in process", in_process);
        let served = report("through a server", served);
        let hop = served - in_process;
        println!(
            "run {attempt} of {ATTEMPTS}: hop (median difference) {hop:.0}us, limit {:.0}us",
            us(HOP_LIMIT)
        );
        if hop <= us(HOP_LIMIT) {
            return true;
        }
    }
    false
}

/// `d` in microseconds.
fn us(d: Duration) -> f64 {
    d.as_secs_f64() * 1e6
}

/// The figures of `samples`, in microseconds: count, minimum, median, 90th and 99th
/// percentiles, and maximum. Returns the median.
fn report(route: &str, mut samples: Vec<Duration>) -> f64 {
    samples.sort();
    let at = |q: f64| {
        let last = samples.len() - 1;
        // A rank is at most `last`, which a `usize` holds.
        us(samples[((last as f64) * q).round() as usize])
    };
    let median = at(0.5);
    println!(
        "{route}: n={} min={:.0}us median={median:.0}us p90={:.0}us p99={:.0}us max={:.0}us",
        samples.len(),
        us(samples[0]),
        at(0.9),
        at(0.99),
        us(samples[samples.len() - 1]),
    );
    median
}

/// The config of a core in `dir`.
fn config(dir: &Path) -> CoreConfig {
    CoreConfig {
        init_lua: init_lua_path(),
        cols: COLS,
        rows: ROWS,
        cwd: dir.to_path_buf(),
        terminfo_dir: None,
    }
}

/// A temp Markdown file holding [`LINE`], in a temp directory.
fn temp_file() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("failed to create the temp dir");
    let file = dir.path().join("hop.md");
    std::fs::write(&file, format!("{LINE}\n")).expect("failed to write the temp file");
    let file = std::fs::canonicalize(&file).expect("failed to canonicalize the temp file");
    (dir, file)
}

fn main() {
    if std::env::var("WOLF_NVIM_BIN").map_or(true, |v| v.trim().is_empty()) {
        eprintln!("WOLF_NVIM_BIN is not set. Enter the flake devShell first.");
        std::process::exit(1);
    }
    // Bazel's WOLF_NVIM_BIN is runfiles-relative: make it absolute, as grid_dump does.
    if let Some(bin) = env_path("WOLF_NVIM_BIN") {
        std::env::set_var("WOLF_NVIM_BIN", bin);
    }
    let _state = std::env::var_os("WOLF_STATE_DIR").is_none().then(|| {
        let state = tempfile::tempdir().expect("failed to create the state dir");
        std::env::set_var("WOLF_STATE_DIR", state.path());
        state
    });

    let (core_dir, core_file) = temp_file();
    let (wake, core_rx) = wake_channel();
    let core = WolfCore::start(config(core_dir.path()), wake).expect("WolfCore::start failed");
    let (client_dir, client_file) = temp_file();
    let (wake, client_rx) = wake_channel();
    let client =
        SessionClient::start_in_process(config(client_dir.path()), wake, ClientOptions::default())
            .expect("SessionClient::start_in_process failed");
    let within = within_limit([
        (&core, &core_rx, &core_file),
        (&client, &client_rx, &client_file),
    ]);
    core.shutdown().expect("shutdown should be Ok");
    client.shutdown().expect("shutdown should be Ok");
    if !within {
        eprintln!(
            "local_hop: the hop was over HOP_LIMIT, {:.0}us, in each of {ATTEMPTS} runs",
            us(HOP_LIMIT)
        );
        std::process::exit(1);
    }
}
