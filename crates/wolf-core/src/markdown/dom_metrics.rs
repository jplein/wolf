//! The preview stylesheet's DOM-metric check: [`MEASURE_SCRIPT`] reads a loaded preview page's
//! laid-out blocks, computed styles, faces and colours, and [`check`] judges that reading
//! against the rules of `specs/markdown-stylesheet.md` for one stylesheet [`Fixture`], in the
//! theme the fixture names.
//!
//! Each front-end runs `MEASURE_SCRIPT` through its web view's call-async API, which awaits the
//! script's promise, in a preview page that has finished loading, and passes the string it
//! returns to `check`. The rules are written here once, for both front-ends; a front-end's test
//! asserts that `check` finds no violation.
//!
//! A fixture is Markdown that the page renders whole. What the rules cannot read from the page,
//! such as which paragraph is indented, is data in the fixture's expectation block, whose
//! grammar is [`Fixture::parse`]'s. So is the list of the page's top-level blocks, which
//! [`check`] compares before any rule, so that a page other than the fixture's is never judged.

use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;

use crate::markdown::PreviewTheme;

/// The script a front-end runs in a loaded preview page, as the body of an async function: it
/// awaits `document.fonts.ready`, then returns the page's metrics as a JSON string for
/// [`check`].
///
/// It walks the body's blocks in pre-order, ignoring the `.wolf-src` position markers and each
/// footnote definition's label, reading each part among the body's children as the blocks it
/// holds (specs/markdown-stylesheet.md#parts), and descending into block quotes, lists, list items
/// and footnote definitions. It reports each block's border box, margins, paddings, indent,
/// alignment, leading, face, first code element and line boxes, and the box of each superscript and
/// subscript whose nearest block it is, or for a table one of its cells, with whether it is a
/// footnote reference, whether a point at the centre of a link in one hits that link, or `null`
/// for none in the viewport, and the cell's tag, first word, border-box top, top border, top
/// padding and leading, or `null` for none. Of a footnote definition it reports the label's text
/// box, and the advance of a space in the face of the definition's first block when that is a
/// paragraph, which [`Rule::FootnoteLabels`] judges as
/// specs/markdown-stylesheet.md#footnote-labels says. It reports every declared face's
/// `FontFace` status beside `document.fonts.check()` at the face's own style and lowest weight,
/// since a page may use a family's style at one weight alone; the (first family, style) pairs
/// computed for elements holding text of their own, and as `scheme` whether the page renders in
/// its `light` or its `dark` colour scheme. It reports the root's `style` attribute; as the
/// body's `cellWidth` the advance of `0` in the body's computed font, which a canvas measures;
/// under `colours` each element [`COLOUR_READINGS`] names, its first on the page, or `null`, with
/// the computed properties that table reads, of the pseudo-element after `::` for a name that has
/// one; its list of elements and properties is that table's, re-typed. Under `links` it reports
/// each link's computed face, its parent's weight and style, its width, its characters, its client
/// rects, as `script` whether it lies in a superscript or a subscript, and as `hovered` whether the
/// pointer is over it, which only a front-end's test reads.
pub const MEASURE_SCRIPT: &str = r#"await document.fonts.ready;
const px = (value) => {
  const n = parseFloat(value);
  return Number.isFinite(n) ? n : null;
};
const unquote = (name) => name.trim().replace(/^["']|["']$/g, '');
const firstFamily = (stack) => unquote(stack.split(',')[0]);
const isBlock = (el) => {
  if (el.classList.contains('wolf-src')) {
    return false;
  }
  const display = getComputedStyle(el).display;
  return !display.startsWith('inline') && display !== 'none' && display !== 'contents';
};
const box = (el) => {
  const r = el.getBoundingClientRect();
  return { top: r.top, bottom: r.bottom, left: r.left, right: r.right };
};
const lineBoxes = (el) => {
  const range = document.createRange();
  range.selectNodeContents(el);
  const rects = Array.from(range.getClientRects())
    .filter((r) => r.width > 0 && r.height > 0)
    .sort((a, b) => a.top - b.top);
  const lines = [];
  for (const r of rects) {
    const middle = (r.top + r.bottom) / 2;
    const line = lines[lines.length - 1];
    if (line && middle >= line.top && middle <= line.bottom) {
      line.top = Math.min(line.top, r.top);
      line.bottom = Math.max(line.bottom, r.bottom);
      line.left = Math.min(line.left, r.left);
      line.right = Math.max(line.right, r.right);
    } else {
      lines.push({ top: r.top, bottom: r.bottom, left: r.left, right: r.right });
    }
  }
  return lines;
};
const advance = (style) => {
  const context = document.createElement('canvas').getContext('2d');
  context.font = [style.fontStyle, style.fontWeight, style.fontSize, style.fontFamily].join(' ');
  return context.measureText('0').width;
};
const cell = (el) => {
  const style = getComputedStyle(el);
  return {
    tag: el.tagName.toLowerCase(),
    label: el.textContent.trim().split(/\s+/)[0],
    top: box(el).top,
    borderTop: px(style.borderTopWidth),
    paddingTop: px(style.paddingTop),
    lineHeight: px(style.lineHeight),
  };
};
// A table's scripts are its cells', each with the cell that holds its line.
// See specs/markdown-stylesheet.md#superscript-leading
const scripts = (el) =>
  Array.from(el.querySelectorAll('sup, sub'))
    .map((script) => {
      let up = script.parentElement;
      while (up !== el && !isBlock(up)) {
        up = up.parentElement;
      }
      return [script, up];
    })
    .filter(([, up]) => up === el || (up.matches('th, td') && up.closest('table') === el))
    .map(([script, up]) => {
      const link = script.querySelector('a');
      let hit = null;
      if (link) {
        const r = link.getBoundingClientRect();
        const x = (r.left + r.right) / 2;
        const y = (r.top + r.bottom) / 2;
        if (x >= 0 && x < innerWidth && y >= 0 && y < innerHeight) {
          const at = document.elementFromPoint(x, y);
          hit = at !== null && link.contains(at);
        }
      }
      const reference = script.matches('sup.footnote-reference');
      return {
        tag: script.tagName.toLowerCase(),
        reference,
        ...box(script),
        hit,
        cell: up === el ? null : cell(up),
      };
    });
const LABEL = 'div.footnote-definition > sup.footnote-definition-label';
// A definition's label as its text's box, with a space's advance in its first block's face when
// that is a paragraph. See specs/markdown-stylesheet.md#footnote-labels
const note = (el) => {
  const label = Array.from(el.children).find((child) => child.matches(LABEL));
  if (!label) {
    return null;
  }
  const glyphs = document.createRange();
  glyphs.selectNodeContents(label);
  const first = Array.from(el.children).find((child) => child !== label && isBlock(child));
  let space = null;
  if (first && first.tagName === 'P') {
    const style = getComputedStyle(first);
    const canvas = document.createElement('canvas').getContext('2d');
    canvas.font = [style.fontStyle, style.fontWeight, style.fontSize, style.fontFamily].join(' ');
    space = canvas.measureText(' ').width;
  }
  return { ...box(glyphs), space };
};
const CONTAINERS = 'blockquote, ul, ol, li, div.footnote-definition';
const opening = document.body.firstChild;
const key = opening && opening.nodeType === Node.ELEMENT_NODE
  ? opening.getAttribute('data-wolf-key')
  : null;
// A part among the body's children is read as the blocks it holds, which are the page's.
// See specs/markdown-stylesheet.md#tests
const isPart = (el) =>
  el.parentNode === document.body &&
  el.localName === 'wolf-part' &&
  el.getAttribute('data-wolf-part') === key;
const blocks = [];
const walk = (parentElement, parent) => {
  for (const el of parentElement.children) {
    if (isPart(el)) {
      walk(el, parent);
      continue;
    }
    // A floated label computes as a block, and is read as its definition's note.
    if (!isBlock(el) || el.matches(LABEL)) {
      continue;
    }
    const tag = el.tagName.toLowerCase();
    const style = getComputedStyle(el);
    const index = blocks.length;
    const code = el.querySelector('code');
    const codeStyle = code && getComputedStyle(code);
    blocks.push({
      parent,
      path: (parent === null ? 'body' : blocks[parent].path) + '>' + tag,
      tag,
      classes: Array.from(el.classList),
      label: el.textContent.trim().split(/\s+/)[0],
      ...box(el),
      marginTop: px(style.marginTop),
      marginBottom: px(style.marginBottom),
      paddingTop: px(style.paddingTop),
      paddingBottom: px(style.paddingBottom),
      borderTop: px(style.borderTopWidth),
      textIndent: px(style.textIndent),
      textAlign: style.textAlign,
      lineHeight: px(style.lineHeight),
      fontSize: px(style.fontSize),
      fontFamily: firstFamily(style.fontFamily),
      fontStyle: style.fontStyle,
      fontWeight: px(style.fontWeight),
      rows: tag === 'table' ? el.rows.length : null,
      code: code
        ? {
            ...box(code),
            fontSize: px(codeStyle.fontSize),
            fontFamily: firstFamily(codeStyle.fontFamily),
            fontStyle: codeStyle.fontStyle,
          }
        : null,
      lines: Array.from(el.children).some(isBlock) ? null : lineBoxes(el),
      scripts: scripts(el),
      note: note(el),
    });
    if (el.matches(CONTAINERS)) {
      walk(el, index);
    }
  }
};
walk(document.body, null);
const used = new Map();
for (const el of document.body.querySelectorAll('*')) {
  const text = Array.from(el.childNodes).some(
    (n) => n.nodeType === Node.TEXT_NODE && n.data.trim() !== '',
  );
  if (text) {
    const style = getComputedStyle(el);
    const family = firstFamily(style.fontFamily);
    used.set(family + '\n' + style.fontStyle, { family, style: style.fontStyle });
  }
}
const faces = [];
document.fonts.forEach((face) => {
  const family = unquote(face.family);
  faces.push({
    family,
    style: face.style,
    status: face.status,
    check: document.fonts.check(
      face.style + ' ' + face.weight.split(' ')[0] + ' 16px "' + family + '"',
    ),
  });
});
const root = getComputedStyle(document.documentElement);
const body = getComputedStyle(document.body);
const bodyBox = box(document.body);
const colours = {};
for (const [name, prop] of [
  ['root', 'colorScheme'],
  ['body', 'color'],
  ['body', 'backgroundColor'],
  ['h1', 'color'],
  ['h2', 'color'],
  ['h3', 'color'],
  ['h4', 'color'],
  ['h5', 'color'],
  ['h6', 'color'],
  ['a', 'color'],
  ['code', 'color'],
  ['code', 'backgroundColor'],
  ['pre', 'backgroundColor'],
  ['blockquote', 'color'],
  ['th', 'borderTopColor'],
  ['th', 'backgroundColor'],
  ['td', 'borderTopColor'],
  ['hr', 'borderTopColor'],
  ['p::highlight(wolf-search)', 'color'],
  ['p::highlight(wolf-search)', 'backgroundColor'],
  ['p::highlight(wolf-cur-search)', 'color'],
  ['p::highlight(wolf-cur-search)', 'backgroundColor'],
]) {
  // A name with `::` reads its element's pseudo-element, keyed by the whole name.
  const [selector, pseudo] = name.split('::');
  const el = selector === 'root'
    ? document.documentElement
    : selector === 'body'
      ? document.body
      : document.querySelector(selector === 'code' ? ':not(pre) > code' : selector);
  if (!(name in colours)) {
    colours[name] = el ? {} : null;
  }
  if (el) {
    colours[name][prop] = getComputedStyle(el, pseudo ? '::' + pseudo : null)[prop];
  }
}
const links = Array.from(document.body.querySelectorAll('a')).map((el) => {
  const style = getComputedStyle(el);
  const parent = getComputedStyle(el.parentElement);
  return {
    color: style.color,
    backgroundColor: style.backgroundColor,
    fontWeight: px(style.fontWeight),
    fontStyle: style.fontStyle,
    textDecorationLine: style.textDecorationLine,
    textDecorationStyle: style.textDecorationStyle,
    textDecorationColor: style.textDecorationColor,
    parentWeight: px(parent.fontWeight),
    parentStyle: parent.fontStyle,
    width: el.getBoundingClientRect().width,
    chars: Array.from(el.textContent).length,
    rects: el.getClientRects().length,
    script: el.closest('sup, sub') !== null,
    hovered: el.matches(':hover'),
  };
});
return JSON.stringify({
  root: {
    top: box(document.documentElement).top,
    paddingTop: px(root.paddingTop),
    style: document.documentElement.getAttribute('style') ?? '',
  },
  body: {
    top: bodyBox.top,
    bottom: bodyBox.bottom,
    paddingTop: px(body.paddingTop),
    paddingBottom: px(body.paddingBottom),
    cellWidth: advance(body),
    background: body.backgroundColor,
    color: body.color,
  },
  blocks,
  faces,
  used: Array.from(used.values()),
  scheme: matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark',
  colours,
  links,
});
"#;

/// The baseline grid's unit, the spec's B, in Traditional and Modern.
pub const BASELINE_PX: f64 = 24.0;

/// The custom property of a page's root that carries the editor's font size, Manuscript's for
/// every element.
pub const EDITOR_FONT_SIZE: &str = "--wolf-editor-font-size";

/// The custom property of a page's root that carries the editor's cell height, Manuscript's B.
pub const EDITOR_CELL_HEIGHT: &str = "--wolf-editor-cell-height";

/// Manuscript's font size on a page whose root carries no [`EDITOR_FONT_SIZE`]. Re-typed from
/// `themes/manuscript.css`, never read from it.
pub const MANUSCRIPT_FONT_SIZE_PX: f64 = 14.0;

/// Manuscript's B on a page whose root carries no [`EDITOR_CELL_HEIGHT`]. Re-typed from
/// `themes/manuscript.css`, never read from it.
pub const MANUSCRIPT_CELL_HEIGHT_PX: f64 = 25.0;

/// The family Manuscript sets every element in.
const MANUSCRIPT_FAMILY: &str = "iA Writer Mono S";

/// The math face's family, which every theme's head inlines and its math elements use.
const MATH_FAMILY: &str = "Latin Modern Math";

/// The text faces `theme`'s head inlines, as (family, style): each must be loaded from its
/// bundled file wherever a page uses it.
#[must_use]
pub fn bundled_faces(theme: PreviewTheme) -> &'static [(&'static str, &'static str)] {
    match theme {
        PreviewTheme::Traditional => &[
            ("Source Serif 4", "normal"),
            ("Source Serif 4", "italic"),
            ("Source Sans 3", "normal"),
            ("Source Sans 3", "italic"),
            ("Source Code Pro", "normal"),
            ("Source Code Pro", "italic"),
        ],
        PreviewTheme::Modern => &[
            ("Source Sans 3", "normal"),
            ("Source Sans 3", "italic"),
            ("Source Code Pro", "normal"),
            ("Source Code Pro", "italic"),
        ],
        PreviewTheme::Manuscript => &[(MANUSCRIPT_FAMILY, "normal"), (MANUSCRIPT_FAMILY, "italic")],
    }
}

/// How far apart two positions may read and still be equal: below WebKit's 1/64 px layout
/// unit, so a fractional shift from a grown line is never excused.
const TOLERANCE_PX: f64 = 0.01;

/// How far a scene marker's line may sit from its block's centre: well under the 12 px an
/// indent would move it.
const CENTRE_TOLERANCE_PX: f64 = 1.0;

/// How far from a whole number of cells a Manuscript indent may read: a hundredth of a cell, far
/// under the half cell that an indent of a fraction of cells leaves.
const CELL_TOLERANCE: f64 = 0.01;

/// How far the gap after a footnote definition's label may read from the advance of a space in
/// the face beside it: the gap is a length in `em`, which meets the face's advance only roughly.
const GAP_TOLERANCE_PX: f64 = 1.0;

/// The opening line of a fixture's expectation block, trimmed.
const EXPECT_OPEN: &str = "<!-- expect";

/// The closing line of a fixture's expectation block, trimmed.
const EXPECT_CLOSE: &str = "-->";

/// The expectation-block word that declares the tags of the page's top-level blocks, in order.
const BLOCKS: &str = "blocks";

/// The expectation-block word that names the theme the page renders in.
const THEME: &str = "theme";

/// The expectation-block word that asks for every bundled face to be used.
const EVERY_FACE: &str = "every-face";

/// The expectation-block word that asks for every element [`COLOUR_READINGS`] names to be on
/// the page.
const EVERY_COLOUR: &str = "every-colour";

/// Each colour [`Rule::Colours`] judges: the element as [`MEASURE_SCRIPT`] names it under
/// `colours`, its computed style property, and the custom property of the page's root that gives
/// it.
const COLOUR_READINGS: [(&str, &str, &str); 22] = [
    ("root", "colorScheme", "--wolf-color-scheme"),
    ("body", "color", "--wolf-normal-fg"),
    ("body", "backgroundColor", "--wolf-normal-bg"),
    ("h1", "color", "--wolf-h1"),
    ("h2", "color", "--wolf-h2"),
    ("h3", "color", "--wolf-h3"),
    ("h4", "color", "--wolf-h4"),
    ("h5", "color", "--wolf-h5"),
    ("h6", "color", "--wolf-h6"),
    ("a", "color", "--wolf-link"),
    ("code", "color", "--wolf-code-fg"),
    ("code", "backgroundColor", "--wolf-code-bg"),
    ("pre", "backgroundColor", "--wolf-pre-bg"),
    ("blockquote", "color", "--wolf-quote"),
    ("th", "borderTopColor", "--wolf-rule"),
    ("th", "backgroundColor", "--wolf-th-bg"),
    ("td", "borderTopColor", "--wolf-rule"),
    ("hr", "borderTopColor", "--wolf-rule"),
    ("p::highlight(wolf-search)", "color", "--wolf-search-fg"),
    (
        "p::highlight(wolf-search)",
        "backgroundColor",
        "--wolf-search-bg",
    ),
    (
        "p::highlight(wolf-cur-search)",
        "color",
        "--wolf-cur-search-fg",
    ),
    (
        "p::highlight(wolf-cur-search)",
        "backgroundColor",
        "--wolf-cur-search-bg",
    ),
];

/// Each custom property's value in the theme's dark and light palettes, as WebKit computes it:
/// what a page whose root carries none of them shows. Re-typed from `themes/default.css`, never
/// read from it. A link's underline is in its own colour there, `currentcolor`.
const PALETTE: [(&str, &str, &str); 24] = [
    ("--wolf-color-scheme", "light dark", "light dark"),
    ("--wolf-normal-fg", "rgb(212, 212, 212)", "rgb(31, 31, 31)"),
    ("--wolf-normal-bg", "rgb(27, 27, 27)", "rgb(244, 244, 244)"),
    ("--wolf-h1", "rgb(255, 255, 255)", "rgb(17, 17, 17)"),
    ("--wolf-h2", "rgb(255, 255, 255)", "rgb(17, 17, 17)"),
    ("--wolf-h3", "rgb(255, 255, 255)", "rgb(17, 17, 17)"),
    ("--wolf-h4", "rgb(255, 255, 255)", "rgb(17, 17, 17)"),
    ("--wolf-h5", "rgb(255, 255, 255)", "rgb(17, 17, 17)"),
    ("--wolf-h6", "rgb(255, 255, 255)", "rgb(17, 17, 17)"),
    ("--wolf-link", "rgb(78, 161, 255)", "rgb(9, 105, 218)"),
    ("--wolf-link-bg", "rgba(0, 0, 0, 0)", "rgba(0, 0, 0, 0)"),
    ("--wolf-link-decoration-line", "underline", "underline"),
    ("--wolf-link-decoration-style", "solid", "solid"),
    (
        "--wolf-link-decoration-color",
        "rgb(78, 161, 255)",
        "rgb(9, 105, 218)",
    ),
    ("--wolf-code-fg", "rgb(230, 230, 230)", "rgb(31, 31, 31)"),
    ("--wolf-code-bg", "rgb(43, 43, 43)", "rgb(232, 232, 232)"),
    ("--wolf-pre-bg", "rgb(37, 37, 37)", "rgb(255, 255, 255)"),
    ("--wolf-quote", "rgb(168, 168, 168)", "rgb(101, 101, 101)"),
    ("--wolf-rule", "rgb(58, 58, 58)", "rgb(208, 208, 208)"),
    ("--wolf-th-bg", "rgb(38, 38, 38)", "rgb(234, 234, 234)"),
    ("--wolf-search-fg", "rgb(212, 212, 212)", "rgb(31, 31, 31)"),
    ("--wolf-search-bg", "rgb(78, 51, 23)", "rgb(249, 243, 195)"),
    (
        "--wolf-cur-search-fg",
        "rgb(212, 212, 212)",
        "rgb(31, 31, 31)",
    ),
    (
        "--wolf-cur-search-bg",
        "rgb(150, 90, 13)",
        "rgb(253, 224, 152)",
    ),
];

/// What a fixture's expectation block says of one paragraph.
#[derive(Clone, Copy, Debug, Default)]
struct Marks {
    /// The paragraph has a first-line indent.
    indent: bool,
    /// The paragraph has no bottom margin, and the next sibling sits on its bottom edge.
    tight: bool,
    /// The paragraph is a centred scene marker on one line.
    centred: bool,
}

/// A stylesheet fixture: Markdown that a front-end's DOM test renders whole, and what its
/// expectation block says that the page alone cannot.
#[derive(Clone, Debug)]
pub struct Fixture {
    source: String,
    theme: PreviewTheme,
    blocks: Vec<String>,
    every_face: bool,
    every_colour: bool,
    marks: BTreeMap<String, Marks>,
}

impl Fixture {
    /// Parses a fixture's text.
    ///
    /// The text holds one expectation block: a line that reads `<!-- expect` and a later one
    /// that reads `-->`, each trimmed. It is an HTML comment, which the renderer treats as no
    /// block. Each non-blank line between is `blocks` followed by the tag of each top-level block
    /// the page renders, in order; `theme` followed by the [`PreviewTheme::name`] of the theme the
    /// page renders in, which is Traditional when the block names none; `every-face`, which asks
    /// that the page use every face [`bundled_faces`] gives its theme; `every-colour`, which asks
    /// that it hold every element [`COLOUR_READINGS`] names; or a paragraph's label, the first
    /// word of its text, followed by one or more of `indent`, `tight` and `centred`. A paragraph
    /// the block does not name is expected to have none of them. A text with no `blocks` line, an
    /// unknown word, a label, `blocks`, `theme`, `every-face` or `every-colour` given twice, a word
    /// after either of the last two, `blocks` or a label with no word after it, `theme` with no
    /// theme's name after it or a word after the name, a second block or an unclosed one is an
    /// error naming it.
    pub fn parse(text: &str) -> Result<Fixture, String> {
        let mut fixture = Fixture {
            source: text.to_string(),
            theme: PreviewTheme::Traditional,
            blocks: Vec::new(),
            every_face: false,
            every_colour: false,
            marks: BTreeMap::new(),
        };
        let mut seen_block = false;
        let mut seen_theme = false;
        let mut open = false;
        for line in text.lines() {
            let line = line.trim();
            if !open {
                if line == EXPECT_OPEN {
                    if seen_block {
                        return Err("a second expectation block".to_string());
                    }
                    seen_block = true;
                    open = true;
                }
                continue;
            }
            if line == EXPECT_CLOSE {
                open = false;
                continue;
            }
            let mut words = line.split_whitespace();
            let Some(first) = words.next() else {
                continue;
            };
            if first == BLOCKS {
                if !fixture.blocks.is_empty() {
                    return Err(format!("`{BLOCKS}` given twice"));
                }
                let tags: Vec<String> = words.map(str::to_string).collect();
                if tags.is_empty() {
                    return Err(format!("`{BLOCKS}` with no tag after it"));
                }
                fixture.blocks = tags;
                continue;
            }
            if first == THEME {
                if seen_theme {
                    return Err(format!("`{THEME}` given twice"));
                }
                let Some(name) = words.next() else {
                    return Err(format!("`{THEME}` with no theme's name after it"));
                };
                let named = PreviewTheme::ALL
                    .into_iter()
                    .find(|theme| theme.name() == name);
                let Some(theme) = named else {
                    return Err(format!("the unknown theme `{name}`"));
                };
                if let Some(word) = words.next() {
                    return Err(format!("the word `{word}` after `{THEME} {name}`"));
                }
                seen_theme = true;
                fixture.theme = theme;
                continue;
            }
            if first == EVERY_FACE {
                if fixture.every_face {
                    return Err(format!("`{EVERY_FACE}` given twice"));
                }
                if let Some(word) = words.next() {
                    return Err(format!("the word `{word}` after `{EVERY_FACE}`"));
                }
                fixture.every_face = true;
                continue;
            }
            if first == EVERY_COLOUR {
                if fixture.every_colour {
                    return Err(format!("`{EVERY_COLOUR}` given twice"));
                }
                if let Some(word) = words.next() {
                    return Err(format!("the word `{word}` after `{EVERY_COLOUR}`"));
                }
                fixture.every_colour = true;
                continue;
            }
            if fixture.marks.contains_key(first) {
                return Err(format!("the label `{first}` given twice"));
            }
            let mut marks = Marks::default();
            let mut any = false;
            for word in words {
                match word {
                    "indent" => marks.indent = true,
                    "tight" => marks.tight = true,
                    "centred" => marks.centred = true,
                    _ => return Err(format!("the unknown word `{word}` for the label `{first}`")),
                }
                any = true;
            }
            if !any {
                return Err(format!("the label `{first}` with no word after it"));
            }
            fixture.marks.insert(first.to_string(), marks);
        }
        if open {
            return Err(format!(
                "an expectation block with no closing `{EXPECT_CLOSE}`"
            ));
        }
        if fixture.blocks.is_empty() {
            return Err(format!(
                "no `{BLOCKS}` line: a fixture declares the top-level blocks its page renders"
            ));
        }
        Ok(fixture)
    }

    /// The fixture's whole text, the expectation block included: what the page renders.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The theme the fixture's page renders in.
    pub fn theme(&self) -> PreviewTheme {
        self.theme
    }

    /// Whether the fixture asks that its page use every face [`bundled_faces`] gives its theme.
    pub fn every_face(&self) -> bool {
        self.every_face
    }

    /// Whether the fixture asks that its page hold every element [`COLOUR_READINGS`] names.
    pub fn every_colour(&self) -> bool {
        self.every_colour
    }
}

/// A section of `specs/markdown-stylesheet.md`, which a [`Violation`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rule {
    /// § Baseline grid: block edges on the 24 px grid, the heading and paragraph table, and the
    /// line above each heading.
    BaselineGrid,
    /// § Paragraphs: no space between regular paragraphs, and which of them are indented.
    Paragraphs,
    /// § Scene breaks: centred scene markers, and the blank line after a scene end.
    SceneBreaks,
    /// § Border compensation: the 24 px rule box and the table's 48N + 1 height.
    BorderCompensation,
    /// § Inline code leading: a line carrying inline code keeps the body's line height.
    InlineCodeLeading,
    /// § Superscript leading: a line holding a superscript or subscript keeps its block's line
    /// height, each one's box stands inside its line outside a heading, and a point at the centre
    /// of a link in one hits the link.
    SuperscriptLeading,
    /// § Footnote labels: a footnote definition's label at its left edge, beside the first line
    /// of a first paragraph, where a reference stands in its line and a space before the text,
    /// with the paragraph's later lines at the edge; or a line of its own, one B tall, before any
    /// other first block or none.
    FootnoteLabels,
    /// § Edge rules: an unpadded body, with its first and last blocks flush with its edges.
    EdgeRules,
    /// § Faces: each block's family and weight, and each bundled face the page uses loaded.
    Faces,
    /// § Colours: each coloured element in its root custom property's colour, or its palette's,
    /// and each link in the face they give it.
    Colours,
    /// § Modern: Modern's faces, its zero indents and the line after each regular paragraph.
    Modern,
    /// § Manuscript: Manuscript's face for every element, its lines of the editor's cell height,
    /// its whole-line margins, paddings and heights, its indent of whole cells, and a cell for
    /// each character of a link outside a superscript or a subscript.
    Manuscript,
}

