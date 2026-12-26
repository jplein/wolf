//! Tests of the scene breaks `render_body` finds: which paragraphs it opens with
//! `wolf-scene-marker` or `wolf-scene-end`, which bare Markdown forms stay what CommonMark makes
//! them, how the two kinds change the paragraph rule's classes beside them, and which HTML blocks
//! those classes skip (specs/markdown-stylesheet.md#scene-breaks).
//!
//! Pure: no Neovim. What `base.css` declares for the classes is `markdown_render.rs`'s to test,
//! and how a page lays them out is the stylesheet's DOM tests', whose checker
//! `markdown_dom_metrics.rs` tests.
//!
//! | ID | Test |
//! | --- | --- |
//! | S1 | [`scene_markers_are_classed`] |
//! | S2 | [`near_misses_stay_plain_paragraphs`] |
//! | S3 | [`bare_forms_keep_their_commonmark_meaning`] |
//! | S4 | [`two_trailing_breaks_end_a_scene`] |
//! | S5 | [`fewer_breaks_or_text_after_them_end_no_scene`] |
//! | S6 | [`position_markers_inside_a_paragraph_change_no_kind`] |
//! | S7 | [`scene_classes_follow_the_blocks_beside_them`] |
//! | S8 | [`comment_blocks_are_no_blocks`] |
//! | S9 | [`a_comment_beside_a_scene_marker_changes_nothing`] |
//! | S10 | [`html_blocks_with_more_than_comments_are_blocks`] |
//! | S11 | [`a_scene_end_before_a_marker_closes_its_gap`] |

use wolf_core::markdown::parts::without_parts;
use wolf_core::markdown::BlockHighlight;

/// [`wolf_core::render_body`] with the parts taken out: no test here is of the parts, which
/// `markdown_parts.rs` covers.
fn render_body(source: &str, code_highlights: &[Option<BlockHighlight>]) -> String {
    without_parts(&wolf_core::render_body(source, code_highlights))
}

/// The class a scene marker opens with.
const MARKER: &str = "wolf-scene-marker";

/// The class a paragraph that ends a scene opens with.
const SCENE_END: &str = "wolf-scene-end";

/// The class attribute of a position marker, which the renderer adds after it classes paragraphs.
const POSITION_MARKER: &str = "class=\"wolf-src\"";

/// `source` rendered plain.
fn render(source: &str) -> String {
    render_body(source, &[])
}

/// The byte offsets of every paragraph start tag in `body`, `<p>` or `<p …>`, never `<pre`.
fn paragraph_starts(body: &str) -> Vec<usize> {
    body.match_indices("<p")
        .filter(|&(at, _)| matches!(body.as_bytes().get(at + 2), Some(b'>' | b' ')))
        .map(|(at, _)| at)
        .collect()
}

