//! Integration test for the `wolf-ffi` CONTENT-SEARCH bridge surface.
//!
//! This drives the RUST half of the swift-bridge search surface against a REAL,
//! hermetic Neovim AND a REAL, pinned `rg` subprocess — NO mocks, per the project
//! testing policy. It is the sibling of `tree_search.rs` (same staging /
//! SKIP-when-unset machinery, reusing `tests/common/mod.rs`) but exercises the
//! search surface of the macOS sidebar search panel:
//!
//!   * `WolfCoreHandle::start_search(query, use_regex, case_sensitive, all_files)
//!     -> FfiSearch`
//!   * `FfiSearch::version() -> u64`, `FfiSearch::projection(budget) -> FfiSearchProjection`
//!   * the projection's columns: `text()` and `text_ends()` (each file's label, then its
//!     absolute path, then the display text of each of its line rows, in row order),
//!     `file_line_counts()`, the per-line `line_numbers()`, `line_columns()`,
//!     `truncated_left()`, `truncated_right()` and `range_counts()`, the flattened
//!     `range_starts()` and `range_ends()`, and `notice()`
//!   * `WolfCoreHandle::ignorecase() -> bool`
//!   * `WolfCoreHandle::open_at(path, line, col)` (round-tripped via `current_file`)
//!
//! The columns are decoded here as the Swift side decodes them, and the decode checks first that
//! their lengths agree, so a column that drifts from the others fails by name, not by an index
//! out of range.
//!
//! ## SKIP-when-unset policy
//!
//! Like `tree_search`, this test needs a pinned nvim (`WOLF_NVIM_BIN` /
//! `WOLF_TEST_NVIM_DIR`) — resolved via `common::nvim_bin_or_skip` — AND a pinned
//! `rg` (`WOLF_RG_BIN`), resolved by the shared `common::rg_bin_or_skip`. It **loudly
//! SKIPS** (no-op pass) when either is unavailable. The Bazel `rust_test` injects
//! `WOLF_RG_BIN` as `$(rootpath //bazel/rg:rg_tree)/rg/rg` (RUNFILES-RELATIVE);
//! `common::rg_bin_or_skip` resolves it to an ABSOLUTE path and re-exports it so the
//! bridged `start_search` spawns the right binary regardless of the child's cwd.

mod common;

use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use wolf_ffi::{wolf_ffi_start, FfiSearchProjection};

/// Generous overall timeout for nvim `--embed` startup plus the rg subprocess to
/// surface the seeded matches. Mirrors `tree_search`'s `FLUSH_TIMEOUT`.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(10);

/// Poll cadence while waiting for the streaming search / `current_file` to settle.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Character budget passed to `projection(budget)`. Comfortably larger than every
/// seeded line's length, so `display_text` is the whole line and neither side
/// truncates. (The truncation math itself is unit-tested headlessly in
/// wolf-core's `search_projection` target.)
const CHAR_BUDGET: u32 = 200;

// -- seeded layout ---------------------------------------------------------
const FILE_ALPHA: &str = "alpha.md";
const FILE_BETA: &str = "sub/beta.md";
const FILE_NOTES: &str = "notes.txt";
/// The query, present in all three files; the .txt is filtered out unless
/// `all_files` is set.
const QUERY: &str = "needle";

/// One file row of a decoded projection, with its line rows.
#[derive(Debug)]
struct FileRow {
    label: String,
    abs_path: String,
    lines: Vec<LineRow>,
}

/// One line row of a decoded projection.
#[derive(Debug)]
struct LineRow {
    line_number: u64,
    column: u32,
    text: String,
    truncated_left: bool,
    truncated_right: bool,
    ranges: Vec<(u32, u32)>,
}

