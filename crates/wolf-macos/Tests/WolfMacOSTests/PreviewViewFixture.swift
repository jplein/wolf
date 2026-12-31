// A Markdown preview over a live core, beside its source or alone, and AppKit's input over it.

import AppKit
import Carbon.HIToolbox
import WebKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A `TerminalViewFixture` whose container shows a preview of a Markdown source, hosted in a
/// real `WKWebView`: by default as the active pane of a two-pane split, its source in the other
/// pane; with `split: false` as the lone pane, which the preview replaces in place; or with
/// `inOtherPane: true` beside its source, which stays the active pane.
///
/// The page loads where the gate runs, under the worker's `seatbelt-webkit` Seatbelt profile,
/// but only a test that calls `waitForPage()` may depend on it. The web view is a real one, with
/// its real responder chain, configuration and scheme handler. Every step that does not happen
/// fails the calling test with a `premise:` message and makes `init` return `nil`.
@MainActor
final class PreviewViewFixture {
  /// The fixture the container, window and core come from.
  let base: TerminalViewFixture
  /// The preview's web view, the only `WKWebView` the container hosts.
  let web: WKWebView
  /// The preview's window handle.
  let previewWin: Int64
  /// The absolute path of the previewed source, `probe.md` unless `init` was given another name.
  let probePath: String

  /// The source `init` previews when given none.
  nonisolated static let probeSource = "# Probe\n\nA short document to preview.\n"

  /// How long `waitForPage()` waits for the page, `waitForBody(after:)` for a body, and
  /// `evaluateInPage(_:)` and `runInPage(_:in:)` for a script's answer when the test gives the
  /// script no bound of its own. Widen it, never tighten it, when a loaded host misses it.
  nonisolated static let pageTimeout: TimeInterval = 30

  /// The bound of the script of wolf-core's `patch_metrics::cost_script()`, which times the
  /// page's patch against a swap over the long document. Why it takes a bound of its own, and the
  /// times measured against it, are in
  /// notes/crates/wolf-macos/Tests/WolfMacOSTests/PreviewViewFixture.swift.md#the-patch-cost-scripts-bound.
  nonisolated static let patchCostTimeout: TimeInterval = 90

  /// The bound of the scripts of wolf-core's `call_metrics`, `cost_script()` and `swap_script()`,
  /// which time the page's calls in the long document. Why they take a bound of their own, and
  /// the times measured against it, are in
  /// notes/crates/wolf-macos/Tests/WolfMacOSTests/PreviewViewFixture.swift.md#the-call-metrics-scripts-bound.
  nonisolated static let callMetricsTimeout: TimeInterval = 90

  var container: PaneContainerView { base.container }
  var handle: WolfCoreHandle { base.handle }
  var window: OffscreenWindow { base.renderer.window }