/// The sorted classes of the start tag at `at` in `body`; empty when it has no `class`.
fn start_tag_classes(body: &str, at: usize) -> Vec<String> {
    let tag = &body[at..body[at..].find('>').map_or(body.len(), |gt| at + gt + 1)];
    let mut classes: Vec<String> = tag
        .find("class=\"")
        .map(|start| &tag[start + "class=\"".len()..])
        .and_then(|rest| rest.find('"').map(|end| &rest[..end]))
        .map(|list| list.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    classes.sort();
    classes
}

/// Each paragraph's sorted class list, in document order, nested paragraphs included.
fn paragraph_classes(body: &str) -> Vec<Vec<String>> {
    paragraph_starts(body)
        .into_iter()
        .map(|at| start_tag_classes(body, at))
        .collect()
}

/// The inner HTML of the paragraph whose start tag is at `at`, up to its `</p>`.
fn paragraph_inner(body: &str, at: usize) -> &str {
    let open = at
        + body[at..]
            .find('>')
            .unwrap_or_else(|| panic!("the start tag at {at} is never closed. Body: {body}"))
        + 1;
    let close = body[open..]
        .find("</p>")
        .unwrap_or_else(|| panic!("the paragraph at {at} is never closed. Body: {body}"));
    &body[open..open + close]
}

/// Each row of `sources` rendered alone, as `(source, classes of every paragraph, body)`, for
/// those that do not render exactly one paragraph with exactly the classes `want`.
fn wrong_rows(sources: &[&str], want: &[&str]) -> Vec<String> {
    sources
        .iter()
        .filter_map(|source| {
            let body = render(source);
            let found = paragraph_classes(&body);
            let right = matches!(found.as_slice(), [only] if only == want);
            (!right).then(|| format!("{source:?}: paragraphs' classes {found:?}; body {body:?}"))
        })
        .collect()
}

/// A document of several paragraphs, and the sorted classes of each of its paragraphs in
/// document order.
type DocumentRow<'a> = (&'a str, &'a [&'a [&'a str]]);

/// Each row's source rendered alone, as `(source, expected, found, body)`, for those whose
/// paragraphs do not carry exactly the row's class lists, one per paragraph in document order.
///
/// [`wrong_rows`] for documents of several paragraphs. No comment in a source may hold `<p`, which
/// [`paragraph_starts`] would count as a paragraph.
fn wrong_documents(rows: &[DocumentRow<'_>]) -> Vec<String> {
    rows.iter()
        .filter_map(|&(source, want)| {
            let body = render(source);
            let found = paragraph_classes(&body);
            let right = found.len() == want.len()
                && found.iter().zip(want).all(|(found, want)| found == want);
            (!right)
                .then(|| format!("{source:?}: expected {want:?}, found {found:?}; body {body:?}"))
        })
        .collect()
}

/// S1. Every form of scene marker, written as a paragraph, is classed as one, whitespace around
/// it and emphasis over it included.
#[test]
fn scene_markers_are_classed() {
    let rows = [
        "⁂",
        "   ⁂   ",
        "\\* \\* \\*",
        "\\*\\*\\*",
        "\\#",
        "\\*",
        "§",
        "❦",
        "❧",
        "☙",
        "\u{1F650}",
        "*§*",
    ];
    let wrong = wrong_rows(&rows, &[MARKER]);
    assert!(
        wrong.is_empty(),
        "each row, a one-paragraph document, must render one paragraph whose classes are exactly \
         [{MARKER:?}]. A row with no class is a marker the renderer does not recognise; one with \
         another class is misclassified; one with no paragraph or two parsed as other Markdown. \
         Wrong rows, with every paragraph's classes:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// S2. Text that only resembles a scene marker, or holds one inside something other than
/// emphasis or beside an inline HTML comment, stays a plain paragraph.
#[test]
fn near_misses_stay_plain_paragraphs() {
    let rows = [
        "\\* \\*",
        "\\*\\*",
        "§ 3",
        "#hashtag",
        "❦❦",
        "⁂ ⁂",
        "[§](#a)",
        "`§`",
        "§ <!-- c -->",
    ];
    let wrong = wrong_rows(&rows, &[]);
    assert!(
        wrong.is_empty(),
        "each row, a one-paragraph document, must render one paragraph with no class. A row \
         carrying {MARKER:?} is a near miss taken for a scene marker; one with no paragraph or two \
         parsed as other Markdown. Wrong rows, with every paragraph's classes:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// S3. On a line of its own, a bare dinkus is still a thematic break, a bare `#` an empty
/// heading and a bare `*` an empty list item: nothing turns them into scene markers.
#[test]
fn bare_forms_keep_their_commonmark_meaning() {
    let wrong: Vec<String> = [
        ("* * *", "<hr", "a thematic break"),
        ("***", "<hr", "a thematic break"),
        ("#", "<h1", "an empty heading"),
        ("*", "<li", "an empty list item"),
    ]
    .into_iter()
    .filter_map(|(source, tag, meaning)| {
        let body = render(source);
        let paragraphs = paragraph_starts(&body).len();
        (!body.contains(tag) || paragraphs != 0).then(|| {
            format!(
                "{source:?} must render {meaning}, holding {tag:?} and no paragraph; it holds \
                 {tag:?}: {}, and {paragraphs} paragraph(s). Body {body:?}",
                body.contains(tag)
            )
        })
    })
    .collect();
    assert!(
        wrong.is_empty(),
        "a bare form became something other than what CommonMark makes it:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// S4. A paragraph whose content ends in two or more line breaks, `<br>` tags in any spelling or
/// case or a hard break before a tag, with only whitespace between and after them, ends a scene.
#[test]
fn two_trailing_breaks_end_a_scene() {
    let rows = [
        "lima<br><br>",
        "lima<br/> <br />",
        "lima<br><br><br>",
        "lima<br><br>   ",
        "lima<BR><Br />",
        "lima<br>\n<br>",
        "lima  \n<br>",
        "lima\\\n<br>",
    ];
    let wrong = wrong_rows(&rows, &[SCENE_END]);
    assert!(
        wrong.is_empty(),
        "each row, a one-paragraph document, must render one paragraph whose classes are exactly \
         [{SCENE_END:?}]. A row with no class is a scene end the renderer missed; one with \
         {MARKER:?} is misclassified. Wrong rows, with every paragraph's classes:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// S5. One trailing break, or text after two, ends no scene.
#[test]
fn fewer_breaks_or_text_after_them_end_no_scene() {
    let rows = ["lima<br>", "lima<br><br>mike"];
    let wrong = wrong_rows(&rows, &[]);
    assert!(
        wrong.is_empty(),
        "each row, a one-paragraph document, must render one paragraph with no class. A row \
         carrying {SCENE_END:?} ends a scene it does not end. Wrong rows, with every paragraph's \
         classes:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// S6. A position marker that lands inside a paragraph, after its last break or after its
/// marker character, changes neither kind.
#[test]
fn position_markers_inside_a_paragraph_change_no_kind() {
    let scene_end = format!("{}<br><br>", "a".repeat(98));
    let marker = format!("⁂{}", " ".repeat(120));
    for (source, last, want) in [
        (scene_end.as_str(), "<br", SCENE_END),
        (marker.as_str(), "⁂", MARKER),
    ] {
        let body = render(source);
        let starts = paragraph_starts(&body);
        let [at] = starts.as_slice() else {
            panic!(
                "premise: {source:?} renders one paragraph; it rendered {}. Body {body:?}",
                starts.len()
            );
        };
        let inner = paragraph_inner(&body, *at);
        let after = inner.rfind(last).map(|i| &inner[i..]);
        assert!(
            after.is_some_and(|tail| tail.contains(POSITION_MARKER)),
            "premise: a position marker ({POSITION_MARKER}) lands inside the paragraph of \
             {source:?}, after its last {last:?}; it did not, so this row tests nothing. Inner \
             HTML {inner:?}"
        );
        let found = start_tag_classes(&body, *at);
        assert!(
            found == [want],
            "the paragraph of {source:?}, which holds a position marker after its last {last:?}, \
             must open with exactly [{want:?}]; it opens with {found:?}. A marker read as part of \
             the paragraph's content makes it a plain paragraph. Inner HTML {inner:?}"
        );
    }
}

/// [`S7_SOURCE`]'s hard-wrapped paragraph A: its source lines, each of which puts a position
/// marker before it.
const S7_WRAPPED_LINES: usize = 7;

/// A document of scene markers and scene ends beside regular paragraphs, a heading and one
/// another; every regular paragraph is the same word, so only the classes tell them apart.
const S7_SOURCE: &str = "lima\n\n⁂\n\n§\n\n\
    lima\nlima\nlima\nlima\nlima\nlima\nlima\n\n\
    lima<br><br>\n\nlima\n\nlima<br><br>\n\n\\* \\* \\*\n\n#### oscar\n\n\\#\n\nlima\n";

/// The sorted class sets of [`S7_SOURCE`]'s paragraphs in document order, each labelled for the
/// failure message.
const S7_CLASSES: [(&str, &[&str]); 10] = [
    ("P0, before a marker", &[]),
    ("M1 `⁂`, after a paragraph", &[MARKER]),
    ("M2 `§`, after a marker", &[MARKER]),
    (
        "A, seven source lines, after a marker",
        &["wolf-precedes-p"],
    ),
    (
        "S `lima<br><br>`, after A",
        &["wolf-follows-p", "wolf-precedes-p", SCENE_END],
    ),
    ("T, after a scene end", &["wolf-precedes-p"]),
    (
        "S2 `lima<br><br>`, before a marker",
        &["wolf-follows-p", "wolf-precedes-p", SCENE_END],
    ),
    ("M3 `\\* \\* \\*`, after a scene end", &[MARKER]),
    ("M4 `\\#`, after the heading", &[MARKER]),
    ("B, after a marker, last", &[]),
];

/// S7. Beside a scene break the paragraph rule's classes follow the combined rule: no paragraph
/// beside a marker loses its bottom margin but a scene end before one, none after a marker or a
/// scene end is indented, and a scene end before a regular paragraph still closes the gap to it.
#[test]
fn scene_classes_follow_the_blocks_beside_them() {
    let body = render(S7_SOURCE);
    let starts = paragraph_starts(&body);
    assert_eq!(
        starts.len(),
        S7_CLASSES.len(),
        "premise: the source renders {} paragraphs; it rendered {}. Body: {body}",
        S7_CLASSES.len(),
        starts.len()
    );
    let m2_close = starts[2]
        + body[starts[2]..]
            .find("</p>")
            .unwrap_or_else(|| panic!("paragraph M2 is never closed. Body: {body}"));
    let markers_before_a = body[m2_close..starts[3]].matches(POSITION_MARKER).count();
    assert!(
        markers_before_a >= S7_WRAPPED_LINES,
        "premise: at least {S7_WRAPPED_LINES} position markers sit between M2's `</p>` and A's \
         start tag, one per source line of A; {markers_before_a} do. Body: {body}"
    );

    let found = paragraph_classes(&body);
    let wrong: Vec<String> = S7_CLASSES
        .iter()
        .zip(&found)
        .filter(|((_, expected), found)| *expected != found.as_slice())
        .map(|((label, expected), found)| {
            format!("{label}: expected {expected:?}, found {found:?}")
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "paragraphs carry the wrong classes:\n  - {}\nBody: {body}",
        wrong.join("\n  - ")
    );
}

/// S8. An HTML block of nothing but comments and whitespace is no block: the paragraphs either
/// side of it are classed as two regular paragraphs in a row. The rows hold one comment, two
/// comments on one line, which is one HTML block, two on two lines, which is two, a comment over
/// several lines, and the shortest comment CommonMark knows, `<!-->`.
#[test]
fn comment_blocks_are_no_blocks() {
    const ADJACENT: &[&[&str]] = &[&["wolf-precedes-p"], &["wolf-follows-p"]];
    let rows: [DocumentRow<'_>; 5] = [
        ("lima\n\n<!-- a note to myself -->\n\nlima\n", ADJACENT),
        ("lima\n\n<!-- one --> <!-- two -->\n\nlima\n", ADJACENT),
        ("lima\n\n<!-- one -->\n<!-- two -->\n\nlima\n", ADJACENT),
        ("lima\n\n<!--\na note\nover lines\n-->\n\nlima\n", ADJACENT),
        ("lima\n\n<!-->\n\nlima\n", ADJACENT),
    ];
    let wrong = wrong_documents(&rows);
    assert!(
        wrong.is_empty(),
        "each row, two paragraphs with a block of HTML comments between them, must render the \
         first with exactly [\"wolf-precedes-p\"] and the second with exactly \
         [\"wolf-follows-p\"]. Two empty lists are the comment taken for a block; a wrong count \
         of paragraphs is the source parsed as other Markdown. Wrong rows:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// S9. A block of comments between a paragraph and a scene marker, either way round, leaves both
/// classed as they are with nothing between them: neither paragraph closes its gap to the marker
/// or is indented after it.
#[test]
fn a_comment_beside_a_scene_marker_changes_nothing() {
    let rows: [DocumentRow<'_>; 2] = [
        ("lima\n\n<!-- c -->\n\n§\n", &[&[], &[MARKER]]),
        ("§\n\n<!-- c -->\n\nlima\n", &[&[MARKER], &[]]),
    ];
    let wrong = wrong_documents(&rows);
    assert!(
        wrong.is_empty(),
        "each row, a paragraph and a scene marker with a comment between them, must render the \
         marker with exactly [{MARKER:?}] and the paragraph with no class. \"wolf-precedes-p\" or \
         \"wolf-follows-p\" on either is the paragraph rule applied across the marker. Wrong \
         rows:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// S10. An HTML block with anything but comments in it, a tag after a comment or a tag alone, is
/// a block: the paragraphs either side of it are not each other's neighbours.
#[test]
fn html_blocks_with_more_than_comments_are_blocks() {
    let rows: [DocumentRow<'_>; 2] = [
        ("lima\n\n<!-- c --><div>x</div>\n\nlima\n", &[&[], &[]]),
        ("lima\n\n<div>x</div>\n\nlima\n", &[&[], &[]]),
    ];
    let wrong = wrong_documents(&rows);
    assert!(
        wrong.is_empty(),
        "each row, two paragraphs with an HTML block holding a tag between them, must render \
         both with no class. \"wolf-precedes-p\" on the first and \"wolf-follows-p\" on the \
         second are the block skipped as if it held only comments. Wrong rows:\n  - {}",
        wrong.join("\n  - ")
    );
}

/// S11. A scene end whose next sibling block is a scene marker, with or without a block of
/// comments between them, has no bottom margin, so the breaks' blank line is all the space above
/// the marker; a scene end before a regular paragraph has none either, and the paragraph after it
/// stays flush.
#[test]
fn a_scene_end_before_a_marker_closes_its_gap() {
    const END_CLOSED: &[&str] = &["wolf-precedes-p", SCENE_END];
    let rows: [DocumentRow<'_>; 3] = [
        ("lima<br><br>\n\n§\n", &[END_CLOSED, &[MARKER]]),
        (
            "lima<br><br>\n\n<!-- c -->\n\n§\n",
            &[END_CLOSED, &[MARKER]],
        ),
        ("lima<br><br>\n\nlima\n", &[END_CLOSED, &[]]),
    ];
    let wrong = wrong_documents(&rows);
    assert!(
        wrong.is_empty(),
        "each row, a scene end then a marker or a regular paragraph, must render the scene end \
         with exactly {END_CLOSED:?}, the marker with exactly [{MARKER:?}] and the paragraph with \
         no class. A scene end with [{SCENE_END:?}] alone keeps its bottom margin, a second blank \
         line above what follows it; \"wolf-follows-p\" on the paragraph is an indent after a \
         scene end. Wrong rows:\n  - {}",
        wrong.join("\n  - ")
    );
}
