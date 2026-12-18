// See crates/wolf-macos/Tests/WolfKeyMapTests/README.md

import Foundation
import XCTest

@testable import WolfKeyMap

final class PaneLayoutCodecTests: XCTestCase {

  /// Counts every node (leaves + splits) in a `SavedPaneNode` tree.
  private func nodeCount(_ node: SavedPaneNode) -> Int {
    switch node {
    case .leaf:
      return 1
    case .split(_, _, let children):
      return 1 + children.reduce(0) { $0 + nodeCount($1) }
    }
  }

  // MARK: - Sample saved trees (topology + weights)

  private func twoChild() -> SavedPaneNode {
    .split(
      orientation: .vertical, weights: [0.5, 0.5],
      children: [.leaf(path: "/a.md", preview: false), .leaf(path: "/b.md", preview: false)])
  }

  private func nary() -> SavedPaneNode {
    .split(
      orientation: .horizontal, weights: [0.5, 0.25, 0.25],
      children: [
        .leaf(path: "/a.md", preview: false),
        .leaf(path: "/b.md", preview: false),
        .leaf(path: "/c.md", preview: false),
      ])
  }

  private func perpendicular() -> SavedPaneNode {
    .split(
      orientation: .vertical, weights: [0.6, 0.4],
      children: [
        .leaf(path: "/a.md", preview: false),
        .split(
          orientation: .horizontal, weights: [0.5, 0.5],
          children: [.leaf(path: "/b.md", preview: false), .leaf(path: "/c.md", preview: false)]),
      ])
  }

  /// A split whose FIRST child is a PREVIEW leaf (path = its source markdown file)
  /// and whose second child is a normal editor leaf.
  private func withPreview() -> SavedPaneNode {
    .split(
      orientation: .vertical, weights: [0.5, 0.5],
      children: [.leaf(path: "/src.md", preview: true), .leaf(path: "/b.md", preview: false)])
  }

  // MARK: - isEmptyLeaf: only a lone empty NON-preview leaf is "empty"

  func testIsEmptyLeafTrueForEmptyNonPreviewLeaf() {
    XCTAssertTrue(
      SavedPaneNode.leaf(path: "", preview: false).isEmptyLeaf,
      "an empty-path, non-preview leaf is the empty-state leaf")
  }

  func testIsEmptyLeafFalseForNamedLeaf() {
    XCTAssertFalse(
      SavedPaneNode.leaf(path: "/a.md", preview: false).isEmptyLeaf,
      "a leaf with a real path is NOT empty (its file must persist)")
  }

  func testIsEmptyLeafFalseForEmptyPreviewLeaf() {
    XCTAssertFalse(
      SavedPaneNode.leaf(path: "", preview: true).isEmptyLeaf,
      "an empty-path PREVIEW leaf is NOT empty (preview-ness must persist)")
  }

  func testIsEmptyLeafFalseForEmptyTerminalLeaf() {
    XCTAssertFalse(
      SavedPaneNode.leaf(path: "", preview: false, terminal: true).isEmptyLeaf,
      "a lone terminal leaf with no known cwd is NOT empty (the terminal pane must persist); "
        + "true means isEmptyLeaf ignores `terminal`")
  }

  func testIsEmptyLeafFalseForSplit() {
    XCTAssertFalse(
      twoChild().isEmptyLeaf,
      "a split is never the empty-state leaf")
  }

  // MARK: - postOrderTokens <-> decodeTokens round-trips

  func testTokenRoundTripLeaf() {
    let node: SavedPaneNode = .leaf(path: "/x.md", preview: false)
    let tokens = PaneLayoutCodec.postOrderTokens(node)
    XCTAssertEqual(tokens.count, nodeCount(node), "one token for a single leaf")
    XCTAssertEqual(PaneLayoutCodec.decodeTokens(tokens), node, "leaf round-trips")
  }

  func testTokenRoundTripTwoChild() {
    let node = twoChild()
    let tokens = PaneLayoutCodec.postOrderTokens(node)
    XCTAssertEqual(tokens.count, nodeCount(node), "2 leaves + 1 split = 3 tokens")
    XCTAssertEqual(PaneLayoutCodec.decodeTokens(tokens), node, "2-child split round-trips")
  }

  func testTokenRoundTripNary() {
    let node = nary()
    let tokens = PaneLayoutCodec.postOrderTokens(node)
    XCTAssertEqual(tokens.count, nodeCount(node), "3 leaves + 1 split = 4 tokens")
    XCTAssertEqual(PaneLayoutCodec.decodeTokens(tokens), node, "n-ary split round-trips")
  }

  func testTokenRoundTripPerpendicularNested() {
    let node = perpendicular()
    let tokens = PaneLayoutCodec.postOrderTokens(node)
    XCTAssertEqual(tokens.count, nodeCount(node), "outer + inner splits + 3 leaves = 5 tokens")
    XCTAssertEqual(
      PaneLayoutCodec.decodeTokens(tokens), node,
      "a perpendicular nested tree round-trips (topology + weights)")
  }

  func testTokenRoundTripPreservesPreviewFlag() {
    // A preview leaf's `preview: true` must survive the post-order token round-trip
    // (the FFI push-builder replays these tokens, so the marker rides through).
    let node = withPreview()
    let tokens = PaneLayoutCodec.postOrderTokens(node)
    XCTAssertEqual(tokens.count, nodeCount(node), "2 leaves + 1 split = 3 tokens")
    XCTAssertEqual(
      PaneLayoutCodec.decodeTokens(tokens), node,
      "the preview leaf's preview: true survives the token round-trip")
  }

