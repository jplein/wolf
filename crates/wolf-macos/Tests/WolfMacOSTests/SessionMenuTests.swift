// The File menu's Open Remote Folder…, Sessions… and End Session items, built by AppMenu.install.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// `AppMenu.install(target:)` over a bare `AppDelegate`, as `TerminalMenuTests` builds it: the
/// File menu offers Open Remote Folder… after Open Folder…, Sessions… after Open Recent and End
/// Session last, after a separator, each with no shortcut, dispatching its own command through
/// `handleCommandMenuItem(_:)`, so the menu runs the path the palette and the Ex-command run, and
/// `validateMenuItem(_:)` enables each with no key window to read.
@MainActor
final class SessionMenuTests: XCTestCase {

  func testTheFileMenuDispatchesTheSessionCommands() {
    // `NSApp` is nil until `NSApplication.shared` is first touched.
    _ = NSApplication.shared
    let delegate = AppDelegate()
    _ = AppMenu.install(target: delegate)
    defer { NSApp.mainMenu = nil }
    guard
      let fileMenu = NSApp.mainMenu?.items.first(where: { $0.submenu?.title == "File" })?.submenu
    else {
      XCTFail("premise: AppMenu.install must set a main menu with a File submenu")
      return
    }
    let titles = fileMenu.items.map(\.title)
    let want: [(title: String, kind: CommandKind)] = [
      ("Open Remote Folder…", .openRemoteFolder), ("Sessions…", .sessions),
      ("End Session", .endSession),
    ]
    for (title, kind) in want {
      guard let item = fileMenu.items.first(where: { $0.title == title }) else {
        XCTFail("the File menu must offer \(title); it holds \(titles)")
        continue
      }
      let decoded = CommandKind(ffi: UInt8(truncatingIfNeeded: item.tag))
      XCTAssertEqual(
        decoded, kind,
        "\(title)'s tag \(item.tag) decodes to \(String(describing: decoded)), want \(kind): another"
          + " command means the item runs that one, nil that the tag is no command_kind")
      XCTAssertTrue(
        item.target === delegate,
        "\(title) must target the app delegate; \(String(describing: item.target)) means the"
          + " action reaches some other object or the responder chain")
      XCTAssertEqual(
        item.action, #selector(AppDelegate.handleCommandMenuItem(_:)),
        "\(title) must send handleCommandMenuItem(_:); another selector runs another path than"
          + " the palette's and the Ex-command's")
      XCTAssertEqual(
        item.keyEquivalent, "",
        "\(title) must have no shortcut; \(item.keyEquivalent) with"
          + " \(item.keyEquivalentModifierMask) takes a chord")
      XCTAssertTrue(
        delegate.validateMenuItem(item),
        "validateMenuItem must enable \(title) with no key window; false greys it out, though"
          + " its palette row and Ex-command run in every state")
    }

    let places: [(title: String, after: String)] = [
      ("Open Remote Folder…", "Open Folder…"), ("Sessions…", "Open Recent"),
    ]
    for (title, after) in places {
      guard let index = titles.firstIndex(of: title) else { continue }
      XCTAssertTrue(
        index > 0 && titles[index - 1] == after,
        "\(title) must sit directly after \(after); the File menu holds \(titles)")
    }
    XCTAssertEqual(
      titles.last, "End Session",
      "End Session must be the File menu's last item; it holds \(titles)")
    XCTAssertTrue(
      fileMenu.items.count >= 2 && fileMenu.items[fileMenu.items.count - 2].isSeparatorItem,
      "End Session must follow a separator; the File menu holds \(titles)")
  }
}
