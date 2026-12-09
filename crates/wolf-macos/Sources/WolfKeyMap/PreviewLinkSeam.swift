// Decoding core's classification of a link clicked in the Markdown preview.

import Foundation

/// Decodes core's classification of a clicked preview link into an action, decides the fate of
/// a file core declines to preview, and builds the fragment scroll's JS.
public enum PreviewLinkSeam {
  /// How many leading bytes `declinedFile(exists:isRegularFile:prefix:)` reads to tell
  /// text from binary: the length git reads to tell a binary file.
  public static let textSniffLength = 8000

  /// The refusal for a classification the seam cannot decode: a kind no case of `LinkKind`
  /// holds, or a launch whose URI `URL(string:)` cannot parse.
  public static let unknownLinkRefusal =
    "the link's classification could not be read, so nothing is done with it"

  /// The mirror of wolf-ffi's `preview_link_kind`: what core's classification of a link is.
  public enum LinkKind: UInt8, BridgeDiscriminant {
    /// Hand the URI to the system's handler.
    case openExternally = 0
    /// Scroll the loaded page to the fragment.
    case scrollToFragment = 1
    /// Repoint the pane at the path.
    case previewFile = 2
    /// Follow nothing; the reason says why.
    case refuse = 3

    public static let bridgeTable = "preview_link_kind"
  }

  /// What to do with a clicked preview link.
  public enum Action: Equatable {
    /// An `http`, `https` or `mailto` link: hand it to the system's handler (the
    /// browser or the mail client), NOT the preview web view.
    case openInBrowser(URL)
    /// A same-file `#anchor`: scroll the current preview to `fragment`.
    case scrollToFragment(String)
    /// A local link to preview (`path` is ABSOLUTE): repoint the pane at
    /// `path`; when `fragment` is non-nil, scroll to it after the load.
    case previewFile(path: String, fragment: String?)
    /// Do nothing but say why: the payload is a mid-sentence reason, shown in the
    /// message toast through `refusalMessage(_:)`.
    case refuse(String)
  }

  /// What to do with a local file core declined to preview. It never opens with its
  /// default application (`specs/preview-trust.md` §4).
  public enum DeclinedFile: Equatable {
    /// A regular text file: open it for editing in the clicked pane.
    case openInEditor
    /// A directory, an app bundle or a binary file: select it in Finder.
    case revealInFinder
    /// The file does not exist: do nothing.
    case ignore
  }

  /// The message-toast text for a refused link, where `reason` is a `.refuse` payload.
  public static func refusalMessage(_ reason: String) -> String {
    "Preview link not followed: \(reason)"
  }

  /// What to do with a declined local file. `prefix` is the file's first
  /// `textSniffLength` bytes, empty for anything but a regular file; a zero byte in it
  /// marks a binary.
  public static func declinedFile(exists: Bool, isRegularFile: Bool, prefix: Data) -> DeclinedFile {
    guard exists else { return .ignore }
    guard isRegularFile else { return .revealInFinder }
    return prefix.contains(0) ? .revealInFinder : .openInEditor
  }

  /// Classifies `url` (WebKit's resolved link target) against the previewed
  /// `sourcePath` (the abs path of the file currently shown in the pane), through core's
  /// classification (`wolf_ffi_classify_preview_link`), decoded by `action`. The rules are
  /// `specs/preview-trust.md` §4.
  public static func classify(url: URL, sourcePath: String) -> Action {
    let link = wolf_ffi_classify_preview_link(url.absoluteString, sourcePath)
    return action(
      kind: link.kind(), uri: link.uri().toString(),
      fragment: link.has_fragment() ? link.fragment().toString() : nil,
      path: link.path().toString(), reason: link.reason().toString())
  }

  /// The action a classification of `kind` names, with its fields. Fails closed: an unknown
  /// `kind`, or an `openExternally` whose `uri` does not parse, is `.refuse(unknownLinkRefusal)`.
  public static func action(
    kind: UInt8, uri: String, fragment: String?, path: String, reason: String
  ) -> Action {
    switch LinkKind.decoding(kind) {
    case .openExternally:
      guard let url = URL(string: uri) else { return .refuse(unknownLinkRefusal) }
      return .openInBrowser(url)
    case .scrollToFragment:
      return .scrollToFragment(fragment ?? "")
    case .previewFile:
      return .previewFile(path: path, fragment: fragment)
    case .refuse:
      return .refuse(reason)
    case nil:
      return .refuse(unknownLinkRefusal)
    }
  }

  /// A self-invoking JS snippet that finds `#<fragmentId>` and scrolls it into
  /// view (top-aligned, honoring the preview CSS `scroll-margin-top`). `fragmentId`
  /// is JSON-escaped with a hand-written escaper (Foundation-only; no
  /// `JSONEncoder`) covering the characters that would break a JS string literal or
  /// let markup escape into the surrounding document.
  public static func scrollIntoViewJS(fragmentId: String) -> String {
    let escaped = jsonEscape(fragmentId)
    return
      "(function(){var e=document.getElementById(\(escaped));if(e){e.scrollIntoView(true);}})();"
  }

  /// JSON-escapes `s` into a double-quoted JS/JSON string literal, covering `\`,
  /// `"`, newline, carriage return, tab, `<`, and `/` (the last two so an embedded
  /// `</script>` or `<` can never break out of the JS context). Any other control
  /// character below U+0020 is emitted as a `\u00XX` escape.
  static func jsonEscape(_ s: String) -> String {
    var out = "\""
    for scalar in s.unicodeScalars {
      switch scalar {
      case "\\":
        out += "\\\\"
      case "\"":
        out += "\\\""
      case "\n":
        out += "\\n"
      case "\r":
        out += "\\r"
      case "\t":
        out += "\\t"
      case "<":
        out += "\\u003C"
      case "/":
        out += "\\/"
      default:
        if scalar.value < 0x20 {
          out += String(format: "\\u%04X", scalar.value)
        } else {
          out.unicodeScalars.append(scalar)
        }
      }
    }
    out += "\""
    return out
  }
}