  /// Writes `source`, a Markdown source, to the file `name` in Neovim's working directory,
  /// splits the editor unless `split` is `false`, and previews that file in the current pane,
  /// which becomes the active pane, over `initLua` when given.
  ///
  /// With `inOtherPane`, which takes precedence over `split`, it previews the file from the lone
  /// source pane through `PaneContainerView.previewInOtherPane()`, as Preview in Another Pane
  /// does, and the source's window stays the active pane.
  init?(
    initLua: String? = nil, split: Bool = true, inOtherPane: Bool = false,
    source: String = probeSource, name: String = "probe.md", file: StaticString = #filePath,
    line: UInt = #line
  ) {
    guard let base = TerminalViewFixture(initLua: initLua, file: file, line: line) else {
      return nil
    }
    let handle = base.handle
    let container = base.container
    var cwd = ""
    guard
      base.live.waitFor(
        timeout: TerminalViewFixture.timeout,
        {
          cwd = handle.cwd().toString()
          return !cwd.isEmpty
        })
    else {
      XCTFail("premise: Neovim never reported its working directory", file: file, line: line)
      base.shutdown()
      return nil
    }
    let probePath = (cwd as NSString).appendingPathComponent(name)
    do {
      try source.write(toFile: probePath, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: could not write \(probePath): \(error)", file: file, line: line)
      base.shutdown()
      return nil
    }

    guard base.edit(probePath, file: file, line: line) else {
      base.shutdown()
      return nil
    }
    guard base.wake(until: { handle.is_markdown_active() }) else {
      XCTFail(
        "premise: the probe \(probePath) is the current file, but Neovim never reported a"
          + " Markdown buffer active", file: file, line: line)
      base.shutdown()
      return nil
    }
    let split = split && !inOtherPane
    if split {
      base.neovimChord("v")
      guard base.wake(until: { container.paneCount == 2 }) else {
        XCTFail(
          "premise: <C-w>v must split the editor into two panes: \(container.paneCount)",
          file: file, line: line)
        base.shutdown()
        return nil
      }
    }
    var webViews: [WKWebView] = []
    if inOtherPane {
      container.previewInOtherPane()
      let previewed = base.wake(until: {
        webViews = container.subviews.compactMap { $0 as? WKWebView }
        return webViews.count == 1 && container.paneCount == 2 && handle.previews().len() == 1
      })
      guard previewed else {
        XCTFail(
          "premise: previewInOtherPane() must leave one hosted WKWebView over two panes and one"
            + " preview: \(webViews.count) web view(s), \(container.paneCount) pane(s),"
            + " \(handle.previews().len()) preview(s)", file: file, line: line)
        base.shutdown()
        return nil
      }
    } else {
      let scratch = handle.open_preview()
      let previewed =
        scratch > 0
        && base.wake(until: {
          webViews = container.subviews.compactMap { $0 as? WKWebView }
          return webViews.count == 1 && container.activePaneIsPreview
        })
      guard previewed else {
        XCTFail(
          "premise: open_preview() (scratch \(scratch)) must leave one hosted WKWebView and the"
            + " preview as the active pane: \(webViews.count) web view(s), preview active"
            + " \(container.activePaneIsPreview)", file: file, line: line)
        base.shutdown()
        return nil
      }
    }
    guard let web = webViews.first else {
      base.shutdown()
      return nil
    }

    // `previews()` yields borrowed refs valid only in the loop body, so copy the scalars out.
    var previewWin: Int64 = 0
    var previewCount = 0
    for preview in handle.previews() {
      previewWin = preview.win()
      previewCount += 1
    }
    let others = handle.windows().map { $0.win() }.filter { $0 != previewWin }
    let otherCount = split || inOtherPane ? 1 : 0
    let activeWin = container.activeWin
    let activeAsAsked =
      inOtherPane
      ? activeWin != previewWin && activeWin == handle.active_win()
      : activeWin == previewWin
    guard previewCount == 1, activeAsAsked, others.count == otherCount else {
      XCTFail(
        "premise: one preview beside \(otherCount) source window(s), with the"
          + " \(inOtherPane ? "source" : "preview") the active pane in the view and, for the"
          + " source, in Neovim: \(previewCount) preview(s), preview window \(previewWin), active"
          + " window \(activeWin) in the view and \(handle.active_win()) in Neovim, other windows"
          + " \(others)", file: file, line: line)
      base.shutdown()
      return nil
    }

    self.base = base
    self.web = web
    self.previewWin = previewWin
    self.probePath = probePath
  }

  /// Runs render wakes until the preview's page has finished loading, and returns whether it
  /// did within `pageTimeout`; when it did not, it fails the calling test with a `premise:`
  /// message.
  @discardableResult
  func waitForPage(file: StaticString = #filePath, line: UInt = #line) -> Bool {
    waitForLoadedPage(of: previewWin, in: container, live: base.live, file: file, line: line)
  }

  /// The load the container last gave the page: the source buffer and the body version.
  var appliedLoad: PreviewSeam.PreviewLoad? { container.lastPreviewLoads[previewWin] }

  /// The version of the body core holds for the preview, or 0 when core reports none.
  var coreBodyVersion: UInt64 {
    var version: UInt64 = 0
    for preview in handle.previews() where preview.win() == previewWin {
      version = preview.body_version()
    }
    return version
  }

  /// Runs render wakes until the container has given the page a body past `version`, and core
  /// holds none later, and returns whether it did within `pageTimeout`; when it did not, it
  /// fails the calling test with a `premise:` message. A script `evaluateInPage(_:)` runs next
  /// runs after the update or the load that body started, since a web view runs its calls in
  /// order.
  @discardableResult
  func waitForBody(
    after version: UInt64, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    var applied: UInt64 = 0
    var core: UInt64 = 0
    let given = base.live.waitFor(timeout: Self.pageTimeout) {
      container.onRenderWake()
      applied = appliedLoad?.bodyVersion ?? 0
      core = coreBodyVersion
      return applied > version && applied == core
    }
    if !given {
      XCTFail(
        "premise: the page was never given a body past version \(version) that core still"
          + " holds: the container last gave it version \(applied) and core holds \(core)."
          + " The same two mean the edit never reached core's render, or Neovim never ran it",
        file: file, line: line)
    }
    return given
  }

  /// Runs render wakes until the page holds the body core holds, then spins the main run loop
  /// with no wake for `reloadDrain`, so that a preview reload a wake armed has run, and repeats
  /// until the page still holds core's body after the spin. It returns that body's version, or
  /// `nil`, with the calling test failed with a `premise:` message, when the page holds none
  /// within `pageTimeout`.
  ///
  /// A script `evaluateInPage(_:)` runs next then takes no body while it runs: no wake runs
  /// meanwhile, and a body core renders later reaches the page only through a wake's reload.
  func waitForSettledBody(file: StaticString = #filePath, line: UInt = #line) -> UInt64? {
    var applied: UInt64 = 0
    var core: UInt64 = 0
    let settled = base.live.waitFor(timeout: Self.pageTimeout) {
      container.onRenderWake()
      guard appliedLoad?.bodyVersion == coreBodyVersion else { return false }
      RunLoop.main.run(until: Date().addingTimeInterval(Self.reloadDrain))
      applied = appliedLoad?.bodyVersion ?? 0
      core = coreBodyVersion
      return applied > 0 && applied == core
    }
    guard settled else {
      XCTFail(
        "premise: the page never held the body core holds once the preview reloads a wake armed"
          + " had run: the container last gave it version \(applied) and core holds \(core)",
        file: file, line: line)
      return nil
    }
    return applied
  }

  /// How long `waitForSettledBody()` spins with no wake, past the preview reload's throttle,
  /// `PickerRefreshCoalescer.refreshInterval`, so that the reload a wake armed has run.
  nonisolated static let reloadDrain = 3 * PickerRefreshCoalescer.refreshInterval

  /// Runs `script` in the loaded page as `evaluateInLoadedPage(_:in:file:line:)` runs it, with
  /// each of `arguments` bound to its key, and returns the string it answers; `nil`, with the
  /// calling test failed, when it throws, answers anything but a string, or does not settle
  /// within `timeout`. No render wake runs meanwhile, though a preview reload a wake armed
  /// before the call can, which `waitForSettledBody()` waits out.
  func evaluateInPage(
    _ script: String, arguments: [String: Any] = [:],
    timeout: TimeInterval = PreviewViewFixture.pageTimeout, file: StaticString = #filePath,
    line: UInt = #line
  ) -> String? {
    evaluateInLoadedPage(
      script, in: web, arguments: arguments, timeout: timeout, file: file, line: line)
  }

  /// Puts the style of the head of the theme the stylesheet fixture `name` names, as
  /// `wolf_ffi_dom_fixture_style` answers it, into the loaded page in place of the style the
  /// app's path gave it, and waits for the faces that style declares; false, with the test
  /// failed, when the bridge answers no style or the page's style is not it afterwards.
  func putFixtureStyle(_ name: String, file: StaticString = #filePath, line: UInt = #line)
    -> Bool
  {
    let css = wolf_ffi_dom_fixture_style(name).toString()
    guard !css.isEmpty else {
      XCTFail(
        "premise: wolf_ffi_dom_fixture_style(\"\(name)\") answered nothing, so the bridge has no"
          + " fixture by that name or does not parse it", file: file, line: line)
      return false
    }
    guard
      let answer = evaluateInPage(
        """
        const style = document.head.querySelector('style');
        if (!style) {
          return 'the page has no style element in its head';
        }
        if (style.textContent !== css) {
          style.textContent = css;
        }
        document.body.getBoundingClientRect();
        await document.fonts.ready;
        return style.textContent === css ? 'equal' : 'the style reads another text';
        """, arguments: ["css": css], file: file, line: line)
    else { return false }
    guard answer == "equal" else {
      XCTFail(
        "premise: the page's style must be the \(css.utf8.count) bytes of \(name)'s theme after"
          + " the test puts it in, but \(answer), so the reading would be of another theme's page",
        file: file, line: line)
      return false
    }
    return true
  }

  // MARK: - AppKit's input over the preview

  /// A key as a US-layout keyboard delivers it: its virtual key code, the characters the event
  /// carries with and without its modifiers, and its modifier flags.
  struct Key {
    let code: UInt16
    let characters: String
    let ignoring: String
    let modifiers: NSEvent.ModifierFlags

    init(
      _ code: UInt16, _ characters: String, ignoring: String? = nil,
      _ modifiers: NSEvent.ModifierFlags = []
    ) {
      self.code = code
      self.characters = characters
      self.ignoring = ignoring ?? characters
      self.modifiers = modifiers
    }

    static let colon = Key(41, ":", ignoring: ";", .shift)
    static let a = Key(0, "a")
    static let b = Key(11, "b")
    static let c = Key(8, "c")
    static let e = Key(14, "e")
    static let g = Key(5, "g")
    static let shiftG = Key(5, "G", .shift)
    static let h = Key(4, "h")
    static let i = Key(34, "i")
    static let j = Key(38, "j")
    static let k = Key(40, "k")
    static let t = Key(17, "t")
    static let z = Key(6, "z")
    static let space = Key(49, " ")
    static let escape = Key(53, "\u{1b}")
    static let right = Key(124, "\u{F703}", [.function, .numericPad])
    static let controlD = Key(2, "\u{04}", ignoring: "d", .control)
    static let controlF = Key(3, "\u{06}", ignoring: "f", .control)
    static let controlW = Key(13, "\u{17}", ignoring: "w", .control)

    /// The US layout's key codes of the digits `0` to `9`, in that order.
    private static let digitCodes: [UInt16] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25]

    /// The keys that type `n`'s decimal digits, as a count before a command.
    static func digits(_ n: Int) -> [Key] {
      String(n).compactMap { $0.wholeNumberValue }.map { Key(digitCodes[$0], String($0)) }
    }
    static let commandW = Key(13, "w", .command)
    static let commandP = Key(35, "p", .command)
    static let commandC = Key(8, "c", .command)
    static let controlBacktick = Key(50, "`", .control)
  }

  /// Whether the container types each of `keys` that goes through its dead-key composer as the
  /// character the key carries; when one does not, it fails the calling test with a `premise:`
  /// message naming the keyboard layout.
  ///
  /// The container composes a printable key's character from its key code under the current
  /// layout, not from the event's characters, so a test that types through it rests on the
  /// layout being one that the `Key` table spells, such as US.
  func layoutTypes(_ keys: [Key], file: StaticString = #filePath, line: UInt = #line) -> Bool {
    let composer = KeyComposer()
    for key in keys
    where KeyComposition.routesThroughComposer(
      keyCode: key.code, ctrl: key.modifiers.contains(.control),
      meta: key.modifiers.contains(.command), optionAsAlt: false)
    {
      let composed = composer.compose(
        keyCode: key.code, shift: key.modifiers.contains(.shift), option: false, capsLock: false)
      guard composed == key.characters else {
        let layout = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue()
        let id = layout.flatMap { TISGetInputSourceProperty($0, kTISPropertyInputSourceID) }
          .map { Unmanaged<CFString>.fromOpaque($0).takeUnretainedValue() as String }
        XCTFail(
          "premise: key code \(key.code) composes \(composed.debugDescription) under the layout"
            + " \(id ?? "unknown"), not \(key.characters.debugDescription): the test's keys are"
            + " spelled for the US layout", file: file, line: line)
        return false
      }
    }
    return true
  }

  /// `key`'s key down, or its key up when `down` is `false`, as the window delivers one; `nil`,
  /// with the test failed, when AppKit cannot make it.
  func event(
    _ key: Key, down: Bool = true, file: StaticString = #filePath, line: UInt = #line
  ) -> NSEvent? {
    let event = NSEvent.keyEvent(
      with: down ? .keyDown : .keyUp, location: .zero, modifierFlags: key.modifiers,
      timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
      context: nil, characters: key.characters, charactersIgnoringModifiers: key.ignoring,
      isARepeat: false, keyCode: key.code)
    if event == nil {
      XCTFail("premise: could not synthesize key code \(key.code)", file: file, line: line)
    }
    return event
  }

  /// Delivers `event` as `NSApp.sendEvent(_:)` does for a key window, which offscreen routes no
  /// event itself: a key down holding ⌘ or ⌃ goes to the window's `performKeyEquivalent(with:)`,
  /// then, unclaimed, to the main menu's, and still unclaimed, as every other key event does, to
  /// the window's `sendEvent(_:)`, which hands it to the first responder.
  func deliver(_ event: NSEvent) {
    window.reportsKey = true
    if event.type == .keyDown, !event.modifierFlags.isDisjoint(with: [.command, .control]) {
      if window.performKeyEquivalent(with: event) { return }
      if NSApp.mainMenu?.performKeyEquivalent(with: event) == true { return }
    }
    window.sendEvent(event)
  }

  /// Delivers each of `keys` as its key down, then its key up; `false`, with the test failed,
  /// when one cannot be made.
  @discardableResult
  func typeKeys(_ keys: [Key], file: StaticString = #filePath, line: UInt = #line) -> Bool {
    for key in keys {
      guard let down = event(key, file: file, line: line),
        let up = event(key, down: false, file: file, line: line)
      else { return false }
      deliver(down)
      deliver(up)
    }
    return true
  }

  /// Makes the container the window's first responder, as an editor pane's keys need; `false`,
  /// with the test failed as a premise, when it refuses.
  func focusContainer(file: StaticString = #filePath, line: UInt = #line) -> Bool {
    guard window.makeFirstResponder(container), window.firstResponder === container else {
      XCTFail(
        "premise: the container must become first responder: it is"
          + " \(String(describing: window.firstResponder))", file: file, line: line)
      return false
    }
    return true
  }

  /// The view the window's hit test gives at `point`, in the container's coordinates: the view
  /// AppKit sends a press or a wheel there to.
  func hitView(at point: CGPoint) -> NSView? {
    let inWindow = container.convert(point, to: nil)
    return window.contentView.flatMap {
      $0.hitTest($0.superview?.convert(inWindow, from: nil) ?? inWindow)
    }
  }

  /// Whether `hitView(at:)` at `point` gives the web view or a view inside it; when it does not,
  /// it fails the calling test as a premise.
  private func hitsWeb(_ point: CGPoint, file: StaticString, line: UInt) -> Bool {
    let hit = hitView(at: point)
    guard let hit, hit === web || hit.isDescendant(of: web) else {
      XCTFail(
        "premise: the window's hit test at \(point) in the container must give the preview's"
          + " web view, as a click there reaches it: it gives \(String(describing: hit))",
        file: file, line: line)
      return false
    }
    return true
  }

  /// A left press at `point`, in the container's coordinates, as AppKit gives it to the view
  /// under it: the window makes that view first responder when it accepts, then its
  /// `mouseDown(with:)` runs.
  ///
  /// A premise from Apple's `makeFirstResponder(_:)` documentation, unmeasured offscreen, where
  /// the window drops a mouse event: AppKit changes the first responder on a mouse-down only to
  /// a view that answers `acceptsFirstResponder` with `true`.
  private func press(at point: CGPoint, file: StaticString, line: UInt) -> Bool {
    guard hitsWeb(point, file: file, line: line),
      let down = base.mouseEvent(.leftMouseDown, at: point, file: file, line: line)
    else { return false }
    if web.acceptsFirstResponder { _ = window.makeFirstResponder(web) }
    web.mouseDown(with: down)
    return true
  }

  /// A left click at `point`, in the container's coordinates, on the preview's web view, as
  /// AppKit delivers one: the press as `press(at:)` gives it, then the release; `false`, with
  /// the test failed, when the point is not over the web view or an event cannot be made.
  @discardableResult
  func click(at point: CGPoint, file: StaticString = #filePath, line: UInt = #line) -> Bool {
    guard press(at: point, file: file, line: line),
      let up = base.mouseEvent(.leftMouseUp, at: point, file: file, line: line)
    else { return false }
    web.mouseUp(with: up)
    return true
  }

  /// A left drag from `start` to `end`, in the container's coordinates, on the preview's web
  /// view: the press as `click(at:)` gives it, `steps` motions along the line, then the release.
  @discardableResult
  func drag(
    from start: CGPoint, to end: CGPoint, steps: Int = 10, file: StaticString = #filePath,
    line: UInt = #line
  ) -> Bool {
    guard press(at: start, file: file, line: line) else { return false }
    for step in 1...steps {
      let t = CGFloat(step) / CGFloat(steps)
      let point = CGPoint(x: start.x + (end.x - start.x) * t, y: start.y + (end.y - start.y) * t)
      guard let moved = base.mouseEvent(.leftMouseDragged, at: point, file: file, line: line)
      else { return false }
      web.mouseDragged(with: moved)
    }
    guard let up = base.mouseEvent(.leftMouseUp, at: end, file: file, line: line) else {
      return false
    }
    web.mouseUp(with: up)
    return true
  }

  /// The point at fractions `x` and `y` across and down the bounding rectangle of the `index`th
  /// element `selector` matches in the loaded page, in the container's coordinates; `nil`, with
  /// the test failed, when there is no such element.
  ///
  /// A CSS viewport point is a point in the web view's own coordinates, which are flipped:
  /// measured with `getBoundingClientRect()` against `convert(_:to:)`.
  func pagePoint(
    of selector: String, index: Int = 0, x: Double = 0.5, y: Double = 0.5,
    file: StaticString = #filePath, line: UInt = #line
  ) -> CGPoint? {
    guard
      let answer = evaluateInPage(
        """
        const e = document.querySelectorAll(selector)[index];
        if (!e) { return 'none'; }
        const r = e.getBoundingClientRect();
        return JSON.stringify([r.left + r.width * x, r.top + r.height * y]);
        """, arguments: ["selector": selector, "index": index, "x": x, "y": y], file: file,
        line: line)
    else { return nil }
    guard let xy = (try? JSONSerialization.jsonObject(with: Data(answer.utf8))) as? [Double],
      xy.count == 2
    else {
      XCTFail(
        "premise: the page holds no element \(index) of \(selector): \(answer)", file: file,
        line: line)
      return nil
    }
    return web.convert(CGPoint(x: xy[0], y: xy[1]), to: container)
  }

  /// The name of the page global `installKeyRecorder()` keeps its keys in.
  private static let keyRecord = "__wolfTestKeys"

  /// Records, in the loaded page, every `keydown` and `keyup` that reaches it, as `type:key`,
  /// from listeners in the capture phase in `PaneContainerView.previewWorld`; `false`, with the
  /// test failed, when the script does not run.
  @discardableResult
  func installKeyRecorder(file: StaticString = #filePath, line: UInt = #line) -> Bool {
    evaluateInPage(
      """
      if (!window[name]) {
        window[name] = [];
        const record = (e) => window[name].push(e.type + ':' + e.key);
        document.addEventListener('keydown', record, true);
        document.addEventListener('keyup', record, true);
      }
      return 'installed';
      """, arguments: ["name": Self.keyRecord], file: file, line: line) == "installed"
  }

  /// The keys the page recorded since `installKeyRecorder()`, or `nil` when the recorder is
  /// gone, as a reload of the page drops it, or the script fails; the caller fails a `nil` as a
  /// `premise:`.
  func recordedKeys(file: StaticString = #filePath, line: UInt = #line) -> [String]? {
    guard
      let answer = evaluateInPage(
        "return window[name] ? JSON.stringify(window[name]) : 'gone';",
        arguments: ["name": Self.keyRecord], file: file, line: line)
    else { return nil }
    return (try? JSONSerialization.jsonObject(with: Data(answer.utf8))) as? [String]
  }

  /// The loaded page's `window.scrollY`, or `nil`, with the test failed, when it cannot be read.
  func scrollY(file: StaticString = #filePath, line: UInt = #line) -> Double? {
    evaluateInPage("return String(window.scrollY);", file: file, line: line).flatMap(Double.init)
  }

  /// The loaded page's `scrollHeight` and `innerHeight`, or `nil`, with the test failed, when
  /// they cannot be read.
  func pageHeights(
    file: StaticString = #filePath, line: UInt = #line
  ) -> (scroll: Double, inner: Double)? {
    guard
      let answer = evaluateInPage(
        """
        return JSON.stringify([document.documentElement.scrollHeight, window.innerHeight]);
        """, file: file, line: line),
      let heights = (try? JSONSerialization.jsonObject(with: Data(answer.utf8))) as? [Double],
      heights.count == 2
    else { return nil }
    return (heights[0], heights[1])
  }

  /// Neovim's values of the Lua `expressions`, each as `tostring` gives it, written to a file in
  /// a scratch directory by a typed `:lua` line; `nil`, with the test failed, when the file
  /// never lands.
  ///
  /// The line is sent to Neovim directly, not through the window, so it reads Neovim's state
  /// whatever the window's keys did. It runs only from normal mode.
  func readback(
    _ expressions: [String], file: StaticString = #filePath, line: UInt = #line
  ) -> [String]? {
    guard let dir = LiveCore.scratchDirectory(file: file, line: line) else { return nil }
    let path = (dir as NSString).appendingPathComponent("readback.txt")
    let values = expressions.map { "tostring(\($0))" }.joined(separator: ", ")
    base.typeEx("lua vim.fn.writefile({\(values)}, '\(path)')")
    var lines: [String] = []
    // The values and the final newline: a shorter read is writefile still writing.
    let landed = LiveCore.spin(timeout: TerminalViewFixture.timeout) {
      let text = (try? String(contentsOfFile: path, encoding: .utf8)) ?? ""
      lines = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
      return lines.count == expressions.count + 1 && lines.last == ""
    }
    guard landed else {
      XCTFail(
        "premise: the readback of \(expressions) at \(path) never landed; read \(lines). Neovim"
          + " is dead, wedged, or not in normal mode", file: file, line: line)
      return nil
    }
    return Array(lines.dropLast())
  }

  func shutdown() {
    base.shutdown()
  }
}

/// A `WKNavigationAction` whose type, URL and modifier flags the test chooses, so a page's
/// navigation delegate can be asked about a navigation no page produced.
///
/// Premise, measured on this worker: a subclass overriding `navigationType` and `request` builds
/// with `super.init()`, and its `targetFrame` is `nil`.
final class StubNavigationAction: WKNavigationAction {
  private let stubType: WKNavigationType
  private let stubURL: URL
  private let stubFlags: NSEvent.ModifierFlags

