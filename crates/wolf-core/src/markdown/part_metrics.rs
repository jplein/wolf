//! The parts' checks, as specs/markdown-stylesheet.md#tests says: each a script a front-end runs
//! through its web view's call-async API in a preview page that has finished loading, and a judge
//! of the string the script returns.
//!
//! [`tree_script`] parses each source's body with its parts and with none, as the page logic's
//! `swap()` parses a body, and [`tree_check`] judges that the parts nest the document's markup as
//! a body with none does. [`layout_script`] swaps in the long document's body and reads each
//! tagged element's box with the parts and with each part replaced by its children, and
//! [`layout_check`] judges that none moved. [`cost_script`] times changes to a block near the top
//! of that body against a layout of the whole body, and [`cost_check`] judges each against
//! [`FRACTION`].

use serde::Deserialize;

use super::active_range::ACTIVE_RANGE_SCRIPT;
use super::long_document::{generate, DEFAULT_LINES};
use super::parts::{without_parts, ELEMENT, KEY_ATTRIBUTE};
use super::render_body;

/// The most a change to a block near the top may cost, in layouts of the whole body.
pub const FRACTION: f64 = 0.25;

/// How many runs [`cost_script`] times of each cost, after one it does not time.
pub const RUNS: usize = 5;

/// How many times a run of a cost makes its change when one change reads under
/// [`LOOP_BELOW_MS`].
pub const LOOP: usize = 20;

/// The time under which one change is too short for the page's clock, which reads whole
/// milliseconds in `WKWebView`, so that a run makes it [`LOOP`] times.
pub const LOOP_BELOW_MS: f64 = 20.0;

/// The paragraph near the top that [`cost_script`] changes, by its index among the body's
/// paragraphs.
pub const NEAR_TOP: usize = 5;

/// How far apart two edges of a box may read in [`layout_check`] and still be the same: below
/// WebKit's 1/64 px layout unit.
pub const TOLERANCE_PX: f64 = 0.01;

/// The helpers every script here declares after `PART` and `PART_KEY`: the key a body's first node
/// declares, whether a node is a part that carries it, and a part replaced by its children.
const PART_HELPERS: &str = r#"const keyOf = (body) => {
  const first = body.firstChild;
  return first && first.nodeType === Node.ELEMENT_NODE ? first.getAttribute('data-wolf-key') : null;
};
const isPart = (node, key) =>
  node.nodeType === Node.ELEMENT_NODE &&
  node.localName === PART &&
  node.getAttribute(PART_KEY) === key;
const unwrap = (part) => {
  const frag = part.ownerDocument.createDocumentFragment();
  while (part.firstChild) {
    frag.appendChild(part.firstChild);
  }
  part.replaceWith(frag);
};
"#;

/// What [`tree_script`] runs after it declares `sources`, each `[name, parted, flat]`.
const TREE_SCRIPT: &str = r#"const parse = (html) =>
  new DOMParser().parseFromString(html, 'text/html').body;
return JSON.stringify(sources.map(([name, parted, flat]) => {
  const body = parse(parted);
  const key = keyOf(body);
  const parts = Array.from(body.querySelectorAll(PART)).filter((part) => isPart(part, key));
  const children = parts.filter((part) => part.parentNode === body).length;
  parts.forEach(unwrap);
  return { name, equal: body.isEqualNode(parse(flat)), children, nested: parts.length - children };
}));
"#;

/// What [`layout_script`] runs after it installs the page logic and declares `body`.
const LAYOUT_SCRIPT: &str = r#"window.__wolfInPlace.swap(body);
const read = () => {
  const top = document.documentElement.getBoundingClientRect().top;
  return {
    height: document.documentElement.scrollHeight,
    boxes: Array.from(document.querySelectorAll('[data-wolf-unit]'), (el) => {
      const r = el.getBoundingClientRect();
      return [r.top - top, r.height, r.left, r.width];
    }),
  };
};
const key = keyOf(document.body);
const parts = Array.from(document.body.children).filter((part) => isPart(part, key));
const withParts = read();
parts.forEach(unwrap);
const withNone = read();
return JSON.stringify({ parts: parts.length, withParts, withNone });
"#;

