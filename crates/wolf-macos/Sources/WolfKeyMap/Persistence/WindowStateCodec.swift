// The window state's write to and read from the app-state store, through wolf-ffi's builder.

import CoreGraphics
import Foundation

/// Converts between the front-end's persistence types and the `wolf_ffi_app_state_*` surface,
/// in the shape `specs/application-state.md` §2 defines.
///
/// A window carries its ID, and a saved tab its own. A commit's window names each live tab by its
/// core's tab ID, since the core captures and posts its own tab, and carries a saved tab no core
/// holds whole: one the store read, such as an orphan whose core failed to start, as the bridge
/// tab it was read as, and any other by its tree. Only such a tree is encoded here, never live
/// state.
///
/// A pane zoom travels as the tab's `zoomed` pane index, the depth-first index of the first leaf
/// `SavedPaneNode` marks zoomed, and is read back onto that leaf; a drawer zoom travels as the
/// `drawer` reference and is read back as `SavedDrawer.zoomed`. An empty tab (`cwd == ""`)
/// writes its sidebar and no root, focus, zoom or drawer, whatever its layout holds. A folder tab
/// with no layout writes a lone edit pane on no file, which reads back as no layout.
public enum WindowStateCodec {
  /// One tab of a window a commit writes.
  public enum Tab: Equatable {
    /// The tab the core with this tab ID captures and posts.
    case core(id: String)
    /// A saved tab no core holds, written as given. `RestoreSeam.SavedTab` holds no terminal's
    /// number or name, so a tab the store read goes as `loaded`.
    case saved(RestoreSeam.SavedTab)
    /// A saved tab no core holds, as the store read it (`LoadedTab.tab`), such as an orphan whose
    /// core failed to start: written whole, every field it was read with kept.
    case loaded(FfiAppTab)

    /// Two `loaded` tabs are equal when they are one bridge tab.
    public static func == (lhs: Tab, rhs: Tab) -> Bool {
      switch (lhs, rhs) {
      case (.core(let a), .core(let b)): return a == b
      case (.saved(let a), .saved(let b)): return a == b
      case (.loaded(let a), .loaded(let b)): return a === b
      default: return false
      }
    }
  }

  /// One window a commit writes, frontmost first.
  public struct Window: Equatable {
    /// The window's ID; `""` only in a query that commits nothing, which reads as a fresh one.
    public let id: String
    /// The window's normal frame.
    public let frame: CGRect
    /// The index into `tabs` of the selected tab.
    public let activeTab: Int
    public let minimized: Bool
    /// The window's tabs, in tab-bar order.
    public let tabs: [Tab]
    /// Indices into `tabs`, most recently selected first, for §4's project-state rule.
    public let recency: [Int]

    public init(
      id: String, frame: CGRect, activeTab: Int, minimized: Bool, tabs: [Tab], recency: [Int]
    ) {
      self.id = id
      self.frame = frame
      self.activeTab = activeTab
      self.minimized = minimized
      self.tabs = tabs
      self.recency = recency
    }
  }

  /// What a restored tab rebuilds: the layout whose saved views the view seeds, the tab after
  /// `FfiAppTab.restored()`, and the bridge tab `WolfCoreHandle.restore_panes` restores, the tab
  /// as saved, since core rewrites it itself and reads each edit pane's saved mode before that.
  public struct Rebuild {
    public let layout: SavedPaneNode
    public let tab: FfiAppTab
  }

  /// One saved tab, as saved and as it restores.
  public struct LoadedTab {
    /// The tab as saved, which the launch plans from.
    public let saved: RestoreSeam.SavedTab
    /// The tab as saved on the bridge, which its core writes until it captures its own
    /// (`WolfCoreHandle.seed_tab`), and a commit writes whole while no core holds it (`Tab.loaded`).
    public let tab: FfiAppTab
    /// The restored tab to rebuild, `nil` when it has no root.
    public let rebuild: Rebuild?
  }

  /// One saved window.
  public struct LoadedWindow {
    /// The saved window's ID.
    public let id: String
    /// The saved frame, `nil` when it has no position.
    public let frame: CGRect?
    public let activeTab: Int
    public let minimized: Bool
    /// The window's tabs, in tab-bar order; never empty.
    public let tabs: [LoadedTab]
  }

  /// One directory's project state, as Open Folder restores it.
  public struct LoadedProject {
    /// The stored frame, `nil` when it has no position.
    public let frame: CGRect?
    public let tab: LoadedTab
  }

