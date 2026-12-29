//! Tests of the string core answers a preview window's page for its scratch's search matches,
//! `projection::search_paint` (specs/preview-navigation.md#the-matches,
//! specs/preview-navigation.md#the-current-match), and of the search line in the string
//! `markdown::pager::build` answers for its pager (specs/preview-navigation.md#a-search-line).
//!
//! Each case builds a [`Snapshot`] by hand, as `preview_pager_presentation.rs` does: a
//! [`PreviewInfo`] for the preview's window naming its scratch, the source's [`PreviewBody`] with
//! the units and the text map `render_body_with_projection` gives [`SOURCE`], core's record of
//! its last write of the scratch in `scratch_writes`, the scratch's list in `search_matches`, and
//! the window's [`Pager`]. The body's own tick is [`SOURCE_TICK`], never a list's, so a string
//! that judges a scratch's list by its source's tick answers none where these expect one.
//!
//! [`SOURCE`] is three one-line paragraphs, so its text is the three lines [`SOURCE_LINES`], each
//! its unit's whole rendered text from offset 0, and a column of a line is an offset into its
//! unit's rendered text: the page ranges [`ALPHA_PAGES`] are typed out from that, and
//! [`premises`] holds them against the text map.
//!
//! Pure: no Neovim and no web view.
//!
//! | ID | Test |
//! | --- | --- |
//! | QP1 | [`a_scratch_list_maps_only_at_the_tick_core_last_wrote_there`] |
//! | QP2 | [`a_previews_string_holds_its_current_match_after_its_matches`] |
//! | QP3 | [`a_pagers_string_names_its_search_line_and_places_a_typed_cursor_on_its_match`] |

use std::path::PathBuf;
use std::sync::Arc;

use rmpv::Value as Wire;
use serde_json::{json, Value};
use wolf_core::markdown::pager::build;
use wolf_core::markdown::preview_text::TextRange;
use wolf_core::markdown::projection::{search_paint, SourceRange};
use wolf_core::markdown::render_body_with_projection;
use wolf_core::session::wire;
use wolf_core::{
    Pager, PagerLand, PagerScroll, PagerSearch, PreviewBody, PreviewInfo, ScratchWritten,
    SearchMatches, Snapshot,
};

/// Three one-line paragraphs: `alpha` twice in the first, once ending the second, and none in
/// the third.
const SOURCE: &str = "one alpha two alpha\n\ngamma alpha\n\nomega\n";

/// The lines of [`SOURCE`]'s text.
const SOURCE_LINES: [&str; 3] = ["one alpha two alpha", "gamma alpha", "omega"];

/// The matches of `alpha` in [`SOURCE_LINES`], as `(line, start, end)`.
const ALPHA: [(u32, u32, u32); 3] = [(1, 4, 9), (1, 14, 19), (2, 6, 11)];

/// The page ranges of [`ALPHA`], as `[first, last, start, end]`: units `1-2` and `3-4`.
const ALPHA_PAGES: [[u32; 4]; 3] = [[1, 2, 4, 9], [1, 2, 14, 19], [3, 4, 6, 11]];

/// The preview's window.
const WIN: i64 = 1001;

/// Another window, an editor's.
const OTHER_WIN: i64 = 1002;

/// The source buffer the preview shows.
const SRC: i64 = 3;

/// The preview's scratch buffer.
const SCRATCH: i64 = 7;

/// A scratch of no preview in the snapshot.
const OTHER_SCRATCH: i64 = 8;

/// The scratch's `changedtick` after core's last write there.
const TICK: u64 = 40;

/// The version of the source's newest body.
const VERSION: u64 = 6;

/// The source's own `changedtick`, which the body renders: no list's tick.
const SOURCE_TICK: u64 = 11;

/// The newest body of [`SRC`], version [`VERSION`] at [`SOURCE_TICK`], with [`SOURCE`]'s units
/// and text map, built through `wire::from_value` because its highlight epoch is core's own.
fn body() -> PreviewBody {
    let fields = Wire::Map(vec![
        (Wire::from("version"), Wire::from(VERSION)),
        (Wire::from("tick"), Wire::from(SOURCE_TICK)),
        (Wire::from("body"), Wire::from("<p>body</p>")),
        (Wire::from("epoch"), Wire::from(0)),
        (Wire::from("units"), Wire::Array(Vec::new())),
    ]);
    let mut body: PreviewBody = wire::from_value(fields)
        .unwrap_or_else(|e| panic!("a preview body's field map did not convert: {e:?}"));
    let rendered = render_body_with_projection(SOURCE, &[]);
    body.body = Arc::from(rendered.body.as_str());
    body.units = Arc::new(rendered.units);
    body.text_map = Arc::new(rendered.text.map);
    body
}

/// Core's record of a write that left `scratch` at `tick` with body `version`'s text.
fn record(scratch: i64, tick: u64, version: u64) -> ScratchWritten {
    ScratchWritten {
        scratch_bufnr: scratch,
        tick,
        version,
    }
}

