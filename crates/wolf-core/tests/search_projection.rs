//! Headless, standalone coverage for the PUBLIC search-results projection +
//! display surface re-exported from `wolf_core::search_tree`:
//!
//!   * `file_label(rel_path) -> String`
//!   * `project(&[SearchMatch]) -> Vec<SearchFileGroup>`
//!   * `context_window(line, ranges, budget) -> ContextWindow`
//!   * `SearchProjectionCache::projection_for(&SearchState, budget) -> Arc<SearchProjection>`,
//!     which clamps the budget to `SEARCH_MAX_BUDGET`, caps the rows at `SEARCH_MAX_ROWS` and
//!     builds once per version and budget
//!   * `SearchProjection::notice() -> Option<String>`
//!
//! These functions are PURE (no nvim, no rg, no filesystem), so this test needs
//! no staged runfiles and no `no-sandbox` tag — the pure analog of
//! `pane_status_unit` / `palette_rank`. The PRIVATE rg-JSON parse functions
//! (`parse_rg_line` / `match_from_event`) are covered by the inline
//! `#[cfg(test)]` module inside `src/search.rs`; this file only exercises the
//! public re-exported pure fns.
//!
//! `context_window` is also given a range that runs past its line, as rg reports for a regex
//! that takes the `\r` of a CRLF line, and must clamp it rather than panic.
//!
//! The tests construct `SearchMatch` values directly via a struct literal, so
//! `SearchMatch`'s fields
//! (`abs_path`/`rel_path`/`line_number`/`column`/`line_text`/`match_ranges`)
//! must stay PUBLIC. Likewise the tests read `SearchFileGroup { abs_path,
//! rel_path, label, match_indices }` and `ContextWindow { text, ranges,
//! truncated_left, truncated_right }` as public fields; moving them behind
//! accessors means rewriting these tests. The projection cases build `SearchState` and
//! `SearchProjection` literals the same way.

use std::path::PathBuf;
use std::sync::Arc;

use wolf_core::{
    context_window, file_label, project, ContextWindow, SearchFileGroup, SearchMatch,
    SearchProjection, SearchProjectionCache, SearchState, SEARCH_LINE_CONTEXT, SEARCH_MAX_BUDGET,
    SEARCH_MAX_ROWS,
};

/// A generous character budget under which even the longest test lines fit whole,
/// used to exercise the "no truncation" branch of `context_window`.
const WIDE_BUDGET: usize = 40;

/// Builds a `SearchMatch` with the fields `project` actually keys on
/// (`abs_path`, `rel_path`, `line_number`); the display fields are filled with
/// inert placeholders since projection ignores them.
fn mk_match(abs: &str, rel: &str, line: u64) -> SearchMatch {
    SearchMatch {
        abs_path: PathBuf::from(abs),
        rel_path: rel.to_string(),
        line_number: line,
        column: 0,
        line_text: String::new(),
        match_ranges: Vec::new(),
    }
}

// --- file_label ------------------------------------------------------------

#[test]
fn file_label_cases() {
    // (rel_path, expected label)
    let cases: &[(&str, &str)] = &[
        // A root file has no parent dir, so no " - <parent>" suffix.
        ("baz.md", "baz.md"),
        // A nested file: "<basename> - <relative parent dir>".
        ("foo/bar/baz.md", "baz.md - foo/bar"),
        // A single parent segment.
        ("foo/baz.md", "baz.md - foo"),
    ];
    for (rel, expected) in cases {
        assert_eq!(
            file_label(rel),
            *expected,
            "file_label({rel:?}) should be {expected:?}"
        );
    }
}

// --- project ---------------------------------------------------------------