  /// Mirrors wolf-ffi's `mod pane_kind`.
  enum PaneKind: UInt8, BridgeDiscriminant {
    case edit = 0
    case preview = 1
    case terminal = 2

    static let bridgeTable = "pane_kind"

    /// Decodes `FfiAppNode.kind()`; an unknown value is reported and is `.edit`.
    init(ffi: UInt8) {
      self = Self.decoding(ffi) ?? .edit
    }
  }

  /// Mirrors wolf-ffi's `mod pane_ref`.
  enum PaneRef: UInt8, BridgeDiscriminant {
    case none = 0
    case pane = 1
    case drawer = 2

    static let bridgeTable = "pane_ref"

    /// Decodes a tab's `focused_kind()` or `zoomed_kind()`; an unknown value is reported and
    /// is `.none`, so nothing focused or zoomed is restored.
    init(ffi: UInt8) {
      self = Self.decoding(ffi) ?? .none
    }
  }

  /// Mirrors wolf-ffi's `mod sidebar_mode`.
  enum SidebarMode: UInt8, BridgeDiscriminant {
    case unset = 0
    case tree = 1
    case search = 2

    static let bridgeTable = "sidebar_mode"

    /// Decodes a tab's `sidebar_mode()`; an unknown value is reported and is `.unset`.
    init(ffi mode: UInt8) {
      self = Self.decoding(mode) ?? .unset
    }
  }

  /// Mirrors wolf-ffi's `mod tristate`.
  enum Tristate: UInt8, BridgeDiscriminant {
    case unset = 0
    case off = 1
    case on = 2

    static let bridgeTable = "tristate"

    /// Decodes an optional boolean; an unknown value is reported and is `.unset`.
    init(ffi flag: UInt8) {
      self = Self.decoding(flag) ?? .unset
    }
  }

  /// Submits `windows`, in list order, to the shared app-state store, which writes the window
  /// state and the project states in one transaction. It does not flush.
  public static func submit(_ windows: [Window]) {
    feed(windows)
    wolf_ffi_app_state_commit()
  }

  /// Replaces the builder's scratch with `windows`, in list order.
  private static func feed(_ windows: [Window]) {
    wolf_ffi_app_state_begin()
    for window in windows {
      wolf_ffi_app_state_add_window(
        window.id, true, window.frame.origin.x, window.frame.origin.y, window.frame.size.width,
        window.frame.size.height, UInt32(clamping: window.activeTab))
      if window.minimized { wolf_ffi_app_state_window_minimized(true) }
      for tab in window.tabs {
        switch tab {
        case .core(let id): wolf_ffi_app_state_add_core_tab(id)
        case .saved(let saved): submitTab(saved)
        case .loaded(let loaded): wolf_ffi_app_state_add_loaded_tab(loaded)
        }
      }
      for index in window.recency {
        wolf_ffi_app_state_push_recency(UInt32(clamping: index))
      }
    }
  }

  /// The window and tab indices into `windows` of the tab Open Folder focuses for `directory`,
  /// by §4's rule, or `nil` when no tab is open on it. Feeds the builder as `submit` does, minus
  /// the commit, so it writes nothing.
  public static func projectTab(_ directory: String, windows: [Window]) -> (window: Int, tab: Int)?
  {
    feed(windows)
    let answer = wolf_ffi_app_state_project_tab(directory)
    guard answer.found() else { return nil }
    return (Int(answer.window()), Int(answer.tab()))
  }

  /// The project directory of `specs/cli-and-file-open.md` §5.1 step 2 for `file`, given the
  /// tabs of `windows` as the directories open in tabs. Feeds the builder as `submit` does, minus
  /// the commit, so it writes nothing.
  public static func projectDirectory(_ file: String, windows: [Window]) -> String {
    feed(windows)
    return wolf_ffi_app_state_project_directory(file).toString()
  }

  /// Reads a directory's project state, `nil` when it has none.
  public static func loadProject(_ project: FfiProjectState) -> LoadedProject? {
    guard project.found() else { return nil }
    let frame =
      project.has_position()
      ? CGRect(x: project.x(), y: project.y(), width: project.width(), height: project.height())
      : nil
    return LoadedProject(frame: frame, tab: loadedTab(project.tab()))
  }

  /// Reads a tab a session's server holds (`WolfCoreHandle.saved_tab`) as a saved one.
  public static func loadTab(_ tab: FfiAppTabRef) -> LoadedTab {
    loadedTab(tab)
  }