impl Rule {
    /// The rule's section of the spec, as a root-relative path and anchor.
    pub fn anchor(self) -> &'static str {
        match self {
            Rule::BaselineGrid => "specs/markdown-stylesheet.md#baseline-grid",
            Rule::Paragraphs => "specs/markdown-stylesheet.md#paragraphs",
            Rule::SceneBreaks => "specs/markdown-stylesheet.md#scene-breaks",
            Rule::BorderCompensation => "specs/markdown-stylesheet.md#border-compensation",
            Rule::InlineCodeLeading => "specs/markdown-stylesheet.md#inline-code-leading",
            Rule::SuperscriptLeading => "specs/markdown-stylesheet.md#superscript-leading",
            Rule::FootnoteLabels => "specs/markdown-stylesheet.md#footnote-labels",
            Rule::EdgeRules => "specs/markdown-stylesheet.md#edge-rules",
            Rule::Faces => "specs/markdown-stylesheet.md#faces",
            Rule::Colours => "specs/markdown-stylesheet.md#colours",
            Rule::Modern => "specs/markdown-stylesheet.md#modern",
            Rule::Manuscript => "specs/markdown-stylesheet.md#manuscript",
        }
    }
}

/// One comparison of a page's metrics that a rule fails.
#[derive(Clone, Debug, PartialEq)]
pub struct Violation {
    /// The spec section the comparison belongs to.
    pub rule: Rule,
    /// What failed it: a block as `<path> #<index> "<label>"`, a table cell as its table's name
    /// followed by ` > <tag> "<label>"`, `body` for the page, or a face as `<family> <style>`.
    pub block: String,
    /// The value read and the value the rule wants.
    pub detail: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.rule.anchor(), self.block, self.detail)
    }
}

