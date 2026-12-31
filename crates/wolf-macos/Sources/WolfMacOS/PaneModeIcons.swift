// The toolbar's pane mode icons: each mode's light and dark file, picked as the icon is drawn.

import AppKit
import WolfKeyMap

/// The pane mode control's icons, read from the `toolbar/` directory the app bundles
/// (`resources/icons/README.md`).
enum PaneModeIcons {
  /// The side of an icon, in points.
  static let side: CGFloat = 20

  /// Where the icon files are: the bundle's `toolbar/` resources, or the tree a test stages.
  static var directory: URL? = Bundle.main.resourceURL?.appendingPathComponent("toolbar")

  /// `mode`'s icon from `directory`, which draws its light file in a light appearance and its
  /// dark file in a dark one, picked each time it is drawn, so a change of appearance needs no
  /// new image. `nil` when either file is missing or does not load.
  static func image(
    for mode: PaneModeToolbarSeam.Mode, in directory: URL? = PaneModeIcons.directory
  ) -> NSImage? {
    func file(dark: Bool) -> NSImage? {
      let name = PaneModeToolbarSeam.iconName(for: mode, dark: dark)
      return directory.flatMap { NSImage(contentsOf: $0.appendingPathComponent(name + ".svg")) }
    }
    guard let light = file(dark: false), let dark = file(dark: true) else { return nil }
    let image = NSImage(size: NSSize(width: side, height: side), flipped: false) { rect in
      let isDark = NSAppearance.currentDrawing().bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
      (isDark ? dark : light).draw(in: rect)
      return true
    }
    image.accessibilityDescription = PaneModeToolbarSeam.title(for: mode)
    return image
  }
}
