//! Times what typing costs Neovim and core in a long document, for a window that edits in place
//! over the document [`generate`] writes, or over a copy of a file a person names. It prints each
//! time as the least, the median and the 90th percentile of its samples, and asserts no bound.
//! Run it optimized:
//!
//! ```text
//! # Linux, in the flake devShell
//! cargo run --release --locked -p wolf-core --example typing_cost [-- LINES | FILE]
//! # macOS, with staged runfiles
//! bazel run -c opt //crates/wolf-core:typing_cost [-- LINES | FILE]
//! ```
//!
//! `LINES` is the generated document's line count, [`DEFAULT_LINES`] when neither is given. It
//! turns its first pane in place with Edit in Place, opens the document and, in insert mode at
//! [`COLUMN`] of the first line of the first unit from the middle on that has two lines or more
//! and a first line longer than `COLUMN + 10` characters, times:
//!
//! - from a typed character's `send_input` to the published snapshot whose presentation draws
//!   it, and from a backspace that joins a line split there to the one whose frame has the row
//!   fewer, then in normal mode from a move to the next unit to the frame that names it;
//! - [`render_body_with_projection`] over the document's text alone, and from a character typed
//!   after [`PAUSE`] to the publication of the body that holds it, and from that publication to
//!   the frame that names the body, which waits on Neovim's take of its unit table;
//! - [`patch`] from the body before such a character to the body that holds it;
//! - [`build`] and [`search_paint`] on one snapshot after `/the`, with the bytes of the body and
//!   of each string.
//!
//! `WOLF_STATE_DIR` always points at a temp directory, so no run touches the user's state. The
//! paths are found as `local_hop`'s are.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use wolf_core::markdown::long_document::{generate, DEFAULT_LINES};
use wolf_core::markdown::patch::patch;
use wolf_core::markdown::presentation::build;
use wolf_core::markdown::projection::search_paint;
use wolf_core::markdown::render_body_with_projection;
use wolf_core::preview::coalescer::PREVIEW_LEADING_IDLE;
use wolf_core::{CoreConfig, InputEvent, Key, KeyEvent, Snapshot, WakeFn, WolfCore};

/// The grid width, about the cells a capped page's content column holds.
const COLS: u16 = 81;
/// The grid height.
const ROWS: u16 = 38;
/// How long any one wait for the published snapshot may take.
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
/// The character column of the unit's first line that the keys are typed at.
const COLUMN: usize = 30;
/// The samples taken of each key, after [`WARM_UP`].
const KEY_SAMPLES: usize = 100;
/// The samples taken of each render, after [`WARM_UP`].
const RENDER_SAMPLES: usize = 20;
/// The calls timed of [`build`] and [`search_paint`], after [`WARM_UP`].
const CALL_SAMPLES: usize = 200;
/// The samples taken and dropped before timing starts.
const WARM_UP: usize = 3;
/// The quiet before a render sample's character, longer than [`PREVIEW_LEADING_IDLE`], so that
/// the character renders on the coalescer's leading edge.
const PAUSE: Duration = Duration::from_millis(2 * PREVIEW_LEADING_IDLE.as_millis() as u64);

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

/// Sends each character of `keys` as a key press.
fn type_keys(core: &WolfCore, keys: &str) {
    for c in keys.chars() {
        core.send_input(key(Key::Char(c)));
    }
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
            eprintln!("typing_cost: timed out after {WAIT_TIMEOUT:?} waiting for {what}");
            std::process::exit(1);
        }
    }
}

/// Window `win`'s presentation in `snap`, parsed.
fn presented(snap: &Snapshot, win: i64) -> Option<Value> {
    serde_json::from_str(&build(snap, win, true)?).ok()
}

/// The presentation's cursor, as its `(row, col)`.
fn cursor(p: &Value) -> Option<(u64, u64)> {
    Some((p["cursor"]["row"].as_u64()?, p["cursor"]["col"].as_u64()?))
}

