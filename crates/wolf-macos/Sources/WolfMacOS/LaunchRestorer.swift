// The launch restore of the saved window state: its tabs' views, then its OS windows.

import AppKit
import Foundation
import WolfKeyMap

/// Restores the saved window state at launch
/// (`specs/application-state.md#5-restoring-at-launch`), for the coordinator, which hands it how
/// a planned tab gets its view and the tab-group IDs. Main-thread-only, and used once.
struct LaunchRestorer {
  /// A planned tab's view, its core started and its controller built and kept by the
  /// coordinator, or `nil` when its core did not start, which leaves the tab an orphan.
  let makeTab: (RestoreSeam.PlannedTab, WindowStateCodec.LoadedTab) -> WolfWindowController?

  /// Each window's ID, which the assembly seeds for every restored window.
  let tabGroupIds: TabGroupIds

  /// The views of one saved window, by the saved window's index: each with its position in it.
  typealias ByGroup = [Int: [(pos: Int, controller: WolfWindowController)]]

  /// PHASE A — gets a view for every planned tab through `makeTab` WITHOUT anchoring or
  /// tab-grouping them yet. Returns a map from the ORIGINAL saved window index to the window's
  /// `(positionInGroup, controller)` members, so Phase B can drop each view back into the right
  /// OS window/tab-group. A tab whose core fails to start is skipped and stays an orphan.
  func materializeTabs(
    _ plan: [RestoreSeam.PlannedTab], windows: [WindowStateCodec.LoadedWindow]
  ) -> ByGroup {
    var byGroup: ByGroup = [:]
    for tab in plan {
      guard
        let loadedTab = windows[safe: tab.groupIndex]?.tabs[safe: tab.positionInGroup],
        let controller = makeTab(tab, loadedTab)
      else { continue }
      byGroup[tab.groupIndex, default: []].append((tab.positionInGroup, controller))
    }
    return byGroup
  }

  /// The saved tabs no view took in `byGroup`, each saved window's in saved order
  /// under that window's frame, active tab and minimized flag (`SessionSeam.orphanedSlots`). Each
  /// is the bridge tab launch read (`WindowStateCodec.Tab.loaded`), so a commit writes it back
  /// whole (`specs/application-state.md#5-restoring-at-launch`).
  static func unmaterializedWindows(
    _ byGroup: ByGroup, windows: [WindowStateCodec.LoadedWindow]
  ) -> [WindowStateCodec.Window] {
    var materialized = Set<SessionSeam.TabSlot>()
    for (groupIndex, members) in byGroup {
      for member in members {
        materialized.insert(
          SessionSeam.TabSlot(groupIndex: groupIndex, positionInGroup: member.pos))
      }
    }
    let orphans = SessionSeam.orphanedSlots(
      savedTabCounts: windows.map { $0.tabs.count }, materialized: materialized)
    return orphans.map { orphan in
      let window = windows[orphan.groupIndex]
      return WindowStateCodec.Window(
        id: SessionSeam.orphanWindowId(
          saved: window.id, anyMaterialized: byGroup[orphan.groupIndex] != nil,
          mint: TabGroupIds.mint),
        frame: window.frame ?? .zero,
        activeTab: orphan.positions.firstIndex(of: window.activeTab) ?? 0,
        minimized: window.minimized, tabs: orphan.positions.map { .loaded(window.tabs[$0].tab) },
        recency: [])
    }
  }

  /// One assembled window: its members in tab order, the selected one's index, and
  /// whether it restores minimized.
  private struct AssembledWindow {
    let members: [WolfWindowController]
    let selected: Int
    let minimized: Bool
  }

  /// PHASE B — assembles the OS windows/tab-groups: for each saved window in
  /// stacking order, anchors the first surviving view at the saved frame when one
  /// intersects a screen, `addTabbedWindow`s the rest and selects the saved active
  /// tab. It then orders the windows so the first is frontmost and key, minimizes
  /// the minimized ones, and returns the stacking-order seed. A window with no
  /// surviving view is dropped.
  func assembleWindows(
    _ byGroup: ByGroup, windows: [WindowStateCodec.LoadedWindow]
  ) -> [StackingOrder.SeedWindow] {
    var assembled: [AssembledWindow] = []
    for groupIndex in byGroup.keys.sorted() {
      guard let saved = windows[safe: groupIndex] else { continue }
      let members = byGroup[groupIndex]!.sorted { $0.pos < $1.pos }
      guard let anchor = members.first?.controller, let anchorWindow = anchor.nsWindow
      else { continue }

      if let frame = saved.frame,
        let anchorFrame = StateSeam.restoredWindowFrame(
          x: frame.origin.x, y: frame.origin.y, width: frame.size.width,
          height: frame.size.height, screenVisibleFrames: NSScreen.screens.map(\.visibleFrame))
      {
        anchorWindow.setFrame(anchorFrame, display: false)
      }

      for member in members.dropFirst() {
        if let newWindow = member.controller.nsWindow {
          anchorWindow.addTabbedWindow(newWindow, ordered: .above)
        }
      }
      tabGroupIds.seed(saved.id, for: anchorWindow)
      let positions = members.map(\.pos)
      let selected = RestoreSeam.selectedPosition(active: saved.activeTab, materialized: positions)
        .flatMap { positions.firstIndex(of: $0) }
      assembled.append(
        AssembledWindow(
          members: members.map(\.controller), selected: selected ?? 0,
          minimized: saved.minimized))
    }

    // Back to front, each window's selected tab in front of its group, so the first ends
    // frontmost; then the minimized windows leave, and the first other one takes key.
    for window in assembled.reversed() {
      guard let selected = window.members[window.selected].nsWindow else { continue }
      selected.tabGroup?.selectedWindow = selected
      selected.orderFront(nil)
    }
    for window in assembled where window.minimized {
      window.members[window.selected].nsWindow?.miniaturize(nil)
    }
    if let front = assembled.first(where: { !$0.minimized }) {
      front.members[front.selected].nsWindow?.makeKeyAndOrderFront(nil)
    }
    return assembled.map {
      StackingOrder.SeedWindow(
        tabs: $0.members.map(\.tabId), activeTab: $0.selected, minimized: $0.minimized)
    }
  }
}
