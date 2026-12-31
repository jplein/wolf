# Clicks on an edit-in-place page

Last verified at commit `69dfe58152a3b07fcc1ffaebe3ef0c3ae9f64ebf`.

It holds the measurements behind [Clicks](edit-in-place-measurements.md#clicks): Neovim's mouse input, what the caret functions answer on each engine, what they answer at a point in the root's margin, what WebKitGTK hands a page's script of the pointer, and what `hit()` costs. As in that note, a measurement given with a `tools/nvim-probe.sh` or `tools/webview-probe.sh` command ran that command, on the host its section names, from the repository root.

The macOS runs were on the macOS worker. The Linux runs used the same scripts, written into a `mktemp -d /tmp/p.XXXXXX` directory, with `tools/webview-probe.sh` run directly in the Linux worker's dev shell.

## Neovim's mouse input

These ran on macOS.

### The click count

```sh
nix develop --command tools/nvim-probe.sh --ui 40x6 --only '' --ex 'call setline(1, ["alpha beta gamma", "delta epsilon"])' --ex 'set mouse=a' --ex 'lua vim.api.nvim_input_mouse("left", "press", "", 2, 0, 7) vim.api.nvim_input_mouse("left", "release", "", 2, 0, 7) vim.api.nvim_input_mouse("left", "press", "", 2, 0, 7) vim.api.nvim_input_mouse("left", "release", "", 2, 0, 7)' --eval '[mode(1), col("v"), col(".")]' --keys '<Esc>' --ex 'set mousetime=1' --ex 'lua vim.api.nvim_input_mouse("left", "press", "2", 2, 1, 8) vim.api.nvim_input_mouse("left", "release", "", 2, 1, 8)' --eval '[mode(1), line("v"), col("v"), col(".")]'
```

It printed `["v",7,10]` and `["v",2,7,13]`. Two clicks at one cell select `beta` by Neovim's own timing, and one press with the modifier `"2"` selects `epsilon` with `mousetime` at 1 ms. So the modifier makes a double click whatever `mousetime` says.

### Queued mouse events

```sh
nix develop --command tools/nvim-probe.sh --ui 40x6 --only '' --ex 'call setline(1, ["alpha beta gamma", "delta epsilon"])' --ex 'set mouse=a' --ex 'lua vim.api.nvim_input_mouse("left", "press", "", 2, 0, 2) vim.api.nvim_input_mouse("left", "drag", "", 2, 1, 4) vim.api.nvim_input_mouse("left", "release", "", 2, 1, 4)' --eval '[mode(1), line("."), col(".")]' --ex 'lua vim.api.nvim_input_mouse("left", "press", "", 2, 0, 2)' --ex 'lua vim.api.nvim_input_mouse("left", "drag", "", 2, 1, 4)' --ex 'lua vim.api.nvim_input_mouse("left", "release", "", 2, 1, 4)' --eval '[mode(1), line("v"), col("v"), line("."), col(".")]' --keys '<Esc>' --keys 'ggvl' --ex 'lua vim.api.nvim_input_mouse("left", "press", "", 2, 1, 2) vim.api.nvim_input_mouse("left", "release", "", 2, 1, 2)' --eval '[mode(1), line("."), col(".")]'
```

It printed `["n",2,5]`, `["v",1,3,2,5]` and `["n",2,3]`. A press and a drag queued before Neovim reads them both take the drag's cell, and select nothing; sent apart, they select from the press's cell. So a test waits for each press to land before its drag.

The last step is a plain click after `ggvl`, and its `["n",2,3]` shows that the click ends Visual mode and places the cursor.

### A right press waits

```sh
nix develop --command tools/nvim-probe.sh --wolf --ui 40x6 --only '' --ex 'call setline(1, ["alpha beta gamma", "delta epsilon"])' --eval '[&mouse, &mousemodel, line("."), col(".")]' --ex 'lua vim.api.nvim_input_mouse("right", "press", "", 2, 1, 4)' --eval '[mode(1), line("."), col(".")]'
```

It printed `["a","popup_setpos",1,1]` and then `nvim-probe: step 3 (--ex): no answer in 10000 ms; is Neovim waiting for a key?`. Under Wolf's runtime, with Neovim's default `mousemodel`, a right press opens a menu that waits on a key.

### Ending a selection from Lua

```sh
nix develop --command tools/nvim-probe.sh --ui 40x6 --only '' --ex 'call setline(1, ["alpha beta gamma", "delta epsilon"])' --keys 'vl' --eval 'mode(1)' --ex 'lua vim.cmd("normal! \27") vim.api.nvim_win_set_cursor(0, {2, 6})' --eval '[mode(1), line("."), col(".")]' --keys 'gh' --eval 'mode(1)' --ex 'lua vim.cmd("normal! \27")' --eval 'mode(1)'
```

It printed `"v"`, `["n",2,7]`, `"s"` and `"n"`: `vim.cmd("normal! \27")` ends Visual mode and Select mode, and a cursor set after it stays where it was set.

### A release after a press, with no drag

```sh
nix develop --command tools/nvim-probe.sh --ui 40x6 --hl --only grid_line --ex 'call setline(1, ["alpha beta gamma", "delta epsilon"])' --ex 'set mouse=a' --ex 'lua vim.api.nvim_input_mouse("left", "press", "", 2, 0, 2)' --eval 'mode(1)' --ex 'lua vim.api.nvim_input_mouse("left", "release", "", 2, 1, 6)' --eval 'mode(1)'
```

After the lines Neovim draws at its start, it printed `"n"`, then `grid_line 2 0 2 [["pha beta gamma",44]]` and `grid_line 2 1 0 [["delta ",44],["",0]]` with the statusline's, then `"v"`. A release at another cell after a press, with no drag between, makes the Visual selection a drag to that cell makes, so a test of a drag's forwarding reads the selection before the release. The `Visual` run of the cursor's row ends before the cursor's cell, column 6, so a test of the rows' paint expects none there.

### Modifiers and the click count under Wolf's runtime

Each case ran in a Neovim of its own, so that Neovim's own click timing makes no multi-click of two presses. The modifier is what `press_modifier` in `crates/wolf-core/src/input.rs` sends: the count, then `mouse_modifier`'s `C-` and `S-`.

```sh
for m in 2 ''; do nix develop --command tools/nvim-probe.sh --wolf --ui 40x6 --only '' --ex 'call setline(1, ["Bravo paragraph one", "bravo paragraph two"])' --ex "lua vim.api.nvim_input_mouse(\"left\", \"press\", \"$m\", 2, 0, 8) vim.api.nvim_input_mouse(\"left\", \"release\", \"\", 2, 0, 8)" --eval '[mode(1), line("v"), col("v"), line("."), col(".")]'; done
for m in S- C-; do nix develop --command tools/nvim-probe.sh --wolf --ui 40x6 --only '' --ex 'call setline(1, ["Bravo paragraph one", "bravo paragraph two"])' --ex 'call cursor(1, 1)' --ex "lua vim.api.nvim_input_mouse(\"left\", \"press\", \"$m\", 2, 1, 6) vim.api.nvim_input_mouse(\"left\", \"release\", \"\", 2, 1, 6)" --eval '[mode(1), line("v"), col("v"), line("."), col("."), v:errmsg]'; done
```

It printed:

- `["v",1,7,1,15]`: a press counted `2` on `paragraph` selects it, columns 7 to 15;
- `["n",1,9,1,9]`: a plain press there places the cursor at the cell;
- `["v",1,1,2,7,""]`: a Shift press extends a selection from the cursor to the cell;
- `["n",2,7,2,7,"E426: Tag not found: paragraph"]`: a Ctrl press jumps to a tag and selects nothing.

`--eval '[&mouse, &mousemodel]'` under `--wolf` printed `["a","popup_setpos"]`.

## The caret functions

These ran in the probe's page, 800 px wide, on both engines. Each pair of answers is `caretPositionFromPoint`'s and then `caretRangeFromPoint`'s, each as `[text or node name, offset]`.

### Each kind of point

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
printf 'Alpha **bravo** charlie.\n\n- Uniform item\n\nWhiskey ![x](data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==) xray.\n' >"$p/hit.md"
cat >"$p/hit.js" <<'JS'
const d = (n, o) => n && [n.nodeType === 3 ? n.data : n.nodeName, o];
const at = (x, y) => {
  const c = document.caretPositionFromPoint && document.caretPositionFromPoint(x, y);
  const r = document.caretRangeFromPoint && document.caretRangeFromPoint(x, y);
  return [c && d(c.offsetNode, c.offset), r && d(r.startContainer, r.startOffset)];
};
const box = (s) => {
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = w.nextNode(); n; n = w.nextNode()) {
    const i = n.data.indexOf(s);
    if (i >= 0) {
      const r = document.createRange();
      r.setStart(n, i);
      r.setEnd(n, i + s.length);
      return r.getBoundingClientRect();
    }
  }
};
const b = box('bravo'), u = box('Uniform'), x = box('xray');
const img = document.querySelector('img').getBoundingClientRect();
const body = document.body.getBoundingClientRect(), s = getComputedStyle(document.body);
const L = body.left + parseFloat(s.paddingLeft), R = body.right - parseFloat(s.paddingRight);
const y = b.top + b.height / 2;
return {
  word: at(b.left + b.width / 2, y),
  margin: at(document.documentElement.getBoundingClientRect().left - 20, y),
  left: at(L, y),
  right: at(R - 0.5, y),
  between: at(L + 50, (b.bottom + u.top) / 2),
  marker: at(u.left - 10, u.top + u.height / 2),
  image: at(img.left + img.width / 2, img.top + img.height / 2),
  below: at(L + 50, x.bottom + 100),
};
JS
nix develop --command tools/webview-probe.sh --root-style 'padding:20px;max-width:600px;margin:0 auto' --markdown "$p/hit.md" --js 'return [typeof document.caretPositionFromPoint, typeof document.caretRangeFromPoint]' --js-file "$p/hit.js"
```

In `WKWebView` it printed:

```
["function","function"]
{"word":[["bravo",3],["bravo",2]],"margin":[["bravo",1],["bravo",1]],"left":[["Alpha ",0],["Alpha ",0]],"right":[[" charlie.",9],[" charlie.",9]],"between":[["LI",0],["LI",0]],"marker":[["Uniform item",0],["Uniform item",0]],"image":[["P",1],["P",1]],"below":[[" xray.",6],[" xray.",6]]}
```

In WebKitGTK it printed:

```
["function","function"]
{"word":[["bravo",3],["bravo",2]],"margin":[["bravo",2],["bravo",2]],"left":[["Alpha ",0],["Alpha ",0]],"right":[[" charlie.",9],[" charlie.",9]],"between":[["LI",0],["LI",0]],"marker":[["Uniform item",0],["Uniform item",0]],"image":[[" xray.",0],[" xray.",0]],"below":[[" xray.",6],[" xray.",6]]}
```

Both engines have both functions, which differ by one at a word's centre. Between blocks both answer an element boundary, and at the column's edges a line's start and end. Over an image `WKWebView` answers an element boundary and WebKitGTK the text just after the image, both in the image's paragraph.

The `margin` point lies 20 px left of the root's box, at `bravo`'s height, and lands inside `bravo` on both engines, not at the line's start. [A point in the root's margin](#a-point-in-the-roots-margin) measures why.

### The click fixture's points

This runs over the fixture `click.markdown`, in a page 800 px wide whose root spans 100..700, at the points its `hit` steps name:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
cat >"$p/m7.js" <<'JS'
const d = (n, o) => n && [n.nodeType === 3 ? n.data : n.nodeName, o];
const at = (x, y) => {
  const c = document.caretPositionFromPoint && document.caretPositionFromPoint(x, y);
  const r = document.caretRangeFromPoint && document.caretRangeFromPoint(x, y);
  return [c && d(c.offsetNode, c.offset), r && d(r.startContainer, r.startOffset)];
};
const box = (s) => {
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n = w.nextNode(); n; n = w.nextNode()) {
    const i = n.data.indexOf(s);
    if (i >= 0) {
      const r = document.createRange();
      r.setStart(n, i);
      r.setEnd(n, i + s.length);
      return r.getBoundingClientRect();
    }
  }
};
const root = document.documentElement.getBoundingClientRect();
const body = document.body.getBoundingClientRect(), s = getComputedStyle(document.body);
const L = body.left + parseFloat(s.paddingLeft), R = body.right - parseFloat(s.paddingRight);
const mid = (b) => b.top + b.height / 2;
const a = box('Alpha'), k = box('Kilo'), e = box('ends.'), u = box('Uniform');
const out = {
  has: [typeof document.caretPositionFromPoint, typeof document.caretRangeFromPoint],
  word: at(box('bravo').left + box('bravo').width / 2, mid(box('bravo'))),
  margin: at(root.left / 2, mid(k)),
  left: at(L, mid(k)),
  right: at(R - 0.5, mid(e)),
  gap: at((L + R) / 2, (a.bottom + u.top) / 2),
  marker: at(u.left - 10, mid(u)),
};
window.scrollTo(0, document.documentElement.scrollHeight);
await new Promise((resolve) => setTimeout(resolve, 100));
const z = box('page.');
out.below = at((L + R) / 2, (z.bottom + Math.min(innerHeight, document.documentElement.getBoundingClientRect().bottom)) / 2);
return out;
JS
nix develop --command tools/webview-probe.sh --size 800x600 --root-style 'box-sizing:border-box;padding:20px;max-width:600px;margin-left:auto;margin-right:auto' --markdown crates/wolf-core/tests/testdata/active-range/click.markdown --js-file "$p/m7.js"
```

