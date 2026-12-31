// Checks the toolbar's preview theme control over a live core: its place, items, state and choices.

import AppKit
import XCTest

@testable import WolfKeyMap
@testable import WolfMacOS

/// A `MainWindowFixture` beside `doc.md` and `notes.txt` in a scratch directory.
@MainActor
private final class PreviewThemeToolbarFixture {
  /// How long the control gets to show a state, and a file to open.
  static let timeout: TimeInterval = 15

  /// The fixture the core, the container and the window come from.
  let base: MainWindowFixture
  /// The scratch directory's Markdown file and its text file.
  let doc: String
  let notes: String

  var live: LiveCore { base.live }
  var window: MainWindow { base.window }
  var container: PaneContainerView { base.container }
  var handle: WolfCoreHandle { base.handle }

  /// Writes the files and hosts the window; `nil`, with the test failed, when the files or the
  /// core are not there.
  init?(file: StaticString = #filePath, line: UInt = #line) {
    guard let dir = LiveCore.scratchDirectory(file: file, line: line) else { return nil }
    doc = (dir as NSString).appendingPathComponent("doc.md")
    notes = (dir as NSString).appendingPathComponent("notes.txt")
    do {
      try "# Doc\n\nA paragraph.\n".write(toFile: doc, atomically: true, encoding: .utf8)
      try "plain\n".write(toFile: notes, atomically: true, encoding: .utf8)
    } catch {
      XCTFail("premise: the scratch files must be written: \(error)", file: file, line: line)
      return nil
    }
    guard let base = MainWindowFixture(file: file, line: line) else { return nil }
    self.base = base
  }

  /// Puts the stored default back to Traditional, which every other test expects, when the active
  /// pane shows a page, and shuts the core down.
  func shutdown() {
    if let pane = container.activePane { handle.pane_set_theme(pane, "traditional") }
    base.shutdown()
  }

  /// The toolbar item that holds the control, or `nil` when the toolbar has none.
  var item: NSToolbarItem? {
    window.toolbar?.items.first { $0.itemIdentifier == MainWindow.previewThemeItemIdentifier }
  }

  /// A render wake and the toolbar refreshes `WolfWindowController.onRenderWake()` runs after it.
  func wake() {
    let generation = handle.snapshot_generation()
    container.onRenderWake()
    window.refreshPaneModeToolbar(since: generation)
    window.refreshPreviewThemeToolbar()
  }

  /// Opens `path` in the active pane, waking the container but never the toolbar, until
  /// Neovim's current file and the active pane's window both name it; returns whether they did.
  func open(_ path: String) -> Bool {
    handle.open(path)
    return live.waitFor(timeout: Self.timeout) {
      container.onRenderWake()
      return handle.current_file().toString() == path
        && handle.win_buffer(container.activeWin).abs_path().toString() == path
    }
  }

  /// The active pane's theme by name as core's layout lists it, `nil` when it has none.
  var coreTheme: String? {
    let layout = handle.pane_layout()
    let ids = Array(layout.pane_ids())
    let themes = layout.pane_themes().map { $0.as_str().toString() }
    guard let index = ids.firstIndex(of: layout.active()), index < themes.count,
      !themes[index].isEmpty
    else { return nil }
    return themes[index]
  }
}

/// The toolbar's preview theme control in a production `MainWindow` over a live core
/// (`specs/window-toolbar.md#the-preview-theme-control`): its place and names, its items, the
/// theme it shows and when it is enabled over each kind of pane, and a choice.
///
/// `WolfWindowController` cannot be built offscreen, so a wake is
/// `PreviewThemeToolbarFixture.wake()`, the container's render wake and the toolbar refreshes the
/// controller runs after it. A choice is the item selected and the control's action sent, which
/// is what a choice from its menu does; AppKit routes no mouse event to a window that is never
/// shown. `sendAction` sends a disabled control's action too, which stands for one sent while it
/// is disabled.
///
/// The target's tests share one state directory, and with it the stored default, so a test that
/// chooses a theme chooses Traditional again before it ends, which every other test expects.
///
/// | ID | Test |
/// | --- | --- |
/// | TT1 | `testTheControlStandsLeftOfTheGroupAndListsCoresThemes` |
/// | TT2 | `testTheControlFollowsThePaneThroughEachKindAndAChoiceSetsItsTheme` |
/// | TT3 | `testTheDrawerAndATerminalDisableTheControl` |
@MainActor
final class PreviewThemeToolbarTests: XCTestCase {
  /// How long a change that must not happen is given to happen anyway.
  private static let settle: TimeInterval = 1.5

