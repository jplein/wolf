//! Tests of a document's front matter in the preview: YAML between `---` lines, closed by `---`
//! or `...`, and TOML between `+++` lines, opening the document's first line after an optional
//! byte-order mark. Each renders exactly as the `yaml` or `toml` fence of its lines would, its
//! delimiters inside the block, and the rest of the document renders as it would after that
//! fence. `code_blocks` lists it first, and every source line through its closing delimiter maps
//! to its block. A document with no closing line, or a delimiter anywhere but its first line,
//! renders as plain Markdown.
//!
//! Pure: no Neovim. How Neovim highlights the block is `code_block_highlight.rs`'s, in wolf-ffi.
//!
//! A case that renders as its fence compares bodies with their position markers and unit tags
//! stripped, since the fence's two extra lines move every marker and unit tag after them. It
//! keeps the bodies' parts, so a document cut into parts otherwise than its fence differs.

use wolf_core::markdown::unit_key;
use wolf_core::{code_blocks, render_body};

/// The opening of a position marker span.
const MARKER_OPEN: &str = "<span class=\"wolf-src\"";

/// The close of a position marker span.
const MARKER_CLOSE: &str = "</span>";

/// `body` with every position marker span removed, leaving only the markup it is woven into.
fn strip_markers(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(at) = rest.find(MARKER_OPEN) {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let close = after
            .find(MARKER_CLOSE)
            .unwrap_or_else(|| panic!("a marker span must be closed by `</span>`: {after}"));
        rest = &after[close + MARKER_CLOSE.len()..];
    }
    out.push_str(rest);
    out
}

/// The opening of a unit tag's attribute on a leaf's own element.
const UNIT_OPEN: &str = " data-wolf-unit=\"";

/// `body` with every ` data-wolf-unit="…"` attribute removed, leaving the elements it tags.
fn strip_units(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(at) = rest.find(UNIT_OPEN) {
        out.push_str(&rest[..at]);
        let after = &rest[at + UNIT_OPEN.len()..];
        let close = after
            .find('"')
            .unwrap_or_else(|| panic!("a unit tag's attribute must be closed by `\"`: {after}"));
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// The first start tag in `body` that opens with `open`, such as `<pre`, through its `>`.
/// Panics when `body` holds none.
fn start_tag_of<'a>(body: &'a str, open: &str) -> &'a str {
    let at = body
        .find(open)
        .unwrap_or_else(|| panic!("the body holds no {open:?}: {body}"));
    let len = body[at..]
        .find('>')
        .unwrap_or_else(|| panic!("the {open:?} at {at} is never closed: {body}"));
    &body[at..=at + len]
}

/// The document that holds `front` in a fenced block of `lang` and then `rest`: what a document
/// of `front` then `rest` must render as. `front` gains a final `\n` when it has none, as the
/// fence's closing line needs one before it.
fn fence(lang: &str, front: &str, rest: &str) -> String {
    let front = if front.ends_with('\n') {
        front.to_string()
    } else {
        format!("{front}\n")
    };
    format!("```{lang}\n{front}```\n{rest}")
}

/// The run of position marker spans, and the whitespace between them, directly before the first
/// `tag` in `body`. Panics when `body` holds no `tag`.
fn marker_run_before<'a>(body: &'a str, tag: &str) -> &'a str {
    let at = body
        .find(tag)
        .unwrap_or_else(|| panic!("the body holds no {tag:?}: {body}"));
    let mut start = at;
    loop {
        let head = body[..start].trim_end();
        let Some(span) = head
            .strip_suffix(MARKER_CLOSE)
            .and_then(|open| open.rfind(MARKER_OPEN))
        else {
            break;
        };
        if head[span + 1..head.len() - MARKER_CLOSE.len()].contains('<') {
            break;
        }
        start = span;
    }
    &body[start..at]
}

