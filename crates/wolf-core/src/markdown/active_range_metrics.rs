//! The active range's check: a [`Fixture`] lists steps, [`Fixture::scenario_script`] composes
//! the script that installs [`ACTIVE_RANGE_SCRIPT`] in a loaded preview page, runs the steps and
//! reads the page before the first and after each, and [`check`] judges those readings against
//! specs/edit-in-place-page.md#active-range.
//!
//! Each front-end runs the scenario through its web view's call-async API, which awaits the
//! script's promise, and passes the string it returns to `check`. The rules are written here
//! once, for both front-ends; a front-end's test asserts that `check` finds no violation.
//!
//! A present step composes a [`Presentation`] from sample rows, and `check` judges the rows,
//! runs, strips and cursor the page draws against it, and the cell `metrics()` answers at every
//! reading.
//!
//! A step may declare a premise about where its slot, or the cursor's row in it, lies against
//! the viewport, which `check` judges too, so a viewport that does not set up the step's case
//! fails rather than passing it.
//!
//! `check` keeps the rule by which `present()` holds a presentation back, and judges a step it
//! holds back against the page as it stood before the step, and a `lapse` step against the bound.

use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;
use serde_json::Value;

use super::active_range::{ACTIVE_RANGE_SCRIPT, HOLD_MS};
use super::presentation::Presentation;
use super::projection::{paint_string, PagePoint, PageRange, PaintSet, SourceRange, SEARCH_SET};
use super::raw_text::{RawNode, RawTexts};
use super::slice::{PageView, Shown, ViewedFrame};
use super::{
    code_blocks, render_body_with_projection, render_body_with_raw, unit_table, BlockHighlight,
    HighlightSpan, HighlightStyle, RenderedBody,
};
use crate::render::{PageScroll, RowAt};

mod rows;

/// How far apart two positions may read and still be equal: below WebKit's 1/64 px layout
/// unit, as the stylesheet check's.
const TOLERANCE_PX: f64 = 0.01;

/// How long a `lapse` step waits, in milliseconds from the present step before it, for the page
/// to draw the presentation it holds back: far past [`HOLD_MS`], since a page never shown, as a
/// worker's web view is, can run its timers late.
const LAPSE_CEILING_MS: u32 = 5000;

/// How long a `fail-face` step waits, in milliseconds from its second ask, for the page's
/// `wolfcell`: far past the few milliseconds the failed load took in either engine, as
/// [`LAPSE_CEILING_MS`] is past [`HOLD_MS`].
const SETTLE_CEILING_MS: u32 = 5000;

/// The opening line of a fixture's expectation block, trimmed.
const EXPECT_OPEN: &str = "<!-- expect";

/// The closing line of a fixture's expectation block, trimmed.
const EXPECT_CLOSE: &str = "-->";

/// The expectation-block word that asks the activations to cover every kind of leaf.
const EVERY_KIND: &str = "every-kind";

/// The expectation-block word that names the words whose display the steps judge.
const WATCH: &str = "watch";

/// The expectation-block word that counts the footnote definitions' labels the page holds.
const FOOTNOTES: &str = "footnotes";

/// The expectation-block word that renders the pushed body's code blocks highlighted.
const HIGHLIGHT: &str = "highlight";

/// The colour of every span of a code block the `highlight` word highlights.
const HIGHLIGHT_COLOR: u32 = 0x00c0_7030;

/// The kinds of tag `every-kind` asks the activations to cover, as [`kind_class`] names them.
const KINDS: [&str; 8] = ["p", "heading", "pre", "table", "hr", "item", "run", "raw"];

/// The scenario's code before the page logic: it keeps the page's own `scrollTo`, and records
/// every scroll call made through the page's scroll APIs in `calls`.
const SCENARIO_HEAD: &str = r##"await document.fonts.ready;
const rawScrollTo = window.scrollTo.bind(window);
const calls = [];
const record = (name, args) => {
  calls.push({
    name,
    args: Array.from(args, (a) => (a === undefined ? null : JSON.parse(JSON.stringify(a)))),
  });
};
for (const [target, name, label] of [
  [window, 'scrollTo', 'scrollTo'],
  [window, 'scroll', 'scroll'],
  [window, 'scrollBy', 'scrollBy'],
  [Element.prototype, 'scrollTo', 'Element.scrollTo'],
  [Element.prototype, 'scroll', 'Element.scroll'],
  [Element.prototype, 'scrollBy', 'Element.scrollBy'],
  [Element.prototype, 'scrollIntoView', 'Element.scrollIntoView'],
]) {
  const original = target[name];
  target[name] = function (...args) {
    record(label, args);
    return original.apply(this, args);
  };
}
for (const name of ['scrollTop', 'scrollLeft']) {
  const descriptor = Object.getOwnPropertyDescriptor(Element.prototype, name);
  Object.defineProperty(Element.prototype, name, {
    ...descriptor,
    set(value) {
      record('Element.' + name + '=', [value]);
      descriptor.set.call(this, value);
    },
  });
}
"##;

/// The scenario's code after the page logic: `read()` reads the page, and the loop runs each
/// step of `STEPS`, which [`Fixture::scenario_script`] defines before it with the labels of
/// `WATCHED`.
const SCENARIO_TAIL: &str = r##"
const NAMED = /^(\d+)-(\d+) (\S+)$/;
const OPENING = /^wolf-unit (.+)$/;
const LABEL = 'div.footnote-definition > sup.footnote-definition-label';
// Tags are read as the page logic reads them: by the key the body's first node declares.
// See specs/preview.md#the-key
const keyOf = () => {
  const first = document.body.firstChild;
  return first && first.nodeType === Node.ELEMENT_NODE ? first.getAttribute('data-wolf-key') : null;
};
// The unit, `F-L`, a tag's value names with the page's key, or null.
const unitOf = (value, key) => {
  const m = value === null ? null : NAMED.exec(value);
  return m && m[3] === key ? m[1] + '-' + m[2] : null;
};
// The document's origin is the corner of the root's margin box, wherever its margins put the root.
const origin = () => {
  const root = document.documentElement;
  const box = root.getBoundingClientRect();
  const style = getComputedStyle(root);
  return {
    left: box.left - parseFloat(style.marginLeft),
    top: box.top - parseFloat(style.marginTop),
  };
};
const toDoc = (r) => {
  const d = origin();
  return { top: r.top - d.top, bottom: r.bottom - d.top, left: r.left - d.left, right: r.right - d.left };
};
const rangeBox = (range) => {
  const rects = Array.from(range.getClientRects()).filter((r) => r.width > 0 || r.height > 0);
  if (rects.length === 0) {
    return null;
  }
  return toDoc({
    top: Math.min(...rects.map((r) => r.top)),
    bottom: Math.max(...rects.map((r) => r.bottom)),
    left: Math.min(...rects.map((r) => r.left)),
    right: Math.max(...rects.map((r) => r.right)),
  });
};
const holdsOther = (node, unit) => {
  const key = keyOf();
  const walker = document.createTreeWalker(
    node,
    NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT,
  );
  for (let n = walker.currentNode; n; n = walker.nextNode()) {
    const m = n.nodeType === Node.COMMENT_NODE ? OPENING.exec(n.data) : null;
    const element = n.nodeType === Node.ELEMENT_NODE;
    const name = unitOf(m ? m[1] : element ? n.getAttribute('data-wolf-unit') : null, key);
    if (name !== null && name !== unit) {
      return true;
    }
  }
  return false;
};
const between = (start, unit, isEnd) => {
  const range = document.createRange();
  range.setStartAfter(start);
  let end = start.nextSibling;
  while (end && !isEnd(end) && !holdsOther(end, unit)) {
    end = end.nextSibling;
  }
  if (end) {
    range.setEndBefore(end);
  } else {
    range.setEnd(start.parentNode, start.parentNode.childNodes.length);
  }
  return range;
};
const pxOf = (value) => {
  const n = parseFloat(value);
  return Number.isFinite(n) ? n : 0;
};
// A tag's block's computed size and px line height, where its box's left edge and its text start
// while it lays out a box, its left border and padding, and its background colour.
const blockGeometry = (block) => {
  const s = getComputedStyle(block);
  const indent = s.textIndent.endsWith('px') ? Math.max(0, pxOf(s.textIndent)) : 0;
  const sides = pxOf(s.borderLeftWidth) + pxOf(s.paddingLeft);
  const edge = block.getClientRects().length > 0 ? toDoc(block.getBoundingClientRect()).left : null;
  return {
    size: s.fontSize,
    line: s.lineHeight.endsWith('px') ? parseFloat(s.lineHeight) : null,
    text: edge === null ? null : edge + sides + indent,
    edge,
    sides,
    background: s.backgroundColor,
  };
};
const tags = (root) => {
  const key = keyOf();
  const found = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT);
  for (let node = walker.currentNode; node; node = walker.nextNode()) {
    if (node.nodeType === Node.COMMENT_NODE) {
      const m = OPENING.exec(node.data);
      const unit = m ? unitOf(m[1], key) : null;
      if (unit !== null) {
        const closing = '/wolf-unit ' + unit + ' ' + key;
        const box = rangeBox(
          between(node, unit, (n) => n.nodeType === Node.COMMENT_NODE && n.data === closing),
        );
        found.push({
          unit,
          kind: 'raw',
          tag: '#comment',
          displayed: box !== null,
          rect: box,
          ...blockGeometry(node.parentElement),
        });
      }
      continue;
    }
    const unit = unitOf(node.getAttribute('data-wolf-unit'), key);
    if (unit === null) {
      continue;
    }
    const tag = node.tagName.toLowerCase();
    if (tag === 'span') {
      const box = rangeBox(
        between(
          node,
          unit,
          (n) =>
            n.nodeType === Node.ELEMENT_NODE &&
            n.getAttribute('data-wolf-unit-end') === unit + ' ' + key,
        ),
      );
      found.push({
        unit,
        kind: 'run',
        tag,
        displayed: box !== null,
        rect: box,
        ...blockGeometry(node.parentElement),
      });
    } else if (tag === 'li') {
      const displayed = getComputedStyle(node).listStyleType !== 'none';
      found.push({
        unit,
        kind: 'item',
        tag,
        displayed,
        rect: displayed ? toDoc(node.getBoundingClientRect()) : null,
        ...blockGeometry(node),
      });
    } else {
      const displayed = node.getClientRects().length > 0;
      found.push({
        unit,
        kind: 'element',
        tag,
        displayed,
        rect: displayed ? toDoc(node.getBoundingClientRect()) : null,
        ...blockGeometry(node),
      });
    }
  }
  return found;
};
// A code block's face and advance as one among the body's children has them, in a holder of no
// class, and the advance at each of `sizes`. See specs/edit-in-place-page.md#the-cell
const probe = (sizes) => {
  const holder = document.createElement('div');
  const clip = 'position: absolute; top: 0; left: 0; width: 0; height: 0; overflow: hidden';
  holder.setAttribute('style', clip);
  const pre = document.createElement('pre');
  const code = document.createElement('code');
  const span = document.createElement('span');
  span.textContent = '0'.repeat(100);
  code.appendChild(span);
  const sized = sizes.map((size) => {
    const el = document.createElement('span');
    el.style.setProperty('font-size', size);
    el.textContent = '0'.repeat(100);
    code.appendChild(el);
    return [size, el];
  });
  pre.appendChild(code);
  holder.appendChild(pre);
  document.body.appendChild(holder);
  const style = getComputedStyle(code);
  const read = {
    advance: span.getBoundingClientRect().width / 100,
    codeFace: { family: style.fontFamily, size: style.fontSize },
    advances: Object.fromEntries(
      sized.map(([size, el]) => [size, el.getBoundingClientRect().width / 100]),
    ),
  };
  holder.remove();
  return read;
};
const rowsReading = () => {
  const container = document.querySelector('.wolf-rows');
  if (!container) {
    return null;
  }
  const cs = getComputedStyle(container);
  const strip = (el) => el.classList.contains('wolf-strip');
  const lines = Array.from(container.querySelectorAll('.wolf-row'), (row) => ({
    row: Number(row.getAttribute('data-row')),
    rect: toDoc(row.getBoundingClientRect()),
    runs: Array.from(row.children).filter((el) => !strip(el)).map((span) => {
      const s = getComputedStyle(span);
      return {
        rect: toDoc(span.getBoundingClientRect()),
        text: span.textContent,
        color: s.color,
        background: s.backgroundColor,
        weight: s.fontWeight,
        style: s.fontStyle,
        decoration: s.textDecorationLine,
        decorationStyle: s.textDecorationStyle,
        decorationColor: s.textDecorationColor,
      };
    }),
    strips: Array.from(row.children).filter(strip).map((el) => ({
      rect: toDoc(el.getBoundingClientRect()),
      background: getComputedStyle(el).backgroundColor,
    })),
  })).sort((a, b) => a.row - b.row);
  const box = container.querySelector('.wolf-cursor');
  const s = box ? getComputedStyle(box) : null;
  return {
    family: cs.fontFamily,
    size: cs.fontSize,
    lineHeight: cs.lineHeight,
    ligatures: cs.fontVariantLigatures,
    kerning: cs.fontKerning,
    whiteSpace: cs.whiteSpace,
    userSelect: cs.userSelect || cs.webkitUserSelect,
    lines,
    cursor: box
      ? {
          rect: toDoc(box.getBoundingClientRect()),
          background: s.backgroundColor,
          borderColor: s.borderTopColor,
          borderWidth: s.borderTopWidth,
          text: box.textContent,
          color: s.color,
        }
      : null,
  };
};
// What a mutation of the slot's subtree touched: a row by its index, the cursor, the rows'
// container or the slot itself.
const mutation = (record) => {
  const nodes = [record.target, ...record.addedNodes, ...record.removedNodes];
  const element = (n) => (n.nodeType === Node.ELEMENT_NODE ? n : n.parentElement);
  for (const [selector, name] of [
    ['.wolf-row', (el) => 'row ' + el.getAttribute('data-row')],
    ['.wolf-cursor', () => 'cursor'],
    ['.wolf-rows', () => 'rows'],
  ]) {
    for (const node of nodes) {
      const found = element(node) && element(node).closest(selector);
      if (found) {
        return name(found);
      }
    }
  }
  return 'slot';
};
// The unit a node is a tag of, or null.
const tagUnit = (node, key) => {
  if (node.nodeType === Node.COMMENT_NODE) {
    const m = OPENING.exec(node.data);
    return m ? unitOf(m[1], key) : null;
  }
  return node.nodeType === Node.ELEMENT_NODE ? unitOf(node.getAttribute('data-wolf-unit'), key) : null;
};
// Where a slot stands: the units of the last tag before it, of the first tag after it, and of
// its parent when that is a tag.
const placeOf = (slot) => {
  const key = keyOf();
  const walker = document.createTreeWalker(
    document.body,
    NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT,
  );
  let before = null;
  let after = null;
  let past = false;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (node === slot) {
      past = true;
      continue;
    }
    if (slot.contains(node)) {
      continue;
    }
    const unit = tagUnit(node, key);
    if (unit === null) {
      continue;
    }
    if (!past) {
      before = unit;
    } else {
      after = unit;
      break;
    }
  }
  return { before, after, holder: slot.parentNode ? tagUnit(slot.parentNode, key) : null };
};
const unquote = (family) => family.trim().replace(/^["']|["']$/g, '');
// Each watched label's places in the body's text outside the slot, and those a box shows.
const watchedReading = () =>
  WATCHED.map((label) => {
    let shown = 0;
    let total = 0;
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (node.parentElement && node.parentElement.closest('.wolf-slot')) {
        continue;
      }
      const words = /[A-Za-z0-9]+/g;
      for (let m = words.exec(node.data); m; m = words.exec(node.data)) {
        if (m[0] !== label) {
          continue;
        }
        total += 1;
        const range = document.createRange();
        range.setStart(node, m.index);
        range.setEnd(node, m.index + m[0].length);
        if (Array.from(range.getClientRects()).some((r) => r.width > 0 || r.height > 0)) {
          shown += 1;
        }
      }
    }
    return { label, shown, total };
  });
// The keyed unit whose rendered form holds `node`: an element tag around it, or a run's start
// span or a raw-markup block's opening comment before it at some level.
const carrierOf = (node, key) => {
  for (let n = node; n && n !== document.body; n = n.parentNode) {
    if (n.nodeType === Node.ELEMENT_NODE && n.tagName !== 'SPAN') {
      const unit = unitOf(n.getAttribute('data-wolf-unit'), key);
      if (unit !== null) {
        return unit;
      }
    }
    for (let s = n.previousSibling; s; s = s.previousSibling) {
      if (s.nodeType === Node.COMMENT_NODE) {
        const closing = /^\/wolf-unit (.+)$/.exec(s.data);
        if (closing && unitOf(closing[1], key) !== null) {
          break;
        }
        const opening = OPENING.exec(s.data);
        const unit = opening && unitOf(opening[1], key);
        if (unit) {
          return unit;
        }
        continue;
      }
      if (s.nodeType !== Node.ELEMENT_NODE) {
        continue;
      }
      if (unitOf(s.getAttribute('data-wolf-unit-end'), key) !== null) {
        break;
      }
      const unit = s.tagName === 'SPAN' ? unitOf(s.getAttribute('data-wolf-unit'), key) : null;
      if (unit !== null) {
        return unit;
      }
    }
  }
  return null;
};
const onBody = (node) => node.isConnected && document.body.contains(node);
// A registered range's text, through one live range the reading keeps, since a static range has
// no `toString()`.
const reader = document.createRange();
const textOf = (r) => {
  reader.setStart(r.startContainer, r.startOffset);
  reader.setEnd(r.endContainer, r.endOffset);
  return reader.toString();
};
// Each highlight the registry holds under a `wolf-` name, with each range's text and carrier.
const paintedReading = () => {
  const key = keyOf();
  const sets = [];
  for (const [name, highlight] of CSS.highlights) {
    if (!name.startsWith('wolf-')) {
      continue;
    }
    sets.push({
      name,
      priority: highlight.priority,
      ranges: Array.from(highlight, (r) => ({
        text: textOf(r),
        unit: carrierOf(r.startContainer, key),
        onBody: onBody(r.startContainer) && onBody(r.endContainer),
      })),
    });
  }
  return sets;
};
// The points of the latest paint step's string, every set's in order.
let latestPoints = [];
// A unit's rendered text nodes, by the scenario's own walk of its tags.
// See specs/page-projection.md#a-units-rendered-text
const STRUCTURE = new Set(['TABLE', 'THEAD', 'TBODY', 'TFOOT', 'TR']);
const counted = (n) =>
  n.parentElement !== null &&
  !STRUCTURE.has(n.parentElement.tagName) &&
  n.parentElement.closest('math, .wolf-slot') === null;
const textNodes = (root, out) => {
  if (root.nodeType === Node.TEXT_NODE) {
    if (counted(root)) {
      out.push(root);
    }
    return;
  }
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    if (counted(n)) {
      out.push(n);
    }
  }
};
const renderedText = (unit) => {
  const key = keyOf();
  const out = [];
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_ELEMENT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (unitOf(node.getAttribute('data-wolf-unit'), key) !== unit) {
      continue;
    }
    if (node.tagName !== 'SPAN') {
      textNodes(node, out);
      continue;
    }
    const end = unit + ' ' + key;
    for (let n = node.nextSibling; n; n = n.nextSibling) {
      const closes = n.nodeType === Node.ELEMENT_NODE && n.getAttribute('data-wolf-unit-end') === end;
      if (closes || holdsOther(n, unit)) {
        break;
      }
      textNodes(n, out);
    }
  }
  return out;
};
// The text node and UTF-16 index before the character at UTF-8 byte `offset` of `nodes`, or
// after the last one at the text's length, or null.
const caretOf = (nodes, offset) => {
  let at = 0;
  for (const node of nodes) {
    let i = 0;
    let b = at;
    while (i < node.data.length && b < offset) {
      const c = node.data.codePointAt(i);
      b += c < 0x80 ? 1 : c < 0x800 ? 2 : c < 0x10000 ? 3 : 4;
      i += c < 0x10000 ? 1 : 2;
    }
    if (b >= offset && i < node.data.length) {
      return b === offset ? { node, index: i } : null;
    }
    at = b;
  }
  const tail = nodes[nodes.length - 1];
  return tail && at === offset ? { node: tail, index: tail.data.length } : null;
};
// The markers' layers, the markers, and each point of the latest paint step with its caret.
const matchMarksReading = () => {
  const head = document.body.firstChild;
  const layers = Array.from(document.querySelectorAll('div.wolf-marks'), (layer) => {
    const s = getComputedStyle(layer);
    return { inKey: layer.parentNode === head, zIndex: s.zIndex, pointerEvents: s.pointerEvents };
  });
  const placed = Array.from(document.querySelectorAll('div.wolf-mark'), (el) => {
    const b = el.getBoundingClientRect();
    return {
      at: el.getAttribute('data-wolf-at'),
      inLayer: el.parentElement !== null && el.parentElement.matches('div.wolf-marks'),
      left: b.left,
      top: b.top,
      width: b.width,
      height: b.height,
      background: getComputedStyle(el).backgroundColor,
    };
  });
  const texts = new Map();
  const points = latestPoints.map(([first, last, offset]) => {
    const unit = first + '-' + last;
    if (!texts.has(unit)) {
      texts.set(unit, renderedText(unit));
    }
    const at = unit + ' ' + offset;
    const caret = caretOf(texts.get(unit), offset);
    if (caret === null) {
      return { at, caret: null, em: null, background: null };
    }
    reader.setStart(caret.node, caret.index);
    reader.setEnd(caret.node, caret.index);
    const r = reader.getClientRects()[0];
    const parent = caret.node.parentElement;
    return {
      at,
      caret: r ? { left: r.left, top: r.top, height: r.height } : null,
      em: parseFloat(getComputedStyle(parent).fontSize),
      background: getComputedStyle(parent, '::highlight(wolf-search)').backgroundColor,
    };
  });
  return { layers, placed, points };
};
const fixed = (slot) => getComputedStyle(slot).position === 'fixed';
// The slots fixed over the viewport, the window shown whole's: the first one's viewport box, its
// parent's class, a 5 by 5 grid of viewport points it holds, and its rows in the viewport.
const wholeReading = () => {
  const found = Array.from(document.querySelectorAll('.wolf-slot')).filter(fixed);
  if (found.length === 0) {
    return null;
  }
  const slot = found[0];
  const root = document.documentElement;
  const [width, height] = [root.clientWidth, root.clientHeight];
  const points = [];
  for (let i = 0; i < 5; i++) {
    for (let j = 0; j < 5; j++) {
      const hit = document.elementFromPoint(1 + ((width - 2) * i) / 4, 1 + ((height - 2) * j) / 4);
      points.push(hit !== null && slot.contains(hit));
    }
  }
  const r = slot.getBoundingClientRect();
  return {
    count: found.length,
    rect: { top: r.top, bottom: r.bottom, left: r.left, right: r.right },
    width,
    height,
    nested: slot.parentElement !== null && slot.parentElement.classList.contains('wolf-slot'),
    points,
    rows: Array.from(slot.querySelectorAll('.wolf-row'), (el) => {
      const b = el.getBoundingClientRect();
      const row = Number(el.getAttribute('data-row'));
      const strips = el.querySelectorAll('.wolf-strip').length;
      return { row, top: b.top, left: b.left, text: el.textContent, strips };
    }).sort((a, b) => a.row - b.row),
  };
};
// What a present step's records on the body touched: how many added or removed the body's own
// children, and the units whose tags an attribute record or a child-list record names.
const bodyReading = (records) => {
  const key = keyOf();
  const units = new Set();
  let children = 0;
  for (const record of records) {
    const nodes = record.type === 'attributes'
      ? [record.target]
      : [...record.addedNodes, ...record.removedNodes];
    if (record.type === 'childList' && record.target === document.body && nodes.length > 0) {
      children += 1;
    }
    for (const node of nodes) {
      const unit = tagUnit(node, key);
      if (unit !== null) {
        units.add(unit);
      }
    }
  }
  return { children, units: Array.from(units).sort() };
};
const read = (mutated, cells, unsettled, views) => {
  const body = document.body;
  const style = getComputedStyle(body);
  const outer = toDoc(body.getBoundingClientRect());
  const units = tags(body);
  const measured = probe([...new Set([style.fontSize, ...units.map((tag) => tag.size)])]);
  const face = unquote(measured.codeFace.family.split(',')[0]);
  const slots = Array.from(document.querySelectorAll('.wolf-slot'))
    .filter((slot) => !fixed(slot))
    .map((slot) => ({
      ...toDoc(slot.getBoundingClientRect()),
      background: getComputedStyle(slot).backgroundColor,
      empty: slot.childNodes.length === 0,
      place: placeOf(slot),
    }));
  const whole = wholeReading();
  const markers = Array.from(body.querySelectorAll('li'), (li) => {
    const first = tags(li)[0];
    return {
      first: first ? first.unit : null,
      shown: getComputedStyle(li).listStyleType !== 'none',
    };
  });
  const labels = Array.from(body.querySelectorAll(LABEL), (label) => {
    const first = tags(label.parentNode)[0];
    const shown = label.getClientRects().length > 0;
    return {
      first: first ? first.unit : null,
      shown,
      rect: shown ? toDoc(label.getBoundingClientRect()) : null,
      against: first ? first.rect : toDoc(label.parentNode.getBoundingClientRect()),
    };
  });
  return {
    scrollX: window.scrollX,
    scrollY: window.scrollY,
    innerHeight: window.innerHeight,
    scrollMax: document.documentElement.scrollHeight - window.innerHeight,
    scrollWidth: document.documentElement.scrollWidth,
    column: {
      left: outer.left + parseFloat(style.paddingLeft) + parseFloat(style.borderLeftWidth),
      right: outer.right - parseFloat(style.paddingRight) - parseFloat(style.borderRightWidth),
    },
    background: style.backgroundColor,
    slots,
    reported: window.__wolfInPlace.slot(),
    units,
    markers,
    labels,
    watched: watchedReading(),
    calls: calls.slice(),
    cell: window.__wolfInPlace.metrics(),
    advance: measured.advance,
    advances: measured.advances,
    bodySize: style.fontSize,
    bodyLine: style.lineHeight.endsWith('px') ? parseFloat(style.lineHeight) : null,
    baseline: parseFloat(style.getPropertyValue('--wolf-baseline')),
    bodyTop: outer.top,
    bodyColor: style.color,
    codeFace: measured.codeFace,
    rows: rowsReading(),
    mutated,
    cells: cells.map(([row, col]) => ({ row, col, box: window.__wolfInPlace.cell(row, col) })),
    origin: origin(),
    codeFaces: Array.from(document.fonts)
      .filter((f) => unquote(f.family) === face && f.style === 'normal')
      .map((f) => f.status),
    unsettled,
    views,
    painted: paintedReading(),
    matchMarks: matchMarksReading(),
    whole,
  };
};
// The body is swapped in as each front-end swaps a pushed one, through the page logic.
const swapBody = () => logic.swap(PUSHED);
// The first box of `needle` in one text node of the body outside the slot, in the viewport.
const needleBox = (needle) => {
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const at = node.data.indexOf(needle);
    if (at < 0 || (node.parentElement && node.parentElement.closest('.wolf-slot'))) {
      continue;
    }
    const range = document.createRange();
    range.setStart(node, at);
    range.setEnd(node, at + needle.length);
    const rects = Array.from(range.getClientRects()).filter((r) => r.width > 0 || r.height > 0);
    return rects.length > 0 ? rects[0] : null;
  }
  return null;
};
// The box of the label of the footnote definition whose text holds `needle` outside the slot, in
// the viewport, or null while it shows none.
const labelBox = (needle) => {
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const element = node.parentElement;
    if (!node.data.includes(needle) || !element || element.closest('.wolf-slot')) {
      continue;
    }
    const holder = element.closest('div.footnote-definition');
    const label = holder && Array.from(holder.children).find((child) => child.matches(LABEL));
    return label && label.getClientRects().length > 0 ? label.getBoundingClientRect() : null;
  }
  return null;
};
// Each displayed unit's box in the viewport, as `{unit, top, bottom}`, in document order.
const unitRects = () => {
  const d = origin();
  const units = [];
  for (const tag of tags(document.body)) {
    if (!tag.displayed || tag.rect === null) {
      continue;
    }
    const top = tag.rect.top + d.top;
    const bottom = tag.rect.bottom + d.top;
    const was = units.find((u) => u.unit === tag.unit);
    if (was) {
      was.top = Math.min(was.top, top);
      was.bottom = Math.max(was.bottom, bottom);
    } else {
      units.push({ unit: tag.unit, top, bottom });
    }
  }
  return units;
};
// The point a hit step asks `hit()` about in the viewport, the heights a `gap` or `below` point
// lies between, an `indent` point's slot's left less the column's, and what `hit()` answers there.
const hitReading = (step) => {
  const root = document.documentElement.getBoundingClientRect();
  const outer = document.body.getBoundingClientRect();
  const style = getComputedStyle(document.body);
  const left = outer.left + parseFloat(style.paddingLeft) + parseFloat(style.borderLeftWidth);
  const right = outer.right - parseFloat(style.paddingRight) - parseFloat(style.borderRightWidth);
  const middle = (left + right) / 2;
  let point = null;
  let between = null;
  let indent = null;
  if (step.kind === 'indent') {
    const slot = Array.from(document.querySelectorAll('.wolf-slot')).find((s) => !fixed(s));
    if (slot) {
      const r = slot.getBoundingClientRect();
      const row = slot.querySelector('.wolf-row[data-row="' + step.row + '"]');
      const cell = logic.metrics();
      indent = r.left - left;
      if (row) {
        const b = row.getBoundingClientRect();
        point = { x: (left + r.left) / 2, y: (b.top + b.bottom) / 2 };
      } else if (cell) {
        point = { x: (left + r.left) / 2, y: r.top + (step.anchor + step.row + 0.5) * cell.height };
      }
    }
  } else if (step.kind === 'cell') {
    const box = logic.cell(step.row, step.col);
    const slot = document.querySelector('.wolf-slot');
    const cell = logic.metrics();
    if (box) {
      point = { x: box.left + box.width / 2, y: box.top + box.height / 2 };
    } else if (slot && cell) {
      const r = slot.getBoundingClientRect();
      point = {
        x: r.left + (step.col + 0.5) * cell.width,
        y: r.top + (step.anchor + step.row + 0.5) * cell.height,
      };
    }
  } else if (step.kind === 'gap') {
    const units = unitRects();
    const at = units.findIndex((u) => u.unit === step.unit);
    if (at > 0) {
      between = [units[at - 1].bottom, units[at].top];
    }
  } else if (step.kind === 'below') {
    const units = unitRects();
    if (units.length > 0) {
      between = [Math.max(...units.map((u) => u.bottom)), Math.min(window.innerHeight, root.bottom)];
    }
  } else if (step.kind === 'footnote') {
    const box = labelBox(step.needle);
    if (box) {
      point = { x: (box.left + box.right) / 2, y: (box.top + box.bottom) / 2 };
    }
  } else {
    const box = needleBox(step.needle);
    if (box) {
      const x = { left: root.left / 2, right: (root.right + window.innerWidth) / 2 }[step.kind];
      point = { x: x ?? box.left + box.width / 2, y: box.top + box.height / 2 };
    }
  }
  if (between !== null) {
    point = { x: middle, y: (between[0] + between[1]) / 2 };
  }
  return {
    x: point && point.x,
    y: point && point.y,
    between,
    answer: point ? logic.hit(point.x, point.y) : null,
    rootLeft: root.left,
    rootRight: root.right,
    innerWidth: window.innerWidth,
    indent,
  };
};
// The first `details` element among the nodes of `unit`'s form: after its opening comment for a
// raw-markup block, else inside its tagged element.
const detailsOf = (unit) => {
  const key = keyOf();
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    if (n.nodeType === Node.ELEMENT_NODE) {
      const found = unitOf(n.getAttribute('data-wolf-unit'), key) === unit && n.querySelector('details');
      if (found) {
        return found;
      }
      continue;
    }
    const m = OPENING.exec(n.data);
    if (!m || unitOf(m[1], key) !== unit) {
      continue;
    }
    const end = '/wolf-unit ' + m[1];
    for (let s = n.nextSibling; s; s = s.nextSibling) {
      if ((s.nodeType === Node.COMMENT_NODE && s.data === end) || holdsOther(s, unit)) {
        break;
      }
      const found = s.nodeType === Node.ELEMENT_NODE && (s.matches('details') ? s : s.querySelector('details'));
      if (found) {
        return found;
      }
    }
  }
  return null;
};
// A code face whose `src` holds no font, so its load ends in `error`. Its `swap`, as the page's
// faces have, makes WebKit read `error` while the load is still in progress too.
const FAIL_FACE_CSS = `
@font-face {
  font-family: 'Wolf Unloadable';
  font-display: swap;
  src: url(data:font/ttf;base64,AAAA);
}
body.wolf-markdown code { font-family: 'Wolf Unloadable', monospace !important; }
`;
// A regina worker's never-shown window fires no scroll event, though outside one the engine fires
// its own, so a scroll step dispatches one. See specs/page-search.md#a-match-with-no-rendered-text
const scrolled = () => window.dispatchEvent(new Event('scroll'));
// Whether a mutation record is the markers' own: their layer's, or one adding or removing it.
const isMarks = (node) =>
  node.nodeType === Node.ELEMENT_NODE && node.closest('.wolf-marks') !== null;
