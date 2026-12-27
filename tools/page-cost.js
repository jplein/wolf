// The page-cost scenario, which tools/page-cost.sh runs as its first step, after previewPatch: it
// defines the groups later steps run through window.__wolfPageCost(name), and answers the shape.
const W = window.__wolfInPlace;
const RUNS = 5;
const LOOP = 20;
const ROWS = 8;
const LABEL = 48;
const html = document.body.innerHTML;
const layout = () => document.documentElement.scrollHeight;
const clock = (f) => {
  const start = performance.now();
  f();
  return performance.now() - start;
};
const timed = (f) => clock(() => {
  f();
  layout();
});
const units = Array.from(document.querySelectorAll('p[data-wolf-unit]'), (el) => {
  const [first, last] = el.getAttribute('data-wolf-unit').split(' ')[0].split('-').map(Number);
  return { first, last };
});
if (units.length < 8) {
  throw new Error('page-cost.js: the page holds ' + units.length + ' paragraphs, under 8');
}
const pick = (k) => units[Math.min(Math.max(k, 1), units.length - 2)];
// The first paragraph from the middle on whose neighbours are paragraphs a blank line away.
const middle = (() => {
  for (let k = Math.floor(units.length / 2); k < units.length - 1; k += 1) {
    if (units[k - 1].last + 2 === units[k].first && units[k].last + 2 === units[k + 1].first) {
      return k;
    }
  }
  return Math.floor(units.length / 2);
})();
const mid = units[middle];
const top = pick(5);
const run = (text) => ({ col: 0, cells: text.length, text, fg: null, bg: null, sp: null,
  bold: false, italic: false, underline: false, undercurl: false, strikethrough: false });
