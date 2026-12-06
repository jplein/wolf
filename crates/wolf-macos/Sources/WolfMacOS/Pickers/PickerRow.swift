// A file-agnostic value type describing one row of a picker list.

import AppKit

/// What one `PickerListView` row draws, independent of what is being picked.
struct PickerRow {
  /// The row's leading icon (for the file picker, the file type's Finder icon);
  /// `nil` draws none.
  let icon: NSImage?
  /// The single line of text (for files, the path relative to the working
  /// directory root — Neovim users expect to see paths, so the whole relative
  /// path is shown, not just the base filename).
  let title: String
}
