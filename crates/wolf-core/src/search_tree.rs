//! Pure, toolkit-free projection + display math for the sidebar SEARCH-results
//! tree.
//!
//! The content-search session (`wolf-core`'s [`crate::search::SearchSession`])
//! produces a *flat* list of [`crate::SearchMatch`] values in rg emission order.
//! The search panel, however, shows a two-level tree: each matched FILE with its
//! matching LINES beneath it. This module holds the pure projection from the flat
//! match list into per-file groups (sorted for display), plus the per-line
//! balanced-context "window" computation that trims a long line down to fit the
//! narrow sidebar.
//!
//! It also holds the capped projection a panel draws, [`SearchProjection`]: at
//! most [`SEARCH_MAX_ROWS`] line rows, already windowed, built once per version
//! and budget by a [`SearchProjectionCache`] the session owns.
//!
//! Keeping this toolkit-free is what lets it be unit-tested headlessly, exactly
//! mirroring how [`crate::tree`] keeps the file-tree projection pure. The platform
//! search views (`wolf-macos`'s `SearchView` and `wolf-gnome`'s `search_panel`)
//! wrap these results in widgets. Width is an integer CHARACTER budget (never
//! pixels), so the math is display-server-free; the front-end converts its pixel
//! width to a char budget and adds the ellipsis glyphs.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::search::{SearchMatch, SearchState, SEARCH_LINE_CONTEXT};

/// The most line rows a [`SearchProjection`] carries across all its files. A panel
/// draws no more, so what one version costs a front-end does not grow with the
/// matches.
pub const SEARCH_MAX_ROWS: usize = 200;

/// The widest character budget a [`SearchProjection`] windows its lines to. A budget as wide as
/// a stored [`SearchMatch::line_text`] shows it whole, dropping the ellipsis of a line core cut,
/// and the shortest window core stores for a cut line, the head of a match with no range, is
/// [`SEARCH_LINE_CONTEXT`] characters.
pub const SEARCH_MAX_BUDGET: usize = SEARCH_LINE_CONTEXT - 1;

/// One matched file in the projected search tree: its absolute path, its
/// `/`-separated relative path (the sort key), the display `label`
/// (`"<basename> - <parent dir>"`), and the indices (into the flat match slice
/// passed to [`project`]) of the lines that matched in this file, ordered by line
/// number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchFileGroup {
    /// Absolute path to the matched file (used to issue `open_at`).
    pub abs_path: PathBuf,
    /// The file's `/`-separated path relative to the search root (the
    /// case-insensitive sort key).
    pub rel_path: String,
    /// The display label: `"<basename> - <relative parent dir>"`, or just the
    /// basename for a root file (see [`file_label`]).
    pub label: String,
    /// Indices into the flat match slice passed to [`project`], ordered by line
    /// number, of the lines that matched in this file.
    pub match_indices: Vec<usize>,
}

/// The visible slice of a matched line, trimmed to a character budget and centered
/// on the first match, with the bold match ranges re-based to the slice.
///
/// `text` is a substring of the original line (sliced on CHAR boundaries, never
/// splitting a scalar). `ranges` are byte `[start, end)` offsets INTO `text`
/// (matching AppKit's per-range bold styling). `truncated_left` / `truncated_right`
/// say whether context was hidden on each side (the front-end adds an ellipsis
/// glyph there — kept out of `text` so the byte offsets stay clean).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextWindow {
    /// The visible substring of the original line (char-boundary sliced).
    pub text: String,
    /// Bold match ranges as byte `[start, end)` offsets into [`text`](Self::text).
    pub ranges: Vec<(u32, u32)>,
    /// `true` when context was hidden on the LEFT (window starts after the line
    /// start) — the front-end shows a leading ellipsis.
    pub truncated_left: bool,
    /// `true` when context was hidden on the RIGHT (window ends before the line
    /// end) — the front-end shows a trailing ellipsis.
    pub truncated_right: bool,
}

