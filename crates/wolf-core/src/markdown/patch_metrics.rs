//! The page's patch checks, as specs/edit-in-place-page.md#the-patch says: each a script a
//! front-end runs through its web view's call-async API in a preview page that has finished
//! loading, and a judge of the string the script returns.
//!
//! [`script`] plays each case of a group twice from one older body, by `patch()` and by a
//! `swap()` of the newer body, each followed by the `present()` or `reapply()` a front-end makes
//! after it, and [`check`] judges that the patch left the page as the swap did, or that the page
//! refused a patch it cannot apply and changed nothing. [`cost_script`] times a patch against a
//! swap of the same newer body in the long document, and [`cost_check`] judges each against
//! [`FRACTION`], and a paint of [`POINTS`] points with no rendered text against the typed
//! character's patch.
//!
//! Every patch here is [`diff`]'s, whatever its share of the newer body, so a case can replace
//! every part, or [`diff`]'s with its last run split in two.
//!
//! The `preview` group brings each newer body in by the preview's patch rule,
//! [`PREVIEW_PATCH_JS`], in place of `patch()`, as a preview pane's page takes one
//! (specs/preview.md#loading-a-page), and then presents a unit of the newer body both ways, as a
//! page that comes to edit in place is presented. [`check`] judges too that the rule kept the
//! key's span and each child of the older body that [`diff`]'s patch keeps or moves.
//!
//! The group reads no `cell()`: in a plain preview's page no row is drawn, so `cell()` answers
//! `null` whatever the rule did, and after the present its box is the slot's, placed by `slot()`
//! and the scroll, at the cell `present()` measures as `metrics()` does, each of which the group
//! compares.

use std::ops::Range;
use std::sync::Arc;

use serde_json::{json, Value};

use super::active_range::ACTIVE_RANGE_SCRIPT;
use super::long_document::{generate, DEFAULT_LINES};
use super::patch::diff;
use super::render_body_with_projection;
use super::PREVIEW_PATCH_JS;
use crate::PreviewBody;

/// The groups of cases [`script`] plays and [`check`] judges.
pub const GROUPS: &[&str] = &[
    "equal", "kept", "refused", "edges", "parser", "painted", "preview",
];

/// The most a patch, its present and a layout may take, as a share of a swap of the same newer
/// body with its present and layout.
pub const FRACTION: f64 = 0.25;

/// How many runs [`cost_script`] times of each cost, after one it does not time.
pub const RUNS: usize = 3;

/// How many ranges the string [`cost_script`] paints holds.
pub const RANGES: usize = 5000;

/// How many points with no rendered text the string [`cost_script`] marks holds.
pub const POINTS: usize = 5000;

/// The long document's block from which [`cost_script`] looks for the paragraph it edits.
pub const NEAR_TOP: usize = 5;

/// The version of every older body here.
pub const FROM: u64 = 1;

/// The version of every newer body here.
pub const TO: u64 = 2;

/// A key no process draws, which a refused case's part carries in place of the body's own.
const OTHER_KEY: &str = "0000000000000000";

/// The start of [`kinds`]: headings, paragraphs, a list, a quote, a fence, a thematic break and a
/// `<details>` run that stands in one part.
const KINDS_HEAD: &str =
    "# Kinds\n\nAlpha one\nalpha two.\n\n## Section\n\nBravo with a note[^a].\n\n\
    - one\n- two\n\n> A quote.\n\n```text\ncode\n```\n\n***\n\n\
    <details>\n\nInside.\n\n</details>\n\n";

/// The end of [`kinds`]: a paragraph, two notes and the last paragraph.
const KINDS_TAIL: &str =
    "Charlie with a note[^b].\n\n[^a]: Note a.\n\n[^b]: Note b.\n\nDelta last.\n";

/// How many paragraphs [`kinds`] holds between its head and its tail, so its page is taller than
/// either harness's viewport.
const FILLERS: usize = 50;

/// A parts fixture whose markup leaves its last part open to the body's end.
const OPEN_PART: &str = include_str!("../../tests/testdata/parts/div-left-open.markdown");

/// A parts fixture whose markup closes a part early with its own end tag of a part.
const PART_END_TAG: &str = include_str!("../../tests/testdata/parts/part-end-tag.markdown");

/// The harness every group's script runs after `cases`, its list of cases.
const HARNESS: &str = r#"
const W = window.__wolfInPlace;
const layout = () => document.documentElement.scrollHeight;
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null,
  bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