`WKWebView` and WebKitGTK each printed this same line:

```
{"has":["function","function"],"word":[["bravo",3],["bravo",2]],"margin":[["Kilo starts here and ends.",1],["Kilo starts here and ends.",1]],"left":[["Kilo starts here and ends.",0],["Kilo starts here and ends.",0]],"right":[["Kilo starts here and ends.",26],["Kilo starts here and ends.",26]],"gap":[["LI",0],["LI",0]],"marker":[["Uniform item",0],["Uniform item",0]],"below":[["Paragraph Zed closes the page.",30],["Paragraph Zed closes the page.",30]]}
```

So at the fixture's points the engines agree: the gap between two blocks answers an element boundary, the column's edges a line's start and end, and below the document's end its last position. The `margin` point, at half the root's left edge, lands inside `Kilo`'s line.

## A point in the root's margin

This ran on both engines, over the click fixture, in layouts that each centre a root with `padding:20px`:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
cat >"$p/margin.js" <<'JS'
const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
let n = w.nextNode();
while (!n.data.startsWith('Kilo')) n = w.nextNode();
const range = document.createRange();
range.selectNodeContents(n);
const k = range.getClientRects()[0];
const root = document.documentElement.getBoundingClientRect();
const y = k.top + k.height / 2;
const at = (x) => [x, document.caretPositionFromPoint(x, y).offset, document.caretRangeFromPoint(x, y).startOffset];
const xs = [1, root.left / 4, root.left / 2, (3 * root.left) / 4, root.left - 1, root.left];
return { root: [root.left, root.right], text: k.left, at: xs.map(at) };
JS
for s in 1280x681:760 960x600:850 800x600:600; do
  nix develop --command tools/webview-probe.sh --size "${s%:*}" --root-style "box-sizing:border-box;padding:20px;max-width:${s#*:}px;margin-left:auto;margin-right:auto" --markdown crates/wolf-core/tests/testdata/active-range/click.markdown --js-file "$p/margin.js"
