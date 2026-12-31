// Pure rules for the toolbar's pane mode control: its reading of the pane, its clicks and icons.

import Foundation

/// Namespace for the toolbar's three-segment pane mode control, Edit, Edit in Place and Preview
/// (`specs/window-toolbar.md`).
///
/// The selected segment is read from the active pane here, never set by the path that changed the
/// pane, so a command, a menu item, a key and a click all leave the control right.
public enum PaneModeToolbarSeam {
  /// The control's `NSToolbarItem.Identifier` raw value.
  public static let identifier = "com.wolf.editor.toolbar.paneMode"

  /// The kind of a document pane, which the segment of the same name shows.
  public enum Mode: Equatable, CaseIterable {
    /// An Edit pane, showing the plain character grid.
    case edit
    /// An Edit in place pane.
    case editInPlace
    /// A Preview pane.
    case preview
  }

  /// The modes in segment order, left to right.
  public static let modes: [Mode] = [.edit, .editInPlace, .preview]

  /// What the control reads of the active pane: reads of the layout core published, of core's
  /// snapshot and of the pane container's own state, none of them a request.
  public struct Reads: Equatable {
    /// Whether the tab has an active pane.
    public var hasPane: Bool
    /// Whether the active pane is the drawer's.
    public var drawer: Bool
    /// Whether the active pane shows a terminal session.
    public var terminal: Bool
    /// Whether the active pane's window shows a preview, by core's `previews()`.
    public var preview: Bool
    /// Whether the layout has the active pane edit in place.
    public var editsInPlace: Bool
    /// Whether Neovim's current buffer, the one `markdown` reads, is no preview scratch and is
    /// the buffer the active pane's window shows: Neovim's current window is another while a focus
    /// request is in flight.
    public var currentIsPanes: Bool
    /// Whether Neovim's current buffer's `filetype` is `markdown`.
    public var markdown: Bool

    /// Creates the reads from their components.
    public init(
      hasPane: Bool, drawer: Bool, terminal: Bool, preview: Bool, editsInPlace: Bool,
      currentIsPanes: Bool, markdown: Bool
    ) {
      self.hasPane = hasPane
      self.drawer = drawer
      self.terminal = terminal
      self.preview = preview
      self.editsInPlace = editsInPlace
      self.currentIsPanes = currentIsPanes
      self.markdown = markdown
    }
  }

  /// What a refresh does to the control.
  public enum Reading: Equatable {
    /// Selects `mode`'s segment, or for `nil` disables the control with nothing selected.
    case mode(Mode?)
    /// Leaves the control as it is, since the reads describe no one moment of the pane.
    case hold
  }

  /// The control's reading of `reads`, taken while the snapshot's generation went from
  /// `generation` to `now`, where `generation` was read before the sync whose layout they read.
  ///
  /// A moved generation holds the control, since the layout then lags what the snapshot says,
  /// and so does an edit pane whose window Neovim's current buffer is not. Each hold ends at the
  /// wake that brings the reads together. A terminal, the drawer and a tab with no pane disable
  /// the control; a preview selects Preview; an edit pane on Markdown selects Edit in Place or
  /// Edit by its mode, and on any other buffer disables the control.
  public static func reading(_ reads: Reads, since generation: UInt64, now: UInt64) -> Reading {
    guard now == generation else { return .hold }
    if !reads.hasPane || reads.drawer || reads.terminal { return .mode(nil) }
    if reads.preview { return .mode(.preview) }
    guard reads.currentIsPanes else { return .hold }
    guard reads.markdown else { return .mode(nil) }
    return .mode(reads.editsInPlace ? .editInPlace : .edit)
  }

  /// The mode a click on segment `segment` switches the pane to while the control shows `shown`:
  /// `nil` for the selected segment, an index out of range and a control that shows no mode.
  public static func switchTarget(clicked segment: Int, shown: Mode?) -> Mode? {
    guard let shown, let clicked = mode(atSegment: segment), clicked != shown else { return nil }
    return clicked
  }

  /// The segment index of `mode`.
  public static func segment(of mode: Mode) -> Int {
    modes.firstIndex(of: mode) ?? 0
  }

  /// The mode at segment `segment`, or `nil` for an index out of range, `-1` included, which is
  /// a control with nothing selected.
  public static func mode(atSegment segment: Int) -> Mode? {
    modes.indices.contains(segment) ? modes[segment] : nil
  }

  /// The title the command registry gives `mode`'s command, which its segment's tooltip and
  /// accessibility description show.
  public static func title(for mode: Mode) -> String {
    switch mode {
    case .edit: return "Edit"
    case .editInPlace: return "Edit in Place"
    case .preview: return "Preview"
    }
  }

  /// The file name, with no extension, of `mode`'s icon for a dark appearance, or for a light
  /// one when `dark` is `false` (`resources/icons/README.md`).
  public static func iconName(for mode: Mode, dark: Bool) -> String {
    let stem: String
    switch mode {
    case .edit: stem = "pane-mode-edit"
    case .editInPlace: stem = "pane-mode-edit-in-place"
    case .preview: stem = "pane-mode-preview"
    }
    return stem + (dark ? "-dark" : "-light")
  }
}
