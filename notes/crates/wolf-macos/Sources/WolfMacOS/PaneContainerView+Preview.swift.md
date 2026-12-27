# `crates/wolf-macos/Sources/WolfMacOS/PaneContainerView+Preview.swift`

Last verified at commit `4603ec995c5747f4a61f950e6eb40f2d1b9bc7da`.

## A page's data store

`ensurePreviewWebView` builds a page's web view on `WKWebsiteDataStore.nonPersistent()`, a store of its own that keeps nothing on disk. On the default, persistent store, WebKit can leave a load the navigation delegate admitted unstarted: no `didStartProvisionalNavigation` comes, and the page never finishes loading. It happened while other processes loaded pages in WebKit at once, as a test target's parallel runs do, and not in one process alone. No page's script reads a cookie or web storage, so nothing a page does depends on what a persistent store keeps.

Measured on the macOS worker on 2026-12-26 by the probe below, whose `app` mode builds and loads a web view as the app does: page script off, handlers and document-start scripts in a content world, a `wolf-preview:` scheme handler and a style script at once, then a load 0.045 s later. Twelve copies at once, each making 30 loads, left 14 of 1,080 loads unstarted on the default store, none of 1,080 on a store of each web view's own and none of 1,080 on one store the process shares. One copy alone left none of 300.

Each stalled load had its policy decision and nothing after it, and the same load issued again finished each time. An untouched configuration with an `https:` base stalled too, 14 of 720 loads, and so did loads into one web view kept across them, 22 of 720, each stall's content process suspended as `_isSuspended` answers. With `inactiveSchedulingPolicy` set to `.none`, under which `_isSuspended` answered 0, 9 of 720 stalled. The host's load averages read from 9 to 35 during those runs, beside other work.

From the repository root:

