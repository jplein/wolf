// Pure decision of which windows host a rendered Markdown page, of which document and kind.

import Foundation

/// Which windows host a rendered Markdown page in a web view, of which document, and what a
/// page of each kind lets through.
///
/// A page is a preview's, in a window of core's `previews()`, or an edit-in-place pane's, in a
/// window of core's `in_place()`. Both are hosted by the same code, keyed by window; a behaviour
/// that differs by kind is a ``Kind`` answer, never a second hosting. A window in both hosts its
/// preview, as `PaneModeSeam` calls its pane a preview pane. Every other window hosts no page.
public enum PageHostSeam {
  /// The kind of page a window hosts.
  public enum Kind: Equatable {
    /// A preview pane's page, over its scratch buffer's grid.
    case preview
    /// The page of an edit pane that edits in place, over its own buffer's grid.
    case editInPlace

    /// Whether the page's web view keeps the keyboard while it is first responder, which no click
    /// makes it (`PreviewWebView`). A preview's does, so arrow keys and space scroll its page; an
    /// edit-in-place page gives it back to the container, so every key of an edit pane reaches
    /// Neovim.
    public var keepsKeyboard: Bool { self == .preview }

    /// Whether a wheel over the pane that reaches the container goes on to Neovim. Over a preview
    /// pane it scrolls its scratch grid; over an edit-in-place pane none does, its page owning
    /// scrolling, so a wheel reaches Neovim only through the page's view
    /// (`specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-asks-it-to-scroll`).
    public var forwardsScroll: Bool { self == .preview }

    /// Whether a press over the pane that reaches the container goes on to Neovim, with its drag
    /// and release. Over a preview pane it places its scratch grid's cursor; over an
    /// edit-in-place pane none does, its page taking its clicks, so a press there, on the
    /// statusbar strip or a divider band, only focuses the pane
    /// (`specs/edit-in-place.md#clicks`).
    public var forwardsPress: Bool { self == .preview }

    /// Whether a clicked local file previews in the page's pane. In an edit-in-place page it
    /// takes the fate of a file core declines to preview instead, since `preview_file` would turn
    /// the pane into a preview pane and drop its mode.
    public var previewsLinkedFiles: Bool { self == .preview }

    /// Whether a clicked link is followed, `option` whether Option was held. A preview's page
    /// follows every one; an edit-in-place page follows none clicked with Option, whose press
    /// goes to core and puts the cursor inside the link (`specs/edit-in-place.md#clicks`).
    public func followsLink(option: Bool) -> Bool { self == .preview || !option }
  }

  /// The Markdown document a page renders, copied out of a bridged row.
  public struct Document: Equatable {
    /// The Markdown buffer's number, which keys its pushed body.
    public let sourceBufnr: Int64
    /// The version of the body core last pushed for the buffer; `0` until one is pushed.
    public let bodyVersion: UInt64
    /// The buffer's file's absolute path.
    public let sourcePath: String
    /// The base URI the page loads against; `""` for none.
    public let baseURI: String
    /// Whether the buffer is in full-width mode, which lifts the page's column cap.
    public let fullWidth: Bool
    /// The cursor the page follows, an editor's of the source for a preview, or whose unit an
    /// edit-in-place page shows, the window's own.
    public let cursor: PreviewScrollSeam.CursorPos

    public init(
      sourceBufnr: Int64, bodyVersion: UInt64, sourcePath: String, baseURI: String,
      fullWidth: Bool, cursor: PreviewScrollSeam.CursorPos
    ) {
      self.sourceBufnr = sourceBufnr
      self.bodyVersion = bodyVersion
      self.sourcePath = sourcePath
      self.baseURI = baseURI
      self.fullWidth = fullWidth
      self.cursor = cursor
    }
  }

  /// One row of core's `previews()`: its source document and what its pane's statusbar and
  /// history carry.
  public struct PreviewRow: Equatable {
    /// The source document.
    public let document: Document
    /// The source file's basename, for the `Preview: <name>` statusbar.
    public let name: String
    /// The source's display path, for the statusbar's secondary line.
    public let displayPath: String
    /// The scroll the pane's history recorded for the preview, or `nil` for none.
    public let historyScroll: Double?

    public init(document: Document, name: String, displayPath: String, historyScroll: Double?) {
      self.document = document
      self.name = name
      self.displayPath = displayPath
      self.historyScroll = historyScroll
    }
  }

  /// The page one window hosts.
  public struct Page: Equatable {
    /// The page's kind.
    public let kind: Kind
    /// The document it renders.
    public let document: Document
    /// The name a preview's statusbar shows; `nil` for an edit-in-place page, whose statusbar
    /// is an edit pane's.
    public let statusbarName: String?
    /// The display path a preview's statusbar shows; `nil` for an edit-in-place page.
    public let statusbarPath: String?
    /// The scroll to restore on arrival; `nil` for none and for an edit-in-place page, whose
    /// history is an edit pane's.
    public let historyScroll: Double?

    public init(
      kind: Kind, document: Document, statusbarName: String?, statusbarPath: String?,
      historyScroll: Double?
    ) {
      self.kind = kind
      self.document = document
      self.statusbarName = statusbarName
      self.statusbarPath = statusbarPath
      self.historyScroll = historyScroll
    }
  }

  /// The page each window hosts, keyed by window: a preview page of its row for every window of
  /// `previews`, and an edit-in-place page of its document for every window of `inPlace` that is
  /// not in `previews`.
  public static func pages(previews: [Int64: PreviewRow], inPlace: [Int64: Document])
    -> [Int64: Page]
  {
    var pages: [Int64: Page] = [:]
    for (win, row) in previews {
      pages[win] = Page(
        kind: .preview, document: row.document, statusbarName: row.name,
        statusbarPath: row.displayPath, historyScroll: row.historyScroll)
    }
    for (win, document) in inPlace where pages[win] == nil {
      pages[win] = Page(
        kind: .editInPlace, document: document, statusbarName: nil, statusbarPath: nil,
        historyScroll: nil)
    }
    return pages
  }
}