// A presentation of unit `u` of body `version`, with `extra` over its frame's members.
const pres = (u, version, extra) => ({
  frame: { version, first: u.first, last: u.last, rows: 3, anchor: 0, act: 1,
    scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole: false,
    land: { seq: 0, row: null }, ...extra },
  lines: [[run('row 0')], [run('row 1')], [run('row 2')]],
  cursor: { row: 0, col: 0, shape: 'Block', percentage: 100, text: 'r', bold: false,
    italic: false, fill: null, glyph: null },
  focused: true,
});
const keyOf = () => document.body.firstChild.getAttribute('data-wolf-key');
const partsNow = () => Array.from(document.body.children).slice(1);
// The lines of the first tag that carries the key in `node`, or null.
const firstTag = (node) => {
  const key = keyOf();
  const walker = document.createTreeWalker(node, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT);
  for (let n = walker.currentNode; n; n = walker.nextNode()) {
    const text = n.nodeType === Node.COMMENT_NODE
      ? (/^wolf-unit (.+)$/.exec(n.data) || [])[1]
      : n.getAttribute('data-wolf-unit');
    const m = text ? /^(\d+)-(\d+) (\S+)$/.exec(text) : null;
    if (m && m[3] === key) {
      return { first: Number(m[1]), last: Number(m[2]) };
    }
  }
  return null;
};
// For each fate an older part meets, the middle part that meets it, and where each older part,
// or the first part of the run that takes its place, stands in the newer body.
const fates = (patch, key) => {
  const keyed = ' data-wolf-part="' + key + '">';
  const fate = Array.from({ length: patch.parts }, () => 'kept');
  const later = Array.from({ length: patch.parts }, (_, i) => i);
  let shift = 0;
  let r = 0;
  for (let i = 0; i <= patch.parts; i += 1) {
    while (r < patch.replace.length && patch.replace[r].at === i) {
      const taken = patch.replace[r];
      for (let k = i; k < i + taken.count; k += 1) {
        fate[k] = 'replaced';
        later[k] = i + shift;
      }
      shift += taken.html.split(keyed).length - 1 - taken.count;
      i += taken.count;
      r += 1;
    }
    if (i < patch.parts && fate[i] === 'kept') {
      later[i] = i + shift;
    }
  }
  for (const m of patch.moves) {
    for (let k = m.at; k < m.at + m.count; k += 1) {
      fate[k] = 'moved';
    }
  }
  const of = {};
  fate.forEach((f, i) => {
    (of[f] = of[f] || []).push(i);
  });
  const pick = {};
  for (const f of Object.keys(of)) {
    pick[f] = of[f][Math.floor(of[f].length / 2)];
  }
  return { pick, later };
};
// A node's child indices from the body down, or null for a node outside the body.
const pathOf = (node) => {
  const path = [];
  for (let n = node; n !== document.body; n = n.parentNode) {
    if (!n || !n.parentNode) {
      return null;
    }
    path.unshift(Array.prototype.indexOf.call(n.parentNode.childNodes, n));
  }
  return path;
};
// Each registered highlight's ranges, as the paths and offsets of their ends.
const highlights = () => {
  const out = {};
  CSS.highlights.forEach((h, name) => {
    out[name] = Array.from(h, (r) =>
      [pathOf(r.startContainer), r.startOffset, pathOf(r.endContainer), r.endOffset]);
  });
  return out;
};
// A string painting `units`. One that names any also marks a point at the start of each.
const pointsOf = (units) => units.map((u) => [u.first, u.last, 0, u.first, u.last]);
const paintOf = (units, version) => JSON.stringify({ version,
  sets: [{ name: 'wolf-search', ranges: units.map((u) => [u.first, u.last, 0, 3]),
    ...(units.length > 0 ? { points: pointsOf(units) } : {}) }] });
const markers = () => Array.from(document.querySelectorAll('.wolf-mark'));
const STRUCTURE = new Set(['TABLE', 'THEAD', 'TBODY', 'TFOOT', 'TR']);
// The markers whose box lies more than half a pixel from the caret at the start of the first
// counted text node at or after the tag of the unit each names.
const astray = () => {
  const key = keyOf();
  const r = document.createRange();
  return markers().filter((m) => {
    const unit = (m.getAttribute('data-wolf-at') || '').split(' ')[0];
    const tag = document.querySelector('[data-wolf-unit="' + unit + ' ' + key + '"]');
    if (!tag) {
      return true;
    }
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    walker.currentNode = tag;
    let text = walker.nextNode();
    while (text && (STRUCTURE.has(text.parentElement.tagName)
      || text.parentElement.closest('math, .wolf-slot, .wolf-marks') !== null)) {
      text = walker.nextNode();
    }
    if (!text) {
      return true;
    }
    r.setStart(text, 0);
    r.collapse(true);
    const caret = r.getClientRects()[0];
    const box = m.getBoundingClientRect();
    return !caret || Math.abs(box.left - caret.left) > 0.5 || Math.abs(box.top - caret.top) > 0.5;
  }).length;
};
// A part's elements past its position markers.
const blocksOf = (part) =>
  Array.from(part ? part.children : []).filter((el) => !el.classList.contains('wolf-src'));