const ofMarks = (r) =>
  isMarks(r.target) ||
  (r.type === 'childList' && [...r.addedNodes, ...r.removedNodes].every(isMarks));
const logic = window.__wolfInPlace;
// The `wolfgrid` events the page sent during the step being run.
let grids = 0;
window.addEventListener('wolfgrid', () => {
  grids += 1;
});
// The first measurement starts the code face's load, which `fonts.ready` then awaits.
logic.metrics();
await document.fonts.ready;
const before = read([], [[0, 0]], null, null);
before.grids = 0;
const readings = [];
// The top the latest text hit answered, which a present step's click carries.
let hitTop = 0;
// The latest present step's presentation and when it was handed over, which `lapse` waits on.
let handed = null;
for (const step of STEPS) {
  calls.length = 0;
  grids = 0;
  // Asked before the observers start, as asking can add the probe to the body.
  if (step.grid) {
    const m = logic.metrics();
    step.presentation.frame.columns = m === null ? 0 : m.columns;
  }
  let lapsed;
  let unsettled = null;
  let restyled = null;
  let views = null;
  let paintMutations = null;
  let hit = null;
  let readAnswer = null;
  if (step.presentation && step.presentation.frame.click.seq > 0) {
    step.presentation.frame.click.top = hitTop;
  }
  const standing = document.querySelector('.wolf-slot');
  const observer = standing ? new MutationObserver(() => {}) : null;
  if (observer) {
    observer.observe(standing, {
      subtree: true,
      childList: true,
      attributes: true,
      characterData: true,
    });
  }
  const presenting = step.op === 'present' || step.op === 'swap-present' || step.op === 'lapse';
  const bodyObserver = presenting ? new MutationObserver(() => {}) : null;
  if (bodyObserver) {
    bodyObserver.observe(document.body, { subtree: true, childList: true, attributes: true });
  }
  if (step.op === 'activate') {
    logic.activate(step.first, step.last, step.height);
  } else if (step.op === 'deactivate') {
    logic.deactivate();
  } else if (step.op === 'swap') {
    const y = window.scrollY;
    swapBody();
    logic.reapply(y);
  } else if (step.op === 'present') {
    handed = { at: performance.now(), p: step.presentation };
    logic.present(step.presentation);
  } else if (step.op === 'swap-present') {
    const y = window.scrollY;
    swapBody();
    handed = { at: performance.now(), p: step.presentation };
    logic.present(step.presentation, y);
  } else if (step.op === 'lapse') {
    // The page draws what it held back by itself, which `view()` then names.
    const f = handed.p.frame;
    const drawn = () => {
      const v = logic.view();
      const frame = v === null ? null : JSON.parse(v).frame;
      return frame !== null && frame.version === f.version && frame.first === f.first &&
        frame.last === f.last;
    };
    lapsed = null;
    while (performance.now() - handed.at < LAPSE_CEILING_MS) {
      if (drawn()) {
        lapsed = performance.now() - handed.at;
        break;
      }
      await new Promise((resolve) => setTimeout(resolve, 5));
    }
  } else if (step.op === 'cut') {
    const key = keyOf();
    for (const el of document.querySelectorAll('[data-wolf-unit="' + step.unit + ' ' + key + '"]')) {
      el.remove();
    }
  } else if (step.op === 'scroll') {
    let y = 0;
    if (step.unit !== null) {
      const tag = tags(document.body).find((t) => t.unit === step.unit && t.displayed);
      y = tag ? Math.floor(tag.rect.top) : 0;
    }
    rawScrollTo(window.scrollX, y);
    await new Promise((resolve) => setTimeout(resolve, 100));
    scrolled();
  } else if (step.op === 'scroll-slot') {
    const slot = logic.slot();
    const cell = logic.metrics();
    const y = slot && cell ? Math.floor(slot.top + step.rows * cell.height) : 0;
    rawScrollTo(window.scrollX, y);
    await new Promise((resolve) => setTimeout(resolve, 100));
    scrolled();
  } else if (step.op === 'view') {
    views = [logic.view(), logic.view()];
  } else if (step.op === 'fail-face') {
    const style = document.createElement('style');
    style.textContent = FAIL_FACE_CSS;
    document.head.appendChild(style);
    // The first ask starts the face's load, and the second, in the same task, finds it running.
    logic.metrics();
    unsettled = {
      cell: logic.metrics(),
      codeFaces: Array.from(document.fonts)
        .filter((f) => unquote(f.family) === 'Wolf Unloadable')
        .map((f) => f.status),
      fonts: document.fonts.status,
    };
    // A caller that read no cell asks again once the page sends `wolfcell`, as a front-end does.
    const asked = performance.now();
    unsettled.settled = await new Promise((resolve) => {
      const late = setTimeout(() => resolve(null), SETTLE_CEILING_MS);
      const settled = () => {
        clearTimeout(late);
        resolve({ ms: performance.now() - asked, cell: logic.metrics() });
      };
      window.addEventListener('wolfcell', settled, { once: true });
    });
  } else if (step.op === 'restyle') {
    const loads = () =>
      Array.from(document.fonts, (f) => ({
        face: unquote(f.family) + ' ' + f.style + ' ' + f.weight,
        status: f.status,
      }));
    // Every face loaded first, so that the rebuild can unload one no text uses.
    await Promise.all(Array.from(document.fonts, (f) => f.load().catch(() => {})));
    const before = loads();
    const sheet = document.createElement('style');
    sheet.textContent = 'p {}';
    document.head.appendChild(sheet);
    void document.body.offsetHeight;
    sheet.remove();
    void document.body.offsetHeight;
    restyled = { before, after: loads() };
  } else if (step.op === 'paint') {
    const watcher = new MutationObserver(() => {});
    watcher.observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
      characterData: true,
    });
    logic.paint(step.string);
    paintMutations = watcher.takeRecords().filter((r) => !ofMarks(r)).length;
    watcher.disconnect();
    latestPoints = step.string ? JSON.parse(step.string).sets.flatMap((s) => s.points) : [];
  } else if (step.op === 'read') {
    readAnswer = logic.read(step.question, 1);
    logic.read(step.after, 1);
  } else if (step.op === 'open') {
    const details = detailsOf(step.unit);
    if (details) {
      details.open = true;
    }
  } else if (step.op === 'hit') {
    hit = hitReading(step);
    let answer = null;
    try {
      answer = hit.answer === null ? null : JSON.parse(hit.answer);
    } catch (e) {}
    if (answer && answer.text && typeof answer.text.top === 'number') {
      hitTop = answer.text.top;
    }
  }
  const records = observer ? observer.takeRecords() : [];
  if (observer) {
    observer.disconnect();
  }
  const body = bodyObserver ? bodyReading(bodyObserver.takeRecords()) : null;
  if (bodyObserver) {
    bodyObserver.disconnect();
  }
  const mutated = presenting ? records.map(mutation) : [];
  const announced = grids;
  const reading = read(mutated, step.cells, unsettled, views);
  reading.grids = announced;
  if (presenting) {
    reading.frameColumns = (step.presentation ?? handed.p).frame.columns;
  }
  if (lapsed !== undefined) {
    reading.lapsed = lapsed;
  }
  if (paintMutations !== null) {
    reading.paintMutations = paintMutations;
  }
  if (restyled !== null) {
    reading.restyled = restyled;
  }
  if (body !== null) {
    reading.body = body;
  }
  if (hit !== null) {
    reading.hit = hit;
  }
  if (step.op === 'read') {
    reading.read = readAnswer;
  }
  readings.push({ step: step.text, reading });
}
return JSON.stringify({ before, steps: readings });
"##;

/// Where a step's premise says its slot lies against the viewport at the scroll position before
/// the step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Premise {
    /// Wholly inside the viewport.
    InView,
    /// Below the viewport's bottom, and no taller than it.
    Below,
    /// Above the viewport's top, and no taller than it.
    Above,
    /// Taller than any whole scroll position can show.
    Taller,
    /// Taller than any whole scroll position can show, with the cursor's row, or for `activate`
    /// the slot's first, wholly inside the viewport.
    RowInView,
    /// As [`Premise::RowInView`], with that row below the viewport's bottom.
    RowBelow,
    /// As [`Premise::RowInView`], with that row above the viewport's top.
    RowAbove,
    /// A present step's click: the slot's viewport top at the scroll position before the step
    /// lies more than a pixel from the top the latest text hit answered, so its retarget scrolls.
    Moved,
    /// A search line's frame whose row shows, with no row its window lacks in view, from where
    /// the step starts, more than a pixel from Neovim's placement; or a landing whose cursor's row
    /// shows there, more than a pixel from where its row would put it.
    Stays,
    /// A search line's frame, or a landing, whose row does not show from where the step starts.
    Moves,
    /// A search line's frame whose row shows from where the step starts, with a row its window
    /// lacks in view.
    Lacks,
    /// As [`Premise::Moves`] or [`Premise::Lacks`], with the row out of view at Neovim's placement.
    Overscan,
    /// As [`Premise::Moves`] or [`Premise::Lacks`], with Neovim's placement above the document's
    /// start before the clamp.
    Start,
    /// As [`Premise::Moves`] or [`Premise::Lacks`], with Neovim's placement below the last scroll
    /// position before the clamp.
    End,
}

impl Premise {
    fn parse(word: &str) -> Option<Premise> {
        Some(match word {
            "in-view" => Premise::InView,
            "below" => Premise::Below,
            "above" => Premise::Above,
            "taller" => Premise::Taller,
            "row-in-view" => Premise::RowInView,
            "row-below" => Premise::RowBelow,
            "row-above" => Premise::RowAbove,
            "moved" => Premise::Moved,
            "stays" => Premise::Stays,
            "moves" => Premise::Moves,
            "lacks" => Premise::Lacks,
            "overscan" => Premise::Overscan,
            "start" => Premise::Start,
            "end" => Premise::End,
            _ => return None,
        })
    }

    fn word(self) -> &'static str {
        match self {
            Premise::InView => "in-view",
            Premise::Below => "below",
            Premise::Above => "above",
            Premise::Taller => "taller",
            Premise::RowInView => "row-in-view",
            Premise::RowBelow => "row-below",
            Premise::RowAbove => "row-above",
            Premise::Moved => "moved",
            Premise::Stays => "stays",
            Premise::Moves => "moves",
            Premise::Lacks => "lacks",
            Premise::Overscan => "overscan",
            Premise::Start => "start",
            Premise::End => "end",
        }
    }

    /// Whether the premise is about a search line's frame or a landing, which `check_page` judges.
    fn is_search(self) -> bool {
        matches!(
            self,
            Premise::Stays
                | Premise::Moves
                | Premise::Lacks
                | Premise::Overscan
                | Premise::Start
                | Premise::End
        )
    }

    /// Whether the premise is about a row of the slot rather than the slot.
    fn is_row(self) -> bool {
        matches!(
            self,
            Premise::RowInView | Premise::RowBelow | Premise::RowAbove
        )
    }
}

/// Where a `view` step's premise says the viewport's top lies against the slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewPremise {
    /// Above the slot's top.
    Above,
    /// From the slot's top to its bottom.
    Inside,
    /// Below the slot's bottom.
    Below,
}

impl ViewPremise {
    fn parse(word: &str) -> Option<ViewPremise> {
        Some(match word {
            "above-slot" => ViewPremise::Above,
            "in-slot" => ViewPremise::Inside,
            "below-slot" => ViewPremise::Below,
            _ => return None,
        })
    }

    fn word(self) -> &'static str {
        match self {
            ViewPremise::Above => "above-slot",
            ViewPremise::Inside => "in-slot",
            ViewPremise::Below => "below-slot",
        }
    }
}

/// One step of a fixture's scenario.
#[derive(Clone, Debug)]
enum Op {
    /// `activate` or `resize`: the range of lines `first..=last` behind a slot `height` tall.
    Activate {
        first: u32,
        last: u32,
        height: f64,
        premise: Option<Premise>,
    },
    /// `scroll top` (`None`) or `scroll <label>`, to the unit's first displayed tag.
    Scroll(Option<(u32, u32)>),
    /// `scroll slot <n>`, to `n` cells below the slot's top.
    ScrollSlot(i64),
    /// `view()`, asked twice in one task.
    View(Option<ViewPremise>),
    /// A body swap, then `reapply` with the scroll position read before it.
    Swap,
    /// `deactivate()`.
    Deactivate,
    /// `cut <label>`: every element tagged with the unit, `first..=last`, removed from the page.
    Cut((u32, u32)),
    /// `present` of the presentation the step composes, or with `swap` a body swap first and
    /// then `present` with the scroll position read before it; with `grid` its frame's columns
    /// those `metrics()` answers before it, and with `waits` the premise that it is held back.
    Present {
        swap: bool,
        presentation: Presentation,
        change: Option<usize>,
        scrolled: bool,
        grid: bool,
        waits: bool,
        premise: Option<Premise>,
    },
    /// `lapse`: a wait until the page draws the presentation the step before held back.
    Lapse,
    /// `fail-face`: the code blocks' face becomes one whose load fails.
    FailFace,
    /// `restyle`: every face loaded, then a sheet holding a rule added to the page's head and
    /// removed, which rebuilds the page's styles.
    Restyle,
    /// `paint`: `paint()` of the string the step builds against the pushed body.
    Paint(Paint),
    /// `hit`: `hit(x, y)` at the point the step names.
    Hit(Hit),
    /// `read`: `read(q, 1)` of the question asking every `raw` block, whose answer the reading
    /// holds, then `read(q′, 1)` of the question once core holds the rest.
    Read {
        /// The question asking every `raw` block, `read` true.
        question: String,
        /// The question listing, `read` false, every raw-markup unit no `raw` line names.
        after: String,
    },
    /// `open <label>`: `open` set on the first `details` element of the unit's form.
    Open((u32, u32)),
}

/// A hit step: where it points and what it wants `hit()` to answer there.
#[derive(Clone, Debug)]
struct Hit {
    /// What the step points at.
    at: HitAt,
    /// The step's words after `hit`, as the fixture gives them.
    words: String,
}

/// Where a hit step points.
#[derive(Clone, Debug)]
enum HitAt {
    /// `hit cell <row> <col>`: the centre of a cell of the presented grid, whose presentation's
    /// `anchor` the step carries for a row the page drew none for.
    Cell { row: usize, col: usize, anchor: i32 },
    /// `hit indent <row>`: midway between the content column's left edge and the slot's, at the
    /// middle of a row of the presented grid, whose presentation's `anchor` the step carries.
    Indent { row: usize, anchor: i32 },
    /// `hit <kind> <needle>`: a point the needle's text decides, with the needle's text and the
    /// page range it maps to.
    Text {
        kind: TextHit,
        find: String,
        page: PageRange,
    },
}

/// Where a text hit step points, against its needle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextHit {
    /// `at`: the centre of the needle's first box.
    At,
    /// `link`: as `at`, on a link.
    Link,
    /// `left`: in the root's left margin, at the needle's height.
    Left,
    /// `right`: in the root's right margin, at the needle's height.
    Right,
    /// `gap`: the column's centre, between the needle's unit and the unit before it.
    Gap,
    /// `below`: the column's centre, below the lowest unit.
    Below,
    /// `footnote`: the centre of the label of the footnote definition whose text holds the needle.
    Footnote,
}

impl TextHit {
    fn parse(word: &str) -> Option<TextHit> {
        Some(match word {
            "at" => TextHit::At,
            "link" => TextHit::Link,
            "left" => TextHit::Left,
            "right" => TextHit::Right,
            "gap" => TextHit::Gap,
            "below" => TextHit::Below,
            "footnote" => TextHit::Footnote,
            _ => return None,
        })
    }

    fn word(self) -> &'static str {
        match self {
            TextHit::At => "at",
            TextHit::Link => "link",
            TextHit::Left => "left",
            TextHit::Right => "right",
            TextHit::Gap => "gap",
            TextHit::Below => "below",
            TextHit::Footnote => "footnote",
        }
    }
}

/// The unit, `F-L`, and the text of each range a paint set paints.
type Painted = Vec<(String, String)>;