  init(_ type: WKNavigationType, _ url: URL, modifierFlags: NSEvent.ModifierFlags = []) {
    stubType = type
    stubURL = url
    stubFlags = modifierFlags
    super.init()
  }

  override var navigationType: WKNavigationType { stubType }
  override var request: URLRequest { URLRequest(url: stubURL) }
  override var modifierFlags: NSEvent.ModifierFlags { stubFlags }
}

/// Runs render wakes of `container` until window `win`'s page has finished loading, and returns
/// whether it did within `PreviewViewFixture.pageTimeout`. When it did not, it runs wakes for a
/// further `pageTimeout`, which tells a slow load from one that never finishes, and then fails
/// the calling test with a `premise:` message holding `pageLoadReport(of:in:now:)` at the
/// deadline and at the end of that further wait.
///
/// WebKit ends a page's content process under a Seatbelt profile without `seatbelt-webkit`'s
/// grants (notes/.claude-skills-regina-decisions.md#seatbelt-webkit).
@MainActor
@discardableResult
func waitForLoadedPage(
  of win: Int64, in container: PaneContainerView, live: LiveCore, file: StaticString, line: UInt
) -> Bool {
  let finished = {
    container.onRenderWake()
    return container.previewLoadedWins.contains(win)
  }
  if live.waitFor(timeout: PreviewViewFixture.pageTimeout, finished) { return true }
  let deadline = ProcessInfo.processInfo.systemUptime
  let atDeadline = pageLoadReport(of: win, in: container, now: deadline)
  let late = live.waitFor(timeout: PreviewViewFixture.pageTimeout, finished)
  let end = ProcessInfo.processInfo.systemUptime
  let after =
    late
    ? String(format: "It finished %.3f s after the deadline", end - deadline)
    : "It did not finish in a further \(PreviewViewFixture.pageTimeout) s either"
  XCTFail(
    "premise: the page in window \(win) did not finish loading within"
      + " \(PreviewViewFixture.pageTimeout) s. \(after). At the deadline, \(atDeadline). At the"
      + " end of the further wait, \(pageLoadReport(of: win, in: container, now: end))",
    file: file, line: line)
  return false
}

/// What window `win`'s page and `container` hold of its load at uptime `now`, for a failure
/// message: the app's load journal for the window, the app's record of the window's load, the
/// body and theme core holds for it, and the web view's own state and WebKit's processes.
@MainActor
func pageLoadReport(of win: Int64, in container: PaneContainerView, now: TimeInterval) -> String {
  let journal = container.previewLoadJournals[win]?.report(now: now) ?? "none"
  let app =
    "a load awaited \(container.previewNavigations[win] != nil), its last load"
    + " \(String(describing: container.lastPreviewLoads[win])), its loads not yet admitted"
    + " \(String(describing: container.previewAppLoads[win])), its live document"
    + " \(String(describing: container.previewLiveDocuments[win])), its pending document"
    + " \(String(describing: container.pendingPreviewDocuments[win])), a forced reload"
    + " \(container.previewForcedReloads.contains(win)) and its kind"
    + " \(String(describing: container.pageKinds[win]))"
  let document = container.hostedPages()[win]?.document
  let theme = container.paneForWin(win).flatMap { container.published.paneThemes[$0] }
  let core =
    "body version \(String(describing: document?.bodyVersion)) of buffer"
    + " \(String(describing: document?.sourceBufnr)) in theme \(String(describing: theme))"
  let view = container.previewWebViews[win].map(webViewReport(of:))
  return "its load journal: \(journal). The app holds \(app). Core holds \(core). Its web view:"
    + " \(view ?? "none")"
}

/// What `web` holds of its page, for a failure message: whether it is loading, its progress, its
/// URL, whether it is hidden and in a window, and WebKit's processes for it.
@MainActor
func webViewReport(of web: WKWebView) -> String {
  "loading \(web.isLoading), progress \(web.estimatedProgress), at \(String(describing: web.url)),"
    + " hidden \(web.isHidden), in a window \(web.window != nil), \(webKitProcesses(of: web))"
}

/// WebKit's processes for `web`: its content process, the one a provisional navigation runs in,
/// its GPU process and its networking process, each as `webKitProcess(_:of:)` reads it.
@MainActor
private func webKitProcesses(of web: WKWebView) -> String {
  [
    ("content", "_webProcessIdentifier"),
    ("provisional content", "_provisionalWebProcessIdentifier"),
    ("GPU", "_gpuProcessIdentifier"), ("networking", "_networkProcessIdentifier"),
  ].map { "its \($0.0) process \(webKitProcess($0.1, of: web))" }.joined(separator: ", ")
}

/// The process whose pid `web` answers for the WebKit SPI key `key`: the pid, how long ago it
/// started and the CPU time it has used, or `none`, `gone` or `unknown` when the web view
/// answers no pid, a pid of no process, or nothing for the key.
///
/// The key is read only when the web view answers it. `proc_pid_rusage` gives its times in Mach
/// time units, which `mach_timebase_info` converts.
@MainActor
private func webKitProcess(_ key: String, of web: WKWebView) -> String {
  guard web.responds(to: NSSelectorFromString(key)),
    let pid = (web.value(forKey: key) as? NSNumber)?.int32Value
  else { return "unknown" }
  guard pid > 0 else { return "none" }
  var usage = rusage_info_v2()
  let read = withUnsafeMutablePointer(to: &usage) {
    $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) {
      proc_pid_rusage(pid, RUSAGE_INFO_V2, $0)
    }
  }
  guard read == 0 else { return "\(pid), gone" }
  var timebase = mach_timebase_info_data_t()
  mach_timebase_info(&timebase)
  let seconds = { (ticks: UInt64) in
    Double(ticks) * Double(timebase.numer) / Double(timebase.denom) / 1e9
  }
  return String(
    format: "%d, started %.3f s ago, %.3f s of CPU", pid,
    seconds(mach_absolute_time() - usage.ri_proc_start_abstime),
    seconds(usage.ri_user_time + usage.ri_system_time))
}