/// Why [`check`] could not judge a page.
#[derive(Debug)]
pub enum CheckError {
    /// The metrics are not [`MEASURE_SCRIPT`]'s JSON.
    Metrics(serde_json::Error),
    /// The page's top-level blocks are not the ones the fixture declares, so the page is not the
    /// fixture's, as with an empty body, a wrapper that is no part or a missing block, which may
    /// break no rule.
    Blocks {
        /// The tags the fixture's `blocks` line declares, in order.
        declared: Vec<String>,
        /// The tags of the page's top-level blocks, in order.
        read: Vec<String>,
    },
    /// An expectation's label is the label of `matches` paragraphs, not of exactly one.
    Label {
        /// The expectation's label.
        label: String,
        /// How many paragraphs carry the label.
        matches: usize,
    },
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CheckError::Metrics(e) => write!(f, "the metrics are not the script's JSON: {e}"),
            CheckError::Blocks { declared, read } => write!(
                f,
                "the page's top-level blocks read {read:?}, and the fixture declares \
                 {declared:?}"
            ),
            CheckError::Label { label, matches } => write!(
                f,
                "the expectation for `{label}` must name exactly one paragraph, and names \
                 {matches}"
            ),
        }
    }
}

impl std::error::Error for CheckError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CheckError::Metrics(e) => Some(e),
            CheckError::Blocks { .. } | CheckError::Label { .. } => None,
        }
    }
}