done
```

In `WKWebView` it printed:

```
{"root":[260,1020],"text":304,"at":[[1,0,0],[65,3,3],[130,13,13],[195,21,21],[259,26,26],[260,0,0]]}
{"root":[55,905],"text":99,"at":[[1,0,0],[13.75,0,0],[27.5,0,0],[41.25,0,0],[54,1,1],[55,0,0]]}
{"root":[100,700],"text":144,"at":[[1,0,0],[25,0,0],[50,1,1],[75,4,4],[99,8,8],[100,0,0]]}
```

In WebKitGTK it printed:

```
{"root":[260,1020],"text":304,"at":[[1,0,0],[65,3,3],[130,13,13],[195,22,22],[259,26,26],[260,0,0]]}
{"root":[55,905],"text":99,"at":[[1,0,0],[13.75,0,0],[27.5,0,0],[41.25,0,0],[54,1,1],[55,0,0]]}
{"root":[100,700],"text":144,"at":[[1,0,0],[25,0,0],[50,1,1],[75,5,5],[99,8,8],[100,0,0]]}
```

Each `at` entry is `[x, caretPositionFromPoint's offset, caretRangeFromPoint's offset]` in `Kilo starts here and ends.`, at that line's height, and `text` is the line's start. On both engines every point fits one reading: a point in the root's left margin answers the caret nearest it moved right by the margin's width, and a point on the root's own box is not moved. Take x = 130 in the 1280 px page: moved to 390, it lies 86 px into the line, at offset 13.

The shift is the layout's, not one engine's. The line starts 44 px right of the root's left edge in each page, so the shift shows only at a point more than 44 px from the viewport's left edge. This is why `hit()` first takes a point beside the content column at the column's nearer edge ([What is under a point](../specs/edit-in-place-page.md#what-is-under-a-point)).

### The harnesses' pages

The harnesses that run the active-range fixtures in a real web view lay the page out at different sizes, and the 1280 px and 960 px layouts above are theirs:

- wolf-macos's `PreviewActiveRangeDomTests/testEveryActiveRangeFixtureHoldsInThePreview` lays the page out 960 px wide and 600 tall, with its root at 55..905 and its content column from 75, as a reading taken inside the test gave them. Its `hit left Kilo` point, at x = 27.5, answers the line's start with or without `hit()`'s clamp, as the 960 px line does. Without the clamp, a sweep of that margin in the test answered offset 0 at each point it tried but x = 54, which answered 1, so no step there can rest on the shift.
- wolf-gnome's `preview_active_range::active_range_fixtures_hold_in_the_dom_under_cage` lays the page out 681 px tall, with its content column from 280, as the `click readings` line a failing run prints gives them, and its root from 260, where its `hit left Kilo` point is x = 130. Its width, 1280 px, is by arithmetic and was not read: wolf-gnome's `root_style` gives the root a `max-width` of `MAX_GRID_COLS` cells of the test's `CAPPED_CELL_W` and `EDITOR_PADDING_PX` on each side, centred. Without the clamp that point answers offset 13, as the 1280 px line does.

So only the wolf-gnome test tells `hit()`'s clamp from its absence at that step, and no macOS test does.

## WebKitGTK's pointer events

This ran on the Linux worker, from the repository root. The script builds a GTK program in a `mktemp -d /tmp/p.XXXXXX` directory, whose web view is built as a pane's is, unfocusable, with page script markup off and a capture-phase primary `GtkGestureClick` that never claims, and runs it under `cage` with `wolf-pointer-inject` and `wtype`, as the smokes do. The page's capture listeners print each press and release, each move with the button held and each change of the selection. `#rows` cancels its presses, as the page logic's rows do, and `#rows2` does not.