/// The record of core's last write as every case but one that varies it holds it.
fn written() -> ScratchWritten {
    record(SCRATCH, TICK, VERSION)
}

/// A list found at `tick` holding `ranges`, each `(line, start, end)`.
fn list(tick: u64, ranges: &[(u32, u32, u32)]) -> SearchMatches {
    SearchMatches {
        tick,
        ranges: Arc::new(
            ranges
                .iter()
                .map(|&(line, start, end)| SourceRange { line, start, end })
                .collect(),
        ),
    }
}

/// A pager of [`SCRATCH`] with the cursor at 1-based `line`, byte column `col`, and no search
/// line.
fn pager(line: u32, col: u32) -> Pager {
    Pager {
        scratch_bufnr: SCRATCH,
        line,
        col,
        lines: 3,
        follow: 2,
        scroll: PagerScroll::default(),
        search: None,
        land: PagerLand::default(),
    }
}

/// What a case's snapshot holds besides [`WIN`]'s preview of [`SRC`] through [`SCRATCH`] and the
/// body, each left out when `None`.
struct Held {
    /// Core's record of its last write of the scratch.
    written: Option<ScratchWritten>,
    /// The scratch's list.
    list: Option<SearchMatches>,
    /// The window's pager.
    pager: Option<Pager>,
    /// The window Neovim's current window is.
    active: Option<i64>,
}

/// A snapshot in which [`WIN`] previews [`SRC`] through [`SCRATCH`] with [`body`] its newest,
/// holding what `held` names.
fn snapshot(held: Held) -> Snapshot {
    let mut snap = Snapshot::new(20, 6);
    snap.previews.insert(
        WIN,
        PreviewInfo {
            source_bufnr: SRC,
            source_path: PathBuf::from("/w/doc.md"),
            source_full_width: false,
            scratch_bufnr: SCRATCH,
        },
    );
    snap.preview_bodies.insert(SRC, body());
    if let Some(written) = held.written {
        snap.scratch_writes.insert(SRC, written);
    }
    if let Some(list) = held.list {
        snap.search_matches.insert(SCRATCH, list);
    }
    if let Some(pager) = held.pager {
        snap.pagers.insert(WIN, pager);
    }
    snap.active_win = held.active;
    snap
}

/// `search_paint`'s string for [`WIN`] in `snap`, parsed, or the reason it is no JSON.
fn painted(snap: &Snapshot) -> Option<Result<Value, String>> {
    search_paint(snap, WIN).map(|s| serde_json::from_str(&s).map_err(|e| format!("{s:?}: {e}")))
}

/// The string a preview's page takes for body [`VERSION`]: `matches` in `wolf-search`, then
/// `current` in `wolf-cur-search`, each set with no point.
fn string_of(matches: &[[u32; 4]], current: &[[u32; 4]]) -> Value {
    json!({
        "version": VERSION,
        "sets": [
            {"name": "wolf-search", "ranges": matches, "points": []},
            {"name": "wolf-cur-search", "ranges": current, "points": []},
        ],
    })
}

/// Holds the module's typed-out text and page ranges against the render and its text map.
fn premises() {
    let body = body();
    let lines = render_body_with_projection(SOURCE, &[]).text.lines;
    assert_eq!(
        lines, SOURCE_LINES,
        "premise: SOURCE's text is the three lines the module names; left is its lines"
    );
    let ranges: Vec<TextRange> = ALPHA
        .iter()
        .map(|&(line, start, end)| TextRange { line, start, end })
        .collect();
    let pages: Vec<[u32; 4]> = body
        .text_map
        .to_page(&body.units, &ranges)
        .iter()
        .map(|p| [p.first, p.last, p.start, p.end])
        .collect();
    assert_eq!(
        pages, ALPHA_PAGES,
        "premise: the matches of alpha in SOURCE's text map to the page ranges ALPHA_PAGES; left \
         is what the body's text map gives them"
    );
}