  /// What the control shows: whether it is enabled, its title and the items checked.
  private struct Shown: Equatable, CustomStringConvertible {
    let enabled: Bool
    let title: String?
    let checked: [String]

    /// The control enabled or not on `title`, which alone is checked; `nil` for none.
    init(enabled: Bool, _ title: String?) {
      self.enabled = enabled
      self.title = title
      checked = title.map { [$0] } ?? []
    }

    /// What `popUp` shows.
    @MainActor
    init(_ popUp: NSPopUpButton) {
      enabled = popUp.isEnabled
      title = popUp.titleOfSelectedItem
      checked = popUp.itemArray.filter { $0.state == .on }.map(\.title)
    }

    var description: String {
      "\(enabled ? "enabled" : "disabled") on \(title ?? "nothing"), checked \(checked)"
    }
  }

  /// The control, or `nil` after failing the test as a premise failure when the toolbar lacks it.
  private func requireControl(
    _ fixture: PreviewThemeToolbarFixture, file: StaticString = #filePath, line: UInt = #line
  ) -> NSPopUpButton? {
    guard let popUp = fixture.item?.view as? NSPopUpButton else {
      let ids = fixture.window.toolbar?.items.map(\.itemIdentifier.rawValue) ?? []
      XCTFail(
        "premise: the toolbar must hold an NSPopUpButton under"
          + " \(MainWindow.previewThemeItemIdentifier.rawValue), but its items are \(ids)",
        file: file, line: line)
      return nil
    }
    return popUp
  }

  /// Wakes until the control shows `want`, and fails if it does not within the fixture's timeout
  /// or shows a title but `want`'s or one of `titles` on its way; returns whether the step held.
  @discardableResult
  private func reach(
    _ want: Shown, allowing titles: [String?], _ fixture: PreviewThemeToolbarFixture,
    _ popUp: NSPopUpButton, step: String, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    var seen: [Shown] = []
    let reached = fixture.live.waitFor(timeout: PreviewThemeToolbarFixture.timeout) {
      fixture.wake()
      let now = Shown(popUp)
      if seen.last != now { seen.append(now) }
      return now == want
    }
    let strays = seen.filter { !(titles + [want.title]).contains($0.title) }
    XCTAssertEqual(
      strays, [],
      "\(step): on its way to \(want) the control must show only \(titles) or \(want.title ?? "")"
        + ", but it showed \(strays)", file: file, line: line)
    XCTAssertTrue(
      reached,
      "\(step): the control must come to show \(want), but it shows \(Shown(popUp)) after"
        + " \(PreviewThemeToolbarFixture.timeout) s, with the active pane's theme in core"
        + " \(String(describing: fixture.coreTheme)), the layout's default"
        + " \(String(describing: fixture.container.published.defaultTheme)) and the window's page"
        + " \(String(describing: fixture.container.pageKinds[fixture.container.activeWin]))",
      file: file, line: line)
    return reached && strays.isEmpty
  }

  /// Chooses the item titled `title` as a choice from the menu does, AppKit's selection of the
  /// item and then the control's action; returns whether the action was sent.
  private func choose(
    _ title: String, _ popUp: NSPopUpButton, file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    popUp.selectItem(withTitle: title)
    guard popUp.titleOfSelectedItem == title else {
      XCTFail(
        "premise: the control must list \(title), but it lists \(popUp.itemTitles)", file: file,
        line: line)
      return false
    }
    let sent = popUp.sendAction(popUp.action, to: popUp.target)
    XCTAssertTrue(
      sent,
      "premise: choosing \(title) must send the control's action, but it has action"
        + " \(String(describing: popUp.action)) and target \(String(describing: popUp.target))",
      file: file, line: line)
    return sent
  }

  /// Wakes the container until the active pane's window hosts a page of `kind`, or none for
  /// `nil`, and fails the test as a premise failure if it does not within the fixture's timeout;
  /// returns whether it did. A step that rests on the page reads it here, never from the
  /// control, whose state is what the test checks.
  private func requirePage(
    _ kind: PageHostSeam.Kind?, _ fixture: PreviewThemeToolbarFixture, step: String,
    file: StaticString = #filePath, line: UInt = #line
  ) -> Bool {
    let container = fixture.container
    let hosted = fixture.live.waitFor(timeout: PreviewThemeToolbarFixture.timeout) {
      container.onRenderWake()
      return container.pageKinds[container.activeWin] == kind
    }
    guard hosted else {
      XCTFail(
        "premise: \(step): the active pane's window must come to host"
          + " \(String(describing: kind)), but it hosts"
          + " \(String(describing: container.pageKinds[container.activeWin]))",
        file: file, line: line)
      return false
    }
    return true
  }

