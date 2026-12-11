// The AppKit file picker overlay, fed by the Rust file-search bridge.

import AppKit
import UniformTypeIdentifiers
import WolfFFI
import WolfKeyMap

/// One row of the file picker.
struct FilePickerRow {
  /// The path relative to the working directory root, shown as the row's title.
  let title: String
  /// The absolute path opened on activation.
  let path: String
}

/// A floating file picker overlaid (top-center) on the editor surface, over a
/// `PickerListView`.
///
/// Holds a live `FfiFileSearch` session while open (dropping it on close cancels
/// the background traversal). A traversal wake refreshes it through
/// `scheduleRefresh()`. All state is plain main-thread properties (every method
/// runs on the AppKit main thread).
final class PickerView: NSView {
  private let handle: WolfCoreHandle
  private weak var paneContainer: PaneContainerView?
  /// The row icons, resolved once per file type, and only by the list's display
  /// closure, so only for the rows the list lays out.
  private let icons: PickerIconCache<NSImage>

  /// The list this picker is built on.
  private(set) lazy var list = PickerListView<FilePickerRow>(
    placeholder: "Open file…",
    rowSource: { [weak self] query in self?.fileRows(query) ?? [] },
    display: { [weak self] row in
      PickerRow(icon: self?.icons.icon(forPath: row.path), title: row.title)
    },
    onActivate: { [weak self] row in self?.openFile(row) })

  /// The panel host that presents/dismisses/refits this picker's floating child
  /// window (set by `WolfWindowController` after construction), held weakly by
  /// the list. The host is strong-held by the controller and owns this view (its
  /// panel's `contentView`).
  var host: PickerPanelHosting? {
    get { list.host }
    set { list.host = newValue }
  }

  /// The live file-search session while open; `nil` when closed.
  private var search: FfiFileSearch?

  /// Coalesces streaming traversal wakes into at most one `refresh()` per frame
  /// (~30fps) so a large load's many batch wakes don't each re-rank the whole
  /// accumulated list. Keystrokes and `open()` still call `refresh()` directly
  /// (immediate); only the background wake path goes through here.
  private lazy var refreshCoalescer = PickerRefreshCoalescer(
    schedule: { work in
      DispatchQueue.main.asyncAfter(
        deadline: .now() + PickerRefreshCoalescer.refreshInterval, execute: work)
    },
    perform: { [weak self] in self?.refresh() })

  /// Builds the picker bound to a live core `handle` and the editor
  /// `paneContainer` (re-focused on close), drawing row icons from `icons`.
  /// Starts hidden.
  init(
    handle: WolfCoreHandle, paneContainer: PaneContainerView,
    icons: PickerIconCache<NSImage> = PickerIconCache(resolve: PickerView.finderIcon(forType:))
  ) {
    self.handle = handle
    self.paneContainer = paneContainer
    self.icons = icons
    super.init(
      frame: NSRect(x: 0, y: 0, width: PickerList.panelWidth, height: PickerList.panelHeight))
    translatesAutoresizingMaskIntoConstraints = false
    list.onClose = { [weak self] in
      self?.refreshCoalescer.cancelPending()
      // Dropping the FileSearch cancels the background traversal.
      self?.search = nil
    }
    list.embed(in: self)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("PickerView is not constructed from a nib")
  }

  /// Opens the picker: starts a file search, then opens the list, whose initial
  /// `refresh()` shows what the search holds, its MRU-first seed once the server
  /// sends it (mirroring wolf-gnome's `PickerInner::open`). Idempotent.
  func open() {
    guard !list.isOpen else { return }
    search = handle.start_file_search()
    list.open()
  }

  /// Closes the picker: drops the file search (cancelling traversal), orders its
  /// panel out, and returns focus to the editor. Idempotent.
  func close() {
    list.close()
  }

  /// Rebuilds the results list for the current query from the latest search
  /// snapshot. No-op when closed.
  ///
  /// An empty query renders ALL entries MRU-first (the seed shown on open); a
  /// non-empty query ranks/filters them.
  func refresh() {
    list.refresh()
  }

  /// Requests a COALESCED refresh for a streaming traversal wake (see
  /// `refreshCoalescer`): a burst of batch wakes during a large load collapses to
  /// at most one `refresh()` per frame instead of one full re-rank per batch.
  func scheduleRefresh() {
    refreshCoalescer.request()
  }

  /// The Finder icon of file type `key`, a `PickerIconCache` type key, sized for
  /// a row. A key no type claims, the empty key included, gets the generic data
  /// file's icon.
  static func finderIcon(forType key: String) -> NSImage {
    let icon = NSWorkspace.shared.icon(for: UTType(filenameExtension: key) ?? .data)
    icon.size = NSSize(width: PickerRowCellView.iconSize, height: PickerRowCellView.iconSize)
    return icon
  }

  /// The list's row source: the search's ranked entries for `query`.
  private func fileRows(_ query: String) -> [FilePickerRow] {
    guard let search else { return [] }
    return search.ranked(query, UInt(PickerList.maxRows)).map {
      FilePickerRow(title: $0.display().toString(), path: $0.path().toString())
    }
  }

  /// Opens `row`'s file through `PaneContainerView.openPickedFile`, or
  /// `WolfCoreHandle.open` when there is no container.
  private func openFile(_ row: FilePickerRow) {
    if let paneContainer {
      paneContainer.openPickedFile(row.path)
    } else {
      handle.open(row.path)
    }
  }
}