/// What [`cost_script`] runs after it installs the page logic and declares `body`, `runs`,
/// `loop`, `loopBelow` and `nearTop`.
const COST_SCRIPT: &str = r#"window.__wolfInPlace.swap(body);
const layout = () => document.documentElement.scrollHeight;
layout();
const clock = (f) => {
  const start = performance.now();
  f();
  return performance.now() - start;
};
// A change's least time over `runs` runs, after one untimed, each making it `loop` times when
// one reads under `loopBelow` ms.
const least = (change) => {
  change();
  const repeat = clock(change) < loopBelow ? loop : 1;
  let best = Infinity;
  for (let r = 0; r < runs; r += 1) {
    best = Math.min(best, clock(() => {
      for (let i = 0; i < repeat; i += 1) {
        change();
      }
    }) / repeat);
  }
  return best;
};
const width = document.body.getBoundingClientRect().width;
const whole = least(() => {
  document.body.style.setProperty('width', width - 8 + 'px');
  layout();
  document.body.style.removeProperty('width');
  layout();
}) / 2;
const row = parseFloat(getComputedStyle(document.body).getPropertyValue('--wolf-baseline'));
const near = () => document.querySelectorAll('p[data-wolf-unit]')[nearTop];
const spacer = document.createElement('div');
spacer.style.height = 10 * row + 'px';
near().before(spacer);
layout();
const shrink = least(() => {
  spacer.style.height = 9 * row + 'px';
  layout();
  spacer.style.height = 10 * row + 'px';
  layout();
});
spacer.remove();
layout();
const hide = least(() => {
  near().style.setProperty('display', 'none');
  layout();
  near().style.removeProperty('display');
  layout();
});
const holder = () => {
  let node = near();
  while (node.parentNode !== document.body) {
    node = node.parentNode;
  }
  return node;
};
const replace = least(() => {
  const template = document.createElement('template');
  template.innerHTML = holder().outerHTML;
  holder().replaceWith(template.content.firstElementChild);
  layout();
});
return JSON.stringify({ holder: holder().localName, whole, shrink, hide, replace });
"#;

/// [`PART_HELPERS`] after the part's element and key attribute.
fn helpers() -> String {
    format!("const PART = {ELEMENT:?};\nconst PART_KEY = {KEY_ATTRIBUTE:?};\n{PART_HELPERS}")
}

/// The long document's body, as [`render_body`] renders it, written as a JavaScript string.
fn long_body() -> String {
    serde_json::Value::from(render_body(&generate(DEFAULT_LINES), &[])).to_string()
}

/// The tree check's script over `sources`, each a name and a Markdown source, as the body of an
/// async function.
///
/// For each source it parses with `DOMParser`, as the page logic's `swap()` parses a body, the
/// body [`render_body`] renders and the same body as [`without_parts`] gives it, and replaces each
/// part of the first by its children. It returns, for each source in order,
/// `{name, equal, children, nested}`: whether the two trees are then equal by `isEqualNode`, and
/// how many parts stood among the body's children and how many below them, as a JSON string for
/// [`tree_check`].
#[must_use]
pub fn tree_script(sources: &[(&str, &str)]) -> String {
    let bodies: Vec<serde_json::Value> = sources
        .iter()
        .map(|&(name, source)| {
            let parted = render_body(source, &[]);
            let flat = without_parts(&parted);
            serde_json::json!([name, parted, flat])
        })
        .collect();
    format!(
        "{}const sources = {};\n{TREE_SCRIPT}",
        helpers(),
        serde_json::Value::from(bodies)
    )
}