  /// Reads the saved window state, frontmost first. A window with no tabs is dropped.
  public static func load(_ state: FfiAppState) -> [LoadedWindow] {
    // Element refs must not outlive their vec, so `windows` and `tabs` stay bound.
    let windows = state.windows()
    var result: [LoadedWindow] = []
    for i in 0..<windows.len() {
      guard let window = windows.get(index: UInt(i)) else { continue }
      let tabs = window.tabs()
      var loaded: [LoadedTab] = []
      for j in 0..<tabs.len() {
        guard let tab = tabs.get(index: UInt(j)) else { continue }
        loaded.append(loadedTab(tab))
      }
      if loaded.isEmpty { continue }
      let frame =
        window.has_position()
        ? CGRect(x: window.x(), y: window.y(), width: window.width(), height: window.height())
        : nil
      result.append(
        LoadedWindow(
          id: window.id().toString(), frame: frame, activeTab: Int(window.active_tab()),
          minimized: window.minimized(),
          tabs: loaded))
    }
    return result
  }

  /// Pushes `tab` onto the last window: its references, sidebar and drawer, then its root.
  private static func submitTab(_ tab: RestoreSeam.SavedTab) {
    let folder = !tab.cwd.isEmpty
    let focused = folder ? reference(tab.focused) : (PaneRef.none, 0)
    let zoomed: (PaneRef, UInt32)
    if folder, let index = tab.layout?.zoomedLeafIndex {
      zoomed = (.pane, UInt32(clamping: index))
    } else if folder, tab.drawer?.zoomed == true {
      zoomed = (.drawer, 0)
    } else {
      zoomed = (.none, 0)
    }
    wolf_ffi_app_state_add_tab(
      tab.id, tab.cwd, tab.sidebarVisible, focused.0.rawValue, focused.1, zoomed.0.rawValue,
      zoomed.1)
    let sidebar = tab.sidebar
    if sidebar != RestoreSeam.SavedSidebar() {
      wolf_ffi_app_state_tab_sidebar(
        sidebarMode(sidebar).rawValue, sidebar.query ?? "", sidebar.caseSensitive ?? false,
        sidebar.useRegex ?? false, sidebar.allFiles ?? false)
    }
    guard folder else { return }
    if let drawer = tab.drawer {
      wolf_ffi_app_state_tab_drawer(drawer.open, drawer.share)
    }
    pushRoot(tab.layout ?? .leaf(path: "", preview: false))
  }

  /// Hands `handle`'s core the tab's sidebar, `visible` and `sidebar`, which its saved tab
  /// writes: a `SavedSidebar()` hands `visible` alone, as `submitTab` writes a saved tab's.
  public static func setSidebar(
    _ handle: WolfCoreHandleRef, visible: Bool, sidebar: RestoreSeam.SavedSidebar
  ) {
    let mode: SidebarMode = sidebar == RestoreSeam.SavedSidebar() ? .unset : sidebarMode(sidebar)
    handle.set_sidebar(
      visible, mode.rawValue, sidebar.query ?? "", sidebar.caseSensitive ?? false,
      sidebar.useRegex ?? false, sidebar.allFiles ?? false)
  }

  /// The `sidebar_mode` discriminant of `sidebar`'s mode.
  private static func sidebarMode(_ sidebar: RestoreSeam.SavedSidebar) -> SidebarMode {
    switch sidebar.mode {
    case .tree: return .tree
    case .search: return .search
    case nil: return .unset
    }
  }

  /// A pane reference as a `pane_ref` kind and its index.
  private static func reference(_ ref: RestoreSeam.SavedPaneRef?) -> (PaneRef, UInt32) {
    switch ref {
    case .pane(let index): return (.pane, UInt32(clamping: index))
    case .drawer: return (.drawer, 0)
    case nil: return (.none, 0)
    }
  }

  /// Replays `node` through the builder in post order onto the last tab's root, each pane
  /// followed by its mode and its view's cursor or scroll.
  private static func pushRoot(_ node: SavedPaneNode) {
    for token in PaneLayoutCodec.postOrderTokens(node) {
      switch token {
      case .leaf(let path, let preview, let terminal, let inPlace, _, let view, let weight):
        let kind: PaneKind = terminal ? .terminal : preview ? .preview : .edit
        wolf_ffi_app_state_push_pane(kind.rawValue, path, weight)
        if kind == .edit, inPlace { wolf_ffi_app_state_pane_in_place() }
        if kind == .edit, let cursor = view.cursor, let topLine = view.topLine {
          wolf_ffi_app_state_pane_cursor(cursor.line, cursor.col, topLine)
        } else if kind == .preview, let scroll = view.scroll {
          wolf_ffi_app_state_pane_scroll(scroll)
        }
      case .split(let orientation, let childCount, let weight):
        wolf_ffi_app_state_push_layout(
          orientation.rawValue, UInt32(clamping: childCount), weight)
      }
    }
    wolf_ffi_app_state_commit_root()
  }

