// A production MainWindow over a live core, with a real sidebar, for window-level tests.

import AppKit
import WolfKeyMap
import XCTest

@testable import WolfMacOS

/// A production `MainWindow` over a `LiveCore`, never shown, holding a `PaneContainerView` and
/// a `SidebarContainerView` over a real `FileTreeView` and `SearchView`.
///
/// The window is not pinned to Aqua: the container paints explicit sRGB, and a window that set
/// its own `appearance` would hide whether it inherits the one `AppDelegate` forces on `NSApp`.
///
/// It waits for nothing once the core has attached: a caller that needs the container's first
/// pane bound wakes it until it is.
@MainActor
final class MainWindowFixture {
  /// The size `MainWindow` gives the editor pane, as `WolfWindowController` builds it.
  static let cols = 80
  static let rows = 24

  let live: LiveCore
  let container: PaneContainerView
  let sidebar: SidebarContainerView
  let window: MainWindow
  var handle: WolfCoreHandle { live.handle }

  /// Starts a core, over `initLua` when given, and hosts a sidebar and a pane container in a
  /// `MainWindow`; `nil`, with the test failed, when the core does not start.
  init?(initLua: String? = nil, file: StaticString = #filePath, line: UInt = #line) {
    guard let live = LiveCore.start(initLua: initLua, file: file, line: line) else { return nil }
    self.live = live
    // AppKit's drawing machinery is set up by the shared application.
    _ = NSApplication.shared
    let handle = live.handle
    let container = PaneContainerView(handle: handle, metrics: live.metrics, optionAsAlt: false)
    self.container = container
    let sidebar = SidebarContainerView(
      tree: FileTreeView(handle: handle, paneContainer: container),
      search: SearchView(handle: handle, paneContainer: container))
    self.sidebar = sidebar
    window = MainWindow(
      sidebar: sidebar, paneContainer: container, metrics: live.metrics, cols: Self.cols,
      rows: Self.rows)
    window.layoutIfNeeded()
  }

  func shutdown() { live.shutdown() }
}
