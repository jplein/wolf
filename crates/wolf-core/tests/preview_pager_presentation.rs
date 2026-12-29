//! Tests of `wolf_core::markdown::pager`, the string core hands a preview's page for its
//! window's pager and the view of that page read back as positions of the scratch
//! (specs/preview-navigation.md#the-cursor-and-the-page, specs/preview-navigation.md#the-view).
//!
//! Each case builds a [`Snapshot`] by hand: a [`PreviewInfo`] for the preview's window, the
//! source's [`PreviewBody`] with the units and the text map `render_body_with_projection` gives
//! [`SOURCE`], and the window's [`Pager`]. The text map is the oracle of the place PN12 expects,
//! since `markdown_projection.rs` holds it against the page.
//!
//! [`SOURCE`]'s text, as `render_body_with_projection` gives it, is five lines:
//! `Alpha first paragraph.` of unit `1-2`; `Hard`, its end the hard break's line feed, and
//! `break line.` from offset 5, both of unit `3-5`; `task item` from offset 1 of unit `6-7`, after
//! the checkbox's line feed; and `Omega last paragraph.` of unit `10-10`. The raw block, unit
//! `8-9`, has no line.
//!
//! Pure: no Neovim and no web view.
//!
//! | ID | Test |
//! | --- | --- |
//! | PN12 | [`a_pagers_presentation_names_the_cursors_place_and_edge`] |
//! | PN13 | [`a_pages_view_resolves_to_positions_of_the_scratch`] |

use std::path::PathBuf;
use std::sync::Arc;

use rmpv::Value as Wire;
use serde_json::{json, Value};
use wolf_core::markdown::pager::{build, resolve_view};
use wolf_core::markdown::preview_text::TextRange;
use wolf_core::markdown::render_body_with_projection;
use wolf_core::session::wire;
use wolf_core::{Pager, PagerLand, PagerScroll, PreviewBody, PreviewInfo, RowAt, Snapshot};

/// Paragraphs, a hard break, a task item and a raw-markup block, then a last paragraph.
const SOURCE: &str = "Alpha first paragraph.\n\nHard  \nbreak line.\n\n- [ ] task item\n\n\
                      <div>foxtrot</div>\n\nOmega last paragraph.\n";

/// A source of one line of text.
const ONE_LINE: &str = "Only line.\n";

/// A source whose text has no line: a raw-markup block alone, with no text core holds for it.
const RAW_ONLY: &str = "<div>foxtrot</div>\n";

/// The preview's window.
const WIN: i64 = 1001;

/// A window that shows no preview.
const OTHER_WIN: i64 = 1002;

/// The source buffer the preview shows.
const SRC: i64 = 3;

/// The preview's scratch buffer.
const SCRATCH: i64 = 7;

/// The lines of [`SOURCE`]'s text, which the module's doc gives.
const SOURCE_LINES: [&str; 5] = [
    "Alpha first paragraph.",
    "Hard",
    "break line.",
    "task item",
    "Omega last paragraph.",
];

/// A body of [`SRC`] rendered from `source`, with its units and text map, built through
/// `wire::from_value` because its highlight epoch is core's own.
fn body_of(source: &str) -> PreviewBody {
    let fields = Wire::Map(vec![
        (Wire::from("version"), Wire::from(1)),
        (Wire::from("tick"), Wire::from(1)),
        (Wire::from("body"), Wire::from("<p>body</p>")),
        (Wire::from("epoch"), Wire::from(0)),
        (Wire::from("units"), Wire::Array(Vec::new())),
    ]);
    let mut body: PreviewBody = wire::from_value(fields)
        .unwrap_or_else(|e| panic!("a preview body's field map did not convert: {e:?}"));
    let rendered = render_body_with_projection(source, &[]);
    body.body = Arc::from(rendered.body.as_str());
    body.units = Arc::new(rendered.units);
    body.text_map = Arc::new(rendered.text.map);
    body
}

/// The running counts every case's pager carries, each distinct, with an alignment to the top.
fn scroll() -> PagerScroll {
    PagerScroll {
        seq: 7,
        cells: -3,
        halves: 2,
        pages: -1,
        align: 5,
        to: Some(RowAt::Top),
    }
}

/// [`scroll`] as the presentation's JSON must echo it.
fn scroll_json() -> Value {
    json!({"seq": 7, "cells": -3, "halves": 2, "pages": -1, "align": 5, "to": "top"})
}

/// The presentation's `search` and `land` for a window no search line has held, merged into
/// `want`, which names the other fields.
fn with_no_line(mut want: Value) -> Value {
    want["search"] = Value::Null;
    want["land"] = json!({"seq": 0, "back": false});
    want
}

