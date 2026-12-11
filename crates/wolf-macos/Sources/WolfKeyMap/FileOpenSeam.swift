// The pure routing of a path opened from outside Wolf: `specs/cli-and-file-open.md` §4 and §5.

import Foundation

/// Routes an open request to Open Folder, to a named tab, or to a file's project. AppKit-free:
/// the coordinator passes its live windows as tab ids and directories, as it does to
/// `OpenFolderSeam`.
public enum FileOpenSeam {
  /// What a request asks for, as core resolved it.
  public enum Target {
    /// No path: launch or activate Wolf.
    case activate
    /// An existing directory, canonical.
    case directory(String)
    /// A file, existing or not.
    case file(String)
  }

  /// One request from the socket or from Finder.
  public struct Request {
    public let target: Target
    /// The request's `WOLF_SESSION_ID`, lowercase; `""` when it has none.
    public let sessionId: String
    /// The drained item to hand to `WolfCoreHandle.place_file_waiting` with the file; `nil` when
    /// the request does not wait. Dropping it unhanded ends the command's wait with `1`.
    public let wait: FfiOpenItem?
    /// The machine `--host` named, whose path `target` is; `""` for this machine's.
    public let machine: String

    init(target: Target, sessionId: String, machine: String = "") {
      self.target = target
      self.sessionId = sessionId
      self.machine = machine
      wait = nil
    }

    /// Decodes a drained or Finder item. An unknown kind is an activate.
    public init(_ item: FfiOpenItemRef) {
      (target, sessionId) = Self.decode(item)
      machine = item.machine().toString()
      wait = nil
    }

    /// Decodes a drained item, taken from its vec with `pop()`, and keeps it when it waits.
    public init(owning item: FfiOpenItem) {
      (target, sessionId) = Self.decode(item)
      machine = item.machine().toString()
      wait = item.waits() ? item : nil
    }

    /// An item's target, an unknown kind decoding as an activate, and its session ID.
    private static func decode(_ item: FfiOpenItemRef) -> (Target, String) {
      let path = item.path().toString()
      let target: Target
      switch OpenKind(ffi: item.kind()) {
      case .directory: target = .directory(path)
      case .file: target = .file(path)
      case .activate: target = .activate
      }
      return (target, item.session_id().toString())
    }
  }

  /// Mirrors wolf-ffi's `mod open_kind`.
  enum OpenKind: UInt8, BridgeDiscriminant {
    case activate = 0
    case directory = 1
    case file = 2

    static let bridgeTable = "open_kind"

    /// Decodes `FfiOpenItem.kind()`; an unknown value is reported and is `.activate`, so
    /// nothing opens.
    init(ffi: UInt8) {
      self = Self.decoding(ffi) ?? .activate
    }
  }

  /// Mirrors wolf-ffi's `mod window_command`: what a drained item asks of the coordinator.
  public enum WindowCommandKind: UInt8, BridgeDiscriminant {
    case open = 0
    case newWindow = 1
    case newTab = 2
    case closeWindow = 3
    case closeTab = 4
    case focusWindow = 5
    case focusTab = 6

    public static let bridgeTable = "window_command"

    /// Decodes `FfiOpenItem.command()`; an unknown value is reported and is `nil`, and the
    /// coordinator drops the item, which answers its command.
    public init?(ffi: UInt8) {
      guard let kind = Self.decoding(ffi) else { return nil }
      self = kind
    }
  }

  /// What the coordinator does with a request. `current` is §4's current tab, `nil` with no
  /// live window.
  public enum Route {
    /// Raise the current tab, or activate the app.
    case activate(current: Int?)
    /// Open Folder on `directory` from `current`.
    case openFolder(directory: String, current: Int?)
    /// §5.1 rule 1: open `file` in the live tab `tab` that shows the request's session.
    case openFile(file: String, tab: Int)
    /// Open Folder on `file`'s project, `project`, from `current`, then open `file` in the tab
    /// that lands.
    case openFileInProject(file: String, project: String, current: Int?)
  }

