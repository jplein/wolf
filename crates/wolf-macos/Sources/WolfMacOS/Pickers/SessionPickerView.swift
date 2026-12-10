// The AppKit session picker overlay, which File > Sessions… opens.

import AppKit
import WolfKeyMap

/// A floating session picker overlaid (top-center) on the editor surface, over a
/// `PickerListView` of the running and saved sessions its controller listed off the main queue.
/// Choosing a row hands it to `onActivate`, which raises the tab showing the session or
/// attaches to it.
///
/// All state is plain main-thread properties (every method runs on the AppKit main thread).
final class SessionPickerView: NSView {
  /// The text of the empty search field.
  private static let placeholder = "Open session…"

  /// The home directory each row shows as `~`.
  private let home = FileManager.default.homeDirectoryForCurrentUser.path

  /// The sessions listed at the last `open(_:)`; empty while closed.
  private var sessions: [SessionPickerSeam.Session] = []

  /// What choosing a row does; the controller wires it to the coordinator.
  var onActivate: ((SessionPickerSeam.Row) -> Void)?

  /// The list this picker is built on.
  lazy var list = PickerListView<SessionPickerSeam.Row>(
    placeholder: Self.placeholder,
    rowSource: { [weak self] query in
      guard let self else { return [] }
      return SessionPickerSeam.rows(sessions, query: query, home: home)
    },
    display: { PickerRow(icon: nil, title: $0.title) },
    onActivate: { [weak self] row in self?.onActivate?(row) })

  /// The panel host that presents and dismisses this picker's floating child window, held
  /// weakly by the list.
  var host: PickerPanelHosting? {
    get { list.host }
    set { list.host = newValue }
  }

  /// Builds the picker. Starts hidden.
  init() {
    super.init(
      frame: NSRect(x: 0, y: 0, width: PickerList.panelWidth, height: PickerList.panelHeight))
    translatesAutoresizingMaskIntoConstraints = false
    list.onClose = { [weak self] in self?.sessions = [] }
    list.embed(in: self)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("SessionPickerView is not constructed from a nib")
  }

  /// Opens the picker over `sessions`, as the controller listed them. Idempotent.
  func open(_ sessions: [SessionPickerSeam.Session]) {
    guard !list.isOpen else { return }
    self.sessions = sessions
    list.open()
  }

  /// Closes the picker: orders its panel out and returns focus to the editor. Idempotent.
  func close() {
    list.close()
  }
}
