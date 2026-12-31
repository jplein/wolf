// The pane layout core's pane model publishes, decoded from the columns it crosses the bridge in.

import Foundation

/// A pane identifier. A plain `UInt64` alias (not a newtype) so the layout's
/// `leaves()` / `paneRects()` results compare directly against literal ids.
public typealias PaneId = UInt64

/// The fraction a divider reports for a pair whose weights sum to zero.
private let defaultRatio: Double = 0.5

/// The axis along which an internal node splits its bounds, mirroring `wolf-ffi`'s
/// `mod orientation`. A `.horizontal` split stacks its panes top/bottom (dividing HEIGHT); a
/// `.vertical` split places them side by side (dividing WIDTH).
public enum Orientation: UInt8, BridgeDiscriminant {
  /// Panes stacked top/bottom; the divider runs horizontally and splits HEIGHT.
  case horizontal = 0
  /// Panes side by side; the divider runs vertically and splits WIDTH.
  case vertical = 1

  public static let bridgeTable = "orientation"

  /// Decodes an FFI orientation discriminant; an unknown value is reported and is `nil`, so
  /// the split is skipped or the published tree decodes to `nil`.
  public init?(ffi: UInt8) {
    guard let orientation = Self.decoding(ffi) else { return nil }
    self = orientation
  }
}

/// A direction for a focus move (`<C-w>h/j/k/l` and the arrow variants), mirroring
/// `wolf-ffi`'s `mod focus_dir`.
public enum FocusDir: UInt8, BridgeDiscriminant {
  /// Move focus to the pane on the left.
  case left = 0
  /// Move focus to the pane on the right.
  case right = 1
  /// Move focus to the pane above.
  case up = 2
  /// Move focus to the pane below.
  case down = 3

  public static let bridgeTable = "focus_dir"

  /// Decodes an FFI focus-direction discriminant; an unknown value is reported and is `nil`,
  /// so the focus move is skipped.
  public init?(ffi: UInt8) {
    guard let dir = Self.decoding(ffi) else { return nil }
    self = dir
  }
}

/// An axis-aligned pixel rectangle within a pane-area's bounds.
public struct Rect: Equatable {
  /// Left edge, in device pixels.
  public let x: Double
  /// Top edge, in device pixels.
  public let y: Double
  /// Width, in device pixels.
  public let w: Double
  /// Height, in device pixels.
  public let h: Double

  /// Creates a rectangle from its components.
  public init(x: Double, y: Double, w: Double, h: Double) {
    self.x = x
    self.y = y
    self.w = w
    self.h = h
  }
}