/// Why a script run by `runInPage(_:in:)` answered no string.
struct PageScriptError: Error, CustomStringConvertible {
  let description: String
}

/// Runs `script` in `web`'s loaded page as the body of an async function, in
/// `PaneContainerView.previewWorld`, with each of `arguments` bound to its key, and answers the
/// string it returns, or why there is none: it threw, as WebKit says of one that awaits a promise
/// nothing holds once the page collects that promise, answered anything but a string, or did not
/// settle within `timeout`. A script that did not is waited on for a further `timeout`, and the
/// reason is then `PreviewSeam.ScriptWait.report`'s, with `webViewReport(of:)` read at the
/// bound and at the end of that wait. No render wake runs meanwhile, though a preview reload a
/// wake armed before the call can.
///
/// A script that settles past a third of `PreviewViewFixture.pageTimeout` writes its time to
/// standard error, among the lines XCTest writes for the test, so a passing run's log records how
/// near its bound it ran.
@MainActor
func runInPage(
  _ script: String, in web: WKWebView, arguments: [String: Any] = [:],
  timeout: TimeInterval = PreviewViewFixture.pageTimeout
) -> Result<String, PageScriptError> {
  var answer: Result<Any, Error>?
  let uptime = { ProcessInfo.processInfo.systemUptime }
  let start = uptime()
  web.callAsyncJavaScript(
    script, arguments: arguments, in: nil, in: PaneContainerView.previewWorld
  ) { answer = $0 }
  let settled = LiveCore.spin(timeout: timeout) { answer != nil }
  let took = uptime() - start
  if settled, took > PreviewViewFixture.pageTimeout / 3 {
    let line = String(
      format: "runInPage: a script settled in %.3f s, past a third of pageTimeout, within its"
        + " bound of %.1f s\n", took, timeout)
    FileHandle.standardError.write(Data(line.utf8))
  }
  switch answer {
  case .success(let value as String):
    return .success(value)
  case .success(let value):
    return .failure(
      PageScriptError(
        description: "the script answered \(String(describing: value)), not a string"))
  case .failure(let error):
    return .failure(PageScriptError(description: "the script failed in the page: \(error)"))
  case nil:
    return .failure(
      PageScriptError(
        description: PreviewSeam.ScriptWait.report(
          bound: timeout, start: start, now: uptime,
          wait: { LiveCore.spin(timeout: $0) { answer != nil } },
          read: { webViewReport(of: web) })))
  }
}

/// `runInPage(_:in:)`'s string, or `nil`, with the calling test failed with a `premise:`
/// message, when the script answered none.
@MainActor
func evaluateInLoadedPage(
  _ script: String, in web: WKWebView, arguments: [String: Any] = [:],
  timeout: TimeInterval = PreviewViewFixture.pageTimeout, file: StaticString, line: UInt
) -> String? {
  switch runInPage(script, in: web, arguments: arguments, timeout: timeout) {
  case .success(let value):
    return value
  case .failure(let error):
    XCTFail("premise: \(error)", file: file, line: line)
    return nil
  }
}