/// A paint step: the string it passes to `paint()`, and what that string paints.
#[derive(Clone, Debug)]
struct Paint {
    /// The body version the string names.
    version: u64,
    /// The string, empty for a step with no needle.
    string: String,
    /// Each set the string names, in order, with the unit, `F-L`, and the text the fixture
    /// declares of each of its page ranges.
    sets: Vec<(&'static str, Painted)>,
    /// The points the string carries, every set's in order.
    points: Vec<PagePoint>,
    /// The step's words after `paint` and its version, as the fixture gives them.
    words: String,
}

/// An active-range fixture: Markdown that a front-end's test renders whole, and the scenario of
/// steps its expectation block lists.
#[derive(Clone, Debug)]
pub struct Fixture {
    source: String,
    every_kind: bool,
    /// Each word `watch` names, with its line's unit as its first and last line.
    watched: Vec<(String, (u32, u32))>,
    /// The count `footnotes` gives.
    footnotes: Option<usize>,
    /// The body the scenario swaps in, rendered with the code blocks `highlight` asks for.
    pushed: String,
    /// Each `raw` line's unit and the nodes it declares the page answers for the block.
    raw: RawLines,
    ops: Vec<Op>,
    steps: Vec<String>,
}

impl Fixture {
    /// Parses a fixture's text.
    ///
    /// The text holds one expectation block: a line that reads `<!-- expect` and a later one
    /// that reads `-->`, each trimmed. Each non-blank line between is one of:
    ///
    /// - `every-kind`, at most once, which asks that the activations together share a line
    ///   with a displayed tag of each kind: a paragraph, a heading, a code block, a table, a
    ///   thematic break, an empty item, a tight item's run and a raw-markup block;
    /// - `watch <label> …`, at most once, whose labels are words that stand in as many places at
    ///   every step as before the first, and that the page shows wherever they stand while the
    ///   unit of the label's line shares no line with the range in force, and nowhere while it
    ///   does;
    /// - `footnotes <n>`, at most once, `<n>` a whole number above 0, the footnote definitions'
    ///   labels the page holds, each of which shows before the first step;
    /// - `highlight`, at most once, which renders every code block of the pushed body, and of the
    ///   projection paint steps map against, highlighted: each maximal run of non-space bytes of
    ///   each line a span of one colour;
    /// - `activate <first>[..<last>] <height> [<premise>]`, the units from the first label's
    ///   unit to the last's behind a slot `<height>` CSS px tall;
    /// - `resize <height> [<premise>]`, the range in force behind a slot of a new height, only
    ///   while an `activate`, `present` or `swap-present` is in force;
    /// - `present <range> <rows> [anchor <a>] [lines <n>] [cursor <row> <col> <shape>
    ///   [<percent>]] [unfocused] [scrolled] [change <k>] [commands <seq> <cells> [<align>
    ///   <to>]] [click <seq>] [land <seq> [hold <row>]] [whole] [search [row <r>]] [version <v>]
    ///   [columns <n>|columns grid] [waits] [<premise>]`, the options in that order, which
    ///   presents the range as `activate` takes it, `<rows>` rows tall with `<a>` of them above
    ///   the window, drawing `<n>` lines of sample rows, none on a line above the range while `<a>`
    ///   is below `0`, with the cursor at that line and column,
    ///   of the shape `block`, `vertical` or `horizontal` and a bar `<percent>` of the cell, in a
    ///   pane that is not focused with
    ///   `unfocused`, answering a scroll with `scrolled`, with line `<k>` changed from the same
    ///   step without it, and with the frame's scroll counts `commands` gives, `<cells>` a signed
    ///   whole number and `<to>` `top`, `middle` or `bottom`, all `0` without it, with the frame's
    ///   click count `<seq>`, whose `top` is the latest text hit's, `0` without it, with the
    ///   frame's landing count `<seq>` and, with `hold`, the landing's row `<row>`, `0` and none
    ///   without it, with `whole` a frame of the window shown whole, with `search` a frame of a
    ///   search line and `<r>` its `search_row`, none without `row`, for the body version `<v>`,
    ///   `1` without it, and with `<n>` a whole number the grid's columns its rows wrap at, or with
    ///   `grid` the columns `metrics()` answers just before the step, or before its swap, `0` while
    ///   it answers `null`, `0` without either, with `waits` the premise that `present()` holds it
    ///   back by the rule `check` keeps, refused with no `columns` or with `whole`. Its frame's
    ///   `act` is one more than the largest a step composed before it, or with `scrolled`, `click`
    ///   or `whole` the latest present step's, `0` when there is none;
    /// - `swap-present`, with `present`'s words, which swaps the pushed body into the page and
    ///   presents with the scroll position read before the swap;
    /// - `lapse`, right after a present or swap-present step with `waits`, which waits until the
    ///   page draws the presentation it holds back, and is judged as a present step of it;
    /// - `scroll top`, or `scroll <label>` to the top of the label's unit;
    /// - `scroll slot <n>`, `<n>` a whole number, possibly negative, to `<n>` cells below the
    ///   slot's top, rounded down to a whole pixel, or to the top with no slot;
    /// - `view [<view premise>]`, which asks `view()` twice in one task;
    /// - `swap`, which swaps the pushed body into the page and reapplies the range;
    /// - `cut <label>`, which removes from the page every element whose `data-wolf-unit` is the
    ///   label's unit, as a body that lacks the unit, until a `swap` or `swap-present` swaps the
    ///   pushed body in again;
    /// - `fail-face`, which gives the code blocks a face whose load fails, for the steps after it
    ///   too;
    /// - `restyle`, which loads every face, then adds a sheet holding a rule to the page's head
    ///   and removes it, as a sheet that leaves the page does, which rebuilds the page's styles;
    /// - `paint [version <v>] [<needle>…]`, which passes `paint()` the string [`paint_string`]
    ///   writes for body version `<v>`, `1` without it, with the `wolf-search` set from the
    ///   needles, or the empty string with no needle. A needle is a word in which `\n` stands for a
    ///   line feed, `\s` for a space and `\\` for a backslash, optionally followed by `=` and its
    ///   expected texts in the same escapes, separated by `|`, one per unit the match covers;
    ///   with no `=` its text is the needle's own, and `needle=` expects none. Every occurrence of
    ///   the needle in the text outside the block is one source range, mapped against the pushed
    ///   body's projection, and the point of each that covers no rendered text is one of the
    ///   string's points, as [`super::projection::Projection::to_points`] maps it;
    /// - `hit cell <row> <col>`, while a present step is in force, which asks `hit()` at the centre
    ///   of that cell, `<row>` and `<col>` whole numbers, or for a row the page drew none of, of
    ///   the cell that many rows below the slot's top;
    /// - `hit indent <row>`, while a present step is in force, which asks `hit()` midway between
    ///   the content column's left edge and the slot's, at the middle of the row the page drew for
    ///   line `<row>`, a whole number, or with none of the cell that many rows below the slot's
    ///   top, and wants that row's first cell;
    /// - `hit <kind> <needle>`, `<kind>` one of `at`, `link`, `left`, `right`, `gap`, `below` and
    ///   `footnote`, which asks `hit()` at a point the needle's first box outside the slot decides:
    ///   its centre for `at` and `link`, at its height halfway into the root's left or right
    ///   margin for `left` and `right`, at the column's centre halfway between the needle's unit's
    ///   top and the bottom of the unit before it for `gap`, at the column's centre halfway below
    ///   the lowest unit for `below`, and at the centre of the label of the footnote definition
    ///   holding the needle for `footnote`, which wants the needle's start, so its needle opens the
    ///   definition's text. A hit needle is a word in paint needles' escapes that occurs once
    ///   in the text outside the block and maps to one page range through the pushed body's
    ///   projection. Before the `read` step, an `at` needle that maps to none there but to one
    ///   page range of a raw-markup block through the projection `read` maps against wants that
    ///   block's unit at offset 0, since the page counts none of its text yet;
    /// - `raw <label> [<node>…]`, once per label, whose unit is a raw-markup block, which
    ///   declares the nodes the page answers for that block: each `<flags>:<text>`, its flags
    ///   `-`, `l` for a node a line starts at, `k` for a node that keeps its white space, or
    ///   `lk`, and its text in paint needles' escapes, and none for a block that answers no node;
    /// - `read`, at most once, which hands `read(q, 1)` with `q` asking every `raw` block, `read`
    ///   true, and takes its answer, then `read(q′, 1)` with `q′` listing, `read` false, every
    ///   raw-markup unit no `raw` line names, as a question once core holds the rest. Paint and
    ///   hit needles from it on map against the fixture's text rendered with the `raw` lines'
    ///   nodes, each held under its block's source bytes;
    /// - `open <label>`, which sets `open` on the first `details` element of the unit's form, whose
    ///   source must hold a `<details`;
    /// - `deactivate`.
    ///
    /// A label is a word, a maximal run of ASCII letters and digits, that occurs on exactly one
    /// line of the text outside the block, compared case-sensitively, or `@N` for line `N`. It
    /// names the unit of [`unit_table`] holding that line. A height is a finite number above 0.
    /// A premise is `in-view`, `below`, `above` or `taller`, where the slot lies against the
    /// viewport at the scroll position before the step, or `row-in-view`, `row-below` or
    /// `row-above`, where a slot no whole position shows whole has the cursor's row, or for
    /// `activate` and `resize` its first row, or for a present step with `click` `moved`, where
    /// the slot's top stands more than a pixel from the latest text hit's top before the step, or
    /// for a present step with `search row` `stays`, `moves`, `lacks`, `overscan`, `start` or
    /// `end`, where [`Premise`] says its rows stand, `stays` and `moves` also for one with `land`
    /// and `hold`. A view premise is `above-slot`, `in-slot` or
    /// `below-slot`: the viewport's top above the slot's top, from its top to its bottom, or
    /// below its bottom.
    ///
    /// `<rows>` is at least 1, `<a>` is signed, defaults to 0 and is below `<rows>`, `<n>`
    /// defaults to `<rows>` less `<a>` and is at most that, `<percent>` defaults to 25 and is 1 to
    /// 100, the cursor's row and `<k>` are below `<n>` and in the range, and `<r>` is below `<n>`
    /// with `<a>` plus `<r>` from `0` to below `<rows>`.
    ///
    /// No step, an unknown word, a label on no line or on several, a first label whose unit
    /// comes after the last's, a bad height, `resize` with no range in force, a present option
    /// out of order or out of range, a `row-` premise of a present step with no cursor, `moved`
    /// without `click` or anywhere else, a search line's premise on a present step with no
    /// `search row`, but for `stays` and `moves` with `land` and `hold`, or on another step, a
    /// `click` with no text hit before it, a `whole` step whose range is not the range in force,
    /// `waits` with no `columns` or with `whole`, a `lapse` not right after a step that `waits`,
    /// `hit cell` or `hit indent` with no present step in force, a hit needle that occurs other
    /// than once or maps to other than one page range, but for an `at` needle on a raw-markup
    /// block's text before `read`, a `raw` label naming no raw-markup unit or named twice, a bad
    /// node, a second `read`, an `open` whose unit's source holds no `<details`, `every-kind`,
    /// `watch`, `footnotes` or `highlight` given twice, `watch` with no label or with an `@N` one,
    /// a bad count, a needle that occurs nowhere outside the block or whose expected texts do not
    /// number the page ranges each of its occurrences maps to, a bad escape, a second block or an
    /// unclosed one is an error naming it.
    pub fn parse(text: &str) -> Result<Fixture, String> {
        let mut outside: Vec<(u32, &str)> = Vec::new();
        let mut block: Vec<&str> = Vec::new();
        let mut seen_block = false;
        let mut open = false;
        let mut count: u32 = 0;
        for (index, line) in text.lines().enumerate() {
            count = u32::try_from(index + 1).map_err(|_| "a text of too many lines".to_string())?;
            let trimmed = line.trim();
            if open {
                if trimmed == EXPECT_CLOSE {
                    open = false;
                } else {
                    block.push(trimmed);
                }
                continue;
            }
            if trimmed == EXPECT_OPEN {
                if seen_block {
                    return Err("a second expectation block".to_string());
                }
                seen_block = true;
                open = true;
                continue;
            }
            outside.push((count, line));
        }
        if open {
            return Err(format!(
                "an expectation block with no closing `{EXPECT_CLOSE}`"
            ));
        }
        if !seen_block {
            return Err(format!("no expectation block opened by `{EXPECT_OPEN}`"));
        }

        if block.iter().filter(|line| **line == HIGHLIGHT).count() > 1 {
            return Err(format!("`{HIGHLIGHT}` given twice"));
        }
        let highlights: Vec<Option<BlockHighlight>> = if block.contains(&HIGHLIGHT) {
            code_blocks(text)
                .iter()
                .map(|code| Some(highlight_runs(&code.text)))
                .collect()
        } else {
            Vec::new()
        };
        let rendered = render_body_with_projection(text, &highlights);

        let units: Vec<(u32, u32)> = unit_table(text)
            .iter()
            .map(|unit| (unit.first_line, unit.last_line))
            .collect();
        let labels = Labels {
            outside: &outside,
            units: &units,
            count,
        };
        let raw = parse_raw(&block, &labels, &rendered, &units)?;
        let mut held = RawTexts::default();
        for (unit, nodes) in &raw {
            let blocks = rendered
                .raw
                .iter()
                .filter(|b| units.get(b.unit) == Some(unit));
            for b in blocks {
                held.insert(&text[b.source.clone()], nodes.clone());
            }
        }
        let texted = render_body_with_raw(text, &highlights, &held);
        let needles = Needles {
            text,
            block: block_span(text),
            rendered: &rendered,
        };
        let raw_needles = Needles {
            text,
            block: block_span(text),
            rendered: &texted,
        };
        let raw_units: Vec<(u32, u32)> = rendered
            .raw
            .iter()
            .filter_map(|b| units.get(b.unit).copied())
            .collect();
        let mut fixture = Fixture {
            source: text.to_string(),
            every_kind: false,
            watched: Vec::new(),
            footnotes: None,
            pushed: rendered.body.clone(),
            raw,
            ops: Vec::new(),
            steps: Vec::new(),
        };
        let mut read = false;
        let mut in_force: Option<(u32, u32)> = None;
        let mut watching = false;
        let mut latest_act: Option<u64> = None;
        let mut largest_act: u64 = 0;
        // The anchor of the present step in force, and whether a text hit came before.
        let mut presented_anchor: Option<i32> = None;
        let mut text_hit = false;
        // Whether the step before is a present step that `waits`, which a `lapse` must follow.
        let mut waited = false;
        for line in block {
            let words: Vec<&str> = line.split_whitespace().collect();
            let Some((&first, rest)) = words.split_first() else {
                continue;
            };
            let needles = if read { &raw_needles } else { &needles };
            let op = match (first, rest) {
                ("raw", _) => continue,
                ("read", []) => {
                    if read {
                        return Err("a second `read`".to_string());
                    }
                    read = true;
                    let asks = |listed: bool| {
                        let asks: Vec<Value> = raw_units
                            .iter()
                            .filter(|unit| fixture.raw.iter().any(|(u, _)| u == *unit) == listed)
                            .map(|(first, last)| serde_json::json!([first, last, listed]))
                            .collect();
                        serde_json::json!({ "version": 1, "asks": asks }).to_string()
                    };
                    Op::Read {
                        question: asks(true),
                        after: asks(false),
                    }
                }
                ("open", [label]) => {
                    let (from, to) = labels.unit(label)?;
                    let lines: Vec<&str> = text.lines().collect();
                    let holds = lines
                        .get(from as usize - 1..(to as usize).min(lines.len()))
                        .is_some_and(|unit| {
                            unit.iter()
                                .any(|line| line.to_ascii_lowercase().contains("<details"))
                        });
                    if !holds {
                        return Err(format!(
                            "`{line}` names a unit whose source holds no details"
                        ));
                    }
                    Op::Open((from, to))
                }
                (EVERY_KIND, []) => {
                    if fixture.every_kind {
                        return Err(format!("`{EVERY_KIND}` given twice"));
                    }
                    fixture.every_kind = true;
                    continue;
                }
                (WATCH, words) => {
                    if watching {
                        return Err(format!("`{WATCH}` given twice"));
                    }
                    if words.is_empty() {
                        return Err(format!("`{WATCH}` with no label"));
                    }
                    watching = true;
                    for &label in words {
                        if label.starts_with('@') {
                            return Err(format!("the watched label `{label}` is not a word"));
                        }
                        fixture
                            .watched
                            .push((label.to_string(), labels.unit(label)?));
                    }
                    continue;
                }
                (FOOTNOTES, [count]) => {
                    if fixture.footnotes.is_some() {
                        return Err(format!("`{FOOTNOTES}` given twice"));
                    }
                    let Some(count) = count.parse().ok().filter(|&n: &usize| n > 0) else {
                        return Err(format!(
                            "the count of `{line}` is not a whole number above 0"
                        ));
                    };
                    fixture.footnotes = Some(count);
                    continue;
                }
                ("activate", [range, height, premise @ ..]) if premise.len() <= 1 => {
                    let (first, last) = labels.range(range)?;
                    in_force = Some((first, last));
                    presented_anchor = None;
                    Op::Activate {
                        first,
                        last,
                        height: parse_height(height)?,
                        premise: parse_premise(premise.first().copied())?,
                    }
                }
                ("resize", [height, premise @ ..]) if premise.len() <= 1 => {
                    let Some((first, last)) = in_force else {
                        return Err(format!("`{line}` with no `activate` in force"));
                    };
                    presented_anchor = None;
                    Op::Activate {
                        first,
                        last,
                        height: parse_height(height)?,
                        premise: parse_premise(premise.first().copied())?,
                    }
                }
                ("present" | "swap-present", [range, words @ ..]) => {
                    let swap = first == "swap-present";
                    let (from, to) = labels.range(range)?;
                    let mut present = rows::parse_present(from, to, words, line)?;
                    let shown_whole = present.presentation.frame.whole;
                    if shown_whole && in_force != Some((from, to)) {
                        return Err(format!(
                            "`{line}` shows the window whole for a range not in force, {in_force:?}"
                        ));
                    }
                    in_force = Some((from, to));
                    let clicked = present.presentation.frame.click.seq > 0;
                    if clicked && !text_hit {
                        return Err(format!(
                            "`{line}` gives a `click` with no text hit before it"
                        ));
                    }
                    presented_anchor = Some(present.presentation.frame.anchor);
                    let act = if present.scrolled || clicked || shown_whole {
                        latest_act.unwrap_or(0)
                    } else {
                        largest_act + 1
                    };
                    present.presentation.frame.act = act;
                    latest_act = Some(act);
                    largest_act = largest_act.max(act);
                    Op::Present {
                        swap,
                        presentation: present.presentation,
                        change: present.change,
                        scrolled: present.scrolled,
                        grid: present.grid,
                        waits: present.waits,
                        premise: present.premise,
                    }
                }
                ("lapse", []) => {
                    if !waited {
                        return Err(format!(
                            "`{line}` comes after no present or swap-present step that `waits`, \
                             so no presentation is held back for the `lapse` to wait on"
                        ));
                    }
                    Op::Lapse
                }
                ("scroll", ["top"]) => Op::Scroll(None),
                ("scroll", ["slot", rows]) => Op::ScrollSlot(rows.parse().map_err(|_| {
                    format!("the rows `{rows}` of `{line}` are not a whole number")
                })?),
                ("view", premise) if premise.len() <= 1 => match premise.first() {
                    None => Op::View(None),
                    Some(word) => Op::View(Some(
                        ViewPremise::parse(word)
                            .ok_or_else(|| format!("the unknown view premise `{word}`"))?,
                    )),
                },
                ("scroll", [label]) => Op::Scroll(Some(labels.unit(label)?)),
                ("swap", []) => Op::Swap,
                ("cut", [label]) => Op::Cut(labels.unit(label)?),
                ("fail-face", []) => Op::FailFace,
                ("restyle", []) => Op::Restyle,
                (HIGHLIGHT, []) => continue,
                ("paint", words) => Op::Paint(needles.paint(words)?),
                ("hit", ["cell", row, col]) => {
                    let Some(anchor) = presented_anchor else {
                        return Err(format!("`{line}` with no present step in force"));
                    };
                    let whole = |word: &str| {
                        word.parse::<usize>()
                            .map_err(|_| format!("`{word}` of `{line}` is not a whole number"))
                    };
                    Op::Hit(Hit {
                        at: HitAt::Cell {
                            row: whole(row)?,
                            col: whole(col)?,
                            anchor,
                        },
                        words: rest.join(" "),
                    })
                }
                ("hit", ["indent", row]) => {
                    let Some(anchor) = presented_anchor else {
                        return Err(format!("`{line}` with no present step in force"));
                    };
                    let row = row
                        .parse::<usize>()
                        .map_err(|_| format!("`{row}` of `{line}` is not a whole number"))?;
                    Op::Hit(Hit {
                        at: HitAt::Indent { row, anchor },
                        words: rest.join(" "),
                    })
                }
                ("hit", [kind, needle]) => {
                    let Some(kind) = TextHit::parse(kind) else {
                        return Err(format!("the unknown step `{line}`"));
                    };
                    let (find, page) = match needles.hit(needle, line) {
                        Ok(found) => found,
                        Err(error) if !read && kind == TextHit::At => {
                            match raw_needles.hit(needle, line) {
                                Ok((find, page))
                                    if raw_units.contains(&(page.first, page.last)) =>
                                {
                                    let empty = PageRange {
                                        start: 0,
                                        end: 0,
                                        ..page
                                    };
                                    (find, empty)
                                }
                                _ => return Err(error),
                            }
                        }
                        Err(error) => return Err(error),
                    };
                    text_hit = true;
                    Op::Hit(Hit {
                        at: HitAt::Text { kind, find, page },
                        words: rest.join(" "),
                    })
                }
                ("deactivate", []) => {
                    in_force = None;
                    presented_anchor = None;
                    Op::Deactivate
                }
                _ => return Err(format!("the unknown step `{line}`")),
            };
            waited = matches!(op, Op::Present { waits: true, .. });
            fixture.steps.push(step_text(&op));
            fixture.ops.push(op);
        }
        if fixture.ops.is_empty() {
            return Err("an expectation block with no step".to_string());
        }
        Ok(fixture)
    }

    /// The fixture's whole text, the expectation block included: what the page renders.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Each step's canonical text, in order: `activate F-L H[ premise]` for an `activate` or a
    /// `resize`, `F-L` the range's first and last line and `H` the height in Rust's `{}` form,
    /// `present F-L R anchor A lines N[ cursor ROW COL SHAPE P][ unfocused][ scrolled][ change
    /// K][ commands SEQ CELLS[ ALIGN TO]][ click SEQ][ land SEQ[ hold ROW]][ whole][ search[ row
    /// R]][ version V][ columns N| columns grid][ waits][ premise]` for a `present`, every option
    /// written out but `commands` and `click`, each written only with a `SEQ` above `0`, `land`,
    /// written only with a `SEQ` above `0` or a `hold`, `whole`, `search` and `waits`, written
    /// only when set, `row`, written only with a search row, `version`, written only when not
    /// `1`, and `columns N`, written only when above `0` and without `grid`, the same after
    /// `swap-present` for one, `lapse`,
    /// `scroll top`, `scroll F-L`, `scroll slot N`, `view[ premise]`, `swap`, `cut F-L`,
    /// `fail-face`, `restyle`, `hit` with its words as given, `read`, `open F-L`, or `deactivate`.
    /// The scenario's readings name their steps by these texts.
    pub fn steps(&self) -> &[String] {
        &self.steps
    }

    /// The presentations the fixture's `present` and `swap-present` steps compose, in step
    /// order.
    pub fn presentations(&self) -> Vec<&Presentation> {
        self.ops
            .iter()
            .filter_map(|op| match op {
                Op::Present { presentation, .. } => Some(presentation),
                _ => None,
            })
            .collect()
    }