/// A pager of [`SCRATCH`] with the cursor at 1-based `line`, byte column `col`, of a text of
/// `lines` lines, `follow` 4, [`scroll`] and no search line.
fn pager(line: u32, col: u32, lines: u32) -> Pager {
    Pager {
        scratch_bufnr: SCRATCH,
        line,
        col,
        lines,
        follow: 4,
        scroll: scroll(),
        search: None,
        land: PagerLand::default(),
    }
}

/// A snapshot in which [`WIN`] previews [`SRC`], whose body is `body` when given, with `pager`
/// as the window's entry when given.
fn snapshot(body: Option<PreviewBody>, pager: Option<Pager>) -> Snapshot {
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
    if let Some(body) = body {
        snap.preview_bodies.insert(SRC, body);
    }
    if let Some(pager) = pager {
        snap.pagers.insert(WIN, pager);
    }
    snap
}

/// `build`'s string for [`WIN`] in `snap`, parsed, or the reason it is no JSON.
fn built(snap: &Snapshot) -> Option<Result<Value, String>> {
    build(snap, WIN).map(|s| serde_json::from_str(&s).map_err(|e| format!("{s:?}: {e}")))
}

/// The place `to_page` gives the one byte at `col` of `line` of `source`'s text, as
/// `[first, last, start, end]`.
fn one_byte_place(source: &str, line: u32, col: u32) -> Value {
    let body = body_of(source);
    let pages = body.text_map.to_page(
        &body.units,
        &[TextRange {
            line,
            start: col,
            end: col + 1,
        }],
    );
    let page = pages
        .first()
        .unwrap_or_else(|| panic!("premise: line {line} column {col} of the text maps to a page"));
    json!([page.first, page.last, page.start, page.end])
}

/// PN12. The presentation core builds for a preview's window names the window's `follow` and
/// running counts as its entry holds them, the cursor's place as the page range of the one byte
/// at its column, and its edge: `"top"` on the first line, `"end"` on the last line but the
/// first, none between; and for a window no search line has held, a `search` of null and a
/// `land` of seq 0 and no return. A body whose text has no line gives no place; a window with no
/// entry, one no preview holds and a source with no body give no presentation.
#[test]
fn a_pagers_presentation_names_the_cursors_place_and_edge() {
    let source_lines: Vec<String> = render_body_with_projection(SOURCE, &[]).text.lines;
    assert_eq!(
        source_lines, SOURCE_LINES,
        "premise: SOURCE's text is the five lines the module's doc names; left is its lines"
    );
    let place = one_byte_place(SOURCE, 3, 2);
    assert_eq!(
        place,
        json!([3, 5, 7, 8]),
        "premise: column 2 of `break line.` maps to byte 7 of unit 3-5's rendered text, \
         `Hard\\nbreak line.`; left is the page range the text map gives it"
    );
    let cases: [(&str, &str, Pager, Value); 5] = [
        (
            "a cursor between the first and the last line",
            SOURCE,
            pager(3, 2, 5),
            json!({"follow": 4, "place": place, "edge": null, "scroll": scroll_json()}),
        ),
        (
            "a cursor on the first line",
            SOURCE,
            pager(1, 0, 5),
            json!({"follow": 4, "place": one_byte_place(SOURCE, 1, 0), "edge": "top",
                   "scroll": scroll_json()}),
        ),
        (
            "a cursor on the last line",
            SOURCE,
            pager(5, 6, 5),
            json!({"follow": 4, "place": one_byte_place(SOURCE, 5, 6), "edge": "end",
                   "scroll": scroll_json()}),
        ),
        (
            "a cursor on the one line of a one-line text",
            ONE_LINE,
            pager(1, 3, 1),
            json!({"follow": 4, "place": one_byte_place(ONE_LINE, 1, 3), "edge": "top",
                   "scroll": scroll_json()}),
        ),
        (
            "a cursor in a text with no line",
            RAW_ONLY,
            pager(1, 0, 1),
            json!({"follow": 4, "place": null, "edge": "top", "scroll": scroll_json()}),
        ),
    ];
    for (what, source, pager, want) in cases {
        let got = built(&snapshot(Some(body_of(source)), Some(pager)));
        assert_eq!(
            got,
            Some(Ok(with_no_line(want))),
            "{what}: the presentation for window {WIN} must echo its follow and running \
             counts, name the place of the byte under the cursor and the cursor's edge, and a \
             search of null and a land of 0; left is what build answered, parsed, right what it \
             must. A place of null where right has one means the cursor's byte mapped to \
             nothing; an edge of \"end\" on a one-line text, that the last line was tested \
             before the first; no search or land key, that the string leaves the search line out"
        );
    }

    let unaligned = Pager {
        scroll: PagerScroll {
            to: None,
            align: 0,
            ..scroll()
        },
        ..pager(3, 2, 5)
    };
    let got = built(&snapshot(Some(body_of(SOURCE)), Some(unaligned)));
    let to = got
        .as_ref()
        .and_then(|parsed| parsed.as_ref().ok())
        .map(|value| {
            (
                value["scroll"]["align"].clone(),
                value["scroll"]["to"].clone(),
            )
        });
    assert_eq!(
        to,
        Some((json!(0), Value::Null)),
        "a pager with no alignment yet must give a scroll whose align is 0 and whose to is null; \
         left is (align, to) of what build answered, {got:?}"
    );

    let absent: [(&str, Snapshot); 3] = [
        (
            "a window with no pager entry",
            snapshot(Some(body_of(SOURCE)), None),
        ),
        (
            "a source with no body",
            snapshot(None, Some(pager(3, 2, 5))),
        ),
        ("a window no preview holds", {
            let mut snap = snapshot(Some(body_of(SOURCE)), Some(pager(3, 2, 5)));
            snap.previews.remove(&WIN);
            snap
        }),
    ];
    for (what, snap) in absent {
        assert_eq!(
            build(&snap, WIN),
            None,
            "{what} must give window {WIN} no presentation; left is what build answered"
        );
    }
    assert_eq!(
        build(
            &snapshot(Some(body_of(SOURCE)), Some(pager(3, 2, 5))),
            OTHER_WIN
        ),
        None,
        "window {OTHER_WIN}, which shows no preview and has no pager entry, must have no \
         presentation; left is what build answered"
    );
}