/// Asserts that `source` renders, markers and unit tags stripped and parts kept, as [`fence`] of
/// `lang`, `front` and `rest` does, and that its body holds the `lang` block's start tag. `case`
/// names the fixture.
fn assert_renders_as_its_fence(case: &str, source: &str, lang: &str, front: &str, rest: &str) {
    let body = render_body(source, &[]);
    let fenced = render_body(&fence(lang, front, rest), &[]);
    let start_tag = format!("<pre><code class=\"language-{lang}\">");
    assert!(
        strip_units(&body).contains(&start_tag),
        "{case}: the body of {source:?} must hold {start_tag:?}, the front matter's block. A \
         body with no `<pre` read the front matter as Markdown; one with another class gave it \
         another language. Body: {body}"
    );
    let (body, fenced) = (
        strip_units(&strip_markers(&body)),
        strip_units(&strip_markers(&fenced)),
    );
    assert!(
        body == fenced,
        "{case}: the body of {source:?}, markers and unit tags stripped, must equal that of its \
         `{lang}` fence {:?}. A difference inside the `<pre>` is the block's text or language; \
         one after it is the rest of the document read otherwise than after the fence, and one \
         in the `wolf-part` tags is the document cut into other parts.\n front matter: \
         {body}\n fence:        {fenced}",
        fence(lang, front, rest)
    );
}

/// Asserts that `source` renders no code block and that `code_blocks` lists none.
fn assert_no_front_matter(case: &str, source: &str) {
    let body = render_body(source, &[]);
    assert!(
        !body.contains("<pre"),
        "{case}: {source:?} opens no front matter, so its body must hold no `<pre`; it holds one, \
         a block found where none is. Body: {body}"
    );
    let blocks = code_blocks(source);
    assert!(
        blocks.is_empty(),
        "{case}: {source:?} holds no code block, so `code_blocks` must list none; it lists {}: \
         {blocks:?}",
        blocks.len()
    );
}

#[test]
fn yaml_front_matter_renders_as_its_yaml_fence() {
    let front = "---\ntitle: Alpha\n# Alpha\n\nsummary: Lima.\n---\n";
    let rest = "# Beta\n\nLima.\n\nLima.\n";
    let fenced = render_body(&fence("yaml", front, rest), &[]);
    assert!(
        fenced.contains("id=\"beta\"") && fenced.contains("wolf-precedes-p"),
        "premise: the fence renders `# Beta` with the id \"beta\" and the first `Lima.` with \
         `wolf-precedes-p`, which a pass reading the front matter's `# Alpha` or its paragraphs \
         would change; holds id \"beta\": {}, holds `wolf-precedes-p`: {}. Body: {fenced}",
        fenced.contains("id=\"beta\""),
        fenced.contains("wolf-precedes-p")
    );
    let source = format!("{front}{rest}");
    assert_renders_as_its_fence("YAML", &source, "yaml", front, rest);
}

#[test]
fn toml_front_matter_renders_as_its_toml_fence() {
    let front = "+++\ntitle = \"x\"\n+++\n";
    let rest = "\nBody.\n";
    let source = format!("{front}{rest}");
    assert_renders_as_its_fence("TOML", &source, "toml", front, rest);
    // Read as Markdown, these lines make one paragraph, so their parts would be cut otherwise.
    let rest = "Body.\n";
    let source = format!("{front}{rest}");
    assert_renders_as_its_fence("TOML, no blank line after", &source, "toml", front, rest);
}

#[test]
fn code_blocks_lists_front_matter_first() {
    let source = "---\ntitle: a\n---\n\n```go\npackage main\n```\n";
    let found: Vec<(Option<String>, String)> = code_blocks(source)
        .into_iter()
        .map(|block| (block.lang, block.text))
        .collect();
    let want = vec![
        (Some("yaml".to_string()), "---\ntitle: a\n---\n".to_string()),
        (Some("go".to_string()), "package main\n".to_string()),
    ];
    assert_eq!(
        found, want,
        "`code_blocks` of {source:?} must list the front matter as a `yaml` block of its three \
         lines, then the `go` fence. The `go` block alone is the front matter left out; a `yaml` \
         block after it is the order wrong"
    );
}

#[test]
fn a_dot_line_closes_yaml_front_matter() {
    let front = "---\ntitle: a\n...\n";
    let rest = "# After\n";
    let source = format!("{front}{rest}");
    assert_renders_as_its_fence("closed by `...`", &source, "yaml", front, rest);
}

#[test]
fn a_byte_order_mark_precedes_front_matter() {
    let front = "---\ntitle: a\n---\n";
    let rest = "# After\n";
    let source = format!("\u{feff}{front}{rest}");
    assert_renders_as_its_fence("after a byte-order mark", &source, "yaml", front, rest);
    let blocks = code_blocks(&source);
    let text = blocks.first().map(|block| block.text.as_str());
    assert_eq!(
        text,
        Some(front),
        "the first block `code_blocks` lists for {source:?} must be the front matter's lines \
         without the byte-order mark; `None` is no block, a text starting U+FEFF is the mark \
         kept. Blocks: {blocks:?}"
    );
}

