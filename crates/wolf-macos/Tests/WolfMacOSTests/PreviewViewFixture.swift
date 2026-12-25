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
  /// `evaluateInPage(_:)` for a script's answer. Widen it, never tighten it, when a loaded host
  /// misses it.
  static let pageTimeout: TimeInterval = 30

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
    let loaded = base.live.waitFor(timeout: Self.pageTimeout) {
      container.onRenderWake()
      return container.previewLoadedWins.contains(previewWin)
    }
    if !loaded {
      XCTFail(
        "premise: the preview's page in window \(previewWin) did not finish loading within"
          + " \(Self.pageTimeout) s, at \(String(describing: web.url)): the navigation failed or"
          + " was cancelled, or WebKit's content process did not run, as under a Seatbelt profile"
          + " without seatbelt-webkit's grants", file: file, line: line)
    }
    return loaded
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

  /// Runs `script` in the loaded page as the body of an async function, in
  /// `PaneContainerView.previewWorld`, with each of `arguments` bound to its key, and returns
  /// the string it answers; `nil`, with the calling test failed, when it throws, answers
  /// anything but a string, or does not settle within `pageTimeout`. No render wake runs
  /// meanwhile, so no reload replaces the page.
  func evaluateInPage(
    _ script: String, arguments: [String: Any] = [:], file: StaticString = #filePath,
    line: UInt = #line
  ) -> String? {
    var answer: Result<Any, Error>?
    web.callAsyncJavaScript(
      script, arguments: arguments, in: nil, in: PaneContainerView.previewWorld
    ) { answer = $0 }
    LiveCore.spin(timeout: Self.pageTimeout) { answer != nil }
    switch answer {
    case .success(let value as String):
      return value
    case .success(let value):
      XCTFail(
        "premise: the script answered \(String(describing: value)), not a string",
        file: file, line: line)
    case .failure(let error):
      XCTFail("premise: the script failed in the page: \(error)", file: file, line: line)
    case nil:
      XCTFail(
        "premise: the script did not settle within \(Self.pageTimeout) s", file: file,
        line: line)
    }
    return nil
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
    static let h = Key(4, "h")
    static let i = Key(34, "i")
    static let space = Key(49, " ")
    static let escape = Key(53, "\u{1b}")
    static let down = Key(125, "\u{F701}", [.function, .numericPad])
    static let controlW = Key(13, "\u{17}", ignoring: "w", .control)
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