/// QP1. With core's record of its last write naming the window's scratch, a tick and the newest
/// body's version, a list found at that tick answers its ranges; a list at another tick, a record
/// of another version, a record of another scratch and no record answer none while the list
/// holds a match; and a list with no match, or none at all, answers the body's string with no
/// range at any tick.
#[test]
fn a_scratch_list_maps_only_at_the_tick_core_last_wrote_there() {
    premises();
    let matched = painted(&snapshot(Held {
        written: Some(written()),
        list: Some(list(TICK, &ALPHA)),
        pager: None,
        active: None,
    }));
    assert_eq!(
        matched,
        Some(Ok(string_of(&ALPHA_PAGES, &[]))),
        "a list found at tick {TICK}, the tick core's last write left scratch {SCRATCH} at with \
         body {VERSION}'s text, must answer its page ranges in wolf-search and an empty \
         wolf-cur-search; left is what search_paint answered, parsed, None for none. None means \
         the list was judged by another tick than the write's, such as the source's \
         {SOURCE_TICK}"
    );

    let refused: [(&str, Option<ScratchWritten>, u64); 4] = [
        (
            "a list one tick past the write's",
            Some(written()),
            TICK + 1,
        ),
        (
            "a record of the body before the newest",
            Some(record(SCRATCH, TICK, VERSION - 1)),
            TICK,
        ),
        (
            "a record of another scratch",
            Some(record(OTHER_SCRATCH, TICK, VERSION)),
            TICK,
        ),
        ("no record of a write", None, TICK),
    ];
    for (what, written, tick) in refused {
        let got = painted(&snapshot(Held {
            written,
            list: Some(list(tick, &ALPHA)),
            pager: None,
            active: None,
        }));
        assert_eq!(
            got, None,
            "{what}: a list of matches at tick {tick} must answer no string, so the page keeps \
             the one it has; left is what search_paint answered, parsed. A string means a \
             highlight can land on text the scratch no longer holds at those bytes"
        );
    }

    for (what, list) in [
        (
            "an empty list one tick past the write's",
            Some(list(TICK + 1, &[])),
        ),
        ("no list at all", None),
    ] {
        let got = painted(&snapshot(Held {
            written: Some(written()),
            list,
            pager: None,
            active: None,
        }));
        assert_eq!(
            got,
            Some(Ok(string_of(&[], &[]))),
            "{what} must answer body {VERSION}'s string with no range in either set, so \
             :nohlsearch clears the page at once; left is what search_paint answered, parsed, \
             None for none"
        );
    }
}

/// QP2. In the window Neovim's current window is, with its cursor inside a match of the list,
/// the string names `wolf-search` with every match and then `wolf-cur-search` with that match,
/// and no set has a point; with another window current, `wolf-cur-search` is empty.
#[test]
fn a_previews_string_holds_its_current_match_after_its_matches() {
    premises();
    let inside = pager(1, 15);
    let current = painted(&snapshot(Held {
        written: Some(written()),
        list: Some(list(TICK, &ALPHA)),
        pager: Some(inside),
        active: Some(WIN),
    }));
    assert_eq!(
        current,
        Some(Ok(string_of(&ALPHA_PAGES, &[ALPHA_PAGES[1]]))),
        "with window {WIN} current and its cursor at line 1 column 15, inside the match \
         {:?}, the string must hold every match in wolf-search, then that match alone in \
         wolf-cur-search, and no point; left is what search_paint answered, parsed, None for \
         none. Sets in the other order mean the current match is painted under the others; an \
         empty wolf-cur-search, that the cursor's match was not found",
        ALPHA[1]
    );

    let elsewhere = painted(&snapshot(Held {
        written: Some(written()),
        list: Some(list(TICK, &ALPHA)),
        pager: Some(inside),
        active: Some(OTHER_WIN),
    }));
    assert_eq!(
        elsewhere,
        Some(Ok(string_of(&ALPHA_PAGES, &[]))),
        "with window {OTHER_WIN} current, the preview's string must hold every match and an \
         empty wolf-cur-search, though its cursor stands in a match; left is what search_paint \
         answered, parsed, None for none. A range in wolf-cur-search means a preview that is not \
         the current window paints a current match"
    );
}

/// QP3. A pager whose window a search line holds, not back where it opened, with a landing
/// counted 3 that went back, and its cursor at the end of a line where a match of the list ends:
/// the string's `search` is `{"back":false}`, its `land` `{"seq":3,"back":true}`, and its place
/// that match's page range, where the cursor's own character maps to nothing.
#[test]
fn a_pagers_string_names_its_search_line_and_places_a_typed_cursor_on_its_match() {
    premises();
    let at_end = SOURCE_LINES[1].len() as u32;
    let typed = Pager {
        search: Some(PagerSearch { back: false }),
        land: PagerLand { seq: 3, back: true },
        ..pager(2, at_end)
    };
    let snap = snapshot(Held {
        written: Some(written()),
        list: Some(list(TICK, &ALPHA)),
        pager: Some(typed),
        active: Some(WIN),
    });
    let built = build(&snap, WIN).map(|s| serde_json::from_str::<Value>(&s));
    let read = match &built {
        Some(Ok(v)) => Some((v["search"].clone(), v["land"].clone(), v["place"].clone())),
        _ => None,
    };
    assert_eq!(
        read,
        Some((
            json!({"back": false}),
            json!({"seq": 3, "back": true}),
            json!(ALPHA_PAGES[2]),
        )),
        "a pager under a search line with its cursor at line 2 column {at_end}, past the end of \
         the match {:?}, must give a string whose (search, land, place) are right; left is them \
         as build answered, from {built:?}. A place of null means the cursor's own character, \
         which maps to nothing, was placed in the match's stead; a search of null or a land of \
         0, that the string drops the line's state",
        ALPHA[2]
    );
}