/// `project` groups by `abs_path`, sorts groups by `rel_path`
/// CASE-INSENSITIVELY, and sorts each group's `match_indices` by line number.
///
/// The rel paths are chosen so the case-insensitive order DIFFERS from the raw
/// byte order: raw ASCII sorts `"Foo.md"` (`F` = 0x46) before `"bar.md"`
/// (`b` = 0x62), but case-insensitively `"bar.md"` precedes `"foo.md"`. Asserting
/// `bar.md` comes first proves the sort folds case.
#[test]
fn project_groups_and_sorts_case_insensitively() {
    // Emission order interleaves files and lines so the sort-on-read is exercised: rg emits each
    // file's lines ascending, but does not order files by rel-path.
    let matches = vec![
        mk_match("/r/Foo.md", "Foo.md", 3),         // 0
        mk_match("/r/bar.md", "bar.md", 10),        // 1
        mk_match("/r/Foo.md", "Foo.md", 1),         // 2
        mk_match("/r/bar.md", "bar.md", 2),         // 3
        mk_match("/r/sub/qux.md", "sub/qux.md", 7), // 4
    ];

    let groups: Vec<SearchFileGroup> = project(&matches);

    // Three distinct files -> three groups.
    assert_eq!(groups.len(), 3, "one group per distinct abs_path");

    // Case-insensitive rel-path order: bar.md < Foo.md < sub/qux.md.
    let order: Vec<&str> = groups.iter().map(|g| g.rel_path.as_str()).collect();
    assert_eq!(
        order,
        vec!["bar.md", "Foo.md", "sub/qux.md"],
        "groups sorted case-insensitively by rel_path (raw ASCII would put Foo.md first)"
    );

    // Labels come from `file_label`.
    let labels: Vec<&str> = groups.iter().map(|g| g.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["bar.md", "Foo.md", "qux.md - sub"],
        "group labels are file_label(rel_path)"
    );

    // Each group's match_indices point back into `matches`, ordered by line number.
    assert_eq!(
        groups[0].match_indices,
        vec![3, 1],
        "bar.md: line 2 (idx 3) before line 10 (idx 1)"
    );
    assert_eq!(
        groups[1].match_indices,
        vec![2, 0],
        "Foo.md: line 1 (idx 2) before line 3 (idx 0)"
    );
    assert_eq!(groups[2].match_indices, vec![4], "sub/qux.md: single match");

    // abs_path is preserved on the group.
    assert_eq!(groups[0].abs_path, PathBuf::from("/r/bar.md"));

    // The line numbers reached via match_indices are strictly ascending per group.
    for g in &groups {
        let lines: Vec<u64> = g
            .match_indices
            .iter()
            .map(|&i| matches[i].line_number)
            .collect();
        let mut sorted = lines.clone();
        sorted.sort_unstable();
        assert_eq!(lines, sorted, "match_indices ordered by line number");
    }
}

#[test]
fn project_empty_input_yields_no_groups() {
    let groups = project(&[]);
    assert!(groups.is_empty(), "no matches -> no groups");
}

// --- context_window --------------------------------------------------------

/// A line whose char count is <= budget is returned WHOLE, ranges untouched, and
/// neither side is truncated.
#[test]
fn context_window_short_line_is_untouched() {
    let line = "hello world"; // 11 chars
    let ranges = [(0u32, 5u32)]; // bold "hello"
    let cw: ContextWindow = context_window(line, &ranges, WIDE_BUDGET);

    assert_eq!(cw.text, line, "short line returned whole");
    assert_eq!(cw.ranges, vec![(0, 5)], "ranges unchanged for a whole line");
    assert!(!cw.truncated_left, "no left truncation for a whole line");
    assert!(!cw.truncated_right, "no right truncation for a whole line");
}

/// A line whose char count EXACTLY equals the budget is still returned whole with
/// no truncation (the boundary case).
#[test]
fn context_window_exact_fit_boundary() {
    let line = "0123456789"; // 10 chars
    let budget = 10;
    let cw = context_window(line, &[(2, 4)], budget);

    assert_eq!(cw.text, line, "exact-fit line returned whole");
    assert_eq!(cw.ranges, vec![(2, 4)], "ranges unchanged at exact fit");
    assert!(!cw.truncated_left);
    assert!(!cw.truncated_right);
}

/// A match at the very START of a long line: the left side clamps to 0 (no left
/// ellipsis) and the leftover budget is spent on the right, which truncates.
#[test]
fn context_window_match_at_start_truncates_right_only() {
    let line = "0123456789ABCDEFGHIJ"; // 20 chars
    let budget = 10;
    let cw = context_window(line, &[(0, 3)], budget); // bold "012"

    assert_eq!(
        cw.text, "0123456789",
        "window fills the budget from the start"
    );
    assert_eq!(cw.ranges, vec![(0, 3)], "start match stays at [0,3)");
    assert!(
        !cw.truncated_left,
        "window starts at line start -> no left ellipsis"
    );
    assert!(
        cw.truncated_right,
        "window ends before line end -> right ellipsis"
    );
}

