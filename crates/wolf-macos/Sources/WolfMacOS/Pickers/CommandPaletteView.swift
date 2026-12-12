// The AppKit command palette overlay, fed by the Rust command-palette bridge.

import AppKit
import WolfFFI
import WolfKeyMap

/// One row of the command palette, carrying the label plus the kind-specific
/// payload the controller needs to activate it. Module-internal (not file-private)
/// because `WolfWindowController.activatePaletteRow(_:)` — in another file of the
/// same module — receives it through the `onActivate` closure.
struct CommandPaletteRow {
  /// The label shown in the list.
  let label: String
  /// Which of the three palette actions this row performs.
  let kind: PaletteSeam.PaletteRowKind
  /// For a `.staticCommand` row: the FFI `command_kind` to dispatch; 0 otherwise.
  let commandKind: UInt8
  /// For a `.switchWindow` row: the raise-target window index; 0 otherwise.
  let windowIndex: UInt16
  /// For an `.openRecent` row: the folder's path on its machine; `""` otherwise.
  let path: String
  /// For an `.openRecent` row: the folder's machine, `""` for this one; `""` otherwise.
  let machine: String
  /// The opaque MRU key recorded on activation.
  let mruKey: String
}

/// A floating command palette overlaid (top-center) on the editor surface, over a
/// `PickerListView`.
///
/// Holds a live `FfiCommandPalette` session while open. All state is plain
/// main-thread properties (every method runs on the AppKit main thread).
final class CommandPaletteView: NSView {
  private let handle: WolfCoreHandle
  private weak var paneContainer: PaneContainerView?

  /// The list this palette is built on.
  private lazy var list = PickerListView<CommandPaletteRow>(
    placeholder: "Run a command…",
    rowSource: { [weak self] query in self?.commandRows(query) ?? [] },
    // Command rows carry no icon; only the label is shown.
    display: { PickerRow(icon: nil, title: $0.label) },
    onActivate: { [weak self] row in self?.activate(row) })

  /// The panel host that presents/dismisses/refits this palette's floating child
  /// window (set by `WolfWindowController` after construction), held weakly by
  /// the list. The host is strong-held by the controller and owns this view (its
  /// panel's `contentView`).
  var host: PickerPanelHosting? {
    get { list.host }
    set { list.host = newValue }
  }

  /// The live command-palette session while open; `nil` when closed.
  private var session: FfiCommandPalette?

  /// Invoked with the chosen row on activation (before `close()`); the controller
  /// performs the row's kind-specific action. The chosen row reaches the
  /// controller this way (the same pattern as `PaneContainerView.onPickerTrigger`
  /// / `EmptyStateView.onOpenFolder`).
  var onActivate: ((CommandPaletteRow) -> Void)?

  /// Builds the palette bound to a live core `handle` and the editor
  /// `paneContainer` (re-focused on close). Starts hidden.
  init(handle: WolfCoreHandle, paneContainer: PaneContainerView) {
    self.handle = handle
    self.paneContainer = paneContainer
    super.init(
      frame: NSRect(x: 0, y: 0, width: PickerList.panelWidth, height: PickerList.panelHeight))
    translatesAutoresizingMaskIntoConstraints = false
    list.onClose = { [weak self] in self?.session = nil }
    list.embed(in: self)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("CommandPaletteView is not constructed from a nib")
  }

  /// Opens the palette: creates a fresh session seeded with every machine's recent
  /// folders + command MRU, feeds each OTHER window, then opens the list, whose
  /// initial `refresh()` shows the empty-query MRU-first seed immediately.
  /// Idempotent.
  ///
  /// `otherWindows` is the coordinator's window list EXCLUDING this window (the
  /// current window cannot switch to itself).
  func open(otherWindows: [(index: Int, cwd: String)]) {
    guard !list.isOpen else { return }
    let session = handle.command_palette()
    for window in otherWindows {
      session.add_window(UInt16(truncatingIfNeeded: window.index), window.cwd)
    }
    self.session = session
    list.open()
  }

  /// Closes the palette: drops the session, orders its panel out, and returns
  /// focus to the editor. Idempotent.
  func close() {
    list.close()
  }

  /// The list's row source: the session's ranked rows for `query`, each mapped
  /// into a `CommandPaletteRow`.
  private func commandRows(_ query: String) -> [CommandPaletteRow] {
    guard let session else { return [] }
    var rows: [CommandPaletteRow] = []
    for row in session.ranked(query, UInt(PickerList.maxRows)) {
      // An unknown row-kind discriminant is skipped (defensive; the bridge emits only the kinds
      // `PaletteRowKind` decodes).
      guard let kind = PaletteSeam.PaletteRowKind(ffi: row.row_kind()) else { continue }
      rows.append(
        CommandPaletteRow(
          label: row.display().toString(),
          kind: kind,
          commandKind: row.command_kind(),
          windowIndex: row.window_index(),
          path: row.path().toString(),
          machine: row.machine().toString(),
          mruKey: row.mru_key().toString()))
    }
    return rows
  }

  /// Records `row`'s MRU key, then hands it to `onActivate` for its kind-specific
  /// action; the list closes after.
  private func activate(_ row: CommandPaletteRow) {
    session?.record(row.mruKey)
    onActivate?(row)
  }
}