const margins = () => {
  const first = blocksOf(document.querySelector('wolf-part.wolf-first-part'))[0];
  const last = blocksOf(Array.from(document.querySelectorAll('wolf-part.wolf-last-part')).pop()).pop();
  return [first ? getComputedStyle(first).marginTop : null,
    last ? getComputedStyle(last).marginBottom : null];
};
// A preview pane's update of its page: the newer body parsed and brought in by the patch rule.
const previewed = (html) => {
  previewPatch(document.body, new DOMParser().parseFromString(html, 'text/html').body);
  return true;
};
// Plays case `c` by `patch()`, or the rule with `by`, or by `swap()`, and answers the page after.
const play = (c, mode) => {
  W.deactivate();
  W.paint('');
  window.scrollTo(0, 0);
  W.swap(c.older, c.from);
  // A front-end asks a page's grid once its body is in, so the probe holds a size before the call.
  W.metrics();
  layout();
  const { pick, later } = fates(c.patch, keyOf());
  const older = partsNow();
  const at = c.range === null ? null : pick[c.range];
  const shown = at === null && c.show ? pick[c.show] : at;
  if (shown === undefined || c.paint.some((fate) => pick[fate] === undefined)) {
    return null;
  }
  const before = at === null ? null : firstTag(older[at]);
  const marked = [];
  if (c.keep) {
    for (const fate of ['kept', 'moved']) {
      if (pick[fate] !== undefined) {
        blocksOf(older[pick[fate]])[0].__wolfKept = fate;
        marked.push([fate, later[pick[fate]]]);
      }
    }
  }
  if (before !== null) {
    W.present(pres(before, c.from), window.scrollY);
    layout();
    window.scrollTo(0, Math.max(0, Math.round(W.slot().top - 100)));
    layout();
  }
  W.paint(paintOf(c.paint.map((fate) => firstTag(older[pick[fate]])), c.from));
  let recorded = null;
  if (c.whole && before !== null) {
    W.present(pres(before, c.from, { rows: 20, whole: true }), window.scrollY);
    recorded = window.scrollY;
    window.scrollTo(0, recorded + 120);
    layout();
  }
  const first = document.body.firstChild;
  const children = Array.from(document.body.childNodes);
  const y = window.scrollY;
  const answered = mode === 'swap' ? W.swap(c.newer, c.to)
    : c.by === 'rule' ? previewed(c.newer) : W.patch(c.patch);
  const cleared = markers().length;
  const newer = partsNow();
  const there = (i) => newer[Math.min(later[i], newer.length - 1)];
  const after = shown === null ? null : firstTag(there(shown));
  if (after !== null) {
    W.present(pres(after, c.to, c.whole ? { rows: 20, whole: true } : {}), y);
  } else {
    W.reapply(y);
  }
  W.paint(paintOf(c.paint.map((fate) => firstTag(there(pick[fate]))), c.to));
  layout();
  // The body as the call left it, before the readings below measure the cell again.
  const body = document.body.cloneNode(true);
  const out = { answered, slot: W.slot(), view: W.view(), metrics: W.metrics(),
    scrollY: window.scrollY, highlights: highlights(), margins: margins() };
  out.painted = (out.highlights['wolf-search'] || []).length;
  out.cleared = cleared;
  out.marked = markers().length;
  out.astray = astray();
  if (c.whole && after !== null) {
    const second = Array.from(document.querySelectorAll('.wolf-slot'))
      .find((s) => s.style.position === 'fixed');
    const box = second ? second.getBoundingClientRect() : null;
    out.second = box && [box.left, box.top, box.width, box.height];
    W.present(pres(after, c.to, { land: { seq: 1, row: null } }), window.scrollY);
    out.recorded = recorded;
    out.landed = window.scrollY;
  }
  out.kept = marked.map(([fate, j]) => [fate, (blocksOf(newer[j])[0] || {}).__wolfKept === fate]);
  out.key = document.body.firstChild === first;
  out.held = children.filter((node) => node.parentNode === document.body).length;
  out.body = body;
  return out;
};
// The first child of the body where `a` and `b` differ, as each one's start, for a message.
const apart = (a, b) => {
  const n = Math.max(a.childNodes.length, b.childNodes.length);
  for (let i = 0; i < n; i += 1) {
    const [x, y] = [a.childNodes[i], b.childNodes[i]];
    if (!x || !y || !x.isEqualNode(y)) {
      const text = (node) => (node ? (node.outerHTML || node.data || '').slice(0, 300) : null);
      return { child: i, patch: text(x), swap: text(y) };
    }
  }
  return null;
};
const FIELDS = ['slot', 'view', 'metrics', 'scrollY', 'highlights', 'margins'];
W.metrics();
await document.fonts.ready;
const results = cases.map((c) => {
  if (c.refuse) {
    W.deactivate();
    W.paint('');
    W.swap(c.hold, c.held);
    layout();
    const first = c.twice ? W.patch(c.patch) : null;
    const held = document.body.cloneNode(true);
    const answered = W.patch(c.patch);
    return { name: c.name, refuse: true, first, answered,
      untouched: document.body.isEqualNode(held) };
  }
  const p = play(c, 'patch');
  const s = p === null ? null : play(c, 'swap');
  if (p === null) {
    return { name: c.name, skipped: true };
  }
  const differs = {};
  for (const field of FIELDS) {
    if (JSON.stringify(p[field]) !== JSON.stringify(s[field])) {
      differs[field] = [p[field], s[field]];
    }
  }
  const equal = p.body.isEqualNode(s.body);
  return { name: c.name, answered: [p.answered, s.answered], equal,
    apart: equal ? null : apart(p.body, s.body), differs,
    second: [p.second, s.second], viewport: [0, 0, window.innerWidth, window.innerHeight],
    recorded: [p.recorded, s.recorded], landed: [p.landed, s.landed],
    kept: p.kept.map(([fate, kept], i) => [fate, kept, s.kept[i][1]]),
    painted: [p.painted, s.painted], key: [p.key, s.key], held: [p.held, s.held],
    marked: [p.marked, s.marked], cleared: [p.cleared, s.cleared], astray: [p.astray, s.astray],
    expected: c.expected };
});
W.deactivate();
W.paint('');
return JSON.stringify(results);
"#;

/// What [`cost_script`] runs after it declares `older`, `edits`, `from`, `to`, `runs`, `ranges`
/// and `points`.
const COST: &str = r#"
const W = window.__wolfInPlace;
const layout = () => document.documentElement.scrollHeight;
const clock = (f) => {
  const start = performance.now();
  f();
  return performance.now() - start;
};
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null,
  bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
const pres = (u, version) => ({
  frame: { version, first: u[0], last: u[1], rows: 4, anchor: 0, act: 1,
    scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 }, whole: false,
    land: { seq: 0, row: null } },
  lines: Array.from({ length: 4 }, (_, k) => [run('row ' + k + ' of the raw source')]),
  cursor: { row: 0, col: 0, shape: 'Block', percentage: 100, text: 'r', bold: false,
    italic: false, fill: null, glyph: null },
  focused: true,
});
// A string of `ranges` ranges over the paragraphs of the body the page holds, round them in turn.
const paintOf = (version) => {
  const units = Array.from(document.querySelectorAll('p[data-wolf-unit]'), (el) =>
    el.getAttribute('data-wolf-unit').split(' ')[0].split('-').map(Number));
  return JSON.stringify({ version, sets: [{ name: 'wolf-search', ranges:
    Array.from({ length: ranges }, (_, i) => [...units[i % units.length], 0, 3]) }] });
};
W.metrics();
await document.fonts.ready;
W.deactivate();
W.swap(older, from);
const parts = document.body.children.length - 1;
const olderPaint = paintOf(from);
const newerPaints = edits.map((e) => {
  W.swap(e.newer, to);
  return paintOf(to);
});
// The page holding the older body with the edited paragraph active and in view, painted or not.
const setup = (e, painted) => {
  W.deactivate();
  W.paint('');
  W.swap(older, from);
  W.present(pres(e.before, from), window.scrollY);
  if (painted) {
    W.paint(olderPaint);
  }
  layout();
  window.scrollTo(0, Math.max(0, Math.round(W.slot().top - 200)));
  layout();
};
// The least of `runs` times, after one untimed.
const best = (f) => {
  f();
  let least = Infinity;
  for (let r = 0; r < runs; r += 1) {
    least = Math.min(least, f());
  }
  return least;
};
// Whether the page took each patch below: a refused one changes nothing, so its time says nothing.
let taken = true;
// A front-end's script for a new body, by `patch()` or by `swap()`, with its present, the paint
// of `paint` when given, and the layout after them.
const timed = (e, mode, paint) => best(() => {
  setup(e, paint !== null);
  return clock(() => {
    const y = window.scrollY;
    if (mode === 'patch') {
      taken = W.patch(e.patch) === true && taken;
    } else {
      W.swap(e.newer, to);
    }
    W.present(pres(e.after, to), y);
    if (paint !== null) {
      W.paint(paint);
    }
    layout();
  });
});
const out = { parts };
edits.forEach((e) => {
  out[e.name] = { patch: timed(e, 'patch', null), swap: timed(e, 'swap', null) };
});
const [e] = edits;
out.painted = { patch: timed(e, 'patch', newerPaints[0]), swap: timed(e, 'swap', newerPaints[0]) };
out.painted.painting = best(() => {
  setup(e, true);
  const y = window.scrollY;
  if (W.patch(e.patch) !== true) {
    taken = false;
  }
  W.present(pres(e.after, to), y);
  layout();
  return clock(() => {
    W.paint(newerPaints[0]);
    layout();
  });
});
const highlight = CSS.highlights.get('wolf-search');
out.painted.ranges = highlight ? highlight.size : 0;
// A string of `points` points with no rendered text over the older body's paragraphs, which
// takes no range.
setup(e, false);
const units = Array.from(document.querySelectorAll('p[data-wolf-unit]'), (el) =>
  el.getAttribute('data-wolf-unit').split(' ')[0].split('-').map(Number));