```sh
nix develop --command sh -s <<'PROBE'
set -u
D=$(mktemp -d /tmp/p.XXXXXX)
cat > "$D/probe.c" <<'CEOF'
#include <gtk/gtk.h>
#include <webkit/webkit.h>
#include <stdio.h>

/* #rows cancels its presses, as the page logic's rows do; #rows2 does not. */
static const char *HTML =
  "<!doctype html><html><head><style>body{margin:0}"
  "#p,#lp{position:absolute;left:40px;margin:0;font:20px/30px sans-serif}#p{top:40px}#lp{top:220px}"
  "#rows,#rows2{position:absolute;left:40px;width:600px;font:20px/30px monospace;"
  "-webkit-user-select:none;user-select:none;cursor:text}#rows{top:120px}#rows2{top:300px}"
  "</style></head><body>"
  "<p id='p'>Alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima.</p>"
  "<div id='rows'><div>raw row one alpha</div><div>raw row two bravo</div></div>"
  "<p id='lp'><a href='https://example.com/x'>LLLLLLLLLL</a> tail text</p>"
  "<div id='rows2'><div>raw two row one</div><div>raw two row two</div></div>"
  "</body></html>";

static const char *SCRIPT =
  "(function () {"
  "  var post = function (o) { window.webkit.messageHandlers.probe.postMessage(JSON.stringify(o)); };"
  "  ['mousedown', 'mouseup'].forEach(function (t) {"
  "    document.addEventListener(t, function (e) { post({t: t, x: e.clientX, y: e.clientY,"
  "      d: e.detail, alt: e.altKey, ctrl: e.ctrlKey, shift: e.shiftKey}); }, true);"
  "  });"
  "  window.addEventListener('mousedown', function (e) { post({t: 'cancelled', v: e.defaultPrevented}); });"
  "  document.addEventListener('mousemove', function (e) {"
  "    if (e.buttons & 1) { post({t: 'drag', x: e.clientX, y: e.clientY}); } }, true);"
  "  document.addEventListener('selectionchange', function () { post({t: 'sel', s: String(getSelection())}); });"
  "  document.addEventListener('DOMContentLoaded', function () {"
  "    document.getElementById('rows').addEventListener('mousedown', function (e) { e.preventDefault(); });"
  "    post({t: 'load', w: innerWidth, h: innerHeight});"
  "  });"
  "})();";

static void on_msg(WebKitUserContentManager *m, JSCValue *v, gpointer d) {
  char *s = jsc_value_to_string(v);
  printf("page %s\n", s);
  fflush(stdout);
  g_free(s);
}

static gboolean on_policy(WebKitWebView *view, WebKitPolicyDecision *dec,
                          WebKitPolicyDecisionType type, gpointer d) {
  if (type != WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION) return FALSE;
  WebKitNavigationAction *a = webkit_navigation_policy_decision_get_navigation_action(
      WEBKIT_NAVIGATION_POLICY_DECISION(dec));
  if (webkit_navigation_action_get_navigation_type(a) != WEBKIT_NAVIGATION_TYPE_LINK_CLICKED)
    return FALSE;
  printf("link modifiers=%u\n", webkit_navigation_action_get_modifiers(a));
  fflush(stdout);
  webkit_policy_decision_ignore(dec);
  return TRUE;
}

static void on_press(GtkGestureClick *g, int n, double x, double y, gpointer d) {
  GdkModifierType state = gtk_event_controller_get_current_event_state(GTK_EVENT_CONTROLLER(g));
  printf("gtk press n=%d x=%.0f y=%.0f state=%u\n", n, x, y, (unsigned) state);
  fflush(stdout);
}

/* The view is built as the pane's is: unfocusable, script markup off, with a capture-phase
   primary GtkGestureClick that never claims. */
static void activate(GtkApplication *app, gpointer d) {
  GtkWidget *win = gtk_application_window_new(app);
  gtk_window_set_decorated(GTK_WINDOW(win), FALSE);
  WebKitUserContentManager *ucm = webkit_user_content_manager_new();
  webkit_user_content_manager_register_script_message_handler(ucm, "probe", NULL);
  g_signal_connect(ucm, "script-message-received::probe", G_CALLBACK(on_msg), NULL);
  webkit_user_content_manager_add_script(ucm, webkit_user_script_new(SCRIPT,
      WEBKIT_USER_CONTENT_INJECT_TOP_FRAME, WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, NULL, NULL));
  WebKitSettings *s = webkit_settings_new();
  webkit_settings_set_enable_javascript_markup(s, FALSE);
  GtkWidget *view = g_object_new(WEBKIT_TYPE_WEB_VIEW, "user-content-manager", ucm, "settings", s,
                                 NULL);
  gtk_widget_set_focusable(view, FALSE);
  gtk_widget_set_can_focus(view, FALSE);
  GtkGesture *click = gtk_gesture_click_new();
  gtk_gesture_single_set_button(GTK_GESTURE_SINGLE(click), GDK_BUTTON_PRIMARY);
  gtk_event_controller_set_propagation_phase(GTK_EVENT_CONTROLLER(click), GTK_PHASE_CAPTURE);
  g_signal_connect(click, "pressed", G_CALLBACK(on_press), NULL);
  gtk_widget_add_controller(view, GTK_EVENT_CONTROLLER(click));
  g_signal_connect(view, "decide-policy", G_CALLBACK(on_policy), NULL);
  webkit_web_view_load_html(WEBKIT_WEB_VIEW(view), HTML, "https://probe.invalid/");
  gtk_window_set_child(GTK_WINDOW(win), view);
  gtk_window_fullscreen(GTK_WINDOW(win));
  gtk_window_present(GTK_WINDOW(win));
}

int main(int argc, char **argv) {
  GtkApplication *app = gtk_application_new("invalid.probe.click", G_APPLICATION_NON_UNIQUE);
  g_signal_connect(app, "activate", G_CALLBACK(activate), NULL);
  return g_application_run(G_APPLICATION(app), argc, argv);
}
CEOF
cc -o "$D/probe" "$D/probe.c" $(pkg-config --cflags --libs gtk4 webkitgtk-6.0) || exit 2
cat > "$D/steps.sh" <<'SEOF'
D="$1"
mkfifo "$D/fifo"
wolf-pointer-inject < "$D/fifo" > "$D/ack" &
exec 3>"$D/fifo"
until grep -q '^ready' "$D/ack"; do sleep 0.2; done
"$D/probe" >> "$D/out" 2>/dev/null &
until grep -q '"t":"load"' "$D/out"; do sleep 0.2; done
sleep 2
s() { printf '%s\n' "$*" >&3; sleep 0.15; }
step() { sleep 0.6; echo "== $*" >> "$D/out"; sleep 0.3; }
step 1 a click on text
s motion 100 55; s press 272; s release 272
step 2 a double click on text
s motion 300 55; printf 'press 272\nrelease 272\npress 272\nrelease 272\n' >&3
step 3 a drag across text
s motion 60 55; s press 272; s motion 120 55; s motion 200 55; s motion 400 55; s release 272
step 4 a click to clear the selection
s motion 1000 600; s press 272; s release 272
step 5 a drag from the cancelled rows into the text
s motion 60 135; s press 272; s motion 200 135; s motion 300 165; s motion 300 55
s motion 500 55; s release 272
step 6 a drag from the uncancelled rows into the text
s motion 60 315; s press 272; s motion 200 315; s motion 300 345; s motion 300 55
s motion 500 55; s release 272
step 7 a click to clear, then a drag within the uncancelled rows
s motion 1000 600; s press 272; s release 272
s motion 60 315; s press 272; s motion 200 315; s motion 300 345; s release 272
step 8 a click on the link
s motion 60 235; s press 272; s release 272
for m in alt ctrl shift; do
  step 9 a click on the link with "$m" held
  wtype -M "$m" -s 3000 -m "$m" &
  sleep 0.8
  s motion 70 235; s press 272; s release 272
  wait $!
done
step end
SEOF
cat > "$D/bus.conf" <<EOF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><keep_umask/><listen>unix:dir=$D</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/>
<allow own="*"/></policy></busconfig>
EOF
env -u DBUS_SESSION_BUS_ADDRESS -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u DISPLAY \
  HOME="$D" XDG_RUNTIME_DIR="$D" GSETTINGS_BACKEND=memory \
  timeout 120 cage -- dbus-run-session --config-file="$D/bus.conf" -- sh "$D/steps.sh" "$D" \
  </dev/null >/dev/null 2>&1
cat "$D/out"
rm -rf "$D"
PROBE
```

