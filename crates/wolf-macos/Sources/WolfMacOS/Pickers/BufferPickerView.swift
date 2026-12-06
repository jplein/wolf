// The AppKit buffer picker overlay, fed by the Rust buffer-picker bridge.

import AppKit
import WolfFFI
import WolfKeyMap

/// One row of the buffer picker, carrying the label plus the buffer handle to
/// switch to. Module-internal so `WolfWindowController` (in another file of the
/// same module) can receive it through the `onActivate` closure.
struct BufferPickerRow {
  /// The label shown in the list (cwd-relative path, or `[No Name]`).
  let label: String
  /// The Neovim buffer handle to switch the active pane to on activation.
  let bufnr: Int64
  /// Whether the buffer has unsaved modifications (shown in the row chrome).
  let modified: Bool
}

/// A floating buffer picker overlaid (top-center) on the editor surface, over a
/// `PickerListView`.
///
/// Holds a live `FfiBufferPicker` session while open. All state is plain
/// main-thread properties (every method runs on the AppKit main thread).
final class BufferPickerView: NSView {
  /// The marker suffixed to a modified buffer's label.
  private static let modifiedMarker = "  ●"

  private let handle: WolfCoreHandle
  private weak var paneContainer: PaneContainerView?

  /// The list this picker is built on.
  private lazy var list = PickerListView<BufferPickerRow>(
    placeholder: "Switch to buffer…",
    // Open on row 2 (index 1) so a bare <CR> switches to the most-recently-used OTHER buffer;
    // the list clamps it for a 0/1-row list.
    openSelection: 1,
    rowSource: { [weak self] query in self?.bufferRows(query) ?? [] },
    // Buffer rows carry no icon; only the label is shown.
    display: {
      PickerRow(
        icon: nil, title: $0.modified ? $0.label + BufferPickerView.modifiedMarker : $0.label)
    },
    onActivate: { [weak self] row in self?.onActivate?(row) })

  /// The panel host that presents/dismisses/refits this picker's floating child
  /// window (set by `WolfWindowController` after construction), held weakly by
  /// the list. The host is strong-held by the controller and owns this view (its
  /// panel's `contentView`).
  var host: PickerPanelHosting? {
    get { list.host }
    set { list.host = newValue }
  }

  /// The live buffer-picker session while open; `nil` when closed.
  private var session: FfiBufferPicker?

  /// Invoked with the chosen row on activation (before `close()`); the controller
  /// performs the buffer switch. Records NO MRU. The same `onActivate` pattern the
  /// command palette uses.
  var onActivate: ((BufferPickerRow) -> Void)?

  /// Builds the picker bound to a live core `handle` and the editor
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
    fatalError("BufferPickerView is not constructed from a nib")
  }

  /// Opens the picker: snapshots a fresh session from the core's listed buffers,
  /// then opens the list, whose initial `refresh()` shows the empty-query
  /// MRU-first seed immediately with ROW 2 preselected. Idempotent.
  func open() {
    guard !list.isOpen else { return }
    session = handle.buffer_picker()
    list.open()
  }

  /// Closes the picker: drops the session, orders its panel out, and returns focus
  /// to the editor. Idempotent.
  func close() {
    list.close()
  }

  /// The list's row source: the session's ranked buffers for `query`. An empty
  /// query lists ALL buffers MRU-first, the current buffer at row 0.
  private func bufferRows(_ query: String) -> [BufferPickerRow] {
    guard let session else { return [] }
    return session.ranked(query, UInt(PickerList.maxRows)).map {
      BufferPickerRow(label: $0.display().toString(), bufnr: $0.bufnr(), modified: $0.modified())
    }
  }
}