const hiddenPaint = JSON.stringify({ version: from, sets: [{ name: 'wolf-search', ranges: [],
  points: Array.from({ length: points }, (_, i) => {
    const u = units[(i * 7) % units.length];
    return [u[0], u[1], (i % 3) * 4, u[0], u[1]];
  }) }] });
out.hidden = best(() => {
  setup(e, false);
  W.paint('');
  layout();
  return clock(() => {
    W.paint(hiddenPaint);
    layout();
  });
});
out.marks = document.querySelectorAll('.wolf-mark').length;
out.taken = taken;
W.deactivate();
W.paint('');
return JSON.stringify(out);
"#;

/// The bodies of an older and a newer source, as versions [`FROM`] and [`TO`], and [`diff`]'s
/// patch between them.
pub struct Edit {
    /// The older body's HTML.
    pub older: String,
    /// The newer body's HTML.
    pub newer: String,
    /// The patch from the older body to the newer, as JSON, `null` where [`diff`] answers none.
    pub patch: Value,
    /// The unit tables of the older body and of the newer, as `[first, last]` pairs.
    pub units: [Vec<[u32; 2]>; 2],
}

/// The body [`render_body_with_projection`] writes of `source`, as version `version`.
fn body(source: &str, version: u64) -> PreviewBody {
    let rendered = render_body_with_projection(source, &[]);
    PreviewBody {
        version,
        tick: 0,
        body: rendered.body.into(),
        epoch: 0,
        units: Arc::new(rendered.units),
        projection: Arc::new(rendered.projection),
        parts: Arc::new(Some(rendered.parts)),
        text_map: Arc::new(rendered.text.map),
    }
}

/// The [`Edit`] from `older` to `newer`, two Markdown sources.
#[must_use]
pub fn edit(older: &str, newer: &str) -> Edit {
    let (a, b) = (body(older, FROM), body(newer, TO));
    let patch = diff(&a, &b)
        .and_then(|found| serde_json::to_value(found).ok())
        .unwrap_or(Value::Null);
    let units = |body: &PreviewBody| -> Vec<[u32; 2]> {
        body.units
            .iter()
            .map(|unit| [unit.first_line, unit.last_line])
            .collect()
    };
    Edit {
        older: a.body.to_string(),
        newer: b.body.to_string(),
        patch,
        units: [units(&a), units(&b)],
    }
}

/// The document of several kinds of block every group but `parser` edits.
fn kinds() -> String {
    let fillers: String = (1..=FILLERS)
        .map(|k| format!("Filler {k} holds words enough to wrap the measure once at least.\n\n"))
        .collect();
    format!("{KINDS_HEAD}{fillers}{KINDS_TAIL}")
}

/// `source` with `from`, which stands in it, replaced once by `to`.
fn replaced(source: &str, from: &str, to: &str) -> String {
    source.replacen(from, to, 1)
}

/// The edits to [`kinds`] the reference applier's tests make, by name.
fn kinds_edits() -> Vec<(&'static str, String)> {
    let k = kinds();
    let every: String = k
        .lines()
        .map(|line| {
            if line.is_empty() {
                "\n".to_owned()
            } else {
                format!("{line} x\n")
            }
        })
        .collect();
    vec![
        (
            "E1 a character typed",
            replaced(&k, "Bravo with", "Bravox with"),
        ),
        ("E2 the first block", replaced(&k, "# Kinds", "# Kindsx")),
        (
            "E3 the last block",
            replaced(&k, "Delta last.", "Delta last.x"),
        ),
        (
            "E4 a paragraph split",
            replaced(&k, "Alpha one\nalpha two.", "Alpha one\n\nalpha two."),
        ),
        (
            "E5 two lines joined",
            replaced(&k, "Alpha one\nalpha two.", "Alpha one alpha two."),
        ),
        ("E6 a block deleted", replaced(&k, "***\n\n", "")),
        (
            "E7 a block added between two",
            replaced(&k, "> A quote.", "Echo.\n\n> A quote."),
        ),
        (
            "E8a a heading of an earlier one's text",
            replaced(&k, "Charlie with", "## Section\n\nCharlie with"),
        ),
        (
            "E8b a heading of a later one's text",
            replaced(&k, "Alpha one", "## Section\n\nAlpha one"),
        ),
        (
            "E9 a note reference before another",
            replaced(&k, "Alpha one", "Alpha one[^b]"),
        ),
        (
            "E10 a list item added",
            replaced(&k, "- two", "- two\n- three"),
        ),
        (
            "E11 an edit inside a run of one part",
            replaced(&k, "Inside.", "Insidex."),
        ),
        (
            "E12 a run opened to the end",
            replaced(&k, "Charlie with", "<div>\n\nCharlie with"),
        ),
        (
            "E13 a block added after the last",
            format!("{k}\nEcho last.\n"),
        ),
        (
            "E14 a block added before the first",
            format!("Intro.\n\n{k}"),
        ),
        (
            "E15 the last block deleted",
            replaced(&k, "\nDelta last.\n", ""),
        ),
        ("E16 every block changed", every),
    ]
}