// `deserialize_with` makes each `Option` key required, so a key the script dropped is an error.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metrics {
    root: Root,
    body: Body,
    blocks: Vec<Block>,
    faces: Vec<Face>,
    used: Vec<Used>,
    scheme: String,
    colours: BTreeMap<String, Option<BTreeMap<String, String>>>,
    links: Vec<Link>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Link {
    color: String,
    background_color: String,
    #[serde(deserialize_with = "Option::deserialize")]
    font_weight: Option<f64>,
    font_style: String,
    text_decoration_line: String,
    text_decoration_style: String,
    text_decoration_color: String,
    #[serde(deserialize_with = "Option::deserialize")]
    parent_weight: Option<f64>,
    parent_style: String,
    width: f64,
    chars: u32,
    rects: u32,
    script: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Root {
    top: f64,
    #[serde(deserialize_with = "Option::deserialize")]
    padding_top: Option<f64>,
    style: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Body {
    top: f64,
    bottom: f64,
    #[serde(deserialize_with = "Option::deserialize")]
    padding_top: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    padding_bottom: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    cell_width: Option<f64>,
}

#[derive(Deserialize)]
struct Rect {
    top: f64,
    bottom: f64,
    left: f64,
    right: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Code {
    #[serde(flatten)]
    rect: Rect,
    #[serde(deserialize_with = "Option::deserialize")]
    font_size: Option<f64>,
    font_family: String,
}

#[derive(Deserialize)]
struct Script {
    tag: String,
    reference: bool,
    #[serde(flatten)]
    rect: Rect,
    #[serde(deserialize_with = "Option::deserialize")]
    hit: Option<bool>,
    #[serde(deserialize_with = "Option::deserialize")]
    cell: Option<Cell>,
}

/// The table cell that holds a table's superscript or subscript: its tag, the first word of its
/// text, the top of its border box, and its top border, top padding and leading.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cell {
    tag: String,
    label: String,
    top: f64,
    #[serde(deserialize_with = "Option::deserialize")]
    border_top: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    padding_top: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    line_height: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Block {
    #[serde(deserialize_with = "Option::deserialize")]
    parent: Option<usize>,
    path: String,
    tag: String,
    classes: Vec<String>,
    label: String,
    #[serde(flatten)]
    rect: Rect,
    #[serde(deserialize_with = "Option::deserialize")]
    margin_top: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    margin_bottom: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    padding_top: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    padding_bottom: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    border_top: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    text_indent: Option<f64>,
    text_align: String,
    #[serde(deserialize_with = "Option::deserialize")]
    line_height: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    font_size: Option<f64>,
    font_family: String,
    #[serde(deserialize_with = "Option::deserialize")]
    font_weight: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    rows: Option<usize>,
    #[serde(deserialize_with = "Option::deserialize")]
    code: Option<Code>,
    #[serde(deserialize_with = "Option::deserialize")]
    lines: Option<Vec<Rect>>,
    scripts: Vec<Script>,
    #[serde(deserialize_with = "Option::deserialize")]
    note: Option<Note>,
}

/// A footnote definition's label: its text's box, and the advance of a space in the face of the
/// definition's first block when that is a paragraph.
#[derive(Deserialize)]
struct Note {
    #[serde(flatten)]
    rect: Rect,
    #[serde(deserialize_with = "Option::deserialize")]
    space: Option<f64>,
}

impl Block {
    fn is_heading(&self) -> bool {
        matches!(self.tag.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
    }

    fn is_scene_paragraph(&self) -> bool {
        self.classes
            .iter()
            .any(|c| c == "wolf-scene-marker" || c == "wolf-scene-end")
    }
}

#[derive(Deserialize)]
struct Face {
    family: String,
    style: String,
    status: String,
    check: bool,
}

#[derive(Deserialize)]
struct Used {
    family: String,
    style: String,
}

/// What a theme's rules want of a page: the values its comparisons hold the readings to.
#[derive(Clone, Copy, Debug)]
struct Wants {
    /// The theme the page renders in.
    theme: PreviewTheme,
    /// B, the grid's line.
    line: f64,
    /// The font size of a paragraph, and under Manuscript of every element.
    size: f64,
    /// The family of a paragraph or a list item, and under Manuscript of every element.
    body: &'static str,
    /// The family and the weight of a heading.
    heading: (&'static str, f64),
    /// The family of a code element.
    code: &'static str,
    /// How many lines a table row takes.
    row_lines: f64,
}

impl Wants {
    /// What `theme` wants of a page whose root's `style` attribute is `root`: under Manuscript,
    /// the editor's cells the root carries, or the defaults where it carries none.
    fn of(theme: PreviewTheme, root: &str) -> Wants {
        let traditional = Wants {
            theme,
            line: BASELINE_PX,
            size: 16.0,
            body: "Source Serif 4",
            heading: ("Source Sans 3", 600.0),
            code: "Source Code Pro",
            row_lines: 2.0,
        };
        match theme {
            PreviewTheme::Traditional => traditional,
            PreviewTheme::Modern => Wants {
                body: "Source Sans 3",
                ..traditional
            },
            PreviewTheme::Manuscript => Wants {
                line: root_px(root, EDITOR_CELL_HEIGHT).unwrap_or(MANUSCRIPT_CELL_HEIGHT_PX),
                size: root_px(root, EDITOR_FONT_SIZE).unwrap_or(MANUSCRIPT_FONT_SIZE_PX),
                body: MANUSCRIPT_FAMILY,
                heading: (MANUSCRIPT_FAMILY, 700.0),
                code: MANUSCRIPT_FAMILY,
                row_lines: 1.0,
                ..traditional
            },
        }
    }

    /// The section a comparison of `rule` cites: the theme's own where it sets what the
    /// comparison wants, else `rule`'s.
    fn section(&self, rule: Rule) -> Rule {
        match (self.theme, rule) {
            (PreviewTheme::Modern, Rule::Faces | Rule::Paragraphs) => Rule::Modern,
            (
                PreviewTheme::Manuscript,
                Rule::BaselineGrid | Rule::Faces | Rule::BorderCompensation,
            ) => Rule::Manuscript,
            _ => rule,
        }
    }

    /// Whether `v` is a whole number of lines.
    fn on_grid(&self, v: f64) -> bool {
        (v - self.line * (v / self.line).round()).abs() <= TOLERANCE_PX
    }

    /// A heading's row of the spec's table: font size, line height, margin top, margin bottom.
    /// Manuscript's headings are body size, on one line with a line above and below.
    fn heading_row(&self, tag: &str) -> Option<[f64; 4]> {
        let row = match tag {
            "h1" => [32.0, 48.0, 24.0, 24.0],
            "h2" => [24.0, 48.0, 24.0, 24.0],
            "h3" => [20.0, 24.0, 24.0, 24.0],
            "h4" => [18.0, 24.0, 24.0, 24.0],
            "h5" => [16.0, 24.0, 24.0, 24.0],
            "h6" => [14.0, 24.0, 24.0, 24.0],
            _ => return None,
        };
        Some(match self.theme {
            PreviewTheme::Manuscript => [self.size, self.line, self.line, self.line],
            _ => row,
        })
    }
}

/// The value that the declaration of `property` in `style`, a root's `style` attribute, gives, if
/// it gives one.
fn root_value<'a>(style: &'a str, property: &str) -> Option<&'a str> {
    style
        .split(';')
        .filter_map(|declaration| declaration.split_once(':'))
        .find(|(name, _)| name.trim() == property)
        .map(|(_, value)| value.trim())
}

/// The px length that the declaration of `property` in `style`, a root's `style` attribute,
/// gives, if it gives one.
fn root_px(style: &str, property: &str) -> Option<f64> {
    root_value(style, property)?
        .strip_suffix("px")?
        .trim()
        .parse()
        .ok()
}

fn eq(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOLERANCE_PX
}

/// Whether a value the script read is `want`; a `null` never is.
fn reads(value: Option<f64>, want: f64) -> bool {
    value.is_some_and(|v| eq(v, want))
}

/// Collects violations against one page.
struct Judge<'a> {
    metrics: &'a Metrics,
    found: Vec<Violation>,
}

impl Judge<'_> {
    fn name(&self, index: usize) -> String {
        let block = &self.metrics.blocks[index];
        format!("{} #{index} {:?}", block.path, block.label)
    }

    fn fail(&mut self, rule: Rule, block: String, detail: String) {
        self.found.push(Violation {
            rule,
            block,
            detail,
        });
    }

    /// Records a violation of `rule` at block `index` unless `value` reads `want`.
    fn want(&mut self, rule: Rule, index: usize, what: &str, value: Option<f64>, want: f64) {
        if !reads(value, want) {
            let block = self.name(index);
            self.fail(rule, block, format!("{what} reads {value:?}, wants {want}"));
        }
    }

    /// The name of block `index`, followed for a script in a table cell by the cell's tag and
    /// label.
    fn script_name(&self, index: usize, script: &Script) -> String {
        match &script.cell {
            Some(cell) => format!("{} > {} {:?}", self.name(index), cell.tag, cell.label),
            None => self.name(index),
        }
    }

    fn rel(&self, y: f64) -> f64 {
        y - self.metrics.body.top
    }

    /// The last block before `index` with its parent, if any.
    fn prev_sibling(&self, index: usize) -> Option<usize> {
        let parent = self.metrics.blocks[index].parent;
        (0..index)
            .rev()
            .find(|&j| self.metrics.blocks[j].parent == parent)
    }

    /// The next block after `index` with its parent, if any.
    fn next_sibling(&self, index: usize) -> Option<usize> {
        let parent = self.metrics.blocks[index].parent;
        (index + 1..self.metrics.blocks.len()).find(|&j| self.metrics.blocks[j].parent == parent)
    }
}

/// Judges `metrics`, [`MEASURE_SCRIPT`]'s JSON, against the spec's rules for `fixture`, and
/// returns one violation per failed comparison, in no particular order.
///
/// Positions are compared to within a hundredth of a pixel, relative to the body's top, and
/// each coloured element is judged against the root's custom properties, or its palette's when
/// the root carries none. Each rule is the fixture's theme's, and a Manuscript page is judged
/// against the editor's cells its root carries, or the defaults where it carries none, as
/// [`EDITOR_CELL_HEIGHT`] and [`EDITOR_FONT_SIZE`] say. A page whose top-level blocks are not the
/// tags of the fixture's
/// `blocks` line is [`CheckError::Blocks`], judged by no rule. Every expectation's label must be
/// the label of exactly one paragraph, else the result is [`CheckError::Label`]; metrics missing
/// a key the script writes are [`CheckError::Metrics`].
pub fn check(fixture: &Fixture, metrics: &str) -> Result<Vec<Violation>, CheckError> {
    let metrics: Metrics = serde_json::from_str(metrics).map_err(CheckError::Metrics)?;
    let blocks = &metrics.blocks;

    let read: Vec<String> = blocks
        .iter()
        .filter(|block| block.parent.is_none())
        .map(|block| block.tag.clone())
        .collect();
    if read != fixture.blocks {
        return Err(CheckError::Blocks {
            declared: fixture.blocks.clone(),
            read,
        });
    }

    let mut marks: Vec<Marks> = vec![Marks::default(); blocks.len()];
    for (label, mark) in &fixture.marks {
        let found: Vec<usize> = (0..blocks.len())
            .filter(|&i| blocks[i].tag == "p" && blocks[i].label == *label)
            .collect();
        if found.len() != 1 {
            return Err(CheckError::Label {
                label: label.clone(),
                matches: found.len(),
            });
        }
        marks[found[0]] = *mark;
    }

    let top_level: Vec<usize> = (0..blocks.len())
        .filter(|&i| blocks[i].parent.is_none())
        .collect();
    let first = top_level.first().copied();
    let last = top_level.last().copied();
    let quote_last = |index: usize| {
        blocks[index].parent.is_some_and(|q| {
            blocks[q].tag == "blockquote"
                && !(index + 1..blocks.len()).any(|j| blocks[j].parent == Some(q))
        })
    };

    let wants = Wants::of(fixture.theme, &metrics.root.style);
    let mut judge = Judge {
        metrics: &metrics,
        found: Vec::new(),
    };
    check_edges(&mut judge, first, last);
    for (i, block) in blocks.iter().enumerate() {
        let is_first = Some(i) == first;
        let at_end = Some(i) == last || quote_last(i);
        check_grid(&mut judge, &wants, i, is_first, at_end);
        check_whole_lines(&mut judge, &wants, i);
        if block.tag == "p" {
            check_paragraph(&mut judge, &wants, i, marks[i], at_end);
        }
        check_borders(&mut judge, &wants, i, is_first, Some(i) == last);
        check_inline_code(&mut judge, i);
        check_scripts(&mut judge, i);
        check_note(&mut judge, &wants, i);
        check_block_faces(&mut judge, &wants, i);
    }
    check_page_faces(&mut judge, &wants, fixture);
    check_colours(&mut judge, fixture);
    check_links(&mut judge, &wants);
    Ok(judge.found)
}

/// `EdgeRules`: the body is unpadded and sits on the root's padding, and the first and last
/// blocks are flush with its edges.
fn check_edges(judge: &mut Judge, first: Option<usize>, last: Option<usize>) {
    let rule = Rule::EdgeRules;
    let metrics = judge.metrics;
    let body = &metrics.body;
    for (what, value) in [
        ("padding-top", body.padding_top),
        ("padding-bottom", body.padding_bottom),
    ] {
        if !reads(value, 0.0) {
            judge.fail(
                rule,
                "body".into(),
                format!("{what} reads {value:?}, wants 0"),
            );
        }
    }
    let root = &metrics.root;
    let inside = root.padding_top.map(|p| root.top + p);
    if !inside.is_some_and(|y| eq(body.top, y)) {
        judge.fail(
            rule,
            "body".into(),
            format!(
                "top reads {}, wants the root's top plus its padding, {inside:?}",
                body.top
            ),
        );
    }
    if let Some(i) = first {
        let block = &metrics.blocks[i];
        if !eq(block.rect.top, body.top) {
            let name = judge.name(i);
            let detail = format!(
                "top reads {}, wants the body's {}",
                block.rect.top, body.top
            );
            judge.fail(rule, name, detail);
        }
        judge.want(rule, i, "margin-top", block.margin_top, 0.0);
    }
    if let Some(i) = last {
        let block = &metrics.blocks[i];
        if !eq(block.rect.bottom, body.bottom) {
            let name = judge.name(i);
            let detail = format!(
                "bottom reads {}, wants the body's {}",
                block.rect.bottom, body.bottom
            );
            judge.fail(rule, name, detail);
        }
        judge.want(rule, i, "margin-bottom", block.margin_bottom, 0.0);
    }
}

/// `BaselineGrid`: the block's edges are on the grid, a heading or paragraph has the spec
/// table's size, leading and margins, and a heading's top is one line below the bottom of the
/// sibling block before it. Under Manuscript every block has the editor's font size and B for
/// its line height.
fn check_grid(judge: &mut Judge, wants: &Wants, i: usize, is_first: bool, at_end: bool) {
    let rule = wants.section(Rule::BaselineGrid);
    let block = &judge.metrics.blocks[i];
    let mut edges = vec![("top", block.rect.top)];
    if block.tag != "table" {
        edges.push(("bottom", block.rect.bottom));
    }
    for (what, y) in edges {
        let rel = judge.rel(y);
        if !wants.on_grid(rel) {
            let name = judge.name(i);
            let detail = format!(
                "{what} reads {rel} below the body's top, off the {} px grid",
                wants.line
            );
            judge.fail(rule, name, detail);
        }
    }
    if let Some([size, leading, above, below]) = wants.heading_row(&block.tag) {
        let (font_size, line_height) = (block.font_size, block.line_height);
        let (margin_top, margin_bottom) = (block.margin_top, block.margin_bottom);
        judge.want(rule, i, "font-size", font_size, size);
        judge.want(rule, i, "line-height", line_height, leading);
        judge.want(
            rule,
            i,
            "margin-top",
            margin_top,
            if is_first { 0.0 } else { above },
        );
        judge.want(
            rule,
            i,
            "margin-bottom",
            margin_bottom,
            if at_end { 0.0 } else { below },
        );
        if let Some(prev) = judge.prev_sibling(i) {
            let gap = block.rect.top - judge.metrics.blocks[prev].rect.bottom;
            if !eq(gap, wants.line) {
                let name = judge.name(i);
                let detail = format!(
                    "top reads {gap} below the bottom of the block before it, wants {}",
                    wants.line
                );
                judge.fail(rule, name, detail);
            }
        }
    } else if block.tag == "p" || wants.theme == PreviewTheme::Manuscript {
        let (font_size, line_height) = (block.font_size, block.line_height);
        judge.want(rule, i, "font-size", font_size, wants.size);
        judge.want(rule, i, "line-height", line_height, wants.line);
        if block.tag == "p" {
            judge.want(rule, i, "margin-top", block.margin_top, 0.0);
        }
    }
}

/// `Manuscript`: every vertical margin, padding and border-box height of a block but a table,
/// whose compensation [`check_borders`] judges, is a whole number of lines.
fn check_whole_lines(judge: &mut Judge, wants: &Wants, i: usize) {
    let block = &judge.metrics.blocks[i];
    if wants.theme != PreviewTheme::Manuscript || block.tag == "table" {
        return;
    }
    let height = Some(block.rect.bottom - block.rect.top);
    for (what, value) in [
        ("margin-top", block.margin_top),
        ("margin-bottom", block.margin_bottom),
        ("padding-top", block.padding_top),
        ("padding-bottom", block.padding_bottom),
        ("height", height),
    ] {
        if !value.is_some_and(|v| wants.on_grid(v)) {
            let name = judge.name(i);
            let detail = format!(
                "{what} reads {value:?}, not a whole number of {} px lines",
                wants.line
            );
            judge.fail(Rule::Manuscript, name, detail);
        }
    }
}

/// `Paragraphs`, or `SceneBreaks` for a scene marker or scene end: the indent, the bottom
/// margin and the closed gap the fixture expects; and `SceneBreaks`' centring. Under Modern no
/// paragraph is indented and a regular one that is not tight has its next sibling paragraph a
/// line below it; under Manuscript an indent is a whole number of cells.
fn check_paragraph(judge: &mut Judge, wants: &Wants, i: usize, marks: Marks, at_end: bool) {
    let block = &judge.metrics.blocks[i];
    let rule = if block.is_scene_paragraph() {
        Rule::SceneBreaks
    } else {
        wants.section(Rule::Paragraphs)
    };
    let text_indent = block.text_indent;
    match wants.theme {
        PreviewTheme::Modern => judge.want(Rule::Modern, i, "text-indent", text_indent, 0.0),
        PreviewTheme::Manuscript if marks.indent => check_cell_indent(judge, i),
        _ => {
            let indent = match block.font_size {
                Some(size) if marks.indent => Some(1.5 * size),
                _ if marks.indent => None,
                _ => Some(0.0),
            };
            match indent {
                Some(want) => judge.want(rule, i, "text-indent", text_indent, want),
                None => {
                    let name = judge.name(i);
                    judge.fail(
                        rule,
                        name,
                        "font-size reads null, so no indent can be wanted".into(),
                    );
                }
            }
        }
    }
    let below = if marks.tight || at_end {
        0.0
    } else {
        wants.line
    };
    judge.want(rule, i, "margin-bottom", block.margin_bottom, below);
    let next = judge.next_sibling(i);
    if marks.tight {
        if let Some(next) = next {
            let next_top = judge.metrics.blocks[next].rect.top;
            if !eq(next_top, block.rect.bottom) {
                let name = judge.name(i);
                let detail = format!(
                    "the next sibling's top reads {next_top}, wants this bottom, {}",
                    block.rect.bottom
                );
                judge.fail(rule, name, detail);
            }
        }
    } else if wants.theme == PreviewTheme::Modern && !block.is_scene_paragraph() {
        if let Some(next) = next.filter(|&next| judge.metrics.blocks[next].tag == "p") {
            let gap = judge.metrics.blocks[next].rect.top - block.rect.bottom;
            if !eq(gap, wants.line) {
                let name = judge.name(i);
                let detail = format!(
                    "the next paragraph's top reads {gap} below this bottom, wants {}",
                    wants.line
                );
                judge.fail(Rule::Modern, name, detail);
            }
        }
    }

    let rule = Rule::SceneBreaks;
    let centred = block.text_align == "center";
    if !marks.centred {
        if centred {
            let name = judge.name(i);
            judge.fail(
                rule,
                name,
                "text-align reads center on a paragraph not centred".into(),
            );
        }
        return;
    }
    if !centred {
        let name = judge.name(i);
        let detail = format!("text-align reads {:?}, wants center", block.text_align);
        judge.fail(rule, name, detail);
    }
    match block.lines.as_deref() {
        Some([line]) => {
            let middle = (line.left + line.right) / 2.0;
            let centre = (block.rect.left + block.rect.right) / 2.0;
            if (middle - centre).abs() > CENTRE_TOLERANCE_PX {
                let name = judge.name(i);
                let detail =
                    format!("its line's centre reads {middle}, wants the block's {centre}");
                judge.fail(rule, name, detail);
            }
        }
        lines => {
            let count = lines.map(<[Rect]>::len);
            let name = judge.name(i);
            judge.fail(rule, name, format!("line boxes read {count:?}, wants one"));
        }
    }
}

/// `Manuscript`: a paragraph its fixture marks `indent` is indented by a whole number of cells,
/// at least one, a cell being the body's `cellWidth`.
fn check_cell_indent(judge: &mut Judge, i: usize) {
    let indent = judge.metrics.blocks[i].text_indent;
    let cell = judge.metrics.body.cell_width;
    let cells = match (indent, cell) {
        (Some(indent), Some(cell)) if cell > 0.0 => Some(indent / cell),
        _ => None,
    };
    let whole = cells.is_some_and(|n| n.round() >= 1.0 && (n - n.round()).abs() <= CELL_TOLERANCE);
    if !whole {
        let name = judge.name(i);
        let detail = format!(
            "text-indent reads {indent:?}, {cells:?} cells of {cell:?} px, wants a whole number"
        );
        judge.fail(Rule::Manuscript, name, detail);
    }
}

/// `BorderCompensation`: a table's and a rule's border folded into their boxes, with the
/// margins that return the grid.
fn check_borders(judge: &mut Judge, wants: &Wants, i: usize, is_first: bool, is_last: bool) {
    let rule = wants.section(Rule::BorderCompensation);
    let block = &judge.metrics.blocks[i];
    let height = block.rect.bottom - block.rect.top;
    match block.tag.as_str() {
        "table" => {
            let Some(rows) = block.rows else {
                let name = judge.name(i);
                judge.fail(rule, name, "rows reads null".into());
                return;
            };
            let want = wants.row_lines * wants.line * rows as f64 + 1.0;
            if !eq(height, want) {
                let name = judge.name(i);
                let detail = format!("height reads {height}, wants {want} for {rows} row(s)");
                judge.fail(rule, name, detail);
            }
            let below = if is_last { 0.0 } else { wants.line - 1.0 };
            judge.want(rule, i, "margin-bottom", block.margin_bottom, below);
        }
        "hr" => {
            if !eq(height, wants.line) {
                let name = judge.name(i);
                judge.fail(
                    rule,
                    name,
                    format!("height reads {height}, wants {}", wants.line),
                );
            }
            let (border, above, below) = (block.border_top, block.margin_top, block.margin_bottom);
            judge.want(rule, i, "border-top", border, 1.0);
            judge.want(
                rule,
                i,
                "margin-top",
                above,
                if is_first { 0.0 } else { wants.line },
            );
            judge.want(rule, i, "margin-bottom", below, 0.0);
        }
        _ => {}
    }
}

/// `InlineCodeLeading`: a block carrying inline code is as tall as its lines at its own
/// leading, and the code box keeps its content area, inside a paragraph's or list item's box.
fn check_inline_code(judge: &mut Judge, i: usize) {
    let rule = Rule::InlineCodeLeading;
    let block = &judge.metrics.blocks[i];
    let (Some(code), Some(lines)) = (&block.code, &block.lines) else {
        return;
    };
    if block.tag == "pre" {
        return;
    }
    let content = match (block.padding_top, block.padding_bottom) {
        (Some(top), Some(bottom)) => Some(block.rect.bottom - block.rect.top - top - bottom),
        _ => None,
    };
    let want = block.line_height.map(|h| lines.len() as f64 * h);
    let tall = match (content, want) {
        (Some(content), Some(want)) => eq(content, want),
        _ => false,
    };
    if !tall {
        let name = judge.name(i);
        let detail = format!(
            "content height reads {content:?}, wants {} line(s) at its line-height, {want:?}",
            lines.len()
        );
        judge.fail(rule, name, detail);
    }
    let code_height = code.rect.bottom - code.rect.top;
    if !code.font_size.is_some_and(|size| code_height >= size) {
        let name = judge.name(i);
        let detail = format!(
            "the code box reads {code_height} tall, wants at least its font-size, {:?}",
            code.font_size
        );
        judge.fail(rule, name, detail);
    }
    if matches!(block.tag.as_str(), "p" | "li")
        && (code.rect.top < block.rect.top - TOLERANCE_PX
            || code.rect.bottom > block.rect.bottom + TOLERANCE_PX)
    {
        let name = judge.name(i);
        let detail = format!(
            "the code box reads {}..{}, outside the block's {}..{}",
            code.rect.top, code.rect.bottom, block.rect.top, block.rect.bottom
        );
        judge.fail(rule, name, detail);
    }
}

/// `SuperscriptLeading`: a block holding a superscript or subscript is as tall as its lines at
/// its own leading; each one's box stands inside the line its middle is on, of the table cell
/// that holds it or else of its block, but in a heading, whose own text's box can be taller than
/// its line; and a point at the centre of a link in one hits that link. A failure in a cell
/// names the cell after its table.
fn check_scripts(judge: &mut Judge, i: usize) {
    let rule = Rule::SuperscriptLeading;
    let block = &judge.metrics.blocks[i];
    if block.scripts.is_empty() {
        return;
    }
    if let Some(lines) = &block.lines {
        let content = match (block.padding_top, block.padding_bottom) {
            (Some(top), Some(bottom)) => Some(block.rect.bottom - block.rect.top - top - bottom),
            _ => None,
        };
        let want = block.line_height.map(|h| lines.len() as f64 * h);
        let keeps = matches!((content, want), (Some(content), Some(want)) if eq(content, want));
        if !keeps {
            let name = judge.name(i);
            let detail = format!(
                "content height reads {content:?}, wants {} line(s) at its line-height, {want:?}",
                lines.len()
            );
            judge.fail(rule, name, detail);
        }
    }
    let content_top = match (block.border_top, block.padding_top) {
        (Some(border), Some(padding)) => Some(block.rect.top + border + padding),
        _ => None,
    };
    let leading = block.line_height;
    for script in &block.scripts {
        let (top, leading) = match &script.cell {
            Some(cell) => {
                let top = match (cell.border_top, cell.padding_top) {
                    (Some(border), Some(padding)) => Some(cell.top + border + padding),
                    _ => None,
                };
                (top, cell.line_height)
            }
            None if block.is_heading() => continue,
            None => (content_top, leading),
        };
        let (Some(top), Some(leading)) = (top, leading.filter(|&h| h > 0.0)) else {
            continue;
        };
        let middle = (script.rect.top + script.rect.bottom) / 2.0;
        let line_top = top + ((middle - top) / leading).floor() * leading;
        let line_bottom = line_top + leading;
        if script.rect.top < line_top - TOLERANCE_PX
            || script.rect.bottom > line_bottom + TOLERANCE_PX
        {
            let name = judge.script_name(i, script);
            let detail = format!(
                "the {} box reads {}..{}, outside its line's {line_top}..{line_bottom}",
                script.tag, script.rect.top, script.rect.bottom
            );
            judge.fail(rule, name, detail);
        }
    }
    for script in &block.scripts {
        if script.hit == Some(false) {
            let name = judge.script_name(i, script);
            let detail = format!(
                "a point at the centre of the {}'s link hits another element",
                script.tag
            );
            judge.fail(rule, name, detail);
        }
    }
}

/// `FootnoteLabels`: a footnote definition's label stands at the definition's left edge. Before a
/// first block that is a paragraph, the label's box and the middle of the paragraph's first line
/// lie in that line, the box where the page's first reference in a paragraph lies in its line, the
/// line's text starts a space's advance after the label, and every later line starts at the
/// definition's edge; before any other first block, or none, the label's line is one B tall.
fn check_note(judge: &mut Judge, wants: &Wants, i: usize) {
    let rule = Rule::FootnoteLabels;
    let metrics = judge.metrics;
    let block = &metrics.blocks[i];
    let Some(note) = &block.note else {
        return;
    };
    let label = &note.rect;
    if !eq(label.left, block.rect.left) {
        let name = judge.name(i);
        let detail = format!(
            "the label's left edge reads {}, wants the definition's, {}",
            label.left, block.rect.left
        );
        judge.fail(rule, name, detail);
    }
    let first = (i + 1..metrics.blocks.len()).find(|&j| metrics.blocks[j].parent == Some(i));
    let Some(p) = first.map(|j| &metrics.blocks[j]).filter(|b| b.tag == "p") else {
        let below = match first.map(|j| &metrics.blocks[j]) {
            Some(b) => b.margin_top.map(|margin| b.rect.top - margin),
            None => Some(block.rect.bottom),
        };
        let tall = below.map(|y| y - block.rect.top);
        if !tall.is_some_and(|tall| eq(tall, wants.line)) {
            let name = judge.name(i);
            let detail = format!(
                "the label's line reads {tall:?} tall above the first block, wants {}",
                wants.line
            );
            judge.fail(rule, name, detail);
        }
        return;
    };
    let top = match (p.border_top, p.padding_top) {
        (Some(border), Some(padding)) => Some(p.rect.top + border + padding),
        _ => None,
    };
    let (Some(top), Some(leading), Some([line, later @ ..])) =
        (top, p.line_height, p.lines.as_deref())
    else {
        let name = judge.name(i);
        let detail =
            "the first paragraph's top, line-height or lines read null or none".to_string();
        judge.fail(rule, name, detail);
        return;
    };
    let bottom = top + leading;
    let middle = (line.top + line.bottom) / 2.0;
    let inside = label.top >= top - TOLERANCE_PX && label.bottom <= bottom + TOLERANCE_PX;
    if !inside || middle <= top || middle >= bottom {
        let name = judge.name(i);
        let detail = format!(
            "the label's box reads {}..{} and the first line's middle {middle}, wants both in the \
             first paragraph's first line, {top}..{bottom}",
            label.top, label.bottom
        );
        judge.fail(rule, name, detail);
    }
    let gap = line.left - label.right;
    if !note
        .space
        .is_some_and(|space| (gap - space).abs() <= GAP_TOLERANCE_PX)
    {
        let name = judge.name(i);
        let detail = format!(
            "the first line's text starts {gap} after the label, wants a space's advance, {:?}",
            note.space
        );
        judge.fail(rule, name, detail);
    }
    for (k, line) in later.iter().enumerate() {
        if !eq(line.left, block.rect.left) {
            let name = judge.name(i);
            let detail = format!(
                "the first paragraph's line {} starts at {}, wants the definition's left edge, {}",
                k + 2,
                line.left,
                block.rect.left
            );
            judge.fail(rule, name, detail);
        }
    }
    if let Some((above, below)) = reference_place(metrics) {
        let (a, b) = (label.top - top, bottom - label.bottom);
        if !eq(a, above) || !eq(b, below) {
            let name = judge.name(i);
            let detail = format!(
                "the label's box reads {a} below its line's top and {b} above its bottom, wants a \
                 reference's {above} and {below}"
            );
            judge.fail(rule, name, detail);
        }
    }
}

/// How far the box of the page's first footnote reference in a paragraph stands below its line's
/// top and above its line's bottom, or `None` for a page with none.
fn reference_place(metrics: &Metrics) -> Option<(f64, f64)> {
    metrics
        .blocks
        .iter()
        .filter(|b| b.tag == "p")
        .find_map(|b| {
            let script = b.scripts.iter().find(|script| script.reference)?;
            let top = b.rect.top + b.border_top? + b.padding_top?;
            let leading = b.line_height.filter(|&h| h > 0.0)?;
            let middle = (script.rect.top + script.rect.bottom) / 2.0;
            let line_top = top + ((middle - top) / leading).floor() * leading;
            Some((
                script.rect.top - line_top,
                line_top + leading - script.rect.bottom,
            ))
        })
}

/// `Faces`: a block's own face and its code's. Under Manuscript every block and its code are in
/// the one face, at the editor's font size.
fn check_block_faces(judge: &mut Judge, wants: &Wants, i: usize) {
    let rule = wants.section(Rule::Faces);
    let every = wants.theme == PreviewTheme::Manuscript;
    let block = &judge.metrics.blocks[i];
    let mut wrong = Vec::new();
    let body = every || matches!(block.tag.as_str(), "p" | "li");
    if body && !block.is_heading() && block.font_family != wants.body {
        wrong.push(format!(
            "family reads {:?}, wants {}",
            block.font_family, wants.body
        ));
    }
    if block.is_heading() {
        let (family, weight) = wants.heading;
        if block.font_family != family {
            wrong.push(format!(
                "family reads {:?}, wants {family}",
                block.font_family
            ));
        }
        if !reads(block.font_weight, weight) {
            wrong.push(format!(
                "weight reads {:?}, wants {weight}",
                block.font_weight
            ));
        }
    }
    if let Some(code) = &block.code {
        if code.font_family != wants.code {
            wrong.push(format!(
                "code family reads {:?}, wants {}",
                code.font_family, wants.code
            ));
        }
        if every && !reads(code.font_size, wants.size) {
            wrong.push(format!(
                "code font-size reads {:?}, wants {}",
                code.font_size, wants.size
            ));
        }
    }
    for detail in wrong {
        let name = judge.name(i);
        judge.fail(rule, name, detail);
    }
}

/// `Faces`: each bundled face a page uses is loaded from its file, and an `every-face` page
/// uses them all. Under Modern and Manuscript every family a page uses is one the theme's head
/// inlines.
fn check_page_faces(judge: &mut Judge, wants: &Wants, fixture: &Fixture) {
    let rule = wants.section(Rule::Faces);
    let metrics = judge.metrics;
    let faces = bundled_faces(wants.theme);
    for &(family, style) in faces {
        let used = metrics
            .used
            .iter()
            .any(|u| u.family == family && u.style == style);
        let name = format!("{family} {style}");
        if used {
            let declared: Vec<&Face> = metrics
                .faces
                .iter()
                .filter(|f| f.family == family && f.style == style)
                .collect();
            if !declared.iter().any(|f| f.status == "loaded" && f.check) {
                let read: Vec<String> = declared
                    .iter()
                    .map(|f| format!("status {} check {}", f.status, f.check))
                    .collect();
                let detail = format!("used, and its declared faces read {read:?}, wants loaded");
                judge.fail(rule, name, detail);
            }
        } else if fixture.every_face {
            judge.fail(rule, name, "no element with text uses it".into());
        }
    }
    if wants.theme == PreviewTheme::Traditional {
        return;
    }
    for used in &metrics.used {
        let inlined = used.family == MATH_FAMILY || faces.iter().any(|&(f, _)| f == used.family);
        if !inlined {
            let name = format!("{} {}", used.family, used.style);
            let detail = "used, and the theme's head inlines no face of the family".to_string();
            judge.fail(rule, name, detail);
        }
    }
}

/// A custom property's value as WebKit computes the colour it gives: `#rrggbb` as
/// `rgb(r, g, b)`, `transparent` as `rgba(0, 0, 0, 0)`, and any other value as it is.
fn computed(value: &str) -> String {
    let hex = value.len() == 7 && value.starts_with('#');
    let channel = |at: usize| u8::from_str_radix(value.get(at..at + 2)?, 16).ok();
    match (hex, channel(1), channel(3), channel(5)) {
        (true, Some(r), Some(g), Some(b)) => format!("rgb({r}, {g}, {b})"),
        _ if value == "transparent" => "rgba(0, 0, 0, 0)".to_string(),
        _ => value.to_string(),
    }
}

/// `property`'s value in the palette of the page's scheme, the dark one when `dark`.
fn palette(property: &str, dark: bool) -> String {
    PALETTE
        .iter()
        .find(|(name, _, _)| *name == property)
        .map(|&(_, dark_value, light_value)| if dark { dark_value } else { light_value })
        .unwrap_or_default()
        .to_string()
}

/// `Colours`: each element [`COLOUR_READINGS`] names computes the colour its root's custom
/// property gives it, or its palette's for the page's scheme when the root carries none, and the
/// page holds each such element when the fixture asks for `every-colour`.
fn check_colours(judge: &mut Judge, fixture: &Fixture) {
    let rule = Rule::Colours;
    let metrics = judge.metrics;
    let carried: BTreeMap<&str, &str> = metrics
        .root
        .style
        .split(';')
        .filter_map(|declaration| declaration.split_once(':'))
        .map(|(name, value)| (name.trim(), value.trim()))
        .filter(|(name, _)| PALETTE.iter().any(|(property, _, _)| property == name))
        .collect();
    let missing: Vec<&str> = PALETTE
        .iter()
        .map(|(property, _, _)| *property)
        .filter(|property| !carried.contains_key(property))
        .collect();
    if !carried.is_empty() && !missing.is_empty() {
        let detail = format!("carries some colour properties but not {missing:?}");
        judge.fail(rule, "root".to_string(), detail);
        return;
    }
    let dark = metrics.scheme == "dark";
    for (element, style, property) in COLOUR_READINGS {
        let Some(reading) = metrics.colours.get(element).and_then(Option::as_ref) else {
            if fixture.every_colour {
                judge.fail(rule, element.to_string(), "is not on the page".to_string());
            }
            continue;
        };
        let want = match carried.get(property) {
            Some(value) => computed(value),
            None => palette(property, dark),
        };
        let got = reading.get(style).map(String::as_str);
        if got != Some(want.as_str()) {
            let detail = format!("{style} reads {got:?}, wants {want}");
            judge.fail(rule, element.to_string(), detail);
        }
    }
}

/// The custom property of a page's root that makes its links bold, as `bold`, when it carries it.
const LINK_WEIGHT: &str = "--wolf-link-font-weight";

/// The custom property of a page's root that makes its links italic, as `italic`, when it carries
/// it.
const LINK_STYLE: &str = "--wolf-link-font-style";

/// The weight [`LINK_WEIGHT`]'s `bold` computes to.
const BOLD_WEIGHT: f64 = 700.0;

/// `Colours`: every link computes the colours and the decoration its root's custom properties give
/// it, or its palette's for the page's scheme where the root carries none, and the weight and the
/// style [`LINK_WEIGHT`] and [`LINK_STYLE`] give it, or its parent's where the root carries
/// neither. `Manuscript`: a link on one line is as wide as a cell for each of its characters,
/// unless it lies in a superscript or a subscript, whose smaller size Manuscript keeps.
fn check_links(judge: &mut Judge, wants: &Wants) {
    let metrics = judge.metrics;
    let root = metrics.root.style.as_str();
    let dark = metrics.scheme == "dark";
    let want = |property: &str| match root_value(root, property) {
        Some(value) => computed(value),
        None => palette(property, dark),
    };
    let cell = metrics.body.cell_width.filter(|cell| *cell > 0.0);
    for (i, link) in metrics.links.iter().enumerate() {
        let name = format!("a #{i}");
        for (what, got, wanted) in [
            ("color", &link.color, want("--wolf-link")),
            (
                "background-color",
                &link.background_color,
                want("--wolf-link-bg"),
            ),
            (
                "text-decoration-line",
                &link.text_decoration_line,
                want("--wolf-link-decoration-line"),
            ),
            (
                "text-decoration-style",
                &link.text_decoration_style,
                want("--wolf-link-decoration-style"),
            ),
            (
                "text-decoration-color",
                &link.text_decoration_color,
                want("--wolf-link-decoration-color"),
            ),
        ] {
            if *got != wanted {
                let detail = format!("{what} reads {got:?}, wants {wanted}");
                judge.fail(Rule::Colours, name.clone(), detail);
            }
        }
        let weight = match root_value(root, LINK_WEIGHT) {
            Some(_) => Some(BOLD_WEIGHT),
            None => link.parent_weight,
        };
        if !weight.is_some_and(|weight| reads(link.font_weight, weight)) {
            let detail = format!("font-weight reads {:?}, wants {weight:?}", link.font_weight);
            judge.fail(Rule::Colours, name.clone(), detail);
        }
        let style = root_value(root, LINK_STYLE).unwrap_or(&link.parent_style);
        if link.font_style != style {
            let detail = format!("font-style reads {:?}, wants {style}", link.font_style);
            judge.fail(Rule::Colours, name.clone(), detail);
        }
        if wants.theme != PreviewTheme::Manuscript || link.rects != 1 || link.script {
            continue;
        }
        let cells = cell.map(|cell| link.width / cell);
        if !cells.is_some_and(|n| (n - f64::from(link.chars)).abs() <= CELL_TOLERANCE) {
            let detail = format!(
                "{} character(s) are {} px wide, {cells:?} cells of {cell:?} px, wants one each",
                link.chars, link.width
            );
            judge.fail(Rule::Manuscript, name, detail);
        }
    }
}