  func testTokenRoundTripKeepsATerminalLeaf() {
    let node: SavedPaneNode = .split(
      orientation: .vertical, weights: [0.5, 0.5],
      children: [
        .leaf(path: "/a.md", preview: false),
        .leaf(path: "/notes/sub", preview: false, terminal: true),
      ])
    let tokens = PaneLayoutCodec.postOrderTokens(node)
    XCTAssertEqual(tokens.count, nodeCount(node), "one token per node")
    XCTAssertEqual(
      PaneLayoutCodec.decodeTokens(tokens), node,
      "a terminal leaf must round-trip through the tokens with terminal: true; false means the "
        + "token drops the flag, so the pane restores as an editor of its directory")
  }

  // MARK: - The zoomed leaf (P2, P3)

  /// P2: `zoomedLeafIndex` is the depth-first index of the first marked leaf, the saved zoom
  /// the window state carries.
  func testZoomedLeafIndexIsTheDepthFirstIndex() {
    func node(_ marked: Set<String>) -> SavedPaneNode {
      func leaf(_ path: String) -> SavedPaneNode {
        .leaf(path: path, preview: false, zoomed: marked.contains(path))
      }
      let inner: SavedPaneNode = .split(
        orientation: .horizontal, weights: [0.5, 0.5], children: [leaf("/b.md"), leaf("/c.md")])
      return .split(
        orientation: .vertical, weights: [0.5, 0.5], children: [leaf("/a.md"), inner])
    }
    XCTAssertEqual(
      node(["/b.md"]).zoomedLeafIndex, 1,
      "b, the first leaf of the nested split, is depth-first leaf 1; 0 means the index counts"
        + " within its split, nil that the mark is not found")
    XCTAssertEqual(
      node(["/c.md"]).zoomedLeafIndex, 2,
      "c is depth-first leaf 2; 1 means the index is the top-level child's")
    XCTAssertEqual(
      node(["/b.md", "/c.md"]).zoomedLeafIndex, 1,
      "with two marks, from a hand edit, the first in depth-first order wins, as init.lua's")
    XCTAssertNil(node([]).zoomedLeafIndex, "an unmarked layout has no zoomed leaf")
  }

  /// P3: the zoom mark survives the post-order tokens the FFI push-builder replays.
  func testTheZoomedFlagRoundTripsThroughTokens() {
    let node: SavedPaneNode = .split(
      orientation: .vertical, weights: [0.5, 0.5],
      children: [
        .leaf(path: "/a.md", preview: false),
        .leaf(path: "/notes/sub", preview: false, terminal: true, zoomed: true),
      ])
    let tokens = PaneLayoutCodec.postOrderTokens(node)
    XCTAssertEqual(
      tokens[1],
      .leaf(path: "/notes/sub", preview: false, terminal: true, zoomed: true, weight: 0.5),
      "the zoomed leaf's token must carry zoomed: true; false loses the zoom on its way to the"
        + " FFI push-builder")
    XCTAssertEqual(
      PaneLayoutCodec.decodeTokens(tokens), node,
      "a zoomed leaf must round-trip through the tokens with its mark")
  }

  /// K3: an edit leaf's in-place mode survives the post-order tokens the FFI push-builder
  /// replays.
  func testTheInPlaceFlagRoundTripsThroughTokens() {
    let node: SavedPaneNode = .split(
      orientation: .vertical, weights: [0.5, 0.5],
      children: [
        .leaf(path: "/a.md", preview: false, inPlace: true),
        .leaf(path: "/b.md", preview: false),
      ])
    let tokens = PaneLayoutCodec.postOrderTokens(node)
    XCTAssertEqual(
      tokens[0],
      .leaf(path: "/a.md", preview: false, inPlace: true, weight: 0.5),
      "the in-place leaf's token must carry inPlace: true; false loses the mode on its way to"
        + " the FFI push-builder")
    XCTAssertEqual(
      PaneLayoutCodec.decodeTokens(tokens), node,
      "an in-place leaf must round-trip through the tokens with its mode, and the plain leaf"
        + " without one")
  }

  // MARK: - Per-leaf views (S5)

  /// S5: each leaf's view survives the post-order tokens the FFI push-builder replays.
  func testViewsRideTheTokenRoundTrip() {
    let edited = SavedPaneView(cursor: .init(line: 12, col: 4), topLine: 7)
    let scrolled = SavedPaneView(scroll: 0.25)
    let node: SavedPaneNode = .split(
      orientation: .vertical, weights: [0.5, 0.5],
      children: [
        .leaf(path: "/notes/a.md", preview: false, view: edited),
        .split(
          orientation: .horizontal, weights: [0.5, 0.5],
          children: [
            .leaf(path: "/notes/a.md", preview: true, view: scrolled),
            .leaf(path: "/notes/c.md", preview: false),
          ]),
      ])
    XCTAssertEqual(
      node.leafViews, [edited, scrolled, SavedPaneView()],
      "premise: the tree must carry each leaf's view, and leaf 2, which has none, an empty one")
    XCTAssertTrue(
      SavedPaneNode.leaf(path: "", preview: false, view: edited).isEmptyLeaf,
      "a lone unnamed edit leaf is empty whatever its view, so a cursor on the startup buffer"
        + " does not make an empty tab persist a layout")

    XCTAssertEqual(
      PaneLayoutCodec.decodeTokens(PaneLayoutCodec.postOrderTokens(node)), node,
      "every leaf must round-trip through the tokens with its view; an empty view on leaf 0 or"
        + " 1 means a token's view is dropped on emit or on decode")
  }
}