/// One case that plays `edit` both ways, named `name`, with `fields` over its defaults: no
/// range active, nothing painted, the window not shown whole and no node marked.
fn played(name: &str, edit: &Edit, fields: &Value) -> Value {
    let mut case = json!({
        "name": name, "older": edit.older, "from": FROM, "newer": edit.newer, "to": TO,
        "patch": edit.patch, "range": null, "whole": false, "paint": [], "keep": false,
    });
    if let (Some(case), Some(fields)) = (case.as_object_mut(), fields.as_object()) {
        case.extend(fields.clone());
    }
    case
}

/// One case that holds `hold` as body `held` and hands the page `edit`'s patch, twice with
/// `twice`.
fn refused(name: &str, edit: &Edit, hold: &str, held: u64, twice: bool) -> Value {
    json!({
        "name": name, "refuse": true, "hold": hold, "held": held, "patch": edit.patch,
        "twice": twice,
    })
}

/// `body` with its second part's start tag carrying [`OTHER_KEY`] in place of the body's key.
fn second_part_rekeyed(body: &str) -> String {
    let open = " data-wolf-part=\"";
    let second = body
        .match_indices(open)
        .nth(1)
        .map(|(at, _)| at + open.len());
    match second {
        Some(at) if body.len() >= at + OTHER_KEY.len() => {
            format!(
                "{}{OTHER_KEY}{}",
                &body[..at],
                &body[at + OTHER_KEY.len()..]
            )
        }
        _ => body.to_owned(),
    }
}

/// `patch` with the last part of its last run's HTML split off into a run of its own after the
/// older body's last part, at `parts`, as specs/edit-in-place-page.md#the-patch allows; `null`
/// unless that run ends at the last part and its HTML holds two parts or more.
fn last_part_apart(patch: &Value) -> Value {
    let (Some(parts), Some(runs)) = (patch["parts"].as_u64(), patch["replace"].as_array()) else {
        return Value::Null;
    };
    let Some((last, before)) = runs.split_last() else {
        return Value::Null;
    };
    let html = last["html"].as_str().unwrap_or_default();
    let end = last["at"]
        .as_u64()
        .zip(last["count"].as_u64())
        .map(|(at, count)| at + count);
    let Some(split) = html
        .rfind("<wolf-part")
        .filter(|&at| at > 0 && end == Some(parts))
    else {
        return Value::Null;
    };
    let mut replace = before.to_vec();
    replace.push(json!({ "at": last["at"], "count": last["count"], "html": &html[..split] }));
    replace.push(json!({ "at": parts, "count": 0, "html": &html[split..] }));
    let mut out = patch.clone();
    out["replace"] = Value::from(replace);
    out
}

/// The cases of group `group`, or `None` for a name [`GROUPS`] does not hold.
fn cases(group: &str) -> Option<Vec<Value>> {
    let k = kinds();
    let edits = kinds_edits();
    let named = |name: &str| {
        edits
            .iter()
            .find(|(edit, _)| edit.starts_with(&format!("{name} ")))
            .map_or_else(|| edit(&k, &k), |(_, newer)| edit(&k, newer))
    };
    let ranges = [
        Value::Null,
        "replaced".into(),
        "kept".into(),
        "moved".into(),
    ];
    let mut out = Vec::new();
    match group {
        "equal" => {
            for (name, newer) in &edits {
                let e = edit(&k, newer);
                for range in &ranges {
                    let case = format!("{name}, the range {range}");
                    out.push(played(&case, &e, &json!({ "range": range })));
                }
            }
            // Not E6: a window shown whole keeps its range's lines, which after E6 name the
            // paragraph inside the closed `<details>`, and a slot there does not cover the viewport.
            for name in ["E1", "E4"] {
                let e = named(name);
                for range in ["replaced", "kept"] {
                    let case = format!("{name}, the window shown whole, the range {range}");
                    out.push(played(&case, &e, &json!({ "range": range, "whole": true })));
                }
            }
        }
        "kept" => {
            for name in ["E1", "E4", "E6"] {
                let case = format!("{name}, nodes marked in a kept and a moved part");
                out.push(played(
                    &case,
                    &named(name),
                    &json!({ "range": "replaced", "keep": true }),
                ));
            }
        }
        "refused" => {
            let typed = named("E1");
            let split = named("E4");
            let nested = edit(PART_END_TAG, &replaced(PART_END_TAG, "Before.", "Beforex."));
            out.push(refused(
                "a patch from another version",
                &typed,
                &typed.older,
                TO + 1,
                false,
            ));
            out.push(refused(
                "a patch applied twice",
                &typed,
                &typed.older,
                FROM,
                true,
            ));
            out.push(refused(
                "a patch for another count of parts",
                &split,
                &split.newer,
                FROM,
                false,
            ));
            out.push(refused(
                "a body whose markup nests a part",
                &nested,
                &nested.older,
                FROM,
                false,
            ));
            let rekeyed = second_part_rekeyed(&typed.older);
            out.push(refused(
                "a part that carries another key",
                &typed,
                &rekeyed,
                FROM,
                false,
            ));
        }
        "edges" => {
            for name in ["E13", "E14", "E15"] {
                let e = named(name);
                for range in [Value::Null, "kept".into()] {
                    let case = format!("{name}, the range {range}");
                    out.push(played(&case, &e, &json!({ "range": range })));
                }
            }
            let mut apart = named("E13");
            apart.patch = last_part_apart(&apart.patch);
            for range in [Value::Null, "kept".into()] {
                let case =
                    format!("E13 with its added part in a run of its own, the range {range}");
                out.push(played(&case, &apart, &json!({ "range": range })));
            }
            let open = edit(OPEN_PART, &replaced(OPEN_PART, "One.", "One x."));
            for range in [Value::Null, "replaced".into()] {
                let case = format!("an edit inside the open last part, the range {range}");
                out.push(played(&case, &open, &json!({ "range": range })));
            }
        }
        "parser" => {
            for tag in ["<frameset>", "</body>", "<html lang=\"x\">"] {
                let source = format!("Before.\n\n{tag}\n\nAfter.\n\nLast.\n");
                let e = edit(&source, &replaced(&source, "After.", "After x."));
                for range in [Value::Null, "replaced".into()] {
                    let case = format!("a run that holds {tag}, the range {range}");
                    out.push(played(&case, &e, &json!({ "range": range })));
                }
            }
        }
        "preview" => {
            let open = edit(OPEN_PART, &replaced(OPEN_PART, "One.", "One x."));
            let mut edits: Vec<(String, Edit)> =
                ["E1", "E2", "E3", "E4", "E6", "E7", "E13", "E14", "E15"]
                    .into_iter()
                    .map(|name| (name.to_owned(), named(name)))
                    .collect();
            edits.push(("an edit inside the open last part".to_owned(), open));
            for (name, e) in &edits {
                let parts = e.patch["parts"].as_u64().unwrap_or(0);
                let replaced: u64 = e.patch["replace"].as_array().map_or(0, |runs| {
                    runs.iter().filter_map(|r| r["count"].as_u64()).sum()
                });
                let show = if replaced > 0 { "replaced" } else { "moved" };
                let case = format!("{name}, by the preview's patch rule, then {show} shown");
                out.push(played(
                    &case,
                    e,
                    &json!({ "keep": true, "by": "rule", "show": show,
                        "expected": parts - replaced + 1 }),
                ));
            }
        }
        "painted" => {
            let typed = named("E1");
            let split = named("E4");
            let paint = |fates: &[&str], range: Value| json!({ "paint": fates, "range": range });
            out.push(played(
                "E4, painted in a replaced and a kept part, the range moved",
                &split,
                &paint(&["replaced", "kept"], "moved".into()),
            ));
            out.push(played(
                "E1, painted in a kept part, the range replaced",
                &typed,
                &paint(&["kept"], "replaced".into()),
            ));
            out.push(played(
                "E4, painted in a replaced and a moved part",
                &split,
                &paint(&["replaced", "moved"], "kept".into()),
            ));
        }
        _ => return None,
    }
    Some(out)
}