let act = 0;
let land = 0;
let version = 1;
// A presentation of unit u as specs/edit-in-place-page.md#the-presentation gives it.
const pres = (u, rows, typed, extra) => ({
  frame: { version, first: u.first, last: u.last, rows, anchor: 0, act,
    scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 },
    whole: false, land: { seq: land, row: null }, ...extra },
  lines: Array.from({ length: rows }, (_, k) =>
    [run((k === 0 ? typed : '') + 'row ' + k + ' of the raw source')]),
  cursor: { row: 0, col: typed.length, shape: 'Block', percentage: 100, text: 'r', bold: false,
    italic: false, fill: null, glyph: null },
  focused: true,
});
const show = (u, rows) => {
  act += 1;
  W.present(pres(u, rows, ''), window.scrollY);
  window.scrollTo(0, Math.round(W.slot().top - 200));
  layout();
};
const node = (u) => document.querySelector('p[data-wolf-unit^="' + u.first + '-' + u.last + ' "]');
const parsed = (markup) => {
  const t = document.createElement('template');
  t.innerHTML = markup;
  return t.content.firstElementChild;
};
const halved = (el) => {
  const copy = el.cloneNode(true);
  let keep = Math.floor(copy.textContent.length / 2);
  const walk = document.createTreeWalker(copy, NodeFilter.SHOW_TEXT);
  const texts = [];
  while (walk.nextNode()) {
    texts.push(walk.currentNode);
  }
  for (const t of texts) {
    const n = Math.min(keep, t.data.length);
    t.data = t.data.slice(0, n);
    keep -= n;
  }
  return copy;
};
const fixed = (ms) => ms.toFixed(1).padStart(10);
// Runs once untimed, then RUNS times, and answers a line per label: its best and median time.
const samples = (once, labels) => {
  once();
  const taken = labels.map(() => []);
  for (let r = 0; r < RUNS; r += 1) {
    once().forEach((ms, k) => taken[k].push(ms));
  }
  return labels.map((label, k) => {
    const sorted = taken[k].slice().sort((a, b) => a - b);
    return label.padEnd(LABEL) + fixed(sorted[0]) + fixed(sorted[Math.floor(RUNS / 2)]);
  }).join('\n');
};
const groups = {
  swap() {
    W.deactivate();
    return samples(() => {
      layout();
      return [clock(() => W.swap(html)), clock(layout)];
    }, ['swap() of the whole body', 'the layout after the swap']);
  },
  frame() {
    show(mid, ROWS);
    return samples(() => {
      version += 1;
      const y = window.scrollY;
      const script = clock(() => {
        W.swap(html);
        W.present(pres(mid, ROWS, ''), y);
      });
      return [script, clock(layout)];
    }, ['a new body: swap() and present()', 'a new body: the layout after them']);
  },
  // The paragraph near the top edited by a patch of its part, and that split in two with the lines
  // of every later part moved, each over a fresh swap; the body goes back after, for later groups.
  patch() {
    W.deactivate();
    W.swap(html, version);
    const parts = Array.from(document.body.children).slice(1);
    const k = parts.findIndex((part) => part.contains(node(top)));
    const edited = parts[k].outerHTML.replace(/(<p [^>]*>)/, '$1x');
    const runs = [
      { replace: [{ at: k, count: 1, html: edited }], moves: [] },
      {
        replace: [{ at: k, count: 1, html: edited + parts[k].outerHTML }],
        moves: [{ at: k + 1, count: parts.length - k - 1, by: 1 }],
      },
    ];
    const out = samples(() => runs.map((run) => {
      W.deactivate();
      W.swap(html, version);
      show(top, ROWS);
      const y = window.scrollY;
      return timed(() => {
        W.patch({ from: version, to: version + 1, parts: parts.length, ...run });
        W.present(pres(top, ROWS, ''), y);
      });
    }), ['a new body by a patch: patch() and present()',
      'a split by a patch: patch() and present()']);
    W.deactivate();
    W.swap(html);
    return out;
  },
  // The paragraph near the top edited and brought in by the preview's patch rule, over a fresh
  // swap, its new body parsed in the time as a preview's update parses it; the body goes back.
  previewRule() {
    W.deactivate();
    W.swap(html);
    const part = Array.from(document.body.children).find((el) => el.contains(node(top)));
    const next = html.replace(part.outerHTML, part.outerHTML.replace(/(<p [^>]*>)/, '$1x'));
    if (next === html) {
      throw new Error('page-cost.js: the part near the top does not stand in the body as parsed');
    }
    const out = samples(() => {
      W.swap(html);
      layout();
      return [timed(() => {
        previewPatch(document.body, new DOMParser().parseFromString(next, 'text/html').body);
      })];
    }, ['a new body by the preview patch rule']);
    W.swap(html);
    return out;
  },
  neighbours() {
    show(mid, ROWS);
    const at = (u) => {
      act += 1;
      return timed(() => W.present(pres(u, ROWS, ''), window.scrollY));
    };
    return samples(() => {
      const next = at(units[middle + 1]);
      at(mid);
      const before = at(units[middle - 1]);
      at(mid);
      return [next, before];
    }, ['present() of the unit after the active one', 'present() of the unit before it']);
  },
  slot() {
    const rows = (u, place) => {
      show(u, ROWS);
      const at = (n) => {
        act += 1;
        return timed(() => W.present(pres(u, n, ''), window.scrollY));
      };
      return samples(() => [at(ROWS - 1), at(ROWS)],
        ['the slot loses a row, ' + place, 'the slot gains a row, ' + place]);
    };
    return [rows(top, 'near the top'), rows(mid, 'in the middle')].join('\n');
  },
  replace() {
    show(mid, ROWS);
    const swaps = (u, place) => {
      const whole = node(u).outerHTML;
      return samples(() => {
        const copy = parsed(whole);
        const same = timed(() => node(u).replaceWith(copy));
        const half = halved(copy);
        const cut = timed(() => copy.replaceWith(half));
        half.replaceWith(parsed(whole));
        layout();
        return [same, cut];
      }, ['a paragraph replaced by a copy, ' + place, 'a paragraph replaced by half, ' + place]);
    };
    const out = [swaps(top, 'near the top'), swaps(pick(middle + 2), 'in the middle')];
    W.swap(html);
    return out.join('\n');
  },
  turns() {
    const far = units[Math.min(middle + 50, units.length - 2)];
    const whole = (word) => pres(mid, 29, word, { whole: true });
    return samples(() => {
      show(mid, 7);
      let toWhole = 0;
      let typed = 0;
      let back = 0;
      for (let i = 0; i < LOOP; i += 1) {
        toWhole += timed(() => W.present(whole('whole'), window.scrollY));
        window.scrollTo(0, window.scrollY + 500);
        typed += timed(() => W.present(whole('typed'), window.scrollY));
        land += 1;
        back += timed(() => W.present(pres(mid, 7, 'range'), window.scrollY));
      }
      W.present(whole('whole'), window.scrollY);
      land += 1;
      const hold = timed(() =>
        W.present(pres(far, 7, 'range', { land: { seq: land, row: 10 } }), window.scrollY));
      return [toWhole / LOOP, typed / LOOP, back / LOOP, hold];
    }, ['the turn to the window shown whole', 'a typed redraw shown whole', 'the turn back',
      'a landing with a row']);
  },
  layout() {
    W.deactivate();
    const width = document.body.getBoundingClientRect().width;
    return samples(() => {
      const narrow = timed(() => document.body.style.setProperty('width', width - 8 + 'px'));
      const wide = timed(() => document.body.style.removeProperty('width'));
      return [(narrow + wide) / 2];
    }, ['a layout of the whole body']);
  },
  typed() {
    show(mid, ROWS);
    let typed = 0;
    return samples(() => {
      const present = clock(() => {
        for (let i = 0; i < LOOP; i += 1) {
          act += 1;
          typed = (typed % 30) + 1;
          W.present(pres(mid, ROWS, 'x'.repeat(typed)), window.scrollY);
          layout();
        }
      });
      const view = clock(() => {
        for (let i = 0; i < LOOP; i += 1) {
          W.view();
        }
      });
      return [present / LOOP, view / LOOP];
    }, ['present() of a typed character', 'view() after it']);
  },
  // The swap group's swap() after the typed group, which a range its calls left would make dearer.
  swapAgain() {
    W.deactivate();
    return samples(() => {
      layout();
      return [clock(() => W.swap(html))];
    }, ['swap() after the typed group']);
  },
};
window.__wolfPageCost = (name) => {
  if (!Object.hasOwn(groups, name)) {
    throw new Error('page-cost.js: no group ' + name);
  }
  return groups[name]();
};
const body = document.body;
const face = getComputedStyle(body).fontFamily.split(',')[0].trim().replace(/^["']|["']$/g, '');
return 'the body: ' + body.childNodes.length + ' child nodes, ' + body.children.length +
  ' elements, ' + html.length + ' characters of HTML; the page ' + layout() + ' px tall, in ' +
  face + '\n' + 'cost'.padEnd(LABEL) + 'best ms'.padStart(10) + 'median ms'.padStart(10);
