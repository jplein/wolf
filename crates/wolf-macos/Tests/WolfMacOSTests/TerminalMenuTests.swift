// The View menu's terminal commands, built by AppMenu.install, and their validation.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// `AppMenu.install(target:)` over a bare `AppDelegate`, as `ClosePaneMenuTests` builds it: the
/// View menu offers New Terminal, Show Terminal…, Kill Terminal… and Rename Terminal…, each
/// dispatching its own command through `handleCommandMenuItem(_:)`, and `validateMenuItem(_:)`
/// enables each with no key window to read.
@MainActor
final class TerminalMenuTests: XCTestCase {

  func testTheViewMenuOffersTheTerminalCommands() {
    // `NSApp` is nil until `NSApplication.shared` is first touched.
    _ = NSApplication.shared
    let delegate = AppDelegate()
    _ = AppMenu.install(target: delegate)
    defer { NSApp.mainMenu = nil }
    guard
      let viewMenu = NSApp.mainMenu?.items.first(where: { $0.submenu?.title == "View" })?.submenu
    else {
      XCTFail("premise: AppMenu.install must set a main menu with a View submenu")
      return
    }
    let titles = viewMenu.items.map(\.title)
    let want: [(title: String, kind: CommandKind)] = [
      ("New Terminal", .newTerminal), ("Show Terminal…", .showTerminal),
      ("Kill Terminal…", .killTerminal), ("Rename Terminal…", .renameTerminal),
    ]
    for (title, kind) in want {
      guard let item = viewMenu.items.first(where: { $0.title == title }) else {
        XCTFail("the View menu must offer \(title); it holds \(titles)")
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
        "\(title) must send handleCommandMenuItem(_:); another selector runs another command")
      XCTAssertTrue(
        delegate.validateMenuItem(item),
        "validateMenuItem must enable \(title) with no key window; false means it is greyed out"
          + " where the command could still run")
    }
  }
}