/// The script of group `group` of [`GROUPS`], as the body of an async function, or `None` for
/// another name.
///
/// It installs [`ACTIVE_RANGE_SCRIPT`] and plays each case of the group: it swaps the case's
/// older body in as version [`FROM`], asks its `metrics()` as a front-end asks a page's grid once
/// its body is in, makes active a unit of the older part the case's `range` names, the middle
/// part the patch replaces, keeps or moves, scrolls it into view, paints a range in a unit of each
/// part its `paint` names, and, with `whole`, draws the window whole and scrolls the page. It
/// then brings the newer body in by `patch()` of [`diff`]'s patch, and again from the same start
/// by `swap()` of the newer body as version [`TO`], each followed by a `present()` of the unit in
/// the part that took the range's part's place, or a `reapply()`, and the paint of the same units
/// in the newer body, and a landing after a window shown whole. A string that paints a unit also
/// carries a point at the start of its text. A refused case holds its body and hands the page its
/// patch, twice when it says so.
///
/// It returns a JSON string for [`check`] of, for each case in order, whether each way answered
/// true, whether the two bodies as that call and paint left them are equal by `isEqualNode`, the
/// `slot()`, `view()`, `metrics()`, scroll position, painted ranges and edge margins that differ
/// between them, the second slot's box and the landing's scroll for a window shown whole, whether
/// each marked node is the same node after each way, and each way's markers standing right after
/// the patch or swap, standing after the final paint, and among those standing more than half a
/// pixel from the start of their unit's first counted text node; or for a refused case, what each
/// patch answered and whether the body stood unchanged.
#[must_use]
pub fn script(group: &str) -> Option<String> {
    let cases = cases(group)?;
    Some(format!(
        "{ACTIVE_RANGE_SCRIPT}\nconst previewPatch = (() => {{\n{PREVIEW_PATCH_JS}\n\
         return patch;\n}})();\nconst cases = {};\n{HARNESS}",
        Value::from(cases)
    ))
}

/// What [`check`] reads of one case: a field of the case's reading, or `null`.
fn field<'a>(case: &'a Value, name: &str) -> &'a Value {
    case.get(name).unwrap_or(&Value::Null)
}

/// The lines [`check`] fails case `case` of group `group` with, empty for a case it passes.
fn faults(group: &str, case: &Value) -> Vec<String> {
    let name = field(case, "name");
    let mut out = Vec::new();
    if field(case, "refuse") == &Value::Bool(true) {
        if field(case, "answered") != &Value::Bool(false) {
            out.push(format!("{name}: the page took a patch it must refuse"));
        }
        if field(case, "untouched") != &Value::Bool(true) {
            out.push(format!("{name}: a refused patch changed the body"));
        }
        if !field(case, "first").is_null() && field(case, "first") != &Value::Bool(true) {
            out.push(format!("{name}: the page refused the patch the first time"));
        }
        return out;
    }
    if field(case, "answered") != &json!([true, true]) {
        out.push(format!(
            "{name}: the patch and the swap answered {}",
            field(case, "answered")
        ));
    }
    if field(case, "equal") != &Value::Bool(true) {
        out.push(format!(
            "{name}: the bodies differ, first at {}",
            field(case, "apart")
        ));
    }
    if field(case, "differs")
        .as_object()
        .is_some_and(|d| !d.is_empty())
    {
        out.push(format!(
            "{name}: [patch, swap] differ in {}",
            field(case, "differs")
        ));
    }
    let viewport = field(case, "viewport");
    let second = field(case, "second");
    if !second[0].is_null() || !second[1].is_null() {
        if &second[0] != viewport || &second[1] != viewport {
            out.push(format!(
                "{name}: the second slots stand at {second}, not the viewport {viewport}"
            ));
        }
        if field(case, "landed") != field(case, "recorded") {
            out.push(format!(
                "{name}: the landings scrolled to {}, not the recorded {}",
                field(case, "landed"),
                field(case, "recorded")
            ));
        }
    }
    let kept = field(case, "kept").as_array().cloned().unwrap_or_default();
    if (group == "kept" || group == "preview") && kept.is_empty() {
        out.push(format!(
            "{name}: premise: no node was marked, so nothing reads"
        ));
    }
    for entry in &kept {
        if entry[1] != Value::Bool(true) {
            out.push(format!(
                "{name}: the node marked in a {} part is another node after the patch",
                entry[0]
            ));
        }
        if entry[2] != Value::Bool(false) {
            out.push(format!(
                "{name}: premise: the node marked in a {} part survived the swap, so the mark \
                 tells no node from another",
                entry[0]
            ));
        }
    }
    if group == "preview" {
        let key = field(case, "key");
        if key[0] != Value::Bool(true) {
            out.push(format!(
                "{name}: the key's span is another node after the rule"
            ));
        }
        if key[1] != Value::Bool(false) {
            out.push(format!(
                "{name}: premise: the key's span survived the swap, so it tells no node from another"
            ));
        }
        let held = field(case, "held");
        if &held[0] != field(case, "expected") {
            out.push(format!(
                "{name}: the rule kept {} of the older body's children, not {}",
                held[0],
                field(case, "expected")
            ));
        }
    }
    if group == "painted" && field(case, "painted")[0].as_u64().unwrap_or(0) == 0 {
        out.push(format!(
            "{name}: premise: the patched page painted no range, so nothing reads"
        ));
    }
    if group == "painted" {
        out.extend(marker_faults(case));
    }
    out
}

