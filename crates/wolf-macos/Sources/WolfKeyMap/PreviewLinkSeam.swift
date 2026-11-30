// Pure classification of a link clicked in the Markdown preview.

import Foundation

/// Pure Markdown-preview link classification + scroll-JS synthesis.
public enum PreviewLinkSeam {
  /// The schemes handed to the system's handler, the browser or the mail client,
  /// lowercase. Every other scheme but `file` is refused with `schemeRefusal`: its
  /// handler can be any installed application (`specs/preview-trust.md` §5).
  public static let launchSchemes: Set<String> = ["http", "https", "mailto"]

  /// How many leading bytes `declinedFile(exists:isRegularFile:prefix:)` reads to tell
  /// text from binary: the length git reads to tell a binary file.
  public static let textSniffLength = 8000

  /// The refusal for a scheme outside `launchSchemes`.
  public static let schemeRefusal =
    "the link's scheme is not http, https or mailto, the only "
    + "schemes handed to another application"

  /// The refusal for a `file:` URL whose host is neither empty nor `localhost`.
  public static let hostRefusal =
    "the link names a file on another host, and this front end previews only files the "
    + "captive Neovim can read from the local filesystem"

  /// The refusal for a link with neither scheme nor path.
  public static let emptyRefusal =
    "the link resolved to no scheme and no path at all, so there is no file to "
    + "preview and nothing an external handler could be given"

  /// What to do with a clicked preview link.
  public enum Action: Equatable {
    /// An `http`, `https` or `mailto` link: hand it to the system's handler (the
    /// browser or the mail client), NOT the preview web view.
    case openInBrowser(URL)
    /// A same-file `#anchor`: scroll the current preview to `fragment`.
    case scrollToFragment(String)
    /// A `file://` link to preview (`path` is ABSOLUTE): repoint the pane at
    /// `path`; when `fragment` is non-nil, scroll to it after the load.
    case previewFile(path: String, fragment: String?)
    /// Do nothing but say why: the payload is a mid-sentence reason, shown in the
    /// message toast through `refusalMessage(_:)`.
    case refuse(String)
  }

  /// What to do with a local file core declined to preview. It never opens with its
  /// default application (`specs/preview-trust.md` §5).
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
  /// `sourcePath` (the abs path of the file currently shown in the pane).
  ///
  /// Rules, in order; the scheme and the host are compared lowercased:
  ///  - a nil or empty scheme (defensive): treat a path-bearing URL as a file to
  ///    preview, else `.refuse(emptyRefusal)`.
  ///  - a scheme in `launchSchemes` → `.openInBrowser(url)`.
  ///  - any other scheme but `file` → `.refuse(schemeRefusal)`.
  ///  - `file` with a host other than empty or `localhost` → `.refuse(hostRefusal)`.
  ///  - `file` scheme: `frag` is `url.fragment` (Foundation returns it
  ///    percent-decoded; an empty fragment is treated as none). The link's path is
  ///    compared to `sourcePath` via `standardizedFileURL.path` (so `/a/./x.md`
  ///    normalizes to `/a/x.md`):
  ///     - same file + fragment → `.scrollToFragment(frag)`,
  ///     - same file + no fragment → `.previewFile(path: url.path, fragment: nil)`,
  ///     - different file → `.previewFile(path: url.path, fragment: frag)`.
  public static func classify(url: URL, sourcePath: String) -> Action {
    guard let scheme = url.scheme?.lowercased(), !scheme.isEmpty else {
      // Defensive: no scheme. Preview if it names a path, else refuse.
      if !url.path.isEmpty {
        return .previewFile(path: url.path, fragment: normalizedFragment(url.fragment))
      }
      return .refuse(emptyRefusal)
    }

    if launchSchemes.contains(scheme) {
      return .openInBrowser(url)
    }
    guard scheme == "file" else { return .refuse(schemeRefusal) }

    // Foundation keeps the host's case, so `LOCALHOST` is lowered before the compare.
    let host = url.host(percentEncoded: false)?.lowercased() ?? ""
    if !host.isEmpty && host != "localhost" {
      return .refuse(hostRefusal)
    }

    let frag = normalizedFragment(url.fragment)
    let sourceStandardized = URL(fileURLWithPath: sourcePath).standardizedFileURL.path
    let linkStandardized = url.standardizedFileURL.path
    let sameFile = sourceStandardized == linkStandardized

    if sameFile {
      if let frag {
        return .scrollToFragment(frag)
      }
      return .previewFile(path: url.path, fragment: nil)
    }
    return .previewFile(path: url.path, fragment: frag)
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

  /// A percent-decoded, empty-collapsed fragment: `nil` when `raw` is nil or the
  /// empty string, else the fragment itself.
  private static func normalizedFragment(_ raw: String?) -> String? {
    guard let raw, !raw.isEmpty else { return nil }
    return raw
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