It printed:

```text
page {"t":"load","w":1280,"h":720}
== 1 a click on text
gtk press n=1 x=100 y=55 state=0
page {"t":"mousedown","x":100,"y":55,"d":1,"alt":false,"ctrl":false,"shift":false}
page {"t":"cancelled","v":false}
page {"t":"sel","s":""}
page {"t":"mouseup","x":100,"y":55,"d":1,"alt":false,"ctrl":false,"shift":false}
== 2 a double click on text
gtk press n=1 x=300 y=55 state=0
gtk press n=2 x=300 y=55 state=0
page {"t":"mousedown","x":300,"y":55,"d":1,"alt":false,"ctrl":false,"shift":false}
page {"t":"cancelled","v":false}
page {"t":"sel","s":""}
page {"t":"mouseup","x":300,"y":55,"d":1,"alt":false,"ctrl":false,"shift":false}
page {"t":"mousedown","x":300,"y":55,"d":2,"alt":false,"ctrl":false,"shift":false}
page {"t":"cancelled","v":false}
page {"t":"sel","s":"echo"}
page {"t":"mouseup","x":300,"y":55,"d":2,"alt":false,"ctrl":false,"shift":false}
== 3 a drag across text
gtk press n=1 x=60 y=55 state=0
page {"t":"mousedown","x":60,"y":55,"d":1,"alt":false,"ctrl":false,"shift":false}
page {"t":"cancelled","v":false}
page {"t":"sel","s":""}
page {"t":"drag","x":120,"y":55}
page {"t":"sel","s":"pha b"}
page {"t":"drag","x":200,"y":55}
page {"t":"sel","s":"pha bravo cha"}
page {"t":"drag","x":400,"y":55}
page {"t":"sel","s":"pha bravo charlie delta echo foxtr"}
page {"t":"mouseup","x":400,"y":55,"d":1,"alt":false,"ctrl":false,"shift":false}
== 4 a click to clear the selection
gtk press n=1 x=1000 y=600 state=0
page {"t":"mousedown","x":1000,"y":600,"d":1,"alt":false,"ctrl":false,"shift":false}
page {"t":"cancelled","v":false}
page {"t":"sel","s":""}
page {"t":"mouseup","x":1000,"y":600,"d":1,"alt":false,"ctrl":false,"shift":false}
== 5 a drag from the cancelled rows into the text
gtk press n=1 x=60 y=135 state=0
page {"t":"mousedown","x":60,"y":135,"d":1,"alt":false,"ctrl":false,"shift":false}
page {"t":"cancelled","v":true}
page {"t":"drag","x":200,"y":135}
page {"t":"drag","x":300,"y":165}
page {"t":"drag","x":300,"y":55}
page {"t":"drag","x":500,"y":55}
page {"t":"mouseup","x":500,"y":55,"d":1,"alt":false,"ctrl":false,"shift":false}
== 6 a drag from the uncancelled rows into the text
gtk press n=1 x=60 y=315 state=0
page {"t":"mousedown","x":60,"y":315,"d":1,"alt":false,"ctrl":false,"shift":false}
page {"t":"cancelled","v":false}
page {"t":"drag","x":200,"y":315}
page {"t":"drag","x":300,"y":345}
page {"t":"drag","x":300,"y":55}
page {"t":"sel","s":""}
page {"t":"drag","x":500,"y":55}
page {"t":"sel","s":"echo foxtrot golf hot"}
page {"t":"mouseup","x":500,"y":55,"d":1,"alt":false,"ctrl":false,"shift":false}
== 7 a click to clear, then a drag within the uncancelled rows
gtk press n=1 x=1000 y=600 state=0
page {"t":"mousedown","x":1000,"y":600,"d":1,"alt":false,"ctrl":false,"shift":false}
page {"t":"cancelled","v":false}
page {"t":"sel","s":""}
page {"t":"mouseup","x":1000,"y":600,"d":1,"alt":false,"ctrl":false,"shift":false}
gtk press n=1 x=60 y=315 state=0
page {"t":"mousedown","x":60,"y":315,"d":1,"alt":false,"ctrl":false,"shift":false}
page {"t":"cancelled","v":false}
page {"t":"drag","x":200,"y":315}
page {"t":"drag","x":300,"y":345}
page {"t":"mouseup","x":300,"y":345,"d":1,"alt":false,"ctrl":false,"shift":false}
== 8 a click on the link
gtk press n=1 x=60 y=235 state=0
page {"t":"mousedown","x":60,"y":235,"d":1,"alt":false,"ctrl":false,"shift":false}
page {"t":"cancelled","v":false}
page {"t":"mouseup","x":60,"y":235,"d":1,"alt":false,"ctrl":false,"shift":false}
link modifiers=0
== 9 a click on the link with alt held
gtk press n=1 x=70 y=235 state=8
page {"t":"mousedown","x":70,"y":235,"d":1,"alt":true,"ctrl":false,"shift":false}
page {"t":"cancelled","v":false}
page {"t":"mouseup","x":70,"y":235,"d":1,"alt":true,"ctrl":false,"shift":false}
link modifiers=8
== 9 a click on the link with ctrl held
gtk press n=1 x=70 y=235 state=4
page {"t":"mousedown","x":70,"y":235,"d":1,"alt":false,"ctrl":true,"shift":false}
page {"t":"cancelled","v":false}
page {"t":"mouseup","x":70,"y":235,"d":1,"alt":false,"ctrl":true,"shift":false}
link modifiers=4
== 9 a click on the link with shift held
gtk press n=1 x=70 y=235 state=1
page {"t":"mousedown","x":70,"y":235,"d":1,"alt":false,"ctrl":false,"shift":true}
page {"t":"cancelled","v":false}
page {"t":"mouseup","x":70,"y":235,"d":1,"alt":false,"ctrl":false,"shift":true}
link modifiers=1
== end
```

