# Following a link in the preview

Last verified at commit `e039e7cd4174b688dffc89951892aece6043ded8`.

A part of [the decisions of wolf-gnome's `src/preview/`](../crates-wolf-gnome-src-preview-decisions.md).

Every link a user clicks inside a preview is cancelled, and so is every other navigation the pane did not issue ([Preview trust](../../specs/preview-trust.md#3-navigation)). The `decide-policy` handler answers a click with `ignore()`, acts out of band — repointing the pane through core, scrolling to an anchor, handing an `http`, `https` or `mailto` link a user gesture caused to the platform launcher, or refusing it with its reason in the message toast — and returns `true`.

An edit-in-place page acts on no link clicked with Alt held, whose press went to core ([why](../crates-wolf-gnome-src-preview-decisions.md#a-press-on-an-edit-in-place-page)).

The decision is answered before anything else runs, because `preview_file` is a blocking RPC and holding WebKit's signal emission open for a whole timeout budget would freeze the frame.

**The return value is a true-handled accumulator, and inverting it fails silently in both directions.** `true` says this handler answered the decision; `false` says the default handler decides, which for a navigation calls `use_()`. Returning `true` unconditionally never answers the initial load's own decision and leaves the preview permanently blank. Returning `false` after `ignore()` lets the default handler answer a decision already answered: the first answer still wins, and the code stops saying what it decided.

The decision-type check ahead of the downcast is not redundant: a `NewWindowAction` decision is the same class, so a downcast-only filter would treat a `target="_blank"` as an in-page navigation. That decision is left to the default handler, whose `create` signal nothing connects, so no window opens.

Any other navigation goes through only when `preview_ui::AppLoads` admits it. The pane's own `load_html` arrives as `NavigationType::Other` with its base URI, which tells it from a meta refresh to another URI, also `Other`; one to the document itself arrives as `Reload`, measured on WebKitGTK 2.54.1.

**The launch policy is core's, and where GNOME diverges it launches less.** Which schemes reach the launcher and which `file:` or `wolf-preview:` hosts name a local file are [Preview trust §4](../../specs/preview-trust.md#4-following-a-clicked-link)'s rules, which core's `wolf_core::preview::link::classify` applies for both front-ends ([Link classification](../wolf-core/preview.md#link-classification)).

GNOME still refuses a `file:` link core declines to preview, saying why in the message toast, where macOS edits a text file in the clicked pane or reveals anything else in Finder. The desktop's default handler can start an arbitrary process, and a refusal is the reversible end of that decision; a launch is not.

**A launch needs a user gesture, and the app's own script would forge one.** Core's `link::require_gesture`, which the pane applies after `classify`, refuses an `OpenExternally` whose navigation reports no `is_user_gesture()`. On WebKitGTK 2.54.1 under `cage`, a real pointer click reports a gesture. With `enable-javascript-markup` off, a document's `<script>` click and `<img onerror>` click raise no navigation at all, and with markup on each raises a `LinkClicked` with no gesture.

A click the app itself makes through `evaluate_javascript` reports a gesture, so no app script may click a link. macOS's public `WKNavigationAction` reports no gesture, which is why only GNOME applies the check.

**No smoke observes a launch.** Under `cage`, `gtk::UriLauncher` does nothing observable ([why](present-limitations.md)), and on a developer's host a smoke clicking an `https:` link would open their browser. The refused-link smoke clicks an `ssh:` link instead and reads the refusal.

**The base URI names the source file, never its directory, and carries no trailing slash** — `wolf-preview:///home/u/proj/alpha.md`, percent-encoded by core's `link::base_uri_for`. Relative-reference resolution replaces the last segment, so a `beta.md` in the document answers `wolf-preview:///home/u/proj/beta.md`. Both trailing-slash mistakes fail quietly rather than loudly: a slash after the filename resolves one level too deep, and naming the directory without one resolves against its parent.

**The page has no file origin.** Its base is a `wolf-preview:` URI, so a relative `![](img.png)` reaches the scheme's handler, which asks core for the image, and core serves it only from the preview's root under its guard ([Preview trust §5](../../specs/preview-trust.md#5-the-image-url-scheme)). A raw HTML `<img>` naming a `file:` URI, which `wolf_core::markdown` passes through, loads nothing under that base, as `preview_images_load_through_the_scheme_under_cage` measures ([why](../wolf-core/preview.md#the-image-root-and-its-guard)).

The handler is registered once, on the default `WebContext`, when the first preview view is made, and finds the requesting view's pane through a per-thread registry that `sync_preview_view` keeps. `load_preview_document`'s doc comment in [`src/pane_view/preview.rs`](../../crates/wolf-gnome/src/pane_view/preview.rs) carries the termination hazard `load_html`'s API documentation warns of, the method that measures it, and that method's reading, which is of an unsandboxed web process under a `file:` base.

**A source switch needs a full load.** Every page of a theme shares the one head core builds for it, so nothing in a body swap tells one file from another. `preview_ui::document_update` forces the full load, keyed on the source bufnr; without it a linked file's body lands in a page whose base URI still names the previous file.

The same rule forces a full load whenever a cross-file fragment is waiting, and that coupling is the whole mechanism: `load-changed`/`Finished` fires for a real `load_html` and never for a body swap, so the scroll would otherwise have no edge to fire on. A successful repoint always writes the pending slot, to the clicked fragment or to nothing — writing only a fragment leaves a stale anchor for the next file to be scrolled to.

**A body pushed while a full load is in flight waits for that load's `Finished`.** macOS answers such a body with a second load and waits for its window's latest navigation by identity ([why](../crates-wolf-macos-Sources-WolfMacOS-decisions.md#how-a-preview-reaches-its-web-view)). GNOME cannot tell loads apart: WebKitGTK sends a superseded load no callback and its `load-changed` names no navigation, so the pane never issues a second load ([measured](../preview-typing-path.md#gnome)). A navigation the pane refuses before its own load has started cancels that load, and the pane issues it again.

A cross-file link clicked during a load therefore loads its file at that load's finish, and scrolls to its fragment at the next. GNOME acts on the last full load's finish alone, by `preview_ui::FullLoad`, so a waiting fragment is applied to the page it waits for.
