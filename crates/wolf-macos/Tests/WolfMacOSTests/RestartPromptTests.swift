// The prompt before a forced restart of a session of another version: its buttons and its window.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// `RestartPrompt` over a never-shown window: each of its buttons, and its window closing before
/// or while it asks, which answers the route as Cancel, so a `wolf` command it carries out is
/// answered rather than left to wait out its timeout (`specs/sessions.md#versions`).
///
/// Each prompt begins a plain window's sheet in place of its alert's, through `RestartPrompt`'s
/// `beginSheet`, since ordering an `NSAlert`'s panel traps the test process on the macOS worker.
/// The alert's own sheet, on a display, is PC10's.
///
/// Premises, measured offscreen on the macOS worker
/// (`notes/crates-wolf-macos-Sources-WolfMacOS-decisions-sessions.md#a-session-of-another-version`):
/// a plain window's sheet begun on a never-shown window returns at once, and AppKit calls its
/// handler neither when the window closes under it nor for a sheet begun on a closed window.
/// `close()` posts the window's `willCloseNotification` before it returns, and
/// `endSheet(_:returnCode:)` calls the handler with that code before it returns.
@MainActor
final class RestartPromptTests: XCTestCase {

  /// The folder the refusals name, which no other text here holds.
  private let folder = "/wolf-restart-prompt-test/folder"

  /// How long RP1 spins the main run loop for a second answer AppKit might send.
  private let settle: TimeInterval = 0.3