/// Decodes a projection's columns into rows, as the Swift `SearchRows` does, after checking
/// that the columns' lengths agree. Panics naming the column that disagrees.
fn decode_projection(projection: &FfiSearchProjection) -> Vec<FileRow> {
    let text = projection.text();
    let ends = projection.text_ends();
    let line_counts = projection.file_line_counts();
    let numbers = projection.line_numbers();
    let columns = projection.line_columns();
    let left = projection.truncated_left();
    let right = projection.truncated_right();
    let range_counts = projection.range_counts();
    let starts = projection.range_starts();
    let range_ends = projection.range_ends();

    let files = line_counts.len();
    let lines: usize = line_counts.iter().map(|&n| n as usize).sum();
    assert_eq!(
        ends.len(),
        2 * files + lines,
        "text_ends must hold a label and a path per file and a display text per line row \
         ({files} files, {lines} lines); another length means text and file_line_counts disagree"
    );
    for (name, len) in [
        ("line_numbers", numbers.len()),
        ("line_columns", columns.len()),
        ("truncated_left", left.len()),
        ("truncated_right", right.len()),
        ("range_counts", range_counts.len()),
    ] {
        assert_eq!(
            len, lines,
            "{name} must hold one entry per line row, {lines} by file_line_counts"
        );
    }
    let ranges: usize = range_counts.iter().map(|&n| n as usize).sum();
    assert_eq!(
        (starts.len(), range_ends.len()),
        (ranges, ranges),
        "range_starts and range_ends must each hold the {ranges} ranges range_counts sums to"
    );

    let mut item = 0;
    let mut next = || {
        let start = if item == 0 {
            0
        } else {
            ends[item - 1] as usize
        };
        let end = ends[item] as usize;
        item += 1;
        text.get(start..end)
            .unwrap_or_else(|| {
                panic!(
                    "text_ends entry {} gives {start}..{end}, which is not a char-boundary slice \
                     of the {}-byte text",
                    item - 1,
                    text.len()
                )
            })
            .to_string()
    };
    let mut line = 0;
    let mut range = 0;
    let mut rows = Vec::with_capacity(files);
    for &count in &line_counts {
        let label = next();
        let abs_path = next();
        let mut file_lines = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let n = range_counts[line] as usize;
            file_lines.push(LineRow {
                line_number: numbers[line],
                column: columns[line],
                text: next(),
                truncated_left: left[line],
                truncated_right: right[line],
                ranges: (range..range + n)
                    .map(|k| (starts[k], range_ends[k]))
                    .collect(),
            });
            range += n;
            line += 1;
        }
        rows.push(FileRow {
            label,
            abs_path,
            lines: file_lines,
        });
    }
    rows
}

