// The AppKit terminal picker overlay, which Show, Kill and Rename Terminal open.

import AppKit
import WolfFFI
import WolfKeyMap

/// A floating terminal picker overlaid (top-center) on the editor surface, over a
/// `PickerListView` of the tab's running terminals as `terminal_list()` reports them at open.
/// Its `mode`, fixed at construction, decides what choosing a row does.
///
/// All state is plain main-thread properties (every method runs on the AppKit main thread).
final class TerminalPickerView: NSView {
  /// What choosing a row does: show the terminal in the active pane, hang it up, or ask for its
  /// new name.
  let mode: TerminalPickerSeam.Mode

  private let handle: WolfCoreHandle
  private weak var paneContainer: PaneContainerView?

  /// The home directory each row shows as `~`.
  private let home = FileManager.default.homeDirectoryForCurrentUser.path

  /// The terminals listed at the last `open()`; empty while closed.
  private var terminals: [TerminalPickerSeam.Terminal] = []

  /// The list this picker is built on. Internal rather than private so tests read its rows and
  /// activate its selection.
  lazy var list = PickerListView<TerminalPickerSeam.Row>(
    placeholder: mode.placeholder,
    rowSource: { [weak self] query in
      guard let self else { return [] }
      return TerminalPickerSeam.rows(terminals, query: query, home: home)
    },
    display: { PickerRow(icon: nil, title: $0.title) },
    onActivate: { [weak self] row in self?.activate(row) })

  /// The panel host that presents/dismisses/refits this picker's floating child window (set by
  /// `WolfWindowController` after construction), held weakly by the list.
  var host: PickerPanelHosting? {
    get { list.host }
    set { list.host = newValue }
  }

  /// Builds the picker in `mode`, bound to a live core `handle` and the editor `paneContainer`
  /// (re-focused on close, and where Show Terminal's choice goes). Starts hidden.
  init(handle: WolfCoreHandle, paneContainer: PaneContainerView, mode: TerminalPickerSeam.Mode) {
    self.handle = handle
    self.paneContainer = paneContainer
    self.mode = mode
    super.init(
      frame: NSRect(x: 0, y: 0, width: PickerList.panelWidth, height: PickerList.panelHeight))
    translatesAutoresizingMaskIntoConstraints = false
    list.onClose = { [weak self] in self?.terminals = [] }
    list.embed(in: self)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("TerminalPickerView is not constructed from a nib")
  }

  /// Opens the picker over the tab's running terminals, or refuses and opens nothing when the
  /// tab has none. Idempotent.
  func open() {
    guard !list.isOpen else { return }
    let listed = handle.terminal_list().map { TerminalPickerSeam.Terminal($0) }
    guard !listed.isEmpty else {
      switch mode {
      case .show: paneContainer?.refuse(RefusalSeam.noTerminalToShow)
      case .kill: paneContainer?.refuse(RefusalSeam.noTerminalToKill)
      case .rename: paneContainer?.refuse(RefusalSeam.noTerminalToRename)
      }
      return
    }
    terminals = listed
    list.open()
  }

  /// Closes the picker: orders its panel out and returns focus to the editor. Idempotent.
  func close() {
    list.close()
  }

  /// Acts on the chosen row by `mode`. Rename's sheet begins on the next turn of the main queue,
  /// after the list's `close()` has returned focus to the editor.
  private func activate(_ row: TerminalPickerSeam.Row) {
    switch mode {
    case .show: paneContainer?.showTerminal(row.id)
    case .kill: handle.close_terminal(row.id)
    case .rename:
      DispatchQueue.main.async { [weak paneContainer] in paneContainer?.renameTerminal(row.id) }
    }
  }
}