/// The tree of editor panes core's pane model publishes, and its pixel geometry. The widget
/// layer (`PaneContainerView`) paints each pane into the rect `paneRects()` gives it in a single
/// flat view.
public indirect enum PaneLayout: Equatable {
  /// A single pane.
  case leaf(PaneId)
  /// An n-ary split of child layouts along `orientation`, with parallel per-child
  /// `weights` (summing to 1).
  case split(orientation: Orientation, children: [PaneLayout], weights: [Double])

  /// One interior divider between two adjacent children of a split node, produced
  /// by `dividers(width:height:)` for the widget layer to hit-test and drag.
  ///
  /// `path` is the child-index path root → owning split; `boundary` is the index
  /// `i` between child `i` and child `i + 1`. `lineRect` is a ZERO-thickness
  /// segment (a `.vertical` divider has `w == 0` and spans the split's height at
  /// the boundary x; a `.horizontal` divider has `h == 0` and spans the split's
  /// width at the boundary y) — the hit tolerance supplies the clickable width.
  /// `pairStart` / `pairSpan` are the pixel extent of ONLY the two adjacent
  /// children the divider governs (the same pair a drag reweights);
  /// `fraction == weights[boundary] / (weights[boundary] + weights[boundary + 1])`.
  /// `before` / `after` are the first-DFS leaf of each of those two children (the
  /// two leaf ids themselves when both children are leaves).
  public struct Divider: Equatable {
    /// The owning split's orientation (`.vertical` → a vertical divider line).
    public let orientation: Orientation
    /// The child-index path from the root to the owning split.
    public let path: [Int]
    /// The boundary index `i` (between child `i` and child `i + 1`).
    public let boundary: Int
    /// The zero-thickness divider line rect (see the type doc).
    public let lineRect: Rect
    /// The pixel start (x for `.vertical`, y for `.horizontal`) of the governed pair.
    public let pairStart: Double
    /// The pixel span of the governed pair (both children combined).
    public let pairSpan: Double
    /// The first-DFS leaf id of child `boundary`.
    public let before: PaneId
    /// The first-DFS leaf id of child `boundary + 1`.
    public let after: PaneId
    /// `weights[boundary] / (weights[boundary] + weights[boundary + 1])`.
    public let fraction: Double

    /// Creates a divider from its components (the widget layer + tests build these).
    public init(
      orientation: Orientation, path: [Int], boundary: Int, lineRect: Rect,
      pairStart: Double, pairSpan: Double, before: PaneId, after: PaneId, fraction: Double
    ) {
      self.orientation = orientation
      self.path = path
      self.boundary = boundary
      self.lineRect = lineRect
      self.pairStart = pairStart
      self.pairSpan = pairSpan
      self.before = before
      self.after = after
      self.fraction = fraction
    }
  }

  /// Returns every leaf pane id in a deterministic DFS order (child0 before
  /// child1, i.e. left-to-right / top-to-bottom).
  public func leaves() -> [PaneId] {
    var out: [PaneId] = []
    collectLeaves(self, &out)
    return out
  }

  /// Returns each leaf's pixel rectangle within bounds `(0, 0, width, height)`, in
  /// the same DFS order as `leaves()`. The rects tile the bounds exactly (no
  /// overlap; union equals the full area).
  public func paneRects(width: Double, height: Double) -> [(PaneId, Rect)] {
    var out: [(PaneId, Rect)] = []
    collectRects(self, Rect(x: 0, y: 0, w: width, h: height), &out)
    return out
  }

  /// Returns one `Divider` per interior boundary within bounds
  /// `(0, 0, width, height)`, mirroring `paneRects()`'s recursion so each divider's
  /// `lineRect` / `pairStart` / `pairSpan` are in the same pixel space.
  public func dividers(width: Double, height: Double) -> [Divider] {
    var out: [Divider] = []
    collectDividers(self, Rect(x: 0, y: 0, w: width, h: height), [], &out)
    return out
  }

  /// Decodes the tree from the pre-order columns `FfiPaneLayout` crosses the bridge in, a split
  /// before its children: per node its pane id (`0` for a split), `orientation` discriminant,
  /// child count (`0` for a leaf) and weight in its parent split.
  ///
  /// Fails closed, answering `nil`, for no node, columns of unequal length, a leaf whose pane is
  /// `0`, a split with fewer than two children or children past the end, an unknown
  /// orientation, and a node left over after the root.
  public static func decode(
    panes: [UInt64], orientations: [UInt8], children: [UInt32], weights: [Double]
  ) -> PaneLayout? {
    let count = panes.count
    guard count > 0, orientations.count == count, children.count == count,
      weights.count == count
    else { return nil }
    var next = 0
    // Decodes the node at `next` and its subtree, answering it with its weight.
    func node() -> (PaneLayout, Double)? {
      guard next < count else { return nil }
      let at = next
      next += 1
      let childCount = Int(children[at])
      if childCount == 0 {
        guard panes[at] != 0 else { return nil }
        return (.leaf(panes[at]), weights[at])
      }
      guard childCount >= 2, let orientation = Orientation(ffi: orientations[at]) else {
        return nil
      }
      var kids: [PaneLayout] = []
      var kidWeights: [Double] = []
      for _ in 0..<childCount {
        guard let (kid, weight) = node() else { return nil }
        kids.append(kid)
        kidWeights.append(weight)
      }
      return (.split(orientation: orientation, children: kids, weights: kidWeights), weights[at])
    }
    guard let (root, _) = node(), next == count else { return nil }
    return root
  }
}