/// The view a page answers, naming its first and its last character as `[f, l, offset]`.
fn view(first: [u32; 3], last: [u32; 3]) -> String {
    json!({"first": first, "last": last}).to_string()
}

/// A view resolved to the scratch, as `(first_line, first_col, last_line, last_col)`.
type Positions = (u32, u32, u32, u32);

/// `resolve_view`'s answer for [`WIN`] in `snap`, as [`Positions`].
fn resolved(snap: &Snapshot, view: &str) -> Option<Positions> {
    resolve_view(snap, WIN, view).map(|v| (v.first_line, v.first_col, v.last_line, v.last_col))
}

/// PN13. A page's view resolves each position to a line and a byte column of the scratch: an
/// offset in a line's run, its end included, to that line at its distance from the run's start,
/// a hard break's line feed as the end of the line before it; an offset before a unit's first
/// run, as the checkbox's line feed, to that line at 0; one in a unit with no line, as the raw
/// block with no text core holds for it, to the next unit's first line at 0; and one past every
/// run to the last line's end. A unit the body's table lacks, a view that does not parse and a
/// window no preview holds resolve to nothing.
#[test]
fn a_pages_view_resolves_to_positions_of_the_scratch() {
    let snap = snapshot(Some(body_of(SOURCE)), None);
    let cases: [(&str, String, Positions); 4] = [
        (
            "an offset inside the first paragraph's run, and one inside the second line of the \
             hard-break paragraph",
            view([1, 2, 6], [3, 5, 7]),
            (1, 6, 3, 2),
        ),
        (
            "the hard break's line feed, the end of `Hard`'s run, and the last paragraph's last \
             character",
            view([3, 5, 4], [10, 10, 20]),
            (2, 4, 5, 20),
        ),
        (
            "the checkbox's line feed, before `task item`'s run, and an offset past every run",
            view([6, 7, 0], [10, 10, 50]),
            (4, 0, 5, 21),
        ),
        (
            "the raw block, which has no line with no text core holds for it, and the end of \
             the task item's run",
            view([8, 9, 0], [6, 7, 10]),
            (5, 0, 4, 9),
        ),
    ];
    for (what, view, want) in cases {
        assert_eq!(
            resolved(&snap, &view),
            Some(want),
            "{what}: the view {view} must resolve to the scratch positions right, as \
             (first_line, first_col, last_line, last_col), 1-based lines and 0-based byte \
             columns; left is what resolve_view answered, None for nothing"
        );
    }

    let refused: [(&str, String); 3] = [
        (
            "a view naming unit 99-99, which the body's table lacks",
            view([99, 99, 0], [10, 10, 0]),
        ),
        ("a view that is no JSON", "{\"first\": [1, 2".to_owned()),
        (
            "a view whose positions are no triples",
            json!({"first": [1, 2], "last": "end"}).to_string(),
        ),
    ];
    for (what, view) in refused {
        assert_eq!(
            resolved(&snap, &view),
            None,
            "{what} must resolve to nothing; left is what resolve_view answered for {view:?}"
        );
    }
    let mut unpreviewed = snapshot(Some(body_of(SOURCE)), None);
    unpreviewed.previews.remove(&WIN);
    for (what, snap) in [
        ("which no preview holds", unpreviewed),
        ("whose source has no body", snapshot(None, None)),
    ] {
        assert_eq!(
            resolved(&snap, &view([1, 2, 0], [10, 10, 0])),
            None,
            "a view of window {WIN}, {what}, must resolve to nothing; left is what resolve_view \
             answered"
        );
    }
}
