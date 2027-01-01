# wolf-gnome/src/preview decisions

Last verified at commit `18aeac9940654a279985621d05dd73a77452768e`.

The rationale behind the decisions of [`crates/wolf-gnome/src/preview/README.md`](../crates/wolf-gnome/src/preview/README.md). [Following a link in the preview](wolf-gnome/following-a-link-in-the-preview.md) is a part of it. Those of `src/` itself are in [the decisions of wolf-gnome's `src/`](crates-wolf-gnome-src-decisions.md).

## The preview's content width

A page's web view, a preview's or an edit-in-place pane's, spans its pane below the statusbar strip, through its margins on the host overlay, and the page caps its own content. A view framed to the capped grid rect puts the page's scrollbar beside the content and leaves the margins and padding gutters to the drawing area, dead to the wheel.

The page instead carries an inline style on its root element, [`preview_width.rs`](../crates/wolf-gnome/src/preview/preview_width.rs)'s: the pane padding, plus a `max-width` of the column cap centred by auto side margins unless the source is full width, under the same `pane_cap` an editor's grid takes.

The style goes on `<html>`, never `<body>`, because `base.css` owns the body's box: its zero padding is what the first-block margin rules and the baseline grid rest on. Every full load carries it in the `<html>` tag of the page core composes around the body, so a load never paints uncapped, and a script sets it on each change and once more at the last load's finish, which lands a change made while the full load was in flight. It stays out of a theme's head, so the in-place body swap stays sound.

The view reaches its pane's edges with no band kept clear for a divider, because a `gtk::Paned` handle is a widget of its own, allocated between the two children. The statusbar strip stays chrome rather than a margin: GTK has no public way to hand a scroll event to a WebKitGTK view, and a `scrollBy` script cannot reproduce WebKit's own wheel and kinetic scrolling. Content wider than the cap, such as a wide table, spills into the right margin, and scrolled content passes under the top padding gutter up to the strip.

## A page at its tab's font scale

A page in Traditional or Modern is drawn at its tab's font scale through its web view's zoom level, which `page_zoom` gives for the pane's theme, as macOS draws it through `pageZoom` ([A page follows the editor's cells](crates-wolf-macos-Sources-WolfMacOS-decisions-page-cells.md#a-page-follows-the-editors-cells)). Under the zoom level every length the page reads stays its CSS pixels, which the view draws that many times as large, a picture included, so the page logic is unchanged ([measured](page-zoom-measurements-gnome.md#a-zoom-change-on-a-loaded-page)).

Only what crosses between the page and its view converts. The root style's padding and `max-width` are the view's pixels over the zoom, so the content column stays the editor's capped columns wide on the screen, and the box `CellAnchor` takes is the page's answer times the zoom the view stood at when asked. A press needs neither, since the page posts its event's point in its CSS pixels, which `hit()` takes, and the scroll, its record and the views are fractions and counts the page reads in its own pixels.

`apply_page_zoom` sets the zoom level before each root style, on every wake and at a font size change, so the style is over the zoom the view stands at, and a view made on a wake takes its zoom before its first load. The zoom follows the pane's theme at the wake that brings it, as the cells do, so while the scale is not 1 a theme change between Manuscript and another draws the page the pane still shows at the new zoom until the new theme's page replaces it.

The page's scrollbar is WebKitGTK's overlay indicator, which keeps its width at a zoom and takes none from the page, and the root fits the view's width over the zoom, so no sideways scrollbar shows. A display's own scale turns the view's pixels into device pixels and moves no CSS pixel against them, so nothing converts by it ([measured](page-zoom-measurements-gnome.md#a-display-scaled-by-its-compositor)).

Under a zoom below 1, WebKitGTK computes a text set at 9 CSS pixels or more at no less than 9 of the view's pixels and leaves its line height at the scale, where `WKWebView` keeps every size. No setting of its API moves that floor, so a page takes it, as [Font size](../specs/preview.md#font-size) says ([measured](page-zoom-measurements-gnome.md#the-text-floor)).

## Following a link in the preview

Every link clicked in a preview is cancelled and acted on out of band, every other navigation the pane did not issue is cancelled, and a link reaches the launcher only for an allowed scheme and a user's click. [Following a link in the preview](wolf-gnome/following-a-link-in-the-preview.md) records the decision handler, the gesture GNOME requires and the base URI.

## One hosting for both kinds of page

A preview pane and an edit pane that edits in place differ in where their document comes from and in what the keyboard and the commands do, not in how a page reaches its web view. A second hosting would copy the view's creation, its navigation policy, its image scheme, its body loads, its width and its colours, and [Preview trust](../specs/preview-trust.md) would then hold for one copy only. So `page_host::hosted_page` turns a window's two snapshot entries into one `HostedPage`, every reader in the pane view reads that one value, and a behaviour that differs by kind asks `PageKind`.

GTK needs no keyboard answer, which [`PageHostSeam.swift`](../crates/wolf-macos/Sources/WolfKeyMap/PageHostSeam.swift) carries: this front-end's keys are window-global, and a page's web view never takes focus, so every key reaches Neovim over either kind of page.

The page covers its pane below the statusbar strip, so a wheel or a press over the page is WebKit's. Over the strip the drawing area's controllers would forward to Neovim: a wheel would scroll the hidden grid and move its cursor, and a primary press would place the cursor at the grid's first row, though only a click on the page places this pane's cursor. So an edit-in-place pane's area forwards no press, drag or wheel, and a press there only focuses the pane.

The page reports its scroll to core as a preview's does, and core keeps it, but core's capture saves a scroll only for a preview window, and the pane's history records none for an edit entry. An edit-in-place pane's saved view is its cursor and top line, as any edit pane's.

## The active range

An edit-in-place page shares the page logic with macOS, and core builds what it draws, so `page_presentation.rs` holds only when a page is presented, the scripts, and the rules of a menu anchored to a cell of the page ([A cell of the page](crates-wolf-gnome-src-pane_view-decisions.md#a-cell-of-the-page)). A frame's lines number the units of the body it names ([A frame names its body](wolf-core/preview.md#a-frame-names-its-body)), so once a window has a frame its page takes no other body: the newest body's tags could hide the wrong blocks under the frame's range.

A page shows another body than the frame names, or is presented, in one script that reads the scroll, patches or swaps the body in, then presents with that position, all in one JavaScript task. No frame of the web view then shows the old body under the new range or the new body with nothing active, and the clamp [The scroll hold](crates-wolf-core-src-markdown-decisions-active-range.md#the-scroll-hold) measures does not move the page.

What the pane records as presented is what the page holds, so a wake sends nothing the page already shows. So nothing is presented while a full load is in flight, and the last load's finish presents unconditionally, since no wake may follow.

The match string goes by the same rule. `page_paint` holds the string the page was last handed, so a wake hands nothing the page holds, and `page_presentation::paint_due` hands core's string only when it is one and differs. It rides the present's, the patch's or the swap's script, so no frame of the web view shows a new body without its ranges, and goes alone otherwise, outside the active-range log.

What the pane records as handed to a page, the presentation, the match string, the raw-markup question, the body it keeps and the view asks, goes with the web view, when the page's kind changes and when a full load replaces the page, all through `PaneWidgets::drop_page_records`. One rule holds on both front-ends, macOS's `forgetPageRecords(win:)` included, so the two do not drift.

A frame's body comes by core's patch from `PaneWidgets::held_body`, the body the page last took with its version, so a typed character costs the page its paragraph rather than a parse and a layout of the whole body ([Presenting frames](../specs/edit-in-place.md#presenting-frames)). A swap that names no version clears it, and a full load leaves none, so the first frame after either swaps: one swap per load costs less than a patch the page must refuse and a second script.

A patch the page refuses changes nothing, and `evaluate_patch`'s callback then presents the frame again through `present_refused_page`, which swaps, since the page holds a body the pane did not count. It sends nothing while a full load is in flight, as `present_page_frames` does, since that load drops the kept body and its finish presents the frame. Until that swap lands, a `present()` the pane sends draws the newer body's presentation on the older one. Only a document whose markup nests a part, or a record gone wrong, opens that gap.

A preview's page always swaps, and so does an edit-in-place page before its window's first frame, which exists only until the first refit. No typed character waits behind a preview's swap, since its page draws no row of an active range, where a framed page's typed rows wait behind a swap in the same page.

WebKitGTK reports nothing of a full load that another supersedes before its `Started`, and cancels one that has started, which reports a `load-failed` of `NetworkError::Cancelled` and then its `Finished` before the next load starts. [`preview_loads.rs`](../crates/wolf-gnome/tests/smoke_headless/preview_loads.rs)'s smokes measure both with `nix develop --command cargo test -p wolf-gnome --test smoke_headless -- preview_loads::`. So neither a flag nor a count of loads tells the last load's finish: a flag clears at the outgoing page's finish, and a count waits on one that never comes.

A scratch page without core's `data:` fonts is not cancelled: it runs on to its `Finished` with no `load-failed`, so a probe of this loads core's page. Either way the outgoing load's `Finished` comes before the next `Started`, which is all `FullLoad` reads, so the pane connects no `load-failed` handler.

A view therefore holds `preview_ui::FullLoad`, which ends the full load in flight only at a `Finished` after the `Started` of the last load handed to it, and the pane acts on no other finish: none presents to the outgoing page or spends a waiting fragment or scroll on it. The last finish takes no saved scroll for an edit-in-place page, whose saved view is its cursor and top line.

Beside it the view holds `preview_ui::LoadInFlight`, the full load handed and not yet finished, which holds back each pushed body until that finish, issues again a load a refused navigation cancelled, and is dropped when the web process ends ([measured](preview-typing-path.md#gnome)).

The two trackers answer different questions: `FullLoad` which finish is the last load's, `LoadInFlight` whether the view may take a body. They agree on which finish is the last load's, because `load_preview_document` hands each load to both, a reissue included, and `LoadInFlight::finish` runs only at a finish `FullLoad` takes as the last. A refused navigation reaches `LoadInFlight` alone. A web-process end reaches both, since the ended process sends the load in flight no `Finished` that either could take.

GNOME's plain grid draws no hollow cursor, so the focus a presentation carries is the test the terminal cursor takes, the active pane of the focused window. A window's activation change brings no wake, so the pane presents each page again when that focus changes.

Every page web view carries `ACTIVE_RANGE_SCRIPT`, a preview's too, because Preview and Edit over an in-place pane keep the view and its page. A page that becomes a preview's is sent a deactivation, `DEACTIVATE_JS`, which also clears its painted ranges with `paint('')`, and a page that becomes an edit-in-place page is presented its frame and asked its grid, with no reload. `paint()` keeps its string across `deactivate()`, and a preview that shows the same body takes no swap, so without the clear the preview would keep the highlights.

The other turn clears too: a page that was handed a preview's match string is handed `paint('')` before it is presented as an edit-in-place page, since that string can name the body a frame names when another preview of the source keeps that body.

## The page's grid

The rows are drawn at [the page's cell](crates-wolf-core-src-markdown-decisions-active-range.md#the-pages-cell), so Neovim must wrap a line where the active range's slot ends. GTK 4 emits no signal when an overlay child's allocation changes, so `PAGE_GRID_JS` posts `metrics()`'s columns and rows on the page's `resize`, as the page pushes its scroll, and the pane asks for the same report after a load and after it sends a changed root style, which a full-width flip and a font-size change both are.

A change of the view's zoom level fires the page's `resize` too ([measured](page-zoom-measurements-gnome.md#a-zoom-change-on-a-loaded-page)), so it needs no ask of its own.

A move to a block of another size or indent changes the columns and neither the page's size nor its root style, so `PAGE_GRID_JS` also reports at each `wolfgrid`, which the page logic sends when the columns that fit its slot change. The page sends the event only for a change, so nothing is asked of it at each frame.

A pane keeps one record of the size it last sent Neovim, whichever cells gave it, and the native resize sends nothing while the pane shows an edit-in-place page. So a flip to the plain grid sends the native size, because it differs from the page's, and a returning page sends its answer, because it differs from the native size. The geometry seam's readiness compares Neovim's grid with that same record.

## The page's view

The pane asks a page its view, an edit-in-place page's and a preview's, from the scroll report every page carries, `preview_ui::SCROLL_REPORT_JS`, which posts at most once per animation frame while the page scrolls, so the page carries no listener of its own for it. macOS needs one because its tests' windows are never shown and run no animation frame ([The page's view](crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#the-pages-view)), and under `cage` frames run ([The web-view probe](../tools/README.md#the-web-view-probe)).

A grid answer that sends Neovim a resize asks nothing, whether a `resize`, a `wolfgrid` or the pane's ask brought it, since core could read a view sent with it against the grid from before it, by the order of a resize and its grid that the macOS note measures. The resized grid's refit brings a frame, whose present asks. Nothing is asked of a page whose full load is in flight, since the last load's finish presents, and so asks.

`page_presentation::ViewAsks` keeps one ask of a page out and asks once more when another was wanted meanwhile, so a scroll gesture sends a bounded stream rather than an ask for each report. It drops an answer equal to the last forwarded, which [The slice request](crates-wolf-core-src-markdown-decisions-active-range.md#the-slice-request) relies on so that two session clients never move the slice back and forth. A view that a page that comes back forwards again, though equal to the last, goes once, so that reasoning stands.

The record goes with the web view, and also at a kind change and at a full load, with the page's other records. A pane that shows a preview drops its mode ([Edit in place](../specs/pane-model.md#edit-in-place)), so its window leaves the list `wolf_set_in_place` holds, and Neovim then drops the window's view ([What Neovim holds of the viewport](../specs/edit-in-place.md#what-neovim-holds-of-the-viewport)). The answer last forwarded then no longer says what Neovim holds. An answer that arrives once the page is a preview's is taken as none, so nothing is forwarded for it.

## The pager

A preview's page runs its scratch's keys and follows its cursor through `window.__wolfPager`, which `ACTIVE_RANGE_SCRIPT` defines beside the edit-in-place page logic, so every page web view carries it. Core publishes a window's pager entry at each report of `init.lua`'s and not at a flush, since a key that changes nothing on Neovim's screen brings none, so the pane hands the presentation at the wake that report brings ([The cursor and the page](../specs/preview-navigation.md#the-cursor-and-the-page)).

The page's first `present()` since its load records the presentation and runs nothing, so the keys a later one carries count from it. So the last load's finish hands the presentation in every branch it takes for a preview, a fragment's included, since no wake may follow the finish, and a full load drops what the pane recorded as handed.

The pane keeps `pager_handed` and `pager_asks` apart from the edit-in-place records, because a page's kind flips with its web view kept. Each kind's ask answers into its own record, so an answer to an ask of the other kind, once the page has flipped, is taken as none there and holds no ask of the new kind back. A wake that finds an edit-in-place page drops the pager's records, so a preview's page that comes back is handed its presentation again although it equals the one handed before.

A preview's match string is handed as `__wolfPager.paint(s, v)`, from the snapshot read that builds the presentation and ahead of the check that skips an unchanged presentation, since the string changes while the presentation stands. The pane hands it whenever the string or `loaded.body_version` differs from the pair in `pager_paint`, and while core answers none it hands the string it last handed with the new version, so the page's `shown` follows the body it shows.

No rule holds the string to the script that brings its body, as an edit-in-place page's rides its present: a preview's body arrives by core's preview patch, which keeps a node only for a block the edit left alone (`markdown.rs`'s `PREVIEW_PATCH_JS` doc), so a frame between the patch and the paint shows no highlight on changed text.

## The raw-markup question

A page counts a raw-markup block's text by the latest question it was handed, and only while that question names the version of the body it shows, which `read(q, v)` takes from `v` ([What the page counts](../specs/raw-markup-text.md#what-the-page-counts)). So the pane hands the question after the pass's present and paint, with the version of the body the page then holds: `loaded.body_version` for a preview's page, and the frame's body version for an edit-in-place page once its step is handed. Handed before them, the page would take a body it has not yet received for the one it shows.

The pane keeps a record of each kind, `raw_handed` and `pager_raw_handed`, because each wake drops the other kind's records: a preview's page drops the edit-in-place records, and a wake that finds an edit-in-place page drops the pager's. One record dropped by both would hand `read()` again, and the page would repaint, at every wake. `present_refused_page` drops `raw_handed` as well, since the question went with a body the page refused, and the swap after it brings that body again.

## A press on an edit-in-place page

The page's own script, `PAGE_MOUSE_JS`, posts each press, drag and release, as macOS's does ([A press on the page](crates-wolf-macos-Sources-WolfMacOS-decisions-edit-in-place.md#a-press-on-the-page)), since no gesture of the pane sees a drag or a release over the page ([A press on the page](crates-wolf-gnome-src-pane_view-decisions.md#a-press-on-the-page)).

It posts each in the viewport's coordinates, which `hit()` takes: under `cage` the page read each press at the point of the view the pane's gesture saw ([measurement](edit-in-place-measurements-clicks.md#webkitgtks-pointer-events)), and under a zoom level at that point over the zoom ([measured](page-zoom-measurements-gnome.md#a-press-under-a-zoom)).

`HitAsks` keeps one ask of `hit()` out and holds what comes meanwhile, a drag in the place of a drag that waits last, for the reason macOS's note gives. Its asks go with the view alone, as macOS's do, and the pane asks every drag, since it reads no answer and core alone tells the page's own selection from a click.

The script posts no drag at the point it last posted. After a press that focuses its pane, WebKitGTK sends the page moves at the press's own point with the button held, and core would take a press on rendered text that a drag followed for the page's selection, so a click that activates a pane would place no cursor ([measurement](edit-in-place-measurements-clicks.md#a-press-that-focuses-the-pane)).

A drag that starts on rendered text is left to WebKit, which makes the page's selection, and core makes no click of a press a drag followed. No Copy on this front-end reads that selection ([Present limitations](wolf-gnome/present-limitations.md)). A press on the slot's rows starts no selection, since the page logic cancels it: under `cage` a drag from a cancelled press selected nothing where it crossed rendered text, and one from an uncancelled press selected that text ([measurement](edit-in-place-measurements-clicks.md#webkitgtks-pointer-events)).

WebKitGTK raises a navigation for a link clicked with Alt held, its `modifiers()` carrying `GDK_ALT_MASK`, as the same measurement shows. So `on_preview_link` acts on no such link of an edit-in-place page, `PageKind::follows_link`'s answer, whose press went to core and puts the cursor inside the link.

## Following the cursor

No GNOME page follows its source's editor cursor: a preview's page follows its scratch's cursor alone ([The pager](#the-pager)) and keeps its own scroll ([Present limitations](wolf-gnome/present-limitations.md)).

An edit-in-place page is presented its frames and scrolls only as [Page rules](../specs/edit-in-place-page.md#page-rules) says; the cursor's line marker sits inside the hidden active range, whose box reads all zeros, so a follow would scroll the page away from the slot. On macOS, a follow put back for this kind scrolled the page to its top. So no follow script follows a body swap, as macOS's `__wolfUpdate` does for a preview.

## The active-range log

A reading answered by the script that changes a page's active range shows the page at a moment no script a smoke sends can hit, and the cage log is an observable the smokes already accept. So with `WOLF_ACTIVE_RANGE_LOG` set, read once with `WOLF_GEOMETRY_LOG`'s grammar, each script that changes a page's active range also answers a reading of the page, and the pane writes it to stderr, tagged with what sent it: `present`, `swap-present`, `patch-present`, `patch-refused`, `swap` or `deactivate`. The edit-in-place frame smokes read those lines.

A smoke reads a page at other moments through the test-only page-script action, `coordinator::SMOKE_PAGE_SCRIPT_ACTION`.

Each placement of a completion popup anchored to a grid cell writes a `wolf-menu:` line too, holding where the popup went, where the grid's own cells put its cell, the view's bounds and the page's last answer with a reading, which `edit_in_place_menu.rs` reads. Each press, drag and release writes a `wolf-page-mouse:` line with the page's answer, which `edit_in_place_click.rs` reads. With the log unset, nothing is read and the scripts are the bare ones.

Each view an edit-in-place page answers that its pane forwards to core writes a `wolf-page-view:` line, which `edit_in_place_view.rs` counts, and a preview's a `wolf-pager-view:` line, so that reader takes no preview's view for an edit-in-place one. Each match string handed a preview's page writes a `wolf-pager-paint:` line, which `preview_search.rs` reads for a preview that is not the active pane, since the page-script action reads only the active pane's page.

## A clicked local file in an edit-in-place page

A link to a local file takes, by [Preview trust §4](../specs/preview-trust.md#4-following-a-clicked-link), the fate a file core declines to preview takes, which on GNOME is a refusal. Asking core's `preview_file` would repoint the pane at a preview of the file, making the edit pane a preview pane and dropping its mode. So the page refuses the link before any call, with `preview_link::IN_PLACE_LINKED_FILE_REFUSAL`, where macOS opens the file in the pane.
