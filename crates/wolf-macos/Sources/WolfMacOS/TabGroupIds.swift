// Each window's ID, kept by its native tab group.

import AppKit
import Foundation

/// The ID of each window (`specs/application-state.md` §2), which is a native tab group here.
/// The ID is kept by the `NSWindowTabGroup` object, held weakly, so a tab dropped into a group
/// takes the group's ID and the group it left keeps its own.
final class TabGroupIds {
  private let ids = NSMapTable<AnyObject, NSString>(
    keyOptions: [.weakMemory, .objectPointerPersonality], valueOptions: .strongMemory)

  /// The ID of `window`'s tab group, minted and recorded the first time that group is asked.
  func id(of window: NSWindow) -> String {
    let key = Self.key(of: window)
    if let id = ids.object(forKey: key) { return id as String }
    let fresh = Self.mint()
    ids.setObject(fresh as NSString, forKey: key)
    return fresh
  }

  /// Records `id`, a saved window's ID, for the tab group `window` is assembled into.
  func seed(_ id: String, for window: NSWindow) {
    ids.setObject(id as NSString, forKey: Self.key(of: window))
  }

  /// A fresh random version-4 UUID, in lowercase.
  static func mint() -> String {
    UUID().uuidString.lowercased()
  }

  /// The key of `window`'s ID: its tab group, or the window itself while it has none.
  private static func key(of window: NSWindow) -> AnyObject {
    window.tabGroup ?? window
  }
}