/// The character the presentation draws at grid row `row`, column `col`.
fn cell(p: &Value, row: u64, col: u64) -> Option<char> {
    let runs = p["lines"].get(usize::try_from(row).ok()?)?.as_array()?;
    runs.iter().find_map(|run| {
        let start = run["col"].as_u64()?;
        let cells = run["cells"].as_u64()?;
        if !(start..start + cells).contains(&col) {
            return None;
        }
        run["text"]
            .as_str()?
            .chars()
            .nth(usize::try_from(col - start).ok()?)
    })
}

/// The name of the mode Neovim is in, as `mode_info_set` gives it.
fn mode(snap: &Snapshot) -> Option<&str> {
    snap.mode_infos
        .get(snap.cursor.mode_idx)
        .map(|m| m.name.as_str())
}

/// Whether buffer `bufnr`'s newest body is of its text as it stands and window `win`'s frame
/// names it, so that no render is due.
fn settled(snap: &Snapshot, win: i64, bufnr: i64) -> Option<()> {
    let body = snap.preview_bodies.get(&bufnr)?;
    let tick = snap.markdown_ticks.get(&bufnr)?;
    let (frame, _) = snap.in_place_frame(win)?;
    (body.tick >= *tick && frame.body_version == body.version).then_some(())
}

/// Prints `name`'s line: the samples' count, least, median and 90th percentile, then `tail`.
fn report(name: &str, samples: &mut [Duration], tail: &str) {
    samples.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let at = |q: f64| {
        let last = samples.len() - 1;
        // A rank is at most `last`, which a `usize` holds.
        ms(samples[((last as f64) * q).round() as usize])
    };
    println!(
        "{name}: n={} least={:.3}ms median={:.3}ms p90={:.3}ms{tail}",
        samples.len(),
        ms(samples[0]),
        at(0.5),
        at(0.9),
    );
}