/// The lines [`check`] fails a case of the `painted` group with for its markers: a marker of the
/// older body standing after `patch()`, and a marker off its text after the patch or after the
/// swap. Whether the case's page drew any is the group's premise, which [`check`] judges.
fn marker_faults(case: &Value) -> Vec<String> {
    let name = field(case, "name");
    let pair = |key: &str| {
        let value = field(case, key);
        value[0].as_u64().zip(value[1].as_u64())
    };
    let (Some(_), Some(cleared), Some(astray)) = (pair("marked"), pair("cleared"), pair("astray"))
    else {
        return vec![format!(
            "{name}: the reading gives no `marked`, `cleared` and `astray` pair, so its markers \
             read nothing"
        )];
    };
    let mut out = Vec::new();
    if cleared.0 != 0 {
        out.push(format!(
            "{name}: the patch left {} marker(s) of the older body",
            cleared.0
        ));
    }
    if astray != (0, 0) {
        out.push(format!(
            "{name}: {} marker(s) stand off their text after the patch and {} after the swap",
            astray.0, astray.1
        ));
    }
    out
}

/// Judges `reading`, the string the script of group `group` returned. It answers `Ok` with a line
/// naming how many cases it judged when each case's patch left the page as its swap did, or its
/// refused patch changed nothing, and `Err` with a line naming each case that did not, or saying
/// why it judged nothing: a group [`GROUPS`] does not hold, a reading that is not the script's,
/// or one whose every case the page could not set up. In the `painted` group it also fails a
/// case whose patch left a marker of the older body standing, or whose markers stand off their
/// text after either way, and the group when no case's patched page drew a marker.
pub fn check(group: &str, reading: &str) -> Result<String, String> {
    if !GROUPS.contains(&group) {
        return Err(format!("no patch check is named {group:?}"));
    }
    let cases: Vec<Value> = serde_json::from_str(reading)
        .map_err(|e| format!("the reading is not the patch script's: {e}: {reading}"))?;
    let judged: Vec<&Value> = cases
        .iter()
        .filter(|case| field(case, "skipped") != &Value::Bool(true))
        .collect();
    if judged.is_empty() {
        return Err(format!(
            "the {group} reading holds no case it played: {reading}"
        ));
    }
    let mut faults: Vec<String> = judged.iter().flat_map(|case| faults(group, case)).collect();
    // Over the group: the page draws only the markers near its viewport, and a case can paint
    // units more than a viewport away (specs/page-search.md#a-match-with-no-rendered-text).
    if group == "painted"
        && judged
            .iter()
            .all(|case| field(case, "marked")[0].as_u64().unwrap_or(0) == 0)
    {
        faults.push(
            "premise: the patched page of every case drew no marker, so the markers read nothing"
                .to_owned(),
        );
    }
    if faults.is_empty() {
        Ok(format!(
            "{} case(s) of {group} judged, {} skipped",
            judged.len(),
            cases.len() - judged.len()
        ))
    } else {
        Err(format!(
            "a patch did not leave the page as a swap does, or took a body it must refuse \
             (specs/edit-in-place-page.md#the-patch): {}",
            faults.join("; ")
        ))
    }
}

