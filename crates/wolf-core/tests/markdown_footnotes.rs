//! Tests of the footnote markup `render_body` writes: which definitions' labels it opens with
//! `wolf-beside-p`, those whose first block is a paragraph
//! (specs/markdown-stylesheet.md#footnote-labels), and that every definition's start tag and
//! every reference is pulldown-cmark's own markup but for that class.
//!
//! Pure: no Neovim. What `base.css` declares for the class is `markdown_render.rs`'s to test, and
//! how a page lays the labels out is the stylesheet's DOM tests', over `footnotes.markdown`.
//!
//! | ID | Test |
//! | --- | --- |
//! | FN1 | [`a_label_before_a_first_paragraph_takes_the_class`] |
//! | FN2 | [`a_label_before_any_other_first_block_takes_none`] |
//! | FN3 | [`footnotes_render_as_pulldown_cmark_writes_them`] |

use pulldown_cmark::Parser;
use wolf_core::markdown::parts::without_parts;
use wolf_core::markdown::{markdown_options, BlockHighlight};

/// [`wolf_core::markdown::render_body`] with the parts taken out: no test here is of the parts,
/// which `markdown_parts.rs` covers.
fn render_body(source: &str, code_highlights: &[Option<BlockHighlight>]) -> String {
    without_parts(&wolf_core::markdown::render_body(source, code_highlights))
}

/// The class the renderer opens a floating label with.
const BESIDE: &str = "wolf-beside-p";

/// The start of a footnote definition's start tag, as pulldown-cmark writes it.
const DEFINITION: &str = "<div class=\"footnote-definition\"";

/// The start of a footnote reference, as pulldown-cmark writes it.
const REFERENCE: &str = "<sup class=\"footnote-reference\">";

/// The start of a position marker, which no unit span or comment carries.
const POSITION_MARKER: &str = "<span class=\"wolf-src\" id=\"wl-";

/// A label of 104 letters, as `footnotes.markdown`'s long label, whose definition line is long
/// enough that a position marker stands between its label and its paragraph.
fn long_label() -> String {
    "november".repeat(13)
}

/// The byte offset in `body` just past the start tag of the definition whose `id` is `id`.
fn definition_at(body: &str, id: &str) -> Option<usize> {
    let tag = format!("{DEFINITION} id=\"{id}\">");
    body.find(&tag).map(|at| at + tag.len())
}