```sh
p=$(mktemp -d "${TMPDIR:-/tmp}/x.XXXXXX")
cat >"$p/store.swift" <<'SWIFT'
import AppKit
import WebKit

// Loads a page into a fresh web view `iterations` times and prints each load that does not finish
// within 15 s, then whether the same load issued again finishes within 10 s. Modes:
// app: the app's configuration and its default store; app-ephemeral: a non-persistent store per
// web view; app-shared: one non-persistent store for the process; plain: an untouched
// configuration; reuse: every load into one web view; nosuspend: `inactiveSchedulingPolicy` .none.
let mode = CommandLine.arguments[1]
let iterations = Int(CommandLine.arguments[2])!
let tag = CommandLine.arguments[3]
let world = WKContentWorld.world(name: "probe")
let sharedStore = WKWebsiteDataStore.nonPersistent()

final class Handler: NSObject, WKURLSchemeHandler, WKScriptMessageHandler {
  func webView(_ w: WKWebView, start t: WKURLSchemeTask) { t.didFailWithError(URLError(.fileDoesNotExist)) }
  func webView(_ w: WKWebView, stop t: WKURLSchemeTask) {}
  func userContentController(_ u: WKUserContentController, didReceive m: WKScriptMessage) {}
}

final class Delegate: NSObject, WKNavigationDelegate {
  var events: [String] = []
  var started = false
  var finished = false
  func webView(
    _ w: WKWebView, decidePolicyFor a: WKNavigationAction,
    decisionHandler h: @escaping (WKNavigationActionPolicy) -> Void
  ) {
    events.append("policy"); h(a.navigationType == .other ? .allow : .cancel)
  }
  func webView(_ w: WKWebView, didStartProvisionalNavigation n: WKNavigation!) { events.append("start"); started = true }
  func webView(_ w: WKWebView, didCommit n: WKNavigation!) { events.append("commit") }
  func webView(_ w: WKWebView, didFinish n: WKNavigation!) { events.append("finish"); finished = true }
  func webView(_ w: WKWebView, didFail n: WKNavigation!, withError e: Error) { events.append("fail"); finished = true }
  func webView(_ w: WKWebView, didFailProvisionalNavigation n: WKNavigation!, withError e: Error) { events.append("failprov"); finished = true }
  func webViewWebContentProcessDidTerminate(_ w: WKWebView) { events.append("terminated") }
}

func spin(_ seconds: TimeInterval, until done: () -> Bool) -> Bool {
  let end = Date().addingTimeInterval(seconds)
  while Date() < end {
    if done() { return true }
    RunLoop.main.run(until: Date().addingTimeInterval(0.01))
  }
  return done()
}

func makeWebView(_ delegate: Delegate, in window: NSWindow) -> WKWebView {
  let config = WKWebViewConfiguration()
  if mode != "plain" {
    config.defaultWebpagePreferences.allowsContentJavaScript = false
    let handler = Handler()
    for name in ["a", "b", "c", "d", "e"] {
      config.userContentController.add(handler, contentWorld: world, name: name)
      config.userContentController.addUserScript(
        WKUserScript(
          source: "window.__\(name) = 1;", injectionTime: .atDocumentStart, forMainFrameOnly: true,
          in: world))
    }
    config.setURLSchemeHandler(handler, forURLScheme: "wolf-preview")
  }
  if mode == "app-ephemeral" { config.websiteDataStore = .nonPersistent() }
  if mode == "app-shared" { config.websiteDataStore = sharedStore }
  if mode == "nosuspend" { config.preferences.inactiveSchedulingPolicy = .none }
  let web = WKWebView(frame: .zero, configuration: config)
  web.navigationDelegate = delegate
  window.contentView!.addSubview(web)
  web.frame = NSRect(x: 0, y: 20, width: 780, height: 560)
  if mode != "plain" {
    web.evaluateJavaScript(
      "document.documentElement.style.cssText = '--probe: 1';", in: nil, in: world,
      completionHandler: nil)
  }
  return web
}

_ = NSApplication.shared
let window = NSWindow(
  contentRect: NSRect(x: 0, y: 0, width: 800, height: 600), styleMask: [.titled],
  backing: .buffered, defer: false)
window.isReleasedWhenClosed = false
let body = String(repeating: "<p>A short paragraph of text to preview, with some words.</p>\n", count: 200)
let page = "<!doctype html><html><head><style>p{margin:1em}</style></head><body>\(body)</body></html>"
let base = URL(string: mode == "plain" ? "https://probe.invalid/\(tag)/probe.md" : "wolf-preview:///tmp/\(tag)/probe.md")
var stalls = 0
var kept: (WKWebView, Delegate)? = nil
for i in 0..<iterations {
  let (web, delegate) = kept ?? { let d = Delegate(); return (makeWebView(d, in: window), d) }()
  if mode == "reuse" { kept = (web, delegate) }
  delegate.events = []; delegate.started = false; delegate.finished = false
  _ = spin(0.045) { false }
  _ = web.loadHTMLString(page, baseURL: base)
  if !spin(15, until: { delegate.finished }) {
    stalls += 1
    let suspended = String(describing: web.value(forKey: "_isSuspended") ?? "unknown")
    print("STALL \(tag) load \(i): \(delegate.events), started \(delegate.started), suspended \(suspended)")
    _ = web.loadHTMLString(page, baseURL: base)
    let again = spin(10) { delegate.finished }
    print("  AGAIN \(tag) load \(i): finished \(again), \(delegate.events)")
  }
  if mode != "reuse" {
    web.navigationDelegate = nil
    web.removeFromSuperview()
  }
  _ = spin(0.1) { false }
}
print("DONE \(tag) \(mode) loads \(iterations) stalls \(stalls)")
SWIFT
cat >"$p/run.sh" <<'SH'
#!/bin/sh
# run.sh <binary> <jobs> <loads> <rounds> <mode>...: per round, each mode in turn as <jobs> processes
# at once, each making <loads> loads; then each mode's stalls of its loads.
bin=$1 jobs=$2 loads=$3 rounds=$4
shift 4
r=1
while [ "$r" -le "$rounds" ]; do
  for mode in "$@"; do
    k=1
    while [ "$k" -le "$jobs" ]; do
      "$bin" "$mode" "$loads" "$mode-$r-$k" >"out-$mode-$r-$k.txt" 2>/dev/null &
      k=$((k + 1))
    done
    wait
    echo "round $r $mode: $(cat out-"$mode"-"$r"-*.txt | grep -c '^STALL') stalls; $(uptime | sed 's/.*load/load/')"
  done
  r=$((r + 1))
done
for mode in "$@"; do
  echo "$mode: $(cat out-"$mode"-[0-9]*-*.txt | grep -c '^STALL') stalls of $(cat out-"$mode"-[0-9]*-*.txt | awk '/^DONE/ {s += $5} END {print s}') loads"
done
SH
chmod +x "$p/run.sh"
xcrun swiftc -module-cache-path "$p/mc" -o "$p/store" "$p/store.swift"
(cd "$p" && ./run.sh ./store 12 30 3 app app-ephemeral app-shared)
grep -h '^STALL' "$p"/out-app-[0-9]*-*.txt | sed 's/.*load [0-9]*: //' | sort | uniq -c
grep -h '^  AGAIN' "$p"/out-app-[0-9]*-*.txt | grep -c 'finished true'
(cd "$p" && ./run.sh ./store 12 30 2 plain reuse nosuspend)
for m in plain reuse nosuspend; do
  grep -h '^STALL' "$p"/out-$m-[0-9]*-*.txt | sed 's/.*load [0-9]*: //' | sort | uniq -c
  grep -h '^  AGAIN' "$p"/out-$m-[0-9]*-*.txt | grep -c 'finished true'
done
mkdir "$p/solo" && (cd "$p/solo" && ../run.sh ../store 1 300 1 app)
```

It printed, past each round's line:

```text
app: 14 stalls of 1080 loads
app-ephemeral: 0 stalls of 1080 loads
app-shared: 0 stalls of 1080 loads
  14 ["policy"], started false, suspended 1
14
plain: 14 stalls of 720 loads
reuse: 22 stalls of 720 loads
nosuspend: 9 stalls of 720 loads
  14 ["policy"], started false, suspended 1
14
  22 ["policy"], started false, suspended 1
22
   9 ["policy"], started false, suspended 0
9
app: 0 stalls of 300 loads
```