/// One pane's binding: the Neovim window it follows, the grid it paints (`nil` until a flush
/// reports it) and the terminal session its window shows, for a terminal pane.
public struct PaneBinding: Equatable {
  /// The Neovim window.
  public let win: Int64
  /// The window's grid, `nil` until a flush reports it.
  public let boundGrid: UInt64?
  /// The terminal session the window shows, `nil` for an editor pane.
  public let terminal: UInt64?

  /// Decodes the bound panes' parallel columns, `0` meaning no grid or no session. Columns of
  /// unequal length decode to no binding.
  public static func decode(
    ids: [UInt64], wins: [Int64], grids: [UInt64], terminals: [UInt64]
  ) -> [PaneId: PaneBinding] {
    guard wins.count == ids.count, grids.count == ids.count, terminals.count == ids.count else {
      return [:]
    }
    var out: [PaneId: PaneBinding] = [:]
    for i in ids.indices {
      out[ids[i]] = PaneBinding(
        win: wins[i], boundGrid: grids[i] == 0 ? nil : grids[i],
        terminal: terminals[i] == 0 ? nil : terminals[i])
    }
    return out
  }
}

/// Where the restore of a saved tab stands, mirroring `wolf-ffi`'s `mod restore_phase`.
public enum RestorePhase: UInt8, BridgeDiscriminant {
  /// No restore was asked for.
  case none = 0
  /// The saved tab waits for the first pane, or for its rebuild.
  case waiting = 1
  /// The tree is rebuilt, and the reopened drawer has yet to bind.
  case awaitingDrawer = 2
  /// The restored zoom waits for Neovim to reach its pane.
  case awaitingZoom = 3
  /// The restore is done.
  case restored = 4
  /// The restore could not run; the panes are as they were.
  case failed = 5

  public static let bridgeTable = "restore_phase"

  /// Decodes `FfiPaneLayout.restore()`; an unknown value is reported and is `.failed`, which
  /// keeps the saved tab persisting.
  public init(ffi: UInt8) {
    self = Self.decoding(ffi) ?? .failed
  }
}

/// A theme a preview pane may take, as core's published layout lists it.
public struct PreviewThemeChoice: Equatable {
  /// Its name, which `PublishedLayout.paneThemes` holds and `pane_set_theme` takes.
  public let name: String
  /// Its display name, which a picker shows.
  public let title: String

  /// Creates a choice from its components.
  public init(name: String, title: String) {
    self.name = name
    self.title = title
  }
}

/// The pane layout core's pane model published, as the view reads it.
public struct PublishedLayout: Equatable {
  /// `0` before anything is published, then one more per published change.
  public let version: UInt64
  /// The tree of editor panes; `nil` until the first pane binds.
  public let root: PaneLayout?
  /// The drawer's pane, outside the tree, while it is open.
  public let drawer: PaneId?
  /// The drawer's share of the pane area's height, read only while a drawer is bound.
  public let drawerShare: Double
  /// Every bound pane's binding.
  public let bindings: [PaneId: PaneBinding]
  /// Each bound pane's preview theme by name, for a pane that has previewed.
  public let paneThemes: [PaneId: String]
  /// The bound panes that are edit panes that edit in place.
  public let inPlace: Set<PaneId>
  /// Every theme a preview pane may take, Traditional first.
  public let themes: [PreviewThemeChoice]
  /// The pane keys go to.
  public let active: PaneId?
  /// The zoomed pane, shown alone over the pane area.
  public let zoomed: PaneId?
  /// Where the restore of a saved tab stands.
  public let restore: RestorePhase
  /// The default theme by name, as core last read or set it, which the toolbar shows for an
  /// active pane with no theme; `nil` until core has read it.
  public let defaultTheme: String?

