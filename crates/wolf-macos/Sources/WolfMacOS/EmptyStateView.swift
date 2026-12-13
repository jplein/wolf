// The "no folder open" empty-state overlay.

import AppKit

/// A full-bleed overlay on the editor pane, laid out as `wolf-gnome`'s status page: a folder
/// symbol, "No folder open", a line of description, and the "Open Folder…" and
/// "Open Remote Folder…" buttons, stacked and centered as one group. Fills its superview (the
/// `PaneContainerView`) and toggles via `isHidden`. Deliberately never first responder, so launch
/// keystrokes reach the editor grid rather than a button.
final class EmptyStateView: NSView {
  /// The SF Symbol above the title, as `wolf-gnome`'s `folder-symbolic` icon.
  private static let symbolName = "folder"

  /// The symbol's point size.
  private static let symbolPointSize: CGFloat = 80

  /// The title, as `wolf-gnome`'s status page reads.
  private static let titleText = "No folder open"

  /// The title's point size.
  private static let titleFontSize: CGFloat = 26

  /// The line under the title, as `wolf-gnome`'s status page reads.
  private static let detailText = "Open a folder to start editing."

  /// The description's point size.
  private static let detailFontSize: CGFloat = 15

  /// The upper button's title, as the File menu's item reads.
  private static let openFolderTitle = "Open Folder…"

  /// The lower button's title, as the File menu's item reads.
  private static let openRemoteFolderTitle = "Open Remote Folder…"

  /// The space between the group's rows.
  private static let rowSpacing: CGFloat = 12

  /// The space below the symbol and above the buttons.
  private static let sectionSpacing: CGFloat = 24

  /// Invoked when the "Open Folder…" button is clicked. The controller wires
  /// this to `presentOpenFolderDialog()`.
  var onOpenFolder: (() -> Void)?

  /// Invoked when the "Open Remote Folder…" button is clicked. The controller wires
  /// this to `presentOpenRemoteFolderDialog()`.
  var onOpenRemoteFolder: (() -> Void)?

  /// Builds the overlay. The controller shows it only while its window has no folder.
  init() {
    super.init(frame: .zero)
    translatesAutoresizingMaskIntoConstraints = false
    wantsLayer = true
    // Assign the frozen CGColor layer background resolved against the current
    // appearance (re-applied on runtime appearance changes below).
    applyChromeColors()

    let symbol = NSImageView()
    symbol.image = NSImage(systemSymbolName: Self.symbolName, accessibilityDescription: nil)?
      .withSymbolConfiguration(
        NSImage.SymbolConfiguration(pointSize: Self.symbolPointSize, weight: .regular))
    symbol.contentTintColor = .secondaryLabelColor

    let title = NSTextField(labelWithString: Self.titleText)
    title.font = .systemFont(ofSize: Self.titleFontSize, weight: .bold)

    let detail = NSTextField(labelWithString: Self.detailText)
    detail.font = .systemFont(ofSize: Self.detailFontSize)
    detail.textColor = .secondaryLabelColor

    let openFolder = Self.button(
      Self.openFolderTitle, target: self, action: #selector(handleOpenFolder))
    let openRemoteFolder = Self.button(
      Self.openRemoteFolderTitle, target: self, action: #selector(handleOpenRemoteFolder))

    let group = NSStackView(views: [symbol, title, detail, openFolder, openRemoteFolder])
    group.orientation = .vertical
    group.alignment = .centerX
    group.spacing = Self.rowSpacing
    group.setCustomSpacing(Self.sectionSpacing, after: symbol)
    group.setCustomSpacing(Self.sectionSpacing, after: detail)
    group.translatesAutoresizingMaskIntoConstraints = false
    addSubview(group)
    NSLayoutConstraint.activate([
      group.centerXAnchor.constraint(equalTo: centerXAnchor),
      group.centerYAnchor.constraint(equalTo: centerYAnchor),
      openRemoteFolder.widthAnchor.constraint(equalTo: openFolder.widthAnchor),
    ])
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("EmptyStateView is not constructed from a nib")
  }

  /// A plain rounded button with no key equivalent that refuses first responder, so Return and
  /// every other key stay with the editor grid.
  private static func button(_ title: String, target: EmptyStateView, action: Selector) -> NSButton
  {
    let button = NSButton(title: title, target: target, action: action)
    button.bezelStyle = .rounded
    button.controlSize = .large
    button.refusesFirstResponder = true
    return button
  }

  /// Pins the overlay to fill its superview (the editor content view).
  override func viewDidMoveToSuperview() {
    super.viewDidMoveToSuperview()
    guard let superview else { return }
    NSLayoutConstraint.activate([
      leadingAnchor.constraint(equalTo: superview.leadingAnchor),
      trailingAnchor.constraint(equalTo: superview.trailingAnchor),
      topAnchor.constraint(equalTo: superview.topAnchor),
      bottomAnchor.constraint(equalTo: superview.bottomAnchor),
    ])
  }

  /// Re-applies the layer background when the effective appearance changes at
  /// runtime (the OS switches dark↔light in `auto` mode, or a forced appearance
  /// propagates from `NSApp.appearance`). Layer CGColors do NOT auto-adapt, so the
  /// background is re-resolved here; the symbol, the labels and the buttons draw in dynamic
  /// system colors that AppKit re-resolves itself, so no manual redraw is needed.
  override func viewDidChangeEffectiveAppearance() {
    super.viewDidChangeEffectiveAppearance()
    applyChromeColors()
  }

  /// Assigns the overlay's layer background from the dynamic system
  /// `windowBackgroundColor`, resolved against this view's CURRENT effective
  /// appearance. A bare `NSColor.windowBackgroundColor.cgColor` resolves against
  /// whatever appearance is globally current (often stale during an appearance
  /// change), so the conversion runs inside `performAsCurrentDrawingAppearance`.
  private func applyChromeColors() {
    effectiveAppearance.performAsCurrentDrawingAppearance {
      layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor
    }
  }

  /// The upper button's action: forwards to the controller's Open Folder path.
  @objc private func handleOpenFolder() {
    onOpenFolder?()
  }

  /// The lower button's action: forwards to the controller's Open Remote Folder path.
  @objc private func handleOpenRemoteFolder() {
    onOpenRemoteFolder?()
  }
}