/// The layout check's script, as the body of an async function.
///
/// It installs [`ACTIVE_RANGE_SCRIPT`] and swaps in the body [`render_body`] renders of the long
/// document of [`DEFAULT_LINES`] lines. It returns `{parts, withParts, withNone}`: how many parts
/// stand among the body's children, then the page's height and the box of each element that
/// carries a `data-wolf-unit`, as `[top, height, left, width]` from the root's top, with the parts
/// and with each part replaced by its children, as a JSON string for [`layout_check`].
#[must_use]
pub fn layout_script() -> String {
    format!(
        "{ACTIVE_RANGE_SCRIPT}\n{}const body = {};\n{LAYOUT_SCRIPT}",
        helpers(),
        long_body()
    )
}

/// The cost check's script, as the body of an async function.
///
/// It installs [`ACTIVE_RANGE_SCRIPT`], swaps in the body [`render_body`] renders of the long
/// document of [`DEFAULT_LINES`] lines, and times, as the least of [`RUNS`] runs, a layout of the
/// whole body, which it forces by narrowing the body and widening it back, and these changes near
/// the top: a spacer before the paragraph [`NEAR_TOP`] that loses a row's height and gains it
/// back, that paragraph hidden and shown, and the body's child that holds it replaced by a parse
/// of its own HTML. Each is followed by a layout, and a run of a change that reads under
/// [`LOOP_BELOW_MS`] makes it [`LOOP`] times. It returns `{holder, whole, shrink, hide,
/// replace}`, the holder's element name and each time in milliseconds, as a JSON string for
/// [`cost_check`].
#[must_use]
pub fn cost_script() -> String {
    format!(
        "{ACTIVE_RANGE_SCRIPT}\nconst body = {};\nconst runs = {RUNS};\nconst loop = {LOOP};\n\
         const loopBelow = {LOOP_BELOW_MS};\nconst nearTop = {NEAR_TOP};\n{COST_SCRIPT}",
        long_body()
    )
}

/// What [`tree_script`] returns of one source.
#[derive(Deserialize)]
struct Tree {
    name: String,
    equal: bool,
    children: usize,
    nested: usize,
}

/// Judges `reading`, the string [`tree_script`] returned. It answers `Ok` with a line naming how
/// many sources it judged when each source's body holds a part among its children, none below
/// them, and a tree equal to the one with no part, and `Err` with a line naming each source that
/// does not, or saying the reading is not the script's or holds no source.
pub fn tree_check(reading: &str) -> Result<String, String> {
    let trees: Vec<Tree> = serde_json::from_str(reading)
        .map_err(|e| format!("the reading is not the tree script's: {e}: {reading}"))?;
    if trees.is_empty() {
        return Err(format!("the reading judges no source: {reading}"));
    }
    let wrong: Vec<String> = trees
        .iter()
        .filter_map(|tree| {
            let why = if tree.children == 0 {
                "its body holds no part among its children".to_string()
            } else if !tree.equal {
                "its tree with each part replaced by its children is not its tree with no part"
                    .to_string()
            } else if tree.nested > 0 {
                format!("{} part(s) stand below its body's children", tree.nested)
            } else {
                return None;
            };
            Some(format!("{}: {why}", tree.name))
        })
        .collect();
    if wrong.is_empty() {
        Ok(format!(
            "each of the {} source(s) holds its parts among its body's children, and its tree \
             with each part replaced by its children is its tree with no part",
            trees.len()
        ))
    } else {
        Err(format!(
            "{} of the {} source(s) break the parts' tree rule \
             (specs/markdown-stylesheet.md#a-documents-own-markup):\n{}",
            wrong.len(),
            trees.len(),
            wrong.join("\n")
        ))
    }
}

/// The page [`layout_script`] reads one way.
#[derive(Deserialize)]
struct Page {
    height: f64,
    boxes: Vec<[f64; 4]>,
}

/// What [`layout_script`] returns.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Layout {
    parts: usize,
    with_parts: Page,
    with_none: Page,
}