  /// The layout before core publishes one: version `0` and no pane.
  public static let empty = PublishedLayout(
    version: 0, root: nil, drawer: nil, drawerShare: 0, bindings: [:], paneThemes: [:],
    inPlace: [], themes: [], active: nil, zoomed: nil, restore: .none, defaultTheme: nil)

  /// Creates a layout from its components.
  public init(
    version: UInt64, root: PaneLayout?, drawer: PaneId?, drawerShare: Double,
    bindings: [PaneId: PaneBinding], paneThemes: [PaneId: String], inPlace: Set<PaneId>,
    themes: [PreviewThemeChoice], active: PaneId?, zoomed: PaneId?, restore: RestorePhase,
    defaultTheme: String?
  ) {
    self.version = version
    self.root = root
    self.drawer = drawer
    self.drawerShare = drawerShare
    self.bindings = bindings
    self.paneThemes = paneThemes
    self.inPlace = inPlace
    self.themes = themes
    self.active = active
    self.zoomed = zoomed
    self.restore = restore
    self.defaultTheme = defaultTheme
  }

  /// Reads `layout`'s accessors once each and decodes them, `0` ids meaning none.
  public init(ffi layout: FfiPaneLayout) {
    let id: (UInt64) -> PaneId? = { $0 == 0 ? nil : $0 }
    self.init(
      version: layout.version(),
      root: PaneLayout.decode(
        panes: Array(layout.node_panes()), orientations: Array(layout.node_orientations()),
        children: Array(layout.node_children()), weights: Array(layout.node_weights())),
      drawer: id(layout.drawer()),
      drawerShare: layout.drawer_share(),
      bindings: PaneBinding.decode(
        ids: Array(layout.pane_ids()), wins: Array(layout.pane_wins()),
        grids: Array(layout.pane_grids()), terminals: Array(layout.pane_terminals())),
      paneThemes: PublishedLayout.decodeThemes(
        ids: Array(layout.pane_ids()), themes: layout.pane_themes().map { $0.as_str().toString() }),
      inPlace: PublishedLayout.decodeInPlace(
        ids: Array(layout.pane_ids()), inPlace: Array(layout.pane_in_place())),
      themes: PublishedLayout.decodeThemeChoices(
        names: layout.theme_names().map { $0.as_str().toString() },
        titles: layout.theme_titles().map { $0.as_str().toString() }),
      active: id(layout.active()),
      zoomed: id(layout.zoomed()),
      restore: RestorePhase(ffi: layout.restore()),
      defaultTheme: PublishedLayout.decodeDefaultTheme(layout.default_theme().toString()))
  }

  /// The tree's leaves, depth-first; empty with no tree.
  public var leaves: [PaneId] { root?.leaves() ?? [] }

  /// Decodes the default theme's name, the empty name meaning none.
  public static func decodeDefaultTheme(_ name: String) -> String? {
    name.isEmpty ? nil : name
  }

  /// Decodes the bound panes' theme column, parallel to `ids`, leaving out a pane with no
  /// theme, whose name is empty. Columns of unequal length decode to no theme.
  public static func decodeThemes(ids: [UInt64], themes: [String]) -> [PaneId: String] {
    guard themes.count == ids.count else { return [:] }
    var out: [PaneId: String] = [:]
    for i in ids.indices where !themes[i].isEmpty {
      out[ids[i]] = themes[i]
    }
    return out
  }

  /// Decodes the bound panes' in-place column, parallel to `ids`, into the panes it holds true
  /// for. Columns of unequal length decode to none.
  public static func decodeInPlace(ids: [UInt64], inPlace: [Bool]) -> Set<PaneId> {
    guard inPlace.count == ids.count else { return [] }
    return Set(ids.indices.filter { inPlace[$0] }.map { ids[$0] })
  }