  /// The route for `request`. `sessions` maps each live tab's id to the session its terminals
  /// carry in `WOLF_SESSION_ID`; only a tab in `windows` counts, and a request whose session no
  /// such tab shows is handled as if it had none (§3).
  public static func route(
    _ request: Request, windows: [OpenFolderSeam.LiveWindow], sessions: [Int: String],
    stacking: StackingOrder
  ) -> Route {
    let front = currentTab(windows: windows, stacking: stacking)
    let live =
      request.sessionId.isEmpty
      ? nil
      : showing(
        request.sessionId, front: front, windows: windows, sessions: sessions, stacking: stacking)
    let current = live ?? front
    switch request.target {
    case .activate:
      return .activate(current: current)
    case .directory(let directory):
      return .openFolder(directory: directory, current: current)
    case .file(let file):
      if let live { return .openFile(file: file, tab: live) }
      let open = windows.map { window in
        WindowStateCodec.Window(
          id: "", frame: .zero, activeTab: 0, minimized: false,
          tabs: window.tabs.map {
            .saved(
              RestoreSeam.SavedTab(
                cwd: $0.machine.isEmpty ? $0.directory : "", sidebarVisible: true, layout: nil))
          },
          recency: [])
      }
      return .openFileInProject(
        file: file, project: WindowStateCodec.projectDirectory(file, windows: open),
        current: current)
    }
  }

  /// What the coordinator does with a request whose path is of another machine, from `--host`.
  /// `current` is §4's current tab, `nil` with no live window.
  public enum RemoteRoute {
    /// Open Remote Folder on `directory` from `current`.
    case openFolder(directory: String, current: Int?)
    /// Open Remote Folder on `folder` from `current`, then open `file` in the tab that lands.
    case openFile(file: String, folder: String, current: Int?)
  }

  /// The route for `request`, whose path is of `request.machine`; `nil` for an activate. A file's
  /// folder is the nearest directory of a live tab of that machine that contains it, else its own
  /// directory: no tab of another machine, or of this one, counts, and no repository is looked
  /// for, since that disk is not this Mac's.
  public static func remoteRoute(
    _ request: Request, windows: [OpenFolderSeam.LiveWindow], stacking: StackingOrder
  ) -> RemoteRoute? {
    let current = currentTab(windows: windows, stacking: stacking)
    switch request.target {
    case .activate:
      return nil
    case .directory(let directory):
      return .openFolder(directory: directory, current: current)
    case .file(let file):
      let open = windows.flatMap(\.tabs).filter { $0.machine == request.machine }
      let containing = open.map(\.directory).filter { holds($0, file) }
      let nearest = containing.max { $0.count < $1.count }
      let own = (file as NSString).deletingLastPathComponent
      return .openFile(file: file, folder: nearest ?? own, current: current)
    }
  }

  /// Whether `directory`, a path, holds `file` at any depth, by its components.
  static func holds(_ directory: String, _ file: String) -> Bool {
    guard !directory.isEmpty else { return false }
    return directory == "/" || file.hasPrefix(directory + "/")
  }

  /// §5.1 rule 1's tab for `session`: `front`, the frontmost window's active tab, when it shows
  /// the session, else the first tab that does by the stacking order of `windows` and each
  /// window's tab-bar order; `nil` when no tab does.
  static func showing(
    _ session: String, front: Int?, windows: [OpenFolderSeam.LiveWindow],
    sessions: [Int: String], stacking: StackingOrder
  ) -> Int? {
    if let front, sessions[front] == session { return front }
    let ids = windows.map { $0.tabs.map(\.id) }
    for index in stacking.order(ids) {
      if let tab = ids[index].first(where: { sessions[$0] == session }) { return tab }
    }
    return nil
  }

  /// The frontmost window's active tab: its selected tab, else its most recent one, as
  /// `OpenFolderSeam.step` reads them. `nil` with no window or an empty one.
  public static func currentTab(windows: [OpenFolderSeam.LiveWindow], stacking: StackingOrder)
    -> Int?
  {
    let ids = windows.map { $0.tabs.map(\.id) }
    guard let front = stacking.order(ids).first else { return nil }
    let tabs = ids[front]
    if let selected = windows[front].selected, tabs.contains(selected) { return selected }
    return stacking.recency(tabs).first.map { tabs[$0] }
  }
}