    /// The script a front-end runs in the fixture's loaded preview page, as the body of an async
    /// function: it awaits `document.fonts.ready`, records the page's scroll calls, installs
    /// [`ACTIVE_RANGE_SCRIPT`], calls `metrics()` once and awaits `document.fonts.ready` again,
    /// since measuring starts the code face's load, reads the page, then runs each step and reads
    /// the page after it, and returns the readings as a JSON string for [`check`].
    ///
    /// A `swap` reads `window.scrollY`, swaps in the body [`super::render_body`] writes for the
    /// fixture's text, with every code block plain unless `highlight` asks otherwise, through the
    /// page logic's `swap()`, as each front-end swaps a pushed body, then calls `reapply` with the
    /// position it read, as a front-end's own swap does. A `present` calls `present` with the step's
    /// presentation, and a `swap-present` swaps as `swap` does and then calls `present` with the
    /// position it read.
    /// A `cut` removes every element whose `data-wolf-unit` names the step's unit with the page's
    /// key. A `paint` calls `paint()` with the step's string under a `MutationObserver` on the
    /// body, and its reading counts the records the observer took outside the markers' layer as
    /// `paintMutations`. A `fail-face`
    /// appends a style giving code an `@font-face` with `font-display: swap` whose `data:` URL
    /// holds no font, calls `metrics()`, which starts the face's load, asks it again in the same
    /// task, and awaits the page's `wolfcell` for at most [`SETTLE_CEILING_MS`], as a front-end
    /// awaits it. A `restyle` loads every face and awaits the loads,
    /// then appends a style holding a rule to the head, removes it and is read in one task. A
    /// `scroll` or a `scroll slot` scrolls through the page's own `scrollTo`, waits 100 ms, never
    /// an animation frame, and dispatches a `scroll` event on the window; every other step runs
    /// and is read in one task. A `scroll slot` reads the slot's top from `slot()` and the cell's
    /// height from `metrics()`, and a `view` asks `view()` twice, whose answers its reading holds.
    ///
    /// Each reading also holds `metrics()`'s answer, a code block's advance and face measured by
    /// a probe of the scenario's own, the code face's advance at the body's font size and at each
    /// tag's block's, measured there, the body's font size and line height, the statuses of the
    /// loaded faces of that face's first family, the baseline unit, the body's top and text colour,
    /// the document's origin in the viewport, the rows the page draws, and for a present step the
    /// mutations, row by row, that a `MutationObserver` on the slot standing before the step
    /// recorded. It holds what `cell()` answers for the first column of each run of each line of
    /// the latest presentation the steps composed up to it, and for the row below its last line,
    /// column 0; before any present step, for row 0, column 0. A `fail-face` step's reading also
    /// holds what its second ask answered, with the code face's load statuses and
    /// `document.fonts.status` then, and what `metrics()` answered as `wolfcell` came, and a
    /// `restyle` step's the load status of each face before the style came and after it went.
    ///
    /// A `read` step hands the page logic's `read()` its two questions in one task and its reading
    /// holds what the first answered under `read`. An `open` step sets `open` on the first
    /// `details` element among the unit's nodes, its opening comment's siblings for a raw-markup
    /// block.
    ///
    /// A `hit` step computes its point in the viewport from the page as it stands, asks `hit()`
    /// there, and its reading holds the point, the heights a `gap` or `below` point lies between,
    /// the answer, the root's left and right edges and the viewport's width, and for `indent` the
    /// slot's left edge less the content column's. A present step with
    /// a click count sets its frame's click `top` to the `top` of the latest text answer `hit()`
    /// gave, `0` before any.
    ///
    /// A present step with `columns grid` sets its frame's columns from `metrics()` before the
    /// step's observers start. A `lapse` step asks `view()` every 5 ms, awaiting a timer between,
    /// until it names the latest presentation handed to `present()`, or until
    /// [`LAPSE_CEILING_MS`] have passed since it was handed. Each reading holds the `wolfgrid`
    /// events the page sent during its step, a present or `lapse` step's the columns of that
    /// presentation's frame, and a `lapse` step's the milliseconds it waited, `null` past the
    /// ceiling. A `lapse` step's reading holds a present step's records too.
    ///
    /// Each reading lists, under `painted`, each highlight the registry holds under a name that
    /// starts `wolf-`, with its priority and, for each range, its text, the unit of the
    /// keyed carrier holding its start or `null`, and whether both its boundary nodes are on the
    /// body. It holds the document's `scrollWidth`, and under `matchMarks` each `div.wolf-marks`
    /// with whether its parent is the key's span and its computed `z-index` and `pointer-events`,
    /// each `div.wolf-mark` with its `data-wolf-at`, whether its parent is a layer, its viewport
    /// box and its computed background, and each point of the latest paint step's string, in
    /// order, with the caret at it in the viewport, the computed `font-size` of the element whose
    /// text holds it and that element's `::highlight(wolf-search)` background, each `null` where
    /// the unit lays out no such text. The script finds that text by its own walk of the unit's
    /// tags, as specs/page-projection.md#a-units-rendered-text defines it.
    ///
    /// The script reads tags as the page logic does, by the key the body's first node declares,
    /// each with its block's computed font size and line height and, while the block lays out a
    /// box, where its text starts: inside its left border and padding, plus a positive first-line
    /// indent.
    /// Each reading counts, for each label `watch` names, its matches as a maximal run of ASCII
    /// letters and digits in the body's text outside the slot, and those a box shows. It lists
    /// each footnote definition's label with the unit of the definition's first tag, whether the
    /// label shows, its box while it does, and the box its place is read against: that tag's, or
    /// the definition's while it holds no tag.
    pub fn scenario_script(&self) -> String {
        let asked = self.asked_cells();
        let steps: Vec<Value> = self
            .ops
            .iter()
            .zip(&self.steps)
            .zip(asked)
            .map(|((op, text), cells)| (op, text, cells))
            .map(|(op, text, cells)| match op {
                Op::Activate {
                    first,
                    last,
                    height,
                    ..
                } => serde_json::json!({
                    "text": text, "op": "activate", "first": first, "last": last, "height": height,
                    "cells": cells,
                }),
                Op::Scroll(unit) => serde_json::json!({
                    "text": text,
                    "op": "scroll",
                    "unit": unit.map(|(first, last)| format!("{first}-{last}")),
                    "cells": cells,
                }),
                Op::ScrollSlot(rows) => serde_json::json!({
                    "text": text, "op": "scroll-slot", "rows": rows, "cells": cells,
                }),
                Op::View(_) => serde_json::json!({ "text": text, "op": "view", "cells": cells }),
                Op::Swap => serde_json::json!({ "text": text, "op": "swap", "cells": cells }),
                Op::Deactivate => {
                    serde_json::json!({ "text": text, "op": "deactivate", "cells": cells })
                }
                Op::Cut((first, last)) => serde_json::json!({
                    "text": text, "op": "cut", "unit": format!("{first}-{last}"), "cells": cells,
                }),
                Op::Present {
                    swap,
                    presentation,
                    grid,
                    ..
                } => serde_json::json!({
                    "text": text,
                    "op": if *swap { "swap-present" } else { "present" },
                    "presentation": presentation,
                    "grid": grid,
                    "cells": cells,
                }),
                Op::Lapse => serde_json::json!({ "text": text, "op": "lapse", "cells": cells }),
                Op::FailFace => {
                    serde_json::json!({ "text": text, "op": "fail-face", "cells": cells })
                }
                Op::Restyle => serde_json::json!({ "text": text, "op": "restyle", "cells": cells }),
                Op::Paint(paint) => serde_json::json!({
                    "text": text, "op": "paint", "string": paint.string, "cells": cells,
                }),
                Op::Hit(Hit {
                    at: HitAt::Cell { row, col, anchor },
                    ..
                }) => serde_json::json!({
                    "text": text, "op": "hit", "kind": "cell", "row": row, "col": col,
                    "anchor": anchor, "cells": cells,
                }),
                Op::Hit(Hit {
                    at: HitAt::Indent { row, anchor },
                    ..
                }) => serde_json::json!({
                    "text": text, "op": "hit", "kind": "indent", "row": row, "anchor": anchor,
                    "cells": cells,
                }),
                Op::Hit(Hit {
                    at: HitAt::Text { kind, find, page },
                    ..
                }) => serde_json::json!({
                    "text": text, "op": "hit", "kind": kind.word(), "needle": find,
                    "unit": format!("{}-{}", page.first, page.last), "cells": cells,
                }),
                Op::Read { question, after } => serde_json::json!({
                    "text": text, "op": "read", "question": question, "after": after,
                    "cells": cells,
                }),
                Op::Open((first, last)) => serde_json::json!({
                    "text": text, "op": "open", "unit": format!("{first}-{last}"), "cells": cells,
                }),
            })
            .collect();
        let watched: Vec<Value> = self
            .watched
            .iter()
            .map(|(label, _)| Value::from(label.as_str()))
            .collect();
        format!(
            "{SCENARIO_HEAD}{ACTIVE_RANGE_SCRIPT}const STEPS = {};\nconst WATCHED = {};\n\
             const PUSHED = {};\nconst LAPSE_CEILING_MS = {LAPSE_CEILING_MS};\n\
             const SETTLE_CEILING_MS = {SETTLE_CEILING_MS};\n{SCENARIO_TAIL}",
            Value::Array(steps),
            Value::Array(watched),
            Value::from(self.pushed.as_str())
        )
    }

    /// The cells each step's reading asks `cell()` for, as `(row, col)`, step by step: those of
    /// [`asked_cells`] for the latest presentation composed at or before the step.
    fn asked_cells(&self) -> Vec<Vec<(usize, usize)>> {
        let mut latest: Option<&Presentation> = None;
        self.ops
            .iter()
            .map(|op| {
                if let Op::Present { presentation, .. } = op {
                    latest = Some(presentation);
                }
                asked_cells(latest)
            })
            .collect()
    }
}

/// The cells a reading asks `cell()` for under `latest`: the first column of each run of each of
/// its lines and column 0 of the row below its last, or with none row 0, column 0.
fn asked_cells(latest: Option<&Presentation>) -> Vec<(usize, usize)> {
    let Some(p) = latest else {
        return vec![(0, 0)];
    };
    p.lines
        .iter()
        .enumerate()
        .flat_map(|(row, runs)| runs.iter().map(move |run| (row, run.col)))
        .chain([(p.lines.len(), 0)])
        .collect()
}

/// Each `raw` line's unit, as its first and last line, and the nodes it declares.
type RawLines = Vec<((u32, u32), Vec<RawNode>)>;

/// The `raw` lines of the expectation block `block`: each label's unit, which must be a raw-markup
/// unit of `rendered`, whose unit table is `units`, named once, with the nodes the line declares.
fn parse_raw(
    block: &[&str],
    labels: &Labels<'_>,
    rendered: &RenderedBody,
    units: &[(u32, u32)],
) -> Result<RawLines, String> {
    let mut raw: RawLines = Vec::new();
    for line in block {
        let words: Vec<&str> = line.split_whitespace().collect();
        let ["raw", label, nodes @ ..] = words.as_slice() else {
            if words.first() == Some(&"raw") {
                return Err(format!("`{line}` names no label"));
            }
            continue;
        };
        let unit = labels.unit(label)?;
        if !rendered
            .raw
            .iter()
            .any(|b| units.get(b.unit) == Some(&unit))
        {
            return Err(format!(
                "the `raw` label `{label}` names unit {}-{}, no raw-markup block",
                unit.0, unit.1
            ));
        }
        if raw.iter().any(|(u, _)| *u == unit) {
            return Err(format!(
                "the `raw` label `{label}` names a unit named before"
            ));
        }
        let nodes = nodes
            .iter()
            .map(|node| {
                let (flags, text) = node.split_once(':').ok_or_else(|| {
                    format!("the node `{node}` of `{line}` is not `<flags>:<text>`")
                })?;
                let (starts_line, kept) = match flags {
                    "-" => (false, false),
                    "l" => (true, false),
                    "k" => (false, true),
                    "lk" => (true, true),
                    _ => {
                        return Err(format!(
                            "the flags `{flags}` of `{line}` are none of -, l, k and lk"
                        ))
                    }
                };
                let text = unescape(text, line)?;
                if text.is_empty() {
                    return Err(format!("the node `{node}` of `{line}` holds no text"));
                }
                Ok(RawNode {
                    text,
                    starts_line,
                    kept,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        raw.push((unit, nodes));
    }
    Ok(raw)
}

/// What resolves a fixture's labels: the lines outside its expectation block, its unit table
/// and its line count.
struct Labels<'a> {
    outside: &'a [(u32, &'a str)],
    units: &'a [(u32, u32)],
    count: u32,
}

impl Labels<'_> {
    /// The range `range` names, `<label>` or `<first>..<last>`, as its first and last line.
    fn range(&self, range: &str) -> Result<(u32, u32), String> {
        match range.split_once("..") {
            Some((from, to)) => {
                let from = self.unit(from)?;
                let to = self.unit(to)?;
                if from.0 > to.0 {
                    return Err(format!(
                        "the range `{range}` runs from unit {}-{} back to unit {}-{}",
                        from.0, from.1, to.0, to.1
                    ));
                }
                Ok((from.0, to.1))
            }
            None => self.unit(range),
        }
    }

    /// The unit, as its first and last line, of the line `label` names.
    fn unit(&self, label: &str) -> Result<(u32, u32), String> {
        let line = match label.strip_prefix('@') {
            Some(number) => {
                let line: u32 = number
                    .parse()
                    .map_err(|_| format!("the label `{label}` names no line number"))?;
                if line == 0 || line > self.count {
                    return Err(format!(
                        "the label `{label}` names a line outside the text's {}",
                        self.count
                    ));
                }
                line
            }
            None => {
                if label.is_empty() || !label.chars().all(|c| c.is_ascii_alphanumeric()) {
                    return Err(format!("the label `{label}` is not a word"));
                }
                let found: Vec<u32> = self
                    .outside
                    .iter()
                    .filter(|(_, text)| {
                        text.split(|c: char| !c.is_ascii_alphanumeric())
                            .any(|word| word == label)
                    })
                    .map(|&(number, _)| number)
                    .collect();
                match found.as_slice() {
                    [line] => *line,
                    _ => {
                        return Err(format!(
                            "the label `{label}` occurs on {} line(s), not on exactly one: \
                             {found:?}",
                            found.len()
                        ))
                    }
                }
            }
        };
        self.units
            .iter()
            .copied()
            .find(|&(first, last)| first <= line && line <= last)
            .ok_or_else(|| format!("the label `{label}`'s line {line} is in no unit"))
    }
}

/// The highlight `highlight` gives a code block of `text`: each maximal run of non-space bytes of
/// each line one span of [`HIGHLIGHT_COLOR`].
fn highlight_runs(text: &str) -> BlockHighlight {
    let mut spans = Vec::new();
    for (row, line) in text.split('\n').enumerate() {
        let mut col = 0;
        for word in line.split(' ') {
            if !word.is_empty() {
                spans.push(HighlightSpan {
                    row: u32::try_from(row).unwrap_or(u32::MAX),
                    start_col: u32::try_from(col).unwrap_or(u32::MAX),
                    end_col: u32::try_from(col + word.len()).unwrap_or(u32::MAX),
                    style: HighlightStyle {
                        color: Some(HIGHLIGHT_COLOR),
                        bold: false,
                        italic: false,
                        underline: false,
                    },
                });
            }
            col += word.len() + 1;
        }
    }
    BlockHighlight { spans }
}

/// The bytes of `text`'s expectation block, from its opening line's first byte to the end of its
/// closing line, or none.
fn block_span(text: &str) -> std::ops::Range<usize> {
    let mut at = 0;
    let mut open = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        match open {
            None if trimmed == EXPECT_OPEN => open = Some(at),
            Some(start) if trimmed == EXPECT_CLOSE => return start..at + line.len(),
            _ => {}
        }
        at += line.len();
    }
    0..0
}

/// `word` with a needle's escapes read: `\n` a line feed, `\s` a space and `\\` a backslash.
fn unescape(word: &str, line: &str) -> Result<String, String> {
    let mut out = String::with_capacity(word.len());
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('s') => out.push(' '),
            Some('\\') => out.push('\\'),
            other => {
                return Err(format!(
                    "the escape `\\{}` in `{word}` of `{line}` is none of `\\n`, `\\s` and `\\\\`",
                    other.map(String::from).unwrap_or_default()
                ))
            }
        }
    }
    Ok(out)
}

/// What resolves a paint step's needles: the fixture's text, its expectation block's bytes and
/// the pushed body.
struct Needles<'a> {
    text: &'a str,
    block: std::ops::Range<usize>,
    rendered: &'a RenderedBody,
}

impl Needles<'_> {
    /// The paint step whose words after `paint` are `words`.
    fn paint(&self, words: &[&str]) -> Result<Paint, String> {
        let line = format!("paint {}", words.join(" "));
        let (version, words) = match words {
            ["version", v, rest @ ..] => (
                v.parse::<u64>()
                    .map_err(|_| format!("the version `{v}` of `{line}` is not a whole number"))?,
                rest,
            ),
            _ => (1, words),
        };
        let mut expected = Vec::new();
        let mut pages = Vec::new();
        let mut points = Vec::new();
        for needle in words {
            let (found, marked) = self.needle(needle, &line)?;
            for (page, text) in found {
                expected.push((format!("{}-{}", page.first, page.last), text));
                pages.push(page);
            }
            points.extend(marked);
        }
        let string = if words.is_empty() {
            String::new()
        } else {
            let set = PaintSet {
                name: SEARCH_SET,
                ranges: &pages,
                points: &points,
            };
            paint_string(version, &[set])
        };
        Ok(Paint {
            version,
            string,
            sets: vec![(SEARCH_SET, expected)],
            points,
            words: words.join(" "),
        })
    }

    /// The text of hit needle `needle` and the one page range it maps to: it occurs once in the
    /// text outside the block, and that occurrence maps to one page range.
    fn hit(&self, needle: &str, line: &str) -> Result<(String, PageRange), String> {
        let find = unescape(needle, line)?;
        let occurrences = self
            .text
            .match_indices(find.as_str())
            .filter(|&(at, _)| !(at < self.block.end && at + find.len() > self.block.start))
            .count();
        if find.is_empty() || occurrences != 1 {
            return Err(format!(
                "the hit needle `{needle}` of `{line}` occurs {occurrences} time(s) outside the \
                 block, not once"
            ));
        }
        let ranges = self
            .rendered
            .projection
            .to_page(&self.rendered.units, &[self.source_range(&find)?]);
        match ranges.as_slice() {
            [page] => Ok((find, *page)),
            _ => Err(format!(
                "the hit needle `{needle}` of `{line}` maps to {} page range(s), {ranges:?}, not \
                 one",
                ranges.len()
            )),
        }
    }

    /// The source range of the occurrence of `find` outside the block, which occurs once there.
    fn source_range(&self, find: &str) -> Result<SourceRange, String> {
        let at = self
            .text
            .match_indices(find)
            .map(|(at, _)| at)
            .find(|&at| !(at < self.block.end && at + find.len() > self.block.start))
            .ok_or_else(|| format!("`{find}` occurs nowhere outside the block"))?;
        let starts = line_starts(self.text);
        let index = starts.partition_point(|&start| start <= at).max(1) - 1;
        let base = starts[index];
        Ok(SourceRange {
            line: u32::try_from(index + 1).unwrap_or(u32::MAX),
            start: u32::try_from(at - base).unwrap_or(u32::MAX),
            end: u32::try_from(at + find.len() - base).unwrap_or(u32::MAX),
        })
    }

    /// Each page range the occurrences of `needle` map to, with the text the needle expects of
    /// it, in order, and the point of each occurrence that covers no rendered text.
    fn needle(&self, needle: &str, line: &str) -> Result<Needled, String> {
        let (find, expect) = match needle.split_once('=') {
            Some((find, "")) => (unescape(find, line)?, Some(Vec::new())),
            Some((find, texts)) => (
                unescape(find, line)?,
                Some(
                    texts
                        .split('|')
                        .map(|text| unescape(text, line))
                        .collect::<Result<Vec<_>, _>>()?,
                ),
            ),
            None => (unescape(needle, line)?, None),
        };
        let expect = expect.unwrap_or_else(|| vec![find.clone()]);
        let starts = line_starts(self.text);
        let mut found = Vec::new();
        let mut points = Vec::new();
        let mut occurrences = 0;
        for (at, _) in self.text.match_indices(find.as_str()) {
            let end = at + find.len();
            if find.is_empty() || (at < self.block.end && end > self.block.start) {
                continue;
            }
            let index = starts.partition_point(|&start| start <= at).max(1) - 1;
            let base = starts[index];
            let range = SourceRange {
                line: u32::try_from(index + 1).unwrap_or(u32::MAX),
                start: u32::try_from(at - base).unwrap_or(u32::MAX),
                end: u32::try_from(end - base).unwrap_or(u32::MAX),
            };
            let pages = self
                .rendered
                .projection
                .to_page(&self.rendered.units, &[range]);
            if pages.len() != expect.len() {
                return Err(format!(
                    "the needle `{needle}` of `{line}` at byte {at} maps to {} page range(s), \
                     {pages:?}, and expects {} text(s), {expect:?}",
                    pages.len(),
                    expect.len()
                ));
            }
            found.extend(pages.into_iter().zip(expect.iter().cloned()));
            points.extend(
                self.rendered
                    .projection
                    .to_points(&self.rendered.units, &[range]),
            );
            occurrences += 1;
        }
        if occurrences == 0 {
            return Err(format!(
                "the needle `{needle}` of `{line}` occurs nowhere in the text outside the block"
            ));
        }
        Ok((found, points))
    }
}

/// What [`Needles::needle`] answers: each page range with its expected text, and the points.
type Needled = (Vec<(PageRange, String)>, Vec<PagePoint>);

/// The byte offset of each line's first byte in `text`, for the lines Neovim counts.
fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (at, byte) in text.bytes().enumerate() {
        if byte == b'\n' && at + 1 < text.len() {
            starts.push(at + 1);
        }
    }
    starts
}

fn parse_height(word: &str) -> Result<f64, String> {
    match word.parse::<f64>() {
        Ok(height) if height.is_finite() && height > 0.0 => Ok(height),
        _ => Err(format!(
            "the height `{word}` is not a finite number above 0"
        )),
    }
}

fn parse_premise(word: Option<&str>) -> Result<Option<Premise>, String> {
    match word {
        None => Ok(None),
        Some(word) => Premise::parse(word)
            .filter(|&premise| premise != Premise::Moved && !premise.is_search())
            .map(Some)
            .ok_or_else(|| format!("the unknown premise `{word}`")),
    }
}

/// A step's canonical text, as [`Fixture::steps`] gives it.
fn step_text(op: &Op) -> String {
    match op {
        Op::Activate {
            first,
            last,
            height,
            premise,
        } => {
            let premise = premise
                .map(|p| format!(" {}", p.word()))
                .unwrap_or_default();
            format!("activate {first}-{last} {height}{premise}")
        }
        Op::Scroll(None) => "scroll top".to_string(),
        Op::Scroll(Some((first, last))) => format!("scroll {first}-{last}"),
        Op::ScrollSlot(rows) => format!("scroll slot {rows}"),
        Op::View(None) => "view".to_string(),
        Op::View(Some(premise)) => format!("view {}", premise.word()),
        Op::Swap => "swap".to_string(),
        Op::Deactivate => "deactivate".to_string(),
        Op::Cut((first, last)) => format!("cut {first}-{last}"),
        Op::FailFace => "fail-face".to_string(),
        Op::Restyle => "restyle".to_string(),
        Op::Hit(hit) => format!("hit {}", hit.words),
        Op::Read { .. } => "read".to_string(),
        Op::Open((first, last)) => format!("open {first}-{last}"),
        Op::Paint(paint) => {
            let version = if paint.version == 1 {
                String::new()
            } else {
                format!(" version {}", paint.version)
            };
            let words = if paint.words.is_empty() {
                String::new()
            } else {
                format!(" {}", paint.words)
            };
            format!("paint{version}{words}")
        }
        Op::Lapse => "lapse".to_string(),
        Op::Present {
            swap,
            presentation,
            change,
            scrolled,
            grid,
            waits,
            premise,
        } => {
            let flags = (*grid, *waits);
            let words = rows::present_text(presentation, *change, *scrolled, flags, *premise);
            let frame = &presentation.frame;
            let op = if *swap { "swap-present" } else { "present" };
            format!("{op} {}-{} {words}", frame.first, frame.last)
        }
    }
}

/// A section of specs/edit-in-place-page.md, or a fixture's premise, which a [`Violation`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rule {
    /// § Hidden units: the active units' nodes lay out no box, every other unit stays as it was,
    /// a list item's bullet and a footnote definition's label go with their first unit, a shown
    /// label keeps its place in its note, and releasing restores every box.
    HiddenUnits,
    /// § The slot: one slot of the caller's height, or a presentation's rows, while a range the
    /// page holds is in force, from where its first block's text stands as previewed to the
    /// content column's right edge, in the body's colour, whose box `slot()` reports, standing
    /// before the range's first tag, or inside the empty item that is its first unit, empty unless
    /// a presentation is in force, with every block below a presented one on the baseline grid.
    Slot,
    /// § The rows: a presentation's rows in the slot, each run at its column in its colours and
    /// attributes, the cursor at its cell, and a changed row the only one a presentation touches.
    Rows,
    /// § The cell: what `metrics()` and `cell()` answer.
    Cell,
    /// § Page rules: what stays where across a change, the least whole scroll, the scroll a
    /// presentation's commands leave, the act a frame wrapped at other columns than its slot fits
    /// passes on, what a presentation held back leaves as it stands and when the page draws it,
    /// and every scroll a whole-pixel `scrollTo`.
    PageRules,
    /// § The view: what `view()` answers, what its `shows` names at each row around the viewport,
    /// and its `grown` against how far the first unit below the slot moved since the latest
    /// reading with no slot.
    View,
    /// specs/page-projection.md § Painting: the registry holds the ranges the latest paint
    /// string paints on the body shown, less those of the range in force, each set under its
    /// index's priority, on the body's nodes; and a paint step changes no node and moves no box.
    Painting,
    /// § What is under a point: what `hit()` answers at a cell of the slot, in a row's indent, on
    /// a word, a link, in a margin, between blocks, below the document and at a footnote
    /// definition's label.
    Hit,
    /// The marker of a match with no rendered text: one layer in the key's span below the text
    /// while a marker stands, each marker at its point's caret, an em wide, in the search
    /// background, one per point the page draws and none elsewhere.
    Marks,
    /// specs/raw-markup-text.md § What the page reads: a read step's answer holds, for each
    /// `raw` block that shares no line with the range in force, exactly its declared nodes, and
    /// no other block.
    RawReads,
    /// specs/raw-markup-text.md § The answer: a read step's answer is the spec's JSON for body
    /// version 1, or `null` when it reads no block.
    RawAnswer,
    /// A fixture's premise: the page sets up the case a step or an expectation word declares.
    Premise,
}

impl Rule {
    /// The rule's section of the spec, as a root-relative path and anchor, or `premise`.
    pub fn anchor(self) -> &'static str {
        match self {
            Rule::HiddenUnits => "specs/edit-in-place-page.md#hidden-units",
            Rule::Slot => "specs/edit-in-place-page.md#the-slot",
            Rule::Rows => "specs/edit-in-place-page.md#the-rows",
            Rule::Cell => "specs/edit-in-place-page.md#the-cell",
            Rule::PageRules => "specs/edit-in-place-page.md#page-rules",
            Rule::View => "specs/edit-in-place-page.md#the-view",
            Rule::Painting => "specs/page-projection.md#painting",
            Rule::Hit => "specs/edit-in-place-page.md#what-is-under-a-point",
            Rule::Marks => "specs/page-search.md#a-match-with-no-rendered-text",
            Rule::RawReads => "specs/raw-markup-text.md#what-the-page-reads",
            Rule::RawAnswer => "specs/raw-markup-text.md#the-answer",
            Rule::Premise => "premise",
        }
    }
}

/// One comparison of the readings that a rule fails.
#[derive(Clone, Debug, PartialEq)]
pub struct Violation {
    /// The spec section, or the premise, the comparison belongs to.
    pub rule: Rule,
    /// The 0-based index of the step whose reading fails it, or `None` for the whole scenario.
    pub step: Option<usize>,
    /// What failed it: the value read and the value the rule wants.
    pub detail: String,
    /// The step's canonical text, for the `Display`.
    step_text: Option<String>,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.step, &self.step_text) {
            (Some(step), Some(text)) => write!(
                f,
                "{}: step {} ({text}): {}",
                self.rule.anchor(),
                step + 1,
                self.detail
            ),
            (Some(step), None) => {
                write!(
                    f,
                    "{}: step {}: {}",
                    self.rule.anchor(),
                    step + 1,
                    self.detail
                )
            }
            (None, _) => write!(f, "{}: {}", self.rule.anchor(), self.detail),
        }
    }
}

/// Why [`check`] could not judge the readings.
#[derive(Debug)]
pub enum CheckError {
    /// The readings are not the scenario script's JSON.
    Readings(serde_json::Error),
    /// The readings' steps are not the fixture's, so the page ran another scenario or none.
    Steps {
        /// The fixture's steps, as [`Fixture::steps`] gives them.
        declared: Vec<String>,
        /// The steps the readings name, in order.
        read: Vec<String>,
    },
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CheckError::Readings(e) => write!(f, "the readings are not the scenario's JSON: {e}"),
            CheckError::Steps { declared, read } => write!(
                f,
                "the readings name the steps {read:?}, and the fixture declares {declared:?}"
            ),
        }
    }
}

impl std::error::Error for CheckError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CheckError::Readings(e) => Some(e),
            CheckError::Steps { .. } => None,
        }
    }
}

// `deserialize_with` makes each `Option` key required, so a key the script dropped is an error.
#[derive(Deserialize)]
struct Readings {
    before: Reading,
    steps: Vec<StepReading>,
}

