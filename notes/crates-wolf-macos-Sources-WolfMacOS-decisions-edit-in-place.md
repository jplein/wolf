# wolf-macos/Sources/WolfMacOS decisions: the edit-in-place page

Last verified at commit `1f159c9fa3b9c01f5224b2f05b1494310d449d00`.

A part of [WolfMacOS's decisions](crates-wolf-macos-Sources-WolfMacOS-decisions.md), the rationale behind the decisions of [`crates/wolf-macos/Sources/WolfMacOS/README.md`](../crates/wolf-macos/Sources/WolfMacOS/README.md) that concern the page of an edit pane that edits in place. [Edit in place](../specs/pane-model.md#edit-in-place) owns what the pane shows and when, and [the plan](edit-in-place-plan.md) the design still to come.

## One hosting for both kinds of page

An edit pane that edits in place shows its buffer's page in the web view a preview uses, through the preview's own hosting in `PaneContainerView+Preview.swift`, never a copy of it. The two kinds of pane differ in where the document comes from and in what the keyboard, the wheel and a clicked link do, not in how a page reaches its web view. A copy would let a fix to the loads, the body swap, the cursor follow, the root style, the curtain, zoom or teardown reach one kind and not the other.

`WolfKeyMap`'s `PageHostSeam.pages` joins core's `previews()` and `in_place()` rows into one map by window, and every hosting pass reads it through `hostedPages()`. What differs by kind is a `PageHostSeam.Kind` answer, read from `PaneContainerView.pageKinds`. The per-window maps keep their `preview` names, and the hosting block's comment and [its mirror](crates/wolf-macos/Sources/WolfMacOS/PaneContainerView.swift.md#preview-scratch-grid) say they hold every window that hosts a page.

A window whose kind changes with the same source buffer and body version, as a preview pane's does under Edit in Place, keeps its web view and page, since its `PreviewLoad` does not move. A window in both rows hosts the preview, as `PaneModeSeam` calls its pane a preview pane; core never reports one in both.

`PaneModeSeam.mode`, `activePaneIsPreview` and `activePreviewSourcePath` read `previews()` alone, so file-open routing, the buffer picker and the sidebar treat an edit-in-place pane as the edit pane it is. Its statusbar, saved view and history are an edit pane's too, so its page carries no statusbar name, path or history scroll, and its grid has no entry in `previewNamesByGrid`.

AppKit validates every item of a menu at each ⌃ or ⌘ chord, whether or not one of them matches it, and calls no `NSMenuDelegate` method then. A scratch program measured it on macOS 27.0.1, its window not key under the sandbox: in a View menu holding a `` ⌃` `` item and an item with no key equivalent, each of ⌃W, ⌘X and `` ⌃` `` sent through `NSApp.sendEvent` validated both items once, called neither `menuNeedsUpdate(_:)` nor `menuWillOpen(_:)`, and a plain `a` validated neither.

So `validateMenuItem`'s gates read core's `is_markdown_active()` and `is_preview_active()`, which a session client answers from its replica of the snapshot ([The client](../specs/sessions.md#the-client)), and its Edit, Edit in Place and Edit in Another Pane gates read whether the pane edits in place from the layout the container last applied, through `PaneModeSeam`. A gate that asked core would wait on the tab's session server at every ⌃ chord Neovim takes, over `ssh` for a tab of another machine.

## The keyboard

A page of either kind is hosted in a `PreviewWebView`, which no click makes first responder ([Keys over a preview](crates-wolf-macos-Sources-WolfMacOS-decisions.md#keys-over-a-preview)). An explicit `makeFirstResponder(_:)` still can, which would send an edit pane's keys to the page rather than to Neovim. So for a page whose `Kind.keepsKeyboard` is false, `reclaimKeyboard(fromPageOf:)` makes the container first responder again whenever that page's web view holds it.

It runs when the click's focus message arrives, in `focusPreviewPane(win:)`, and at every `syncPreviewWebViews`. Without the click site's call, IP7 in `EditInPlacePageTests.swift` fails its click step, which reads the first responder at once, before any wake. The wake site covers a preview whose web view such a call made first responder before Edit turned it into an edit-in-place pane, since Edit keeps the web view.

## The wheel and the synthetic scrollbar

[Decision 5](../specs/architecture.md#5-scrolling-belongs-to-neovim-the-scrollbar-asks-it-to-scroll) makes this pane the exception to forwarding scroll gestures to Neovim. A wheel over the page scrolls it in the web view, and `scrollWheel(with:)` forwards none that reaches the container over a pane whose `Kind.forwardsScroll` is false, anywhere in the pane. The web view does not cover the statusbar strip or a divider band, and a wheel forwarded from there would scroll the hidden grid and move the cursor.

A press on the strip or a band would place the hidden grid's cursor too, so `mouseDown` sends Neovim none over a pane whose `Kind.forwardsPress` is false, and only focuses it, as GNOME's pane does ([Clicks](../specs/edit-in-place.md#clicks)).

The synthetic scrollbar is hidden over every pane that hosts a page, of either kind. With a divider on its right, the web view stops `dividerHitTolerance` short of the pane's edge while `ScrollbarGeometry` places the bar inside that edge, so a sliver of it would show beside the page. `drawScrollbars` reads `pageKinds`, and `PanePaintKey.hostsPage` carries the flag, by the rule that a new input to `draw` joins the paint key.

## A clicked local link

A preview's clicked local file goes to `preview_file`, which in an edit-in-place page would turn the pane into a preview pane and drop its mode. So a page whose `Kind.previewsLinkedFiles` is false sends the file straight to `openDeclinedFile(_:inPane:)`, the fate of a file core declines to preview ([Preview trust §4](../specs/preview-trust.md#4-following-a-clicked-link)): a text file, Markdown included, opens in that pane, which keeps its mode, and its history records an edit.

The link's fragment is dropped, since the page shows the cursor's unit on arrival and scrolls only as [Page rules](../specs/edit-in-place-page.md#page-rules) says. A same-file `#anchor` scrolls the page as it does in a preview.

A link clicked with Option is core's, whose press puts the cursor inside the link ([Clicks](../specs/edit-in-place.md#clicks)). So `PreviewNavigationDelegate` cancels a `.linkActivated` navigation whose `modifierFlags` hold Option and follows nothing, by `Kind.followsLink(option:)`, and a preview's page follows it as any click.

The page still reports its scroll through `set_preview_scroll`. Core's capture saves a preview view only for a window of `previews`, so the report changes neither this pane's saved view nor its history, and the fraction is right should the window turn into a preview pane on the same web view.

## The active range

An edit-in-place page shows its window's frames ([Presenting frames](../specs/edit-in-place.md#presenting-frames)). `previewWorld` carries core's `ACTIVE_RANGE_SCRIPT` on every page web view, a preview's too, because Preview and Edit keep a window's web view and page when its kind flips. Only an edit-in-place page is presented a frame, and `presentPageFrames` sends a page that turned a preview's after it was presented a deactivation, `PagePresentationSeam.deactivateJS`, which also clears its painted ranges with `paint('')`.

`paint()` keeps its string across `deactivate()`, and a preview that shows the same body takes no swap, so without the clear the preview would keep the highlights. The other turn clears too: `syncPreviewWebViews` hands a page that `pagerPaints` records as handed a preview's match string `paint('')` before it forgets the pager's records, since that string can name the body a frame names when another preview of the source keeps that body.

`in_place_frame` reads a frame's presentation and the body it names in one snapshot read, so the rows the page draws are those the frame describes, and the body is the one whose unit tags its range names. Separate reads could straddle a publish.

When the page shows another body than the frame names, one `callAsyncJavaScript` task brings the named body in and presents: `PagePresentationSeam.patchAndPresentJS` when the container keeps the page's body and core answers a patch from it, and `swapAndPresentJS` otherwise. So no frame of the web view shows the new body with nothing active, or the old body with the new range, whose lines can name other units of the old body.

The script reads the scroll position before the patch or the swap and passes it to `present`, or the clamp [The scroll hold](crates-wolf-core-src-markdown-decisions-active-range.md#the-scroll-hold) measures moves the page.

Once a window has a frame, `reloadDirtyPreviews` swaps no body into its page, so a patch or a swap brings in only a body a frame names, in the task that presents that frame. A full load, as after a source switch or a failed swap, loads the newest body, and its finish swaps the named one back in as it presents.

The pass decides that before it reads the body, by `PreviewScrollSeam.swapsInPlace`, so while the newest body leads the frame's, as while typing, each pass copies no body across the bridge for the page and keeps the selection cached for it. The page still holds the body the selection was made in, so the selection Copy reads is still the one the user sees, and it goes where the page's body is patched or swapped, in the script that presents a frame.

`lastPreviewLoads` holds the load the page holds, the present pass's swaps included, so a page that turns a preview's while it shows an older body than the newest loads the newest. Before the window's first frame the page takes the newest body through `PagePresentationSeam.swapJS`, with nothing active.

A wake presents a frame only when its presentation differs from the one the page was last given, `presentedFrames`, which covers a change of the frame, of the rows its range takes, of the cursor and of the pane's focus. `present()` follows the cursor only for a presentation whose `act` differs from that of the one it drew before ([Page rules](../specs/edit-in-place-page.md#page-rules)), so a repeat would move nothing, and the record spares the page drawing the same frame again.

A kind change and a full load drop the record, and a full load's finish presents unconditionally, since no wake may follow the finish.

The match string goes by the same rule. `pagePaints` holds the string each page was last handed, so a wake hands nothing the page holds, and `PagePresentationSeam.paintDue` hands core's string only when it is one and differs. It rides the patch's or the swap's script when one runs, so no frame of the web view shows a new body without its ranges, and goes alone through `paintJS` otherwise.

What the container records as handed to a page, the presentation, the match string, the raw-markup question, the body it keeps and the view asks, goes when the page's kind changes and when a full load replaces the page, `pagePaints`, `rawQuestions`, `pageBodies` and `pageViews` through `forgetPageRecords(win:)`. One rule holds on both front-ends, GNOME's `drop_page_records` included, so the two do not drift.

`pageBodies` holds the body each page last took with its version, by a swap of a frame's body or a patch, and a swap that names no version, as `reloadDirtyPreviews`' are, drops it. A patch the page refuses changes nothing, and `patchSettled(win:)` then drops the kept body and `pageBodyVersions`' entry and presents the window's page again, which swaps, unless a full load is in flight. The reasons, the gap a refusal opens and why a preview's page always swaps are those of GNOME's `held_body` ([The active range](crates-wolf-gnome-src-preview-decisions.md#the-active-range)).

A pane is focused for its presentation when it is the active pane of a key window, by `PagePresentationSeam.isFocused`, the test that hollows a terminal pane's cursor, which the front-end decides for the reason [Terminal panes](crates-wolf-macos-Sources-WolfMacOS-decisions-terminal-panes.md#terminal-panes) gives.

A change of the window's key state brings no wake, so `WolfWindowController`'s `windowDidBecomeKey` and `windowDidResignKey` call the container's `windowKeyChanged()`, which presents the frames. It is one function so that a test reaches what the handlers do offscreen, where no window becomes key and no key notification comes.

The page follows no cursor, and `followDirtyPreviewCursors` follows previews alone. The cursor's line marker sits inside the hidden unit, whose box reads all zeros, and with the follow put back for this kind, a move within a unit scrolled the page to its top.

## The page's grid

While the pane shows its edit-in-place page, its grid is sized in the page's cells, so a raw line wraps at the right edge of the active range's slot and the rows Neovim counts are the rows the page draws ([The pane's grid](../specs/edit-in-place.md#the-panes-grid)). `syncGridSizes` skips such a pane: it would size the grid back to its native cells at every wake, and the page's answer, sent only when it differs from the size last sent, would not come again.

`askPageGrid(win:)` asks the loaded page through `PagePresentationSeam.metricsJS` when a load finishes, and again when the page's shape changes: its web view's size, or the root style it carries, which holds the column cap and the full-width flag. Measured in an offscreen `WKWebView`, a script evaluated straight after a change of its frame reads the new `innerWidth` and `innerHeight`, so the ask waits for nothing. It awaits only the page's `wolfcell`, when `metrics()` answers `null` while the code face loads, since `requestAnimationFrame` never ran there within 2 s.

A move to a block of another size or indent changes the columns and none of the page's shape, so the page posts its grid itself: `PagePresentationSeam.gridScriptJS` posts to `PageGridHandler` at each `wolfgrid` the page logic sends when the columns that fit its slot change, and `pageGridPosted(win:answer:)` takes the answer as an asked one, while the page has loaded and no full load is in flight.

The page sends the event only for a change, so nothing is asked of it at each frame, where an ask after each present would add a call into the page for each frame while typing. The handler's name differs from every other on the content controller, where a duplicate replaces the other handler.

A window's record of its page's grid, `pageGridSizes`, goes when its page stops being an edit-in-place page, by its removal or by turning a preview's, so a page that comes back sends its answer again although it equals the one sent before. The pass that drops it ends with `syncGridSizes()`, which gives the pane its native size in the same wake.

## The page's view

An edit-in-place page's view goes to core as [The slice](../specs/edit-in-place.md#the-slice) says, and a preview's as [The view](../specs/preview-navigation.md#the-view) says. The page's `scroll` reaches the container through its own listener, `PagePresentationSeam.scrollScriptJS`, which posts to `PageScrollHandler` at once. The scroll-state report, `PreviewScrollSeam.stateScriptJS`, waits for an animation frame, which a window never shown never runs.

The script and its handler ride every page web view, as the page logic does. `askPageView(win:)` asks an edit-in-place page `PagePresentationSeam.viewJS` through `pageViews` and a preview's `PagePresentationSeam.pagerViewJS` through `pagerViews`, and nothing of a page whose full load is in flight, whose finish presents and so asks.

A preview's page is handed its pager's presentation by `presentPager(win:in:)` at each wake whose `presentPageFrames` finds it a preview's, and at its load's finish, in a `defer` of `previewDidFinishLoad` so that every branch, a fragment's included, hands it after its own work: the page records the first presentation since its load and runs nothing, and no wake may follow the finish.

The pager's records, `pagerPresentations`, `pagerPaints`, `pagerRawQuestions` and `pagerViews`, are kept apart from the edit-in-place ones for the reasons of GNOME's ([The pager](crates-wolf-gnome-src-preview-decisions.md#the-pager)), and `forgetPagerRecords(win:)` drops them at a full load, at the web view's teardown and at a wake that finds an edit-in-place page.

`presentPager(win:in:)` hands the match string first, through `handPagerPaint(win:to:)`, ahead of the guard that skips an unchanged presentation, with `pageBodyVersions[win]` as the version, for GNOME's reasons ([The pager](crates-wolf-gnome-src-preview-decisions.md#the-pager)).

A present changes the view when it follows the cursor, places a slot or names another range, so each present asks the page its view. No `scroll` event stands in for the follow in a regina worker: in a window never shown there, `window.scrollTo` moves `scrollY` but fires none, and one dispatched on `document` reaches a listener on `window`. The web-view probe command in the class doc of `EditInPlaceScrollTests.swift` printed `[500,0,1]` there, and `[500,1,2]` outside a worker, where the engine fires its own.

A grid answer, asked at a change of the page's shape or posted at a `wolfgrid`, asks the view only when the grid keeps its size, in `pageGridAnswered(win:web:answer:)`. Neovim answers `nvim_ui_try_resize_grid` before it reports the resized grid, and core's input pump goes on to the next event once Neovim answers, so core could read a view sent with a resize against the grid from before it and drop the repeat sent after as equal. The resized grid's refit brings a frame, whose present asks.

That order was measured with a copy of `tools/nvim-probe.lua` whose `--resize` step prints `resize answered` from its request's answer and skips that step's drain, run as `"$nvim" --clean -l probe2.lua "$d" --ui 40x12 --only win_pos,grid_resize,flush --eval 1 --resize 2 40x20 --eval 2 --resize 2 40x8 --eval 3`, with `$nvim` the binary of `//bazel/nvim:nvim_tree` and `$d` a scratch directory. It printed `resize answered` before `grid_resize [2,40,20]` and its `flush`, and the same for `40x8`.

No test tells a resize, whose view the next present asks, from a view asked at once, since the order core reads them in is a race.

`PagePresentationSeam.ViewAsks` keeps at most one ask of a page out, so a scroll gesture sends a bounded stream, and asks once more when the page scrolled, was presented or changed size meanwhile. It drops an answer equal to the last forwarded and keeps that answer across a present, since [The slice request](crates-wolf-core-src-markdown-decisions-active-range.md#the-slice-request) relies on a front-end dropping a repeat so that two session clients never move the slice back and forth.

A kind change and a full load drop it with the page's other records. A pane that shows a preview drops its mode ([Edit in place](../specs/pane-model.md#edit-in-place)), so its window leaves the list `wolf_set_in_place` holds, and Neovim then drops the window's view ([What Neovim holds of the viewport](../specs/edit-in-place.md#what-neovim-holds-of-the-viewport)). The answer last forwarded then no longer says what Neovim holds. A view that the page that comes back forwards again, though equal to the last, goes once, so the slice request's reasoning stands.

The cost is a scroll Neovim makes itself. With the command of [The slice helper](runtime-nvim-decisions-edit-in-place.md#the-slice-helper), its `--only` set to `wolf_refit,flush` and its `wolf_show_slice` steps replaced by `--ex 'lua wolf_show_slice(1000, vim.b.changedtick, 3, 45, 20, 22, 29)' --eval 'winsaveview()' --ex 'exe "normal! \<C-e>"' --eval 'winsaveview()'`, the refit after Neovim's own `<C-e>` moved the anchor from 20 to 21 with `act` staying 1. The page follows nothing, so its view stays as it was, and core asks no slice for it.

## The raw-markup question

`handRawQuestion(win:question:preview:to:)` hands a page core's question about its raw-markup blocks through `PagePresentationSeam.readJS`, with `pageBodyVersions[win]` as the version: `presentPager(win:in:)` after `handPagerPaint(win:to:)`, and `presentPageFrame` after its step. It goes after the present and the paint for GNOME's reasons ([The raw-markup question](crates-wolf-gnome-src-preview-decisions.md#the-raw-markup-question)).

The container keeps a record of each kind, `rawQuestions` and `pagerRawQuestions`, because `syncPreviewWebViews` forgets a preview page's edit-in-place records at every wake, and a wake that finds an edit-in-place page its pager records. One record cleared by both forgetters would hand `read()` again, and the page would repaint, at every wake. A refused patch clears `rawQuestions` as well, since the question went with the refused body, and a restart clears both.

## A press on the page

A press on an edit-in-place page goes to core as [Clicks](../specs/edit-in-place.md#clicks) says. The web view takes every AppKit mouse event over the page, so, as for the click's focus, a capture-phase listener in the page, `PagePresentationSeam.mouseScriptJS`, posts each press, drag and release of the primary button to `PageMouseHandler` at once. `pageMouse(win:_:)` asks the page `hit()` at the event's point and hands core the answer unread. The script and its handler ride every page web view, as the page logic does, and a preview's page asks nothing.

`PagePresentationSeam.HitAsks` keeps one ask out and holds what comes meanwhile, a drag in the place of a drag that waits last, since `hit()` on rendered text takes longer the longer the page ([What `hit()` costs](edit-in-place-measurements-clicks.md#what-hit-costs)). Asked one by one, the drags over a long page would queue faster than it answers, and the release would reach core long after the button rose. No press or release is dropped, since core's gesture needs both.

The container asks every drag, not only those of a gesture pressed on a cell: it reads no answer, and core tells the page's own selection from a click by a drag after a press on rendered text.

The script posts no drag at the point it last posted, the rule of GNOME's `PAGE_MOUSE_JS` for the reason [its note](crates-wolf-gnome-src-preview-decisions.md#a-press-on-an-edit-in-place-page) gives, since a seam that ports a wolf-gnome counterpart keeps its rule ([`WolfKeyMap`'s conventions](../crates/wolf-macos/Sources/WolfKeyMap/README.md#conventions)).

A drag that starts on rendered text is the web view's. WebKit makes the page's selection, which `PreviewCopySeam.selectionScriptJS` pushes and Copy reads through `activePaneSelection`, and core makes no click of a press a drag followed. A press on the slot's rows starts none, since the page logic cancels it ([The rows](../specs/edit-in-place-page.md#the-rows)).

## The skipped grid

The pane's grid is skipped while the page covers it, proved as a preview's is: `isGridOccluded` samples `previewOccluder(forWin:)`, which reads `previewWebViews[win]`, and `PaneOcclusion` decides with its tolerance of zero ([why](crates/wolf-macos/Sources/WolfKeyMap/PaneOcclusion.swift.md#why-the-tolerance-is-zero)). The proof samples the web view whatever page it holds, so it needs nothing of its own for this kind.

## A cell of the page

The page draws the pane's rows in its own cells, `anchor + row` page cells below the slot's top, so a place computed from the native cells and the pane's grid origin can be pages away from the cell the user sees. So a completion popup anchored to a cell of such a pane's grid asks the page for the cell's box, through `PagePresentationSeam.cellJS` in `previewWorld`, where the page logic lives, takes it in the web view's points, the page's CSS pixels times its `pageZoom`, and adds the web view's frame origin. The popup draws above the page, which sits below `overlayFloor`.

The answer is asynchronous. Until it arrives, the popup stays where the last answer for the same cell put it, so typing that keeps the anchor, as filtering the menu does, moves nothing. With no answer yet for a new cell it is hidden rather than placed at a guess. A failed ask is taken as an answer of none, which hides the popup, even under the cell the last answer placed it at, until a later ask answers a box.

Each ask raises a token and only the latest ask's answer is taken, because an earlier answer may name a cell of a frame the page has since replaced. A web view runs scripts in the order given, so an ask sent after a present reads the page that present drew. A cell's box moves only when its anchor changes, the page is presented a frame or scrolled, or its zoom changes, so those are the asks, and a `null` answer sets off no other.

A box scrolled out of the view places the popup as under a cell on the view's nearest row, clamping only the vertical axis, since a page does not scroll sideways. A popup anchored to a cell of a plain grid keeps its place above the command line at the editor's left edge, by `pumAnchorX`.

## Present limitations

- A scroll Neovim makes itself through a unit taller than the viewport, as Neovim's own `<C-e>` run through `:normal!` does, can leave rows at an edge of the viewport empty until the page scrolls ([The page's view](#the-pages-view)).
- Copy takes the page's rendered drag selection when it holds one, as in a preview, and otherwise Neovim's Visual selection. Rendered text is copied, not source.
- An input method does not compose, as in every editor pane ([Text input](crates-wolf-macos-Sources-WolfMacOS-decisions.md#text-input)), and `firstRect(forCharacterRange:)` answers `.zero` outside a terminal pane, so a candidate window anchors nowhere.
- A scroll over the page dismisses no message toast, since the view it sends core is no input that dismisses one (`InputEvent::is_toast_dismissing`).
- A link's fragment into another file is dropped.
- Keys typed between a click on the page and its focus message reach the page, and those typed after it but before the answer of the press's `hit()` reach Neovim before the press.
