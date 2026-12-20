//! The page logic of an edit pane that edits in place, [`ACTIVE_RANGE_SCRIPT`]: it hides the
//! active range's units behind a slot and draws a presented frame's rows in it, as
//! specs/markdown-stylesheet.md#active-range specifies.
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
/// `window.__wolfInPlace` has these functions, as specs/markdown-stylesheet.md#active-range
/// specifies them:
///
/// - `activate(first, last, height)` makes the units that share a line with the 1-based source
///   lines `first` to `last` the active range, behind one empty slot `height` CSS pixels tall,
///   releasing the range active before and dropping any drawn rows. Given the active range
///   again, it changes only the slot's height and drops any rows drawn in it.
/// - `deactivate()` releases the active range and drops the rows.
/// - `reapply(y)` applies the active range to the body as it stands, after a front-end swapped a
///   pushed body into the page, in the same JavaScript task as the swap, and moves the drawn rows
///   into the slot it places. `y` is the scroll position the front-end read before the swap, or
///   `window.scrollY` when it is no number.
/// - `present(presentation, y)` makes the range of a presentation, which
///   [`super::presentation::build`] answers, active behind a slot of its rows, as `activate`
///   does, and draws the rows in the slot, and placing no slot, it drops the rows. Given the
///   active range again, it changes only what differs. It holds `y` as `reapply` does.
/// - `metrics()` answers the page's cell and the grid that fits the page, `{width, height,
///   columns, rows}`, or `null` while the code face has not loaded.
/// - `slot()` answers the slot's box in the document's coordinates, `{top, left, width, height}`,
///   or `null` when no slot stands.
///
/// Each of `activate`, `deactivate`, `reapply` and `present` holds the page's scroll position
/// across its change, `reapply` and `present` the one they are given, and every scroll it makes
/// is a `window.scrollTo` to whole CSS pixels.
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
  const UNIT = /^(\d+)-(\d+)$/;
  const OPENING = /^wolf-unit (\d+-\d+)$/;
  const lines = (unit) => {
    const m = UNIT.exec(unit);
    return m ? [Number(m[1]), Number(m[2])] : null;
  };
  const tagOf = (node) => {
    if (node.nodeType === Node.COMMENT_NODE) {
      const m = OPENING.exec(node.data);
      return m && lines(m[1]) ? { kind: 'raw', node, unit: m[1], lines: lines(m[1]) } : null;
    }
    if (node.nodeType !== Node.ELEMENT_NODE || !node.hasAttribute('data-wolf-unit')) {
      return null;
    }
    const unit = node.getAttribute('data-wolf-unit');
    if (!lines(unit)) {
      return null;
    }
    const kind = node.classList.contains('wolf-src')
      ? 'run'
      : node.tagName === 'LI'
        ? 'item'
        : 'element';
    return { kind, node, unit, lines: lines(unit) };
  };
  const walk = (root, visit) => {
    const walker = document.createTreeWalker(
      root,
      NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_COMMENT,
    );
    for (let node = walker.currentNode; node; node = walker.nextNode()) {
      const tag = tagOf(node);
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
  const undrawn = () => ({ container: null, face: null, rows: [], cursor: null, cursorKey: null });
  let drawn = undrawn();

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
  // first node holding another unit's tag. See specs/markdown-stylesheet.md#hidden-units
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
        const isEnd = (node) =>
          node.nodeType === Node.ELEMENT_NODE &&
          node.getAttribute('data-wolf-unit-end') === tag.unit;
        hold(tag.node, tag.unit, isEnd, 'span');
      } else if (tag.kind === 'raw') {
        const closing = '/wolf-unit ' + tag.unit;
        const isEnd = (node) => node.nodeType === Node.COMMENT_NODE && node.data === closing;
        hold(tag.node, tag.unit, isEnd, 'div');
      }
    }
    for (const li of markers) {
      restyle(li, 'list-style-type', 'none');
    }
    const body = document.body;
    const style = getComputedStyle(body);
    const outer = docBox(body);
    const left = outer.left + parseFloat(style.paddingLeft) + parseFloat(style.borderLeftWidth);
    const right = outer.right - parseFloat(style.paddingRight) - parseFloat(style.borderRightWidth);
    const box = docBox(slot);
    slot.style.setProperty('margin-left', left - box.left + 'px');
    slot.style.setProperty('margin-right', box.right - right + 'px');
    if (presented !== null && drawn.container !== null) {
      slot.appendChild(drawn.container);
    }
  };
  const dropRows = () => {
    if (drawn.container !== null) {
      drawn.container.remove();
    }
    drawn = undrawn();
    presented = null;
  };
  // Scrolls back to `y`, or with `row`, a row's offsets in the slot, to the least whole scroll
  // that shows the slot, or that row when nothing shows the slot whole. See docBox for the offset.
  const settle = (y, row) => {
    let target = y;
    if (row && applied.slot) {
      const box = docBox(applied.slot);
      const height = window.innerHeight;
      const lo = Math.ceil(box.bottom - height);
      const hi = Math.floor(box.top);
      const rt = box.top + row.top;
      const rb = box.top + row.bottom;
      if (y <= box.top && box.bottom <= y + height) {
        target = y;
      } else if (lo <= hi) {
        target = box.top < y ? hi : lo;
      } else if (!(y <= rt && rb <= y + height)) {
        target = rt < y ? Math.floor(rt) : Math.ceil(rb - height);
      }
    }
    if (-docTop().top !== target) {
      window.scrollTo(Math.round(window.scrollX), target);
    }
  };

  const baseline = () =>
    parseFloat(getComputedStyle(document.body).getPropertyValue('--wolf-baseline'));
  const unquote = (family) => family.trim().replace(/^["']|["']$/g, '');
  // A code block's face and advance, from a probe the edge rules pass over and removed at once.
  // See specs/markdown-stylesheet.md#the-cell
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
    for (const face of document.fonts) {
      if (unquote(face.family) === first && face.style === 'normal' && face.status !== 'loaded') {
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
  // keeps its nodes. See specs/markdown-stylesheet.md#the-rows
  const draw = (p, cell) => {
    if (!applied.slot) {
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
      ]) {
        put(container, property, value);
      }
      drawn.container = container;
    }
    const container = drawn.container;
    if (container.parentNode !== applied.slot) {
      applied.slot.appendChild(container);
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
      // With no cursor, the row a slot taller than the viewport shows is its first.
      settle(y, { top: 0, bottom: baseline() });
    },
    deactivate() {
      const y = Math.round(window.scrollY);
      dropRows();
      release();
      range = null;
      settle(y, null);
    },
    reapply(before) {
      // A swap that left the page shorter clamps the scroll when it is next read, so the caller
      // passes the position it read before the swap. See specs/markdown-stylesheet.md#active-range
      const y = Math.round(Number.isFinite(before) ? before : window.scrollY);
      release();
      if (range !== null) {
        apply();
      }
      settle(y, null);
    },
    present(p, before) {
      const y = Math.round(Number.isFinite(before) ? before : window.scrollY);
      const cell = measure();
      const { first, last } = p.frame;
      const height = p.frame.rows * cell.height;
      const same =
        range !== null &&
        range.first === first &&
        range.last === last &&
        applied.slot !== null &&
        applied.slot.isConnected;
      presented = p;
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
      draw(p, cell);
      const row = p.cursor
        ? (p.frame.anchor + p.cursor.row) * cell.height
        : null;
      settle(y, row === null ? null : { top: row, bottom: row + cell.height });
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
  };
})();
"##
);