#[derive(Deserialize)]
struct StepReading {
    step: String,
    reading: Reading,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reading {
    scroll_y: f64,
    inner_height: f64,
    scroll_max: f64,
    column: Column,
    background: String,
    slots: Vec<Slot>,
    #[serde(deserialize_with = "Option::deserialize")]
    reported: Option<Reported>,
    units: Vec<Tag>,
    markers: Vec<Marker>,
    labels: Vec<Label>,
    watched: Vec<Watched>,
    calls: Vec<Call>,
    #[serde(deserialize_with = "Option::deserialize")]
    cell: Option<rows::Cell>,
    advance: f64,
    /// The code face's advance at each font size of the body and of the tags' blocks, measured
    /// by the scenario's probe.
    #[serde(default)]
    advances: BTreeMap<String, f64>,
    /// The body's computed font size.
    #[serde(default)]
    body_size: Option<String>,
    /// The body's computed line height, `None` when it is not in px.
    #[serde(default)]
    body_line: Option<f64>,
    baseline: f64,
    body_top: f64,
    body_color: String,
    code_face: rows::Face,
    #[serde(deserialize_with = "Option::deserialize")]
    rows: Option<rows::Rows>,
    mutated: Vec<String>,
    cells: Vec<rows::Asked>,
    origin: Origin,
    code_faces: Vec<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    unsettled: Option<Unsettled>,
    /// A `view` step's two answers, each `null` or a string; `null` at any other step.
    #[serde(default)]
    views: Option<Vec<Option<String>>>,
    /// Each highlight the registry holds under a `wolf-` name.
    #[serde(default)]
    painted: Vec<PaintedSet>,
    /// A paint step's count of the body's mutation records; absent at any other step.
    #[serde(default)]
    paint_mutations: Option<u32>,
    /// What a restyle step read of the faces; absent at any other step.
    #[serde(default)]
    restyled: Option<Restyled>,
    /// What a hit step asked `hit()` and what it answered; absent at any other step.
    #[serde(default)]
    hit: Option<HitReading>,
    /// What a read step's first `read()` answered, a string or `null`; absent at any other step.
    #[serde(default)]
    read: Option<String>,
    /// The slots fixed over the viewport, which the window shown whole draws in; `null` while none
    /// stands.
    #[serde(default)]
    whole: Option<WholeReading>,
    /// What a present step's records on the body touched; absent at any other step.
    #[serde(default)]
    body: Option<BodyReading>,
    /// The document's `scrollWidth`.
    #[serde(default)]
    scroll_width: f64,
    /// The markers' layers, the markers, and the latest paint step's points.
    #[serde(default)]
    match_marks: MatchMarks,
    /// The `wolfgrid` events the page sent during the step.
    #[serde(default)]
    grids: u32,
    /// A present or `lapse` step's frame's columns, as the scenario handed them; absent at any
    /// other step.
    #[serde(default)]
    frame_columns: Option<usize>,
    /// A `lapse` step's milliseconds from the present step before it to the poll that saw the
    /// page draw its presentation, `None` past [`LAPSE_CEILING_MS`] and at any other step.
    #[serde(default)]
    lapsed: Option<f64>,
}

/// The block whose size and line height a reading's cell takes
/// (specs/edit-in-place-page.md#the-cell).
struct InForce<'a> {
    /// The unit, `F-L`, of the slot's first block, or `None` for the body.
    head: Option<&'a str>,
    /// The block's computed font size, `None` where the reading carries none.
    size: Option<&'a str>,
    /// The block's line height, the baseline unit where the reading carries none.
    line: f64,
}

impl Reading {
    /// The cell's block: with one slot standing, the first tag of the unit of the item it stands
    /// in, or else of the tag after it; with none, the body.
    fn in_force(&self) -> InForce<'_> {
        let [slot] = self.slots.as_slice() else {
            return InForce {
                head: None,
                size: self.body_size.as_deref(),
                line: self.body_line.unwrap_or(self.baseline),
            };
        };
        let head = slot.place.holder.as_deref().or(slot.place.after.as_deref());
        let tag = head.and_then(|unit| self.units.iter().find(|tag| tag.unit == unit));
        InForce {
            head,
            size: tag.and_then(|tag| tag.size.as_deref()),
            line: tag.and_then(|tag| tag.line).unwrap_or(self.baseline),
        }
    }

    /// The height of the cell the reading is in: the line height of [`Reading::in_force`].
    fn line(&self) -> f64 {
        self.in_force().line
    }

    /// The slot `range` would take, read with no slot placed for it: its first block is the first
    /// tag sharing a line with `range`, and its left edge where that block's text stood in the
    /// latest of `bare`, the readings with nothing active, that lays it out. `None` when no tag
    /// shares a line with `range`.
    fn slot_for<'a>(&'a self, range: (u32, u32), bare: &[&Reading]) -> Option<SlotFor<'a>> {
        let tag = self.units.iter().find(|tag| shares(tag.lines(), range))?;
        let left = bare
            .iter()
            .rev()
            .find_map(|was| was.units.iter().find(|t| t.unit == tag.unit)?.text);
        Some(SlotFor {
            head: &tag.unit,
            size: tag.size.as_deref(),
            line: tag.line.unwrap_or(self.baseline),
            advance: tag
                .size
                .as_deref()
                .and_then(|size| self.advances.get(size))
                .copied(),
            left,
        })
    }
}

/// The slot a presentation `present()` holds back would take, as [`Reading::slot_for`] reads it.
struct SlotFor<'a> {
    /// The unit, `F-L`, of its first block.
    head: &'a str,
    /// The block's computed font size, `None` where the reading carries none.
    size: Option<&'a str>,
    /// The block's line height, the baseline unit where the reading carries none.
    line: f64,
    /// The code face's advance at the block's size, `None` where the reading measured none.
    advance: Option<f64>,
    /// Its left edge, `None` while no reading with nothing active laid the block out.
    left: Option<f64>,
}

impl SlotFor<'_> {
    /// Whether a frame wrapped at `columns` fits the slot of `reading`'s content column, by
    /// [`rows::fits`]; `None` while the slot's advance or left edge is unknown.
    fn fits(&self, reading: &Reading, columns: usize) -> Option<bool> {
        let span = reading.column.right - self.left?;
        Some(rows::fits(columns as f64, self.advance?, span))
    }
}

/// The markers of a reading: each `div.wolf-marks`, each `div.wolf-mark`, and each point of the
/// latest paint step's string, in order, as the scenario reads them without the page logic.
#[derive(Default, Deserialize)]
struct MatchMarks {
    layers: Vec<MarkLayer>,
    placed: Vec<Placed>,
    points: Vec<PointReading>,
}

/// A markers' layer: whether its parent is the key's span, and its computed `z-index` and
/// `pointer-events`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MarkLayer {
    in_key: bool,
    z_index: String,
    pointer_events: String,
}

/// A marker: its `data-wolf-at`, whether its parent is a layer, its box in the viewport and its
/// computed background.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Placed {
    #[serde(deserialize_with = "Option::deserialize")]
    at: Option<String>,
    in_layer: bool,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    background: String,
}

/// A point of the latest paint step, `F-L O`, with the caret at it in the viewport, the computed
/// `font-size` of the element whose text holds it and that element's search background, each
/// `null` where its unit lays out no such text.
#[derive(Deserialize)]
struct PointReading {
    at: String,
    #[serde(deserialize_with = "Option::deserialize")]
    caret: Option<Caret>,
    #[serde(deserialize_with = "Option::deserialize")]
    em: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    background: Option<String>,
}

/// A caret's left edge, top and height in the viewport.
#[derive(Clone, Copy, Deserialize)]
struct Caret {
    left: f64,
    top: f64,
    height: f64,
}

/// The slots fixed over the viewport: how many stand, and of the first its box in the viewport,
/// whether its parent is a slot, which of a 5 by 5 grid of viewport points it holds, and its
/// rows; with the viewport's width and height, as the root's client box reads.
#[derive(Deserialize)]
struct WholeReading {
    count: usize,
    rect: Rect,
    width: f64,
    height: f64,
    nested: bool,
    points: Vec<bool>,
    rows: Vec<WholeRow>,
}

/// A row of the window shown whole: its `data-row`, its top and left in the viewport, its text and
/// how many strips it holds.
#[derive(Deserialize)]
struct WholeRow {
    row: f64,
    top: f64,
    left: f64,
    text: String,
    #[serde(default)]
    strips: usize,
}

/// What a present step's records on the body touched: how many added or removed the body's own
/// children, and the units, `F-L`, whose tags an attribute record targets or a child-list record
/// adds or removes.
#[derive(Deserialize)]
struct BodyReading {
    children: u32,
    units: Vec<String>,
}

/// What a hit step read: the point it asked about in the viewport, `null` when it found none, the
/// heights a `gap` or `below` point lies between, the answer, the root's left and right edges, the
/// viewport's width, and for an `indent` step how far right of the column the slot stands.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HitReading {
    #[serde(deserialize_with = "Option::deserialize")]
    x: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    y: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    between: Option<[f64; 2]>,
    #[serde(deserialize_with = "Option::deserialize")]
    answer: Option<String>,
    root_left: f64,
    root_right: f64,
    inner_width: f64,
    /// An `indent` step's slot's left edge less the content column's; absent at any other step.
    #[serde(default)]
    indent: Option<f64>,
}

/// A highlight the registry holds: its name, its priority and its ranges.
#[derive(Deserialize)]
struct PaintedSet {
    name: String,
    priority: f64,
    ranges: Vec<PaintedRange>,
}

/// A range of a registered highlight: its text, the unit `F-L` of the keyed carrier that holds
/// its start, and whether both its boundary nodes are on the body.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaintedRange {
    text: String,
    #[serde(deserialize_with = "Option::deserialize")]
    unit: Option<String>,
    on_body: bool,
}

/// What a `fail-face` step read when it asked `metrics()` again in the task that started the
/// code face's load: the answer, that face's load statuses and `document.fonts.status`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Unsettled {
    #[serde(deserialize_with = "Option::deserialize")]
    cell: Option<rows::Cell>,
    code_faces: Vec<String>,
    fonts: String,
    /// What `metrics()` answered as the page sent `wolfcell`, or `None` when it sent none within
    /// [`SETTLE_CEILING_MS`].
    #[serde(deserialize_with = "Option::deserialize")]
    settled: Option<Settled>,
}

/// What a `fail-face` step read as the page sent `wolfcell`: the milliseconds since its second
/// ask, and what `metrics()` answered then.
#[derive(Deserialize)]
struct Settled {
    ms: f64,
    #[serde(deserialize_with = "Option::deserialize")]
    cell: Option<rows::Cell>,
}

/// What a `restyle` step read of every face of `document.fonts`: before its style joined the
/// page's head, once each face had loaded, and after the style left.
#[derive(Deserialize)]
struct Restyled {
    before: Vec<FaceLoad>,
    after: Vec<FaceLoad>,
}

/// One face of `document.fonts`, named by its family, style and weight, and its load status.
#[derive(Deserialize)]
struct FaceLoad {
    face: String,
    status: String,
}

/// Where the document's origin lies in the viewport.
#[derive(Clone, Copy, Deserialize)]
struct Origin {
    left: f64,
    top: f64,
}

/// The steps the readings name, read before the readings themselves, so readings of other steps
/// are [`CheckError::Steps`] whatever else they lack.
#[derive(Deserialize)]
struct Named {
    steps: Vec<NamedStep>,
}

#[derive(Deserialize)]
struct NamedStep {
    step: String,
}

#[derive(Deserialize)]
struct Column {
    left: f64,
    right: f64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Rect {
    top: f64,
    bottom: f64,
    left: f64,
    right: f64,
}

#[derive(Deserialize)]
struct Slot {
    #[serde(flatten)]
    rect: Rect,
    background: String,
    empty: bool,
    place: Place,
}

/// Where a slot stands, each as a unit `F-L`: the last tag before it in document order, the first
/// tag after it outside it, and its parent when that parent is a tag.
#[derive(Debug, Deserialize)]
struct Place {
    #[serde(deserialize_with = "Option::deserialize")]
    before: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    after: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    holder: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Reported {
    top: f64,
    left: f64,
    width: f64,
    height: f64,
}

/// A tag the scenario read, with its block: the tagged element, or the element holding a run's or
/// a raw-markup block's nodes.
#[derive(Deserialize)]
struct Tag {
    unit: String,
    kind: String,
    tag: String,
    displayed: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    rect: Option<Rect>,
    /// The block's computed font size.
    #[serde(default)]
    size: Option<String>,
    /// The block's computed line height, `None` when it is not in px.
    #[serde(default)]
    line: Option<f64>,
    /// Where the block's text starts in the document: its border box's left edge inside its left
    /// border and padding, plus a positive first-line indent; `None` while it lays out no box.
    #[serde(default)]
    text: Option<f64>,
    /// The left edge of the block's border box in the document; `None` while it lays out no box.
    #[serde(default)]
    edge: Option<f64>,
    /// The block's left border and padding, in px.
    #[serde(default)]
    sides: f64,
    /// The block's computed `background-color`, `None` where the reading carries none.
    #[serde(default)]
    background: Option<String>,
}

impl Tag {
    /// The tag's unit as its first and last line, or `None` when its name is not `F-L`.
    fn lines(&self) -> Option<(u32, u32)> {
        unit_lines(&self.unit)
    }

    fn name(&self) -> String {
        format!("{} {} `{}`", self.kind, self.tag, self.unit)
    }
}

/// Where a watched label stands in the body's text outside the slot: in `total` places, of which
/// a box shows `shown`.
#[derive(Deserialize)]
struct Watched {
    label: String,
    shown: u32,
    total: u32,
}

#[derive(Deserialize)]
struct Marker {
    #[serde(deserialize_with = "Option::deserialize")]
    first: Option<String>,
    shown: bool,
}

/// A footnote definition's label: the unit `F-L` of the first tag in its definition, whether it
/// shows, its box while it does, and the box its place is read against, that tag's while it is
/// displayed or the definition's while it holds no tag.
#[derive(Deserialize)]
struct Label {
    #[serde(deserialize_with = "Option::deserialize")]
    first: Option<String>,
    shown: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    rect: Option<Rect>,
    #[serde(deserialize_with = "Option::deserialize")]
    against: Option<Rect>,
}

impl Label {
    /// The label's place: its box against the top left corner of the box it is read against, or
    /// `None` while either box is.
    fn place(&self) -> Option<Rect> {
        let (Some(label), Some(against)) = (self.rect, self.against) else {
            return None;
        };
        Some(Rect {
            top: label.top - against.top,
            bottom: label.bottom - against.top,
            left: label.left - against.left,
            right: label.right - against.left,
        })
    }
}

#[derive(Deserialize)]
struct Call {
    name: String,
    args: Vec<Value>,
}

fn unit_lines(unit: &str) -> Option<(u32, u32)> {
    let (first, last) = unit.split_once('-')?;
    Some((first.parse().ok()?, last.parse().ok()?))
}

fn eq(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOLERANCE_PX
}

fn same_rect(a: Option<Rect>, b: Option<Rect>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            eq(a.top, b.top) && eq(a.bottom, b.bottom) && eq(a.left, b.left) && eq(a.right, b.right)
        }
        _ => false,
    }
}

fn whole(v: f64) -> bool {
    v.is_finite() && v.fract() == 0.0
}

/// Whether the unit `lines` shares a line with the range `range`.
fn shares(lines: Option<(u32, u32)>, range: (u32, u32)) -> bool {
    lines.is_some_and(|(first, last)| first <= range.1 && last >= range.0)
}

/// The class `every-kind` counts a tag under: its kind, or for an element its tag, a heading's
/// as `heading`.
fn kind_class(tag: &Tag) -> &str {
    match (tag.kind.as_str(), tag.tag.as_str()) {
        ("element", "h1" | "h2" | "h3" | "h4" | "h5" | "h6") => "heading",
        ("element", element) => element,
        (kind, _) => kind,
    }
}

/// The scroll position `activate`, or `present` with a cursor, scrolls to from `y` for a slot
/// from `top` to `bottom` in a viewport `height` tall, whose row from `row.0` to `row.1` below
/// its top it shows when no whole position shows the slot whole, and the bounds `lo` and `hi` of
/// the whole positions that show the slot.
fn target(y: f64, top: f64, bottom: f64, height: f64, row: (f64, f64)) -> (f64, f64, f64) {
    let lo = (bottom - height).ceil();
    let hi = top.floor();
    let (rt, rb) = (top + row.0, top + row.1);
    let want = if y <= top && bottom <= y + height {
        y
    } else if lo <= hi {
        if top < y {
            hi
        } else {
            lo
        }
    } else if y <= rt && rb <= y + height {
        y
    } else if rt < y {
        rt.floor()
    } else {
        (rb - height).ceil()
    };
    (want, lo, hi)
}

/// The scroll position a landing's follow rule scrolls to from `y` for the cursor's row, from
/// `row.0` to `row.1` below a slot's `top`, in a viewport `height` tall: `y` while the row is
/// wholly in view, and otherwise the least whole scroll that shows it whole.
fn alone(y: f64, top: f64, height: f64, row: (f64, f64)) -> f64 {
    let (rt, rb) = (top + row.0, top + row.1);
    if y <= rt && rb <= y + height {
        y
    } else if rt < y {
        rt.floor()
    } else {
        (rb - height).ceil()
    }
}

/// The slot's height a step leaves in force: CSS pixels, or a presentation's rows.
#[derive(Clone, Copy)]
enum Height {
    Px(f64),
    Rows(u32),
}

impl Height {
    fn px(self, baseline: f64) -> f64 {
        match self {
            Height::Px(px) => px,
            Height::Rows(rows) => f64::from(rows) * baseline,
        }
    }
}

/// `Premise`: the slot from `rect`, whose shown row is `row` below its top and whose whole
/// showing positions are `lo..=hi`, lies against the viewport from `s0`, `height` tall, as
/// `premise` says.
fn check_premise(
    judge: &mut Judge,
    premise: Premise,
    s0: f64,
    height: f64,
    rect: Rect,
    row: (f64, f64),
    (lo, hi): (f64, f64),
) {
    let (rt, rb) = (rect.top + row.0, rect.top + row.1);
    let holds = match premise {
        Premise::InView => s0 <= rect.top && rect.bottom <= s0 + height,
        Premise::Below => rect.bottom > s0 + height && lo <= hi,
        Premise::Above => rect.top < s0 && lo <= hi,
        Premise::Taller => lo > hi,
        Premise::RowInView => lo > hi && s0 <= rt && rb <= s0 + height,
        Premise::RowBelow => lo > hi && rb > s0 + height,
        Premise::RowAbove => lo > hi && rt < s0,
        // `check_page` judges a click's premise against the hit's top.
        Premise::Moved => true,
        // `check_page` judges a search line's premise against its placement.
        _ => true,
    };
    if !holds {
        judge.fail(
            Rule::Premise,
            format!(
                "the slot reads {}..{}, its shown row {rt}..{rb}, against the viewport \
                 {s0}..{} before the step, which is not `{}`",
                rect.top,
                rect.bottom,
                s0 + height,
                premise.word()
            ),
        );
    }
}

/// Collects violations against one scenario.
struct Judge<'a> {
    before: &'a Reading,
    found: Vec<Violation>,
    step: Option<usize>,
    step_text: Option<String>,
}

impl Judge<'_> {
    fn fail(&mut self, rule: Rule, detail: String) {
        self.found.push(Violation {
            rule,
            step: self.step,
            detail,
            step_text: self.step_text.clone(),
        });
    }
}