  /// Decodes the themes a pane may take from the layout's name and display-name columns, in
  /// order. Columns of unequal length decode to none.
  public static func decodeThemeChoices(names: [String], titles: [String]) -> [PreviewThemeChoice] {
    guard names.count == titles.count else { return [] }
    return zip(names, titles).map { PreviewThemeChoice(name: $0, title: $1) }
  }
}

// MARK: - Geometry helpers

/// Appends every leaf id under `layout` to `out` in DFS (child-order) order.
private func collectLeaves(_ layout: PaneLayout, _ out: inout [PaneId]) {
  switch layout {
  case .leaf(let id):
    out.append(id)
  case .split(_, let children, _):
    for child in children {
      collectLeaves(child, &out)
    }
  }
}

/// The rect of each child of a split occupying `rect`, by cumulative normalized weight
/// fractions (`.vertical` divides WIDTH; `.horizontal` divides HEIGHT).
private func childRects(_ orientation: Orientation, _ weights: [Double], _ rect: Rect) -> [Rect] {
  let total = weights.reduce(0, +)
  var out: [Rect] = []
  var offset = 0.0
  for w in weights {
    let frac = total > 0 ? w / total : 0
    switch orientation {
    case .vertical:
      let cw = rect.w * frac
      out.append(Rect(x: rect.x + offset, y: rect.y, w: cw, h: rect.h))
      offset += cw
    case .horizontal:
      let ch = rect.h * frac
      out.append(Rect(x: rect.x, y: rect.y + offset, w: rect.w, h: ch))
      offset += ch
    }
  }
  return out
}

/// Appends each leaf's `(id, rect)` under `layout` (occupying `rect`) to `out`, in DFS order.
private func collectRects(_ layout: PaneLayout, _ rect: Rect, _ out: inout [(PaneId, Rect)]) {
  switch layout {
  case .leaf(let id):
    out.append((id, rect))
  case .split(let orientation, let children, let weights):
    for (child, childRect) in zip(children, childRects(orientation, weights, rect)) {
      collectRects(child, childRect, &out)
    }
  }
}

/// The first leaf id encountered under `layout` in DFS (child-order) order.
private func firstLeafOf(_ layout: PaneLayout) -> PaneId {
  switch layout {
  case .leaf(let id):
    return id
  case .split(_, let children, _):
    return children.first.map(firstLeafOf) ?? 0
  }
}

/// Appends one `Divider` per interior boundary under `layout` (occupying `rect` at
/// child-index `path`) to `out`, then recurses, mirroring `collectRects`.
private func collectDividers(
  _ layout: PaneLayout, _ rect: Rect, _ path: [Int], _ out: inout [PaneLayout.Divider]
) {
  guard case .split(let orientation, let children, let weights) = layout else {
    return
  }
  let rects = childRects(orientation, weights, rect)
  guard rects.count == children.count else { return }

  // One divider per interior boundary i (between child i and child i + 1).
  if children.count >= 2 {
    for i in 0..<(children.count - 1) {
      let a = rects[i]
      let b = rects[i + 1]
      let pairSum = weights[i] + weights[i + 1]
      let fraction = pairSum > 0 ? weights[i] / pairSum : defaultRatio
      let lineRect: Rect
      let pairStart: Double
      let pairSpan: Double
      switch orientation {
      case .vertical:
        lineRect = Rect(x: a.x + a.w, y: rect.y, w: 0, h: rect.h)
        pairStart = a.x
        pairSpan = a.w + b.w
      case .horizontal:
        lineRect = Rect(x: rect.x, y: a.y + a.h, w: rect.w, h: 0)
        pairStart = a.y
        pairSpan = a.h + b.h
      }
      out.append(
        PaneLayout.Divider(
          orientation: orientation, path: path, boundary: i, lineRect: lineRect,
          pairStart: pairStart, pairSpan: pairSpan,
          before: firstLeafOf(children[i]), after: firstLeafOf(children[i + 1]),
          fraction: fraction))
    }
  }

  for (idx, child) in children.enumerated() {
    collectDividers(child, rects[idx], path + [idx], &out)
  }
}
