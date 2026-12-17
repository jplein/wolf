// Pure write-side decisions for state persistence: which windows a commit names, and when.

import CoreGraphics
import Foundation

/// Which windows and tabs a commit names, and when a commit runs. Each tab's core captures and
/// posts the tab itself. A namespace (`enum` with only static members), the write-side
/// counterpart of `RestoreSeam`.
public enum SessionSeam {
  /// The quit's order (§4): every view captures, then the final write is committed and
  /// flushed, and only then does any view tear its Neovim down.
  public static func terminate<View>(
    _ views: [View], capture: (View) -> Void, commit: () -> Void, flush: () -> Void,
    teardown: (View) -> Void
  ) {
    views.forEach(capture)
    commit()
    flush()
    views.forEach(teardown)
  }

  /// What closing one view commits.
  public enum CloseCommit: Equatable {
    /// Commit nothing.
    case skip
    /// Commit now, with the closing view and every view closed in the same burst
    /// still in the tree.
    case keepSubtree
    /// Commit later, without the closing view.
    case dropSubtree
  }

  /// What closing a view commits. While terminating, nothing: the terminate
  /// commit already wrote the whole tree. Closing the last live view quits the
  /// app, so it keeps its subtree. Any other close drops it.
  public static func closeCommit(terminating: Bool, otherLiveViews: Int) -> CloseCommit {
    if terminating { return .skip }
    return otherLiveViews == 0 ? .keepSubtree : .dropSubtree
  }

  /// Groups every view close of one runloop turn into a burst, and makes a keep
  /// commit in that burst write the tree read at the burst's first close.
  ///
  /// The tree is read at the first close because the tabs that close in one turn
  /// close their windows in turn: by the last close, which is the keep, the earlier
  /// tabs are torn down and have left the group, so a fresh read would keep only the
  /// last tab. Only tabs whose close is not refused close in one turn; a tab whose
  /// Neovim is asked closes on its own `close_tab`, in a turn of its own. A tab
  /// closed alone ends its burst on the next turn, so a later close reads afresh and
  /// the closed tab stays dropped.
  ///
  /// The collaborators are injected: `scheduleEnd` runs the burst's end on the next
  /// turn (production: `DispatchQueue.main.async`), `read` walks the live tree, and
  /// `commit` writes a tree.
  public final class CloseBurst<Tree> {
    private let scheduleEnd: (@escaping () -> Void) -> Void
    private let read: () -> Tree
    private let commit: (Tree) -> Void
    /// Whether a burst is open. Its own flag, since `Tree` may be optional and a read
    /// may return `nil`.
    private var isOpen = false
    /// The tree read at the open burst's first close.
    private var tree: Tree?

    public init(
      scheduleEnd: @escaping (@escaping () -> Void) -> Void, read: @escaping () -> Tree,
      commit: @escaping (Tree) -> Void
    ) {
      self.scheduleEnd = scheduleEnd
      self.read = read
      self.commit = commit
    }

    /// What closing one view commits, as `SessionSeam.closeCommit(terminating:
    /// otherLiveViews:)` answers. A terminating close does nothing else. Any other
    /// close opens a burst when none is open, and on `.keepSubtree` commits the
    /// burst's tree before returning.
    public func close(terminating: Bool, otherLiveViews: Int) -> CloseCommit {
      if terminating { return .skip }
      if !isOpen {
        isOpen = true
        tree = read()
        scheduleEnd { [weak self] in
          self?.isOpen = false
          self?.tree = nil
        }
      }
      let decision = SessionSeam.closeCommit(terminating: false, otherLiveViews: otherLiveViews)
      if decision == .keepSubtree, let tree {
        commit(tree)
      }
      return decision
    }
  }

  /// The windows a commit writes, or `nil` to commit nothing: with no live view
  /// the walk read only torn-down views, and with no window every core failed,
  /// and either would erase the saved session.
  public static func committedWindows<Window>(liveViews: Int, windows: [Window]) -> [Window]? {
    if liveViews == 0 || windows.isEmpty { return nil }
    return windows
  }

  /// One saved tab's place: its saved window and its position in that window.
  public struct TabSlot: Hashable {
    public let groupIndex: Int
    public let positionInGroup: Int

    public init(groupIndex: Int, positionInGroup: Int) {
      self.groupIndex = groupIndex
      self.positionInGroup = positionInGroup
    }
  }

  /// The saved tabs of one saved window that no live view took.
  public struct OrphanGroup: Equatable {
    public let groupIndex: Int
    public let positions: [Int]