/// Projects the flat match list into per-file groups, sorted for display.
///
/// Matches are grouped by [`SearchMatch::abs_path`]; groups are sorted by
/// [`SearchMatch::rel_path`] CASE-INSENSITIVELY (via `to_ascii_lowercase`, with
/// the raw `rel_path` as a deterministic tie-break, mirroring [`crate::tree`]'s
/// `node_cmp`); each group's `match_indices` are sorted by line number (a stable
/// sort, so equal line numbers keep emission order). This is the sort-on-read
/// step: `matches` accumulate in rg emission order and are ordered only here, at
/// projection time.
#[must_use]
pub fn project(matches: &[SearchMatch]) -> Vec<SearchFileGroup> {
    // Group by abs_path, preserving first-seen order for a deterministic build
    // (the final order is imposed by the case-insensitive sort below).
    let mut order: Vec<PathBuf> = Vec::new();
    let mut map: HashMap<PathBuf, SearchFileGroup> = HashMap::new();

    for (i, m) in matches.iter().enumerate() {
        let group = map.entry(m.abs_path.clone()).or_insert_with(|| {
            order.push(m.abs_path.clone());
            SearchFileGroup {
                abs_path: m.abs_path.clone(),
                rel_path: m.rel_path.clone(),
                label: file_label(&m.rel_path),
                match_indices: Vec::new(),
            }
        });
        group.match_indices.push(i);
    }

    let mut groups: Vec<SearchFileGroup> = order
        .into_iter()
        .map(|p| map.remove(&p).expect("every ordered key is present"))
        .collect();

    for group in &mut groups {
        // Stable sort by line number keeps equal-line matches in emission order.
        group.match_indices.sort_by_key(|&i| matches[i].line_number);
    }

    groups.sort_by(|a, b| {
        a.rel_path
            .to_ascii_lowercase()
            .cmp(&b.rel_path.to_ascii_lowercase())
            .then_with(|| a.rel_path.cmp(&b.rel_path))
    });

    groups
}

/// Builds the display label for a matched file's `/`-separated relative path:
/// `"<basename> - <relative parent dir>"`, e.g. `"foo/bar/baz.md"` ->
/// `"baz.md - foo/bar"`. A root file (no parent) is just its basename, e.g.
/// `"baz.md"` -> `"baz.md"` (no `" - "` suffix).
#[must_use]
pub fn file_label(rel_path: &str) -> String {
    match rel_path.rsplit_once('/') {
        Some((parent, base)) => format!("{base} - {parent}"),
        None => rel_path.to_string(),
    }
}