/// A match at the very END of a long line: the right side clamps to the end (no
/// right ellipsis) and the leftover budget is spent on the left, which truncates.
#[test]
fn context_window_match_at_end_truncates_left_only() {
    let line = "0123456789ABCDEFGHIJ"; // 20 chars
    let budget = 10;
    let cw = context_window(line, &[(17, 20)], budget); // bold "HIJ"

    assert_eq!(
        cw.text, "ABCDEFGHIJ",
        "window fills the budget up to the end"
    );
    assert_eq!(
        cw.ranges,
        vec![(7, 10)],
        "end match re-based to the window: [17,20) - 10 = [7,10)"
    );
    assert!(
        cw.truncated_left,
        "window starts after line start -> left ellipsis"
    );
    assert!(
        !cw.truncated_right,
        "window ends at line end -> no right ellipsis"
    );
}

/// A match in the MIDDLE of a long line: balanced context on both sides, both
/// sides truncate.
#[test]
fn context_window_match_in_middle_is_balanced_both_truncated() {
    let line = "0123456789ABCDEFGHIJabcdefghij"; // 30 chars
    let budget = 10;
    let cw = context_window(line, &[(14, 16)], budget); // bold "EF"

    // remaining = 10 - 2 = 8, left = 4, right = 4 -> window [10,20).
    assert_eq!(
        cw.text, "ABCDEFGHIJ",
        "balanced window centered on the match"
    );
    assert_eq!(
        cw.ranges,
        vec![(4, 6)],
        "middle match re-based to the window: [14,16) - 10 = [4,6)"
    );
    assert!(cw.truncated_left, "both sides have hidden context");
    assert!(cw.truncated_right, "both sides have hidden context");
}

/// A multibyte line that fits within budget passes through untouched (byte ranges
/// preserved, no scalar split possible since the whole line is returned).
#[test]
fn context_window_multibyte_within_budget_is_untouched() {
    let line = "café résumé"; // 11 chars, 14 bytes (three 2-byte é)
    let ranges = [(0u32, 5u32)]; // bold "café" (c,a,f = 3 bytes + é = 2 bytes)
    let cw = context_window(line, &ranges, WIDE_BUDGET);

    assert_eq!(cw.text, line, "multibyte line within budget returned whole");
    assert_eq!(cw.ranges, vec![(0, 5)], "byte ranges preserved");
    assert!(!cw.truncated_left);
    assert!(!cw.truncated_right);
}

/// A multibyte/emoji line that must truncate: the window is sliced on CHAR
/// boundaries (never splitting a 4-byte scalar) and the bold byte range is
/// re-based to the window's byte offsets.
///
/// Layout: five "😀" (4 bytes / 1 char each) + "MATCH" (5 bytes / 5 chars) + five
/// "😀". 15 chars total, 45 bytes total. The literal "MATCH" occupies byte range
/// [20,25). With budget 9, the balanced window is chars [3,12) — two leading
/// emoji, "MATCH", two trailing emoji — i.e. text "😀😀MATCH😀😀", whose bytes are
/// [8 bytes of emoji] then "MATCH" at byte [8,13).
#[test]
fn context_window_emoji_line_slices_on_scalar_boundaries() {
    let line = "😀😀😀😀😀MATCH😀😀😀😀😀";
    // Sanity-check the fixture's byte geometry so the expectations below are
    // grounded in the actual encoding rather than hand-counted magic numbers.
    let match_start = line.find("MATCH").expect("fixture contains MATCH");
    let match_end = match_start + "MATCH".len();
    assert_eq!(match_start, 20, "five 4-byte emoji precede MATCH");
    assert_eq!(match_end, 25, "MATCH is five ASCII bytes");

    let budget = 9;
    let cw = context_window(line, &[(match_start as u32, match_end as u32)], budget);

    let expected_text = "😀😀MATCH😀😀";
    assert_eq!(
        cw.text, expected_text,
        "window sliced on char boundaries, never splitting an emoji scalar"
    );

    // "MATCH" sits after two leading 4-byte emoji (8 bytes) in the window text.
    let want_start = expected_text.find("MATCH").expect("window contains MATCH") as u32;
    let want_end = want_start + "MATCH".len() as u32;
    assert_eq!(
        cw.ranges,
        vec![(want_start, want_end)],
        "bold byte range re-based to the window ({want_start},{want_end})"
    );
    assert!(cw.truncated_left, "leading emoji were dropped");
    assert!(cw.truncated_right, "trailing emoji were dropped");

    // Whatever the window is, `text` must be valid UTF-8 that round-trips (it is,
    // by virtue of being a &str), and the ranges must land on char boundaries.
    for &(s, e) in &cw.ranges {
        assert!(
            cw.text.is_char_boundary(s as usize),
            "range start must be a char boundary"
        );
        assert!(
            cw.text.is_char_boundary(e as usize),
            "range end must be a char boundary"
        );
    }
}

