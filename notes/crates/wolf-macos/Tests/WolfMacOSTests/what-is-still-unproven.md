# What is still unproven: wolf-macos's offscreen tests

Last verified at commit `ab52635547b9e2a56d28a2e6683878291a2d2923`.

What the code does that no test of [`WolfMacOSTests`](../../../../../crates/wolf-macos/Tests/WolfMacOSTests/README.md) observes, beside what its README lists for a person to check.

- **Another scale or accent.** Captures follow the host's backing scale and accent, and only the worker's, at scale 1 with a blue accent, gates; Retina, dark mode and other accents are untested.
- **An edit-in-place page's records at a full load.** No test sees them dropped at a full load, since only a full load of the same body version would show it, and that needs the recovery after a failed swap.
- **A preview beside an edit-in-place page paints no match.** It holds by construction, as core answers no match string for a window with no frame, so no code edit fails `EditInPlaceSearchTests`' check of it.
- **`hit()`'s margin clamp.** No test here tells the clamp from its absence, since this suite's layout answers the line's start either way ([The harnesses' pages](../../../../edit-in-place-measurements-clicks.md#the-harnesses-pages)).
- **`hit()`'s answer after every unit's form.** No step of the active range's DOM fixtures reaches the branch of `hit()` that answers the last position of the unit before, for a caret that no form holds and that no unit with rendered text follows ([What is under a point](../../../../../specs/edit-in-place-page.md#what-is-under-a-point)), so `PreviewActiveRangeDomTests` does not tell it from its absence.
- **What WebKit does with a click on the edit-in-place page.** A dispatched event runs no default action, so no test sees WebKit select rendered text, follow a link or start a selection on the slot's rows. `EditInPlaceClickTests` asserts that the page cancels a press on the rows and not one on rendered text, makes the page's selection itself, and hands the navigation delegate a stub link. That WebKit asks the delegate about an Option-click on a link with Option in its `modifierFlags` is unmeasured.
- **A move at a press's own point.** Whether `WKWebView` sends a page `mousemove` at a press's own point with the button held is unmeasured. `EditInPlaceClickTests`' CK12 dispatches such a move itself, so it shows that the page's script posts no drag for it, not what WebKit sends.
- **A click on a preview's page moves no cursor.** Core and the page logic answer nothing for a preview's window, so no code edit to the front-end alone moves a cursor there, and the test reads instead that the container asked the page nothing.
