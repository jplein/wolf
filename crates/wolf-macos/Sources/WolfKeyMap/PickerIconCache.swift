// Pure memo of the file picker's row icons, one per file type.

import Foundation

/// Resolves a row icon once per file type and hands every later path of that type
/// the same icon.
///
/// The type is `typeKey(forPath:)`, the lowercased extension, so a file with an icon
/// of its own shows its type's. Generic over the icon so the cache needs no AppKit;
/// the file picker resolves an `NSImage` per type.
public final class PickerIconCache<Icon> {
  /// Builds the icon for a type key; never sees a path.
  private let resolve: (String) -> Icon
  /// The icons resolved so far, by type key.
  private var icons: [String: Icon] = [:]

  /// Builds an empty cache that calls `resolve` with a type key the first time a
  /// path of that type is asked for.
  public init(resolve: @escaping (String) -> Icon) {
    self.resolve = resolve
  }

  /// The icon for the file at `path`: its type's cached icon, resolved on the
  /// first request for that type.
  public func icon(forPath path: String) -> Icon {
    let key = Self.typeKey(forPath: path)
    if let icon = icons[key] { return icon }
    let icon = resolve(key)
    icons[key] = icon
    return icon
  }

  /// The type key of the file at `path`: its extension, lowercased, and `""` for a
  /// path with none, a dotfile such as `.gitignore` included.
  public static func typeKey(forPath path: String) -> String {
    (path as NSString).pathExtension.lowercased()
  }
}