  /// One saved tab, as saved and after `restored()`.
  private static func loadedTab(_ tab: FfiAppTabRef) -> LoadedTab {
    var layout: SavedPaneNode?
    if tab.has_root() {
      let node = project(tab.root(), zoomed: zoomedIndex(tab))
      layout = node.isEmptyLeaf ? nil : node
    }
    let saved = RestoreSeam.SavedTab(
      cwd: tab.directory().toString(), sidebarVisible: tab.sidebar_visible(), layout: layout,
      focused: focusedRef(tab), sidebar: sidebar(tab), drawer: drawer(tab),
      id: tab.id().toString())
    let restored = tab.restored()
    let rebuild =
      restored.has_root()
      ? Rebuild(layout: project(restored.root(), zoomed: zoomedIndex(restored)), tab: tab.owned())
      : nil
    return LoadedTab(saved: saved, tab: tab.owned(), rebuild: rebuild)
  }

  /// The tab's focused pane, `nil` when it saved none.
  private static func focusedRef(_ tab: FfiAppTabRef) -> RestoreSeam.SavedPaneRef? {
    switch PaneRef(ffi: tab.focused_kind()) {
    case .pane: return .pane(Int(tab.focused_index()))
    case .drawer: return .drawer
    case .none: return nil
    }
  }

  /// The tab's sidebar mode, query and toggles, each `nil` when unset.
  private static func sidebar(_ tab: FfiAppTabRef) -> RestoreSeam.SavedSidebar {
    let mode: SidebarPanel?
    switch SidebarMode(ffi: tab.sidebar_mode()) {
    case .tree: mode = .tree
    case .search: mode = .search
    case .unset: mode = nil
    }
    func flag(_ raw: UInt8) -> Bool? {
      switch Tristate(ffi: raw) {
      case .on: return true
      case .off: return false
      case .unset: return nil
      }
    }
    return RestoreSeam.SavedSidebar(
      mode: mode, query: tab.has_query() ? tab.query().toString() : nil,
      caseSensitive: flag(tab.case_sensitive()), useRegex: flag(tab.use_regex()),
      allFiles: flag(tab.all_files()))
  }

  /// The tab's drawer, zoomed when the tab's zoom is the drawer; `nil` when it saved none.
  private static func drawer(_ tab: FfiAppTabRef) -> RestoreSeam.SavedDrawer? {
    guard tab.has_drawer() else { return nil }
    return RestoreSeam.SavedDrawer(
      open: tab.drawer_open(), share: tab.drawer_share(),
      zoomed: PaneRef(ffi: tab.zoomed_kind()) == .drawer)
  }

  /// The depth-first index of the tab's zoomed pane, `nil` when it zooms none.
  private static func zoomedIndex(_ tab: FfiAppTabRef) -> Int? {
    PaneRef(ffi: tab.zoomed_kind()) == .pane ? Int(tab.zoomed_index()) : nil
  }

  /// Projects a bridge node into a `SavedPaneNode`, marking the leaf at depth-first index
  /// `zoomed`.
  private static func project(_ root: FfiAppNode, zoomed: Int?) -> SavedPaneNode {
    var next = 0
    func walk(_ node: FfiAppNodeRef) -> SavedPaneNode {
      if node.is_pane() {
        defer { next += 1 }
        let kind = PaneKind(ffi: node.kind())
        var view = SavedPaneView()
        if node.has_cursor() {
          view.cursor = SavedPaneView.Cursor(line: node.cursor_line(), col: node.cursor_col())
        }
        if node.has_top_line() { view.topLine = node.top_line() }
        if node.has_scroll() { view.scroll = node.scroll() }
        return .leaf(
          path: node.path().toString(), preview: kind == .preview, terminal: kind == .terminal,
          inPlace: node.in_place(), zoomed: next == zoomed, view: view)
      }
      var weights: [Double] = []
      var children: [SavedPaneNode] = []
      for i in 0..<node.child_count() {
        weights.append(node.weight(i))
        children.append(walk(node.child(i)))
      }
      return .split(
        orientation: Orientation(ffi: node.orientation()) ?? .horizontal, weights: weights,
        children: children)
    }
    return walk(root)
  }
}