    public init(groupIndex: Int, positions: [Int]) {
      self.groupIndex = groupIndex
      self.positions = positions
    }
  }

  /// The ID an orphan window, the saved tabs of one saved window that no live view took, is
  /// written with: the saved window's ID `saved` when none of its tabs opened, else a fresh one
  /// from `mint`, since the tab group of the tabs that opened holds the saved ID.
  public static func orphanWindowId(saved: String, anyMaterialized: Bool, mint: () -> String)
    -> String
  {
    anyMaterialized ? mint() : saved
  }

  /// Every saved slot without a live view, grouped by saved window, with groups and
  /// positions in ascending saved order. A window with no orphan yields no group.
  public static func orphanedSlots(savedTabCounts: [Int], materialized: Set<TabSlot>)
    -> [OrphanGroup]
  {
    savedTabCounts.enumerated().compactMap { groupIndex, count in
      let positions = (0..<count).filter {
        !materialized.contains(TabSlot(groupIndex: groupIndex, positionInGroup: $0))
      }
      return positions.isEmpty ? nil : OrphanGroup(groupIndex: groupIndex, positions: positions)
    }
  }

  /// One live tab: its id in the stacking order, and its core's tab ID, which names the tab the
  /// core posts.
  public struct LiveTab: Equatable {
    public let id: Int
    public let wolfTabId: String

    public init(id: Int, wolfTabId: String) {
      self.id = id
      self.wolfTabId = wolfTabId
    }
  }

  /// One live window: its ID, its normal frame, its tabs in tab-bar order, and the selected
  /// tab's id.
  public struct LiveWindow: Equatable {
    public let id: String
    public let frame: CGRect
    public let tabs: [LiveTab]
    public let selected: Int?

    public init(id: String, frame: CGRect, tabs: [LiveTab], selected: Int?) {
      self.id = id
      self.frame = frame
      self.tabs = tabs
      self.selected = selected
    }
  }

  /// The windows a commit writes, frontmost first, with minimized windows behind the rest.
  ///
  /// Each window carries its live window's ID. Each live window names every tab by its core's tab
  /// ID, and is dropped when it has none; the store leaves out a tab whose core has posted nothing
  /// (`app_state::join_windows`). Its `activeTab` is the selected tab's index, or the most recently
  /// focused tab's when none is selected. `orphans`, the saved windows no live view took, merge in
  /// after the live windows of their class, minimized or not, keeping their own order.
  public static func windowState(
    live: [LiveWindow], stacking: StackingOrder, orphans: [WindowStateCodec.Window]
  ) -> [WindowStateCodec.Window] {
    let ranked = stacking.order(live.map { $0.tabs.map(\.id) })
    let windows: [WindowStateCodec.Window] = ranked.compactMap { index in
      let window = live[index]
      guard !window.tabs.isEmpty else { return nil }
      let ids = window.tabs.map(\.id)
      let recency = stacking.recency(ids)
      let active = window.selected.flatMap { ids.firstIndex(of: $0) } ?? recency[0]
      return WindowStateCodec.Window(
        id: window.id, frame: window.frame, activeTab: active,
        minimized: stacking.isMinimized(ids), tabs: window.tabs.map { .core(id: $0.wolfTabId) },
        recency: recency)
    }
    return windows.filter { !$0.minimized } + orphans.filter { !$0.minimized }
      + windows.filter(\.minimized) + orphans.filter(\.minimized)
  }

  /// `orphans` without the saved tab `id`, which a later attach opened: a window left with no
  /// tab drops, and each other keeps its active tab, or takes the tab after it when that was the
  /// one removed, else its last.
  public static func orphans(_ orphans: [WindowStateCodec.Window], without id: String)
    -> [WindowStateCodec.Window]
  {
    orphans.compactMap { window in
      let index = window.tabs.firstIndex { tab in
        switch tab {
        case .saved(let saved): return saved.id == id
        case .loaded(let loaded): return loaded.id().toString() == id
        case .core: return false
        }
      }
      guard let index else { return window }
      var tabs = window.tabs
      tabs.remove(at: index)
      guard !tabs.isEmpty else { return nil }
      let active =
        index < window.activeTab ? window.activeTab - 1 : min(window.activeTab, tabs.count - 1)
      let recency = window.recency.filter { $0 != index }.map { $0 > index ? $0 - 1 : $0 }
      return WindowStateCodec.Window(
        id: window.id, frame: window.frame, activeTab: active, minimized: window.minimized,
        tabs: tabs, recency: recency)
    }
  }
}
