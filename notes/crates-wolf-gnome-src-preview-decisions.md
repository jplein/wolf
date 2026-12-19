# wolf-gnome/src/preview decisions

Last verified at commit `0e46b6c15af7a970f52cee8aaf101b4d518d71db`.

The rationale behind the decisions of [`crates/wolf-gnome/src/preview/README.md`](../crates/wolf-gnome/src/preview/README.md). [Following a link in the preview](wolf-gnome/following-a-link-in-the-preview.md) is a part of it. Those of `src/` itself are in [the decisions of wolf-gnome's `src/`](crates-wolf-gnome-src-decisions.md).

## The preview's content width

A page's web view, a preview's or an edit-in-place pane's, spans its pane below the statusbar strip, through its margins on the host overlay, and the page caps its own content. A view framed to the capped grid rect puts the page's scrollbar beside the content and leaves the margins and padding gutters to the drawing area, dead to the wheel.

The page instead carries an inline style on its root element, [`preview_width.rs`](../crates/wolf-gnome/src/preview/preview_width.rs)'s: the pane padding, plus a `max-width` of the column cap centred by auto side margins unless the source is full width, under the same `pane_cap` an editor's grid takes.

The style goes on `<html>`, never `<body>`, because `base.css` owns the body's box: its zero padding is what the first-block margin rules and the baseline grid rest on. Every full load carries it in the `<html>` tag of the page core composes around the body, so a load never paints uncapped, and a script sets it on each change and once more after each finished load, which lands a change made while that load was in flight. It stays out of the head every page shares, so the in-place body swap stays sound.

The view reaches its pane's edges with no band kept clear for a divider, because a `gtk::Paned` handle is a widget of its own, allocated between the two children. The statusbar strip stays chrome rather than a margin: GTK has no public way to hand a scroll event to a WebKitGTK view, and a `scrollBy` script cannot reproduce WebKit's own wheel and kinetic scrolling. Content wider than the cap, such as a wide table, spills into the right margin, and scrolled content passes under the top padding gutter up to the strip.

## Following a link in the preview

Every link clicked in a preview is cancelled and acted on out of band, every other navigation the pane did not issue is cancelled, and a link reaches the launcher only for an allowed scheme and a user's click. [Following a link in the preview](wolf-gnome/following-a-link-in-the-preview.md) records the decision handler, the gesture GNOME requires and the base URI.

## One hosting for both kinds of page

A preview pane and an edit pane that edits in place differ in where their document comes from and in what the keyboard and the commands do, not in how a page reaches its web view. A second hosting would copy the view's creation, its navigation policy, its image scheme, its body loads, its width and its colours, and [Preview trust](../specs/preview-trust.md) would then hold for one copy only. So `page_host::hosted_page` turns a window's two snapshot entries into one `HostedPage`, every reader in the pane view reads that one value, and a behaviour that differs by kind asks `PageKind`.

GTK needs no keyboard answer, which [`PageHostSeam.swift`](../crates/wolf-macos/Sources/WolfKeyMap/PageHostSeam.swift) carries: this front-end's keys are window-global, and a page's web view never takes focus, so every key reaches Neovim over either kind of page.

The page covers its pane below the statusbar strip, so a wheel or a press over the page is WebKit's. Over the strip the drawing area's controllers would forward to Neovim: a wheel would scroll the hidden grid and move its cursor, and a primary press would place the cursor at the grid's first row, though no click places this pane's cursor. So an edit-in-place pane's area forwards no press, drag or wheel, and a press there only focuses the pane. macOS forwards a press on that strip, so the two front-ends differ there.

The page reports its scroll to core as a preview's does, and core keeps it, but core's capture saves a scroll only for a preview window, and the pane's history records none for an edit entry. An edit-in-place pane's saved view is its cursor and top line, as any edit pane's.

## The active range

An edit-in-place page shows its cursor's unit as its active range, as macOS's does, and the two front-ends share the lookup, core's `markdown::unit_at_line`, and the page logic, so `page_activation.rs` holds only the slot's height and the scripts. The page follows no cursor: the cursor's line marker sits inside the hidden unit, whose box reads all zeros, so a follow scrolls the page away from the slot. On macOS, a follow put back for this kind scrolled the page to its top. It scrolls only as [Page rules](../specs/markdown-stylesheet.md#page-rules) says.

The unit is looked up in the table of the body the view's page shows, kept per view as each body is swapped in or loaded, never in the latest body core published. The page's tags are that body's, and a cursor line from newer text, looked up in a newer table, would name a range the page's tags do not match until the body arrives, such as one that spans two of its units.

A page is sent its activation only when it differs from the one it was last sent. `activate` scrolls whenever the slot is not wholly in view, so sending the same unit again, as on a move within it, would pull the page back to the slot after the user scrolled away, and scrolling never changes the active range.

A body swap reads the scroll, swaps, then reapplies with that position and activates, all in one JavaScript task, so no frame shows the new body with nothing active and the clamp [The scroll hold](crates-wolf-core-src-markdown-decisions.md#the-scroll-hold) measures does not move the page. A full load records the activation its finish applies, so no wake sends it to the page being replaced, and its finish sends it unconditionally, since no wake may follow. That finish takes no saved scroll: an edit-in-place pane's saved view is its cursor and top line.

Every page web view carries `ACTIVE_RANGE_SCRIPT`, a preview's too, because Preview and Edit over an in-place pane keep the view and its page. A page that becomes a preview's is sent a deactivation, and a page that becomes an edit-in-place page is sent its unit, with no reload.

## The active-range log

No GNOME test can read a live page's DOM, and the cage log is an observable the smokes already accept. So with `WOLF_ACTIVE_RANGE_LOG` set, read once with `WOLF_GEOMETRY_LOG`'s grammar, each script that changes a page's active range also answers a reading of the page, and the pane writes it to stderr, tagged with what sent it: a load's finish, a move, a swap or a deactivation. The active-range smoke reads those lines. With it unset, nothing is read and the scripts are the bare ones.

## A clicked local file in an edit-in-place page

A link to a local file takes, by [Preview trust §4](../specs/preview-trust.md#4-following-a-clicked-link), the fate a file core declines to preview takes, which on GNOME is a refusal. Asking core's `preview_file` would repoint the pane at a preview of the file, making the edit pane a preview pane and dropping its mode. So the page refuses the link before any call, with `preview_link::IN_PLACE_LINKED_FILE_REFUSAL`, where macOS opens the file in the pane.