/// Trims `line` to a `budget` of CHARACTERS, centered on the FIRST match range,
/// with roughly equal context on either side, and re-bases the bold `ranges` to
/// the returned window.
///
/// `ranges` are first clamped to `line`'s length, so a range rg reported past the
/// line (a regex taking a CRLF line's `\r`) cannot index past the line. If
/// `line`'s char count is `<= budget` the whole line is returned unchanged (both
/// sides un-truncated, the clamped `ranges` as given). Otherwise the window is a
/// `budget`-char slice: the match plus `remaining = budget - match_len` chars of
/// context split evenly left/right, "balanced but greedy at edges" — when the
/// match sits near one end, the leftover budget is spent on the other side. The
/// slice is taken on CHAR boundaries (never splitting a scalar); each input range
/// is clamped to the window and re-based to byte offsets into the returned `text`
/// (ranges fully outside the window are dropped). `truncated_left` /
/// `truncated_right` reflect whether the window starts/ends inside the line.
#[must_use]
pub fn context_window(line: &str, ranges: &[(u32, u32)], budget: usize) -> ContextWindow {
    let end = line.len() as u32;
    let ranges: Vec<(u32, u32)> = ranges
        .iter()
        .map(|&(s, e)| (s.min(end), e.min(end)))
        .collect();
    // Byte offset of each char boundary, plus the end sentinel: `boundaries[k]` is
    // the byte offset of char `k`, and `boundaries[char_count]` is `line.len()`.
    let mut boundaries: Vec<usize> = line.char_indices().map(|(i, _)| i).collect();
    boundaries.push(line.len());
    let char_count = boundaries.len() - 1;

    // Short (or exact-fit) line: return whole, ranges as clamped, no truncation.
    if char_count <= budget {
        return ContextWindow {
            text: line.to_string(),
            ranges,
            truncated_left: false,
            truncated_right: false,
        };
    }

    // Center on the FIRST match range (byte offsets -> char indices). With no
    // ranges, center on the line start (show the first `budget` chars).
    let (match_start_char, match_end_char) = match ranges.first() {
        Some(&(s, e)) => (
            byte_to_char(&boundaries, s as usize),
            byte_to_char(&boundaries, e as usize),
        ),
        None => (0, 0),
    };
    let match_len = match_end_char.saturating_sub(match_start_char);

    // Split the leftover budget evenly, then rebalance greedily at the edges.
    let context = budget.saturating_sub(match_len);
    let mut left_ctx = context / 2;
    let mut right_ctx = context - left_ctx;

    // Not enough room on the left: clamp and spend the overflow on the right.
    if match_start_char < left_ctx {
        let overflow = left_ctx - match_start_char;
        left_ctx = match_start_char;
        right_ctx += overflow;
    }
    // Not enough room on the right: clamp and spend the overflow on the left.
    let right_avail = char_count - match_end_char;
    if right_ctx > right_avail {
        let overflow = right_ctx - right_avail;
        right_ctx = right_avail;
        left_ctx = (left_ctx + overflow).min(match_start_char);
    }

    let win_start_char = match_start_char - left_ctx;
    let win_end_char = match_end_char + right_ctx;

    let win_byte_start = boundaries[win_start_char];
    let win_byte_end = boundaries[win_end_char];
    let text = line[win_byte_start..win_byte_end].to_string();

    // Re-base every intersecting range to window-relative byte offsets, clamping
    // partials and dropping ranges fully outside the window.
    let mut out_ranges: Vec<(u32, u32)> = Vec::with_capacity(ranges.len());
    for &(s, e) in &ranges {
        let (s, e) = (s as usize, e as usize);
        let ns = s.max(win_byte_start);
        let ne = e.min(win_byte_end);
        if ns < ne {
            out_ranges.push(((ns - win_byte_start) as u32, (ne - win_byte_start) as u32));
        }
    }

    ContextWindow {
        text,
        ranges: out_ranges,
        truncated_left: win_start_char > 0,
        truncated_right: win_end_char < char_count,
    }
}

/// Maps a byte offset (which MUST be a char boundary of the line the `boundaries`
/// were built from) to its char index, via a binary search over the sorted
/// boundary offsets.
fn byte_to_char(boundaries: &[usize], byte: usize) -> usize {
    boundaries.partition_point(|&b| b < byte)
}

/// One line row of a [`ProjectedFile`]: where the match is, for `open_at`, and the
/// windowed text a panel draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectedLine {
    /// 1-based line number of the match.
    pub line_number: u64,
    /// 0-based byte column of the first submatch in the file's line.
    pub column: u32,
    /// The line cut to the projection's budget, with its bold ranges.
    pub window: ContextWindow,
}

/// One file row of a [`SearchProjection`] and the line rows under it, in line
/// order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectedFile {
    /// Absolute path to the matched file (used to issue `open_at`).
    pub abs_path: PathBuf,
    /// The file's `/`-separated path relative to the search root.
    pub rel_path: String,
    /// The display label (see [`file_label`]).
    pub label: String,
    /// The file's line rows under the cap, never empty.
    pub lines: Vec<ProjectedLine>,
}