/// A range that runs past the end of `line` is clamped to it, so `context_window` neither
/// underflows nor indexes past its boundary table.
///
/// The `SearchMatch` is the one `match_from_event` built from a measured rg event: pinned rg
/// 15.2.0 reports `world.*` on `hello world\r\n` as `start` 6, `end` 12, because `.` takes the
/// `\r`, one byte past the 11-byte stripped line. On macOS a panic here sits inside the bridged
/// `FfiSearch::projection`, whose guard logs it and returns an empty projection.
#[test]
fn context_window_clamps_a_crlf_range_past_the_line() {
    let m = SearchMatch {
        abs_path: PathBuf::from("/r/crlf.md"),
        rel_path: "crlf.md".to_string(),
        line_number: 1,
        column: 6,
        line_text: "hello world".to_string(),
        match_ranges: vec![(6, 12)],
    };

    let groups = project(std::slice::from_ref(&m));
    assert_eq!(
        groups.len(),
        1,
        "one match projects to one group; anything else means project mishandled a match whose \
         range runs past its line"
    );

    // A budget below the line's 11 characters takes the windowing branch, not the whole line.
    let cw = context_window(&m.line_text, &m.match_ranges, 5);
    assert!(
        !cw.truncated_right,
        "the clamped match ends at the line end, so the window must reach it; a right ellipsis \
         means the range was not clamped to the line: {cw:?}"
    );
    assert_eq!(
        cw.ranges.len(),
        1,
        "the one in-line range survives the clamp; none means it was dropped as lying outside \
         the window, two means it was split: {cw:?}"
    );
    let (s, e) = cw.ranges[0];
    assert_eq!(
        cw.text.get(s as usize..e as usize),
        Some("world"),
        "the bold range is `world`, the matched text inside the line; `None` means the range \
         runs past the window text, other text means it was re-based wrongly: {cw:?}"
    );
}

// --- the capped projection and its cache ------------------------------------

/// Matched lines per file in the capped fixture.
const LINES_PER_FILE: usize = 50;

/// A complete `SearchState` holding `matches` at `version`, as a finished session publishes it.
fn finished_state(matches: Vec<SearchMatch>, version: u64) -> SearchState {
    SearchState {
        matches,
        complete: true,
        error: None,
        version,
        truncated: false,
    }
}

/// A `SearchProjection` carrying only the counts `notice` reads; it draws no rows.
fn counts_only(shown: usize, total: usize, truncated: bool) -> SearchProjection {
    SearchProjection {
        version: 1,
        budget: WIDE_BUDGET,
        files: Vec::new(),
        total_matches: total,
        shown_matches: shown,
        complete: true,
        truncated,
        error: None,
    }
}

/// More matches than `SEARCH_MAX_ROWS` project to exactly that many line rows, taken in
/// `project`'s order, so a file past the cap has no entry at all.
///
/// The matches are emitted with the files in reverse path order and each file's lines
/// descending, so the order asserted is the projection's sort and not the input's.
#[test]
fn projection_caps_line_rows_at_search_max_rows() {
    let total = SEARCH_MAX_ROWS + 50;
    let mut matches: Vec<SearchMatch> = (0..total)
        .map(|k| {
            let file = k / LINES_PER_FILE;
            let line = (k % LINES_PER_FILE) as u64 + 1;
            mk_match(
                &format!("/r/f{file:02}.md"),
                &format!("f{file:02}.md"),
                line,
            )
        })
        .collect();
    matches.reverse();
    let last_file = PathBuf::from(format!("/r/f{:02}.md", (total - 1) / LINES_PER_FILE));

    let mut cache = SearchProjectionCache::new();
    let projection = cache.projection_for(&finished_state(matches, 1), WIDE_BUDGET);

    assert_eq!(
        projection.shown_matches, SEARCH_MAX_ROWS,
        "the projection must show exactly SEARCH_MAX_ROWS of {total} matches; {total} means the \
         cap was not applied, either per file or at the session's call, and fewer means it cut \
         too early"
    );
    let line_rows: usize = projection.files.iter().map(|file| file.lines.len()).sum();
    assert_eq!(
        line_rows, SEARCH_MAX_ROWS,
        "the files' line rows must sum to SEARCH_MAX_ROWS; a sum unlike shown_matches means the \
         count is not the rows the panel draws"
    );
    assert_eq!(
        projection.total_matches, total,
        "total_matches counts every match the session holds, capped or not, or a notice could \
         not name what was left out"
    );
    assert!(
        projection
            .files
            .iter()
            .all(|file| file.abs_path != last_file),
        "{} sorts last and lies wholly past the cap, so it must have no file row; seeing it \
         means a file with no line under the cap was still projected: {:?}",
        last_file.display(),
        projection
            .files
            .iter()
            .map(|f| &f.rel_path)
            .collect::<Vec<_>>()
    );
    assert!(
        projection.files.iter().all(|file| !file.lines.is_empty()),
        "every projected file carries at least one line row; an empty one is a file row with \
         nothing under it"
    );
    let order: Vec<&str> = projection
        .files
        .iter()
        .map(|f| f.rel_path.as_str())
        .collect();
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(
        order, sorted,
        "files come in project's path order, not the reversed emission order"
    );
    for file in &projection.files {
        let lines: Vec<u64> = file.lines.iter().map(|l| l.line_number).collect();
        assert!(
            lines.windows(2).all(|pair| pair[0] < pair[1]),
            "{}'s line rows must ascend by line number, as project orders them; got {lines:?}",
            file.rel_path
        );
    }
}