/// The blocks of `lines`, each the range of its lines, between blank lines.
fn blocks(lines: &[&str]) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = None;
    for (at, line) in lines.iter().enumerate() {
        match (line.is_empty(), start) {
            (false, None) => start = Some(at),
            (true, Some(first)) => {
                found.push(first..at);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(first) = start {
        found.push(first..lines.len());
    }
    found
}

/// Whether the block that opens with `line` is a paragraph of the long document.
fn is_paragraph(line: &str) -> bool {
    !["#", "- ", "> ", "[^"]
        .iter()
        .any(|open| line.starts_with(open))
}

/// The unit of `units` whose first line is `line`, 1-based.
fn unit_at(units: &[[u32; 2]], line: usize) -> Value {
    units
        .iter()
        .find(|unit| usize::try_from(unit[0]).ok() == Some(line))
        .map_or(Value::Null, |unit| json!(unit))
}

/// The cost check's script, as the body of an async function, or `None` when the long document
/// holds no paragraph for it to edit.
///
/// It installs [`ACTIVE_RANGE_SCRIPT`] and, over the body [`render_body_with_projection`] writes
/// of the long document of [`DEFAULT_LINES`] lines, edits the first paragraph from block
/// [`NEAR_TOP`] on that has two lines or more and a paragraph on either side: a character typed
/// in it, and the same paragraph split after its first line, which moves the lines of every part
/// after it. For each, with that paragraph active and in view, it times as the least of [`RUNS`]
/// runs a front-end's script for the newer body: `patch()` of [`diff`]'s patch, or `swap()` of
/// the newer body, then `present()` and a layout. It times the typed character's again with a
/// string of [`RANGES`] ranges painted before and after, and the paint after the patch alone.
/// With the older body presented and nothing painted, it times a paint of a string of [`POINTS`]
/// points with no rendered text, spread over its paragraphs, and its layout.
/// It returns `{parts, replaced, moved, painted, taken, hidden, marks}`, each of the costs
/// `{patch, swap}` in milliseconds, `painted` with `painting` and the `ranges` the registry holds,
/// `taken` whether the page took every patch the script handed it, `hidden` the points' paint in
/// milliseconds and `marks` the markers it left, as a JSON string for [`cost_check`].
#[must_use]
pub fn cost_script() -> Option<String> {
    let source = generate(DEFAULT_LINES);
    let lines: Vec<&str> = source.lines().collect();
    let found = blocks(&lines);
    let at = (NEAR_TOP.max(1)..found.len().saturating_sub(1)).find(|&b| {
        found[b].len() >= 2
            && [b - 1, b, b + 1]
                .iter()
                .all(|&n| is_paragraph(lines[found[n].start]))
    })?;
    let first = found[at].start;
    let with = |changed: &[String]| {
        let mut out: Vec<String> = lines[..first]
            .iter()
            .map(|line| (*line).to_owned())
            .collect();
        out.extend(changed.iter().cloned());
        out.extend(lines[first + 1..].iter().map(|line| (*line).to_owned()));
        out.iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    };
    let typed = with(&[lines[first].replacen(' ', "x ", 1)]);
    let split = with(&[lines[first].to_owned(), String::new()]);
    let edits: Vec<Value> = [("replaced", typed), ("moved", split)]
        .iter()
        .map(|(name, newer)| {
            let e = edit(&source, newer);
            json!({
                "name": name, "newer": e.newer, "patch": e.patch,
                "before": unit_at(&e.units[0], first + 1),
                "after": unit_at(&e.units[1], first + 1),
            })
        })
        .collect();
    let older = body(&source, FROM).body.to_string();
    Some(format!(
        "{ACTIVE_RANGE_SCRIPT}\nconst older = {};\nconst edits = {};\nconst from = {FROM};\n\
         const to = {TO};\nconst runs = {RUNS};\nconst ranges = {RANGES};\n\
         const points = {POINTS};\n{COST}",
        Value::from(older),
        Value::from(edits)
    ))
}

/// Judges `reading`, the string [`cost_script`] returned. It answers `Ok` with a line that gives
/// each cost's patch and swap, their share against [`FRACTION`], and the painting's part of the
/// painted patch, and the paint of points against the typed character's patch, when each patch
/// took at most [`FRACTION`] of its swap, that paint no longer than the patch and it marked some
/// but under a tenth of [`POINTS`], and `Err` with that line naming each that did not, or saying
/// why it judged nothing: a reading that is not the script's, a body of under a thousand parts, a
/// paint that left no range, a patch the page refused or an edit that carries none, a swap that
/// reads no time, or no paint of points.
pub fn cost_check(reading: &str) -> Result<String, String> {
    let costs: Value = serde_json::from_str(reading)
        .map_err(|e| format!("the reading is not the patch cost script's: {e}: {reading}"))?;
    let parts = costs["parts"].as_u64().unwrap_or(0);
    let ranges = costs["painted"]["ranges"].as_u64().unwrap_or(0);
    if parts < 1000 || ranges == 0 {
        return Err(format!(
            "the body holds {parts} part(s) and the paint left {ranges} range(s), so nothing \
             reads: {reading}"
        ));
    }
    if costs["taken"].as_bool() != Some(true) {
        return Err(format!(
            "the page refused a patch the script timed, or an edit carries none, so nothing \
             reads: {reading}"
        ));
    }
    let mut lines = Vec::new();
    let mut past = Vec::new();
    for name in ["replaced", "moved", "painted"] {
        let (patch, swap) = (costs[name]["patch"].as_f64(), costs[name]["swap"].as_f64());
        let (Some(patch), Some(swap)) = (patch, swap) else {
            return Err(format!(
                "the cost `{name}` has no patch and swap time: {reading}"
            ));
        };
        if swap <= 0.0 {
            return Err(format!(
                "the cost `{name}` reads a swap of {swap} ms: {reading}"
            ));
        }
        let share = patch / swap;
        let line = format!("`{name}` {patch} ms against {swap} ms, {share:.3} of {FRACTION}");
        if share > FRACTION {
            past.push(line.clone());
        }
        lines.push(line);
    }
    let painting = costs["painted"]["painting"].as_f64().unwrap_or(f64::NAN);
    let patch = costs["replaced"]["patch"].as_f64().unwrap_or(f64::NAN);
    let (Some(hidden), Some(marks)) = (costs["hidden"].as_f64(), costs["marks"].as_u64()) else {
        return Err(format!(
            "the reading gives no `hidden` paint of points with its `marks`, so nothing reads: \
             {reading}"
        ));
    };
    // Clamped so that `marks * 10` cannot overflow; any count past `POINTS / 10` fails alike.
    let marks = usize::try_from(marks).unwrap_or(POINTS).min(POINTS);
    let mut dear = Vec::new();
    if hidden > patch {
        dear.push(format!(
            "`hidden` {hidden} ms is dearer than the typed patch's {patch} ms, so a key pays more \
             for its markers than for a patch (specs/page-search.md#a-match-with-no-rendered-text)"
        ));
    }
    if marks == 0 || marks * 10 >= POINTS {
        dear.push(format!(
            "`hidden` marked {marks} of {POINTS} points, none or not only those near the viewport \
             (specs/page-search.md#a-match-with-no-rendered-text)"
        ));
    }
    let all = format!(
        "{}; painting again {painting} ms; `hidden` {hidden} ms against the typed patch's \
         {patch} ms, {marks} of {POINTS} points marked",
        lines.join("; ")
    );
    let mut failed = Vec::new();
    if !past.is_empty() {
        failed.push(format!(
            "a patch costs more than {FRACTION} of a swap of the same body, so it does work \
             a swap does (specs/edit-in-place-page.md#the-patch): {}",
            past.join("; ")
        ));
    }
    failed.extend(dear);
    if failed.is_empty() {
        Ok(all)
    } else {
        Err(format!("{}; every cost: {all}", failed.join("; ")))
    }
}