/// Judges `readings`, the scenario script's JSON, against the active range's rules for
/// `fixture`, and returns one violation per failed comparison, in step order.
///
/// Positions are in the document's coordinates and compared to within a hundredth of a pixel.
/// A view's `grown` is judged against the latest earlier reading in which no slot stands, the one
/// before the first step included, unless a `swap`, `swap-present`, `cut` or `fail-face` step
/// came after it, and is not judged without one. A slot's left edge is judged against where its
/// first block's text stood in the latest reading with no slot that read it, and its rows' strips
/// against that block as that reading laid it out, and neither is judged without one. The cell,
/// and every count in cells, is in the line height of the slot's first block, or the body's with
/// no slot.
/// A present step is held back when [`holds_back`] says so, with its columns those its reading
/// carries. It then changes nothing `check` keeps but the body version shown, the cell is judged
/// against the slot its range would take until a later present step, an `activate` or a
/// `deactivate`, and the page against [`check_held`]; a `lapse` step is judged as a present step
/// of what it held back, by [`check_lapsed`] too. A step with `waits` it does not hold back fails
/// its premise.
/// [`Rule::Marks`] judges each reading's markers against the points of the latest paint step,
/// those the page draws while that step's version is shown and neither unit a point names shares
/// a line with the range in force or was cut, within half a pixel of each caret. It judges no
/// reading from a `cut` or `fail-face` step to the next step that is no `scroll`, `scroll slot`,
/// `view` or `hit`, since the page draws its markers again only then.
/// Readings whose steps are not the fixture's are [`CheckError::Steps`], judged by no rule;
/// readings missing a key the script writes are [`CheckError::Readings`].
pub fn check(fixture: &Fixture, readings: &str) -> Result<Vec<Violation>, CheckError> {
    let named: Named = serde_json::from_str(readings).map_err(CheckError::Readings)?;
    let read: Vec<String> = named.steps.into_iter().map(|s| s.step).collect();
    if read != fixture.steps {
        return Err(CheckError::Steps {
            declared: fixture.steps.clone(),
            read,
        });
    }
    let readings: Readings = serde_json::from_str(readings).map_err(CheckError::Readings)?;

    let before = &readings.before;
    let mut judge = Judge {
        before,
        found: Vec::new(),
        step: None,
        step_text: None,
    };
    if !whole(before.scroll_y) {
        judge.fail(
            Rule::PageRules,
            format!(
                "scrollY reads {} before the first step, wants a whole number",
                before.scroll_y
            ),
        );
    }
    if fixture.every_kind {
        check_every_kind(&mut judge, fixture);
    }
    check_watched_premise(&mut judge, fixture);
    check_footnotes_premise(&mut judge, fixture);
    rows::check_cell(&mut judge, before, None);
    rows::check_cells(&mut judge, before, None, &asked_cells(None));

    let mut in_force: Option<(u32, u32, Height)> = None;
    let mut presented: Option<&Presentation> = None;
    // A cut leaves the page without a unit's tags, so they are not judged against `before`.
    let mut cut = false;
    let mut previous = before;
    // The latest reading with no slot that no swap, cut or failed face came after: `grown`'s.
    let mut unslotted = before.slots.is_empty().then_some(before);
    // Every reading with no slot, latest last, where the slot's left edge is read.
    let mut bare: Vec<&Reading> = before
        .slots
        .is_empty()
        .then_some(before)
        .into_iter()
        .collect();
    // Whether the latest frame wrapped at other columns than its slot fits acted, as the page keeps.
    let mut carried = false;
    let mut painting = Painting::default();
    painting.judge(&mut judge, None, before, before, false);
    let mut marks_stale = false;
    // The top the latest text hit answered, which a click's present step carries.
    let mut click_top: Option<f64> = None;
    // While the window is shown whole: the range in force and the latest whole presentation.
    let mut shown_whole: Option<((u32, u32), &Presentation)> = None;
    // The scroll position before the window was first shown whole, forgotten as that state ends.
    let mut turned_from: Option<f64> = None;
    // The scroll position before a search line's first frame, forgotten as its frames end.
    let mut searched_from: Option<f64> = None;
    // The presentation `present()` holds back, with the columns its frame carried.
    let mut waiting: Option<(&Presentation, usize)> = None;
    // The cell width of the rows drawn, which `metrics()` answers but while a presentation waits.
    let mut drawn_width = before.cell.map_or(before.advance, |cell| cell.width());
    // A `lapse` step is judged as a present step of what the step before held back, not swapped.
    let lapses: Vec<Option<Op>> = fixture
        .ops
        .iter()
        .enumerate()
        .map(
            |(index, op)| match (op, index.checked_sub(1).map(|k| &fixture.ops[k])) {
                (Op::Lapse, Some(Op::Present { presentation, .. })) => Some(Op::Present {
                    swap: false,
                    presentation: presentation.clone(),
                    change: None,
                    scrolled: false,
                    grid: false,
                    waits: false,
                    premise: None,
                }),
                _ => None,
            },
        )
        .collect();
    let asked = fixture.asked_cells();
    for (index, ((op, step), asked)) in fixture
        .ops
        .iter()
        .zip(&readings.steps)
        .zip(&asked)
        .enumerate()
    {
        judge.step = Some(index);
        judge.step_text = Some(step.step.clone());
        let reading = &step.reading;
        let lapse = matches!(op, Op::Lapse);
        let op = match &lapses[index] {
            Some(drawn) if waiting.is_some() => drawn,
            _ => op,
        };
        let left = in_force.map(|(first, last, _)| (first, last));
        let was_presented = presented;
        let was_whole = shown_whole;
        // The columns the step's frame carried, which a `columns grid` step sets as it runs.
        let columns = match op {
            Op::Present { presentation, .. } => {
                reading.frame_columns.unwrap_or(presentation.frame.columns)
            }
            _ => 0,
        };
        let held_back = !lapse && holds_back(op, reading, left, was_presented, columns, &bare);
        if let Op::Present { waits: true, .. } = op {
            if !held_back {
                judge.fail(
                    Rule::Premise,
                    "the step `waits`, and present() would draw it: it names the range in force, \
                     carries no columns, comes first since activate() or deactivate(), shows the \
                     window whole, or its columns fit the slot its range would take"
                        .to_string(),
                );
            }
        }
        if lapse {
            check_lapsed(&mut judge, reading);
        }
        let turn = if held_back {
            Turn::Stay
        } else {
            turn_of(op, was_presented, turned_from, searched_from)
        };
        let mut change = None;
        match op {
            Op::Present {
                swap, presentation, ..
            } if held_back => {
                // The page shows what it showed, and only the body version it shows changes.
                waiting = Some((presentation, columns));
                painting.shown = Some(presentation.frame.version);
                if *swap {
                    cut = false;
                    painting.cut.clear();
                }
            }
            Op::Activate {
                first,
                last,
                height,
                ..
            } => {
                in_force = Some((*first, *last, Height::Px(*height)));
                presented = None;
                shown_whole = None;
                turned_from = None;
                searched_from = None;
                waiting = None;
            }
            Op::Deactivate => {
                in_force = None;
                presented = None;
                shown_whole = None;
                turned_from = None;
                searched_from = None;
                waiting = None;
            }
            Op::Present {
                swap,
                presentation,
                change: changed,
                ..
            } => {
                let frame = &presentation.frame;
                waiting = None;
                if frame.whole {
                    // The range and its slot's height stay as they stand under the window.
                    shown_whole = Some(((frame.first, frame.last), presentation));
                    turned_from = turned_from.or(Some(previous.scroll_y));
                    searched_from = None;
                } else {
                    in_force = Some((frame.first, frame.last, Height::Rows(frame.rows)));
                    shown_whole = None;
                    turned_from = None;
                    // `turn` has read the record of the frames this one ends. A search frame that
                    // lands opens a line, whose record is where `check_page` puts the landing.
                    let lands = matches!(turn, Turn::Back(_) | Turn::Hold(_) | Turn::Land(_));
                    searched_from = if frame.search && !lands {
                        searched_from.or(Some(previous.scroll_y))
                    } else {
                        None
                    };
                }
                cut &= !*swap;
                painting.shown = Some(frame.version);
                if *swap {
                    painting.cut.clear();
                }
                let held = holds(reading, (frame.first, frame.last));
                presented = held.then_some(presentation);
                change = changed.filter(|_| held && !frame.whole);
            }
            Op::Swap => {
                cut = false;
                painting.shown = None;
                painting.cut.clear();
            }
            Op::Cut(unit) => {
                cut = true;
                painting.cut.push(*unit);
            }
            Op::Scroll(_)
            | Op::ScrollSlot(_)
            | Op::View(_)
            | Op::Hit(_)
            | Op::Open(_)
            | Op::Lapse => {}
            Op::FailFace => check_failed_face(&mut judge, reading),
            Op::Restyle => check_restyled(&mut judge, reading),
            Op::Paint(paint) => painting.latest = Some(paint),
            // `read(q, 1)` takes 1 as the version of the body the page shows.
            Op::Read { .. } => {
                painting.shown = Some(1);
                check_read(
                    &mut judge,
                    fixture,
                    reading,
                    in_force.map(|(f, l, _)| (f, l)),
                );
            }
        }
        let range = in_force.map(|(first, last, _)| (first, last));
        let painted = matches!(op, Op::Paint(_));
        painting.judge(&mut judge, range, reading, previous, painted);
        // A cut or a failed face leaves markers the page has not drawn again since.
        match op {
            Op::Cut(_) | Op::FailFace | Op::Open(_) => marks_stale = true,
            Op::Scroll(_) | Op::ScrollSlot(_) | Op::View(_) | Op::Hit(_) => {}
            _ => marks_stale = false,
        }
        if !marks_stale {
            check_match_marks(&mut judge, reading, &painting.drawable(range));
        }
        let tags_match = !cut && check_tags_match(&mut judge, reading);
        if tags_match {
            check_hidden(&mut judge, reading, range, matches!(op, Op::Deactivate));
            check_watched(&mut judge, fixture, reading, range);
        }
        // `check_hidden` judges a deactivate's release, and a swap leaves no reading to judge by.
        let releases = !matches!(op, Op::Deactivate | Op::Present { swap: true, .. });
        if let (true, false, true, Some(left), Some(bare)) =
            (tags_match, held_back, releases, left, unslotted)
        {
            if range != Some(left) {
                check_released(&mut judge, reading, bare, left, range);
            }
        }
        let held = in_force.filter(|&(first, last, _)| holds(reading, (first, last)));
        let height = held.map(|(_, _, height)| height.px(reading.line()));
        let held = held.map(|(first, last, _)| (first, last));
        let text = text_left(reading, &bare);
        check_slot(&mut judge, reading, held, height, text, presented.is_some());
        if let (Op::Present { .. }, [slot]) = (op, reading.slots.as_slice()) {
            rows::check_grid_below(&mut judge, reading, slot.rect);
        }
        let waits_for =
            waiting.and_then(|(p, _)| reading.slot_for((p.frame.first, p.frame.last), &bare));
        rows::check_cell(&mut judge, reading, waits_for.as_ref());
        let width = match waiting {
            Some(_) => drawn_width,
            None => reading.cell.map_or(reading.advance, |cell| cell.width()),
        };
        drawn_width = width;
        // The page answers no view and no point while the window is shown whole.
        let answering = presented.filter(|_| shown_whole.is_none());
        if let Some(presentation) = answering {
            let strips = strips_for(reading, &bare);
            rows::check_rows(&mut judge, reading, presentation, width, strips, change);
        }
        rows::check_cells(&mut judge, reading, presented, asked);
        check_whole(&mut judge, op, reading, previous, shown_whole);
        if let Some((_, whole)) = shown_whole {
            rows::check_whole_rows(&mut judge, reading, whole, width);
        }
        if held_back {
            check_held(&mut judge, op, previous, reading);
        }
        let landing = matches!(turn, Turn::Back(_) | Turn::Hold(_) | Turn::Land(_));
        if let (true, Some((whole_range, _))) = (landing, was_whole) {
            if range == Some(whole_range) {
                check_body_untouched(&mut judge, reading, "the landing on the range shown whole");
            }
        }
        if let Op::View(premise) = op {
            check_view(&mut judge, reading, answering, *premise, unslotted);
        }
        if let Op::Hit(hit) = op {
            if let Some(top) = check_hit(&mut judge, hit, reading, answering) {
                click_top = Some(top);
            }
        }
        if matches!(
            op,
            Op::Swap | Op::Present { swap: true, .. } | Op::Cut(_) | Op::FailFace
        ) {
            unslotted = None;
        }
        if reading.slots.is_empty() {
            unslotted = Some(reading);
            bare.push(reading);
        }
        if held_back {
            // A presentation held back leaves the act it carries, and the scroll, as they stand.
            previous = reading;
            continue;
        }
        let acted = match op {
            Op::Present { presentation, .. } => {
                let frame = &presentation.frame;
                let acted = was_presented.is_none_or(|was| was.frame.act != frame.act);
                if frame.whole {
                    acted
                } else {
                    let acted = acted || carried;
                    carried = acted
                        && columns > 0
                        && !reading.slots.is_empty()
                        && reading
                            .cell
                            .is_some_and(|cell| cell.columns() != columns as f64);
                    acted
                }
            }
            _ => false,
        };
        let tags_kept = tags_match && same_tags(previous, reading);
        let landed_at = check_page(
            &mut judge,
            op,
            left,
            previous,
            reading,
            tags_kept,
            (was_presented, click_top, turn, searched_from, acted),
        );
        if let Op::Present { presentation, .. } = op {
            let frame = &presentation.frame;
            if frame.search && !frame.whole && landing {
                searched_from = Some(landed_at);
            }
        }
        previous = reading;
    }
    Ok(judge.found)
}

/// The turn a step makes to or from the window shown whole.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Turn {
    /// The step neither draws the window whole nor lands.
    Stay,
    /// A present step of a frame that shows the window whole.
    Whole,
    /// A landing with no row: back to the scroll position before the window was first shown whole
    /// or a search line's first frame, or holding the position when there is neither.
    Back(Option<f64>),
    /// A landing after the window shown whole that holds the cursor's row this many cells below
    /// the viewport's top.
    Hold(u32),
    /// A landing with a row while the window was not shown whole: as [`Turn::Hold`], but holding
    /// the position while the cursor's row is wholly in view there.
    Land(u32),
}

/// The turn `op` makes: a present step of a whole frame draws the window whole, and one whose
/// landing count rose over that of `before`, the presentation the page drew before, or fell below
/// it to a count above `0`, as a restarted Neovim's, lands, without a row back to `turned_from`
/// or else `searched_from`, and with one by [`Turn::Hold`] while `turned_from` is set.
fn turn_of(
    op: &Op,
    before: Option<&Presentation>,
    turned_from: Option<f64>,
    searched_from: Option<f64>,
) -> Turn {
    let Op::Present { presentation, .. } = op else {
        return Turn::Stay;
    };
    let frame = &presentation.frame;
    if frame.whole {
        return Turn::Whole;
    }
    let landed = before.is_some_and(|was| {
        let (now, drawn) = (frame.land.seq, was.frame.land.seq);
        now > drawn || (now < drawn && now > 0)
    });
    match (landed, frame.land.row) {
        (false, _) => Turn::Stay,
        (true, None) => Turn::Back(turned_from.or(searched_from)),
        (true, Some(row)) if turned_from.is_some() => Turn::Hold(row),
        (true, Some(row)) => Turn::Land(row),
    }
}

/// `PageRules` for the window shown whole: while `shown_whole`, one slot fixed over the viewport
/// stands inside the range's slot, its box the viewport's, holding every point of a 5 by 5 grid
/// of the viewport, and none stands otherwise. A whole step keeps the previous reading's scroll
/// position and, but for a `swap-present`, every tag's box, and its records on the body add or
/// remove none of the body's children and touch no unit's tag.
fn check_whole(
    judge: &mut Judge,
    op: &Op,
    reading: &Reading,
    previous: &Reading,
    shown_whole: Option<((u32, u32), &Presentation)>,
) {
    let rule = Rule::PageRules;
    if shown_whole.is_none() {
        if let Some(whole) = &reading.whole {
            judge.fail(
                rule,
                format!(
                    "{} slot(s) fixed over the viewport read, wants none, as the window is not \
                     shown whole",
                    whole.count
                ),
            );
        }
        return;
    }
    match &reading.whole {
        None => judge.fail(
            rule,
            "no slot fixed over the viewport reads, wants one while the window is shown whole"
                .to_string(),
        ),
        Some(whole) => {
            if whole.count != 1 {
                judge.fail(
                    rule,
                    format!(
                        "{} slots fixed over the viewport read, wants one",
                        whole.count
                    ),
                );
            }
            if !whole.nested {
                judge.fail(
                    rule,
                    "the fixed slot's parent is no slot, wants the range's slot".to_string(),
                );
            }
            let r = whole.rect;
            let viewport = eq(r.top, 0.0)
                && eq(r.left, 0.0)
                && eq(r.right, whole.width)
                && eq(r.bottom, whole.height);
            if !viewport {
                judge.fail(
                    rule,
                    format!(
                        "the fixed slot reads the viewport box {r:?}, wants the viewport's, {} by \
                         {}",
                        whole.width, whole.height
                    ),
                );
            }
            let held = whole.points.iter().filter(|&&held| held).count();
            if held != 25 || whole.points.len() != 25 {
                judge.fail(
                    rule,
                    format!(
                        "{held} of {} viewport points lie in the fixed slot, wants every one of 25",
                        whole.points.len()
                    ),
                );
            }
        }
    }
    let Op::Present {
        swap, presentation, ..
    } = op
    else {
        return;
    };
    if !presentation.frame.whole {
        return;
    }
    if !eq(reading.scroll_y, previous.scroll_y) {
        judge.fail(
            rule,
            format!(
                "scrollY reads {} after the turn to the window shown whole, wants {}, as before it",
                reading.scroll_y, previous.scroll_y
            ),
        );
    }
    if *swap {
        return;
    }
    if !same_tags(previous, reading) {
        judge.fail(
            rule,
            "the turn to the window shown whole changed the page's tags".to_string(),
        );
    } else {
        for (tag, was) in reading.units.iter().zip(&previous.units) {
            if !same_rect(tag.rect, was.rect) {
                judge.fail(
                    rule,
                    format!(
                        "{} reads the box {:?} under the window shown whole, wants its box \
                         before, {:?}",
                        tag.name(),
                        tag.rect,
                        was.rect
                    ),
                );
            }
        }
    }
    check_body_untouched(judge, reading, "the turn to the window shown whole");
}

/// Whether `present()` holds back `op`, a present step, by the rule of
/// specs/edit-in-place-page.md#page-rules: its frame is not whole, a presentation was drawn since
/// the latest `activate()` or `deactivate()`, the range in force, `left`, is another, and its
/// `columns`, above `0`, do not fit the slot its range would take in `reading`, as
/// [`Reading::slot_for`] reads it from `bare`. A `swap-present` is held back only while `left`
/// shares a line with a tag of the new body, since the page applies that range to it first.
fn holds_back(
    op: &Op,
    reading: &Reading,
    left: Option<(u32, u32)>,
    was_presented: Option<&Presentation>,
    columns: usize,
    bare: &[&Reading],
) -> bool {
    let Op::Present {
        swap, presentation, ..
    } = op
    else {
        return false;
    };
    let frame = &presentation.frame;
    let range = (frame.first, frame.last);
    let Some(standing) = left.filter(|&standing| standing != range) else {
        return false;
    };
    if frame.whole || was_presented.is_none() || columns == 0 {
        return false;
    }
    if *swap && !holds(reading, standing) {
        return false;
    }
    reading
        .slot_for(range, bare)
        .and_then(|slot| slot.fits(reading, columns))
        == Some(false)
}

/// `PageRules`, at a present step `present()` holds back: the scroll position, the slot's box and
/// the rows read as in `previous`, the reading before the step; a `present` touches nothing in
/// the slot and none of the body's children or units; the page sent one `wolfgrid` when the
/// columns `metrics()` answers differ from `previous`'s, and none otherwise; and every scroll call
/// is a whole-pixel `scrollTo`.
fn check_held(judge: &mut Judge, op: &Op, previous: &Reading, reading: &Reading) {
    let rule = Rule::PageRules;
    if !eq(reading.scroll_y, previous.scroll_y) {
        judge.fail(
            rule,
            format!(
                "scrollY reads {}, wants {}, as before the presentation held back",
                reading.scroll_y, previous.scroll_y
            ),
        );
    }
    let slot = |r: &Reading| match r.slots.as_slice() {
        [slot] => Some(slot.rect),
        _ => None,
    };
    if !same_rect(slot(reading), slot(previous)) {
        judge.fail(
            rule,
            format!(
                "the slot reads the box {:?}, wants its box before the presentation held back, \
                 {:?}",
                slot(reading),
                slot(previous)
            ),
        );
    }
    rows::check_rows_kept(judge, reading, previous);
    if matches!(op, Op::Present { swap: false, .. }) {
        if !reading.mutated.is_empty() {
            judge.fail(
                rule,
                format!(
                    "the presentation held back mutated {:?} in the slot, wants nothing",
                    reading.mutated
                ),
            );
        }
        check_body_untouched(judge, reading, "the presentation held back");
    }
    let columns = |r: &Reading| r.cell.map(|cell| cell.columns());
    let want = u32::from(columns(reading) != columns(previous));
    if reading.grids != want {
        judge.fail(
            rule,
            format!(
                "{} wolfgrid event(s) read, wants {want}, as metrics() answers {:?} columns, and \
                 {:?} before the step",
                reading.grids,
                columns(reading),
                columns(previous)
            ),
        );
    }
    check_calls(judge, reading);
}

/// `PageRules`, at a `lapse` step: the page drew the presentation it held back within
/// [`LAPSE_CEILING_MS`] of the present step before, and no sooner than [`HOLD_MS`] after it.
fn check_lapsed(judge: &mut Judge, reading: &Reading) {
    match reading.lapsed {
        None => judge.fail(
            Rule::PageRules,
            format!(
                "the page drew nothing it held back within {LAPSE_CEILING_MS} ms of the present \
                 step before, wants it drawn once HOLD_MS, {HOLD_MS} ms, has passed"
            ),
        ),
        Some(ms) if ms < f64::from(HOLD_MS) => judge.fail(
            Rule::PageRules,
            format!(
                "the page drew what it held back {ms} ms after the present step before, wants no \
                 sooner than HOLD_MS, {HOLD_MS} ms"
            ),
        ),
        Some(_) => {}
    }
}

/// `PageRules`: `what`, a present step, took no record on the body that adds or removes one of
/// its children or touches a unit's tag.
fn check_body_untouched(judge: &mut Judge, reading: &Reading, what: &str) {
    match &reading.body {
        None => judge.fail(
            Rule::PageRules,
            format!("{what} read no records on the body"),
        ),
        Some(body) if body.children > 0 || !body.units.is_empty() => judge.fail(
            Rule::PageRules,
            format!(
                "{what} took {} record(s) on the body's children and touched the units {:?}, \
                 wants none",
                body.children, body.units
            ),
        ),
        Some(_) => {}
    }
}

/// What [`Rule::Painting`] judges a reading against: the latest paint step, the body version the
/// page shows, and the units a `cut` removed since the latest swap.
#[derive(Default)]
struct Painting<'a> {
    latest: Option<&'a Paint>,
    shown: Option<u64>,
    cut: Vec<(u32, u32)>,
}

impl Painting<'_> {
    /// `Painting`: `reading`'s registry holds, set by set, the (unit, text) of each range the
    /// latest paint step paints when its version is the one shown, but those in a unit sharing a
    /// line with `range` or cut, and none otherwise, each set at its index's priority and each
    /// range on the body's nodes; and with `paint_step`, the step changed no node, and every
    /// tag's box and the page's scroll height and width are `previous`'s.
    fn judge(
        &self,
        judge: &mut Judge,
        range: Option<(u32, u32)>,
        reading: &Reading,
        previous: &Reading,
        paint_step: bool,
    ) {
        let rule = Rule::Painting;
        let sets: &[(&str, Painted)] = match self.latest {
            Some(paint) if self.shown == Some(paint.version) => &paint.sets,
            _ => &[],
        };
        let kept = |unit: &str| {
            let lines = unit_lines(unit);
            !range.is_some_and(|range| shares(lines, range))
                && !self.cut.iter().any(|&cut| lines == Some(cut))
        };
        let wanted: Vec<(usize, &str, Painted)> = sets
            .iter()
            .enumerate()
            .map(|(index, (name, ranges))| {
                let mut ranges: Painted = ranges
                    .iter()
                    .filter(|(unit, _)| kept(unit))
                    .cloned()
                    .collect();
                ranges.sort();
                (index, *name, ranges)
            })
            .collect();
        for set in &reading.painted {
            let mut held: Painted = set
                .ranges
                .iter()
                .map(|r| {
                    let unit = r.unit.clone().unwrap_or_else(|| "null".to_string());
                    (unit, r.text.clone())
                })
                .collect();
            held.sort();
            let want = wanted.iter().find(|(_, name, _)| *name == set.name);
            let want_ranges = want.map_or(&[][..], |(_, _, ranges)| ranges.as_slice());
            if held != want_ranges {
                judge.fail(
                    rule,
                    format!(
                        "the highlight `{}` holds the (unit, text) ranges {held:?}, wants \
                         {want_ranges:?}",
                        set.name
                    ),
                );
            }
            if let Some((index, _, _)) = want {
                if set.priority != *index as f64 {
                    judge.fail(
                        rule,
                        format!(
                            "the highlight `{}` reads the priority {}, wants its set's index {index}",
                            set.name, set.priority
                        ),
                    );
                }
            }
            let off = set.ranges.iter().filter(|r| !r.on_body).count();
            if off > 0 {
                judge.fail(
                    rule,
                    format!(
                        "the highlight `{}` holds {off} range(s) off the body's nodes",
                        set.name
                    ),
                );
            }
        }
        for (_, name, ranges) in &wanted {
            if !ranges.is_empty() && !reading.painted.iter().any(|set| set.name == *name) {
                judge.fail(
                    rule,
                    format!("the registry holds no highlight `{name}`, wants {ranges:?}"),
                );
            }
        }
        if !paint_step {
            return;
        }
        if reading.paint_mutations != Some(0) {
            judge.fail(
                rule,
                format!(
                    "the paint step's body took {:?} mutation record(s), wants 0",
                    reading.paint_mutations
                ),
            );
        }
        for (what, now, was) in [
            ("scroll height", reading.scroll_max, previous.scroll_max),
            ("scroll width", reading.scroll_width, previous.scroll_width),
        ] {
            if !eq(now, was) {
                judge.fail(
                    rule,
                    format!("the paint step left the page's {what} at {now}, wants {was}"),
                );
            }
        }
        if !same_tags(previous, reading) {
            judge.fail(rule, "the paint step changed the page's tags".to_string());
            return;
        }
        for (tag, was) in reading.units.iter().zip(&previous.units) {
            if !same_rect(tag.rect, was.rect) {
                judge.fail(
                    rule,
                    format!(
                        "{} reads the box {:?} after the paint step, wants its box before it, {:?}",
                        tag.name(),
                        tag.rect,
                        was.rect
                    ),
                );
            }
        }
    }

    /// Whether the page draws each point of the latest paint step: when its version is the one
    /// shown, and neither the point's unit nor the unit that holds its range shares a line with
    /// `range` or was cut.
    fn drawable(&self, range: Option<(u32, u32)>) -> Vec<bool> {
        let Some(paint) = self.latest else {
            return Vec::new();
        };
        let shown = self.shown == Some(paint.version);
        let kept = |lines: (u32, u32)| {
            !range.is_some_and(|range| shares(Some(lines), range)) && !self.cut.contains(&lines)
        };
        paint
            .points
            .iter()
            .map(|p| shown && kept((p.first, p.last)) && kept((p.source_first, p.source_last)))
            .collect()
    }
}

/// How far a marker's edge may lie from its caret's, in CSS px.
const MARK_TOLERANCE_PX: f64 = 0.5;

/// `Marks`: `reading`'s markers against the latest paint step's points, `drawable` saying of
/// each whether the page draws it. While no marker stands no layer does, and else one, in the
/// key's span, at `z-index` `-1` and with no pointer events. Each marker lies in the layer and
/// names a drawable point with a caret, no two the same, and stands at that caret, as tall, an em
/// wide and in the point's background. Each such point whose caret lies from half a viewport
/// above the viewport to half a viewport below it has a marker.
fn check_match_marks(judge: &mut Judge, reading: &Reading, drawable: &[bool]) {
    let rule = Rule::Marks;
    let marks = &reading.match_marks;
    if marks.points.len() != drawable.len() {
        judge.fail(
            rule,
            format!(
                "the reading lists {} point(s), and the latest paint step's string carries {}",
                marks.points.len(),
                drawable.len()
            ),
        );
        return;
    }
    let layers = &marks.layers;
    if marks.placed.is_empty() {
        if !layers.is_empty() {
            judge.fail(
                rule,
                format!(
                    "{} markers' layer(s) stand with no marker, wants none",
                    layers.len()
                ),
            );
        }
    } else if let [layer] = layers.as_slice() {
        if !layer.in_key || layer.z_index != "-1" || layer.pointer_events != "none" {
            judge.fail(
                rule,
                format!(
                    "the markers' layer reads in the key's span {}, `z-index` {} and \
                     `pointer-events` {}, wants true, -1 and none",
                    layer.in_key, layer.z_index, layer.pointer_events
                ),
            );
        }
    } else {
        judge.fail(
            rule,
            format!("{} markers' layer(s) stand, wants one", layers.len()),
        );
    }
    let point = |at: &str| {
        marks
            .points
            .iter()
            .zip(drawable)
            .find(|(p, &d)| d && p.at == at && p.caret.is_some())
            .map(|(p, _)| p)
    };
    let mut seen: Vec<&str> = Vec::new();
    for m in &marks.placed {
        let at = m.at.as_deref().unwrap_or("null");
        if !m.in_layer {
            judge.fail(
                rule,
                format!("the marker `{at}` lies outside the markers' layer"),
            );
        }
        if seen.contains(&at) {
            judge.fail(rule, format!("two markers stand at `{at}`, wants one"));
            continue;
        }
        seen.push(at);
        let Some(p) = point(at) else {
            judge.fail(
                rule,
                format!("a marker stands at `{at}`, which names no point the page draws"),
            );
            continue;
        };
        let (Some(caret), Some(em)) = (p.caret, p.em) else {
            continue;
        };
        let mut off = Vec::new();
        if (m.left - caret.left).abs() > MARK_TOLERANCE_PX {
            off.push(format!(
                "left {} against the caret's {}",
                m.left, caret.left
            ));
        }
        if (m.top - caret.top).abs() > MARK_TOLERANCE_PX {
            off.push(format!("top {} against the caret's {}", m.top, caret.top));
        }
        if (m.height - caret.height).abs() > MARK_TOLERANCE_PX {
            off.push(format!(
                "height {} against the caret's {}",
                m.height, caret.height
            ));
        }
        if (m.width - em).abs() > MARK_TOLERANCE_PX {
            off.push(format!("width {} against the em {em}", m.width));
        }
        if p.background.as_deref() != Some(m.background.as_str()) {
            off.push(format!(
                "background {} against the search background {:?}",
                m.background, p.background
            ));
        }
        if !off.is_empty() {
            judge.fail(rule, format!("the marker `{at}` reads {}", off.join(", ")));
        }
    }
    let height = reading.inner_height;
    for (p, _) in marks.points.iter().zip(drawable).filter(|(_, &d)| d) {
        let Some(caret) = p.caret else {
            continue;
        };
        let near = caret.top >= -height / 2.0 && caret.top < 1.5 * height;
        if near && !seen.contains(&p.at.as_str()) {
            judge.fail(
                rule,
                format!(
                    "the point `{}`, whose caret's top is {} in a viewport {height} tall, has no \
                     marker",
                    p.at, caret.top
                ),
            );
        }
    }
}