  /// TT1. The control stands between the flexible space and the pane mode group, a pop-up with
  /// its tooltip and its label. In an empty tab, whose `Untitled.md` is an Edit pane with no
  /// theme, it is disabled on the default and lists core's themes by title in core's order, and
  /// a wake over the same themes keeps its items.
  func testTheControlStandsLeftOfTheGroupAndListsCoresThemes() {
    guard let fixture = PreviewThemeToolbarFixture() else { return }
    defer { fixture.shutdown() }
    let ids = fixture.window.toolbar?.items.map(\.itemIdentifier) ?? []
    XCTAssertEqual(
      Array(ids.suffix(3)),
      [.flexibleSpace, MainWindow.previewThemeItemIdentifier, MainWindow.paneModeItemIdentifier],
      "the control must stand between the flexible space and the pane mode group, so left of the"
        + " group, but the toolbar runs \(ids.map(\.rawValue))")
    guard let popUp = requireControl(fixture) else { return }
    XCTAssertFalse(popUp.pullsDown, "the control must be a pop-up, which shows the theme chosen")
    XCTAssertEqual(popUp.toolTip, "Preview theme", "the control's tooltip")
    XCTAssertEqual(fixture.item?.toolTip, "Preview theme", "the item's tooltip")
    XCTAssertEqual(fixture.item?.label, MainWindow.previewThemeLabel, "the item's label")
    XCTAssertEqual(
      fixture.item?.paletteLabel, MainWindow.previewThemeLabel, "the item's palette label")
    XCTAssertEqual(
      fixture.item?.isNavigational, false,
      "the control's item must not be navigational, or AppKit places it beside Back and Forward")

    guard
      reach(
        Shown(enabled: false, "Traditional"), allowing: [nil], fixture, popUp,
        step: "an empty tab's Untitled.md, an Edit pane, on the default every test leaves")
    else { return }
    let titles = fixture.handle.pane_layout().theme_titles().map { $0.as_str().toString() }
    XCTAssertEqual(
      popUp.itemTitles, titles,
      "the control must list core's themes by title, in core's order; left is its items")
    let first = popUp.itemArray.first
    for _ in 0..<3 { fixture.wake() }
    XCTAssertTrue(
      first != nil && popUp.itemArray.first === first,
      "wakes over the same themes must keep the control's items, its menu rebuilt only when the"
        + " themes differ")
  }

