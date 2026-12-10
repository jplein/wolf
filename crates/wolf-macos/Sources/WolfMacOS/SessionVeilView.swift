// The full-bleed veil over a tab whose client does not drive its session.

import AppKit

/// An opaque veil over the editor pane of a tab whose session another client drives
/// (`specs/sessions.md#the-driver`), with a centered label and a "Take Back" button that makes
/// this client the driver. While shown it takes the window's first responder and swallows the
/// keys, so typing does not reach the session; menu commands still do. Fills its superview (the
/// `PaneContainerView`) and toggles via `isHidden`.
final class SessionVeilView: NSView {
  /// The label's text.
  private static let message = "This session is shown in another window"

  /// The button's title.
  private static let buttonTitle = "Take Back"

  /// Invoked when "Take Back" is clicked. The controller wires this to the handle's
  /// `take_driver()`.
  var onTakeBack: (() -> Void)?

  private let messageLabel = NSTextField(labelWithString: SessionVeilView.message)
  private let takeBackButton = NSButton()

  /// Builds the veil, hidden until `show()`.
  init() {
    super.init(frame: .zero)
    translatesAutoresizingMaskIntoConstraints = false
    wantsLayer = true
    applyChromeColors()

    messageLabel.translatesAutoresizingMaskIntoConstraints = false
    messageLabel.alignment = .center
    messageLabel.font = NSFont.systemFont(ofSize: NSFont.systemFontSize)
    messageLabel.textColor = .labelColor
    addSubview(messageLabel)

    takeBackButton.translatesAutoresizingMaskIntoConstraints = false
    takeBackButton.title = Self.buttonTitle
    takeBackButton.bezelStyle = .rounded
    takeBackButton.target = self
    takeBackButton.action = #selector(handleTakeBack)
    addSubview(takeBackButton)

    isHidden = true
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("SessionVeilView is not constructed from a nib")
  }

  /// Pins the veil to fill its superview and stacks the label above the button.
  override func viewDidMoveToSuperview() {
    super.viewDidMoveToSuperview()
    guard let superview else { return }
    NSLayoutConstraint.activate([
      leadingAnchor.constraint(equalTo: superview.leadingAnchor),
      trailingAnchor.constraint(equalTo: superview.trailingAnchor),
      topAnchor.constraint(equalTo: superview.topAnchor),
      bottomAnchor.constraint(equalTo: superview.bottomAnchor),
      messageLabel.centerXAnchor.constraint(equalTo: superview.centerXAnchor),
      messageLabel.centerYAnchor.constraint(equalTo: superview.centerYAnchor, constant: -20),
      takeBackButton.centerXAnchor.constraint(equalTo: superview.centerXAnchor),
      takeBackButton.topAnchor.constraint(equalTo: messageLabel.bottomAnchor, constant: 16),
    ])
  }

  override var acceptsFirstResponder: Bool { !isHidden }

  /// Swallows every key while shown, so none reaches the session.
  override func keyDown(with event: NSEvent) {}

  /// Shows the veil and takes its window's first responder.
  func show() {
    isHidden = false
    window?.makeFirstResponder(self)
  }

  /// Hides the veil.
  func hide() {
    isHidden = true
  }

  /// Re-applies the layer background when the effective appearance changes at runtime, as
  /// `NvimStatusOverlayView` does.
  override func viewDidChangeEffectiveAppearance() {
    super.viewDidChangeEffectiveAppearance()
    applyChromeColors()
  }

  /// The veil's opaque layer background, `windowBackgroundColor` in the current appearance.
  private func applyChromeColors() {
    effectiveAppearance.performAsCurrentDrawingAppearance {
      layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor
    }
  }

  /// The button action: makes this client the driver.
  @objc private func handleTakeBack() {
    onTakeBack?()
  }
}
