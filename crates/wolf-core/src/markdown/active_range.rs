//! The page logic of an edit pane that edits in place, [`ACTIVE_RANGE_SCRIPT`]: it hides the
//! active range's units behind a slot and draws a presented frame's rows in it, as
//! specs/edit-in-place-page.md#active-range specifies.
//!
//! The logic is written here once. Each front-end evaluates this source in its page, as it
//! evaluates its own page functions, and holds no copy of it; [`super::active_range_metrics`]
//! judges what it does in a real page.

/// Expands to [`OVERSCAN_ROWS`]'s value, which [`ACTIVE_RANGE_SCRIPT`] writes into its source.
macro_rules! overscan_rows {
    () => {
        4
    };
}

/// The rows a pane's grid holds beyond those that cover the page's viewport, which `metrics()`
/// adds to the rows it answers.
pub const OVERSCAN_ROWS: u32 = overscan_rows!();

/// The script that installs the active range's page logic: it defines `window.__wolfInPlace`,
/// unless the page defines it already, and touches no node of the document and measures nothing.
///
/// `window.__wolfInPlace` has these functions, whose behaviour
/// specs/edit-in-place-page.md#active-range specifies:
///
/// - `activate(first, last, height)` makes a range of source lines active behind an empty slot.
/// - `deactivate()` releases the active range.
/// - `swap(html)` replaces the body's children with those of `html` parsed as a body, and answers
///   whether it did.
/// - `reapply(y)` applies the active range to a body a front-end swapped in.
/// - `present(presentation, y)` makes a presentation's range active and draws its rows, for a
///   presentation [`super::presentation::build`] answers, or draws the window whole over the
///   viewport while its frame says so, and runs its frame's scroll commands.
/// - `metrics()` answers the page's cell and the grid that fits the page.
/// - `slot()` answers the slot's box in the document's coordinates.
/// - `cell(row, col)` answers the box of a cell of the presented grid in the viewport's
///   coordinates.
/// - `view()` answers where the page is scrolled against the presented slot, and what it shows at
///   each row around the viewport, as one string.
/// - `hit(x, y)` answers what the page draws at a point in the viewport's coordinates, as one
///   string.
/// - `paint(s)` paints the ranges of a string [`super::projection::paint_string`] writes on the
///   rendered text, with the CSS Custom Highlight API.
///
/// A range made active hides its units, and the bullet of each list item and the label of each
/// footnote definition whose first unit it holds, as specs/edit-in-place-page.md#hidden-units
/// specifies.
///
/// It is a whole script and also valid as statements inside an async function body, so a test
/// may run it in one script before another, as the DOM tests run it before `MEASURE_SCRIPT`.
pub const ACTIVE_RANGE_SCRIPT: &str = concat!(
    r##"(() => {
  if (window.__wolfInPlace) {
    return;
  }
  const OVERSCAN_ROWS = "##,
    overscan_rows!(),
    r##";
  // A tag counts only with the key the body's first node declares, which a document cannot know.
  // See specs/markdown-stylesheet.md#the-key
  const keyOf = () => {
    const first = document.body.firstChild;
    return first && first.nodeType === Node.ELEMENT_NODE ? first.getAttribute('data-wolf-key') : null;
  };
  const NAMED = /^(\d+)-(\d+) (\S+)$/;
  const OPENING = /^wolf-unit (.+)$/;
  const LABEL = 'div.footnote-definition > sup.footnote-definition-label';
  const nameOf = (value, key) => {
    const m = value === null ? null : NAMED.exec(value);
    if (!m || m[3] !== key) {
      return null;
    }
    return { unit: m[1] + '-' + m[2], lines: [Number(m[1]), Number(m[2])] };
  };
  const tagOf = (node, key) => {
    if (node.nodeType === Node.COMMENT_NODE) {
      const m = OPENING.exec(node.data);
      const name = m && nameOf(m[1], key);
      return name ? { kind: 'raw', node, ...name } : null;
    }
    if (node.nodeType !== Node.ELEMENT_NODE || !node.hasAttribute('data-wolf-unit')) {
      return null;
    }
    const name = nameOf(node.getAttribute('data-wolf-unit'), key);
    if (!name) {
      return null;
    }
    const kind = node.tagName === 'SPAN' ? 'run' : node.tagName === 'LI' ? 'item' : 'element';
    return { kind, node, ...name };
  };
  const walk = (root, visit) => {
    const key = keyOf();
    const walker = document.createTreeWalker(
      root,
      NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT,
    );
    for (let node = walker.currentNode; node; node = walker.nextNode()) {
      const tag = tagOf(node, key);
      if (tag && visit(tag) === false) {
        return;
      }
    }
  };
  const docTop = () => document.documentElement.getBoundingClientRect();
  // A top is read against the root's box, which has no vertical margin, and a left edge adds
  // `scrollX` to the client rect's, since a capped page's root has auto side margins.
  const docBox = (el) => {
    const r = el.getBoundingClientRect();
    const top = docTop().top;
    return {
      top: r.top - top,
      bottom: r.bottom - top,
      left: r.left + window.scrollX,
      right: r.right + window.scrollX,
    };
  };

  let range = null;
  let applied = { slot: null, styled: [], holders: [] };
  let presented = null;
  const undrawn = () => ({
    container: null,
    face: null,
    cell: null,
    rows: [],
    cursor: null,
    cursorKey: null,
    place: '',
  });
  let drawn = undrawn();
  // The kept paint string, parsed; the body version the page shows; what the registry holds.
  // See specs/edit-in-place-page.md#painting
  let paints = null;
  let shown = null;
  let painted = { names: [], key: null };
  // While the page draws the window whole: the scroll position before it first did, and the
  // second slot it draws in. See specs/edit-in-place-page.md#page-rules
  let whole = null;

  const restyle = (el, property, value) => {
    applied.styled.push({ el, style: el.getAttribute('style') });
    el.style.setProperty(property, value, 'important');
  };
  const holdsOther = (node, unit) => {
    let other = false;
    walk(node, (tag) => {
      other = tag.unit !== unit;
      return !other;
    });
    return other;
  };
  // Markup left open can move the end tag off the start's level, so the holder stops before the
  // first node holding another unit's tag. See specs/edit-in-place-page.md#hidden-units
  const hold = (start, unit, isEnd, holderTag) => {
    let end = start.nextSibling;
    while (end && !isEnd(end) && !holdsOther(end, unit)) {
      end = end.nextSibling;
    }
    if (start.nextSibling === end) {
      return;
    }
    const holder = document.createElement(holderTag);
    holder.style.setProperty('display', 'none', 'important');
    for (let node = start.nextSibling; node && node !== end; ) {
      const next = node.nextSibling;
      holder.appendChild(node);
      node = next;
    }
    start.parentNode.insertBefore(holder, end);
    applied.holders.push(holder);
  };
  // Whether a node ends the rendered form of a run's or a raw-markup block's tag.
  const formEnd = (tag, key) =>
    tag.kind === 'run'
      ? (node) =>
          node.nodeType === Node.ELEMENT_NODE &&
          node.getAttribute('data-wolf-unit-end') === tag.unit + ' ' + key
      : (node) => node.nodeType === Node.COMMENT_NODE && node.data === '/wolf-unit ' + tag.unit + ' ' + key;
  // The range of a tag's rendered form: a run's or a raw-markup block's nodes up to its end, as
  // `hold` takes them, else the element's contents.
  const formOf = (tag, key) => {
    const form = document.createRange();
    if (tag.kind !== 'run' && tag.kind !== 'raw') {
      form.selectNodeContents(tag.node);
      return form;
    }
    form.setStartAfter(tag.node);
    const isEnd = formEnd(tag, key);
    let end = tag.node.nextSibling;
    while (end && !isEnd(end) && !holdsOther(end, tag.unit)) {
      end = end.nextSibling;
    }
    if (end) {
      form.setEndBefore(end);
    } else {
      form.setEnd(tag.node.parentNode, tag.node.parentNode.childNodes.length);
    }
    return form;
  };
  // The client box a tag lays out, as `{top, bottom}`, or null for none.
  // See specs/edit-in-place-page.md#the-view
  const tagBox = (tag, key) => {
    if (tag.kind === 'run' || tag.kind === 'raw') {
      const rects = Array.from(formOf(tag, key).getClientRects()).filter((r) => r.width > 0 || r.height > 0);
      if (rects.length === 0) {
        return null;
      }
      return {
        top: Math.min(...rects.map((r) => r.top)),
        bottom: Math.max(...rects.map((r) => r.bottom)),
      };
    }
    const shown =
      tag.kind === 'item'
        ? getComputedStyle(tag.node).listStyleType !== 'none'
        : tag.node.getClientRects().length > 0;
    return shown ? tag.node.getBoundingClientRect() : null;
  };
  // Whether a tag lies outside the active range, so the page shows its rendered form.
  const outside = (tag) => range === null || tag.lines[0] > range.last || tag.lines[1] < range.first;
  // Each unit outside the range that lays out a box, as `{top, bottom, line}`, `line` its first.
  // See specs/edit-in-place-page.md#the-view
  const unitBoxes = () => {
    const key = keyOf();
    const origin = docTop().top;
    const units = new Map();
    walk(document.body, (tag) => {
      if (!outside(tag)) {
        return;
      }
      const box = tagBox(tag, key);
      if (box === null) {
        return;
      }
      const was = units.get(tag.unit);
      units.set(tag.unit, {
        top: Math.min(box.top - origin, was ? was.top : Infinity),
        bottom: Math.max(box.bottom - origin, was ? was.bottom : -Infinity),
        line: tag.lines[0],
      });
    });
    return Array.from(units.values());
  };
  const release = () => {
    if (applied.slot && applied.slot.isConnected) {
      applied.slot.remove();
    }
    for (const holder of applied.holders) {
      if (holder.isConnected) {
        while (holder.firstChild) {
          holder.parentNode.insertBefore(holder.firstChild, holder);
        }
        holder.remove();
      }
    }
    for (const { el, style } of applied.styled.reverse()) {
      if (!el.isConnected) {
        continue;
      }
      if (style === null) {
        el.removeAttribute('style');
      } else {
        el.setAttribute('style', style);
      }
    }
    applied = { slot: null, styled: [], holders: [] };
  };
  const apply = () => {
    const key = keyOf();
    const shares = (tag) => tag.lines[0] <= range.last && tag.lines[1] >= range.first;
    const active = [];
    walk(document.body, (tag) => {
      if (shares(tag)) {
        active.push(tag);
      }
    });
    if (active.length === 0) {
      return;
    }
    const bodyBottom = docBox(document.body).bottom;
    const markers = [];
    for (const li of document.body.querySelectorAll('li')) {
      let first = null;
      walk(li, (tag) => {
        first = tag;
        return false;
      });
      if (first && shares(first)) {
        markers.push(li);
      }
    }
    const labels = [];
    for (const label of document.body.querySelectorAll(LABEL)) {
      let first = null;
      walk(label.parentNode, (tag) => {
        first = tag;
        return false;
      });
      if (first && shares(first)) {
        labels.push(label);
      }
    }
    const slot = document.createElement('div');
    slot.className = 'wolf-slot';
    for (const [property, value] of [
      ['height', range.height + 'px'],
      ['padding', '0'],
      ['border', '0'],
      ['margin', '0'],
      ['position', 'relative'],
    ]) {
      slot.style.setProperty(property, value);
    }
    const head = active[0];
    if (head.kind === 'item') {
      head.node.appendChild(slot);
    } else {
      head.node.parentNode.insertBefore(slot, head.node);
    }
    applied.slot = slot;
    for (const tag of active) {
      if (tag.kind === 'element') {
        restyle(tag.node, 'display', 'none');
      } else if (tag.kind === 'run') {
        hold(tag.node, tag.unit, formEnd(tag, key), 'span');
      } else if (tag.kind === 'raw') {
        hold(tag.node, tag.unit, formEnd(tag, key), 'div');
      }
    }
    for (const li of markers) {
      restyle(li, 'list-style-type', 'none');
    }
    for (const label of labels) {
      restyle(label, 'display', 'none');
    }
    const body = document.body;
    const style = getComputedStyle(body);
    const outer = docBox(body);
    const left = outer.left + parseFloat(style.paddingLeft) + parseFloat(style.borderLeftWidth);
    const right = outer.right - parseFloat(style.paddingRight) - parseFloat(style.borderRightWidth);
    const box = docBox(slot);
    slot.style.setProperty('margin-left', left - box.left + 'px');
    slot.style.setProperty('margin-right', box.right - right + 'px');
    // A hidden form lays out no box, so its height is read as the change the slot made to the body.
    range.rendered = range.height - (docBox(document.body).bottom - bodyBottom);
    if (presented !== null && drawn.container !== null) {
      slot.appendChild(drawn.container);
    }
  };
  const dropWhole = () => {
    if (whole !== null && whole.slot !== null) {
      whole.slot.remove();
    }
    whole = null;
  };
  const dropRows = () => {
    if (drawn.container !== null) {
      drawn.container.remove();
    }
    drawn = undrawn();
    presented = null;
    dropWhole();
  };
  // Places the second slot, fixed over the viewport, in the range's slot, so no node joins the
  // body's children. See specs/edit-in-place-page.md#page-rules
  const placeWhole = () => {
    if (whole.slot === null || !whole.slot.isConnected) {
      const slot = document.createElement('div');
      slot.className = 'wolf-slot';
      for (const [property, value] of [
        ['position', 'fixed'],
        ['top', '0'],
        ['left', '0'],
        ['width', '100%'],
        ['height', '100%'],
        ['margin', '0'],
        ['padding', '0'],
        ['border', '0'],
        ['overflow', 'hidden'],
        ['z-index', '2147483647'],
      ]) {
        slot.style.setProperty(property, value);
      }
      applied.slot.appendChild(slot);
      whole.slot = slot;
    }
    if (drawn.container !== null && drawn.container.parentNode !== whole.slot) {
      whole.slot.appendChild(drawn.container);
    }
  };
  // Scrolls back to `y`, or with `row`, a row's offsets in the slot, to the least whole scroll
  // showing the slot, or the row alone when none does or `row.alone`. See docBox for the offset.
  const settle = (y, row) => {
    let target = y;
    if (row && applied.slot) {
      const box = docBox(applied.slot);
      const height = window.innerHeight;
      const lo = Math.ceil(box.bottom - height);
      const hi = Math.floor(box.top);
      const rt = box.top + row.top;
      const rb = box.top + row.bottom;
      if (!row.alone && y <= box.top && box.bottom <= y + height) {
        target = y;
      } else if (!row.alone && lo <= hi) {
        target = box.top < y ? hi : lo;
      } else if (!(y <= rt && rb <= y + height)) {
        target = rt < y ? Math.floor(rt) : Math.ceil(rb - height);
      }
    }
    if (-docTop().top !== target) {
      window.scrollTo(Math.round(window.scrollX), target);
    }
  };

  const scrollMax = () =>
    Math.max(0, document.documentElement.scrollHeight - window.innerHeight);
  const baseline = () =>
    parseFloat(getComputedStyle(document.body).getPropertyValue('--wolf-baseline'));
  const unquote = (family) => family.trim().replace(/^["']|["']$/g, '');
  // A code block's face and advance, from a probe the edge rules pass over and removed at once.
  // See specs/edit-in-place-page.md#the-cell
  const measure = () => {
    const probe = document.createElement('div');
    probe.className = 'wolf-src';
    probe.setAttribute('style', 'position: absolute; top: 0; left: 0');
    const pre = document.createElement('pre');
    const code = document.createElement('code');
    const span = document.createElement('span');
    span.textContent = '0'.repeat(100);
    code.appendChild(span);
    pre.appendChild(code);
    probe.appendChild(pre);
    document.body.appendChild(probe);
    const style = getComputedStyle(code);
    const cell = {
      width: span.getBoundingClientRect().width / 100,
      height: baseline(),
      family: style.fontFamily,
      size: style.fontSize,
      loaded: true,
    };
    probe.remove();
    const first = unquote(cell.family.split(',')[0]);
    // WebKit reads `error` on a face whose block period ended while it still loads, so `error` is
    // a failed load only once no font load is in progress.
    const loading = document.fonts.status === 'loading';
    for (const face of document.fonts) {
      const settled = face.status === 'loaded' || (face.status === 'error' && !loading);
      if (unquote(face.family) === first && face.style === 'normal' && !settled) {
        cell.loaded = false;
        if (face.status === 'unloaded') {
          face.load().catch(() => {});
        }
      }
    }
    return cell;
  };
  const put = (el, property, value) => {
    if (value === null) {
      el.style.removeProperty(property);
    } else {
      el.style.setProperty(property, value);
    }
  };
  const runSpan = (run, cell) => {
    const span = document.createElement('span');
    const decorations = [];
    if (run.underline || run.undercurl) {
      decorations.push('underline');
    }
    if (run.strikethrough) {
      decorations.push('line-through');
    }
    for (const [property, value] of [
      ['position', 'absolute'],
      ['top', '0'],
      ['left', run.col * cell.width + 'px'],
      ['width', run.cells * cell.width + 'px'],
      ['height', cell.height + 'px'],
      ['color', run.fg],
      ['background-color', run.bg],
      ['font-weight', run.bold ? '700' : null],
      ['font-style', run.italic ? 'italic' : null],
      ['text-decoration-line', decorations.length > 0 ? decorations.join(' ') : null],
      ['text-decoration-style', run.undercurl ? 'wavy' : null],
      ['text-decoration-color', (run.underline || run.undercurl) && run.sp ? run.sp : null],
    ]) {
      put(span, property, value);
    }
    span.textContent = run.text;
    return span;
  };
  const cursorBox = (p, cell, colours) => {
    const c = p.cursor;
    const box = document.createElement('div');
    box.className = 'wolf-cursor';
    const fill = c.fill ?? colours.text;
    const top = (p.frame.anchor + c.row) * cell.height;
    let width = cell.width;
    let height = cell.height;
    let offset = 0;
    if (p.focused && c.shape === 'Vertical') {
      width = (cell.width * c.percentage) / 100;
    } else if (p.focused && c.shape === 'Horizontal') {
      height = (cell.height * c.percentage) / 100;
      offset = cell.height - height;
    }
    for (const [property, value] of [
      ['position', 'absolute'],
      ['top', top + offset + 'px'],
      ['left', c.col * cell.width + 'px'],
      ['width', width + 'px'],
      ['height', height + 'px'],
    ]) {
      put(box, property, value);
    }
    if (!p.focused) {
      put(box, 'border', '1px solid ' + fill);
    } else {
      put(box, 'background-color', fill);
      if (c.shape === 'Block') {
        put(box, 'color', c.glyph ?? colours.background);
        put(box, 'font-weight', c.bold ? '700' : null);
        put(box, 'font-style', c.italic ? 'italic' : null);
        box.textContent = c.text;
      }
    }
    return box;
  };
  // Writes only what differs from the frame drawn before, so a row whose runs are unchanged
  // keeps its nodes. See specs/edit-in-place-page.md#the-rows
  const draw = (p, cell, host) => {
    if (!host) {
      return;
    }
    if (drawn.container === null) {
      const container = document.createElement('div');
      container.className = 'wolf-rows';
      for (const [property, value] of [
        ['position', 'absolute'],
        ['top', '0'],
        ['left', '0'],
        ['width', '100%'],
        ['height', '100%'],
        ['margin', '0'],
        ['padding', '0'],
        ['white-space', 'pre'],
        ['font-kerning', 'none'],
        ['font-variant-ligatures', 'none'],
        ['font-weight', '400'],
        ['font-style', 'normal'],
        ['text-indent', '0'],
        ['text-align', 'left'],
        ['letter-spacing', 'normal'],
        ['word-spacing', 'normal'],
        ['text-transform', 'none'],
        ['-webkit-user-select', 'none'],
        ['user-select', 'none'],
        ['cursor', 'text'],
      ]) {
        put(container, property, value);
      }
      // Cancels a press, so a drag from the rows selects no page text.
      // See specs/edit-in-place-page.md#the-rows
      container.addEventListener('mousedown', (e) => e.preventDefault());
      drawn.container = container;
    }
    const container = drawn.container;
    drawn.cell = cell;
    if (container.parentNode !== host) {
      host.appendChild(container);
    }
    // The window shown whole draws its rows at the content column, in the viewport's coordinates.
    let place = '';
    if (host !== applied.slot) {
      const box = docBox(document.body);
      const s = getComputedStyle(document.body);
      const left = box.left + parseFloat(s.paddingLeft) + parseFloat(s.borderLeftWidth);
      const right = box.right - parseFloat(s.paddingRight) - parseFloat(s.borderRightWidth);
      place = [left - window.scrollX, right - left].join('|');
    }
    if (drawn.place !== place) {
      const [left, width] = place.split('|');
      put(container, 'left', place ? left + 'px' : '0');
      put(container, 'width', place ? width + 'px' : '100%');
      drawn.place = place;
    }
    const body = getComputedStyle(document.body);
    const colours = { text: body.color, background: body.backgroundColor };
    const face = [cell.family, cell.size, cell.height, colours.text].join('|');
    if (drawn.face !== face) {
      put(container, 'font-family', cell.family);
      put(container, 'font-size', cell.size);
      put(container, 'line-height', cell.height + 'px');
      put(container, 'color', colours.text);
      drawn.face = face;
    }
    p.lines.forEach((runs, k) => {
      let row = drawn.rows[k];
      if (!row) {
        const el = document.createElement('div');
        el.className = 'wolf-row';
        el.setAttribute('data-row', String(k));
        for (const [property, value] of [
          ['position', 'absolute'],
          ['left', '0'],
          ['width', '100%'],
        ]) {
          put(el, property, value);
        }
        container.insertBefore(el, drawn.cursor);
        row = { el, key: null, top: null };
        drawn.rows[k] = row;
      }
      const top = (p.frame.anchor + k) * cell.height + 'px|' + cell.height + 'px';
      if (row.top !== top) {
        put(row.el, 'top', (p.frame.anchor + k) * cell.height + 'px');
        put(row.el, 'height', cell.height + 'px');
        row.top = top;
      }
      const key = JSON.stringify(runs) + '|' + cell.width + '|' + cell.height;
      if (row.key !== key) {
        row.el.replaceChildren(...runs.map((run) => runSpan(run, cell)));
        row.key = key;
      }
    });
    for (const row of drawn.rows.splice(p.lines.length)) {
      row.el.remove();
    }
    const cursorKey = p.cursor
      ? JSON.stringify([p.cursor, p.focused, p.frame.anchor, cell.width, cell.height, colours])
      : null;
    if (drawn.cursorKey !== cursorKey) {
      if (drawn.cursor !== null) {
        drawn.cursor.remove();
      }
      drawn.cursor = p.cursor ? cursorBox(p, cell, colours) : null;
      if (drawn.cursor !== null) {
        container.appendChild(drawn.cursor);
      }
      drawn.cursorKey = cursorKey;
    }
  };

  const TABLE_STRUCTURE = new Set(['TABLE', 'THEAD', 'TBODY', 'TFOOT', 'TR']);
  // Whether a text node counts in its unit's rendered text.
  // See specs/edit-in-place-page.md#a-units-rendered-text
  const counts = (node) => {
    const parent = node.parentElement;
    return (
      parent !== null &&
      !TABLE_STRUCTURE.has(parent.tagName) &&
      parent.closest('math, .wolf-slot') === null
    );
  };
  const textsOf = (node, out) => {
    if (node.nodeType === Node.TEXT_NODE) {
      if (counts(node)) {
        out.push(node);
      }
      return;
    }
    const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      if (counts(n)) {
        out.push(n);
      }
    }
  };
  // The text nodes of each unit `wanted` names, in document order, keyed by `F-L`.
  const unitTexts = (wanted) => {
    const key = keyOf();
    const texts = new Map();
    walk(document.body, (tag) => {
      if (!wanted.has(tag.unit) || tag.kind === 'raw') {
        return;
      }
      const nodes = texts.get(tag.unit) ?? [];
      texts.set(tag.unit, nodes);
      if (tag.kind !== 'run') {
        textsOf(tag.node, nodes);
        return;
      }
      const isEnd = formEnd(tag, key);
      for (let n = tag.node.nextSibling; n && !isEnd(n) && !holdsOther(n, tag.unit); n = n.nextSibling) {
        textsOf(n, nodes);
      }
    });
    return texts;
  };
  // The UTF-16 index in `data` of UTF-8 byte offset `bytes`, and the bytes it passed.
  const indexOf = (data, bytes) => {
    let b = 0;
    let i = 0;
    while (i < data.length && b < bytes) {
      const c = data.codePointAt(i);
      b += c < 0x80 ? 1 : c < 0x800 ? 2 : c < 0x10000 ? 3 : 4;
      i += c < 0x10000 ? 1 : 2;
    }
    return { i, b };
  };
  const utf8Bytes = (data) => indexOf(data, Infinity).b;
  // The caret position nearest a point in the viewport's coordinates, as `{node, index}`, or null.
  // See specs/edit-in-place-page.md#what-is-under-a-point
  const caretAt = (x, y) => {
    if (document.caretPositionFromPoint) {
      const c = document.caretPositionFromPoint(x, y);
      return c && { node: c.offsetNode, index: c.offset };
    }
    const r = document.caretRangeFromPoint ? document.caretRangeFromPoint(x, y) : null;
    return r && { node: r.startContainer, index: r.startOffset };
  };
  // A live range over bytes `start` to `end` of the text of `nodes`, or null past its end.
  const rangeOver = (nodes, start, end) => {
    let at = 0;
    let from = null;
    const range = document.createRange();
    for (const node of nodes) {
      const len = indexOf(node.data, Infinity).b;
      if (from === null && start < at + len) {
        from = node;
        range.setStart(node, indexOf(node.data, start - at).i);
      }
      if (from !== null && end <= at + len) {
        range.setEnd(node, indexOf(node.data, end - at).i);
        return range;
      }
      at += len;
    }
    return null;
  };
  const paintKey = () => JSON.stringify([shown, range && [range.first, range.last]]);
  // Puts the kept string's ranges in the registry, on the body as it stands.
  const repaint = () => {
    const registry = window.CSS && CSS.highlights;
    if (!registry) {
      return;
    }
    for (const name of painted.names) {
      registry.delete(name);
    }
    painted = { names: [], key: paintKey() };
    if (paints === null || shown === null || paints.version !== shown) {
      return;
    }
    const wanted = new Set();
    for (const set of paints.sets) {
      for (const [first, last] of set.ranges) {
        wanted.add(first + '-' + last);
      }
    }
    const texts = unitTexts(wanted);
    paints.sets.forEach((set, index) => {
      const highlight = new Highlight();
      highlight.priority = index;
      for (const [first, last, start, end] of set.ranges) {
        const nodes = texts.get(first + '-' + last);
        if (!nodes || start >= end || (range !== null && first <= range.last && last >= range.first)) {
          continue;
        }
        const r = rangeOver(nodes, start, end);
        if (r !== null) {
          highlight.add(r);
        }
      }
      if (highlight.size > 0) {
        registry.set(set.name, highlight);
        painted.names.push(set.name);
      }
    });
  };

  window.__wolfInPlace = {
    activate(first, last, height) {
      const y = Math.round(window.scrollY);
      const same =
        range !== null &&
        range.first === first &&
        range.last === last &&
        applied.slot !== null &&
        applied.slot.isConnected;
      dropRows();
      if (same) {
        range.height = height;
        applied.slot.style.setProperty('height', height + 'px');
      } else {
        release();
        range = { first, last, height };
        apply();
      }
      repaint();
      // With no cursor, the row a slot taller than the viewport shows is its first.
      settle(y, { top: 0, bottom: baseline() });
    },
    deactivate() {
      const y = Math.round(window.scrollY);
      dropRows();
      release();
      range = null;
      repaint();
      settle(y, null);
    },
    swap(html) {
      const parsed = document.body ? new DOMParser().parseFromString(html, 'text/html').body : null;
      if (!parsed) {
        return false;
      }
      // A fragment the children move into one by one: spread as arguments, a long body's
      // thousands of nodes can make the call throw `RangeError`.
      const frag = document.createDocumentFragment();
      while (parsed.firstChild) {
        frag.appendChild(parsed.firstChild);
      }
      document.body.replaceChildren(frag);
      shown = null;
      repaint();
      return true;
    },
    reapply(before) {
      // A swap that left the page shorter clamps the scroll when it is next read, so the caller
      // passes the position it read before the swap. See specs/edit-in-place-page.md#active-range
      const y = Math.round(Number.isFinite(before) ? before : window.scrollY);
      release();
      if (range !== null) {
        apply();
      }
      if (whole !== null && applied.slot) {
        placeWhole();
      }
      repaint();
      settle(y, null);
    },
    present(p, at) {
      const y = Math.round(Number.isFinite(at) ? at : window.scrollY);
      // A turn to or from the window shown whole takes the drawn cell: the probe joins the body.
      const turning = p.frame.whole || whole !== null;
      const cell = turning && drawn.cell !== null ? drawn.cell : measure();
      const before = presented;
      presented = p;
      shown = p.frame.version;
      if (p.frame.whole) {
        // The range, its slot's height and every unit stay as they stand, so the turn lays out
        // nothing of the document. See specs/edit-in-place-page.md#page-rules
        if (range !== null && !(applied.slot && applied.slot.isConnected)) {
          release();
          apply();
        }
        if (whole === null) {
          whole = { y, slot: null };
        }
        if (applied.slot) {
          placeWhole();
          draw(p, cell, whole.slot);
        }
        if (painted.key !== paintKey()) {
          repaint();
        }
        settle(y, null);
        return;
      }
      const turned = whole;
      dropWhole();
      const { first, last } = p.frame;
      const height = p.frame.rows * cell.height;
      const same =
        range !== null &&
        range.first === first &&
        range.last === last &&
        applied.slot !== null &&
        applied.slot.isConnected;
      const acted = before === null || before.frame.act !== p.frame.act;
      if (same) {
        if (range.height !== height) {
          range.height = height;
          applied.slot.style.setProperty('height', height + 'px');
        }
      } else {
        release();
        range = { first, last, height };
        apply();
        if (applied.slot === null) {
          dropRows();
        }
      }
      draw(p, cell, applied.slot);
      if (painted.key !== paintKey()) {
        repaint();
      }
      // The scroll commands run from running counts, each once, though a presentation is skipped,
      // and from 0 when a count fell, as a restarted Neovim's. See specs/edit-in-place-page.md#page-rules
      const clamp = (v) => Math.min(Math.max(v, 0), scrollMax());
      const scrollFell = before !== null && p.frame.scroll.seq < before.frame.scroll.seq;
      const was = scrollFell ? { seq: 0, cells: 0, align: 0 } : before && before.frame.scroll;
      const ran = before !== null && p.frame.scroll.seq > was.seq;
      let target = y;
      let aligned = false;
      // A click's retarget keeps the clicked unit's top under the pointer; deleting the `target =`
      // line gives it the keyboard's rule. See specs/edit-in-place-page.md#page-rules
      const clickFell = before !== null && p.frame.click.seq < before.frame.click.seq;
      const clicked = before !== null && p.frame.click.seq > (clickFell ? 0 : before.frame.click.seq);
      // A search line's landing goes back to where the page stood, or holds the cursor's row where
      // the window shown whole drew it. See specs/edit-in-place-page.md#page-rules
      const landFell = before !== null && p.frame.land.seq < before.frame.land.seq;
      const landed = before !== null && p.frame.land.seq > (landFell ? 0 : before.frame.land.seq);
      if (landed && p.frame.land.row === null) {
        target = turned !== null ? turned.y : y;
      } else if (landed && p.cursor && applied.slot) {
        const rowTop = docBox(applied.slot).top + (p.frame.anchor + p.cursor.row) * cell.height;
        target = clamp(Math.round(rowTop - p.frame.land.row * cell.height));
      } else if (clicked && applied.slot) {
        target = clamp(Math.round(docBox(applied.slot).top - p.frame.click.top));
      }
      if (ran) {
        const realigned = p.frame.scroll.align > was.align;
        const cells = realigned ? p.frame.scroll.cells : p.frame.scroll.cells - was.cells;
        if (realigned && p.cursor && applied.slot) {
          const rowTop = docBox(applied.slot).top + (p.frame.anchor + p.cursor.row) * cell.height;
          const placed = {
            top: Math.floor(rowTop),
            middle: Math.round(rowTop + cell.height / 2 - window.innerHeight / 2),
            bottom: Math.ceil(rowTop + cell.height - window.innerHeight),
          }[p.frame.scroll.to];
          if (placed !== undefined) {
            target = clamp(placed);
            aligned = true;
          }
        }
        target = clamp(Math.round(target + cells * cell.height));
      }
      // Only a presentation that says the user acted, or lands, follows the cursor, a landing by
      // its row alone, and none after an alignment.
      const follows = (acted || landed) && !aligned;
      const row = p.cursor && follows
        ? (p.frame.anchor + p.cursor.row) * cell.height
        : null;
      settle(target, row === null ? null : { top: row, bottom: row + cell.height, alone: landed });
    },
    metrics() {
      const cell = measure();
      if (!cell.loaded) {
        return null;
      }
      const body = document.body;
      const style = getComputedStyle(body);
      const outer = docBox(body);
      const column =
        outer.right -
        outer.left -
        parseFloat(style.paddingLeft) -
        parseFloat(style.borderLeftWidth) -
        parseFloat(style.paddingRight) -
        parseFloat(style.borderRightWidth);
      return {
        width: cell.width,
        height: cell.height,
        columns: Math.floor(column / cell.width),
        rows: Math.ceil(window.innerHeight / cell.height) + OVERSCAN_ROWS,
      };
    },
    slot() {
      if (!applied.slot || !applied.slot.isConnected) {
        return null;
      }
      const box = docBox(applied.slot);
      return {
        top: box.top,
        left: box.left,
        width: box.right - box.left,
        height: box.bottom - box.top,
      };
    },
    cell(row, col) {
      const standing = applied.slot !== null && applied.slot.isConnected && presented !== null;
      if (!standing || !drawn.rows[row]) {
        return null;
      }
      // The rows of the window shown whole stand at the content column, as the rows' container.
      const slot = (whole !== null ? drawn.container : applied.slot).getBoundingClientRect();
      return {
        left: slot.left + col * drawn.cell.width,
        top: slot.top + (presented.frame.anchor + row) * drawn.cell.height,
        width: drawn.cell.width,
        height: drawn.cell.height,
      };
    },
    view() {
      const standing = applied.slot !== null && applied.slot.isConnected && presented !== null;
      if (!standing || drawn.cell === null || whole !== null) {
        return null;
      }
      const h = drawn.cell.height;
      const { version, first, last } = presented.frame;
      const scrolled = -docTop().top;
      const slot = docBox(applied.slot);
      const n = Math.max(1, Math.floor(window.innerHeight / h));
      const end = document.documentElement.scrollHeight;
      const boxes = [{ top: slot.top, bottom: slot.bottom, line: null }, ...unitBoxes()];
      const shows = [];
      for (let i = 0; i < 3 * n; i++) {
        const at = scrolled + (i - n + 0.5) * h;
        if (at < 0 || at >= end) {
          shows.push(null);
          continue;
        }
        let best = null;
        for (const box of boxes) {
          if (box.bottom > at && (best === null || box.top < best.top)) {
            best = box;
          }
        }
        if (best === null) {
          best = boxes.reduce((a, b) => (b.top > a.top ? b : a));
        }
        if (best.line !== null) {
          shows.push({ line: best.line });
        } else if (at < slot.top) {
          shows.push({ row: 0 });
        } else if (at >= slot.bottom) {
          shows.push({ row: presented.frame.rows - 1 });
        } else {
          shows.push({ row: Math.floor((at - slot.top) / h) });
        }
      }
      return JSON.stringify({
        frame: { version, first, last },
        top: (scrolled - slot.top) / h,
        height: window.innerHeight / h,
        shows,
        grown: (range.height - range.rendered) / h,
      });
    },
    hit(x, y) {
      if (presented === null || whole !== null) {
        return null;
      }
      const shownFrame = presented.frame;
      const frame = { version: shownFrame.version, first: shownFrame.first, last: shownFrame.last };
      const body = document.body;
      const style = getComputedStyle(body);
      const outer = body.getBoundingClientRect();
      const left = outer.left + parseFloat(style.paddingLeft) + parseFloat(style.borderLeftWidth);
      const right = outer.right - parseFloat(style.paddingRight) - parseFloat(style.borderRightWidth);
      // A caret function shifts a point in the root's margin, so one beside the column is taken at
      // its nearer edge. See notes/edit-in-place-measurements.md#clicks
      const px = Math.min(Math.max(x, left), right - 0.5);
      const standing = applied.slot !== null && applied.slot.isConnected && drawn.cell !== null;
      const slot = standing ? applied.slot.getBoundingClientRect() : null;
      if (slot !== null && y >= slot.top && y < slot.bottom && px >= slot.left && px < slot.right) {
        const k = Math.floor((y - slot.top) / drawn.cell.height) - presented.frame.anchor;
        if (k < 0 || !drawn.rows[k]) {
          return null;
        }
        let col = Math.max(0, Math.floor((px - slot.left) / drawn.cell.width));
        const runs = presented.lines[k] || [];
        if (runs.length > 0) {
          const tail = runs[runs.length - 1];
          col = Math.min(col, tail.col + tail.cells - 1);
        }
        return JSON.stringify({ frame, cell: { row: k, col } });
      }
      const caret = caretAt(px, y);
      if (caret === null || caret.node === null) {
        return null;
      }
      const { node, index } = caret;
      const key = keyOf();
      const forms = [];
      walk(document.body, (tag) => {
        if (outside(tag)) {
          forms.push({ tag, form: formOf(tag, key) });
        }
      });
      const texts = unitTexts(new Set(forms.map((f) => f.tag.unit)));
      const bytes = (unit) => (texts.get(unit) || []).reduce((n, t) => n + utf8Bytes(t.data), 0);
      // The innermost form holding the position, as a nested item's comes after its parent's.
      const holding = forms.filter((f) => f.form.isPointInRange(node, index)).pop();
      let unit = null;
      let offset = 0;
      if (holding) {
        unit = holding.tag;
        const nodes = texts.get(unit.unit) || [];
        const point = document.createRange();
        point.setStart(node, index);
        for (const n of nodes) {
          if (n === node || point.comparePoint(n, 0) >= 0) {
            break;
          }
          offset += utf8Bytes(n.data);
        }
        if (nodes.includes(node)) {
          offset += utf8Bytes(node.data.slice(0, index));
        }
      }
      // A position no form holds is the next unit's first with rendered text, else the last's.
      const next = holding
        ? null
        : forms.find((f) => f.form.comparePoint(node, index) < 0 && bytes(f.tag.unit) > 0) || null;
      if (next !== null) {
        unit = next.tag;
      } else if (!holding) {
        const prior = forms.filter((f) => f.form.comparePoint(node, index) > 0 && bytes(f.tag.unit) > 0);
        if (prior.length === 0) {
          return null;
        }
        unit = prior[prior.length - 1].tag;
        offset = bytes(unit.unit);
      }
      const [first, last] = unit.lines;
      const link = (node.nodeType === Node.TEXT_NODE ? node.parentElement : node).closest('a[href]') !== null;
      const boxes = forms
        .filter((f) => f.tag.unit === unit.unit)
        .map((f) => tagBox(f.tag, key))
        .filter((b) => b !== null);
      const top = Math.min(...boxes.map((b) => b.top));
      return JSON.stringify({ frame, text: { first, last, offset, top, link } });
    },
    paint(s) {
      const parsed = s ? JSON.parse(s) : null;
      paints = parsed && Array.isArray(parsed.sets) ? parsed : null;
      repaint();
    },
  };
})();
"##
);