So under `cage`:

- a page reads a press at the point of the view the pane's gesture sees, in the same coordinates;
- the second press of a double click reaches the page with `detail` 2, and selects a word of rendered text;
- each move with the button held reaches the page, and a drag across rendered text selects it;
- a drag from a press the page cancels selects nothing, where it crosses rendered text too, while one from an uncancelled press on text no selection takes selects the rendered text it crosses;
- a link's press and release reach the page before its navigation, and with Alt, Control or Shift held as `wtype -M` holds it, the press reports that key and the navigation's `modifiers()` carries `GDK_ALT_MASK`, `GDK_CONTROL_MASK` or `GDK_SHIFT_MASK`.

### A press that focuses the pane

This ran on the Linux worker, as `cargo test -p wolf-gnome --test smoke_headless -- --exact edit_in_place_click::a_click_activates_an_edit_in_place_pane_and_a_previews_page_asks_nothing_under_cage`, with a `PAGE_MOUSE_JS` that posted a drag at every move with the button held and a `mouse_log_line` that also wrote the event's point. Its click on the page of a pane that was not active injects a motion, a press and a release, with no motion between, and the cage log held, each `hit` the same:

```text
wolf-page-mouse: win=1000 action=press clicks=1 ctrl=false shift=false alt=false hit={"frame":{"version":1,"first":1,"last":2},"text":{"first":11,"last":12,"offset":11,"top":116,"link":false}} x=122 y=127
wolf-page-mouse: win=1000 action=drag clicks=1 ctrl=false shift=false alt=false hit=… x=122 y=127
wolf-page-mouse: win=1000 action=drag clicks=1 ctrl=false shift=false alt=false hit=… x=122 y=127
wolf-page-mouse: win=1000 action=release clicks=1 ctrl=false shift=false alt=false hit=… x=122 y=127
```