/// Judges `reading`, the string [`layout_script`] returned. It answers `Ok` with a line giving
/// the page's height and how many boxes it compared when the page is as tall and every box the
/// same, to [`TOLERANCE_PX`], with the parts and with none, and `Err` with a line saying why not:
/// a box or the height that differs, a body with fewer than two parts, which shows nothing of
/// them, or a reading that is not the script's.
pub fn layout_check(reading: &str) -> Result<String, String> {
    let Layout {
        parts,
        with_parts,
        with_none,
    } = serde_json::from_str(reading)
        .map_err(|e| format!("the reading is not the layout script's: {e}"))?;
    if parts < 2 {
        return Err(format!(
            "the long document's body holds {parts} part(s) among its children, so a layout with \
             its parts shows nothing of them"
        ));
    }
    let same = |a: f64, b: f64| (a - b).abs() <= TOLERANCE_PX;
    let moved: Vec<String> = with_parts
        .boxes
        .iter()
        .zip(&with_none.boxes)
        .enumerate()
        .filter(|(_, (a, b))| !a.iter().zip(b.iter()).all(|(x, y)| same(*x, *y)))
        .map(|(index, (a, b))| format!("element {index}: {a:?} with the parts, {b:?} with none"))
        .collect();
    let line = format!(
        "with its {parts} parts the page is {} px tall and {} element(s) carry a data-wolf-unit; \
         with none, {} px and {}",
        with_parts.height,
        with_parts.boxes.len(),
        with_none.height,
        with_none.boxes.len()
    );
    if same(with_parts.height, with_none.height)
        && with_parts.boxes.len() == with_none.boxes.len()
        && moved.is_empty()
    {
        Ok(line)
    } else {
        Err(format!(
            "{line}, and {} box(es) differ, the first: {}: a part lays out as something \
             (specs/markdown-stylesheet.md#parts)",
            moved.len(),
            moved.first().map_or("none", String::as_str)
        ))
    }
}

/// What [`cost_script`] returns.
#[derive(Deserialize)]
struct Costs {
    holder: String,
    whole: f64,
    shrink: f64,
    hide: f64,
    replace: f64,
}

/// Judges `reading`, the string [`cost_script`] returned. It answers `Ok` with a line giving each
/// cost and its fraction of a layout of the whole body when each is at most [`FRACTION`] of it,
/// and `Err` with a line saying why not: a cost past it, a layout that reads no time, or a
/// reading that is not the script's.
pub fn cost_check(reading: &str) -> Result<String, String> {
    let costs: Costs = serde_json::from_str(reading)
        .map_err(|e| format!("the reading is not the cost script's: {e}: {reading}"))?;
    if costs.whole <= 0.0 {
        return Err(format!(
            "a layout of the whole body reads {} ms, so no fraction of it reads: {reading}",
            costs.whole
        ));
    }
    let named = [
        ("a spacer near the top that loses a row", costs.shrink),
        ("a paragraph near the top hidden", costs.hide),
        ("its holder replaced by a parse of itself", costs.replace),
    ];
    let line = format!(
        "a layout of the whole body took {:.2} ms; {}; the holder is a {}",
        costs.whole,
        named
            .iter()
            .map(|(what, ms)| format!("{what} {ms:.2} ms, {:.3} of it", ms / costs.whole))
            .collect::<Vec<_>>()
            .join("; "),
        costs.holder
    );
    let past: Vec<&str> = named
        .iter()
        .filter(|(_, ms)| *ms > FRACTION * costs.whole)
        .map(|(what, _)| *what)
        .collect();
    if past.is_empty() {
        Ok(line)
    } else {
        Err(format!(
            "{line}: past {FRACTION} of a layout of the whole body: {}, so a block that changes \
             lays out more than its own part (specs/markdown-stylesheet.md#parts)",
            past.join(", ")
        ))
    }
}