/// The cache builds a projection once per (version, budget): every read of one key shares the
/// first build's `Arc`, and a new version or a new budget builds again.
#[test]
fn projection_cache_builds_once_per_version_and_budget() {
    const BUDGET: usize = 30;
    const OTHER_BUDGET: usize = 12;
    let mut state = finished_state(
        vec![
            mk_match("/r/a.md", "a.md", 1),
            mk_match("/r/b.md", "b.md", 2),
        ],
        4,
    );
    let mut cache = SearchProjectionCache::new();

    let first = cache.projection_for(&state, BUDGET);
    for read in 2..=5 {
        let again = cache.projection_for(&state, BUDGET);
        assert!(
            Arc::ptr_eq(&first, &again),
            "read {read} at version 4 and budget {BUDGET} must share the first read's Arc; a \
             fresh one means the cache never hits, so every reader rebuilds the projection"
        );
    }
    assert_eq!(
        cache.build_count(),
        1,
        "five reads of one version and budget must build once"
    );

    state.matches.push(mk_match("/r/c.md", "c.md", 3));
    state.version = 5;
    let bumped = cache.projection_for(&state, BUDGET);
    assert_eq!(
        cache.build_count(),
        2,
        "a new version must build again; 1 means the cache served version 4's projection for \
         version 5, so streamed matches never reach the panel"
    );
    assert_eq!(
        bumped.version, 5,
        "the projection after the bump must be version 5's"
    );
    assert_eq!(
        bumped.total_matches, 3,
        "version 5's projection must count the pushed match"
    );

    let narrow = cache.projection_for(&state, OTHER_BUDGET);
    assert_eq!(
        cache.build_count(),
        3,
        "a new budget must build again; 2 means the cache ignores the budget, so a resized panel \
         keeps lines windowed for its old width"
    );
    assert_eq!(
        narrow.budget, OTHER_BUDGET,
        "the projection read at budget {OTHER_BUDGET} must be windowed to it"
    );
}

/// The window of the one line row of `projection`, which a single-match fixture must give.
fn only_window(projection: &SearchProjection) -> &ContextWindow {
    let file = projection
        .files
        .first()
        .expect("a single-match fixture projects to one file row; none means it was dropped");
    &file
        .lines
        .first()
        .expect("the file row of a single-match fixture carries its one line row")
        .window
}

