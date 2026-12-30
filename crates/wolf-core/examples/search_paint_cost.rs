//! Times one [`search_paint`] call for a window that edits in place, over a buffer whose search
//! matches are at `init.lua`'s `MATCH_LIMIT`, the list and the body being the ones a core
//! started on a real Neovim holds (specs/page-search.md#what-core-answers). It prints the
//! list's length, the string's length and the calls' times, and asserts no bound. Run it
//! optimized:
//!
//! ```text
//! # Linux, in the flake devShell
//! cargo run --release --locked -p wolf-core --example search_paint_cost
//! # macOS, with staged runfiles
//! bazel run -c opt //crates/wolf-core:search_paint_cost
//! ```
//!
//! It turns its first pane in place with Edit in Place, opens a temp Markdown file of
//! [`PARAGRAPHS`] paragraphs that each hold `alpha`, searches `/alpha`, and once the buffer's
//! matches of `alpha`, each five bytes long where those of the typed `a` to `alph` are shorter,
//! and the window's string are published times [`SAMPLES`] calls on one snapshot read, after
//! [`WARM_UP`]. It exits `1` unless the list is shorter than the file's `alpha`s, so that the
//! list is at the cap.
//! `WOLF_STATE_DIR` always points at a temp directory, so no run touches the user's state. The
//! paths are found as `local_hop`'s are.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use wolf_core::markdown::projection::search_paint;
use wolf_core::{CoreConfig, InputEvent, Key, KeyEvent, Snapshot, WakeFn, WolfCore};

/// The grid width.
const COLS: u16 = 80;
/// The grid height.
const ROWS: u16 = 24;
/// How long any one wait for the published snapshot may take.
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
/// The temp file's `alpha N` paragraphs: more than `init.lua`'s `MATCH_LIMIT`, so the list is cut.
const PARAGRAPHS: usize = 6000;
/// The temp file's heading, which a body rendered from it holds.
const HEADING: &str = "Cost";
/// The calls made before timing starts.
const WARM_UP: usize = 20;
/// The calls timed.
const SAMPLES: usize = 200;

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

/// Waits on `rx` until `found` answers `Some` for `core`'s published snapshot, and returns it.
/// It syncs the panes before each read, since an in-process core tells Neovim which windows edit
/// in place only on its caller's thread.
fn wait_for<T>(
    core: &WolfCore,
    rx: &Receiver<()>,
    what: &str,
    found: impl Fn(&Snapshot) -> Option<T>,
) -> T {
    let deadline = Instant::now() + WAIT_TIMEOUT;
    loop {
        core.sync_panes();
        if let Some(t) = found(&core.read_snapshot()) {
            return t;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if rx.recv_timeout(left).is_err() {
            eprintln!("search_paint_cost: timed out after {WAIT_TIMEOUT:?} waiting for {what}");
            std::process::exit(1);
        }
    }
}

/// `d` in microseconds.
fn us(d: Duration) -> f64 {
    d.as_secs_f64() * 1e6
}

/// Writes the temp Markdown file into `dir`: [`HEADING`], then [`PARAGRAPHS`] paragraphs.
fn write_doc(dir: &Path) -> PathBuf {
    let mut text = format!("# {HEADING}\n\n");
    for n in 1..=PARAGRAPHS {
        text.push_str(&format!("alpha {n}\n\n"));
    }
    let file = dir.join("doc.md");
    std::fs::write(&file, text).expect("failed to write the temp file");
    std::fs::canonicalize(&file).expect("failed to canonicalize the temp file")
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
    let state = tempfile::tempdir().expect("failed to create the state dir");
    std::env::set_var("WOLF_STATE_DIR", state.path());

    let dir = tempfile::tempdir().expect("failed to create the temp dir");
    let file = write_doc(dir.path());
    let (wake, rx) = wake_channel();
    let config = CoreConfig {
        init_lua: init_lua_path(),
        cols: COLS,
        rows: ROWS,
        cwd: dir.path().to_path_buf(),
        terminfo_dir: None,
    };
    let core = WolfCore::start(config, wake).expect("WolfCore::start failed");
    wait_for(&core, &rx, "the first flush", |s| {
        (s.seq >= 1).then_some(())
    });
    wait_for(&core, &rx, "the first pane on Markdown", |s| {
        let layout = core.pane_layout();
        let bound = layout
            .panes
            .iter()
            .any(|p| Some(p.id) == layout.active && p.edit_mode.is_some());
        (bound && s.is_markdown_active()).then_some(())
    });
    assert!(core.edit_in_place(), "Edit in Place over the first pane");
    core.send_input(InputEvent::Open { path: file });
    let (win, bufnr) = wait_for(&core, &rx, "the file's in-place frame", |s| {
        s.in_place_frames.keys().find_map(|&win| {
            let (frame, body) = s.in_place_frame(win)?;
            body.body
                .contains(HEADING)
                .then_some((win, frame.source_bufnr))
        })
    });
    for c in "/alpha".chars() {
        core.send_input(key(Key::Char(c)));
    }
    core.send_input(key(Key::Enter));
    let matches = wait_for(&core, &rx, "the buffer's matches and its string", |s| {
        let found = s.search_matches.get(&bufnr)?;
        let done = !found.ranges.is_empty() && found.ranges.iter().all(|r| r.end - r.start == 5);
        (done && search_paint(s, win).is_some()).then_some(found.ranges.len())
    });
    if matches >= PARAGRAPHS {
        eprintln!(
            "search_paint_cost: the list holds {matches} matches, every alpha of the file, so \
             MATCH_LIMIT is at or above PARAGRAPHS ({PARAGRAPHS}): raise PARAGRAPHS"
        );
        std::process::exit(1);
    }

    let snap = core.read_snapshot();
    let mut paint_len = 0;
    let mut samples = Vec::with_capacity(SAMPLES);
    for n in 0..WARM_UP + SAMPLES {
        let start = Instant::now();
        let paint = search_paint(&snap, win);
        let took = start.elapsed();
        paint_len = paint.map_or(0, |p| p.len());
        if n >= WARM_UP {
            samples.push(took);
        }
    }
    drop(snap);
    samples.sort();
    let at = |q: f64| {
        let last = samples.len() - 1;
        // A rank is at most `last`, which a `usize` holds.
        us(samples[((last as f64) * q).round() as usize])
    };
    println!(
        "search_paint: {matches} matches, a string of {paint_len} bytes: n={} min={:.0}us \
         median={:.0}us p90={:.0}us max={:.0}us",
        samples.len(),
        us(samples[0]),
        at(0.5),
        at(0.9),
        us(samples[samples.len() - 1]),
    );
    core.shutdown().expect("shutdown should be Ok");
}