/// Each row's path relative to `root`, through the canonical path, as the panel would key it.
fn rel_paths_under(rows: &[FileRow], root: &Path) -> Vec<String> {
    rows.iter()
        .map(|row| {
            let canonical = PathBuf::from(&row.abs_path)
                .canonicalize()
                .unwrap_or_else(|e| {
                    panic!(
                        "abs path {:?} of row {:?} must exist on disk: {e}",
                        row.abs_path, row.label
                    )
                });
            canonical
                .strip_prefix(root)
                .unwrap_or_else(|_| {
                    panic!(
                        "abs path {} must live under the cwd {}",
                        canonical.display(),
                        root.display()
                    )
                })
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn search_projection_columns_carry_the_rows_and_open_at_line() {
    // Loud SKIP (no-op pass) when either the pinned nvim or the pinned rg is
    // unavailable.
    let Some(nvim_bin) = common::nvim_bin_or_skip() else {
        return;
    };
    let Some(_rg_bin) = common::rg_bin_or_skip() else {
        return;
    };
    std::env::set_var("WOLF_NVIM_BIN", &nvim_bin);

    let init_lua = common::init_lua_path();

    // Seed two markdown files and a plain-text one (excluded unless all_files). The temp dir is
    // nvim's cwd and search root, so `tmp` stays alive until after shutdown.
    let tmp = tempfile::tempdir().expect("failed to create temp cwd directory");
    std::fs::create_dir_all(tmp.path().join("sub")).expect("failed to create sub/");
    std::fs::write(tmp.path().join(FILE_ALPHA), "needle one\n").expect("seed alpha.md");
    std::fs::write(tmp.path().join(FILE_BETA), "the needle two\n").expect("seed sub/beta.md");
    std::fs::write(tmp.path().join(FILE_NOTES), "needle in text\n").expect("seed notes.txt");

    let canonical_cwd = tmp
        .path()
        .canonicalize()
        .expect("failed to canonicalize temp cwd");

    let handle = wolf_ffi_start(
        init_lua.to_string_lossy().into_owned(),
        tmp.path().to_string_lossy().into_owned(),
        common::DEFAULT_COLS,
        common::DEFAULT_ROWS,
    )
    .expect("wolf_ffi_start should return a handle (is WOLF_NVIM_BIN a valid nvim?)");

    // --- ignorecase(): init.lua leaves nvim's default (off). The one-shot value seeds the case
    // toggle and is stable across reads.
    let ic1 = handle.ignorecase();
    let ic2 = handle.ignorecase();
    assert_eq!(ic1, ic2, "ignorecase() should be stable across reads");
    assert!(
        !ic1,
        "the captive nvim sets no ignorecase, so its default (off) is reported"
    );

    // --- start_search (Markdown only): stream until both markdown files appear ---
    let search = handle.start_search(QUERY.to_string(), false, false, false);

    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut projection = search.projection(CHAR_BUDGET);
    let mut rows = decode_projection(&projection);
    while Instant::now() < deadline && rows.len() < 2 {
        sleep(POLL_INTERVAL);
        projection = search.projection(CHAR_BUDGET);
        rows = decode_projection(&projection);
    }

    // version() advances past its initial state once matches have streamed in.
    let v1 = search.version();
    assert!(
        v1 > 0,
        "version() should be > 0 after matches stream in (got {v1})"
    );

    // The .txt is filtered out under the default Markdown-only glob, and the files come sorted
    // case-insensitively by rel-path: "alpha.md" < "sub/beta.md".
    let rels = rel_paths_under(&rows, &canonical_cwd);
    assert_eq!(
        rels,
        vec![FILE_ALPHA.to_string(), FILE_BETA.to_string()],
        "a Markdown-only search must give {FILE_ALPHA:?} then {FILE_BETA:?} and exclude \
         {FILE_NOTES:?}; got {rels:?}"
    );

    // --- alpha.md's file row and its one line row ---------------------------
    let alpha = &rows[0];

    // The label is "<basename> - <parent>", or just the basename for a root file.
    assert_eq!(
        alpha.label, "alpha.md",
        "a root file's label is just its basename"
    );
    assert!(
        Path::new(&alpha.abs_path).is_absolute(),
        "the path after a file's label must be its absolute path (got {:?}); an empty or \
         relative one means the projection's path column was not filled",
        alpha.abs_path
    );

    assert_eq!(
        alpha.lines.len(),
        1,
        "alpha.md has exactly one matching line"
    );
    let m = &alpha.lines[0];

    assert_eq!(
        m.line_number, 1,
        "the match is on line 1; another value means line_numbers does not carry the match's line"
    );
    assert_eq!(m.column, 0, "'needle' starts at column 0 (0-based byte)");
    assert!(
        m.text.contains(QUERY),
        "the display text should carry the matched line (got {:?})",
        m.text
    );
    assert!(
        !m.truncated_left,
        "a short line does not truncate on the left"
    );
    assert!(
        !m.truncated_right,
        "a short line does not truncate on the right"
    );

    // The bold range covers exactly the matched "needle" at [0,6).
    assert_eq!(
        m.ranges,
        vec![(0, QUERY.len() as u32)],
        "one bold range from byte 0 to the query length"
    );
    assert_eq!(
        m.text.get(0..QUERY.len()),
        Some(QUERY),
        "the bold range spans the query in the display text"
    );

    assert_eq!(
        projection.notice(),
        "",
        "every match is shown and rg was not stopped, so there is no notice; text here means a \
         panel shows a notice over a complete result"
    );

    // --- all_files: the .txt is now included --------------------------------
    let all_search = handle.start_search(QUERY.to_string(), false, false, true);
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut all_rels: Vec<String> = Vec::new();
    while Instant::now() < deadline {
        all_rels = rel_paths_under(
            &decode_projection(&all_search.projection(CHAR_BUDGET)),
            &canonical_cwd,
        );
        if all_rels.iter().any(|r| r == FILE_NOTES) {
            break;
        }
        sleep(POLL_INTERVAL);
    }
    assert!(
        all_rels.iter().any(|r| r == FILE_NOTES),
        "all-files search must INCLUDE {FILE_NOTES:?}; got {all_rels:?}"
    );

    // --- open_at(abs, line, col) round-trip ---------------------------------
    let alpha_abs = alpha.abs_path.clone();
    handle.open_at(alpha_abs.clone(), m.line_number, u64::from(m.column));

    let canonical_opened = Path::new(&alpha_abs)
        .canonicalize()
        .expect("opened path alpha.md should exist on disk");

    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut current = handle.current_file();
    while Instant::now() < deadline {
        current = handle.current_file();
        if !current.is_empty() {
            if let Ok(canonical_current) = Path::new(&current).canonicalize() {
                if canonical_current == canonical_opened {
                    break;
                }
            }
        }
        sleep(POLL_INTERVAL);
    }
    let canonical_current = Path::new(&current)
        .canonicalize()
        .unwrap_or_else(|_| Path::new(&current).to_path_buf());
    assert_eq!(
        canonical_current, canonical_opened,
        "current_file() should equal the opened path after open_at \
         (current={current:?}, opened={alpha_abs:?})"
    );

    // --- core stays responsive after open_at --------------------------------
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut frame = handle.read_frame();
    while Instant::now() < deadline {
        frame = handle.read_frame();
        if frame.cols() > 0 {
            break;
        }
        sleep(POLL_INTERVAL);
    }
    assert!(
        frame.cols() > 0,
        "core should stay responsive after open_at (frame cols, got {})",
        frame.cols()
    );

    handle.shutdown();
    drop(search);
    drop(all_search);
    drop(tmp);
}
