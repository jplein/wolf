// Draws the characters Wolf draws from code rather than from the font, for `GlyphPainter`.

import CoreGraphics
import WolfKeyMap

/// Draws a character `wolf_core::cell_shapes` defines from its shapes, filling its whole cell,
/// for the characters drawn from code (`specs/architecture.md#cells-drawn-from-code`).
///
/// Core computes the shapes in device pixels, once per scalar and device-pixel cell size: this
/// caches each answer, "the font draws it" included, so a frame crosses the bridge only for a
/// character or size it has not met. Rect edges, polygon vertices on the cell's border and the
/// cell's clip are moved to device pixel edges, and rects fill without antialiasing, so that one
/// row's bottom edge is exactly the next row's top edge. Main thread only, like `FrameMetrics`.
enum CellShapePainter {
  /// One character's shapes in device pixels from the cell's top-left corner, in the column
  /// layout `wolf_ffi_cell_shapes` documents.
  private struct Shapes {
    /// Whether core draws the character; every column is empty when it does not.
    let drawn: Bool
    let rects: [Double]
    let lines: [Double]
    let arcs: [Double]
    let polygonPoints: [Double]
    let polygonEnds: [UInt32]
    let shades: [Double]
  }

  /// A character and the device-pixel cell it was computed for.
  private struct Key: Hashable {
    let scalar: UInt32
    let width: Double
    let height: Double
    let underline: Double
  }

  /// The lowest scalar core draws; nothing below it reaches the cache.
  private static let firstShaped = wolf_ffi_cell_shapes_first()

  /// Every answer so far. Main thread only; never locked.
  private static var cache: [Key: Shapes] = [:]

  /// Draws `text` from its shapes in `fg` into the cell at `(x, y)` of a flipped context and
  /// returns true, or returns false without drawing when the font draws it.
  static func draw(
    _ ctx: CGContext, text: String, x: CGFloat, y: CGFloat, fg: CGColor, metrics: CellMetrics
  ) -> Bool {
    let scalars = text.unicodeScalars
    guard scalars.count == 1, let scalar = scalars.first, scalar.value >= firstShaped else {
      return false
    }
    let unit = abs(ctx.convertToDeviceSpace(CGSize(width: 1, height: 1)).width)
    let scale = unit.isFinite && unit > 0 ? unit : 1
    let key = Key(
      scalar: scalar.value, width: Double(metrics.cellWidth * scale),
      height: Double(metrics.cellHeight * scale),
      underline: Double(metrics.underlineThickness * scale))
    let shapes = cached(key)
    guard shapes.drawn else { return false }

    ctx.saveGState()
    defer { ctx.restoreGState() }
    let cell = snapped(
      ctx, CGRect(x: x, y: y, width: metrics.cellWidth, height: metrics.cellHeight))
    ctx.clip(to: cell)
    // A device-pixel coordinate of the shapes, in the context's user space.
    func point(_ px: Double, _ py: Double) -> CGPoint {
      CGPoint(x: x + CGFloat(px) / scale, y: y + CGFloat(py) / scale)
    }
    func rect(_ c: ArraySlice<Double>) -> CGRect {
      let i = c.startIndex
      let from = point(c[i], c[i + 1])
      let to = point(c[i + 2], c[i + 3])
      return snapped(
        ctx, CGRect(x: from.x, y: from.y, width: to.x - from.x, height: to.y - from.y))
    }

    ctx.setShouldAntialias(false)
    for start in stride(from: 0, to: shapes.shades.count, by: 5) {
      let shade = shapes.shades[start..<start + 5]
      ctx.setFillColor(fg.copy(alpha: fg.alpha * CGFloat(shade[start + 4])) ?? fg)
      ctx.fill(rect(shade))
    }
    ctx.setFillColor(fg)
    for start in stride(from: 0, to: shapes.rects.count, by: 4) {
      ctx.addRect(rect(shapes.rects[start..<start + 4]))
    }
    ctx.fillPath()
    ctx.setShouldAntialias(true)

    var vertex = 0
    for end in shapes.polygonEnds.map({ Int($0) }) {
      for index in vertex..<end {
        let (px, py) = (shapes.polygonPoints[2 * index], shapes.polygonPoints[2 * index + 1])
        let onX = px <= 0 || px >= key.width
        let onY = py <= 0 || py >= key.height
        let p = snapped(ctx, point(px, py), x: onX, y: onY)
        if index == vertex { ctx.move(to: p) } else { ctx.addLine(to: p) }
      }
      ctx.closePath()
      ctx.fillPath()
      vertex = end
    }

    ctx.setStrokeColor(fg)
    ctx.setLineCap(.butt)
    for start in stride(from: 0, to: shapes.lines.count, by: 5) {
      let l = shapes.lines
      ctx.setLineWidth(CGFloat(l[start + 4]) / scale)
      ctx.move(to: point(l[start], l[start + 1]))
      ctx.addLine(to: point(l[start + 2], l[start + 3]))
      ctx.strokePath()
    }
    for start in stride(from: 0, to: shapes.arcs.count, by: 9) {
      let a = shapes.arcs
      ctx.setLineWidth(CGFloat(a[start + 8]) / scale)
      ctx.move(to: point(a[start], a[start + 1]))
      ctx.addCurve(
        to: point(a[start + 6], a[start + 7]), control1: point(a[start + 2], a[start + 3]),
        control2: point(a[start + 4], a[start + 5]))
      ctx.strokePath()
    }
    return true
  }

  /// `key`'s shapes, from the cache or else from core, which the cache then keeps.
  private static func cached(_ key: Key) -> Shapes {
    if let shapes = cache[key] { return shapes }
    let ffi = wolf_ffi_cell_shapes(key.scalar, key.width, key.height, key.underline)
    let shapes = Shapes(
      drawn: ffi.drawn(), rects: copy(ffi.rects()), lines: copy(ffi.lines()),
      arcs: copy(ffi.arcs()), polygonPoints: copy(ffi.polygon_points()),
      polygonEnds: copy(ffi.polygon_ends()), shades: copy(ffi.shades()))
    cache[key] = shapes
    return shapes
  }

  /// Copies a `RustVec` into a Swift array.
  private static func copy<T>(_ vec: RustVec<T>) -> [T.SelfRef] {
    withExtendedLifetime(vec) {
      Array(UnsafeBufferPointer(start: vec.as_ptr(), count: vec.len()))
    }
  }

  /// `rect` with each edge moved to the nearest device pixel edge.
  private static func snapped(_ ctx: CGContext, _ rect: CGRect) -> CGRect {
    let a = snapped(ctx, CGPoint(x: rect.minX, y: rect.minY), x: true, y: true)
    let b = snapped(ctx, CGPoint(x: rect.maxX, y: rect.maxY), x: true, y: true)
    return CGRect(
      x: min(a.x, b.x), y: min(a.y, b.y), width: abs(b.x - a.x), height: abs(b.y - a.y))
  }

  /// `point` with its x, its y or both moved to the nearest device pixel edge, a half rounding
  /// up.
  private static func snapped(_ ctx: CGContext, _ point: CGPoint, x: Bool, y: Bool) -> CGPoint {
    let device = ctx.convertToDeviceSpace(point)
    let moved = CGPoint(
      x: x ? (device.x + 0.5).rounded(.down) : device.x,
      y: y ? (device.y + 0.5).rounded(.down) : device.y)
    return ctx.convertToUserSpace(moved)
  }
}
