// The text-field sheets: a typed path where an open panel would browse this Mac, and a
// terminal's name.

import AppKit
import WolfKeyMap

/// Open Remote Folder's machine and path, Open File's typed path in a tab on another machine, and
/// Rename Terminal's name. Each is an `NSAlert` whose accessory view holds labelled text fields,
/// run as a sheet on the given window, or modally with none. A namespace (`enum` with only
/// static members).
enum TextDialogs {
  /// The width of each text field.
  private static let fieldWidth: CGFloat = 280

  /// The space between the rows of fields.
  private static let rowSpacing: CGFloat = 8

  /// Asks for a machine and a path on it, and hands `open` the folder `RemoteSeam.folder` makes
  /// of them; a blank field opens nothing.
  static func askFolder(on window: NSWindow?, open: @escaping (RemoteSeam.Folder) -> Void) {
    let machine = field(placeholder: "Machine, as ssh names it")
    let path = field(placeholder: "Absolute, ~, or relative to the home")
    machine.nextKeyView = path
    let alert = NSAlert()
    alert.messageText = "Open Remote Folder"
    alert.accessoryView = form([("Machine:", machine), ("Path:", path)])
    alert.addButton(withTitle: "Open")
    alert.addButton(withTitle: "Cancel")
    alert.window.initialFirstResponder = machine
    run(alert, on: window) {
      if let folder = RemoteSeam.folder(machine: machine.stringValue, path: path.stringValue) {
        open(folder)
      }
    }
  }

  /// Asks for the path of a file to open in a tab on another machine, and hands `open` what
  /// `RemoteSeam.typedPath` makes of it, `nil` for a path it refuses.
  static func askPath(on window: NSWindow?, open: @escaping (String?) -> Void) {
    let path = field(placeholder: "Absolute, or relative to the session's folder")
    let alert = NSAlert()
    alert.messageText = "Open File"
    alert.accessoryView = form([("Path:", path)])
    alert.addButton(withTitle: "Open")
    alert.addButton(withTitle: "Cancel")
    alert.window.initialFirstResponder = path
    run(alert, on: window) { open(RemoteSeam.typedPath(path.stringValue)) }
  }

  /// Asks for a terminal's name, the field holding `current`, and hands `rename` the field's
  /// text once Rename is pressed.
  static func askTerminalName(
    on window: NSWindow?, current: String, rename: @escaping (String) -> Void
  ) {
    let name = field(placeholder: "Empty for the default name", text: current)
    let alert = NSAlert()
    alert.messageText = "Rename Terminal"
    alert.accessoryView = form([("Name:", name)])
    alert.addButton(withTitle: "Rename")
    alert.addButton(withTitle: "Cancel")
    alert.window.initialFirstResponder = name
    run(alert, on: window) { rename(name.stringValue) }
  }

  /// An editable text field of `fieldWidth` holding `text`, showing `placeholder` while empty.
  private static func field(placeholder: String, text: String = "") -> NSTextField {
    let field = NSTextField(string: text)
    field.placeholderString = placeholder
    field.translatesAutoresizingMaskIntoConstraints = false
    field.widthAnchor.constraint(equalToConstant: fieldWidth).isActive = true
    return field
  }

  /// The fields of `rows`, each after its label, in a grid sized to fit them.
  private static func form(_ rows: [(label: String, field: NSTextField)]) -> NSView {
    let grid = NSGridView(views: rows.map { [NSTextField(labelWithString: $0.label), $0.field] })
    grid.rowSpacing = rowSpacing
    grid.column(at: 0).xPlacement = .trailing
    grid.rowAlignment = .firstBaseline
    grid.frame.size = grid.fittingSize
    return grid
  }

  /// Runs `alert` as a sheet on `window`, or modally with none, and calls `confirmed` when its
  /// first button ends it.
  private static func run(_ alert: NSAlert, on window: NSWindow?, confirmed: @escaping () -> Void) {
    guard let window else {
      if alert.runModal() == .alertFirstButtonReturn { confirmed() }
      return
    }
    alert.beginSheetModal(for: window) { response in
      if response == .alertFirstButtonReturn { confirmed() }
    }
  }
}