/// A budget past `SEARCH_MAX_BUDGET` is clamped to it, so a line core cut on both sides keeps
/// both ellipses, and a read far wider than `SEARCH_LINE_CONTEXT` projects the same as one at
/// exactly `SEARCH_LINE_CONTEXT`.
///
/// The match is the window core stores for `"a"×20_000 + "needle" + "b"×20_000`, the line
/// `long_line_is_stored_as_a_bounded_window` in `tests/search.rs` searches with real rg:
/// `SEARCH_LINE_CONTEXT` characters each side of the match, at its file column 20_000. A budget
/// that holds all of that window returns it whole, with neither ellipsis, though core cut the
/// line; a row of the whole stored window with both flags false is that unclamped read.
#[test]
fn projection_clamps_a_wide_budget_so_a_cut_line_keeps_its_cut() {
    const WIDE: usize = 8 * SEARCH_LINE_CONTEXT;
    let stored = format!(
        "{}needle{}",
        "a".repeat(SEARCH_LINE_CONTEXT),
        "b".repeat(SEARCH_LINE_CONTEXT)
    );
    let stored_chars = stored.chars().count();
    let state = finished_state(
        vec![SearchMatch {
            abs_path: PathBuf::from("/r/long.md"),
            rel_path: "long.md".to_string(),
            line_number: 1,
            column: 20_000,
            line_text: stored,
            match_ranges: vec![(SEARCH_LINE_CONTEXT as u32, (SEARCH_LINE_CONTEXT + 6) as u32)],
        }],
        1,
    );

    let wide = SearchProjectionCache::new().projection_for(&state, WIDE);
    let exact = SearchProjectionCache::new().projection_for(&state, SEARCH_LINE_CONTEXT);

    let window = only_window(&wide);
    assert!(
        window.truncated_left && window.truncated_right,
        "the stored window is cut on both sides, so its row read at budget {WIDE} must keep both \
         ellipses; got truncated_left={} truncated_right={} over {} of the {stored_chars} stored \
         characters, at projection budget {}",
        window.truncated_left,
        window.truncated_right,
        window.text.chars().count(),
        wide.budget
    );
    assert_eq!(
        wide.budget, SEARCH_MAX_BUDGET,
        "read at {WIDE}, the projection must be windowed to SEARCH_MAX_BUDGET \
         ({SEARCH_MAX_BUDGET}); {WIDE} means the budget was not clamped, another value means it \
         was clamped to another width"
    );
    let exact_window = only_window(&exact);
    assert!(
        *wide == *exact,
        "reads at {WIDE} and at SEARCH_LINE_CONTEXT ({SEARCH_LINE_CONTEXT}) must project the same; \
         got budgets {} and {}, windows of {} and {} characters, flags ({}, {}) and ({}, {})",
        wide.budget,
        exact.budget,
        window.text.chars().count(),
        exact_window.text.chars().count(),
        window.truncated_left,
        window.truncated_right,
        exact_window.truncated_left,
        exact_window.truncated_right
    );
}

/// The head core stores for a long line whose match has no range, as `^` reports, is
/// `SEARCH_LINE_CONTEXT` characters, the shortest window core stores for a line it cut; a read
/// at a budget of exactly `SEARCH_LINE_CONTEXT` still shows its right ellipsis.
///
/// `notes/wolf-core/search.md#the-content-search-ceiling` records that a match left with no
/// range is stored as the line's head. A row of all of the head with `truncated_right` false is
/// a budget that held it whole.
#[test]
fn projection_cuts_a_head_stored_with_no_range_at_the_line_context() {
    let head = "a".repeat(SEARCH_LINE_CONTEXT);
    let head_chars = head.chars().count();
    let state = finished_state(
        vec![SearchMatch {
            abs_path: PathBuf::from("/r/head.md"),
            rel_path: "head.md".to_string(),
            line_number: 1,
            column: 0,
            line_text: head,
            match_ranges: Vec::new(),
        }],
        1,
    );

    let projection = SearchProjectionCache::new().projection_for(&state, SEARCH_LINE_CONTEXT);

    let window = only_window(&projection);
    assert!(
        window.truncated_right,
        "the stored head is the start of a longer line, so its row read at SEARCH_LINE_CONTEXT \
         ({SEARCH_LINE_CONTEXT}) must keep its right ellipsis; got truncated_right=false over {} \
         of the {head_chars} stored characters, at projection budget {}",
        window.text.chars().count(),
        projection.budget
    );
}

/// The notice names the shown and total counts, marks a truncated total with `+`, and is
/// `None` when every match is shown and rg was not stopped. Both panels show this wording.
#[test]
fn notice_names_the_shown_and_total_counts() {
    assert_eq!(
        counts_only(200, 250, false).notice().as_deref(),
        Some("Showing first 200 of 250 matches"),
        "200 shown of 250 must say so; None means the notice keys on truncation alone"
    );
    assert_eq!(
        counts_only(200, 2000, true).notice().as_deref(),
        Some("Showing first 200 of 2000+ matches"),
        "a truncated total must carry `+`, since rg was stopped and more matches exist; no `+` \
         reads 2000 as every match there is"
    );
    assert_eq!(
        counts_only(3, 3, false).notice(),
        None,
        "every match shown and rg not stopped gives no notice; Some means a panel shows a notice \
         over a complete result"
    );
}
