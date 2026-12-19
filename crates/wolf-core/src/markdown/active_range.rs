//! The page logic of an edit pane that edits in place, [`ACTIVE_RANGE_SCRIPT`]: it hides the
//! active range's units behind a slot, as specs/markdown-stylesheet.md#active-range specifies.
//!
//! The logic is written here once. Each front-end evaluates this source in its page, as it
//! evaluates its own page functions, and holds no copy of it; [`super::active_range_metrics`]
//! judges what it does in a real page.

/// The script that installs the active range's page logic: it defines `window.__wolfInPlace`,
/// unless the page defines it already, and touches no node of the document.
///
/// `window.__wolfInPlace` has these functions, as specs/markdown-stylesheet.md#active-range
/// specifies them:
///
/// - `activate(first, last, height)` makes the units that share a line with the 1-based source
///   lines `first` to `last` the active range, behind one slot `height` CSS pixels tall,
///   releasing the range active before. Given the active range again, it changes only the slot's
///   height.
/// - `deactivate()` releases the active range.
/// - `reapply(y)` applies the active range to the body as it stands, after a front-end swapped a
///   pushed body into the page, in the same JavaScript task as the swap. `y` is the scroll
///   position the front-end read before the swap, or `window.scrollY` when it is no number.
/// - `slot()` answers the slot's box in the document's coordinates, `{top, left, width, height}`,
///   or `null` when no slot stands.
///
/// Each of `activate`, `deactivate` and `reapply` holds the page's scroll position across its
/// change, `reapply` the one it is given, and every scroll it makes is a `window.scrollTo` to
/// whole CSS pixels.
///
/// It is a whole script and also valid as statements inside an async function body, so a test
/// may run it in one script before another, as the DOM tests run it before `MEASURE_SCRIPT`.
pub const ACTIVE_RANGE_SCRIPT: &str = r##"(() => {
  if (window.__wolfInPlace) {
    return;
  }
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
  };
  // Scrolls back to `y`, or with `show` to the least whole scroll that shows the slot, measured
  // from `y`. The offset is read from the root's box, as `docBox` reads a top.
  const settle = (y, show) => {
    let target = y;
    if (show && applied.slot) {
      const box = docBox(applied.slot);
      const height = window.innerHeight;
      if (!(y <= box.top && box.bottom <= y + height)) {
        const lo = Math.ceil(box.bottom - height);
        const hi = Math.floor(box.top);
        target = lo > hi || box.top < y ? hi : lo;
      }
    }
    if (-docTop().top !== target) {
      window.scrollTo(Math.round(window.scrollX), target);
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
      if (same) {
        range.height = height;
        applied.slot.style.setProperty('height', height + 'px');
      } else {
        release();
        range = { first, last, height };
        apply();
      }
      settle(y, true);
    },
    deactivate() {
      const y = Math.round(window.scrollY);
      release();
      range = null;
      settle(y, false);
    },
    reapply(before) {
      // A swap that left the page shorter clamps the scroll when it is next read, so the caller
      // passes the position it read before the swap. See specs/markdown-stylesheet.md#active-range
      const y = Math.round(Number.isFinite(before) ? before : window.scrollY);
      release();
      if (range !== null) {
        apply();
      }
      settle(y, false);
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
"##;