/// Writes the document into `dir` and returns its path and text: the copy of the file `arg`
/// names, or the generated document of `arg` lines or of [`DEFAULT_LINES`]. A text whose last line
/// has no newline is given one, as core renders a buffer.
fn write_doc(dir: &Path, arg: Option<&str>) -> (PathBuf, String) {
    let mut text = match arg {
        None => generate(DEFAULT_LINES),
        Some(lines) if lines.bytes().all(|b| b.is_ascii_digit()) => {
            generate(lines.parse().unwrap_or(DEFAULT_LINES))
        }
        Some(path) => std::fs::read_to_string(path).unwrap_or_else(|e| {
            eprintln!("typing_cost: cannot read {path}: {e}");
            std::process::exit(2);
        }),
    };
    if !text.ends_with('\n') {
        text.push('\n');
    }
    let file = dir.join("doc.md");
    std::fs::write(&file, &text).expect("failed to write the temp file");
    let file = std::fs::canonicalize(&file).expect("failed to canonicalize the temp file");
    (file, text)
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
    let arg = std::env::args().nth(1);
    let state = tempfile::tempdir().expect("failed to create the state dir");
    std::env::set_var("WOLF_STATE_DIR", state.path());

    let dir = tempfile::tempdir().expect("failed to create the temp dir");
    let (file, text) = write_doc(dir.path(), arg.as_deref());
    println!(
        "the document: {} lines, {} bytes",
        text.lines().count(),
        text.len()
    );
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
    core.send_input(InputEvent::Open { path: file.clone() });
    let (win, bufnr, units) = wait_for(&core, &rx, "the file's in-place frame", |s| {
        let (&win, entry) = s.in_place.iter().find(|(_, e)| e.source_path == file)?;
        let (_, body) = s.in_place_frame(win)?;
        Some((win, entry.source_bufnr, Arc::clone(&body.units)))
    });

    let lines: Vec<&str> = text.lines().collect();
    let long = |line: u32| {
        let at = usize::try_from(line).unwrap_or(usize::MAX).wrapping_sub(1);
        lines
            .get(at)
            .is_some_and(|l| l.chars().count() > COLUMN + 10)
    };
    let Some((unit, next)) = (units.len() / 2..units.len().saturating_sub(1))
        .map(|k| (units[k], units[k + 1]))
        .find(|(u, _)| u.last_line > u.first_line && long(u.first_line))
    else {
        eprintln!(
            "typing_cost: no unit from the middle on has two lines or more \
             and a first line past COLUMN + 10 characters"
        );
        std::process::exit(1);
    };
    // Answers the cursor's row and column and the range's rows, read again at each entry, since a
    // jump between entries can move the view.
    let enter = |line: u32| {
        core.send_input(key(Key::Esc));
        type_keys(&core, &format!("{line}G0{COLUMN}li"));
        wait_for(&core, &rx, "insert mode in the unit", |s| {
            let p = presented(s, win)?;
            let first = p["frame"]["first"].as_u64()?;
            let (row, col) = cursor(&p)?;
            let typing = mode(s) == Some("insert") && first == u64::from(line);
            (typing && col > 0).then_some((row, col, p["frame"]["rows"].as_u64()?))
        })
    };
    let (row, col, rows) = enter(unit.first_line);

    let mut typed = Vec::with_capacity(KEY_SAMPLES);
    for n in 0..WARM_UP + KEY_SAMPLES {
        let start = Instant::now();
        core.send_input(key(Key::Char('x')));
        wait_for(&core, &rx, "the typed character", |s| {
            let p = presented(s, win)?;
            (cursor(&p) == Some((row, col + 1)) && cell(&p, row, col) == Some('x')).then_some(())
        });
        let took = start.elapsed();
        core.send_input(key(Key::Backspace));
        wait_for(&core, &rx, "the character's removal", |s| {
            (cursor(&presented(s, win)?) == Some((row, col))).then_some(())
        });
        if n >= WARM_UP {
            typed.push(took);
        }
    }
    report("a typed character to its presentation", &mut typed, "");

    let mut joined = Vec::with_capacity(KEY_SAMPLES);
    for n in 0..WARM_UP + KEY_SAMPLES {
        core.send_input(key(Key::Enter));
        wait_for(&core, &rx, "the split line", |s| {
            let p = presented(s, win)?;
            let split = p["frame"]["rows"].as_u64()? == rows + 1;
            (split && cursor(&p) == Some((row + 1, 0))).then_some(())
        });
        let start = Instant::now();
        core.send_input(key(Key::Backspace));
        wait_for(&core, &rx, "the joined line", |s| {
            let p = presented(s, win)?;
            let back = p["frame"]["rows"].as_u64()? == rows;
            (back && cursor(&p) == Some((row, col))).then_some(())
        });
        if n >= WARM_UP {
            joined.push(start.elapsed());
        }
    }
    report(
        "a backspace that joins two lines to its presentation",
        &mut joined,
        "",
    );

    core.send_input(key(Key::Esc));
    let mut moved = Vec::with_capacity(KEY_SAMPLES);
    for n in 0..WARM_UP + KEY_SAMPLES {
        wait_for(&core, &rx, "the unit's frame", |s| {
            let first = presented(s, win)?["frame"]["first"].as_u64()?;
            (mode(s) == Some("normal") && first == u64::from(unit.first_line)).then_some(())
        });
        type_keys(&core, &next.first_line.to_string());
        let start = Instant::now();
        core.send_input(key(Key::Char('G')));
        wait_for(&core, &rx, "the next unit's frame", |s| {
            let first = presented(s, win)?["frame"]["first"].as_u64()?;
            (first == u64::from(next.first_line)).then_some(())
        });
        if n >= WARM_UP {
            moved.push(start.elapsed());
        }
        type_keys(&core, &format!("{}G", unit.first_line));
    }
    report(
        "a move to the next unit to its presentation",
        &mut moved,
        "",
    );

    let mut renders = Vec::with_capacity(RENDER_SAMPLES);
    let mut body_len = 0;
    for n in 0..WARM_UP + RENDER_SAMPLES {
        let start = Instant::now();
        let rendered = render_body_with_projection(&text, &[]);
        let took = start.elapsed();
        body_len = rendered.body.len();
        if n >= WARM_UP {
            renders.push(took);
        }
    }
    report(
        "render_body_with_projection of the text",
        &mut renders,
        &format!(", a body of {body_len} bytes"),
    );

    let (row, col, _) = enter(unit.first_line);
    let mut published = Vec::with_capacity(RENDER_SAMPLES);
    let mut framed = Vec::with_capacity(RENDER_SAMPLES);
    let mut bodies = None;
    for n in 0..WARM_UP + RENDER_SAMPLES {
        wait_for(&core, &rx, "no render due", |s| {
            let typing = mode(s) == Some("insert");
            (typing && cursor(&presented(s, win)?) == Some((row, col))).then_some(())?;
            settled(s, win, bufnr)
        });
        std::thread::sleep(PAUSE);
        let older = core.read_snapshot().preview_bodies.get(&bufnr).cloned();
        let before = older.as_ref().map_or(0, |b| b.version);
        let start = Instant::now();
        core.send_input(key(Key::Char('x')));
        let newer = wait_for(&core, &rx, "the edit's body", |s| {
            let body = s.preview_bodies.get(&bufnr)?;
            (body.version > before).then(|| body.clone())
        });
        let body = start.elapsed();
        let version = newer.version;
        bodies = older.map(|older| (older, newer));
        wait_for(&core, &rx, "the frame that names the body", |s| {
            let (frame, _) = s.in_place_frame(win)?;
            (frame.body_version >= version).then_some(())
        });
        let frame = start.elapsed() - body;
        core.send_input(key(Key::Backspace));
        if n >= WARM_UP {
            published.push(body);
            framed.push(frame);
        }
    }
    report(
        "an edit after a pause to its body's publication",
        &mut published,
        "",
    );
    report(
        "that publication to the frame that names the body",
        &mut framed,
        "",
    );

    let (older, newer) = bodies.expect("the last sample read the body before its character");
    let mut patched = Vec::with_capacity(CALL_SAMPLES);
    let mut patch_len = 0;
    for n in 0..WARM_UP + CALL_SAMPLES {
        let start = Instant::now();
        patch_len = patch(&older, &newer).map_or(0, |p| p.len());
        if n >= WARM_UP {
            patched.push(start.elapsed());
        }
    }
    report(
        "patch from the body before a typed character",
        &mut patched,
        &format!(
            ", a string of {patch_len} bytes over a body of {}",
            newer.body.len()
        ),
    );

    core.send_input(key(Key::Esc));
    type_keys(&core, "/the");
    core.send_input(key(Key::Enter));
    let matches = wait_for(&core, &rx, "the buffer's matches and its string", |s| {
        let found = s.search_matches.get(&bufnr)?;
        let done = !found.ranges.is_empty() && mode(s) == Some("normal");
        (done && search_paint(s, win).is_some()).then_some(found.ranges.len())
    });
    let snap = core.read_snapshot();
    let body_len = snap
        .in_place_frame(win)
        .map_or(0, |(_, body)| body.body.len());
    let mut built = Vec::with_capacity(CALL_SAMPLES);
    let mut painted = Vec::with_capacity(CALL_SAMPLES);
    let (mut built_len, mut paint_len) = (0, 0);
    for n in 0..WARM_UP + CALL_SAMPLES {
        let start = Instant::now();
        built_len = build(&snap, win, true).map_or(0, |b| b.len());
        let between = Instant::now();
        paint_len = search_paint(&snap, win).map_or(0, |p| p.len());
        if n >= WARM_UP {
            built.push(between - start);
            painted.push(between.elapsed());
        }
    }
    drop(snap);
    report(
        "presentation::build with a search highlighted",
        &mut built,
        &format!(", a string of {built_len} bytes over a body of {body_len}"),
    );
    report(
        "search_paint with a search highlighted",
        &mut painted,
        &format!(", {matches} matches, a string of {paint_len} bytes"),
    );
    core.shutdown().expect("shutdown should be Ok");
}
