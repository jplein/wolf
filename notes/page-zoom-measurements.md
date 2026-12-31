# Measurements: a page at a font scale

Last verified at commit `637b00c8b4982f7bc02a3330a38692dde4c86d65`.

The readings behind [a page drawn at its tab's font scale](crates-wolf-macos-Sources-WolfMacOS-decisions-page-cells.md#a-page-follows-the-editors-cells): how a `zoom` declaration on the page's root and the web view's own zoom each draw core's page with the page logic installed, in the macOS worker's never-shown `WKWebView` and in WebKitGTK 2.54.1 under `cage` on the Linux worker.

## The page and the steps

Each reading is of core's Traditional page for this `page.md`, under the root style `box-sizing:border-box;padding:0 20px;max-width:600px;margin-left:auto;margin-right:auto`:

````markdown
# A heading

A first paragraph of some length, which wraps across several lines when the column is narrow enough to need it, and goes on for a while yet so that it wraps.

A second paragraph.

```
code block line
```
````

`read.js` waits for `metrics()` to answer, then reads the first paragraph, the root and the viewport:

```js
let m = window.__wolfInPlace.metrics();
for (let i = 0; i < 100 && m === null; i++) {
  await new Promise((r) => setTimeout(r, 50));
  m = window.__wolfInPlace.metrics();
}
const p = document.querySelector("p");
const r = p.getBoundingClientRect();
const cs = getComputedStyle(p);
const html = document.documentElement;
const hr = html.getBoundingClientRect();
const body = document.body.getBoundingClientRect();
return {
  fontSize: cs.fontSize,
  lineHeight: cs.lineHeight,
  pRect: [r.left, r.top, r.width, r.height],
  innerWidth: window.innerWidth,
  innerHeight: window.innerHeight,
  htmlRect: [hr.left, hr.width],
  bodyRect: [body.left, body.width],
  dpr: window.devicePixelRatio,
  metrics: m,
};
```

`act.js` makes that paragraph's lines the active range and reads its slot:

```js
const w = window.__wolfInPlace;
w.activate(3, 3, 72);
const s = w.slot();
const m = w.metrics();
const sr = document.querySelector(".wolf-slot").getBoundingClientRect();
const res = { slot: s, metrics: m, slotRect: [sr.left, sr.top, sr.width, sr.height] };
w.deactivate();
return res;
```

## A zoom declaration on the root

`zoom` appended to the root style, here at `1.25`:

```sh
nix develop --command tools/webview-probe.sh --markdown page.md \
  --root-style 'box-sizing:border-box;padding:0 20px;max-width:600px;margin-left:auto;margin-right:auto;zoom:1.25' \
  --js-file read.js --js-file act.js
```

At `zoom:1` it printed:

```json
{"fontSize":"16px","lineHeight":"24px","pRect":[120,72,560,72],"innerWidth":800,"innerHeight":600,"htmlRect":[100,600],"bodyRect":[120,560],"dpr":1,"metrics":{"width":9.599990844726562,"height":24,"columns":58,"rows":29}}
{"slot":{"top":72,"left":120,"width":560,"height":72},"metrics":{"width":9.599990844726562,"height":24,"columns":58,"rows":29},"slotRect":[120,72,560,72]}
```

At `zoom:1.25`:

```json
{"fontSize":"16px","lineHeight":"24px","pRect":[50,90,700,90],"innerWidth":800,"innerHeight":600,"htmlRect":[25,750],"bodyRect":[50,700],"dpr":1,"metrics":{"width":12,"height":24,"columns":58,"rows":29}}
{"slot":{"top":90,"left":50,"width":700,"height":90},"metrics":{"width":12,"height":24,"columns":58,"rows":29},"slotRect":[50,90,700,90]}
```

A box came back zoomed and a computed length did not, so `metrics()` answered a cell 12 wide, from the probe's box, and 24 tall, from a computed line height, over a paragraph whose lines its box puts 30 apart. The root's own `max-width` was zoomed too, to 750.

## The web view's zoom

`WKWebView.pageZoom` is set from outside the page, which `tools/webview-probe.sh` cannot do, so a scratch program read it. Its `page.html` is the probe's page for `page.md`, from `--js 'return "<!DOCTYPE html>" + document.documentElement.outerHTML;'`, and its `active_range.js` is `ACTIVE_RANGE_SCRIPT`, its `concat!` pieces joined with `overscan_rows!()` as `4` and `hold_ms!()` as `150`. It runs each step as `tools/webview-probe.sh` does.

Built with `xcrun swiftc -module-cache-path "$p/mc" -o zoom-probe zoom-probe.swift`, it ran as `zoom-probe page.html active_range.js 1.25 read.js act.js` and `zoom-probe page.html active_range.js loads`:

```swift
// zoom-probe PAGE SCRIPT ZOOM STEP...: PAGE in an 800 by 600 WKWebView never shown, at
// pageZoom ZOOM, SCRIPT its user script; prints each step's answer, then the snapshot's ink rows.
// zoom-probe PAGE SCRIPT loads: the zoom across a second load and before a script.
import AppKit
import WebKit

@MainActor
final class Probe: NSObject, WKNavigationDelegate {
  var finished = 0
  var answer: Result<Any, Error>?
  let world = WKContentWorld.world(name: "wolf-probe")
  var web: WKWebView!

  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { finished += 1 }

  func wait(_ done: () -> Bool) {
    let deadline = Date().addingTimeInterval(30)
    while !done() && Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) }
  }

  /// Runs `body` as tools/webview-probe.sh runs a step, and answers its JSON.
  func step(_ body: String, first: Bool) -> String {
    let wrapped =
      (first ? "await document.fonts.ready;\n" : "")
      + "const v = await (async () => {\n\(body)\n})();\nreturn JSON.stringify(v) ?? 'null';"
    answer = nil
    web.callAsyncJavaScript(wrapped, arguments: [:], in: nil, in: world) { self.answer = $0 }
    wait { answer != nil }
    if case .success(let value) = answer { return "\(value)" }
    return "failed: \(String(describing: answer))"
  }

  func load(_ html: String) {
    let before = finished
    web.loadHTMLString(html, baseURL: nil)
    wait { finished > before }
  }

  func run(_ a: [String]) {
    let html = try! String(contentsOfFile: a[0], encoding: .utf8)
    let config = WKWebViewConfiguration()
    config.defaultWebpagePreferences.allowsContentJavaScript = false
    config.websiteDataStore = .nonPersistent()
    config.userContentController.addUserScript(
      WKUserScript(
        source: try! String(contentsOfFile: a[1], encoding: .utf8),
        injectionTime: .atDocumentStart, forMainFrameOnly: true, in: world))
    let frame = NSRect(x: 0, y: 0, width: 800, height: 600)
    let window = NSWindow(
      contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
    web = WKWebView(frame: frame, configuration: config)
    web.navigationDelegate = self
    window.contentView = web
    let viewport =
      "return [innerWidth, visualViewport.width, devicePixelRatio,"
      + " document.documentElement.getAttribute('style')];"
    if a[2] == "loads" {
      web.pageZoom = 15.0 / 14.0
      load(html)
      print("loaded at 15/14:", step(viewport, first: true))
      load(html.replacingOccurrences(of: "<html style=\"", with: "<html style=\"--b:1;"))
      print("loaded again, pageZoom \(web.pageZoom):", step(viewport, first: false))
      web.pageZoom = 1.25
      web.evaluateJavaScript(
        "document.documentElement.style.setProperty('--c', '2');", in: nil, in: world,
        completionHandler: nil)
      print("right after pageZoom 1.25:", step(viewport, first: false))
      return
    }
    web.pageZoom = Double(a[2])!
    load(html)
    for (i, path) in a[3...].enumerated() {
      print(step(try! String(contentsOfFile: path, encoding: .utf8), first: i == 0))
    }
    var image: NSImage?
    web.takeSnapshot(with: nil) { snapshot, _ in image = snapshot }
    wait { image != nil }
    // The runs of rows where some pixel's mean channel differs from the corner's by more than 64.
    let rep = NSBitmapImageRep(data: image!.tiffRepresentation!)!
    func mean(_ x: Int, _ y: Int) -> Double {
      let c = rep.colorAt(x: x, y: y)!.usingColorSpace(.deviceRGB)!
      return Double(c.redComponent + c.greenComponent + c.blueComponent) * 255 / 3
    }
    let corner = mean(0, 0)
    var runs: [[Int]] = []
    for y in 0..<rep.pixelsHigh
    where (0..<rep.pixelsWide).contains(where: { abs(mean($0, y) - corner) > 64 }) {
      if let last = runs.last, last[1] == y - 1 {
        runs[runs.count - 1][1] = y
      } else {
        runs.append([y, y])
      }
    }
    print("ink rows", runs.prefix(6).map { "\($0[0])-\($0[1])" }.joined(separator: " "))
  }
}

let arguments = Array(CommandLine.arguments.dropFirst())
MainActor.assumeIsolated {
  _ = NSApplication.shared
  Probe().run(arguments)
}
```

At `1` it printed what the probe printed at `zoom:1`, and `ink rows 12-41 78-93 102-117 126-141 150-165 223-232`. At `1.25`:

```text
{"fontSize":"16px","lineHeight":"24px","pRect":[40,72,560,72],"innerWidth":640,"innerHeight":480,"htmlRect":[20,600],"bodyRect":[40,560],"dpr":1.25,"metrics":{"width":9.6,"height":24,"columns":58,"rows":24}}
{"slot":{"top":72,"left":40,"width":560,"height":72},"metrics":{"width":9.6,"height":24,"columns":58,"rows":24},"slotRect":[40,72,560,72]}
ink rows 15-51 97-116 127-146 157-176 187-206 278-290
```

Every length the page read stayed the CSS pixels it read at 1, the viewport shrank to 640 by 480 of them, and the view drew the paragraph's lines 30 points apart where they were 24, though the window was never shown.

With `loads` it printed `[innerWidth, visualViewport.width, devicePixelRatio, the root's style]` at each step:

```text
loaded at 15/14: [746,746.6666870117188,1.0714285373687744,"box-sizing:border-box;padding:0 20px;max-width:600px;margin-left:auto;margin-right:auto"]
loaded again, pageZoom 1.0714285714285714: [746,746.6666870117188,1.0714285373687744,"--b:1;box-sizing:border-box;padding:0 20px;max-width:600px;margin-left:auto;margin-right:auto"]
right after pageZoom 1.25: [640,640,1.25,"--b: 1; box-sizing: border-box; padding: 0px 20px; max-width: 600px; margin-left: auto; margin-right: auto; --c: 2;"]
```

So a zoom holds across a load, `innerWidth` is a whole number where `visualViewport.width` keeps the fraction, and a script sent after a zoom and a style change reads both.

## WebKitGTK's zoom level

The same steps, in a program built in a `mktemp -d /tmp/p.XXXXXX` directory on the Linux worker with `gcc -O1 -o zoom-probe zoom-probe.c $(pkg-config --cflags --libs webkitgtk-6.0 gtk4) -lm` and run under `cage` and `dbus-run-session` as `tools/webview-probe.sh` runs its program, over the same `page.html`, in a window `cage` makes 1280 by 681:

```c
// zoom-probe PAGE SCRIPT ZOOM STEP...: PAGE in a WebKitGTK view at zoom level ZOOM, SCRIPT its
// user script; prints each step's answer, then the snapshot's ink rows. Run under cage.
#include <gtk/gtk.h>
#include <stdio.h>
#include <stdlib.h>
#include <webkit/webkit.h>

static WebKitWebView *view;
static char **steps;
static int count, next;

static void on_snapshot(GObject *source, GAsyncResult *result, gpointer data) {
  GdkTexture *texture = webkit_web_view_get_snapshot_finish(view, result, NULL);
  int w = gdk_texture_get_width(texture), h = gdk_texture_get_height(texture);
  guchar *px = g_malloc(w * h * 4);
  gdk_texture_download(texture, px, w * 4);
  int corner = (px[0] + px[1] + px[2]) / 3, start = -1, shown = 0;
  printf("ink rows");
  for (int y = 0; y <= h && shown < 6; y++) {
    int ink = 0;
    for (int x = 0; y < h && x < w && !ink; x++) {
      guchar *q = px + (y * w + x) * 4;
      ink = abs((q[0] + q[1] + q[2]) / 3 - corner) > 64;
    }
    if (ink && start < 0) start = y;
    if (!ink && start >= 0) printf(" %d-%d", start, y - 1), start = -1, shown++;
  }
  printf("\n");
  exit(0);
}

static void run_next(void);

static void on_step(GObject *source, GAsyncResult *result, gpointer data) {
  GError *error = NULL;
  JSCValue *value = webkit_web_view_call_async_javascript_function_finish(view, result, &error);
  printf("%s\n", value ? jsc_value_to_string(value) : error->message);
  run_next();
}

static void run_next(void) {
  if (next == count) {
    webkit_web_view_get_snapshot(view, WEBKIT_SNAPSHOT_REGION_VISIBLE,
                                 WEBKIT_SNAPSHOT_OPTIONS_NONE, NULL, on_snapshot, NULL);
    return;
  }
  gchar *body = NULL;
  g_file_get_contents(steps[next], &body, NULL, NULL);
  gchar *wrapped = g_strdup_printf(
      "%sconst v = await (async () => {\n%s\n})();\nreturn JSON.stringify(v) ?? 'null';",
      next == 0 ? "await document.fonts.ready;\n" : "", body);
  next++;
  webkit_web_view_call_async_javascript_function(view, wrapped, -1, NULL, NULL, NULL, NULL,
                                                 on_step, NULL);
}

static gboolean start(gpointer data) {
  run_next();
  return G_SOURCE_REMOVE;
}

static void on_load(WebKitWebView *v, WebKitLoadEvent event, gpointer data) {
  if (event == WEBKIT_LOAD_FINISHED) g_timeout_add(500, start, NULL);
}

static void activate(GtkApplication *app, gpointer data) {
  char **argv = data;
  gchar *page = NULL, *script = NULL;
  g_file_get_contents(argv[1], &page, NULL, NULL);
  g_file_get_contents(argv[2], &script, NULL, NULL);
  WebKitUserContentManager *scripts = webkit_user_content_manager_new();
  webkit_user_content_manager_add_script(
      scripts, webkit_user_script_new(script, WEBKIT_USER_CONTENT_INJECT_TOP_FRAME,
                                      WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, NULL, NULL));
  view = g_object_new(WEBKIT_TYPE_WEB_VIEW, "user-content-manager", scripts, NULL);
  webkit_web_view_set_zoom_level(view, atof(argv[3]));
  GtkWidget *window = gtk_application_window_new(app);
  gtk_window_set_child(GTK_WINDOW(window), GTK_WIDGET(view));
  g_signal_connect(view, "load-changed", G_CALLBACK(on_load), NULL);
  gtk_window_present(GTK_WINDOW(window));
  webkit_web_view_load_html(view, page, NULL);
}

int main(int argc, char **argv) {
  steps = argv + 4;
  count = argc - 4;
  GtkApplication *app = gtk_application_new(NULL, G_APPLICATION_NON_UNIQUE);
  g_signal_connect(app, "activate", G_CALLBACK(activate), argv);
  char *none[] = {argv[0], NULL};
  return g_application_run(G_APPLICATION(app), 1, none);
}
```

At `1`:

```text
{"fontSize":"16px","lineHeight":"24px","pRect":[360,72,560,72],"innerWidth":1280,"innerHeight":681,"htmlRect":[340,600],"bodyRect":[360,560],"dpr":1,"metrics":{"width":9.600032348632812,"height":24,"columns":58,"rows":33}}
{"slot":{"top":72,"left":360,"width":560,"height":72},"metrics":{"width":9.600032348632812,"height":24,"columns":58,"rows":33},"slotRect":[360,72,560,72]}
ink rows 13-40 78-93 102-117 126-141 150-165 222-232
```

At `1.25`:

```text
{"fontSize":"16px","lineHeight":"24px","pRect":[232,72,560,72],"innerWidth":1024,"innerHeight":544,"htmlRect":[212,600],"bodyRect":[232,560],"dpr":1.25,"metrics":{"width":9.599996948242188,"height":24,"columns":58,"rows":27}}
{"slot":{"top":72,"left":232,"width":560,"height":72},"metrics":{"width":9.599996948242188,"height":24,"columns":58,"rows":27},"slotRect":[232,72,560,72]}
ink rows 16-51 97-116 127-146 157-176 187-206 278-290
```

WebKitGTK's zoom level drew the page as `WKWebView`'s page zoom did, its lengths in CSS pixels and its lines 30 pixels apart.