So after a press that focuses its pane, and the present that follows, WebKitGTK sends the page moves at the press's own point with the button held. Core took the press on rendered text for the start of the page's own selection and placed no cursor, and the smoke's CK5 failed. With the script's check of the last point it posted, CK5 passed, and with that check's line replaced by `;` it failed again.

### The click smokes' view

A run of `edit_in_place_click.rs`'s `clicks_on_an_edit_in_place_page_reach_neovim_under_cage`, on the Linux worker, read the page's `innerHeight` as 537 px, where `preview_theme_pane_area()`'s height less the statusbar strip's is 581 px. The view's origin is nonetheless the area's corner moved down by the strip's height: a hover at (508, 384) of the output reached the page at (257, 245) in both of the file's smokes, which each check it.

The 44 px below the view are the tab's command-line strip. The same smoke ran with an edit to `present_page_frame` in `crates/wolf-gnome/src/pane_view/preview.rs` that, after its first snapshot read and again two seconds on, writes each widget from the web view up to the root, and each child of each, to a file under `target/`, since a passing smoke deletes its cage log. It ran as `regina on linux -- sh -c "$(cat "$S/item8.sh")"`, with `item8.sh`:

```sh
cat > target/item8.rs <<'RS'
        {
            static DUMPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            fn dump(when: &str, view: &gtk::Widget) {
                let Some(root) = view.root() else { return };
                let root: gtk::Widget = root.upcast();
                let line = |w: &gtk::Widget, depth: &str| {
                    let top = w.compute_point(&root, &gtk::graphene::Point::new(0.0, 0.0)).map(|p| p.y());
                    { use std::io::Write as _; let mut f = std::fs::OpenOptions::new().create(true).append(true).open("/workspace/target/item8.dump").unwrap(); let _ = writeln!(f,
                        "wolf-item8: {when} {depth} {} css={} top={top:?} height={} margin={}/{} visible={}",
                        w.type_().name(), w.css_name(), w.height(), w.margin_top(), w.margin_bottom(), w.is_visible()
                    ); }
                };
                let mut at = Some(view.clone());
                while let Some(w) = at {
                    line(&w, "ancestor");
                    let mut c = w.first_child();
                    while let Some(child) = c {
                        line(&child, "  child");
                        c = child.next_sibling();
                    }
                    at = w.parent();
                }
            }
            if !DUMPED.swap(true, std::sync::atomic::Ordering::SeqCst) {
                let w: gtk::Widget = view.clone().upcast();
                dump("now", &w);
                glib::timeout_add_local_once(std::time::Duration::from_secs(2), move || dump("later", &w));
            }
        }
RS
perl -0pi -e 'BEGIN { local $/; open my $f, "<", "target/item8.rs" or die; $::ins = <$f>; } s/(        let Some\(\(named, html, p, paint\)\) = read else \{\n            return;\n        \};\n)/$1$::ins/ or die "no anchor"' crates/wolf-gnome/src/pane_view/preview.rs && git diff --stat && git diff crates/wolf-gnome/src/pane_view/preview.rs
rm -f target/item8.dump
cargo build -p wolf-core --bin wolf 2>&1 | tail -1
TMPDIR=$(mktemp -d /tmp/w.XXXXXX) cargo test -p wolf-gnome --test smoke_headless -- --exact edit_in_place_click::clicks_on_an_edit_in_place_page_reach_neovim_under_cage --nocapture >target/item8.log 2>&1; echo "exit=$?"
grep -E '^error|^warning: unused|-->' target/item8.log | head -20
cat target/item8.dump
grep -n -o '"innerHeight":[0-9.]*\|innerHeight[^,]*' target/item8.log | head -5
grep -n 'test result' target/item8.log
```