/// Projects `matches` into file rows in [`project`]'s order, with at most
/// `max_lines` line rows across all files, each windowed to `budget` characters
/// by [`context_window`]. A file with no line under the cap is left out.
#[must_use]
pub fn project_rows(
    matches: &[SearchMatch],
    budget: usize,
    max_lines: usize,
) -> Vec<ProjectedFile> {
    let mut files = Vec::new();
    let mut remaining = max_lines;
    for group in project(matches) {
        let lines: Vec<ProjectedLine> = group
            .match_indices
            .iter()
            .take(remaining)
            .filter_map(|&index| matches.get(index))
            .map(|found| ProjectedLine {
                line_number: found.line_number,
                column: found.column,
                window: context_window(&found.line_text, &found.match_ranges, budget),
            })
            .collect();
        if lines.is_empty() {
            break;
        }
        remaining = remaining.saturating_sub(lines.len());
        files.push(ProjectedFile {
            abs_path: group.abs_path,
            rel_path: group.rel_path,
            label: group.label,
            lines,
        });
    }
    files
}

/// One version of a content search as a panel draws it: the rows of
/// [`project_rows`] capped at [`SEARCH_MAX_ROWS`] and windowed to `budget`, beside
/// the session's counts and flags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchProjection {
    /// The [`SearchState::version`] this was built from.
    pub version: u64,
    /// The character budget every line row is windowed to: the budget read at, clamped to
    /// [`SEARCH_MAX_BUDGET`].
    pub budget: usize,
    /// The file rows, in display order.
    pub files: Vec<ProjectedFile>,
    /// Every match the session holds.
    pub total_matches: usize,
    /// The line rows across [`files`](Self::files).
    pub shown_matches: usize,
    /// [`SearchState::complete`].
    pub complete: bool,
    /// [`SearchState::truncated`]: rg was stopped at the match cap.
    pub truncated: bool,
    /// [`SearchState::error`].
    pub error: Option<String>,
}

impl SearchProjection {
    /// Projects `state` at `budget`.
    pub(crate) fn of(state: &SearchState, budget: usize) -> SearchProjection {
        let files = project_rows(&state.matches, budget, SEARCH_MAX_ROWS);
        let shown_matches = files.iter().map(|file| file.lines.len()).sum();
        SearchProjection {
            version: state.version,
            budget,
            files,
            total_matches: state.matches.len(),
            shown_matches,
            complete: state.complete,
            truncated: state.truncated,
            error: state.error.clone(),
        }
    }

    /// The line a panel shows when it does not show every match, as `Showing first
    /// 200 of 2000+ matches`, the `+` marking a search rg was stopped in; `None`
    /// when every match is shown and rg was not stopped. Both front-ends show this
    /// wording.
    #[must_use]
    pub fn notice(&self) -> Option<String> {
        if self.shown_matches == self.total_matches && !self.truncated {
            return None;
        }
        let plus = if self.truncated { "+" } else { "" };
        Some(format!(
            "Showing first {} of {}{plus} matches",
            self.shown_matches, self.total_matches
        ))
    }
}

/// Memoizes a session's [`SearchProjection`] on its version and budget, so every
/// read of one version at one budget shares one build. Modelled on
/// [`crate::tree::TreeIndexCache`].
#[derive(Default)]
pub struct SearchProjectionCache {
    cached: Option<Arc<SearchProjection>>,
    build_count: u64,
}

impl SearchProjectionCache {
    /// A fresh, empty cache (nothing built yet).
    #[must_use]
    pub fn new() -> SearchProjectionCache {
        SearchProjectionCache::default()
    }

    /// Returns the projection of `state` at `budget` clamped to [`SEARCH_MAX_BUDGET`], building
    /// it (and bumping [`build_count`](Self::build_count)) only when the cache is empty or holds
    /// another version or clamped budget.
    pub fn projection_for(&mut self, state: &SearchState, budget: usize) -> Arc<SearchProjection> {
        let budget = budget.min(SEARCH_MAX_BUDGET);
        if let Some(cached) = &self.cached {
            if cached.version == state.version && cached.budget == budget {
                return Arc::clone(cached);
            }
        }
        let built = Arc::new(SearchProjection::of(state, budget));
        self.cached = Some(Arc::clone(&built));
        self.build_count += 1;
        built
    }

    /// How many projections have been built. A read the cache served does not bump
    /// it.
    #[must_use]
    pub fn build_count(&self) -> u64 {
        self.build_count
    }
}