/// `RawReads` and `RawAnswer` for a read step: the first `read()` answered body version 1 with,
/// for each `raw` block of `fixture` that shares no line with `range`, a block of exactly its
/// declared nodes, in unit order, and no other block, or `null` when no block is declared so.
fn check_read(judge: &mut Judge, fixture: &Fixture, reading: &Reading, range: Option<(u32, u32)>) {
    type Block = (u32, u32, Vec<(String, bool, bool)>);
    #[derive(Deserialize)]
    struct Answer {
        version: u64,
        blocks: Vec<Block>,
    }
    let mut want: Vec<Block> = fixture
        .raw
        .iter()
        .filter(|(unit, _)| !range.is_some_and(|range| shares(Some(*unit), range)))
        .map(|((first, last), nodes)| {
            let nodes = nodes
                .iter()
                .map(|n| (n.text.clone(), n.starts_line, n.kept))
                .collect();
            (*first, *last, nodes)
        })
        .collect();
    want.sort_by_key(|(first, _, _)| *first);
    let Some(text) = &reading.read else {
        if !want.is_empty() {
            judge.fail(
                Rule::RawAnswer,
                format!("read() answered null, wants the blocks {want:?}"),
            );
        }
        return;
    };
    let answer: Answer = match serde_json::from_str(text) {
        Ok(answer) => answer,
        Err(e) => {
            judge.fail(
                Rule::RawAnswer,
                format!("read() answered {text:?}, which is not the spec's JSON: {e}"),
            );
            return;
        }
    };
    if answer.version != 1 {
        judge.fail(
            Rule::RawAnswer,
            format!("read() answered body version {}, wants 1", answer.version),
        );
    }
    if want.is_empty() {
        judge.fail(
            Rule::RawAnswer,
            format!("read() answered {text:?}, wants null, since it reads no block"),
        );
    }
    for block in &want {
        let read = answer
            .blocks
            .iter()
            .find(|(first, last, _)| (*first, *last) == (block.0, block.1));
        if read != Some(block) {
            judge.fail(
                Rule::RawReads,
                format!(
                    "read() answered {read:?} for block {}-{}, wants its nodes {:?}",
                    block.0, block.1, block.2
                ),
            );
        }
    }
    for (first, last, _) in &answer.blocks {
        if !want.iter().any(|w| (w.0, w.1) == (*first, *last)) {
            judge.fail(
                Rule::RawReads,
                format!("read() answered block {first}-{last}, which it is not to read"),
            );
        }
    }
}

/// `Premise`: after a `fail-face` step, a face of the code blocks' first family reads `error`,
/// and in the task that started its load it read `error` while `document.fonts` read `loading`.
/// `Cell`: `metrics()` asked in that task answers `null`, since that load has not settled, and
/// the page then sends `wolfcell` within [`SETTLE_CEILING_MS`], as `metrics()` answers a cell.
fn check_failed_face(judge: &mut Judge, reading: &Reading) {
    if !reading.code_faces.iter().any(|status| status == "error") {
        judge.fail(
            Rule::Premise,
            format!(
                "the code face {:?} reads the load statuses {:?}, wants one `error`",
                reading.code_face, reading.code_faces
            ),
        );
    }
    let Some(unsettled) = &reading.unsettled else {
        judge.fail(
            Rule::Premise,
            "the step read nothing in the task that started the code face's load".to_string(),
        );
        return;
    };
    if unsettled.fonts != "loading" || !unsettled.code_faces.iter().any(|status| status == "error")
    {
        judge.fail(
            Rule::Premise,
            format!(
                "in the task that started the code face's load, the face reads {:?} and the font \
                 set {:?}, wants an `error` while a load is in progress",
                unsettled.code_faces, unsettled.fonts
            ),
        );
    }
    if let Some(cell) = unsettled.cell {
        judge.fail(
            Rule::Cell,
            format!(
                "metrics() asked in the task that started the code face's load reads {cell:?}, \
                 wants null while that load is in progress"
            ),
        );
    }
    match &unsettled.settled {
        None => judge.fail(
            Rule::Cell,
            format!(
                "the page sent no wolfcell within {SETTLE_CEILING_MS} ms of the null ask, wants \
                 one once the code face's load settles"
            ),
        ),
        Some(Settled { ms, cell: None }) => judge.fail(
            Rule::Cell,
            format!(
                "metrics() reads null as the page sends wolfcell, {ms} ms after the null ask, \
                 wants the cell, since the code face's load has settled"
            ),
        ),
        Some(_) => {}
    }
}

/// `Premise`: a face that read `loaded` before a `restyle` step's style joined the page reads
/// `unloaded` after it left, so the engine rebuilt the page's faces.
fn check_restyled(judge: &mut Judge, reading: &Reading) {
    let Some(restyled) = &reading.restyled else {
        judge.fail(
            Rule::Premise,
            "the restyle read no face before and after its style".to_string(),
        );
        return;
    };
    let unloaded = |face: &FaceLoad| {
        restyled
            .after
            .iter()
            .any(|after| after.face == face.face && after.status == "unloaded")
    };
    let dropped = restyled
        .before
        .iter()
        .any(|before| before.status == "loaded" && unloaded(before));
    if !dropped {
        let read = |faces: &[FaceLoad]| -> Vec<String> {
            faces
                .iter()
                .map(|f| format!("{} {}", f.face, f.status))
                .collect()
        };
        judge.fail(
            Rule::Premise,
            format!(
                "no face read `loaded` before the restyle and `unloaded` after it: before {:?}, \
                 after {:?}",
                read(&restyled.before),
                read(&restyled.after)
            ),
        );
    }
}

/// `Premise`: the activations together share a line with a displayed tag of each kind.
fn check_every_kind(judge: &mut Judge, fixture: &Fixture) {
    let ranges: Vec<(u32, u32)> = fixture
        .ops
        .iter()
        .filter_map(|op| match op {
            Op::Activate { first, last, .. } => Some((*first, *last)),
            Op::Present { presentation, .. } => {
                Some((presentation.frame.first, presentation.frame.last))
            }
            _ => None,
        })
        .collect();
    for kind in KINDS {
        let covered = judge.before.units.iter().any(|tag| {
            tag.displayed
                && kind_class(tag) == kind
                && ranges.iter().any(|&range| shares(tag.lines(), range))
        });
        if !covered {
            judge.fail(
                Rule::Premise,
                format!(
                    "`{EVERY_KIND}`: no activation shares a line with a displayed tag of the kind \
                     `{kind}`"
                ),
            );
        }
    }
}

/// Whether some tag of `reading` shares a line with `range`, so the page places a slot for it.
fn holds(reading: &Reading, range: (u32, u32)) -> bool {
    reading.units.iter().any(|tag| shares(tag.lines(), range))
}

/// Whether two readings hold the same tags, tag for tag, and the same list items and labels.
fn same_tags(a: &Reading, b: &Reading) -> bool {
    a.units.len() == b.units.len()
        && a.markers.len() == b.markers.len()
        && a.labels.len() == b.labels.len()
        && a.units
            .iter()
            .zip(&b.units)
            .all(|(x, y)| x.unit == y.unit && x.kind == y.kind && x.tag == y.tag)
}

/// `HiddenUnits`, H1: the reading holds the tags, list items and labels of the reading before the
/// first step, so the others can be judged tag for tag.
fn check_tags_match(judge: &mut Judge, reading: &Reading) -> bool {
    if same_tags(judge.before, reading) {
        return true;
    }
    let names = |r: &Reading| r.units.iter().map(Tag::name).collect::<Vec<_>>();
    let detail = format!(
        "the page's tags read {:?}, {} list item(s) and {} label(s), wants those before the first \
         step, {:?}, {} list item(s) and {} label(s)",
        names(reading),
        reading.markers.len(),
        reading.labels.len(),
        names(judge.before),
        judge.before.markers.len(),
        judge.before.labels.len()
    );
    judge.fail(Rule::HiddenUnits, detail);
    false
}

/// `HiddenUnits` on readings whose tags H1 matched: each active tag is not displayed and every
/// other is as before the first step, each list item shows its bullet and each footnote
/// definition its label unless its first unit is active, a shown label keeps the place it had
/// before the first step, and after `deactivate` every tag and label has its box from before the
/// first step, which alone judges a label's place there.
fn check_hidden(
    judge: &mut Judge,
    reading: &Reading,
    range: Option<(u32, u32)>,
    deactivated: bool,
) {
    let rule = Rule::HiddenUnits;
    let before = judge.before;
    for (tag, was) in reading.units.iter().zip(&before.units) {
        let active = range.is_some_and(|range| shares(tag.lines(), range));
        let want = !active && was.displayed;
        if tag.displayed != want {
            let detail = format!(
                "{} reads displayed {}, wants {want}{}",
                tag.name(),
                tag.displayed,
                if active {
                    ", as a unit of the active range"
                } else {
                    ", as before the first step"
                }
            );
            judge.fail(rule, detail);
        }
        if deactivated && !same_rect(tag.rect, was.rect) {
            let detail = format!(
                "{} reads the box {:?} after deactivate, wants its box before the first step, {:?}",
                tag.name(),
                tag.rect,
                was.rect
            );
            judge.fail(rule, detail);
        }
    }
    for (index, (marker, was)) in reading.markers.iter().zip(&before.markers).enumerate() {
        let active =
            range.is_some_and(|range| shares(marker.first.as_deref().and_then(unit_lines), range));
        let want = was.shown && !active;
        if marker.shown != want {
            let detail = format!(
                "list item #{index}, first unit {:?}, reads its bullet shown {}, wants {want}",
                marker.first, marker.shown
            );
            judge.fail(rule, detail);
        }
    }
    for (index, (label, was)) in reading.labels.iter().zip(&before.labels).enumerate() {
        let active =
            range.is_some_and(|range| shares(label.first.as_deref().and_then(unit_lines), range));
        let want = was.shown && !active;
        if label.shown != want {
            let detail = format!(
                "footnote label #{index}, first unit {:?}, reads its label shown {}, wants {want}",
                label.first, label.shown
            );
            judge.fail(rule, detail);
        }
        let place = label.place();
        let moved = place.is_none() || !same_rect(place, was.place());
        if label.shown && !deactivated && moved {
            let detail = format!(
                "footnote label #{index}, first unit {:?}, stands out of its place: its box reads \
                 {:?} against {:?}, wants its place before the first step, {:?} against {:?}",
                label.first, label.rect, label.against, was.rect, was.against
            );
            judge.fail(rule, detail);
        }
        if deactivated && !same_rect(label.rect, was.rect) {
            let detail = format!(
                "footnote label #{index} reads the box {:?} after deactivate, wants its box before \
                 the first step, {:?}",
                label.rect, was.rect
            );
            judge.fail(rule, detail);
        }
    }
}

/// `HiddenUnits`, at a step that releases the range `left` for `range`: each tag of a unit `left`
/// held and `range` does not, displayed in `bare`, the latest reading with nothing active, and
/// holding no slot, has the height and the left and right edges of its box there, and its top
/// too while it lies above `range`.
fn check_released(
    judge: &mut Judge,
    reading: &Reading,
    bare: &Reading,
    left: (u32, u32),
    range: Option<(u32, u32)>,
) {
    for (tag, was) in reading.units.iter().zip(&bare.units) {
        let released = shares(tag.lines(), left) && !range.is_some_and(|r| shares(tag.lines(), r));
        let (true, true, Some(now), Some(then)) = (released, was.displayed, tag.rect, was.rect)
        else {
            continue;
        };
        let inside = |slot: &Slot| {
            slot.rect.top >= now.top - TOLERANCE_PX && slot.rect.bottom <= now.bottom + TOLERANCE_PX
        };
        if reading.slots.iter().any(inside) {
            continue;
        }
        let above = range.is_none_or(|r| tag.lines().is_some_and(|(_, last)| last < r.0));
        let kept = eq(now.bottom - now.top, then.bottom - then.top)
            && eq(now.left, then.left)
            && eq(now.right, then.right)
            && (!above || eq(now.top, then.top));
        if !kept {
            let want = if above {
                "exactly"
            } else {
                "the height and edges of"
            };
            judge.fail(
                Rule::HiddenUnits,
                format!(
                    "{} reads the box {now:?} once the range {}-{} that held it is released, \
                     wants {want} its box with nothing active, {then:?}",
                    tag.name(),
                    left.0,
                    left.1
                ),
            );
        }
    }
}

/// `Premise`: before the first step, the page shows each watched label wherever it stands, in at
/// least one place.
fn check_watched_premise(judge: &mut Judge, fixture: &Fixture) {
    for (label, _) in &fixture.watched {
        let read = judge.before.watched.iter().find(|w| &w.label == label);
        let detail = match read {
            Some(w) if w.total >= 1 && w.shown == w.total => continue,
            Some(w) => format!(
                "the watched word `{label}` shows in {} of its {} place(s) before the first step, \
                 wants every place and at least one",
                w.shown, w.total
            ),
            None => format!("the reading before the first step holds no watched word `{label}`"),
        };
        judge.fail(Rule::Premise, detail);
    }
}

/// `Premise`: before the first step, the page holds as many footnote definitions' labels as the
/// fixture's `footnotes` counts, each shown.
fn check_footnotes_premise(judge: &mut Judge, fixture: &Fixture) {
    let Some(count) = fixture.footnotes else {
        return;
    };
    let labels = &judge.before.labels;
    let read = labels.len();
    let shown = labels.iter().filter(|label| label.shown).count();
    if read != count || shown != count {
        judge.fail(
            Rule::Premise,
            format!(
                "the reading before the first step holds {read} footnote label(s), {shown} of them \
                 shown, wants {count}, each shown"
            ),
        );
    }
}

/// `HiddenUnits`: each watched label stands in as many places as before the first step, and shows
/// in none of them while its line's unit shares a line with `range`, and in every one otherwise.
fn check_watched(
    judge: &mut Judge,
    fixture: &Fixture,
    reading: &Reading,
    range: Option<(u32, u32)>,
) {
    for (label, unit) in &fixture.watched {
        let Some(w) = reading.watched.iter().find(|w| &w.label == label) else {
            judge.fail(
                Rule::HiddenUnits,
                format!("the reading holds no watched word `{label}`"),
            );
            continue;
        };
        let total = judge
            .before
            .watched
            .iter()
            .find(|b| &b.label == label)
            .map_or(w.total, |b| b.total);
        let active = range.is_some_and(|range| shares(Some(*unit), range));
        let want = if active { 0 } else { total };
        if w.total != total || w.shown != want {
            let detail = format!(
                "the watched word `{label}` of unit {}-{} shows in {} of its {} place(s), wants \
                 {want} of the {total} it stands in before the first step{}",
                unit.0,
                unit.1,
                w.shown,
                w.total,
                if active {
                    ", as a word of the active range"
                } else {
                    ", as a word outside the active range"
                }
            );
            judge.fail(Rule::HiddenUnits, detail);
        }
    }
}

/// `Slot`: one slot while a range the page holds is in force and none otherwise, of the height
/// in force, from `text`, where its first block's text stood with nothing active, when known, to
/// the content column's right edge, in the body's colour, standing where [`check_place`] wants
/// for the range `held`, holding the rows exactly while `presented`, and `slot()` reports its box.
fn check_slot(
    judge: &mut Judge,
    reading: &Reading,
    held: Option<(u32, u32)>,
    height: Option<f64>,
    text: Option<f64>,
    presented: bool,
) {
    let rule = Rule::Slot;
    let want = usize::from(height.is_some());
    if reading.slots.len() != want {
        let detail = format!("{} slot(s) read, wants {want}", reading.slots.len());
        judge.fail(rule, detail);
    }
    let [slot] = reading.slots.as_slice() else {
        if reading.slots.is_empty() {
            if let Some(reported) = &reading.reported {
                judge.fail(
                    rule,
                    format!("slot() reads {reported:?} with no slot, wants null"),
                );
            }
        }
        return;
    };
    let rect = slot.rect;
    if let Some(range) = held {
        check_place(judge, &slot.place, range);
    }
    if let Some(height) = height {
        let read = rect.bottom - rect.top;
        if !eq(read, height) {
            judge.fail(
                rule,
                format!("the slot's height reads {read}, wants {height}"),
            );
        }
    }
    if let Some(want) = text.filter(|&want| !eq(rect.left, want)) {
        judge.fail(
            rule,
            format!(
                "the slot's left edge reads {}, wants where its first block's text stood with \
                 nothing active, {want}",
                rect.left
            ),
        );
    }
    let (read, want) = (rect.right, reading.column.right);
    if !eq(read, want) {
        judge.fail(
            rule,
            format!("the slot's right edge reads {read}, wants the content column's {want}"),
        );
    }
    if slot.empty == presented {
        let detail = if presented {
            "the slot reads no child node, wants the presentation's rows"
        } else {
            "the slot reads a child node, wants none, as no presentation is in force"
        };
        judge.fail(rule, detail.to_string());
    }
    if slot.background != reading.background {
        judge.fail(
            rule,
            format!(
                "the slot's background reads {:?}, wants the body's {:?}",
                slot.background, reading.background
            ),
        );
    }
    let wants = [
        ("top", rect.top),
        ("left", rect.left),
        ("width", rect.right - rect.left),
        ("height", rect.bottom - rect.top),
    ];
    match &reading.reported {
        None => judge.fail(rule, "slot() reads null with a slot standing".to_string()),
        Some(reported) => {
            let reads = [reported.top, reported.left, reported.width, reported.height];
            for ((what, want), read) in wants.into_iter().zip(reads) {
                if !eq(read, want) {
                    judge.fail(
                        rule,
                        format!("slot() reads the {what} {read}, wants the slot's {want}"),
                    );
                }
            }
        }
    }
}

/// Where the text of the first block of `reading`'s one slot stood in the latest of `bare`, the
/// readings with no slot, whose first tag of that block's unit lays out a box.
fn text_left(reading: &Reading, bare: &[&Reading]) -> Option<f64> {
    let head = reading.in_force().head?;
    bare.iter()
        .rev()
        .find_map(|was| was.units.iter().find(|tag| tag.unit == head)?.text)
}

/// The strips the rows of `reading`'s one slot want, by its first block in the latest of `bare`,
/// the readings with no slot, that lays that block out: one from the block's left edge, as wide
/// as its left border and padding, while it is an element of its own that paints a background,
/// and none otherwise. With no such reading no strip is judged.
fn strips_for(reading: &Reading, bare: &[&Reading]) -> rows::Strips {
    let Some(head) = reading.in_force().head else {
        return rows::Strips::Unjudged;
    };
    let laid = bare.iter().rev().find_map(|was| {
        was.units
            .iter()
            .find(|tag| tag.unit == head)
            .filter(|tag| tag.edge.is_some())
    });
    let Some(tag) = laid else {
        return rows::Strips::Unjudged;
    };
    let paints = tag
        .background
        .as_deref()
        .is_some_and(|background| background != rows::TRANSPARENT);
    match tag.edge {
        Some(left) if tag.kind == "element" && paints => rows::Strips::At(rows::Strip {
            left,
            width: tag.sides,
        }),
        _ => rows::Strips::Unpainted,
    }
}

/// `Slot`: the slot stands before the first tag of `range`'s first unit, so the tag after it
/// shares a line with `range` and the one before it does not, or inside the empty item that is
/// that unit, a tag sharing a line with `range` and the last tag before the slot.
fn check_place(judge: &mut Judge, place: &Place, range: (u32, u32)) {
    let active = |unit: &Option<String>| shares(unit.as_deref().and_then(unit_lines), range);
    let placed = match &place.holder {
        Some(_) => active(&place.holder) && place.before == place.holder,
        None => active(&place.after) && (place.before.is_none() || !active(&place.before)),
    };
    if !placed {
        judge.fail(
            Rule::Slot,
            format!(
                "the slot stands after the tag {:?}, before {:?} and in {:?}, wants it before the \
                 first tag of the range {}-{}, or inside the empty item that is its first unit",
                place.before, place.after, place.holder, range.0, range.1
            ),
        );
    }
}

/// `View` and the step's `Premise`: with `presented` in force and one slot, both answers are one
/// string that parses as a [`PageView`] of the presentation's frame, whose `top` and `height` are
/// the scroll position less the slot's top and the viewport's height in baseline units, whose
/// `shows` names what [`check_shows`] wants at each row, and whose `grown` [`check_grown`] judges
/// against `reference`; with none in force both are `null`.
fn check_view(
    judge: &mut Judge,
    reading: &Reading,
    presented: Option<&Presentation>,
    premise: Option<ViewPremise>,
    reference: Option<&Reading>,
) {
    let slot = match reading.slots.as_slice() {
        [slot] => Some(slot.rect),
        _ => None,
    };
    if let Some(premise) = premise {
        let y = reading.scroll_y;
        let holds = slot.is_some_and(|rect| match premise {
            ViewPremise::Above => y < rect.top,
            ViewPremise::Inside => rect.top <= y && y <= rect.bottom,
            ViewPremise::Below => y > rect.bottom,
        });
        if !holds {
            judge.fail(
                Rule::Premise,
                format!(
                    "the viewport's top reads {y} against the slot {:?}, which is not `{}`",
                    slot.map(|rect| (rect.top, rect.bottom)),
                    premise.word()
                ),
            );
        }
    }
    let rule = Rule::View;
    let Some(views) = &reading.views else {
        judge.fail(rule, "the step read no answer of view()".to_string());
        return;
    };
    let [first, second] = views.as_slice() else {
        judge.fail(
            rule,
            format!("the step read {} answer(s) of view(), wants 2", views.len()),
        );
        return;
    };
    if first != second {
        judge.fail(
            rule,
            format!("view() answers {first:?} and then {second:?}, wants one answer twice"),
        );
    }
    let (Some(p), Some(rect)) = (presented, slot) else {
        if presented.is_none() && (first.is_some() || second.is_some()) {
            judge.fail(
                rule,
                format!("view() answers {first:?}, wants null, as no presentation is in force"),
            );
        }
        return;
    };
    let Some(answer) = first else {
        judge.fail(
            rule,
            "view() answers null, wants the view of the presentation in force".to_string(),
        );
        return;
    };
    check_keys(
        judge,
        rule,
        "view()",
        answer,
        &["frame", "top", "height", "shows", "grown"],
        None,
    );
    let view: PageView = match serde_json::from_str(answer) {
        Ok(view) => view,
        Err(e) => {
            judge.fail(
                rule,
                format!("view() answers {answer:?}, which is no page view: {e}"),
            );
            return;
        }
    };
    let frame = &p.frame;
    let named = ViewedFrame {
        version: frame.version,
        first: frame.first,
        last: frame.last,
    };
    if view.frame != named {
        judge.fail(
            rule,
            format!(
                "view() names the frame {:?}, wants the presentation's {named:?}",
                view.frame
            ),
        );
    }
    let base = reading.line();
    if base > 0.0 {
        let near = |a: f64, b: f64| (a - b).abs() <= TOLERANCE_PX / base;
        let top = (reading.scroll_y - rect.top) / base;
        let height = reading.inner_height / base;
        if !near(view.top, top) || !near(view.height, height) {
            judge.fail(
                rule,
                format!(
                    "view() reads the top {} and the height {}, wants {top} and {height}",
                    view.top, view.height
                ),
            );
        }
        check_shows(judge, reading, rect, frame.rows, &view.shows);
        if let Some(reference) = reference {
            check_grown(judge, reading, reference, rect, view.grown);
        }
    }
}

/// `rule`: `answer`, what `name` answered, is a JSON object whose keys are exactly `keys`, and
/// whose `frame`, when `keys` names one, is an object whose keys are exactly `version`, `first`
/// and `last`, and with `frame` given names it. Answers the object when it is one.
fn check_keys(
    judge: &mut Judge,
    rule: Rule,
    name: &str,
    answer: &str,
    keys: &[&str],
    frame: Option<ViewedFrame>,
) -> Option<serde_json::Map<String, Value>> {
    let sorted = |mut keys: Vec<String>| {
        keys.sort();
        keys
    };
    let want = |keys: &[&str]| sorted(keys.iter().map(|&key| key.to_owned()).collect());
    let object = match serde_json::from_str::<Value>(answer) {
        Ok(Value::Object(object)) => object,
        _ => {
            judge.fail(
                rule,
                format!("{name} answers {answer:?}, which is no JSON object"),
            );
            return None;
        }
    };
    let read = sorted(object.keys().cloned().collect());
    if read != want(keys) {
        judge.fail(
            rule,
            format!("{name} answers the keys {read:?}, wants exactly {keys:?}"),
        );
    }
    let frame_keys = ["version", "first", "last"];
    if !keys.contains(&"frame") {
        return Some(object);
    }
    match object.get("frame") {
        Some(Value::Object(read)) => {
            let read_keys = sorted(read.keys().cloned().collect());
            if read_keys != want(&frame_keys) {
                judge.fail(
                    rule,
                    format!(
                        "{name}'s frame holds the keys {read_keys:?}, wants exactly {frame_keys:?}"
                    ),
                );
            }
            let named = serde_json::from_value::<ViewedFrame>(Value::Object(read.clone())).ok();
            if let Some(frame) = frame.filter(|&frame| named != Some(frame)) {
                judge.fail(
                    rule,
                    format!("{name} names the frame {read:?}, wants the presentation's {frame:?}"),
                );
            }
        }
        other => judge.fail(
            rule,
            format!("{name}'s frame reads {other:?}, wants an object of {frame_keys:?}"),
        ),
    }
    Some(object)
}