  /// TT2. Over doc.md the control is disabled on the default in an Edit pane, and enabled in a
  /// Preview pane, where it refuses first responder and a choice sets the pane's theme and loads
  /// its page in it. It stays on that theme, enabled once the pane edits in place and disabled
  /// back in Edit, where an action sent changes nothing, and over a text file in place.
  func testTheControlFollowsThePaneThroughEachKindAndAChoiceSetsItsTheme() {
    guard let fixture = PreviewThemeToolbarFixture() else { return }
    defer { fixture.shutdown() }
    guard let popUp = requireControl(fixture) else { return }
    let container = fixture.container
    guard fixture.open(fixture.doc) else {
      return XCTFail("premise: doc.md must become the current file and the active pane's")
    }
    guard
      reach(
        Shown(enabled: false, "Traditional"), allowing: [nil], fixture, popUp,
        step: "doc.md in an Edit pane with no theme, on the default every test leaves")
    else { return }
    container.openPreview()
    guard
      reach(Shown(enabled: true, "Traditional"), allowing: [], fixture, popUp, step: "Preview")
    else { return }
    XCTAssertFalse(
      popUp.acceptsFirstResponder,
      "the enabled control must refuse first responder, or a choice from it takes the keys from"
        + " the pane; a disabled one refuses it whatever it is set to")

    guard choose("Modern", popUp) else { return }
    guard
      reach(
        Shown(enabled: true, "Modern"), allowing: ["Traditional"], fixture, popUp,
        step: "Modern chosen on the preview")
    else { return }
    XCTAssertEqual(
      fixture.coreTheme, "modern", "the choice must set the preview pane's theme in core")
    let win = container.activeWin
    let loaded = fixture.live.waitFor(timeout: PreviewThemeToolbarFixture.timeout) {
      container.onRenderWake()
      return container.lastPreviewLoads[win]?.theme == "modern"
    }
    XCTAssertTrue(
      loaded,
      "the preview's page must load in Modern once it is chosen; its last load is"
        + " \(String(describing: container.lastPreviewLoads[win]))")

    container.editInPlace()
    guard requirePage(.editInPlace, fixture, step: "Edit in Place from the preview") else {
      return
    }
    guard
      reach(
        Shown(enabled: true, "Modern"), allowing: ["Modern"], fixture, popUp,
        step: "Edit in Place from the preview")
    else { return }
    container.editSource()
    guard
      reach(
        Shown(enabled: false, "Modern"), allowing: ["Modern"], fixture, popUp,
        step: "Edit from the pane in place")
    else { return }
    guard requirePage(nil, fixture, step: "Edit from the pane in place") else { return }

    guard choose("Manuscript", popUp) else { return }
    XCTAssertEqual(
      Shown(popUp), Shown(enabled: false, "Modern"),
      "straight after an action sent while the control is disabled, it must show the pane's"
        + " theme again: Manuscript means it was not set from the pane after the choice, or core"
        + " took a choice for a pane that shows no page")
    var broken: [String] = []
    _ = fixture.live.waitFor(timeout: Self.settle) {
      fixture.wake()
      let shown = Shown(popUp)
      let theme = fixture.coreTheme
      let fallback = container.published.defaultTheme
      if shown != Shown(enabled: false, "Modern") || theme != "modern" || fallback != "modern" {
        broken.append(
          "\(shown), the pane's theme \(String(describing: theme)), the default"
            + " \(String(describing: fallback))")
      }
      return false
    }
    XCTAssertEqual(
      broken, [],
      "an action sent while the control is disabled must change nothing: at every wake of a"
        + " settle the pane and the default stay Modern and the control shows Modern, disabled;"
        + " left is each wake that broke it")

    container.editInPlace()
    guard
      reach(
        Shown(enabled: true, "Modern"), allowing: ["Modern"], fixture, popUp,
        step: "Edit in Place from the Edit pane")
    else { return }
    guard fixture.open(fixture.notes) else {
      return XCTFail("premise: notes.txt must become the current file and the active pane's")
    }
    guard
      reach(
        Shown(enabled: false, "Modern"), allowing: ["Modern"], fixture, popUp,
        step: "notes.txt in the pane in place, which shows no page")
    else { return }
    guard fixture.open(fixture.doc) else {
      return XCTFail("premise: doc.md must become the current file and the active pane's again")
    }
    guard
      reach(
        Shown(enabled: true, "Modern"), allowing: ["Modern"], fixture, popUp,
        step: "doc.md again in the pane in place")
    else { return }
    guard choose("Traditional", popUp) else { return }
    reach(
      Shown(enabled: true, "Traditional"), allowing: ["Modern"], fixture, popUp,
      step: "Traditional chosen in place")
  }

  /// TT3. With Manuscript chosen in place, the drawer disables the control on the default the
  /// layout holds, Manuscript, since the drawer's pane has no theme; with the drawer hidden it
  /// is enabled on the pane's theme again, and a terminal in the pane disables it.
  func testTheDrawerAndATerminalDisableTheControl() {
    guard let fixture = PreviewThemeToolbarFixture() else { return }
    defer { fixture.shutdown() }
    guard let popUp = requireControl(fixture) else { return }
    let container = fixture.container
    guard fixture.open(fixture.doc) else {
      return XCTFail("premise: doc.md must become the current file and the active pane's")
    }
    container.editInPlace()
    guard
      reach(
        Shown(enabled: true, "Traditional"), allowing: [nil], fixture, popUp,
        step: "doc.md in place, on the default every test leaves")
    else { return }
    guard choose("Manuscript", popUp) else { return }
    guard
      reach(
        Shown(enabled: true, "Manuscript"), allowing: ["Traditional"], fixture, popUp,
        step: "Manuscript chosen in place")
    else { return }

    container.toggleTerminal()
    guard
      reach(
        Shown(enabled: false, "Manuscript"), allowing: ["Manuscript"], fixture, popUp,
        step: "the drawer shown")
    else { return }
    XCTAssertNil(
      fixture.coreTheme,
      "premise: the drawer's pane, now active, has no theme, so the control shows the default")
    container.toggleTerminal()
    guard
      reach(
        Shown(enabled: true, "Manuscript"), allowing: ["Manuscript"], fixture, popUp,
        step: "the drawer hidden")
    else { return }

    guard choose("Traditional", popUp) else { return }
    guard
      reach(
        Shown(enabled: true, "Traditional"), allowing: ["Manuscript"], fixture, popUp,
        step: "Traditional chosen in place")
    else { return }
    container.newTerminal()
    reach(
      Shown(enabled: false, "Traditional"), allowing: ["Traditional"], fixture, popUp,
      step: "a terminal in the active pane")
  }
}