#[test]
fn front_matter_with_no_closing_line_renders_as_before() {
    let source = "---\ntitle: a\n\nBody.\n";
    assert_no_front_matter("no closing line", source);
    let body = strip_units(&render_body(source, &[]));
    assert!(
        body.contains("<hr />"),
        "{source:?}'s opening `---` must render as a thematic break, `<hr />`, as with no front \
         matter rule; it does not. Body: {body}"
    );
}

#[test]
fn a_blank_first_line_opens_no_front_matter() {
    assert_no_front_matter("a blank first line", "\n---\ntitle: a\n---\n");
}

#[test]
fn a_delimiter_after_the_first_line_opens_no_front_matter() {
    assert_no_front_matter("`---` after a heading", "# Title\n\n---\ntitle: a\n---\n");
}

#[test]
fn empty_front_matter_is_a_block_of_its_two_lines() {
    let front = "---\n---\n";
    assert_renders_as_its_fence("empty", front, "yaml", front, "");
}

#[test]
fn a_dash_line_inside_toml_front_matter_does_not_close_it() {
    let front = "+++\na = 1\n---\nb = 2\n+++\n";
    assert_renders_as_its_fence("TOML holding `---`", front, "toml", front, "");
}

#[test]
fn a_document_of_only_front_matter_renders_its_fence() {
    let source = "---\ntitle: a\n---";
    let fenced = "```yaml\n---\ntitle: a\n---\n```";
    let body = strip_units(&strip_markers(&render_body(source, &[])));
    let want = strip_units(&strip_markers(&render_body(fenced, &[])));
    assert!(
        body == want,
        "{source:?}, with no final newline, must render, markers and unit tags stripped, as \
         {fenced:?}, whose block's text ends in a newline. A block text ending `---</code>` is \
         the newline left out; no `<pre` is no front matter found.\n front matter: {body}\n \
         fence:        {want}"
    );
}

/// The front matter of four lines, then a heading on line 5.
const MAPPED: &str = "---\ntitle: a\nlayout: b\n---\n# After\n";

#[test]
fn front_matter_lines_map_to_its_block() {
    let body = render_body(MAPPED, &[]);
    let run = marker_run_before(&body, "<pre");
    let missing: Vec<String> = (1..=4)
        .map(|line| format!("id=\"wl-{line}-0\""))
        .filter(|id| !run.contains(id.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "every line of {MAPPED:?}'s front matter, 1 to 4, must put its marker directly before \
         the block's `<pre`; missing {missing:?}. All four missing is the block claiming no \
         line. Run before `<pre`: {run:?}\nBody: {body}"
    );
    let unit = format!("data-wolf-unit=\"1-4 {}\"", unit_key());
    let tag = start_tag_of(&body, "<pre");
    assert!(
        tag.contains(&unit),
        "the front matter's block of {MAPPED:?} must be tagged as the unit of lines 1 to 4, \
         {unit:?}; its start tag is {tag:?}, where no `data-wolf-unit` is the block left out of \
         the units and another range is its lines read otherwise. Body: {body}"
    );
}

#[test]
fn the_line_after_front_matter_maps_to_what_follows() {
    let body = render_body(MAPPED, &[]);
    let marker = "id=\"wl-5-0\"";
    let block_end = body
        .find("</pre>")
        .unwrap_or_else(|| panic!("{MAPPED:?} must render its front matter's block: {body}"));
    let at = body.find(marker);
    assert!(
        at.is_some_and(|at| at > block_end),
        "line 5 of {MAPPED:?}, `# After`, must put its marker {marker} after the block's \
         `</pre>` at {block_end}; it is at {at:?}, where `None` is no marker and an offset \
         before {block_end} is the block claiming the line. Body: {body}"
    );
    let run = marker_run_before(&body, "<h1");
    assert!(
        run.contains(marker),
        "line 5's marker {marker} must sit directly before the heading's `<h1`; the run \
         there is {run:?}. Body: {body}"
    );
    let unit = format!("data-wolf-unit=\"5-5 {}\"", unit_key());
    let tag = start_tag_of(&body, "<h1");
    assert!(
        tag.contains(&unit),
        "line 5 of {MAPPED:?}, `# After`, must be tagged as the unit of line 5 alone, {unit:?}; \
         its start tag is {tag:?}, where no `data-wolf-unit` is the heading left out of the \
         units and another range is its line numbered otherwise. Body: {body}"
    );
}
