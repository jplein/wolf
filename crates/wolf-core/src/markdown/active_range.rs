//! The page logic of an edit pane that edits in place, [`ACTIVE_RANGE_SCRIPT`]: it hides the
//! active range's units behind a slot and draws a presented frame's rows in it, as
//! specs/edit-in-place-page.md#active-range specifies, and the page logic of a preview, which
//! scrolls its page for its pager keys and follows its scratch's cursor, as
//! specs/preview-navigation.md#the-cursor-and-the-page specifies, and paints its scratch's search
//! matches, as specs/preview-navigation.md#search specifies.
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

/// Expands to [`HOLD_MS`]'s value, which [`ACTIVE_RANGE_SCRIPT`] writes into its source.
macro_rules! hold_ms {
    () => {
        150
    };
}

/// How long, in milliseconds, `present()` holds back presentations wrapped at other columns than
/// their range's slot fits before it draws the latest as it is, as
/// specs/edit-in-place-page.md#page-rules specifies.
pub const HOLD_MS: u32 = hold_ms!();

/// The script that installs the active range's page logic: it defines `window.__wolfInPlace`,
/// unless the page defines it already, and touches no node of the document and measures nothing.
///
/// `window.__wolfInPlace` has these functions, whose behaviour
/// specs/edit-in-place-page.md#active-range specifies:
///
/// - `activate(first, last, height)` makes a range of source lines active behind an empty slot.
/// - `deactivate()` releases the active range.
/// - `swap(html, version)` replaces the body's children with those of `html` parsed as a body, as
///   the body of version `version`, and answers whether it did.
/// - `patch(p)` turns the body into a later one by the patch `p` that [`super::patch::patch`]
///   answers, and answers whether it did.
/// - `reapply(y)` applies the active range to a body a front-end swapped or patched in.
/// - `present(presentation, y)` makes a presentation's range active and draws its rows, for a
///   presentation [`super::presentation::build`] answers, or draws the window whole over the
///   viewport while its frame says so, and runs its frame's scroll commands. It places a search
///   line's frame by Neovim's view of its window, and sends the event `wolfgrid` on `window` when
///   the columns `metrics()` answers differ from those it last answered. It holds back a
///   presentation of another range wrapped at other columns than that range's slot fits, showing
///   what it showed until one that fits comes, or for at most [`HOLD_MS`].
/// - `metrics()` answers the active range's cell and the grid that fits its slot, or the body's
///   cell and the grid that fits the content column with no range active, or while `present()`
///   holds a presentation back, the cell and the grid of the slot that presentation's range takes.
///   It answers `null` while the code face's load has not settled, and the page sends the event
///   `wolfcell` on `window` once that load settles.
/// - `slot()` answers the slot's box in the document's coordinates.
/// - `cell(row, col)` answers the box of a cell of the presented grid in the viewport's
///   coordinates.
/// - `view()` answers where the page is scrolled against the presented slot, and what it shows at
///   each row around the viewport, as one string.
/// - `hit(x, y)` answers what the page draws at a point in the viewport's coordinates, as one
///   string.
/// - `paint(s)` paints the ranges of a string [`super::projection::paint_string`] writes on the
///   rendered text, with the CSS Custom Highlight API, and draws a marker at each of its points
///   near the viewport, placed again as the page scrolls or the viewport resizes.
/// - `read(q, v)` takes `v` as the version of the body the page shows and `q` as core's question
///   about its raw-markup blocks, which [`super::raw_text::question`] answers, reads the shown text
///   of each block it asks, and answers it as one string, or `null` when it reads none, as
///   specs/raw-markup-text.md#the-answer specifies. Until a question for the body shown leaves a
///   block out, the page counts no rendered text in it.
///
/// A range made active hides its units, and the bullet of each list item and the label of each
/// footnote definition whose first unit it holds, as specs/edit-in-place-page.md#hidden-units
/// specifies.
///
/// It also defines `window.__wolfPager`, a preview's page logic, with these functions, whose
/// behaviour specs/preview-navigation.md#the-cursor-and-the-page,
/// specs/preview-navigation.md#the-view and specs/preview-navigation.md#search specify:
///
/// - `present(p)` runs a preview's scroll keys, takes the landing of a search line, follows its
///   scratch's cursor, and while a search line holds the window follows the cursor or goes back
///   where it stood as the line opened, for a presentation [`super::pager::build`] answers.
/// - `view()` answers the first and the last character of rendered text the viewport shows, as
///   one string, and `null` while the presentation it last took names a search line.
/// - `paint(s, v)` takes `v` as the version of the body the page shows and paints `s` as
///   `paint(s)` does.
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
  const HOLD_MS = "##,
    hold_ms!(),
    r##";
  // A tag counts only with the key the body's first node declares, which a document cannot know.
  // See specs/preview.md#the-key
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
  // The body's parts in order and the first lines read of them, or none for a body whose children
  // after the key's span are not all keyed parts. See specs/edit-in-place-page.md#active-range
  let index = null;
  let watcher = null;
  // The version of the body the page holds, which only `swap()` and `patch()` set.
  // See specs/edit-in-place-page.md#the-patch
  let held = null;
  const isPart = (node, key) =>
    node.nodeType === Node.ELEMENT_NODE &&
    node.localName === 'wolf-part' &&
    node.getAttribute('data-wolf-part') === key;
  const reindex = () => {
    const key = keyOf();
    const head = document.body.firstChild;
    const parts = [];
    let all = key !== null;
    for (let node = head && head.nextSibling; all && node; node = node.nextSibling) {
      all = isPart(node, key);
      parts.push(node);
    }
    if (!all || parts.length === 0) {
      return { parts: null, at: null, lines: null };
    }
    return { parts, at: new Map(parts.map((part, i) => [part, i])), lines: [] };
  };
  // The index stands until the body's children change, which the observer's records say.
  const parted = () => {
    if (watcher === null) {
      watcher = new MutationObserver(() => {
        index = null;
      });
      watcher.observe(document.body, { childList: true });
    }
    if (watcher.takeRecords().length > 0 || index === null) {
      index = reindex();
    }
    return index;
  };
  // The nodes of a run of a later body's parts, parsed after a `wbr` as `swap()` parses them after
  // the key's span, which holds one. See specs/preview.md#the-key
  const parsedRun = (html) => {
    const parsed = new DOMParser().parseFromString('<wbr>' + html, 'text/html').body;
    return Array.from(parsed.childNodes).slice(1);
  };
  const MARKER_ID = /^wl-(\d+)-(\d+)$/;
  const UNIT_COMMENT = /^(\/?wolf-unit )(\d+)-(\d+) (\S+)$/;
  // A position marker as core writes it has these attributes, in this order.
  const MARKER_NAMES = 'class id data-line data-col';
  // Moves by `by` each line core wrote in `part`: a marker's `id` and `data-line`, and both lines
  // of each tag that carries the key. See specs/edit-in-place-page.md#the-patch
  const moveLines = (part, by, key) => {
    for (const el of part.querySelectorAll('span[id^="wl-"]')) {
      const m = MARKER_ID.exec(el.id);
      const marker =
        m !== null &&
        el.firstChild === null &&
        el.getAttributeNames().join(' ') === MARKER_NAMES &&
        el.getAttribute('class') === 'wolf-src' &&
        el.getAttribute('data-line') === m[1] &&
        el.getAttribute('data-col') === m[2];
      if (marker) {
        const moved = String(Number(m[1]) + by);
        el.id = 'wl-' + moved + '-' + m[2];
        el.setAttribute('data-line', moved);
      }
    }
    for (const el of part.querySelectorAll('[data-wolf-unit], [data-wolf-unit-end]')) {
      for (const name of ['data-wolf-unit', 'data-wolf-unit-end']) {
        const tag = nameOf(el.getAttribute(name), key);
        if (tag) {
          el.setAttribute(name, tag.lines[0] + by + '-' + (tag.lines[1] + by) + ' ' + key);
        }
      }
    }
    const walker = document.createTreeWalker(part, NodeFilter.SHOW_COMMENT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const m = UNIT_COMMENT.exec(node.data);
      if (m && m[4] === key) {
        node.data = m[1] + (Number(m[2]) + by) + '-' + (Number(m[3]) + by) + ' ' + key;
      }
    }
  };
  // The first line of part `i`'s first tag, or null when it holds none.
  const lineAt = (i) => {
    if (index.lines[i] === undefined) {
      let line = null;
      walk(index.parts[i], (tag) => {
        line = tag.lines[0];
        return false;
      });
      index.lines[i] = line;
    }
    return index.lines[i];
  };
  // The parts that can hold a tag sharing a line with `first` to `last`, by halves over their first
  // lines, or null for a body whose children are not all parts, which the page reads whole.
  const partsOver = (first, last) => {
    const { parts } = parted();
    if (parts === null) {
      return null;
    }
    let from = 0;
    let lo = 0;
    let hi = parts.length - 1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      const line = lineAt(mid);
      if (line === null) {
        return null;
      }
      if (line <= first) {
        from = mid;
        lo = mid + 1;
      } else {
        hi = mid - 1;
      }
    }
    const out = [parts[from]];
    for (let i = from + 1; i < parts.length; i += 1) {
      const line = lineAt(i);
      if (line === null) {
        return null;
      }
      if (line > last) {
        break;
      }
      out.push(parts[i]);
    }
    return out;
  };
  // Visits the tags of `scope`'s parts in document order, or of the whole body for a null scope.
  const visit = (scope, f) => {
    if (scope === null) {
      walk(document.body, f);
      return;
    }
    let stopped = false;
    for (const part of scope) {
      walk(part, (tag) => {
        stopped = f(tag) === false;
        return !stopped;
      });
      if (stopped) {
        return;
      }
    }
  };
  const within = (scope, selector) =>
    scope === null
      ? Array.from(document.body.querySelectorAll(selector))
      : scope.flatMap((part) => Array.from(part.querySelectorAll(selector)));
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
  const px = (value) => {
    const n = parseFloat(value);
    return Number.isFinite(n) ? n : 0;
  };
  // The content column, the body's content box, as `{left, right}` in the document's coordinates.
  const column = () => {
    const s = getComputedStyle(document.body);
    const box = docBox(document.body);
    return {
      left: box.left + px(s.paddingLeft) + px(s.borderLeftWidth),
      right: box.right - px(s.paddingRight) - px(s.borderRightWidth),
    };
  };
  // The element whose formatting a tag's block takes as previewed: its own, or the one that holds
  // a run's or a raw-markup block's nodes. See specs/edit-in-place-page.md#the-rows
  const blockOf = (tag) =>
    tag.kind === 'element' || tag.kind === 'item' ? tag.node : tag.node.parentElement;
  // A computed colour that paints nothing: alpha 0 in `rgba()` or after a slash, never an opaque
  // `rgb()` whose last channel reads 0.
  const CLEAR = /^transparent$|^rgba\(.*,\s*0\)$|\/\s*0\)$/;
  // A block's size and line height as previewed, how far right of a slot placed before it its
  // text starts, and the strip its rows paint left of it. See specs/edit-in-place-page.md#the-slot
  const geometryOf = (tag) => {
    const s = getComputedStyle(blockOf(tag));
    const size = px(s.fontSize) || px(getComputedStyle(document.body).fontSize);
    const line = px(s.lineHeight) || baseline();
    const first = s.textIndent.endsWith('px') ? Math.max(0, px(s.textIndent)) : 0;
    const own = tag.kind === 'element';
    const sides = own ? px(s.borderLeftWidth) + px(s.paddingLeft) : 0;
    const inset = own ? px(s.marginLeft) + sides : 0;
    const strip = own && !CLEAR.test(s.backgroundColor) ? sides : 0;
    return { size, line, indent: inset + first, strip };
  };
  // The body's font size and line height, the cell's with no range active.
  const bodyGeometry = () => {
    const s = getComputedStyle(document.body);
    return { size: px(s.fontSize), line: px(s.lineHeight) || baseline(), indent: 0 };
  };

  let range = null;
  let applied = { slot: null, item: null, styled: [], holders: [] };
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
  // See specs/page-projection.md#painting
  let paints = null;
  let shown = null;
  let painted = { names: [], key: null };
  // The layer of the markers of the kept string's points, and the scroll position they stand for.
  // See specs/page-search.md#a-match-with-no-rendered-text
  let marks = { layer: null, at: null };
  // While the page draws the window whole: the scroll position before it first did, and the
  // second slot it draws in. See specs/edit-in-place-page.md#page-rules
  let whole = null;
  // While a search line holds the window, the scroll position before its first frame changed
  // anything, which a landing back returns to. See specs/edit-in-place-page.md#page-rules
  let searched = null;
  // The one live range the page keeps, set anew at each use: every live range makes a change to
  // the body's children dearer. See specs/edit-in-place-page.md#page-rules
  let kept = null;
  const keptRange = () => {
    if (kept === null) {
      kept = document.createRange();
    }
    return kept;
  };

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
  // The kept range set to a tag's rendered form, until its next use: a run's or a raw-markup
  // block's nodes up to its end, as `hold` takes them, else the element's contents.
  const formOf = (tag, key) => {
    const form = keptRange();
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
  // Each unit outside the range that lays out a box, as `{top, bottom, line}`, `line` its first:
  // those of the parts from the first whose bottom passes `low` to one with a box past `high`.
  const unitBoxes = (low, high) => {
    const key = keyOf();
    const origin = docTop().top;
    const units = new Map();
    let past = false;
    const add = (tag) => {
      if (!outside(tag)) {
        return;
      }
      const box = tagBox(tag, key);
      if (box === null) {
        return;
      }
      const was = units.get(tag.unit);
      const bottom = Math.max(box.bottom - origin, was ? was.bottom : -Infinity);
      past = past || bottom > high;
      units.set(tag.unit, {
        top: Math.min(box.top - origin, was ? was.top : Infinity),
        bottom,
        line: tag.lines[0],
      });
    };
    const { parts } = parted();
    if (parts === null) {
      visit(null, add);
      return Array.from(units.values());
    }
    // Parts stack in document order, so their bottoms grow and a search by halves finds the first.
    let lo = 0;
    let hi = parts.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (parts[mid].getBoundingClientRect().bottom - origin > low) {
        hi = mid;
      } else {
        lo = mid + 1;
      }
    }
    for (let i = lo; i < parts.length && !past; i += 1) {
      visit([parts[i]], add);
    }
    // Past the last part the view names the unit whose top is greatest, which may stand above.
    for (let i = lo - 1; i >= 0 && units.size === 0; i -= 1) {
      visit([parts[i]], add);
    }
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
    // WebKit lays an empty item that held a slot out with no line until its box is built anew.
    // See notes/crates-wolf-core-src-markdown-decisions-active-range.md#hiding-in-place
    if (applied.item !== null && applied.item.isConnected) {
      const style = applied.item.getAttribute('style');
      applied.item.style.setProperty('display', 'none', 'important');
      void getComputedStyle(applied.item).display;
      if (style === null) {
        applied.item.removeAttribute('style');
      } else {
        applied.item.setAttribute('style', style);
      }
    }
    applied = { slot: null, item: null, styled: [], holders: [] };
  };
  const apply = () => {
    const key = keyOf();
    const shares = (tag) => tag.lines[0] <= range.last && tag.lines[1] >= range.first;
    const scope = partsOver(range.first, range.last);
    const active = [];
    visit(scope, (tag) => {
      if (shares(tag)) {
        active.push(tag);
      }
    });
    if (active.length === 0) {
      return;
    }
    // The range takes its first block's size as previewed, and a presented slot its rows' height.
    range.geo = geometryOf(active[0]);
    range.cell = measure(range.geo);
    if (range.rows !== undefined) {
      range.height = range.rows * range.cell.height;
    }
    const bodyBottom = docBox(document.body).bottom;
    const markers = [];
    for (const li of within(scope, 'li')) {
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
    for (const label of within(scope, LABEL)) {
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
      applied.item = head.node;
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
    // Its left edge is where its first block's text starts, and its right the content column's.
    slot.style.setProperty('margin-left', range.geo.indent + 'px');
    slot.style.setProperty('margin-right', docBox(slot).right - column().right + 'px');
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
    searched = null;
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
  const shows = (y, top, height) => y <= top && top + height <= y + window.innerHeight;
  // Where a search line's frame leaves the page from `y`: back at the record, held, or at
  // Neovim's placement and then on the cursor's row. See specs/edit-in-place-page.md#page-rules
  const searchAt = (p, cell, y) => {
    const row = p.frame.search_row;
    if (!Number.isFinite(row)) {
      return searched.y;
    }
    const top = docBox(applied.slot).top;
    const h = cell.height;
    const at = top + (p.frame.anchor + row) * h;
    const lacks = (from, to) => from < to && from < y + window.innerHeight && to > y;
    const held = p.frame.anchor + p.lines.length;
    const above = lacks(top, top + p.frame.anchor * h);
    const below = lacks(top + held * h, top + p.frame.rows * h);
    if (shows(y, at, h) && !above && !below) {
      return y;
    }
    const fit = (v) => Math.min(Math.max(v, 0), scrollMax());
    const placement = fit(Math.round(top + p.frame.anchor * h));
    if (shows(placement, at, h)) {
      return placement;
    }
    return fit(at < placement ? Math.floor(at) : Math.ceil(at + h - window.innerHeight));
  };
  const baseline = () =>
    parseFloat(getComputedStyle(document.body).getPropertyValue('--wolf-baseline'));
  const unquote = (family) => family.trim().replace(/^["']|["']$/g, '');
  // WebKit reads `error` on a face whose block period ended while it still loads, so `error` is
  // a failed load only once no font load is in progress.
  const settled = (face) =>
    face.status === 'loaded' || (face.status === 'error' && document.fonts.status !== 'loading');
  // The code face's family while a measurement finds its load unsettled, the faces it awaits,
  // and whether it awaits `document.fonts.ready` too.
  let unsettled = null;
  const awaited = new WeakSet();
  let readied = false;
  // Sends `wolfcell` once every upright face of that family has settled, so that a caller that
  // read no cell asks again. See specs/edit-in-place-page.md#the-cell
  const cellSettled = () => {
    const waits = (f) => unquote(f.family) === unsettled && f.style === 'normal' && !settled(f);
    if (unsettled !== null && !Array.from(document.fonts).some(waits)) {
      unsettled = null;
      window.dispatchEvent(new Event('wolfcell'));
    }
  };
  // `ready` can come while the font set still reads `loading`, and a face's load end after it.
  // See notes/crates-wolf-core-src-markdown-decisions-active-range.md#measuring-the-cell
  const awaitFace = (face, family) => {
    unsettled = family;
    if (!readied) {
      readied = true;
      document.fonts.ready.then(() => {
        readied = false;
        cellSettled();
      });
    }
    if (awaited.has(face)) {
      return;
    }
    awaited.add(face);
    const done = () => {
      awaited.delete(face);
      cellSettled();
    };
    face.loaded.then(done, done);
  };
  // The code face and its advance, from a probe the page keeps in the key's span, out of flow
  // and clipped, so a measurement adds no node. See specs/edit-in-place-page.md#the-cell
  let probe = null;
  const newProbe = () => {
    const holder = document.createElement('div');
    holder.className = 'wolf-src';
    const clip = 'position: absolute; top: 0; left: 0; width: 0; height: 0; overflow: hidden';
    holder.setAttribute('style', clip);
    const pre = document.createElement('pre');
    const code = document.createElement('code');
    const span = document.createElement('span');
    span.textContent = '0'.repeat(100);
    code.appendChild(span);
    // A bold character keeps the bold face in use, which a rebuild of the page's styles unloads.
    const bold = document.createElement('span');
    bold.style.setProperty('font-weight', '700');
    bold.textContent = '0';
    code.appendChild(bold);
    pre.appendChild(code);
    holder.appendChild(pre);
    return holder;
  };
  // The page's one probe, in the key's span of the body it holds: a swap moves it into the new
  // body, so a swap leaves it as a patch does. See specs/edit-in-place-page.md#the-patch
  const heldProbe = () => {
    const head = document.body.firstChild;
    if (keyOf() === null) {
      return null;
    }
    if (probe === null) {
      probe = newProbe();
    }
    if (probe.parentNode !== head) {
      head.appendChild(probe);
    }
    return probe;
  };
  // The cell at a geometry's font size on lines of its height, the body's for none, read from the
  // probe's first span at that size, which is written only when the span holds another.
  const measure = (geometry) => {
    const holder = heldProbe() ?? document.body.appendChild(newProbe());
    const code = holder.firstChild.firstChild;
    const style = getComputedStyle(code);
    const geo = geometry ?? bodyGeometry();
    const sized = code.firstChild;
    if (sized.style.getPropertyValue('font-size') !== geo.size + 'px') {
      sized.style.setProperty('font-size', geo.size + 'px');
    }
    const cell = {
      width: sized.getBoundingClientRect().width / 100,
      height: geo.line,
      family: style.fontFamily,
      size: geo.size + 'px',
      loaded: true,
    };
    if (holder !== probe) {
      holder.remove();
    }
    const first = unquote(cell.family.split(',')[0]);
    for (const face of document.fonts) {
      if (unquote(face.family) === first && face.style === 'normal' && !settled(face)) {
        cell.loaded = false;
        if (face.status === 'unloaded') {
          face.load().catch(() => {});
        }
        awaitFace(face, first);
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
  // A row's strip: `colour` over the `width` px left of the slot, out of flow.
  const stripSpan = (colour, width, cell) => {
    const span = document.createElement('span');
    span.className = 'wolf-strip';
    for (const [property, value] of [
      ['position', 'absolute'],
      ['top', '0'],
      ['left', -width + 'px'],
      ['width', width + 'px'],
      ['height', cell.height + 'px'],
      ['background-color', colour],
    ]) {
      put(span, property, value);
    }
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
      const content = column();
      place = [content.left - window.scrollX, content.right - content.left].join('|');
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
    // Rows in the range's slot paint their strip, and the window shown whole paints none.
    // See specs/edit-in-place-page.md#the-rows
    const strip = host === applied.slot && range !== null && range.geo ? range.geo.strip : 0;
    p.lines.forEach((runs, k) => {
      // A row above the range lies above the slot, where no row is drawn.
      // See specs/edit-in-place-page.md#the-rows
      if (p.frame.anchor + k < 0) {
        if (drawn.rows[k]) {
          drawn.rows[k].el.remove();
        }
        drawn.rows[k] = null;
        return;
      }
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
      const key = JSON.stringify(runs) + '|' + cell.width + '|' + cell.height + '|' + strip;
      if (row.key !== key) {
        const spans = runs.map((run) => runSpan(run, cell));
        const tail = runs[runs.length - 1];
        // The last run's colour is the line's own past its text, which a selection leaves.
        // See notes/crates-wolf-core-src-markdown-decisions-active-range-strip.md#the-strip
        if (strip > 0 && tail && tail.bg) {
          spans.push(stripSpan(tail.bg, strip, cell));
        }
        row.el.replaceChildren(...spans);
        row.key = key;
      }
    });
    for (const row of drawn.rows.splice(p.lines.length)) {
      if (row) {
        row.el.remove();
      }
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
  // See specs/page-projection.md#a-units-rendered-text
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
  // Core's latest question, its blocks by `F-L` with whether it asks the page to read each, and
  // the readings by opening comment. See specs/raw-markup-text.md#what-the-page-counts
  let question = null;
  const readings = new WeakMap();
  // A raw-markup block's reading counts while the question for the body shown leaves it out.
  // See specs/raw-markup-text.md#what-the-page-counts
  const countsRaw = (tag) =>
    question !== null && question.version === shown && !question.asks.has(tag.unit);
  const sharesRange = (tag) =>
    range !== null && tag.lines[0] <= range.last && tag.lines[1] >= range.first;
  const HIDDEN = 'script, style, template, noscript';
  // Whether a closed `details` holds a text node outside its first `summary`.
  const closedOver = (t) => {
    for (let e = t.parentElement; e !== null; e = e.parentElement) {
      if (e.tagName === 'DETAILS' && !e.open) {
        const summary = Array.from(e.children).find((c) => c.tagName === 'SUMMARY');
        if (!summary || !summary.contains(t)) {
          return true;
        }
      }
    }
    return false;
  };
  const laysOut = (t) => {
    const r = keptRange();
    r.selectNodeContents(t);
    return Array.from(r.getClientRects()).some((q) => q.width > 0 || q.height > 0);
  };
  // Whether a raw-markup block's text node is shown. See specs/raw-markup-text.md#what-the-page-reads
  const shownText = (t) =>
    counts(t) && t.parentElement.closest(HIDDEN) === null && !closedOver(t) && laysOut(t);
  const lineBox = (e) => {
    if (e.getClientRects().length === 0) {
      return false;
    }
    if (e.tagName === 'BR') {
      return true;
    }
    const d = getComputedStyle(e).display;
    return !(d.startsWith('inline') || d === 'contents' || d.startsWith('ruby') || d === 'none');
  };
  // Whether a `br` or a block's box stands between two text nodes, so a line starts at the second.
  // See specs/raw-markup-text.md#what-the-page-reads
  const breaks = (prev, t) => {
    for (let e = prev.parentElement; e !== null && !e.contains(t); e = e.parentElement) {
      if (lineBox(e)) {
        return true;
      }
    }
    const w = document.createTreeWalker(document.body, NodeFilter.SHOW_ELEMENT);
    w.currentNode = prev;
    for (let e = w.nextNode(); e && e.compareDocumentPosition(t) & Node.DOCUMENT_POSITION_FOLLOWING; e = w.nextNode()) {
      if (lineBox(e)) {
        return true;
      }
    }
    return false;
  };
  const keepsSpace = (t) => {
    const s = getComputedStyle(t.parentElement);
    return (
      ['pre', 'pre-wrap', 'break-spaces'].includes(s.whiteSpace) ||
      ['preserve', 'break-spaces'].includes(s.whiteSpaceCollapse)
    );
  };
  // A raw-markup block's shown text nodes among the nodes `formOf` bounds, and its answer.
  const readBlock = (tag, key) => {
    const isEnd = formEnd(tag, key);
    const nodes = [];
    for (let n = tag.node.nextSibling; n && !isEnd(n) && !holdsOther(n, tag.unit); n = n.nextSibling) {
      if (n.nodeType === Node.TEXT_NODE) {
        if (shownText(n)) {
          nodes.push(n);
        }
        continue;
      }
      const walker = document.createTreeWalker(n, NodeFilter.SHOW_TEXT);
      for (let t = walker.nextNode(); t; t = walker.nextNode()) {
        if (shownText(t)) {
          nodes.push(t);
        }
      }
    }
    const answer = nodes.map((t, i) => [t.data, i === 0 || breaks(nodes[i - 1], t), keepsSpace(t)]);
    return { nodes, answer };
  };
  // A reading holds while its nodes do, and a block that shares a line with the range is not read.
  // See specs/raw-markup-text.md#what-the-page-counts
  const readingOf = (tag, key) => {
    const kept = readings.get(tag.node);
    if (kept !== undefined && kept.nodes.every((n) => n.isConnected)) {
      return kept;
    }
    if (sharesRange(tag)) {
      return null;
    }
    const fresh = readBlock(tag, key);
    readings.set(tag.node, fresh);
    return fresh;
  };
  // The text nodes of each unit `wanted` names in `scope`'s parts, in document order, by `F-L`.
  const unitTexts = (wanted, scope) => {
    const key = keyOf();
    const texts = new Map();
    visit(scope, (tag) => {
      if (!wanted.has(tag.unit)) {
        return;
      }
      if (tag.kind === 'raw') {
        const reading = countsRaw(tag) ? readingOf(tag, key) : null;
        if (reading !== null) {
          const nodes = texts.get(tag.unit) ?? [];
          texts.set(tag.unit, nodes);
          for (const n of reading.nodes) {
            nodes.push(n);
          }
        }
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
  // A static range over bytes `start` to `end` of the text of `nodes`, or null past its end.
  const rangeOver = (nodes, start, end) => {
    let at = 0;
    let from = null;
    let offset = 0;
    for (const node of nodes) {
      const len = utf8Bytes(node.data);
      if (from === null && start < at + len) {
        from = node;
        offset = indexOf(node.data, start - at).i;
      }
      if (from !== null && end <= at + len) {
        return new StaticRange({
          startContainer: from,
          startOffset: offset,
          endContainer: node,
          endOffset: indexOf(node.data, end - at).i,
        });
      }
      at += len;
    }
    return null;
  };
  // The parts that hold the units `wanted` names, each found by halves, or null for a body whose
  // children are not all parts.
  const partsHolding = (wanted) => {
    const found = new Set();
    for (const unit of wanted) {
      const [first, last] = unit.split('-').map(Number);
      const parts = partsOver(first, last);
      if (parts === null) {
        return null;
      }
      parts.forEach((part) => found.add(part));
    }
    return Array.from(found);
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
    const texts = unitTexts(wanted, partsHolding(wanted));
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
  // The parts whose boxes reach between `low` and `high` in the document's coordinates, by halves
  // over their boxes, or null for a body whose children are not all parts.
  const partsBetween = (low, high) => {
    const { parts } = parted();
    if (parts === null) {
      return null;
    }
    const origin = docTop().top;
    let lo = 0;
    let hi = parts.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (parts[mid].getBoundingClientRect().bottom - origin > low) {
        hi = mid;
      } else {
        lo = mid + 1;
      }
    }
    const out = [];
    for (let i = lo; i < parts.length; i += 1) {
      if (parts[i].getBoundingClientRect().top - origin >= high) {
        break;
      }
      out.push(parts[i]);
    }
    return out;
  };
  // The caret before the character at byte `offset` of the text of `nodes`, or after the last
  // one when `offset` is the text's length, as `{node, index}`, or null past its end.
  const caretIn = (nodes, offset) => {
    let at = 0;
    for (const node of nodes) {
      const len = utf8Bytes(node.data);
      if (offset < at + len) {
        return { node, index: indexOf(node.data, offset - at).i };
      }
      at += len;
    }
    const tail = nodes[nodes.length - 1];
    return tail && offset === at ? { node: tail, index: tail.data.length } : null;
  };
  const dropMarks = (at) => {
    if (marks.layer !== null) {
      marks.layer.remove();
    }
    marks = { layer: null, at };
  };
  // Draws a marker at each point of the kept string near the viewport, in the key's span.
  // See specs/page-search.md#a-match-with-no-rendered-text
  const mark = () => {
    const points = [];
    if (paints !== null && shown !== null && paints.version === shown) {
      for (const set of paints.sets) {
        for (const point of Array.isArray(set.points) ? set.points : []) {
          points.push(point);
        }
      }
    }
    const head = document.body ? document.body.firstChild : null;
    if (points.length === 0 || keyOf() === null) {
      dropMarks(null);
      return;
    }
    const y = Math.round(window.scrollY);
    const h = window.innerHeight;
    const scope = partsBetween(y - h, y + 2 * h);
    const shares = (first, last) => range !== null && first <= range.last && last >= range.first;
    const wanted = new Set();
    const chosen = [];
    const seen = new Set();
    for (const [first, last, offset, from, to] of points) {
      const at = first + '-' + last + ' ' + offset;
      if (shares(first, last) || shares(from, to) || seen.has(at)) {
        continue;
      }
      seen.add(at);
      wanted.add(first + '-' + last);
      chosen.push({ unit: first + '-' + last, offset, at });
    }
    const texts = chosen.length === 0 ? new Map() : unitTexts(wanted, scope);
    const carets = [];
    for (const c of chosen) {
      const nodes = texts.get(c.unit);
      const caret = nodes ? caretIn(nodes, c.offset) : null;
      if (caret !== null) {
        carets.push({ ...c, ...caret });
      }
    }
    if (carets.length === 0) {
      dropMarks(y);
      return;
    }
    let layer = marks.layer;
    if (layer === null || layer.parentNode !== head) {
      dropMarks(y);
      layer = document.createElement('div');
      layer.className = 'wolf-marks';
      for (const [property, value] of [
        ['position', 'absolute'],
        ['top', '0'],
        ['left', '0'],
        ['width', '100%'],
        ['height', '0'],
        ['margin', '0'],
        ['padding', '0'],
        ['border', '0'],
        ['overflow-x', 'clip'],
        ['visibility', 'visible'],
        ['pointer-events', 'none'],
        ['z-index', '-1'],
      ]) {
        layer.style.setProperty(property, value);
      }
      head.appendChild(layer);
    }
    // Every box is read before any marker is written, so the reads lay the page out once.
    const origin = layer.getBoundingClientRect();
    const r = keptRange();
    const boxes = [];
    for (const c of carets) {
      r.setStart(c.node, c.index);
      r.collapse(true);
      const rect = r.getClientRects()[0];
      if (rect) {
        const em = parseFloat(getComputedStyle(c.node.parentElement).fontSize);
        boxes.push({ at: c.at, rect, em });
      }
    }
    if (boxes.length === 0) {
      dropMarks(y);
      return;
    }
    const frag = document.createDocumentFragment();
    for (const b of boxes) {
      const el = document.createElement('div');
      el.className = 'wolf-mark';
      el.setAttribute('data-wolf-at', b.at);
      for (const [property, value] of [
        ['position', 'absolute'],
        ['left', b.rect.left - origin.left + 'px'],
        ['top', b.rect.top - origin.top + 'px'],
        ['width', b.em + 'px'],
        ['height', b.rect.height + 'px'],
      ]) {
        el.style.setProperty(property, value);
      }
      frag.appendChild(el);
    }
    layer.replaceChildren(frag);
    marks = { layer, at: y };
  };
  // A scroll of half a viewport from where the markers stand, or a resize, places them again.
  // See specs/page-search.md#a-match-with-no-rendered-text
  window.addEventListener(
    'scroll',
    () => {
      if (marks.at !== null && Math.abs(window.scrollY - marks.at) > window.innerHeight / 2) {
        mark();
      }
    },
    { passive: true },
  );
  window.addEventListener('resize', () => {
    if (marks.at !== null) {
      mark();
    }
  });
  // The forms of the tags outside the range in `scope`'s parts, each with where the point lies
  // against it, and the rendered text of their units.
  const formsAt = (scope, node, index) => {
    const key = keyOf();
    const forms = [];
    visit(scope, (tag) => {
      if (outside(tag)) {
        const form = formOf(tag, key);
        const holds = form.isPointInRange(node, index);
        forms.push({ tag, holds, cmp: form.comparePoint(node, index) });
      }
    });
    const texts = unitTexts(new Set(forms.map((f) => f.tag.unit)), scope);
    const bytes = (unit) => (texts.get(unit) || []).reduce((n, t) => n + utf8Bytes(t.data), 0);
    return { forms, texts, bytes };
  };
  // The index of the part that holds a point or follows it, or null for a point outside the body.
  const partAt = (at, node, index) => {
    let child = node === document.body ? document.body.childNodes[index] : node;
    while (child && child.parentNode !== document.body) {
      child = child.parentNode;
    }
    if (node !== document.body && !child) {
      return null;
    }
    return child ? at.get(child) ?? 0 : at.size;
  };

  // Whether a frame drawn at other columns than its slot fits said the user acted, which the
  // resized grid's frame takes over. See specs/edit-in-place-page.md#page-rules
  let carried = false;
  // The columns `metrics()` last answered, the grid a front-end last learned of.
  let answered = null;
  const columnsAt = (cell, left) =>
    Math.max(1, Math.floor((column().right - left) / cell.width + 1e-6));
  // Sends `wolfgrid` when the columns that fit the slot are not those last answered.
  // See specs/edit-in-place.md#the-panes-grid
  const announce = () => {
    const was = answered;
    const m = window.__wolfInPlace.metrics();
    if (m !== null && m.columns !== was) {
      window.dispatchEvent(new Event('wolfgrid'));
    }
  };
  // The geometry and left edge of the slot a range would take, read with no slot placed for it,
  // or null when the range shares a line with no unit. See specs/edit-in-place-page.md#the-cell
  const slotFor = (first, last) => {
    let head = null;
    visit(partsOver(first, last), (tag) => {
      if (tag.lines[0] <= last && tag.lines[1] >= first) {
        head = tag;
        return false;
      }
      return true;
    });
    if (head === null) {
      return null;
    }
    const geo = geometryOf(head);
    const host = head.kind === 'item' ? head.node : head.node.parentElement;
    const s = getComputedStyle(host);
    const left = docBox(host).left + px(s.borderLeftWidth) + px(s.paddingLeft) + geo.indent;
    return { geo, left };
  };
  // The presentation `present()` holds back with its bound's timer, and the one the bound drew.
  // See specs/edit-in-place-page.md#page-rules
  let waiting = null;
  let lapsed = null;
  const dropWaiting = () => {
    if (waiting !== null) {
      clearTimeout(waiting.timer);
      waiting = null;
    }
  };
  // Whether `p` is held back, as it names another range at columns that range's slot would not
  // fit; a swap or a patch leaves no slot, so the range that stands is first applied again.
  const holdsBack = (p, y) => {
    const f = p.frame;
    if (p === lapsed || f.whole || presented === null || range === null || !(f.columns > 0)) {
      return false;
    }
    if (range.first === f.first && range.last === f.last) {
      return false;
    }
    const want = slotFor(f.first, f.last);
    const cell = want === null ? null : measure(want.geo);
    if (cell === null || !cell.loaded || columnsAt(cell, want.left) === f.columns) {
      return false;
    }
    if (!(applied.slot && applied.slot.isConnected)) {
      window.__wolfInPlace.reapply(y);
      if (!applied.slot) {
        return false;
      }
    }
    if (waiting === null) {
      waiting = { p, timer: setTimeout(lapse, HOLD_MS) };
    } else {
      waiting.p = p;
    }
    announce();
    return true;
  };
  // The bound passed since the page first held a presentation back, so it draws the latest.
  const lapse = () => {
    lapsed = waiting.p;
    waiting = null;
    window.__wolfInPlace.present(lapsed);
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
      dropWaiting();
      dropRows();
      if (same) {
        range.height = height;
        range.rows = undefined;
        applied.slot.style.setProperty('height', height + 'px');
      } else {
        release();
        range = { first, last, height };
        apply();
      }
      repaint();
      // With no cursor, the row a slot taller than the viewport shows is its first, a cell tall.
      settle(y, { top: 0, bottom: (range.cell ?? measure(null)).height });
      mark();
    },
    deactivate() {
      const y = Math.round(window.scrollY);
      dropWaiting();
      dropRows();
      release();
      range = null;
      repaint();
      settle(y, null);
      mark();
    },
    swap(html, version) {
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
      parted();
      heldProbe();
      held = Number.isFinite(version) ? version : null;
      shown = null;
      repaint();
      mark();
      return true;
    },
    patch(p) {
      // A patch for another body, or one the body's children do not fit, changes nothing.
      // See specs/edit-in-place-page.md#the-patch
      const fits = p !== null && Array.isArray(p.replace) && Array.isArray(p.moves);
      if (!document.body || held === null || !fits || p.from !== held) {
        return false;
      }
      const { parts } = parted();
      if (parts === null || parts.length !== p.parts) {
        return false;
      }
      const key = keyOf();
      const n = parts.length;
      const runs = [];
      let end = 0;
      for (const run of p.replace) {
        if (run.at < end || run.at + run.count > n) {
          return false;
        }
        const nodes = run.html === '' ? [] : parsedRun(run.html);
        if (!nodes.every((node) => isPart(node, key))) {
          return false;
        }
        runs.push({ at: run.at, count: run.count, nodes });
        end = run.at + run.count;
      }
      end = 0;
      for (const move of p.moves) {
        if (move.at < end || move.count < 1 || move.at + move.count > n) {
          return false;
        }
        end = move.at + move.count;
      }
      release();
      for (const move of p.moves) {
        for (let i = move.at; i < move.at + move.count; i += 1) {
          moveLines(parts[i], move.by, key);
        }
      }
      const next = [];
      let i = 0;
      for (const run of runs) {
        while (i < run.at) {
          next.push(parts[i]);
          i += 1;
        }
        const frag = document.createDocumentFragment();
        for (const node of run.nodes) {
          frag.appendChild(node);
          next.push(node);
        }
        document.body.insertBefore(frag, run.at < n ? parts[run.at] : null);
        for (let k = 0; k < run.count; k += 1) {
          parts[i].remove();
          i += 1;
        }
      }
      while (i < n) {
        next.push(parts[i]);
        i += 1;
      }
      // The index follows the change, so no later call reads every child again.
      watcher.takeRecords();
      index = { parts: next, at: new Map(next.map((part, k) => [part, k])), lines: [] };
      held = p.to;
      shown = null;
      repaint();
      mark();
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
      mark();
    },
    present(p, at) {
      const y = Math.round(Number.isFinite(at) ? at : window.scrollY);
      shown = p.frame.version;
      if (holdsBack(p, y)) {
        return;
      }
      lapsed = null;
      dropWaiting();
      const before = presented;
      presented = p;
      if (p.frame.whole) {
        searched = null;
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
          draw(p, measure(range !== null && range.geo ? range.geo : null), whole.slot);
        }
        if (painted.key !== paintKey()) {
          repaint();
        }
        settle(y, null);
        mark();
        return;
      }
      const turned = whole;
      dropWhole();
      // A search line's first frame records where the page stood, which its landing reads.
      const record = turned ?? searched;
      searched = p.frame.search ? (searched ?? { y }) : null;
      const { first, last } = p.frame;
      const same =
        range !== null &&
        range.first === first &&
        range.last === last &&
        applied.slot !== null &&
        applied.slot.isConnected;
      if (same) {
        range.rows = p.frame.rows;
        range.cell = measure(range.geo);
        const height = range.rows * range.cell.height;
        if (range.height !== height) {
          range.height = height;
          applied.slot.style.setProperty('height', height + 'px');
        }
      } else {
        release();
        range = { first, last, rows: p.frame.rows, height: 0 };
        apply();
        if (applied.slot === null) {
          dropRows();
        }
      }
      const cell = range.cell ?? measure(null);
      // A frame wrapped at other columns than its slot fits passes its act on, so the resized
      // grid's frame follows the cursor. See specs/edit-in-place-page.md#page-rules
      const fits =
        applied.slot === null ||
        !(p.frame.columns > 0) ||
        columnsAt(cell, docBox(applied.slot).left) === p.frame.columns;
      const acted = before === null || before.frame.act !== p.frame.act || carried;
      carried = acted && !fits;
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
      // A search line's landing goes back to where the page stood, holds while the cursor's row
      // shows, or puts it where Neovim's view drew it. See specs/edit-in-place-page.md#page-rules
      const landFell = before !== null && p.frame.land.seq < before.frame.land.seq;
      const landed = before !== null && p.frame.land.seq > (landFell ? 0 : before.frame.land.seq);
      if (landed && p.frame.land.row === null) {
        target = record !== null ? record.y : y;
      } else if (landed && p.cursor && applied.slot) {
        const rowTop = docBox(applied.slot).top + (p.frame.anchor + p.cursor.row) * cell.height;
        if (turned !== null || !shows(clamp(y), rowTop, cell.height)) {
          target = clamp(Math.round(rowTop - p.frame.land.row * cell.height));
        }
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
      // A search line's frame stands where Neovim's view puts its rows, and its stale cursor
      // follows nothing. See specs/edit-in-place-page.md#page-rules
      if (p.frame.search && applied.slot) {
        // A search frame that lands follows a line whose landing went undrawn, so it records
        // where that landing leaves the page. See specs/edit-in-place-page.md#page-rules
        if (landed) {
          searched = { y: clamp(target) };
        }
        settle(searchAt(p, cell, clamp(target)), null);
        mark();
        announce();
        return;
      }
      // Only a presentation that says the user acted, or lands, follows the cursor, a landing by
      // its row alone, and none after an alignment.
      const follows = (acted || landed) && !aligned;
      const row = p.cursor && follows
        ? (p.frame.anchor + p.cursor.row) * cell.height
        : null;
      settle(target, row === null ? null : { top: row, bottom: row + cell.height, alone: landed });
      mark();
      announce();
    },
    metrics() {
      // The cell and columns of the slot a held-back presentation's range takes, else of the one
      // that stands, else of the content column. See specs/edit-in-place-page.md#the-cell
      const stands = applied.slot !== null && applied.slot.isConnected;
      const want = waiting === null ? null : slotFor(waiting.p.frame.first, waiting.p.frame.last);
      const standing = stands && range !== null && range.geo ? range.geo : null;
      const geo = want !== null ? want.geo : standing;
      const cell = measure(geo);
      if (!cell.loaded) {
        return null;
      }
      const left =
        want !== null ? want.left : geo !== null ? docBox(applied.slot).left : column().left;
      answered = columnsAt(cell, left);
      return {
        width: cell.width,
        height: cell.height,
        columns: answered,
        rows: Math.ceil(window.innerHeight / bodyGeometry().line) + OVERSCAN_ROWS,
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
      const low = scrolled - n * h;
      const units = unitBoxes(low, low + 3 * n * h);
      const boxes = [{ top: slot.top, bottom: slot.bottom, line: null }, ...units];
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
      const content = column();
      const left = content.left - window.scrollX;
      const right = content.right - window.scrollX;
      // A caret function shifts a point in the root's margin, so one beside the column is taken at
      // its nearer edge. See notes/edit-in-place-measurements.md#clicks
      const px = Math.min(Math.max(x, left), right - 0.5);
      const standing = applied.slot !== null && applied.slot.isConnected && drawn.cell !== null;
      const slot = standing ? applied.slot.getBoundingClientRect() : null;
      // A point left of the slot, in its block's indent, is on its row's first cell.
      if (slot !== null && y >= slot.top && y < slot.bottom) {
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
      // The engine's caret names the part to read first; the parts after and before it are read
      // only while none holds a unit with rendered text. See specs/edit-in-place-page.md#active-range
      const { parts, at } = parted();
      const k = parts === null ? null : partAt(at, node, index);
      const count = k === null ? 1 : parts.length;
      const scopeAt = (i) => (k === null ? null : [parts[i]]);
      const start = k === null ? 0 : k;
      let read = start < count ? formsAt(scopeAt(start), node, index) : null;
      // The innermost form holding the position, as a nested item's comes after its parent's.
      const holding = read && read.forms.filter((f) => f.holds).pop();
      let unit = null;
      let offset = 0;
      if (holding) {
        unit = holding.tag;
        const nodes = read.texts.get(unit.unit) || [];
        const point = keptRange();
        point.setStart(node, index);
        point.collapse(true);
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
      let next = null;
      for (let i = start; !holding && next === null && i < count; i += 1) {
        const r = i === start ? read : formsAt(scopeAt(i), node, index);
        next = r.forms.find((f) => f.cmp < 0 && r.bytes(f.tag.unit) > 0) || null;
        read = next === null ? read : r;
      }
      if (next !== null) {
        unit = next.tag;
      } else if (!holding) {
        let prior = null;
        for (let i = Math.min(start, count - 1); prior === null && i >= 0; i -= 1) {
          const r = i === start ? read : formsAt(scopeAt(i), node, index);
          const found = r.forms.filter((f) => f.cmp > 0 && r.bytes(f.tag.unit) > 0);
          prior = found.length === 0 ? null : found[found.length - 1];
          read = prior === null ? read : r;
        }
        if (prior === null) {
          return null;
        }
        unit = prior.tag;
        offset = read.bytes(unit.unit);
      }
      const [first, last] = unit.lines;
      const link = (node.nodeType === Node.TEXT_NODE ? node.parentElement : node).closest('a[href]') !== null;
      const boxes = read.forms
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
      mark();
    },
    read(q, v) {
      shown = Number.isFinite(v) ? v : null;
      let parsed = null;
      try {
        parsed = typeof q === 'string' ? JSON.parse(q) : q;
      } catch (e) {
        parsed = null;
      }
      const fits = parsed !== null && Number.isFinite(parsed.version) && Array.isArray(parsed.asks);
      const asks = fits ? parsed.asks.filter((a) => Array.isArray(a) && a.length === 3) : [];
      question = fits
        ? { version: parsed.version, asks: new Map(asks.map(([f, l, r]) => [f + '-' + l, r === true])) }
        : null;
      // Every block the question asks to read is answered, from its reading when one holds.
      // See specs/raw-markup-text.md#the-answer
      const blocks = [];
      const key = keyOf();
      if (question !== null && question.version === shown && key !== null) {
        const wanted = new Set();
        for (const [unit, asked] of question.asks) {
          if (asked) {
            wanted.add(unit);
          }
        }
        visit(wanted.size === 0 ? [] : partsHolding(wanted), (tag) => {
          if (tag.kind !== 'raw' || !wanted.has(tag.unit) || sharesRange(tag)) {
            return;
          }
          wanted.delete(tag.unit);
          const reading = readingOf(tag, key);
          if (reading !== null) {
            blocks.push([tag.lines[0], tag.lines[1], reading.answer]);
          }
        });
      }
      repaint();
      mark();
      return blocks.length === 0 ? null : JSON.stringify({ version: question.version, blocks });
    },
  };

  // A preview's page logic: its keys' scrolls, its scratch's cursor followed, and its view.
  // See specs/preview-navigation.md#the-cursor-and-the-page
  let pagered = null;
  // The scroll position a search line's presentation recorded, or null for none.
  // See specs/preview-navigation.md#a-search-line
  let openedAt = null;
  // The box the kept range lays out from `from` at `start` to `to` at `end`, in the document's
  // coordinates, as `{top, bottom}`, or null for none. A line feed's box has no width.
  const boxOver = (from, start, to, end) => {
    const r = keptRange();
    r.setStart(from, start);
    r.setEnd(to, end);
    const rects = Array.from(r.getClientRects()).filter((q) => q.height > 0);
    if (rects.length === 0) {
      return null;
    }
    const origin = docTop().top;
    return {
      top: Math.min(...rects.map((q) => q.top)) - origin,
      bottom: Math.max(...rects.map((q) => q.bottom)) - origin,
    };
  };
  // The box of a place, `[first, last, start, end]`: bytes of the rendered text of a unit.
  const placeBox = (place) => {
    if (!Array.isArray(place) || place.length !== 4) {
      return null;
    }
    const [first, last, start, end] = place;
    const unit = first + '-' + last;
    const nodes = unitTexts(new Set([unit]), partsOver(first, last)).get(unit);
    const r = nodes ? rangeOver(nodes, start, end) : null;
    return r && boxOver(r.startContainer, r.startOffset, r.endContainer, r.endOffset);
  };
  // The characters of a unit's text nodes by UTF-16 index, each found by halves over the nodes.
  const charsOf = (nodes) => {
    const starts = [];
    let total = 0;
    for (const n of nodes) {
      starts.push(total);
      total += n.data.length;
    }
    const locate = (k) => {
      let lo = 0;
      let hi = nodes.length - 1;
      while (lo < hi) {
        const mid = (lo + hi + 1) >> 1;
        if (starts[mid] <= k) {
          lo = mid;
        } else {
          hi = mid - 1;
        }
      }
      const node = nodes[lo];
      let index = k - starts[lo];
      const unit = node.data.charCodeAt(index);
      if (index > 0 && unit >= 0xdc00 && unit <= 0xdfff) {
        index -= 1;
      }
      return { node, index };
    };
    const boxAt = (k) => {
      const { node, index } = locate(k);
      const wide = node.data.codePointAt(index) > 0xffff;
      return boxOver(node, index, node, index + (wide ? 2 : 1));
    };
    // The character nearest `k` that lays out a box, after it or else before it, as `{k, box}`.
    const near = (k) => {
      for (let j = k; j < total; j += 1) {
        const box = boxAt(j);
        if (box !== null) {
          return { k: j, box };
        }
      }
      for (let j = k - 1; j >= 0; j -= 1) {
        const box = boxAt(j);
        if (box !== null) {
          return { k: j, box };
        }
      }
      return null;
    };
    const bytesAt = (k) => {
      const { node, index } = locate(k);
      let bytes = 0;
      for (const n of nodes) {
        if (n === node) {
          break;
        }
        bytes += utf8Bytes(n.data);
      }
      return bytes + utf8Bytes(node.data.slice(0, index));
    };
    return { total, near, bytesAt };
  };
  // The units of `scope`'s parts that have rendered text, in document order, as `{lines, chars}`.
  const textUnits = (scope) => {
    const order = [];
    const wanted = new Set();
    visit(scope, (tag) => {
      if ((tag.kind !== 'raw' || countsRaw(tag)) && !wanted.has(tag.unit)) {
        wanted.add(tag.unit);
        order.push(tag);
      }
    });
    const texts = unitTexts(wanted, scope);
    return order
      .map((tag) => ({ lines: tag.lines, chars: charsOf(texts.get(tag.unit) || []) }))
      .filter((u) => u.chars.total > 0);
  };

  window.__wolfPager = {
    present(p) {
      const before = pagered;
      pagered = p;
      if (before === null) {
        if (p.search) {
          openedAt = Math.round(window.scrollY);
        }
        return;
      }
      const start = Math.round(window.scrollY);
      const cell = baseline();
      const height = window.innerHeight;
      const n = Math.max(1, Math.floor(height / cell));
      const half = Math.floor(n / 2);
      const page = Math.max(n - 2, 1);
      const clamp = (v) => Math.min(Math.max(v, 0), scrollMax());
      let box;
      const place = () => {
        if (box === undefined) {
          box = placeBox(p.place);
        }
        return box;
      };
      // Counts below the recorded ones are a restarted Neovim's, which count from 0.
      const s = p.scroll;
      const fell = s.seq < before.scroll.seq;
      const was = fell ? { seq: 0, cells: 0, halves: 0, pages: 0, align: 0 } : before.scroll;
      let y = start;
      let aligned = false;
      if (s.seq > was.seq) {
        const realigned = s.align > was.align;
        const b = realigned ? place() : null;
        if (realigned) {
          aligned = true;
        }
        if (b !== null && s.to === 'top') {
          y = clamp(Math.floor(b.top));
        } else if (b !== null && s.to === 'middle') {
          y = clamp(Math.round((b.top + b.bottom - height) / 2));
        } else if (b !== null && s.to === 'bottom') {
          y = clamp(Math.ceil(b.bottom - height));
        }
        const base = realigned ? { cells: 0, halves: 0, pages: 0 } : was;
        const steps = (s.halves - base.halves) * half + (s.pages - base.pages) * page;
        y = clamp(Math.round(y + (s.cells - base.cells + steps) * cell));
      }
      const follow = (from) => {
        const b = p.edge === null ? place() : null;
        if (p.edge === 'top') {
          return 0;
        }
        if (p.edge === 'end') {
          return scrollMax();
        }
        if (b === null || (b.top >= from && b.bottom <= from + height)) {
          return from;
        }
        // Neovim's rule for a cursor that left its window, in cells of the viewport.
        // See notes/preview-navigation-measurements-scroll.md#neovims-scroll-rule
        const centre = Math.round((b.top + b.bottom - height) / 2);
        if (b.top < from) {
          const above = Math.ceil((from - b.top) / cell);
          return clamp(above < Math.max(half - 1, 2) ? Math.floor(b.top) : centre);
        }
        const below = Math.ceil((b.bottom - from - height) / cell);
        return clamp(below <= Math.ceil(n / 2) ? Math.ceil(b.bottom - height) : centre);
      };
      // A landing below the recorded count is a restarted Neovim's, as for the scroll counts.
      const land = p.land || { seq: 0, back: false };
      const landBefore = before.land || { seq: 0, back: false };
      if (land.seq > landBefore.seq || (land.seq < landBefore.seq && land.seq > 0)) {
        if (land.back && openedAt !== null) {
          y = openedAt;
        }
        openedAt = null;
      }
      const followed = p.follow > before.follow || (p.follow < before.follow && p.follow > 0);
      if (followed && !aligned) {
        y = follow(y);
      }
      if (p.search) {
        if (openedAt === null) {
          openedAt = y;
        }
        y = p.search.back ? openedAt : follow(y);
      }
      if (y !== start) {
        window.scrollTo(Math.round(window.scrollX), y);
      }
    },
    view() {
      if (keyOf() === null || (pagered !== null && pagered.search)) {
        return null;
      }
      const y = -docTop().top;
      const height = window.innerHeight;
      const shown = (r) => r !== null && r.box.top >= y && r.box.bottom <= y + height;
      const { parts } = parted();
      // The viewport's parts, from the first whose bottom passes its top, found by halves.
      let lo = 0;
      let hi = 0;
      if (parts !== null) {
        const origin = docTop().top;
        hi = parts.length;
        while (lo < hi) {
          const mid = (lo + hi) >> 1;
          if (parts[mid].getBoundingClientRect().bottom - origin > y) {
            hi = mid;
          } else {
            lo = mid + 1;
          }
        }
        hi = lo;
        while (hi < parts.length && parts[hi].getBoundingClientRect().top - origin < y + height) {
          hi += 1;
        }
      }
      const units = textUnits(parts === null ? null : parts.slice(lo, hi));
      const at = (u, k) => [u.lines[0], u.lines[1], u.chars.bytesAt(k)];
      let first = null;
      for (const u of units) {
        let a = 0;
        let b = u.chars.total;
        while (a < b) {
          const mid = (a + b) >> 1;
          const r = u.chars.near(mid);
          if (r !== null && r.box.top >= y) {
            b = mid;
          } else {
            a = mid + 1;
          }
        }
        const r = a < u.chars.total ? u.chars.near(a) : null;
        if (shown(r)) {
          first = at(u, r.k);
          break;
        }
      }
      let last = null;
      for (let i = units.length - 1; first !== null && i >= 0 && last === null; i -= 1) {
        const u = units[i];
        let a = -1;
        let b = u.chars.total - 1;
        while (a < b) {
          const mid = (a + b + 1) >> 1;
          const r = u.chars.near(mid);
          if (r !== null && r.box.bottom <= y + height) {
            a = mid;
          } else {
            b = mid - 1;
          }
        }
        const r = a >= 0 ? u.chars.near(a) : null;
        if (shown(r)) {
          last = at(u, r.k);
        }
      }
      if (first !== null && last !== null) {
        return JSON.stringify({ first, last });
      }
      // With no character wholly in view, the next unit below the viewport's top, else the last.
      let unit = units.find((u) => {
        const r = u.chars.near(0);
        return r !== null && r.box.top >= y;
      });
      for (let i = hi; unit === undefined && parts !== null && i < parts.length; i += 1) {
        unit = textUnits([parts[i]])[0];
      }
      unit = unit ?? units[units.length - 1];
      for (let i = lo - 1; unit === undefined && parts !== null && i >= 0; i -= 1) {
        unit = textUnits([parts[i]]).pop();
      }
      if (unit === undefined) {
        return null;
      }
      return JSON.stringify({ first: at(unit, 0), last: at(unit, unit.chars.total - 1) });
    },
    paint(s, v) {
      shown = Number.isFinite(v) ? v : null;
      window.__wolfInPlace.paint(s);
    },
  };
})();
"##
);