The smoke passed. Its first dump read, with the overlay's hidden children and the window's tail cut:

```text
wolf-item8: now ancestor WebKitWebView css=webkitwebview top=Some(139.0) height=537 margin=92/0 visible=true
wolf-item8: now ancestor GtkOverlay css=overlay top=Some(47.0) height=629 margin=0/0 visible=true
wolf-item8: now   child GtkDrawingArea css=widget top=Some(47.0) height=629 margin=0/0 visible=true
wolf-item8: now   child WebKitWebView css=webkitwebview top=Some(139.0) height=537 margin=92/0 visible=true
wolf-item8: now ancestor GtkBox css=box top=Some(47.0) height=629 margin=0/0 visible=true
wolf-item8: now ancestor GtkBox css=box top=Some(47.0) height=673 margin=0/0 visible=true
wolf-item8: now   child GtkBox css=box top=Some(47.0) height=629 margin=0/0 visible=true
wolf-item8: now   child GtkDrawingArea css=widget top=Some(676.0) height=44 margin=0/0 visible=true
wolf-item8: now ancestor AdwTabView css=tabview top=Some(47.0) height=673 margin=0/0 visible=true
wolf-item8: now ancestor GtkPaned css=paned top=Some(47.0) height=673 margin=0/0 visible=true
wolf-item8: now ancestor GtkBox css=box top=Some(0.0) height=720 margin=0/0 visible=true
wolf-item8: now   child AdwHeaderBar css=headerbar top=Some(0.0) height=47 margin=0/0 visible=true
wolf-item8: now   child AdwTabBar css=tabbar top=Some(47.0) height=0 margin=0/0 visible=true
wolf-item8: now   child GtkPaned css=paned top=Some(47.0) height=673 margin=0/0 visible=true
wolf-item8: now ancestor AdwApplicationWindow css=window top=Some(0.0) height=720 margin=0/0 visible=true
```

The second dump read the same. The 673 px `GtkBox` is `pane_view::build`'s container, which appends the pane area, the 629 px `GtkBox`, and then `cmdline_area`, whose height is `strip_height(metrics.cell_h)`. The view's top margin is the tab's strip height, `self.font().statusbar.height` in `apply_preview_frame`, and 629 − 92 = 537, so the view fills its overlay host less the statusbar strip. `preview_theme_pane_area()`'s height, `output_h - OVERLAY_ORIGIN_Y_EXPECTED`, is the container's 673 px, so it counts the command-line strip.

## What `hit()` costs

These ran on both engines. `hit-cost.md` holds 2,000 paragraphs, and `hit-cost.js` presents the first unit's two rows, then times 40 calls of `hit()` at a point in the slot and 40 at a point on the rendered text 50 px above the viewport's foot, and answers each set's median and maximum in milliseconds with the last call's answer:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/p.XXXXXX")
seq -f 'Paragraph p%04g holds a few words of **bold** text and a [link](https://example.com) here.' 2000 | sed G >"$p/hit-cost.md"
cat >"$p/hit-cost.js" <<'JS'
const L = window.__wolfInPlace;
const run = { col: 0, cells: 4, text: 'line', fg: null, bg: null, sp: null, bold: false, italic: false, underline: false, undercurl: false, strikethrough: false };
L.present({ frame: { version: 1, first: 1, last: 2, rows: 2, anchor: 0, act: 0, scroll: { seq: 0, cells: 0, align: 0, to: null }, click: { seq: 0, top: 0 } }, lines: [[run], []], cursor: null, focused: true });
const s = L.slot();
const time = (x, y) => {
  const t = [];
  for (let i = 0; i < 40; i++) {
    const a = performance.now();
    L.hit(x, y);
    t.push(performance.now() - a);
  }
  t.sort((a, b) => a - b);
  return { median: t[20], max: t[39], answer: JSON.parse(L.hit(x, y)) };
};
return { units: document.querySelectorAll('[data-wolf-unit]').length, cell: time(s.left + 2, s.top + 2), text: time(s.left + 40, innerHeight - 50) };
JS
nix develop --command tools/webview-probe.sh --size 960x600 --markdown crates/wolf-core/tests/testdata/active-range/scrolling.markdown --js-file "$p/hit-cost.js"
nix develop --command tools/webview-probe.sh --size 960x600 --markdown "$p/hit-cost.md" --js-file "$p/hit-cost.js"
```

Each ran three times. In `WKWebView` on macOS, over `scrolling.markdown`, whose page holds 80 units, the slot's point answered a median of 0 ms and at most 1 ms, and the text's point a median of 0 to 1 ms and at most 2 ms. Over the 2,000 paragraphs the slot's point answered as fast, and the text's a median of 42 to 45 ms and at most 50 to 53 ms. `performance.now()` answers whole milliseconds in `WKWebView`.

On the Linux worker, with the two files in `p=$(mktemp -d /tmp/p.XXXXXX)` as the introduction says, the commands ran as:

```sh
tools/webview-probe.sh --size 960x600 --markdown crates/wolf-core/tests/testdata/active-range/scrolling.markdown --js-file "$p/hit-cost.js"
tools/webview-probe.sh --size 960x600 --markdown "$p/hit-cost.md" --js-file "$p/hit-cost.js"
```

In WebKitGTK, over `scrolling.markdown`, the slot's point answered a median of 0 ms and at most 1 ms, and the text's point a median of 1 ms and at most 3 ms. Over the 2,000 paragraphs the slot's point answered a median of 0 ms and at most 1 ms, and the text's a median of 34 to 40 ms and at most 38 to 43 ms. Each run answered the same cell and text as the others over its page.