/// The sorted classes of the label `sup` of the definition whose `id` is `id`, and the markup
/// from that label's `</sup>` to the next `<p`; `None` when `body` holds no such definition or
/// label.
fn label(body: &str, id: &str) -> Option<(Vec<String>, String)> {
    let from = definition_at(body, id)?;
    let open = from + body[from..].find("<sup")?;
    let tag = &body[open..open + body[open..].find('>')?];
    let mut classes: Vec<String> = tag
        .split_once("class=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(list, _)| list.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    classes.sort();
    let close = open + body[open..].find("</sup>")? + "</sup>".len();
    let before = body[close..]
        .find("<p")
        .map_or("", |at| &body[close..close + at]);
    Some((classes, before.to_string()))
}

/// Each `(id, what)` row whose definition's label in `body` does not carry [`BESIDE`] when
/// `beside` holds, or carries it when it does not, with the label's classes. Panics as a premise
/// when a row's definition or label is not in `body`, so no row passes on a note that never
/// rendered.
fn wrong_labels(body: &str, rows: &[(&str, &str)], beside: bool) -> Vec<String> {
    rows.iter()
        .filter_map(|&(id, what)| {
            let (classes, _) = label(body, id).unwrap_or_else(|| {
                panic!(
                    "premise: the body holds no definition {id:?}, {what}, with a label `sup`, so \
                     its class cannot be read. Body {body:?}"
                )
            });
            (classes.iter().any(|class| class == BESIDE) != beside)
                .then(|| format!("{id:?}, {what}: the label's classes {classes:?}"))
        })
        .collect()
}

/// FN1. The label of each definition whose first block is a paragraph carries `wolf-beside-p`:
/// alone or before another paragraph, past the position marker a long label puts before it, past
/// an HTML block of comments alone, and in a quote or a list item.
#[test]
fn a_label_before_a_first_paragraph_takes_the_class() {
    let long = long_label();
    let source = format!(
        "A note of one line,[^one] one of two paragraphs,[^two] one with a long label,[^{long}]
one after a comment,[^comment] one in a quote[^quoted] and one in a list item.[^listed]

[^one]: alpha the note of one line.

[^two]: bravo the note's first paragraph.

    charlie the note's second paragraph.

[^{long}]: delta the note with the long label.

[^comment]: <!-- a note to the writer -->

    echo the note after a comment.

> [^quoted]: foxtrot the note in a quote.

- [^listed]: golf the note in a list item.
"
    );
    let body = render_body(&source, &[]);
    let (_, before) = label(&body, &long).unwrap_or_else(|| {
        panic!("premise: the body holds no definition with the long label. Body {body:?}")
    });
    assert!(
        before.contains(POSITION_MARKER),
        "premise: a position marker must stand between the long label's `</sup>` and its `<p`, so \
         this case is a label past a marker run; between them stands {before:?}"
    );
    let rows = [
        ("one", "a note of one line"),
        ("two", "a note of two paragraphs"),
        (
            long.as_str(),
            "a note whose long label puts a position marker before its paragraph",
        ),
        (
            "comment",
            "a note whose comment-only HTML block stands before its paragraph",
        ),
        ("quoted", "a note in a block quote"),
        ("listed", "a note in a list item"),
    ];
    let wrong = wrong_labels(&body, &rows, true);
    assert!(
        wrong.is_empty(),
        "each definition here opens with a paragraph, so its label must carry {BESIDE:?}, which \
         floats it beside that paragraph. A label without it stands on a line of its own; a \
         comment-only block missed means a comment was taken for the first block. Wrong labels:\n  \
         - {}\nBody {body:?}",
        wrong.join("\n  - ")
    );
}

/// FN2. No label carries `wolf-beside-p` when its definition's first block is anything but a
/// paragraph, raw HTML that is a paragraph of its own included, or when it holds no block.
#[test]
fn a_label_before_any_other_first_block_takes_none() {
    let source = "Notes open with a list,[^list] a quote,[^quote] a code block,[^code] a \
                  heading,[^heading] a rule,[^rule] a table,[^table] a raw div[^div] and a raw \
                  paragraph,[^rawp] and one holds no block.[^empty]

[^list]: - hotel the note's list item

[^quote]: > india the note's quote

[^code]:
    ```
    juliett the note's code
    ```

[^heading]: # kilo the note's heading

[^rule]: ---

    lima the note goes on below its rule.

[^table]: | mike the note's table | quebec |
    | --------------------- | ------ |
    | romeo | sierra |

[^div]: <div>tango the note's raw HTML</div>

[^empty]:

[^rawp]: <p>uniform a raw paragraph</p>
";
    let body = render_body(source, &[]);
    let rows = [
        ("list", "a note that opens with a list"),
        ("quote", "a note that opens with a quote"),
        ("code", "a note that opens with a fenced code block"),
        ("heading", "a note that opens with a heading"),
        (
            "rule",
            "a note that opens with a rule, a paragraph after it",
        ),
        ("table", "a note that opens with a table"),
        ("div", "a note that opens with a raw `div`"),
        ("rawp", "a note that opens with a raw `p`"),
        ("empty", "a note that holds no block"),
    ];
    let wrong = wrong_labels(&body, &rows, false);
    assert!(
        wrong.is_empty(),
        "no definition here opens with a Markdown paragraph, so no label may carry {BESIDE:?}: \
         each keeps a line of its own above its first block. A raw `div` or `p` classed means \
         raw HTML was taken for a paragraph; the rule's note classed means a paragraph after \
         the first block decided it; the empty note classed means a note no block decided. \
         Wrong labels:\n  - {}\nBody {body:?}",
        wrong.join("\n  - ")
    );
}

/// Each footnote fragment of `html`, in document order: every definition's start tag through
/// its label's `</sup>`, and every reference through its `</sup>`.
fn footnote_fragments(html: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = html;
    while let Some(at) = [DEFINITION, REFERENCE]
        .into_iter()
        .filter_map(|open| rest.find(open))
        .min()
    {
        let Some(len) = rest[at..].find("</sup>") else {
            break;
        };
        let end = at + len + "</sup>".len();
        found.push(rest[at..end].to_string());
        rest = &rest[end..];
    }
    found
}

/// FN3. Every footnote definition's start tag with its label, and every reference, is the
/// markup pulldown-cmark writes for the source, numbers and escaped labels included, once the
/// label's `wolf-beside-p` is removed.
#[test]
fn footnotes_render_as_pulldown_cmark_writes_them() {
    let source = "[^first]: alpha a definition before any reference to it.

Refs [^a&b] [^q\"t] [^it's] [^l<g] [^a&b] [^six] [^seven] [^eight] [^nine] [^ten] [^eleven]
and [^first].

[^a&b]: amp.

[^q\"t]: quote.

[^it's]: apostrophe.

[^l<g]: angle.

[^six]: bravo.

[^seven]: - charlie a list.

[^eight]: delta.

[^nine]: echo.

[^ten]: foxtrot.

[^eleven]: golf.
";
    let mut vanilla = String::new();
    pulldown_cmark::html::push_html(&mut vanilla, Parser::new_ext(source, markdown_options()));
    let want = footnote_fragments(&vanilla);
    let definitions = want.iter().filter(|f| f.starts_with(DEFINITION)).count();
    assert_eq!(
        definitions, 11,
        "premise: pulldown-cmark's render must hold the source's 11 definitions, so each is \
         compared; its fragments {want:?}"
    );
    for (what, needle) in [
        ("an escaped `&`", "&amp;"),
        ("an escaped `\"`", "&quot;"),
        ("an escaped `'`", "&#39;"),
        ("an escaped `<`", "&lt;"),
        ("a two-digit number", ">10<"),
    ] {
        assert!(
            want.iter().any(|fragment| fragment.contains(needle)),
            "premise: pulldown-cmark's footnote fragments must hold {what}, {needle:?}, so the \
             renderer's are compared on it; they are {want:?}"
        );
    }
    let body = render_body(source, &[]).replace(&format!(" {BESIDE}"), "");
    let found = footnote_fragments(&body);
    let first = want
        .iter()
        .zip(&found)
        .position(|(want, found)| want != found)
        .unwrap_or(want.len().min(found.len()));
    assert!(
        found == want,
        "the renderer's footnote markup, {BESIDE:?} removed, must be pulldown-cmark's, fragment \
         by fragment: it holds {} fragment(s) against pulldown-cmark's {}, and they first differ \
         at fragment {first}, the renderer's {:?} against {:?}. A differing number is a footnote \
         numbered out of pulldown-cmark's order; a differing `id` or `href` a label escaped \
         another way",
        found.len(),
        want.len(),
        found.get(first),
        want.get(first)
    );
}