  /// A titled, closable window that ARC alone releases, never ordered front.
  private static func makeWindow() -> NSWindow {
    // AppKit's drawing machinery is set up by the shared application.
    _ = NSApplication.shared
    let window = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 400, height: 300),
      styleMask: [.titled, .closable], backing: .buffered, defer: false)
    // The default adds an unbalanced release on close, which would free the window twice.
    window.isReleasedWhenClosed = false
    return window
  }

  /// Begins a plain window's sheet on `window` in place of `alert`'s, whose end calls `chosen`,
  /// and answers the sheet's window, as `RestartPrompt.alertSheet` answers the alert's.
  private static func plainSheet(
    _ alert: NSAlert, _ window: NSWindow, _ chosen: @escaping (NSApplication.ModalResponse) -> Void
  ) -> NSWindow {
    let sheet = NSWindow(
      contentRect: NSRect(x: 0, y: 0, width: 200, height: 100), styleMask: [.titled],
      backing: .buffered, defer: true)
    sheet.isReleasedWhenClosed = false
    window.beginSheet(sheet, completionHandler: chosen)
    return sheet
  }

  /// The prompt a refusal for unsaved work asks.
  private var asked: EndSessionSeam.Prompt {
    EndSessionSeam.Prompt(message: "Restart the session \(folder)?", detail: "test")
  }

  // MARK: - RP1: the window closes while the sheet is up

  /// RP1: the window closing while the sheet is up answers the route once, as Cancel.
  func testTheWindowClosingUnderTheSheetAnswersCancelOnce() {
    let window = Self.makeWindow()
    var answers: [String?] = []
    var restarts = 0
    let prompt = RestartPrompt(window: window, folder: folder, beginSheet: Self.plainSheet) {
      answers.append($0)
    }
    withExtendedLifetime(prompt) {
      prompt.ask(asked) { restarts += 1 }
      guard answers.isEmpty, prompt.sheet != nil else {
        XCTFail(
          "premise: the sheet must be up and unanswered before the window closes: answers "
            + "\(answers), sheet \(String(describing: prompt.sheet))")
        return
      }

      window.close()
      XCTAssertEqual(
        answers, [RestartSeam.cancelled(folder)],
        "RP1a: the answers right after close() returned are the left value and must be "
          + "Cancel's alone; [] means the close left the route unanswered, so a `wolf` command "
          + "would wait out COMMAND_TIMEOUT")
      RunLoop.main.run(until: Date().addingTimeInterval(settle))
      XCTAssertEqual(
        answers, [RestartSeam.cancelled(folder)],
        "RP1: the answers \(settle) s after the close are the left value and must still be "
          + "Cancel's alone; a second answer means the route was answered twice")
      XCTAssertEqual(restarts, 0, "RP1: a closed window's prompt must never restart the session")
    }
  }

  // MARK: - RP2: the window closed before the prompt falls due

  /// RP2: a prompt falling due on a window that already closed asks nothing and answers Cancel.
  func testAPromptOnAClosedWindowAnswersCancelAtOnce() {
    let window = Self.makeWindow()
    var answers: [String?] = []
    var restarts = 0
    let prompt = RestartPrompt(window: window, folder: folder, beginSheet: Self.plainSheet) {
      answers.append($0)
    }
    withExtendedLifetime(prompt) {
      window.close()
      XCTAssertEqual(
        answers, [], "premise: closing the window with no sheet up must answer nothing yet")

      prompt.ask(asked) { restarts += 1 }
      XCTAssertEqual(
        answers, [RestartSeam.cancelled(folder)],
        "RP2a: the answers once ask() returned are the left value and must be Cancel's alone; "
          + "[] means it began a sheet on the closed window, which AppKit never answers")
      XCTAssertNil(
        prompt.sheet, "RP2: a prompt on a closed window must begin no sheet, yet one is held")
      XCTAssertEqual(restarts, 0, "RP2: a closed window's prompt must never restart the session")
    }
  }

  // MARK: - RP3 and RP4: the sheet's buttons

  /// RP3: the sheet's Cancel answers the route as Cancel and restarts nothing.
  func testCancelAnswersTheRouteAndRestartsNothing() {
    let window = Self.makeWindow()
    var answers: [String?] = []
    var restarts = 0
    let prompt = RestartPrompt(window: window, folder: folder, beginSheet: Self.plainSheet) {
      answers.append($0)
    }
    withExtendedLifetime(prompt) {
      prompt.ask(asked) { restarts += 1 }
      guard answers.isEmpty, let sheet = prompt.sheet else {
        XCTFail(
          "premise: the sheet must be up and unanswered before Cancel: answers \(answers), "
            + "sheet \(String(describing: prompt.sheet))")
        return
      }

      window.endSheet(sheet, returnCode: .alertSecondButtonReturn)
      XCTAssertEqual(
        answers, [RestartSeam.cancelled(folder)],
        "RP3a: Cancel's answers are the left value and must be Cancel's alone; [] means the "
          + "route was left unanswered")
      XCTAssertEqual(
        restarts, 0,
        "RP3a: Cancel's restarts are the left value and must be none; one means Cancel "
          + "restarted the session")
    }
  }

  /// RP4: the sheet's Restart Session restarts the session once and answers nothing itself.
  func testRestartSessionRestartsOnceAndAnswersNothing() {
    let window = Self.makeWindow()
    var answers: [String?] = []
    var restarts = 0
    let prompt = RestartPrompt(window: window, folder: folder, beginSheet: Self.plainSheet) {
      answers.append($0)
    }
    withExtendedLifetime(prompt) {
      prompt.ask(asked) { restarts += 1 }
      guard answers.isEmpty, let sheet = prompt.sheet else {
        XCTFail(
          "premise: the sheet must be up and unanswered before Restart Session: answers "
            + "\(answers), sheet \(String(describing: prompt.sheet))")
        return
      }

      window.endSheet(sheet, returnCode: .alertFirstButtonReturn)
      XCTAssertEqual(
        restarts, 1,
        "RP4a: Restart Session's restarts are the left value and must be one; 0 means it did "
          + "not restart the session")
      XCTAssertEqual(
        answers, [],
        "RP4a: Restart Session's answers are the left value and must be none, since the forced "
          + "restart answers the route; one means the prompt answered it before the restart")
    }
  }
}
