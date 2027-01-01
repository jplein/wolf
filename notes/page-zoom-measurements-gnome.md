# Measurements: a GNOME page at a font scale

Last verified at commit `29366ceeab91d8d9810f072b155943818ea8d0bd`.

The readings behind [a page at its tab's font scale](crates-wolf-gnome-src-preview-decisions.md#a-page-at-its-tabs-font-scale): what WebKitGTK 2.54.1's zoom level does to a page whose zoom changes while it is loaded, under `cage` on the Linux worker. [Measurements: a page at a font scale](page-zoom-measurements.md) holds the zoom set before a load, in both engines.

## The program

`probe PAGE DIR PLAN` loads `PAGE` into a WebKitGTK view, in a window `cage` makes 1280 by 720, with the user scripts a pane's view carries, `ACTIVE_RANGE_SCRIPT`, `PAGE_GRID_JS` and `PAGE_MOUSE_JS`, read from `DIR`. Once the page has loaded it runs `PLAN` a line at a time, and prints each message the page posts to `wolfPageGrid` or `wolfPageMouse` as it comes, with the zoom level then.

A plan's line sets the zoom level (`zoom Z`), runs a step as an async function's body and prints its answer (`js FILE`), or evaluates a file as it is (`raw FILE`). It can also wait (`wait MS`), load the page again (`load`), print a snapshot's ink rows, the box of its red pixels and the ink in each of its 24 right columns (`snap LABEL`), send a line to `wolf-pointer-inject` (`ptr LINE`), run a shell command (`sh LINE`) or print the view's bounds (`bounds`).

```c
// probe PAGE SCRIPTDIR PLAN [MARGIN_END]: a WebKitGTK view under cage running PLAN's commands.
#include <gtk/gtk.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <webkit/webkit.h>

static WebKitWebView *view;
static GtkWidget *window;
static char **lines;
static int count, next, loads, ptr_seq;
static gchar *page_html;
static FILE *ptr_in;

static void run_next(void);
static gboolean resume(gpointer data) { run_next(); return G_SOURCE_REMOVE; }

static void on_message(WebKitUserContentManager *m, JSCValue *v, gpointer name) {
  gchar *s = jsc_value_to_string(v);
  printf("msg %s %s zoom=%g\n", (char *)name, s, webkit_web_view_get_zoom_level(view));
  g_free(s);
}

static int is_ink(guchar *q, int corner) { return abs((q[0] + q[1] + q[2]) / 3 - corner) > 64; }

static void on_snapshot(GObject *source, GAsyncResult *result, gpointer label) {
  GError *error = NULL;
  GdkTexture *texture = webkit_web_view_get_snapshot_finish(view, result, &error);
  if (!texture) { printf("snap %s failed %s\n", (char *)label, error->message); run_next(); return; }
  int w = gdk_texture_get_width(texture), h = gdk_texture_get_height(texture);
  guchar *px = g_malloc(w * h * 4);
  gdk_texture_download(texture, px, w * 4);
  int corner = (px[0] + px[1] + px[2]) / 3, start = -1, shown = 0;
  printf("snap %s %dx%d ink rows", (char *)label, w, h);
  for (int y = 0; y <= h && shown < 8; y++) {
    int ink = 0;
    for (int x = 0; y < h && x < w - 40 && !ink; x++) ink = is_ink(px + (y * w + x) * 4, corner);
    if (ink && start < 0) start = y;
    if (!ink && start >= 0) printf(" %d-%d", start, y - 1), start = -1, shown++;
  }
  // The bounding box of pure red pixels (a probe box), and the right edge's ink columns.
  int rx0 = w, ry0 = h, rx1 = -1, ry1 = -1;
  for (int y = 0; y < h; y++)
    for (int x = 0; x < w; x++) {
      guchar *q = px + (y * w + x) * 4;  // GDK_MEMORY_DEFAULT is B8G8R8A8 premultiplied
      if (q[2] > 200 && q[1] < 60 && q[0] < 60) {
        if (x < rx0) rx0 = x;
        if (y < ry0) ry0 = y;
        if (x > rx1) rx1 = x;
        if (y > ry1) ry1 = y;
      }
    }
  printf(" | red %d,%d-%d,%d | right ink cols", rx0, ry0, rx1, ry1);
  for (int x = w - 24; x < w; x++) {
    int n = 0;
    for (int y = 0; y < h; y++) n += abs((px[(y * w + x) * 4] + px[(y * w + x) * 4 + 1] + px[(y * w + x) * 4 + 2]) / 3 - corner) > 16;
    printf(" %d", n);
  }
  printf("\n");
  g_free(px);
  g_object_unref(texture);
  run_next();
}

static void on_step(GObject *source, GAsyncResult *result, gpointer label) {
  GError *error = NULL;
  JSCValue *value = webkit_web_view_evaluate_javascript_finish(view, result, &error);
  gchar *s = value ? jsc_value_to_string(value) : g_strdup(error->message);
  printf("js %s: %s\n", (char *)label, s);
  g_free(s);
  run_next();
}

static void on_call(GObject *source, GAsyncResult *result, gpointer label) {
  GError *error = NULL;
  JSCValue *value = webkit_web_view_call_async_javascript_function_finish(view, result, &error);
  gchar *s = value ? jsc_value_to_string(value) : g_strdup(error->message);
  printf("js %s: %s\n", (char *)label, s);
  g_free(s);
  run_next();
}

static void on_load(WebKitWebView *v, WebKitLoadEvent event, gpointer data) {
  if (event == WEBKIT_LOAD_FINISHED) { loads++; g_timeout_add(700, resume, NULL); }
}

static void run_next(void) {
  if (next == count) { fflush(stdout); exit(0); }
  char *line = lines[next++];
  if (!*line || line[0] == '#') { run_next(); return; }
  if (!strncmp(line, "zoom ", 5)) {
    double z = atof(line + 5);
    webkit_web_view_set_zoom_level(view, z);
    printf("zoom set %g get %g\n", z, webkit_web_view_get_zoom_level(view));
    run_next();
  } else if (!strncmp(line, "js ", 3) || !strncmp(line, "raw ", 4)) {
    int raw = line[0] == 'r';
    gchar *body = NULL;
    char *file = line + (raw ? 4 : 3);
    if (!g_file_get_contents(file, &body, NULL, NULL)) { printf("no file %s\n", file); exit(3); }
    if (raw) {
      webkit_web_view_evaluate_javascript(view, body, -1, NULL, NULL, NULL, on_step, file);
    } else {
      gchar *wrapped = g_strdup_printf("const v = await (async () => {\n%s\n})();\nreturn JSON.stringify(v) ?? 'null';", body);
      webkit_web_view_call_async_javascript_function(view, wrapped, -1, NULL, NULL, NULL, NULL, on_call, file);
      g_free(wrapped);
    }
  } else if (!strncmp(line, "wait ", 5)) {
    g_timeout_add(atoi(line + 5), resume, NULL);
  } else if (!strcmp(line, "load")) {
    printf("load at zoom %g\n", webkit_web_view_get_zoom_level(view));
    webkit_web_view_load_html(view, page_html, NULL);
  } else if (!strncmp(line, "snap ", 5)) {
    webkit_web_view_get_snapshot(view, WEBKIT_SNAPSHOT_REGION_VISIBLE, WEBKIT_SNAPSHOT_OPTIONS_NONE, NULL, on_snapshot, line + 5);
  } else if (!strncmp(line, "ptr ", 4)) {
    fprintf(ptr_in, "%s\n", line + 4);
    fflush(ptr_in);
    ptr_seq++;
    gchar *want = g_strdup_printf("ok %d\n", ptr_seq);
    for (int i = 0; i < 500; i++) {
      gchar *out = NULL;
      g_file_get_contents(getenv("PTR_OUT"), &out, NULL, NULL);
      int got = out && strstr(out, want);
      g_free(out);
      if (got) break;
      usleep(10000);
    }
    g_free(want);
    printf("ptr %s\n", line + 4);
    g_timeout_add(300, resume, NULL);
  } else if (!strncmp(line, "sh ", 3)) {
    fflush(stdout);
    int s = system(line + 3);
    printf("sh %s -> %d\n", line + 3, s);
    g_timeout_add(500, resume, NULL);
  } else if (!strcmp(line, "bounds")) {
    graphene_rect_t b;
    gboolean ok = gtk_widget_compute_bounds(GTK_WIDGET(view), window, &b);
    printf("bounds ok=%d view %g,%g %gx%g window %dx%d scale %d\n", ok, b.origin.x, b.origin.y, b.size.width, b.size.height,
           gtk_widget_get_width(window), gtk_widget_get_height(window), gtk_widget_get_scale_factor(window));
    run_next();
  } else {
    printf("unknown %s\n", line);
    exit(4);
  }
}

static void add_script(WebKitUserContentManager *m, const char *dir, const char *name) {
  gchar *path = g_build_filename(dir, name, NULL), *src = NULL;
  if (!g_file_get_contents(path, &src, NULL, NULL)) { printf("no script %s\n", path); exit(3); }
  webkit_user_content_manager_add_script(m, webkit_user_script_new(src, WEBKIT_USER_CONTENT_INJECT_TOP_FRAME, WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, NULL, NULL));
}

static void activate(GtkApplication *app, gpointer data) {
  char **argv = data;
  g_file_get_contents(argv[1], &page_html, NULL, NULL);
  WebKitUserContentManager *m = webkit_user_content_manager_new();
  add_script(m, argv[2], "active_range.js");
  add_script(m, argv[2], "PAGE_GRID_JS.js");
  add_script(m, argv[2], "PAGE_MOUSE_JS.js");
  webkit_user_content_manager_register_script_message_handler(m, "wolfPageGrid", NULL);
  webkit_user_content_manager_register_script_message_handler(m, "wolfPageMouse", NULL);
  g_signal_connect(m, "script-message-received::wolfPageGrid", G_CALLBACK(on_message), "grid");
  g_signal_connect(m, "script-message-received::wolfPageMouse", G_CALLBACK(on_message), "mouse");
  WebKitSettings *settings = webkit_settings_new();
  g_object_set(settings, "enable-javascript-markup", FALSE, NULL);
  if (getenv("MINFONT")) g_object_set(settings, "minimum-font-size", (guint)atoi(getenv("MINFONT")), NULL);
  {
    guint n = 0;
    GParamSpec **specs = g_object_class_list_properties(G_OBJECT_GET_CLASS(settings), &n);
    for (guint i = 0; i < n; i++) {
      const char *name = g_param_spec_get_name(specs[i]);
      if (strstr(name, "font-size") || strstr(name, "zoom") || strstr(name, "logical")) {
        GValue v = G_VALUE_INIT;
        g_value_init(&v, specs[i]->value_type);
        g_object_get_property(G_OBJECT(settings), name, &v);
        gchar *t = g_strdup_value_contents(&v);
        printf("setting %s = %s\n", name, t);
        g_free(t);
        g_value_unset(&v);
      }
    }
    g_free(specs);
  }
  view = g_object_new(WEBKIT_TYPE_WEB_VIEW, "user-content-manager", m, "settings", settings, NULL);
  double z0 = getenv("ZOOM0") ? atof(getenv("ZOOM0")) : 1.0;
  webkit_web_view_set_zoom_level(view, z0);
  window = gtk_application_window_new(app);
  GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
  gtk_widget_set_margin_end(GTK_WIDGET(view), getenv("MARGIN_END") ? atoi(getenv("MARGIN_END")) : 0);
  gtk_widget_set_vexpand(GTK_WIDGET(view), TRUE);
  gtk_box_append(GTK_BOX(box), GTK_WIDGET(view));
  gtk_window_set_child(GTK_WINDOW(window), box);
  g_signal_connect(view, "load-changed", G_CALLBACK(on_load), NULL);
  gtk_window_present(GTK_WINDOW(window));
  printf("zoom0 %g\n", webkit_web_view_get_zoom_level(view));
  webkit_web_view_load_html(view, page_html, NULL);
}

int main(int argc, char **argv) {
  setbuf(stdout, NULL);
  gchar *plan = NULL;
  g_file_get_contents(argv[3], &plan, NULL, NULL);
  lines = g_strsplit(plan, "\n", -1);
  count = g_strv_length(lines);
  next = 0;
  if (getenv("PTR_IN")) ptr_in = fopen(getenv("PTR_IN"), "w");
  GtkApplication *app = gtk_application_new(NULL, G_APPLICATION_NON_UNIQUE);
  g_signal_connect(app, "activate", G_CALLBACK(activate), argv);
  char *none[] = {argv[0], NULL};
  return g_application_run(G_APPLICATION(app), 1, none);
}
```

`page.html` is the macOS probe's page for [the note's `page.md`](page-zoom-measurements.md#the-page-and-the-steps), from `tools/webview-probe.sh --markdown page.md --root-style 'box-sizing:border-box;padding:8px' --js 'return "<!DOCTYPE html>" + document.documentElement.outerHTML;'`. Its fonts went to Linux as names and came back inlined from the snapshot's `crates/wolf-core/src/markdown/assets/`, and the scripts were read from the snapshot's sources, by `fill.py`:

```python
import re,sys,base64,os
repo, out = sys.argv[1], sys.argv[2]
t=open("page.tpl.html").read()
def font(m):
    return base64.b64encode(open(os.path.join(repo,"crates/wolf-core/src/markdown/assets",m.group(1)),"rb").read()).decode()
open(os.path.join(out,"page.html"),"w").write(re.sub(r'@@FONT:([^@]+)@@',font,t))
src=open(os.path.join(repo,"crates/wolf-core/src/markdown/active_range.rs")).read()
head="pub const ACTIVE_RANGE_SCRIPT: &str = concat!("
i=src.index(head)+len(head); outp=[]
while True:
    m=re.compile(r'\s*').match(src,i); i=m.end()
    if src.startswith(');',i): break
    if src.startswith('r##"',i): j=src.index('"##',i+4); outp.append(src[i+4:j]); i=j+3
    elif src.startswith('r#"',i): j=src.index('"#',i+3); outp.append(src[i+3:j]); i=j+2
    elif src.startswith('overscan_rows!()',i): outp.append('4'); i+=16
    elif src.startswith('hold_ms!()',i): outp.append('150'); i+=10
    elif src.startswith(',',i): i+=1
    elif src.startswith('//',i): i=src.index('\n',i)
    else: raise SystemExit("unparsed at "+src[i:i+40])
open(os.path.join(out,"active_range.js"),"w").write(''.join(outp))
pp=open(os.path.join(repo,"crates/wolf-gnome/src/preview/page_presentation.rs")).read()
for n in ["PAGE_GRID_JS","PAGE_MOUSE_JS"]:
    k=pp.index('pub const %s: &str = "'%n)+len('pub const %s: &str = "'%n); j=pp.index('";\n',k)
    open(os.path.join(out,n+".js"),"w").write(pp[k:j].replace('\\\\','\\'))
print("filled", os.path.getsize(os.path.join(out,"page.html")), os.path.getsize(os.path.join(out,"active_range.js")))
```

`run.sh DIR PLAN [pointer] [scale]` builds the program in a `mktemp -d /tmp/p.XXXXXX` directory and runs it under `cage` as `tools/webview-probe.sh` runs its program, first setting the output's scale through `wlr-randr` when given one, and first starting `wolf-pointer-inject` with `pointer`:

```sh
# run.sh DIR PLAN [pointer] [scale]: builds the probe in DIR and runs PLAN under cage.
d="$1"; plan="$2"; mode="${3:-}"; scale="${4:-}"
cd "$d" || exit 9
if [ ! -x probe ]; then
  [ -f page.html ] || python3 fill.py /workspace "$d" || exit 9
  gcc -O1 -o probe probe.c $(pkg-config --cflags --libs webkitgtk-6.0 gtk4) -lm 2>&1 | grep -v warning | head -20
fi
cat >bus.conf <<BUS
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <keep_umask/>
  <listen>unix:dir=$d</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
BUS
mkdir -p cache data config
cat >inner.sh <<'INNER'
d="$1"; plan="$2"; mode="$3"; scale="$4"
cd "$d"
if [ -n "$scale" ]; then
  out=$(wlr-randr | head -1 | cut -d' ' -f1)
  wlr-randr --output "$out" --scale "$scale"; echo "randr scale $scale on $out -> $?"
  sleep 1
  wlr-randr | head -12
fi
if [ "$mode" = pointer ]; then
  rm -f ptr_in ptr_out; mkfifo ptr_in; exec 3<>ptr_in
  wolf-pointer-inject <ptr_in >ptr_out 2>ptr_err &
  for i in $(seq 100); do grep -q ready ptr_out 2>/dev/null && break; sleep 0.1; done
  cat ptr_out
  export PTR_IN="$d/ptr_in" PTR_OUT="$d/ptr_out"
fi
timeout 100 ./probe "$d/page.html" "$d" "$plan" 2>probe.err
echo "probe exit $?"
[ "$mode" = pointer ] && { echo quit >&3; sleep 0.5; cat ptr_err | tail -3; }
exit 0
INNER
env -u DBUS_SESSION_BUS_ADDRESS -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u DISPLAY \
  HOME="$d" XDG_RUNTIME_DIR="$d" XDG_CACHE_HOME="$d/cache" XDG_DATA_HOME="$d/data" \
  XDG_CONFIG_HOME="$d/config" GSETTINGS_BACKEND=memory MINFONT="${MINFONT:-}" WLR_BACKENDS=headless \
  WLR_LIBINPUT_NO_DEVICES=1 \
  timeout 140 cage -- dbus-run-session --config-file="$d/bus.conf" -- sh "$d/inner.sh" "$d" "$d/$plan" "$mode" "$scale" >cage.log 2>&1
echo "cage exit $?"
grep -v -i "^libEGL\|MESA\|Bubblewrap\|^\[" cage.log | head -120
tail -5 probe.err
```

Plans A to D ran before the program gained its `MINFONT` and settings lines and `run.sh` its `MINFONT` and its `[ -f page.html ]`, and plan A before `run.sh`'s two `timeout`s. `run2.sh` and `run3.sh` run it for the text floor:

```sh
# run2.sh DIR
d="$1"
sh "$d/run.sh" "$d" plan_e.txt | grep -v "^00:00" | cut -c1-260
rm -f "$d/probe"
MINFONT=1 sh "$d/run.sh" "$d" plan_e.txt | grep -v "^00:00" | cut -c1-260
# run3.sh DIR
d="$1"
sh "$d/run.sh" "$d" plan_f.txt | grep "js sizes"
```

## The steps

`install.js` counts the page's `resize` events, fixes a red 40 by 40 box at 200, 150 and keeps each `mousedown`'s point and target:

```js
window.__resizes = 0;
window.addEventListener("resize", () => {
  window.__resizes++;
});
const box = document.createElement("div");
box.id = "redbox";
box.style.cssText = "position:fixed;left:200px;top:150px;width:40px;height:40px;background:#ff0000;z-index:9";
document.documentElement.appendChild(box);
window.__downs = [];
document.addEventListener(
  "mousedown",
  (e) => {
    const t = document.elementFromPoint(e.clientX, e.clientY);
    window.__downs.push([e.clientX, e.clientY, e.screenX, e.screenY, t && t.id]);
  },
  true,
);
return "installed";
```

`read.js` waits for `metrics()` as the earlier note's does and reads the first paragraph, the root, the viewport and the counts:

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
const b = document.body.getBoundingClientRect();
const top = document.elementFromPoint(300, 5);
return {
  fs: cs.fontSize,
  lh: cs.lineHeight,
  p: [r.left, r.top, r.width, r.height],
  iw: innerWidth,
  ih: innerHeight,
  vvw: visualViewport.width,
  cw: html.clientWidth,
  sw: html.scrollWidth,
  sh: html.scrollHeight,
  html: [hr.left, hr.width],
  body: [b.left, b.width],
  dpr: devicePixelRatio,
  sy: scrollY,
  resizes: window.__resizes,
  m,
  top: top && (top.textContent || "").slice(0, 30),
  downs: window.__downs,
  style: html.getAttribute("style"),
};
```

Each `style_*.js` sets the root style a pane gives at a zoom: `style_full_1.js` `box-sizing:border-box;padding:20px`, and `style_full_125.js` and `style_full_11.js` the same padding over 1.25 and 1.1. `style_cap_1.js` adds the cap `max-width:762.57px;margin-left:auto;margin-right:auto`, and `style_cap_125.js` has the padding and the cap over 1.25, `padding:16px;max-width:610.056px`. `askgrid.js` is `PAGE_GRID_JS`'s ask, `window.__wolfReportGrid && window.__wolfReportGrid();`.

`tall.js` appends 150 paragraphs, and `scroll3000.js` scrolls to 3000 and waits two animation frames:

```js
for (let i = 0; i < 150; i++) {
  const q = document.createElement("p");
  q.textContent = "Filler paragraph number " + i + " with some words in it to make it wrap a little on a narrow column.";
  document.body.appendChild(q);
}
return document.documentElement.scrollHeight;

window.scrollTo(0, 3000);
await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
return [scrollY, document.documentElement.scrollHeight];
```

## A zoom change on a loaded page

`run.sh "$d" plan_a.txt`, its plan:

```text
sh wlr-randr
bounds
js install.js
js style_cap_1.js
js read.js
snap z1-cap
zoom 1.25
js read.js
raw askgrid.js
wait 600
js read.js
js style_cap_125.js
raw askgrid.js
wait 300
js read.js
snap z125-cap
js style_full_125.js
wait 300
js read.js
snap z125-full
load
js install.js
js read.js
zoom 1.1
js style_full_11.js
wait 400
js read.js
zoom 0.2
js read.js
zoom 12
js read.js
zoom 1
js style_full_1.js
js tall.js
wait 300
js read.js
snap tall-z1-still
js scroll3000.js
wait 100
js read.js
snap tall-z1-scrolled
zoom 1.25
js style_full_125.js
wait 500
js read.js
snap tall-z125-after
js scroll3000.js
wait 100
js read.js
snap tall-z125-scrolled
```

It printed, after `wlr-randr`'s listing of `HEADLESS-1` at 1280 by 720 and a scale of 1:

```text
zoom0 1
bounds ok=1 view 0,39 1280x681 window 1280x720 scale 1
js install.js: "installed"
js style_cap_1.js: "cap 1"
js read.js: {"fs":"16px","lh":"24px","p":[278.71875,92,722.5625,48],"iw":1280,"ih":681,"vvw":1280,"cw":1280,"sw":1280,"sh":681,"html":[258.71875,762.5625],"body":[278.71875,722.5625],"dpr":1,"sy":0,"resizes":0,"m":{"width":9.600032348632812,"height":24,"columns":75,"rows":33},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:20px;max-width:762.57px;margin-left:auto;margin-right:auto"}
snap z1-cap 1280x681 ink rows 33-60 98-113 122-137 146-189 218-228 | red 200,150-239,189 | right ink cols 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
zoom set 1.25 get 1.25
msg grid [75,27] zoom=1.25
js read.js: {"fs":"16px","lh":"24px","p":[150.71250915527344,92,722.5625,48],"iw":1024,"ih":544,"vvw":1024,"cw":1024,"sw":1024,"sh":545,"html":[130.71250915527344,762.5625],"body":[150.71250915527344,722.5625],"dpr":1.25,"sy":0,"resizes":1,"m":{"width":9.599996948242188,"height":24,"columns":75,"rows":27},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:20px;max-width:762.57px;margin-left:auto;margin-right:auto"}
msg grid [75,27] zoom=1.25
js askgrid.js: asked
js read.js: {"fs":"16px","lh":"24px","p":[150.71250915527344,92,722.5625,48],"iw":1024,"ih":544,"vvw":1024,"cw":1024,"sw":1024,"sh":545,"html":[130.71250915527344,762.5625],"body":[150.71250915527344,722.5625],"dpr":1.25,"sy":0,"resizes":1,"m":{"width":9.599996948242188,"height":24,"columns":75,"rows":27},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:20px;max-width:762.57px;margin-left:auto;margin-right:auto"}
js style_cap_125.js: "cap 1.25"
msg grid [60,27] zoom=1.25
js askgrid.js: asked
js read.js: {"fs":"16px","lh":"24px","p":[222.97500610351562,88,578.0499877929688,48],"iw":1024,"ih":544,"vvw":1024,"cw":1024,"sw":1024,"sh":545,"html":[206.97500610351562,610.0499877929688],"body":[222.97500610351562,578.0499877929688],"dpr":1.25,"sy":0,"resizes":1,"m":{"width":9.599996948242188,"height":24,"columns":60,"rows":27},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:16px;max-width:610.056px;margin-left:auto;margin-right:auto"}
snap z125-cap 1280x681 ink rows 36-71 117-136 147-166 177-237 268-280 | red 250,188-299,237 | right ink cols 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
js style_full_125.js: "full 1.25"
js read.js: {"fs":"16px","lh":"24px","p":[16,88,992,48],"iw":1024,"ih":544,"vvw":1024,"cw":1024,"sw":1024,"sh":545,"html":[0,1024],"body":[16,992],"dpr":1.25,"sy":0,"resizes":1,"m":{"width":9.599996948242188,"height":24,"columns":103,"rows":27},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:16px"}
snap z125-full 1280x681 ink rows 36-71 117-136 147-166 177-237 268-280 | red 250,188-299,237 | right ink cols 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
load at zoom 1.25
js install.js: "installed"
js read.js: {"fs":"16px","lh":"24px","p":[8,80,1008,48],"iw":1024,"ih":544,"vvw":1024,"cw":1024,"sw":1024,"sh":545,"html":[0,1024],"body":[8,1008],"dpr":1.25,"sy":0,"resizes":0,"m":{"width":9.599996948242188,"height":24,"columns":105,"rows":27},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:8px"}
zoom set 1.1 get 1.1
js style_full_11.js: "full 1.1"
msg grid [117,30] zoom=1.1
js read.js: {"fs":"16px","lh":"24px","p":[18.18181800842285,90.17044830322266,1127.272705078125,23.99147605895996],"iw":1163,"ih":619,"vvw":1163.6363525390625,"cw":1164,"sw":1164,"sh":619,"html":[0,1163.6363525390625],"body":[18.18181800842285,1127.272705078125],"dpr":1.100000023841858,"sy":0,"resizes":1,"m":{"width":9.596663818359374,"height":24,"columns":117,"rows":30},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:18.181818181818183px"}
zoom set 0.2 get 0.2
js read.js: {"fs":"45px","lh":"24px","p":[18.125,90.078125,6363.75,26.953125],"iw":6400,"ih":3405,"vvw":6400,"cw":6400,"sw":6399,"sh":3404,"html":[0,6400],"body":[18.125,6363.75],"dpr":0.20000000298023224,"sy":0,"resizes":1,"m":{"width":27.00015869140625,"height":24,"columns":235,"rows":146},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:18.181818181818183px"}
zoom set 12 get 12
msg grid [235,146] zoom=12
js read.js: {"fs":"16px","lh":"24px","p":[18.18099021911621,186.18099975585938,70.3046875,480],"iw":106,"ih":56,"vvw":106.66666412353516,"cw":106,"sw":106,"sh":876,"html":[0,106.66667175292969],"body":[18.18099021911621,70.3046875],"dpr":12,"sy":0,"resizes":2,"m":{"width":9.600009155273437,"height":24,"columns":7,"rows":7},"top":null,"downs":[],"style":"box-sizing:border-box;padding:18.181818181818183px"}
zoom set 1 get 1
msg grid [7,7] zoom=1
js style_full_1.js: "full 1"
msg grid [129,33] zoom=1
js tall.js: 7432
js read.js: {"fs":"16px","lh":"24px","p":[20,92,1240,24],"iw":1280,"ih":681,"vvw":1280,"cw":1280,"sw":1280,"sh":7432,"html":[0,1280],"body":[20,1240],"dpr":1,"sy":0,"resizes":4,"m":{"width":9.600032348632812,"height":24,"columns":129,"rows":33},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:20px"}
snap tall-z1-still 1280x681 ink rows 33-60 98-113 122-137 150-189 194-204 242-257 290-305 338-353 | red 200,150-239,189 | right ink cols 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
js scroll3000.js: [3000,7432]
js read.js: {"fs":"16px","lh":"24px","p":[20,-2908,1240,24],"iw":1280,"ih":681,"vvw":1280,"cw":1280,"sw":1280,"sh":7432,"html":[0,1280],"body":[20,1240],"dpr":1,"sy":3000,"resizes":4,"m":{"width":9.600032348632812,"height":24,"columns":129,"rows":33},"top":"000000000000000000000000000000","downs":[],"style":"box-sizing:border-box;padding:20px"}
snap tall-z1-scrolled 1280x681 ink rows 26-41 74-89 122-137 150-189 218-233 266-281 314-329 362-377 | red 200,150-239,189 | right ink cols 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
zoom set 1.25 get 1.25
js style_full_125.js: "full 1.25"
msg grid [103,27] zoom=1.25
js read.js: {"fs":"16px","lh":"24px","p":[16,-2912,992,48],"iw":1024,"ih":544,"vvw":1024,"cw":1024,"sw":1024,"sh":7448,"html":[0,1024],"body":[16,992],"dpr":1.25,"sy":3000,"resizes":5,"m":{"width":9.599996948242188,"height":24,"columns":103,"rows":27},"top":"Filler paragraph number 57 wit","downs":[],"style":"box-sizing:border-box;padding:16px"}
snap tall-z125-after 1280x681 ink rows 0-16 56-76 116-136 176-256 296-316 356-376 416-436 476-496 | red 250,188-299,237 | right ink cols 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
js scroll3000.js: [3000,7448]
js read.js: {"fs":"16px","lh":"24px","p":[16,-2912,992,48],"iw":1024,"ih":544,"vvw":1024,"cw":1024,"sw":1024,"sh":7448,"html":[0,1024],"body":[16,992],"dpr":1.25,"sy":3000,"resizes":5,"m":{"width":9.599996948242188,"height":24,"columns":103,"rows":27},"top":"Filler paragraph number 57 wit","downs":[],"style":"box-sizing:border-box;padding:16px"}
snap tall-z125-scrolled 1280x681 ink rows 0-16 56-76 116-136 176-256 296-316 356-376 416-436 476-496 | red 250,188-299,237 | right ink cols 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
probe exit 0
```

A script sent at once after the zoom level read the view at the new zoom, its viewport the view's over the zoom and `devicePixelRatio` the zoom, and the page had fired one `resize` before it, at which `PAGE_GRID_JS` posted. A load kept the zoom level, as on macOS.

Under the root style for 1 the capped column stayed 722.56 CSS pixels wide, which the view drew 1.25 times as wide. Under the style for 1.25 it was 578.05, drawn 722.56 pixels wide as at 1, and `metrics()` answered 60 columns where it answered 75.

The snapshot drew the paragraph's lines 30 pixels apart where they were 24, and the red box at 250, 188 to 299, 237 where it stood at 200, 150 to 239, 189: a box's CSS pixels times the zoom. At 1.1 the root was the view's width over the zoom, 1163.64, `innerWidth` its whole part, and `scrollWidth` was `clientWidth` at 1.1, 1.25 and 12, so the page has no width to scroll sideways.

A page scrolled to 3000 kept `scrollY` at 3000 through the zoom, while its text wrapped again and its height grew from 7432 to 7448.

## A press under a zoom

`run.sh "$d" plan_b.txt pointer`, its plan:

```text
bounds
js install.js
zoom 1.25
js style_full_125.js
wait 500
js read.js
snap ptr-z125
ptr motion 275 252
ptr press 272
ptr release 272
wait 300
js read.js
js tall.js
zoom 1
js style_full_1.js
ptr motion 640 400
ptr axis 15 1
wait 250
sh grim -t ppm g1.ppm
zoom 1.25
js style_full_125.js
wait 300
ptr axis 15 1
wait 250
sh grim -t ppm g125.ppm
sh python3 cols.py g1.ppm g125.ppm
js read.js
```

`cols.py` counts, in each of a `grim` capture's 24 right columns, the pixels below the window's header that differ from the page's background, and the rows those of the sixth column from the right span:

```python
import sys
def load(f):
    d=open(f,'rb').read()
    parts=d.split(b'\n',3)
    w,h=map(int,parts[1].split()); return w,h,parts[3]
for f in sys.argv[1:]:
    w,h,px=load(f)
    bg=px[(400*w+1000)*3:(400*w+1000)*3+3]
    out=[]
    for x in range(w-24,w):
        n=0
        for y in range(39,h):
            q=px[(y*w+x)*3:(y*w+x)*3+3]
            if sum(abs(a-b) for a,b in zip(q,bg))>48: n+=1
        out.append(n)
    rows=[y for y in range(39,h) if sum(abs(a-b) for a,b in zip(px[(y*w+w-6)*3:(y*w+w-6)*3+3],bg))>48]
    print(f, w, h, "bg", list(bg), "right cols", out, "x=w-6 ink rows", (rows[0], rows[-1]) if rows else None)
```

It printed, after `wolf-pointer-inject`'s `ready extents=1280x720 manager_version=2 outputs=1`:

```text
zoom0 1
bounds ok=1 view 0,39 1280x681 window 1280x720 scale 1
js install.js: "installed"
zoom set 1.25 get 1.25
js style_full_125.js: "full 1.25"
msg grid [103,27] zoom=1.25
js read.js: {"fs":"16px","lh":"24px","p":[16,88,992,48],"iw":1024,"ih":544,"vvw":1024,"cw":1024,"sw":1024,"sh":545,"html":[0,1024],"body":[16,992],"dpr":1.25,"sy":0,"resizes":1,"m":{"width":9.599996948242188,"height":24,"columns":103,"rows":27},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:16px"}
snap ptr-z125 1280x681 ink rows 36-71 117-136 147-166 177-237 268-280 | red 250,188-299,237 | right ink cols 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
ptr motion 275 252
ptr press 272
msg mouse {"a":"press","x":220,"y":170,"n":1,"c":false,"s":false,"o":false} zoom=1.25
ptr release 272
msg mouse {"a":"release","x":220,"y":170,"n":1,"c":false,"s":false,"o":false} zoom=1.25
js read.js: {"fs":"16px","lh":"24px","p":[16,88,992,48],"iw":1024,"ih":544,"vvw":1024,"cw":1024,"sw":1024,"sh":545,"html":[0,1024],"body":[16,992],"dpr":1.25,"sy":0,"resizes":1,"m":{"width":9.599996948242188,"height":24,"columns":103,"rows":27},"top":"@font-face{font-family:'Source","downs":[[220,170,275,252,"redbox"]],"style":"box-sizing:border-box;padding:16px"}
js tall.js: 7448
zoom set 1 get 1
js style_full_1.js: "full 1"
ptr motion 640 400
msg grid [129,33] zoom=1
ptr axis 15 1
sh grim -t ppm g1.ppm -> 0
zoom set 1.25 get 1.25
msg grid [102,27] zoom=1.25
js style_full_125.js: "full 1.25"
ptr axis 15 1
sh grim -t ppm g125.ppm -> 0
g1.ppm 1280 720 bg [244, 244, 244] right cols [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 48, 48, 48, 0, 0, 0] x=w-6 ink rows (53, 100)
g125.ppm 1280 720 bg [244, 244, 244] right cols [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 36, 36, 36, 0, 0, 0] x=w-6 ink rows (58, 93)
sh python3 cols.py g1.ppm g125.ppm -> 0
js read.js: {"fs":"16px","lh":"24px","p":[16,-50.40000915527344,992,48],"iw":1024,"ih":544,"vvw":1024,"cw":1024,"sw":1024,"sh":7448,"html":[0,1024],"body":[16,992],"dpr":1.25,"sy":138,"resizes":3,"m":{"width":9.599996948242188,"height":24,"columns":103,"rows":27},"top":"A second paragraph.","downs":[[220,170,275,252,"redbox"]],"style":"box-sizing:border-box;padding:16px"}
probe exit 0
```

A press at the output's 275, 252 over a view at 0, 39 reached the page at 220, 170, on the red box, as `mousedown` and as `PAGE_MOUSE_JS`'s post: the view's point over the zoom, 170.4 rounded. So the point the page posts is in its own CSS pixels at any zoom, which `hit()` takes.

The page's scrollbar is WebKitGTK's overlay indicator, which no snapshot holds. After a wheel detent, `grim` drew it in three columns at the view's right edge, 48 rows tall at 1 and 36 at 1.25, so it keeps its width at a zoom, and `clientWidth` was `innerWidth`, so it takes none from the page.

## A display scaled by its compositor

`run.sh "$d" plan_c.txt '' 2` set `HEADLESS-1`'s scale to 2, which `wlr-randr` then listed, at 1280 by 720 pixels, and ran:

```text
bounds
js install.js
js style_full_1.js
wait 300
js read.js
snap s2-z1
zoom 1.25
js style_full_125.js
wait 300
js read.js
snap s2-z125
zoom 0.5
wait 300
js read.js
```

It printed:

```text
zoom0 1
bounds ok=1 view 0,39 640x321 window 640x360 scale 2
js install.js: "installed"
js style_full_1.js: "full 1"
js read.js: {"fs":"16px","lh":"24px","p":[20,92,600,48],"iw":640,"ih":321,"vvw":640,"cw":640,"sw":640,"sh":321,"html":[0,640],"body":[20,600],"dpr":2,"sy":0,"resizes":0,"m":{"width":9.600032348632812,"height":24,"columns":62,"rows":18},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:20px"}
snap s2-z1 1280x642 ink rows 64-123 196-227 244-275 292-379 437-457 | red 400,300-479,379 | right ink cols 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
zoom set 1.25 get 1.25
msg grid [49,15] zoom=1.25
js style_full_125.js: "full 1.25"
js read.js: {"fs":"16px","lh":"24px","p":[16,88,480,72],"iw":512,"ih":256,"vvw":512,"cw":512,"sw":512,"sh":296,"html":[0,512],"body":[16,480],"dpr":2.5,"sy":0,"resizes":1,"m":{"width":9.599996948242188,"height":24,"columns":50,"rows":15},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:16px"}
snap s2-z125 1280x642 ink rows 70-144 234-273 294-333 354-474 596-622 | red 500,375-599,474 | right ink cols 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
zoom set 0.5 get 0.5
msg grid [115,31] zoom=0.5
js read.js: {"fs":"18px","lh":"24px","p":[16,88,1248,48],"iw":1280,"ih":642,"vvw":1280,"cw":1280,"sw":1280,"sh":642,"html":[0,1280],"body":[16,1248],"dpr":1,"sy":0,"resizes":2,"m":{"width":10.8000634765625,"height":24,"columns":115,"rows":31},"top":"@font-face{font-family:'Source","downs":[],"style":"box-sizing:border-box;padding:16px"}
probe exit 0
```

At a scale factor of 2 the window was 640 by 360 of GTK's pixels. The page read the view's width in GTK's pixels over the zoom, 640 and then 512, and `devicePixelRatio` the zoom times 2, and the snapshot, in device pixels, drew the red box at its CSS place times 2 and then times 2.5. So a CSS pixel is the zoom's GTK pixels at any scale factor, and the scale factor is the device's alone.

## A picture

`run.sh "$d" plan_d.txt` drew a 40 by 20 picture, `img.js`, and read it again at 1.25, `imgread.js`:

```js
const c = document.createElement("canvas");
c.width = 40;
c.height = 20;
const g = c.getContext("2d");
g.fillStyle = "#ff0000";
g.fillRect(0, 0, 40, 20);
const img = document.createElement("img");
img.id = "pic";
const loaded = new Promise((r) => {
  img.onload = r;
});
img.src = c.toDataURL("image/png");
const para = document.createElement("p");
para.appendChild(img);
document.body.insertBefore(para, document.body.firstChild.nextSibling);
await loaded;
await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
const r = img.getBoundingClientRect();
return [r.left, r.top, r.width, r.height, getComputedStyle(img).maxWidth];

const r = document.getElementById("pic").getBoundingClientRect();
return [r.left, r.top, r.width, r.height, devicePixelRatio, innerWidth];
```

```text
js style_full_1.js
js img.js
snap img-z1
zoom 1.25
js style_full_125.js
wait 400
js imgread.js
snap img-z125
```

It printed:

```text
zoom0 1
js style_full_1.js: "full 1"
js img.js: [20,20,40,20,"100%"]
snap img-z1 1280x681 ink rows 20-39 83-110 148-163 172-187 244-254 | red 20,20-59,39 | right ink cols 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
zoom set 1.25 get 1.25
js style_full_125.js: "full 1.25"
msg grid [103,27] zoom=1.25
js imgread.js: [16,16,40,20,1.25,1024]
snap img-z125 1280x681 ink rows 20-44 99-134 180-199 210-229 240-259 331-343 | red 20,20-69,44 | right ink cols 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
probe exit 0
```

The picture kept its 40 by 20 CSS box and the view drew it 50 by 25, so a picture grows with its text.

## The text floor

With `MINFONT` unset and then `MINFONT=1`, which sets the view's `minimum-font-size` setting, `run2.sh` ran:

```text
js style_full_1.js
js read.js
zoom 0.5
wait 300
js read.js
zoom 0.25
wait 300
js read.js
```

Both runs printed the same readings, and the program's settings lines `default-font-size = 16`, `default-monospace-font-size = 13`, `minimum-font-size = 0` or `1` and `zoom-text-only = FALSE`, and no setting whose name holds `logical`. The paragraph's computed font size read `16px` at 1, `18px` at 0.5 and `36px` at 0.25, and its line height `24px` at each.

`sizes.js` appends spans set at 8, 9, 12, 14, 16 and 24 pixels and reads their computed sizes and the code block's:

```js
const out = {};
for (const px of [8, 9, 12, 14, 16, 24]) {
  const s = document.createElement("span");
  s.id = "sz" + px;
  s.style.fontSize = px + "px";
  s.textContent = "x";
  document.body.appendChild(s);
}
await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
for (const px of [8, 9, 12, 14, 16, 24]) out[px] = getComputedStyle(document.getElementById("sz" + px)).fontSize;
const code = document.querySelector("pre code");
out.code = code ? getComputedStyle(code).fontSize : null;
out.dpr = devicePixelRatio;
return out;
```

`run3.sh` ran it at 1, 0.5, 0.75 and 1.25, and printed:

```text
js sizes.js: {"8":"8px","9":"9px","12":"12px","14":"14px","16":"16px","24":"24px","code":"14px","dpr":1}
js sizes.js: {"8":"8px","9":"18px","12":"18px","14":"18px","16":"18px","24":"24px","code":"18px","dpr":0.5}
js sizes.js: {"8":"8px","9":"12px","12":"12px","14":"14px","16":"16px","24":"24px","code":"14px","dpr":0.75}
js sizes.js: {"8":"8px","9":"9px","12":"12px","14":"14px","16":"16px","24":"24px","code":"14px","dpr":1.25}
```

So under a zoom below 1, WebKitGTK computes a text set at 9 CSS pixels or more at no less than 9 of the view's pixels over the zoom, and leaves a text set below 9 and a line height as they are. No setting of its API moves that floor.

`WKWebView` has none. This program, built in the macOS worker with `xcrun swiftc -module-cache-path "$p/mc" -o probe probe.swift`, loads a 16 pixel and a 12 pixel paragraph into a never-shown 800 by 600 view and reads their computed sizes at each `pageZoom`:

```swift
import AppKit
import WebKit

@MainActor
final class Probe: NSObject, WKNavigationDelegate {
  var finished = false
  var answer: Any?
  var web: WKWebView!
  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { finished = true }
  func wait(_ done: () -> Bool) {
    let deadline = Date().addingTimeInterval(20)
    while !done() && Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) }
  }
  func run() {
    let frame = NSRect(x: 0, y: 0, width: 800, height: 600)
    let window = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
    web = WKWebView(frame: frame, configuration: WKWebViewConfiguration())
    web.navigationDelegate = self
    window.contentView = web
    web.loadHTMLString("<p id=a style='font-size:16px'>x</p><p id=b style='font-size:12px'>y</p>", baseURL: nil)
    wait { finished }
    for z in [1.0, 0.5, 0.25] {
      web.pageZoom = z
      answer = nil
      web.evaluateJavaScript("JSON.stringify([getComputedStyle(a).fontSize, getComputedStyle(b).fontSize, devicePixelRatio, innerWidth])") { v, _ in self.answer = v ?? "nil" }
      wait { answer != nil }
      print("pageZoom", z, answer!)
    }
  }
}
MainActor.assumeIsolated {
  _ = NSApplication.shared
  Probe().run()
}
```

Among the sandbox's warnings it printed:

```text
pageZoom 1.0 ["16px","12px",1,800]
pageZoom 0.5 ["16px","12px",0.5,1600]
pageZoom 0.25 ["16px","12px",0.25,3200]
```
