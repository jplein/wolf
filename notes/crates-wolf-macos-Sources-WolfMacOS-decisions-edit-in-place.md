# wolf-macos/Sources/WolfMacOS decisions: the edit-in-place page

Last verified at commit `d916548931831f6174a902563e16a85fbded48b2`.

A part of [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md), the rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md) that concern the page of an edit pane that edits in place. [Edit in place](../specs/pane-model.md#edit-in-place) owns what the pane shows and when, and [the plan](edit-in-place-plan.md) the design still to come.

## One hosting for both kinds of page

An edit pane that edits in place shows its buffer's page in the web view a preview uses, through the preview's own hosting in `PaneContainerView+Preview.swift`, never a copy of it. The two kinds of pane differ in where the document comes from and in what the keyboard, the wheel and a clicked link do, not in how a page reaches its web view. A copy would let a fix to the loads, the body swap, the cursor follow, the root style, the curtain, zoom or teardown reach one kind and not the other.

`WolfKeyMap`'s `PageHostSeam.pages` joins core's `previews()` and `in_place()` rows into one map by window, and every hosting pass reads it through `hostedPages()`. What differs by kind is a `PageHostSeam.Kind` answer, read from `PaneContainerView.pageKinds`. The per-window maps keep their `preview` names, and the hosting block's comment and [its mirror](crates/wolf-macos/Sources/WolfMacOS/PaneContainerView.swift.md#preview-scratch-grid) say they hold every window that hosts a page.

A window whose kind changes with the same source buffer and body version, as Edit from a preview into an edit pane that edits in place, keeps its web view and page, since its `PreviewLoad` does not move. A window in both rows hosts the preview, as `PaneModeSeam` calls its pane a preview pane; core never reports one in both.

`PaneModeSeam`, `activePaneIsPreview` and `activePreviewSourcePath` read `previews()` alone, so file-open routing, the buffer picker and the sidebar treat an edit-in-place pane as the edit pane it is. `validateMenuItem`'s Preview and Edit gates read core's `is_markdown_active()` and `is_preview_active()`, which answer for it as for an edit pane. Its statusbar, saved view and history are an edit pane's too, so its page carries no statusbar name, path or history scroll, and its grid has no entry in `previewNamesByGrid`.

## The keyboard

A click in a `WKWebView` leaves it the window's first responder ([Key equivalents over a preview](crates-wolf-macos-Sources-WolfMacOS-decisions.md#key-equivalents-over-a-preview)), which would send an edit pane's keys to the page rather than to Neovim. So for a page whose `Kind.keepsKeyboard` is false, `reclaimKeyboard(fromPageOf:)` makes the container first responder again whenever that page's web view holds it.

It runs when the click's focus message arrives, in `focusPreviewPane(win:)`, and at every `syncPreviewWebViews`. Without the click site's call, IP7 in `EditInPlacePageTests.swift` fails its click step, which reads the first responder at once, before any wake. The wake site covers a preview that was clicked and then became an edit-in-place pane through Edit, with its web view still first responder.

## The wheel and the synthetic scrollbar

[Decision 5](../specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-is-synthesized) makes this pane the exception to forwarding scroll gestures to Neovim. A wheel over the page scrolls it in the web view, and `scrollWheel(with:)` forwards none that reaches the container over a pane whose `Kind.forwardsScroll` is false, anywhere in the pane. The web view does not cover the statusbar strip or a divider band, and a wheel forwarded from there would scroll the hidden grid and move the cursor.

The synthetic scrollbar is hidden over every pane that hosts a page, of either kind. With a divider on its right, the web view stops `dividerHitTolerance` short of the pane's edge while `ScrollbarGeometry` places the bar inside that edge, so a sliver of it would show beside the page. `drawScrollbars` reads `pageKinds`, and `PanePaintKey.hostsPage` carries the flag, by the rule that a new input to `draw` joins the paint key.

## A clicked local link

A preview's clicked local file goes to `preview_file`, which in an edit-in-place page would turn the pane into a preview pane and drop its mode. So a page whose `Kind.previewsLinkedFiles` is false sends the file straight to `openDeclinedFile(_:inPane:)`, the fate of a file core declines to preview ([Preview trust §4](../specs/preview-trust.md#4-following-a-clicked-link)): a text file, Markdown included, opens in that pane, which keeps its mode, and its history records an edit.

The link's fragment is dropped, since the page shows the cursor's unit on arrival and scrolls only as [Page rules](../specs/markdown-stylesheet.md#page-rules) says. A same-file `#anchor` scrolls the page as it does in a preview.

The page still reports its scroll through `set_preview_scroll`. Core's capture saves a preview view only for a window of `previews`, so the report changes neither this pane's saved view nor its history, and the fraction is right should the window turn into a preview pane on the same web view.

## The active range

An edit-in-place page shows its cursor's unit as its active range ([Active range](../specs/markdown-stylesheet.md#active-range)). `previewWorld` carries core's `ACTIVE_RANGE_SCRIPT` on every page web view, a preview's too, because Preview and Edit keep a window's web view and page when its kind flips. Only an edit-in-place page is activated, and `activatePageUnit` sends a page that becomes a preview's a deactivation.

The unit is found in the table of the body the page was last handed, `shownBodies`, never in the latest body core published. The page's tags are that body's, and a cursor line from newer text, looked up in a newer table, would name a range the tags do not match until the body arrives, such as one spanning two of the page's units. `pushed_body` reads the body's HTML, its page and its unit lookup in one snapshot read, so all three come from one body; separate reads could straddle a push.

`appliedActivations` holds what each page was last sent, and `activatePageUnit` sends only a change. `activate` scrolls whenever the slot is not wholly in view, so sending the same unit again, as on a move within it, would pull the page back to the slot after the user scrolled away, and scrolling never changes the active range.

A full load records the activation its finish applies, so no wake sends it to the page being replaced, and `previewDidFinishLoad` sends it unconditionally, since no wake may follow the finish. That finish drops any saved scroll and restore: an edit-in-place pane's saved view is its cursor and top line.

The page follows no cursor, and `followDirtyPreviewCursors` follows previews alone. The cursor's line marker sits inside the hidden unit, whose box reads all zeros, and with the follow put back for this kind, a move within a unit scrolled the page to its top.

`PageActivationSeam.swapJS()` swaps through the page's own `__wolfUpdate` with the cursor-unknown line `0`, so the swap resolves no anchor and follows nothing, and `__wolfUpdate` and `PreviewScrollSeam` stay a preview's. It reads the scroll first and then calls `reapply` with it and `activate`, all in the swap's task, so no frame shows the new body with nothing active and the clamp [The scroll hold](crates-wolf-core-src-markdown-decisions.md#the-scroll-hold) measures does not move the page.

## The skipped grid

The pane's grid is skipped while the page covers it, proved as a preview's is: `isGridOccluded` samples `previewOccluder(forWin:)`, which reads `previewWebViews[win]`, and `PaneOcclusion` decides with its tolerance of zero ([why](crates/wolf-macos/Sources/WolfKeyMap/PaneOcclusion.swift.md#why-the-tolerance-is-zero)). The proof samples the web view whatever page it holds, so it needs nothing of its own for this kind.

## Present limitations

- The page shows no cursor, no selection and no raw source, so a Visual selection is invisible, and the cursor's unit is hidden behind an empty slot, so the pane shows no text for the unit being edited. The unit window is a later request's.
- Copy takes the page's rendered drag selection when it holds one, as in a preview, and otherwise Neovim's Visual selection. Rendered text is copied, not source.
- Insert-mode completion is grid-anchored, so its popup sits above the command line at the editor's left edge, as over any grid, and points at no cursor. It draws above the page, which sits below `overlayFloor`.
- An input method does not compose, as in every editor pane ([Text input](crates-wolf-macos-Sources-WolfMacOS-decisions.md#text-input)), and `firstRect(forCharacterRange:)` answers `.zero` outside a terminal pane, so a candidate window anchors nowhere.
- A scroll over the page dismisses no message toast, since it sends Neovim nothing.
- A link's fragment into another file is dropped.
- Keys typed between a click on the page and its focus message reach the page.