/// `Hit` and the step's `Premise`: with `presented` in force, `hit()` answers at the step's point
/// what specs/edit-in-place-page.md#what-is-under-a-point says, the keys of each object exactly
/// those it names, and `null` with none in force or for a cell on a row of no line of
/// `presented`. A text answer's offset is the start of an empty page range, which stands for a
/// raw-markup block whose text the page does not count. A `left` or `right` point lies in the
/// root's margin, and a `gap` or `below` point between the boxes it names. Answers the top a text
/// answer reads.
fn check_hit(
    judge: &mut Judge,
    hit: &Hit,
    reading: &Reading,
    presented: Option<&Presentation>,
) -> Option<f64> {
    let rule = Rule::Hit;
    let Some(read) = &reading.hit else {
        judge.fail(rule, "the step read no answer of hit()".to_string());
        return None;
    };
    let (Some(x), Some(y)) = (read.x, read.y) else {
        judge.fail(
            Rule::Premise,
            "the step found no point to ask hit() about".to_string(),
        );
        return None;
    };
    let kind = match &hit.at {
        HitAt::Text { kind, .. } => Some(*kind),
        HitAt::Cell { .. } | HitAt::Indent { .. } => None,
    };
    if matches!(hit.at, HitAt::Indent { .. }) && read.indent.is_none_or(|indent| indent < 1.0) {
        judge.fail(
            Rule::Premise,
            format!(
                "the slot's left edge stands {:?} px right of the content column's, under a \
                 pixel, so the point ({x}, {y}) lies in no indent",
                read.indent
            ),
        );
    }
    let in_margin = match kind {
        Some(TextHit::Left) => Some(read.root_left > 1.0),
        Some(TextHit::Right) => Some(read.inner_width - read.root_right > 1.0),
        _ => None,
    };
    if in_margin == Some(false) {
        judge.fail(
            Rule::Premise,
            format!(
                "the root reads {}..{} in a viewport {} wide, so the point ({x}, {y}) lies in no \
                 margin of it",
                read.root_left, read.root_right, read.inner_width
            ),
        );
    }
    if matches!(kind, Some(TextHit::Gap | TextHit::Below))
        && !read
            .between
            .is_some_and(|[upper, lower]| upper < y && y < lower)
    {
        judge.fail(
            Rule::Premise,
            format!(
                "the point's height {y} lies outside the boxes' gap {:?}",
                read.between
            ),
        );
    }
    let at = format!("at ({x}, {y})");
    let lines = presented.map(|p| p.lines.as_slice());
    let want_null = match (&hit.at, lines) {
        (_, None) => true,
        (HitAt::Cell { row, .. } | HitAt::Indent { row, .. }, Some(lines)) => *row >= lines.len(),
        _ => false,
    };
    let (Some(p), Some(answer)) = (presented.filter(|_| !want_null), &read.answer) else {
        if want_null != read.answer.is_none() {
            judge.fail(
                rule,
                format!(
                    "hit() answers {:?} {at}, wants {}",
                    read.answer,
                    if want_null {
                        "null"
                    } else {
                        "the point's answer"
                    }
                ),
            );
        }
        return None;
    };
    let frame = ViewedFrame {
        version: p.frame.version,
        first: p.frame.first,
        last: p.frame.last,
    };
    let (member, keys): (&str, &[&str]) = match &hit.at {
        HitAt::Cell { .. } | HitAt::Indent { .. } => ("cell", &["row", "col"]),
        HitAt::Text { .. } => ("text", &["first", "last", "offset", "top", "link"]),
    };
    let object = check_keys(
        judge,
        rule,
        "hit()",
        answer,
        &["frame", member],
        Some(frame),
    )?;
    let inner = object.get(member)?.to_string();
    let inner = check_keys(
        judge,
        rule,
        &format!("hit()'s {member}"),
        &inner,
        keys,
        None,
    )?;
    let number = |key: &str| inner.get(key).and_then(Value::as_f64);
    match &hit.at {
        HitAt::Cell { row, col, .. } => {
            let runs = &p.lines[*row];
            let col = runs
                .last()
                .map_or(*col, |tail| (*col).min(tail.col + tail.cells - 1));
            let read = (number("row"), number("col"));
            if read != (Some(*row as f64), Some(col as f64)) {
                judge.fail(
                    rule,
                    format!("hit() answers the cell {read:?} {at}, wants ({row}, {col})"),
                );
            }
            None
        }
        HitAt::Indent { row, .. } => {
            let read = (number("row"), number("col"));
            if read != (Some(*row as f64), Some(0.0)) {
                judge.fail(
                    rule,
                    format!(
                        "hit() answers the cell {read:?} {at}, in the row's indent, wants its \
                         first cell, ({row}, 0)"
                    ),
                );
            }
            None
        }
        HitAt::Text { kind, page, .. } => {
            let unit = (number("first"), number("last"));
            if unit != (Some(f64::from(page.first)), Some(f64::from(page.last))) {
                judge.fail(
                    rule,
                    format!(
                        "hit() answers the unit {unit:?} {at}, wants {}-{}",
                        page.first, page.last
                    ),
                );
            }
            let offset = number("offset").unwrap_or(f64::NAN);
            let (start, end) = (f64::from(page.start), f64::from(page.end));
            let (holds, wants) = match kind {
                TextHit::At if page.start == page.end => (offset == start, "at the start of"),
                TextHit::At | TextHit::Link => (start < offset && offset < end, "inside"),
                TextHit::Left | TextHit::Gap | TextHit::Footnote => {
                    (offset == start, "at the start of")
                }
                TextHit::Right | TextHit::Below => (offset == end, "at the end of"),
            };
            if !holds {
                let why = if page.start == page.end {
                    ", since the page counts no text of a raw-markup block before core's question \
                     leaves it out (specs/raw-markup-text.md#what-the-page-counts)"
                } else {
                    ""
                };
                judge.fail(
                    rule,
                    format!(
                        "hit() answers the offset {offset} {at}, wants one {wants} the needle's \
                         {start}..{end}{why}"
                    ),
                );
            }
            let link = inner.get("link").and_then(Value::as_bool);
            let want_link = match kind {
                TextHit::At | TextHit::Footnote => Some(false),
                TextHit::Link => Some(true),
                _ => None,
            };
            if want_link.is_some() && link != want_link {
                judge.fail(
                    rule,
                    format!("hit() answers the link {link:?} {at}, wants {want_link:?}"),
                );
            }
            let name = format!("{}-{}", page.first, page.last);
            let least = reading
                .units
                .iter()
                .filter(|tag| tag.unit == name && tag.displayed)
                .filter_map(|tag| tag.rect)
                .map(|rect| rect.top + reading.origin.top)
                .reduce(f64::min);
            let top = number("top");
            match (top, least) {
                (Some(top), Some(least)) if (top - least).abs() <= TOLERANCE_PX => Some(top),
                _ => {
                    judge.fail(
                        rule,
                        format!(
                            "hit() answers the top {top:?} {at}, wants the least top of the \
                             unit's displayed tags in the viewport, {least:?}"
                        ),
                    );
                    top
                }
            }
        }
    }
}

/// `View`: `shows` names, for each of the `3n` rows from a viewport above the viewport to one
/// below, `n` the viewport's whole baseline units and at least 1, what the page draws at the
/// row's middle: `null` above the document's top or at or below its end, and otherwise the box
/// whose top is least among the slot's and each displayed unit's whose bottom lies below it, or
/// with none the box whose top is greatest. A unit's box is the union of its tags' rects and is
/// named by its first line; the slot is named by the range row it draws there, its first above
/// it and its last below it. A row whose middle lies within [`TOLERANCE_PX`] of an edge it is
/// decided by is skipped.
fn check_shows(
    judge: &mut Judge,
    reading: &Reading,
    slot: Rect,
    rows: u32,
    shows: &[Option<Shown>],
) {
    let base = reading.line();
    let n = ((reading.inner_height / base).floor() as usize).max(1);
    if shows.len() != 3 * n {
        judge.fail(
            Rule::View,
            format!(
                "view()'s shows holds {} rows, wants 3 × {n}, a viewport's whole rows above it, \
                 its own and as many below",
                shows.len()
            ),
        );
        return;
    }
    let end = reading.scroll_max + reading.inner_height;
    let mut boxes: Vec<(f64, f64, Option<u32>)> = vec![(slot.top, slot.bottom, None)];
    for tag in &reading.units {
        let (Some(rect), Some((first, _))) = (tag.rect, tag.lines()) else {
            continue;
        };
        match boxes.iter_mut().find(|(.., line)| *line == Some(first)) {
            Some(unit) => {
                unit.0 = unit.0.min(rect.top);
                unit.1 = unit.1.max(rect.bottom);
            }
            None => boxes.push((rect.top, rect.bottom, Some(first))),
        }
    }
    let rows_edges = (0..=rows).map(|k| slot.top + f64::from(k) * base);
    let edges: Vec<f64> = [0.0, end]
        .into_iter()
        .chain(boxes.iter().flat_map(|&(top, bottom, _)| [top, bottom]))
        .chain(rows_edges)
        .collect();
    for (index, read) in shows.iter().enumerate() {
        let at = reading.scroll_y + (index as f64 - n as f64 + 0.5) * base;
        if edges.iter().any(|&edge| (at - edge).abs() <= TOLERANCE_PX) {
            continue;
        }
        let want = if at < 0.0 || at >= end {
            None
        } else {
            let best = boxes
                .iter()
                .filter(|&&(_, bottom, _)| bottom > at)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .or_else(|| boxes.iter().reduce(|a, b| if b.0 > a.0 { b } else { a }));
            best.map(|&(_, _, line)| match line {
                Some(line) => Shown::Line(line),
                None if at < slot.top => Shown::Row(0),
                None if at >= slot.bottom => Shown::Row(rows.saturating_sub(1)),
                None => Shown::Row(((at - slot.top) / base).floor() as u32),
            })
        };
        if *read != want {
            judge.fail(
                Rule::View,
                format!(
                    "view()'s shows reads {read:?} at row {index}, the height {at}, wants {want:?}"
                ),
            );
        }
    }
}

/// `View`: `grown` in baseline units is how far the first unit displayed at or below the slot's
/// bottom moved since `reference`, the latest reading with no slot, judged when that unit was
/// displayed there too.
fn check_grown(judge: &mut Judge, reading: &Reading, reference: &Reading, slot: Rect, grown: f64) {
    let below = reading
        .units
        .iter()
        .zip(&reference.units)
        .find_map(|(tag, was)| match (tag.rect, was.rect) {
            (Some(now), Some(then))
                if tag.unit == was.unit && now.top >= slot.bottom - TOLERANCE_PX =>
            {
                Some((tag, now.top, then.top))
            }
            _ => None,
        });
    let Some((tag, now, then)) = below else {
        return;
    };
    let base = reading.line();
    if !eq(grown * base, now - then) {
        judge.fail(
            Rule::View,
            format!(
                "view() reads the grown {grown}, and {} below the slot stands at {now}, from \
                 {then} with no slot, wants {} cells",
                tag.name(),
                (now - then) / base
            ),
        );
    }
}

/// Where a present step of `p` scrolls from `s0` by its frame's scroll commands, against
/// `before`, the presentation the page drew before, or counts of `0` when `p`'s `seq` is below
/// its, as a restarted Neovim's, with `slot` the slot after the step, and whether it aligned the
/// cursor's row. Nothing runs without `before` or with a `seq` not above those counts'; an
/// alignment that rose scrolls the cursor's row to the top, middle or bottom first, and then the
/// cells since it, and otherwise the cells since those counts, each step clamped to the page.
fn commanded(
    p: &Presentation,
    before: Option<&Presentation>,
    s0: f64,
    slot: Option<Rect>,
    reading: &Reading,
) -> (f64, bool) {
    let (now, Some(drawn)) = (&p.frame.scroll, before.map(|b| &b.frame.scroll)) else {
        return (s0, false);
    };
    let restarted = PageScroll::default();
    let was = if now.seq < drawn.seq {
        &restarted
    } else {
        drawn
    };
    if now.seq <= was.seq {
        return (s0, false);
    }
    // Math.round's half rounds up, where f64::round's rounds away from zero.
    let round = |v: f64| (v + 0.5).floor();
    let clamp = |v: f64| v.min(reading.scroll_max).max(0.0);
    let base = reading.line();
    let realigned = now.align > was.align;
    let mut from = s0;
    let mut aligned = false;
    if let (true, Some(cursor), Some(rect), Some(to)) = (realigned, &p.cursor, slot, now.to) {
        let row = rect.top + (f64::from(p.frame.anchor) + cursor.row as f64) * base;
        let placed = match to {
            RowAt::Top => row.floor(),
            RowAt::Middle => round(row + base / 2.0 - reading.inner_height / 2.0),
            RowAt::Bottom => (row + base - reading.inner_height).ceil(),
        };
        from = clamp(placed);
        aligned = true;
    }
    let cells = if realigned {
        now.cells
    } else {
        now.cells - was.cells
    };
    (clamp(round(from + cells as f64 * base)), aligned)
}

/// `PageRules` and the step's `Premise`: what keeps its box across the step, the scroll position
/// after it, a whole `scrollY`, and every scroll call a whole-pixel `scrollTo`. A present step
/// whose click count rose over that of `before`, the presentation the page drew before, or fell
/// below it to a count above `0`, as a restarted Neovim's, first scrolls so the slot's top stands
/// at `click_top`, the latest text hit's top, in the viewport.
/// A landing `turn` instead first scrolls back to the position it carries, or holds with none, or
/// scrolls the cursor's row to the row it holds below the viewport's top, clamped to the page,
/// which [`Turn::Land`] does only while that row is not wholly in view from `s0`.
/// It then runs its frame's scroll commands against `before`, as [`commanded`] gives, and with a
/// cursor then follows it only when it acted, its `act` differing from `before`'s or with none,
/// or landed, and no alignment ran; otherwise it holds. A landing follows the cursor's row alone,
/// as [`alone`] gives. A search line's frame follows no cursor, and stands as [`search_at`]
/// gives from there, back at `searched_from` with no search row. A whole step's scroll and boxes
/// are [`check_whole`]'s. It answers the position the step's landing, click and commands leave,
/// clamped to the page.
fn check_page(
    judge: &mut Judge,
    op: &Op,
    left: Option<(u32, u32)>,
    previous: &Reading,
    reading: &Reading,
    tags_kept: bool,
    (before, click_top, turn, searched_from, acted): (
        Option<&Presentation>,
        Option<f64>,
        Turn,
        Option<f64>,
        bool,
    ),
) -> f64 {
    let rule = Rule::PageRules;
    let s0 = previous.scroll_y;
    let slot = match reading.slots.as_slice() {
        [slot] => Some(slot.rect),
        _ => None,
    };
    let base = reading.line();
    // Math.round's half rounds up, where f64::round's rounds away from zero.
    let round = |v: f64| (v + 0.5).floor();
    let clamp = |v: f64| v.min(reading.scroll_max).max(0.0);
    let landing = matches!(turn, Turn::Back(_) | Turn::Hold(_) | Turn::Land(_));
    let (from, aligned) = match op {
        Op::Present { presentation, .. } => {
            let clicked = before.is_some_and(|was| {
                let (now, drawn) = (presentation.frame.click.seq, was.frame.click.seq);
                now > drawn || (now < drawn && now > 0)
            });
            let anchor = f64::from(presentation.frame.anchor);
            let start = match (turn, &presentation.cursor, slot, clicked, click_top) {
                (Turn::Back(turned), ..) => turned.unwrap_or(s0),
                (Turn::Hold(row) | Turn::Land(row), Some(cursor), Some(rect), ..) => {
                    let top = rect.top + (anchor + cursor.row as f64) * base;
                    let placed = clamp(round(top - f64::from(row) * base));
                    let held = clamp(s0);
                    let shows = held <= top && top + base <= held + reading.inner_height;
                    if matches!(turn, Turn::Land(_)) && shows {
                        s0
                    } else {
                        placed
                    }
                }
                (_, _, Some(rect), true, Some(top)) => clamp(round(rect.top - top)),
                _ => s0,
            };
            commanded(presentation, before, start, slot, reading)
        }
        _ => (s0, false),
    };

    let kept_above: Option<u32> = match op {
        // `check_whole` judges a whole step's boxes and scroll.
        _ if turn == Turn::Whole => None,
        Op::Activate { first, .. } => Some(left.map_or(*first, |(was, _)| was.min(*first))),
        Op::Present { presentation, .. } => {
            let first = presentation.frame.first;
            Some(left.map_or(first, |(was, _)| was.min(first)))
        }
        Op::Swap
        | Op::Scroll(_)
        | Op::ScrollSlot(_)
        | Op::View(_)
        | Op::Hit(_)
        | Op::Read { .. }
        | Op::Restyle
        | Op::Lapse => Some(u32::MAX),
        // A `details` opened moves only what stands below its unit's first line.
        Op::Open((first, _)) => Some(*first),
        // `Painting` judges a paint step's boxes.
        Op::Deactivate | Op::Cut(_) | Op::FailFace | Op::Paint(_) => None,
    };
    if let (Some(upper), true) = (kept_above, tags_kept) {
        for (tag, was) in reading.units.iter().zip(&previous.units) {
            let above = tag.lines().is_some_and(|(_, last)| last < upper);
            if above && !same_rect(tag.rect, was.rect) {
                let detail = format!(
                    "{} reads the box {:?}, wants its box before the step, {:?}",
                    tag.name(),
                    tag.rect,
                    was.rect
                );
                judge.fail(rule, detail);
            }
        }
    }

    let height = reading.inner_height;
    // The row a taller slot shows: the cursor's for a present step, the first for activate.
    let shown = match op {
        Op::Activate { premise, .. } => Some((*premise, (0.0, base))),
        Op::Present {
            presentation,
            premise,
            ..
        } => {
            let row = presentation.cursor.as_ref().map(|cursor| {
                let top = f64::from(presentation.frame.anchor) + cursor.row as f64;
                (top * base, (top + 1.0) * base)
            });
            Some((*premise, row.unwrap_or((0.0, base))))
        }
        _ => None,
    };
    let held = from.min(reading.scroll_max).max(0.0);
    let want = match (op, shown, slot) {
        (Op::Present { .. }, _, _) if turn == Turn::Whole => None,
        (_, Some((premise, row)), Some(rect)) => {
            let (want, lo, hi) = target(from, rect.top, rect.bottom, height, row);
            if let Some(premise) = premise.filter(|p| !p.is_search()) {
                check_premise(judge, premise, s0, height, rect, row, (lo, hi));
            }
            if premise == Some(Premise::Moved) {
                let at = rect.top - s0;
                if click_top.is_none_or(|top| (at - top).abs() <= 1.0) {
                    judge.fail(
                        Rule::Premise,
                        format!(
                            "the slot's top stands at {at} in the viewport before the step, and \
                             the click's top reads {click_top:?}, which is not `moved`"
                        ),
                    );
                }
            }
            let still = matches!(
                op,
                Op::Present { presentation, .. }
                    if presentation.cursor.is_none() || !(acted || landing) || aligned
            );
            Some(if still {
                held
            } else if landing {
                clamp(alone(from, rect.top, height, row))
            } else {
                clamp(want)
            })
        }
        (Op::Present { .. }, _, None) => Some(held),
        (
            Op::Swap
            | Op::View(_)
            | Op::Hit(_)
            | Op::Paint(_)
            | Op::Read { .. }
            | Op::Restyle
            | Op::Lapse,
            _,
            _,
        ) => Some(s0),
        (Op::Deactivate, _, _) => Some(held),
        _ => None,
    };
    let searching = match (op, slot) {
        (Op::Present { presentation, .. }, Some(rect)) if presentation.frame.search => {
            Some((presentation, rect))
        }
        _ => None,
    };
    let want = match searching {
        Some((presentation, rect)) => Some(match presentation.frame.search_row {
            None => searched_from.unwrap_or(held),
            Some(row) => search_at(presentation, row, rect.top, from, reading).want,
        }),
        None => want,
    };
    if let Op::Present {
        presentation,
        premise: Some(premise),
        ..
    } = op
    {
        if premise.is_search() {
            check_search_premise(judge, *premise, presentation, slot, s0, from, reading);
        }
    }
    if let Some(want) = want {
        if !eq(reading.scroll_y, want) {
            judge.fail(
                rule,
                format!(
                    "scrollY reads {}, wants {want}, from {s0}, {from} after the scroll commands{}",
                    reading.scroll_y,
                    match turn {
                        _ if searching.is_some() => " of a search line's frame",
                        Turn::Back(_) => " of the landing back",
                        Turn::Hold(_) => " of the landing that holds the cursor's row",
                        Turn::Land(_) => " of the landing that holds while the cursor's row shows",
                        _ => "",
                    }
                ),
            );
        }
    }
    if !whole(reading.scroll_y) {
        judge.fail(
            rule,
            format!("scrollY reads {}, wants a whole number", reading.scroll_y),
        );
    }

    if matches!(
        op,
        Op::Scroll(_)
            | Op::ScrollSlot(_)
            | Op::View(_)
            | Op::Hit(_)
            | Op::Paint(_)
            | Op::Read { .. }
            | Op::Open(_)
            | Op::Restyle
            | Op::Lapse
    ) {
        if !reading.calls.is_empty() {
            let names: Vec<&str> = reading.calls.iter().map(|c| c.name.as_str()).collect();
            judge.fail(
                rule,
                format!(
                    "the page logic made the scroll call(s) {names:?} on a scroll, a view, a hit, \
                     a paint, a read, an open or a restyle, wants none"
                ),
            );
        }
        return held;
    }
    check_calls(judge, reading);
    held
}

/// Where a search line's frame stands, judged from one starting position.
struct SearchPlace {
    /// Whether the search row is wholly in view at the starting position.
    shows: bool,
    /// Whether a row of the range that the window lacks is in view at the starting position.
    lacks: bool,
    /// Neovim's placement before the clamp: the window's first row at the viewport's top.
    raw: f64,
    /// Whether the search row is wholly in view at Neovim's placement, clamped.
    shows_placed: bool,
    /// How far the clamped placement lies from the starting position, clamped.
    off: f64,
    /// Where the page stands after the frame.
    want: f64,
}

/// Where the page stands after `p`, a search line's frame whose search row is `row`, with its
/// slot's top at `top`, from `from`, clamped: there while the row is wholly in view and no row the
/// window lacks is, else at Neovim's placement while the row is wholly in view there, else by
/// the least whole scroll from it that shows the row (specs/edit-in-place-page.md#page-rules).
fn search_at(p: &Presentation, row: u32, top: f64, from: f64, reading: &Reading) -> SearchPlace {
    let base = reading.line();
    let height = reading.inner_height;
    // Math.round's half rounds up, where f64::round's rounds away from zero.
    let round = |v: f64| (v + 0.5).floor();
    let clamp = |v: f64| v.min(reading.scroll_max).max(0.0);
    let anchor = f64::from(p.frame.anchor);
    let at = (anchor + f64::from(row)) * base;
    let shows_at = |y: f64| y <= top + at && top + at + base <= y + height;
    let t = clamp(from);
    let lacked = |a: f64, b: f64| a < b && a < t + height && b > t;
    let held = anchor + p.lines.len() as f64;
    let lacks = lacked(top, top + anchor * base)
        || lacked(top + held * base, top + f64::from(p.frame.rows) * base);
    let raw = round(top + anchor * base);
    let placement = clamp(raw);
    let shows = shows_at(t);
    let shows_placed = shows_at(placement);
    let want = if shows && !lacks {
        t
    } else if shows_placed {
        placement
    } else {
        clamp(alone(placement, top, height, (at, at + base)))
    };
    SearchPlace {
        shows,
        lacks,
        raw,
        shows_placed,
        off: (placement - t).abs(),
        want,
    }
}

/// `Premise` of a search line's frame, judged from `from`, the position after its landing and
/// commands, or of a landing with a row, judged from `s0`, as [`Premise`] gives each.
fn check_search_premise(
    judge: &mut Judge,
    premise: Premise,
    p: &Presentation,
    slot: Option<Rect>,
    s0: f64,
    from: f64,
    reading: &Reading,
) {
    let Some(rect) = slot else {
        judge.fail(
            Rule::Premise,
            format!("no one slot stands to judge `{}` against", premise.word()),
        );
        return;
    };
    let base = reading.line();
    let height = reading.inner_height;
    let clamp = |v: f64| v.min(reading.scroll_max).max(0.0);
    let round = |v: f64| (v + 0.5).floor();
    let (holds, detail) = match (p.frame.search_row, p.frame.land.row) {
        (Some(row), _) => {
            let at = search_at(p, row, rect.top, from, reading);
            let shifted = !at.shows || at.lacks;
            let holds = match premise {
                Premise::Stays => at.shows && !at.lacks && at.off > 1.0,
                Premise::Moves => !at.shows,
                Premise::Lacks => at.shows && at.lacks,
                Premise::Overscan => shifted && !at.shows_placed,
                Premise::Start => shifted && at.raw < 0.0,
                Premise::End => shifted && at.raw > reading.scroll_max,
                _ => true,
            };
            let whole = if at.shows_placed {
                "wholly"
            } else {
                "not wholly"
            };
            let detail = format!(
                "the search row {row} {} wholly in view from {}, a row the window lacks {} in \
                 view, and Neovim's placement reads {} before the clamp, {} px from there, the \
                 row {} in view at it",
                if at.shows { "is" } else { "is not" },
                clamp(from),
                if at.lacks { "is" } else { "is not" },
                at.raw,
                at.off,
                whole,
            );
            (holds, detail)
        }
        (None, Some(hold)) => {
            let Some(cursor) = &p.cursor else {
                judge.fail(
                    Rule::Premise,
                    format!(
                        "the landing has no cursor to judge `{}` against",
                        premise.word()
                    ),
                );
                return;
            };
            let t = clamp(s0);
            let top = rect.top + (f64::from(p.frame.anchor) + cursor.row as f64) * base;
            let shows = t <= top && top + base <= t + height;
            let placed = clamp(round(top - f64::from(hold) * base));
            let holds = match premise {
                Premise::Stays => shows && (placed - t).abs() > 1.0,
                Premise::Moves => !shows,
                _ => true,
            };
            let detail = format!(
                "the landing's cursor's row {}..{} {} wholly in view from {t}, and its row \
                 would put the page at {placed}",
                top,
                top + base,
                if shows { "is" } else { "is not" },
            );
            (holds, detail)
        }
        (None, None) => (true, String::new()),
    };
    if !holds {
        judge.fail(
            Rule::Premise,
            format!("{detail}, which is not `{}`", premise.word()),
        );
    }
}

/// `PageRules`: every scroll call of `reading` is a whole-pixel `window.scrollTo`.
fn check_calls(judge: &mut Judge, reading: &Reading) {
    for call in &reading.calls {
        let whole_args =
            call.args.len() == 2 && call.args.iter().all(|a| a.as_f64().is_some_and(whole));
        if call.name != "scrollTo" || !whole_args {
            judge.fail(
                Rule::PageRules,
                format!(
                    "a scroll call reads {}({}), wants window.scrollTo with two whole numbers",
                    call.name,
                    call.args
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
    }
}
