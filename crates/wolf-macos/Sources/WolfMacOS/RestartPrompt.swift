// The prompt before a forced restart of a session of another version, and the route's one answer.

import AppKit
import WolfKeyMap

/// One route's restart of a session of another version (`AppDelegate.restartSession`): the
/// route's answer, and the prompt that asks before a forced restart, a sheet on the route's
/// window, app-modal when it has none.
///
/// The prompt's window closing before the person answers is Cancel: the route is answered
/// `RestartSeam.cancelled`, so a `wolf` command it carries out is answered rather than left to
/// wait out its timeout. A window that closed while the unforced restart ran asks nothing, and
/// one that closes while the sheet is up ends the sheet.
final class RestartPrompt {
  /// Begins `alert` as a sheet on `window`, whose end calls `chosen` with the response it ended
  /// with, and answers the sheet's window, which the window's close ends.
  typealias BeginSheet = (
    _ alert: NSAlert, _ window: NSWindow,
    _ chosen: @escaping (NSApplication.ModalResponse) -> Void
  ) -> NSWindow

  /// The window the prompt shows on, `nil` for an app-modal prompt.
  private let window: NSWindow?
  /// The folder the refusals name.
  private let folder: String
  /// The route's continuation: `nil` attaches its tab, a text refuses.
  private let then: (String?) -> Void
  /// Set once `window` has closed.
  private var closed = false
  /// The prompt's sheet while it waits on the person.
  private(set) var sheet: NSWindow?
  /// The registration for `window`'s close.
  private var observer: NSObjectProtocol?
  /// How the prompt's sheet begins on `window`.
  private let beginSheet: BeginSheet

  /// The restart of the session of `folder` for a route whose prompt shows on `window`, which
  /// `then` answers. `beginSheet` begins the prompt's sheet on `window`: `alertSheet`, but in a
  /// test, which begins another window's sheet in its place, since ordering an alert's panel
  /// traps in the macOS worker's sandbox.
  init(
    window: NSWindow?, folder: String, beginSheet: @escaping BeginSheet = RestartPrompt.alertSheet,
    then: @escaping (String?) -> Void
  ) {
    self.window = window
    self.folder = folder
    self.beginSheet = beginSheet
    self.then = then
    guard let window else { return }
    observer = NotificationCenter.default.addObserver(
      forName: NSWindow.willCloseNotification, object: window, queue: nil
    ) { [weak self] _ in self?.windowClosed() }
  }

  deinit {
    if let observer { NotificationCenter.default.removeObserver(observer) }
  }

  /// Answers the route: `nil` attaches its tab, a text refuses.
  func answer(_ refusal: String?) {
    then(refusal)
  }

  /// Asks `prompt`, whose Restart Session runs `restart` and whose Cancel answers the route
  /// `RestartSeam.cancelled`. A window that has closed asks nothing and answers as Cancel does.
  func ask(_ prompt: EndSessionSeam.Prompt, restart: @escaping () -> Void) {
    if closed {
      answer(RestartSeam.cancelled(folder))
      return
    }
    let alert = NSAlert()
    alert.messageText = prompt.message
    alert.informativeText = prompt.detail
    alert.alertStyle = .warning
    alert.addButton(withTitle: RestartSeam.restartButton)
    alert.addButton(withTitle: "Cancel")
    let chosen: (NSApplication.ModalResponse) -> Void = { [self] response in
      sheet = nil
      guard response == .alertFirstButtonReturn else {
        answer(RestartSeam.cancelled(folder))
        return
      }
      restart()
    }
    if let window {
      sheet = beginSheet(alert, window, chosen)
    } else {
      chosen(alert.runModal())
    }
  }

  /// Begins `alert`'s own sheet on `window`, whose end calls `chosen`, and answers the alert's
  /// window.
  static func alertSheet(
    _ alert: NSAlert, _ window: NSWindow, _ chosen: @escaping (NSApplication.ModalResponse) -> Void
  ) -> NSWindow {
    alert.beginSheetModal(for: window, completionHandler: chosen)
    return alert.window
  }

  /// `window` closed: a sheet still up ends, which answers the route as Cancel.
  private func windowClosed() {
    closed = true
    if let sheet { window?.endSheet(sheet) }
  }
}
