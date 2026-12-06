# Following a link in the preview

Last verified at commit `98af569bdb426aa2d07f60c6f0ac7f028fc58780`.

A part of [the decisions of wolf-gnome's `src/preview/`](../crates-wolf-gnome-src-preview-decisions.md).

Every link a user clicks inside a preview is cancelled, and so is every other navigation the pane did not issue ([Preview trust](../../specs/preview-trust.md#3-navigation)). The `decide-policy` handler answers a click with `ignore()`, acts out of band — repointing the pane through core, scrolling to an anchor, handing an `http`, `https` or `mailto` link a user gesture caused to the platform launcher, or refusing it with its reason in the message toast — and returns `true`. The decision is answered before anything else runs, because `preview_file` is a blocking RPC and holding WebKit's signal emission open for a whole timeout budget would freeze the frame.

**The return value is a true-handled accumulator, and inverting it fails silently in both directions.** `true` says this handler answered the decision; `false` says the default handler decides, which for a navigation calls `use_()`. Returning `true` unconditionally never answers the initial load's own decision and leaves the preview permanently blank. Returning `false` after `ignore()` lets the default handler answer a decision already answered: the first answer still wins, and the code stops saying what it decided.

The decision-type check ahead of the downcast is not redundant: a `NewWindowAction` decision is the same class, so a downcast-only filter would treat a `target="_blank"` as an in-page navigation. That decision is left to the default handler, whose `create` signal nothing connects, so no window opens. Any other navigation goes through only when `preview_ui::AppLoads` admits it. The pane's own `load_html` arrives as `NavigationType::Other` with its base URI, which tells it from a meta refresh to another URI, also `Other`; one to the document itself arrives as `Reload`, measured on WebKitGTK 2.54.1.

**The launch policy is shared with macOS, and where GNOME diverges it launches less.** Which schemes reach the launcher and which `file:` hosts name a local file are [Preview trust §5](../../specs/preview-trust.md#5-following-a-clicked-link)'s rules, and both seams apply them. GNOME still refuses a `file:` link core declines to preview, saying why in the message toast, where macOS edits a text file in the clicked pane or reveals anything else in Finder. The desktop's default handler can start an arbitrary process, and a refusal is the reversible end of that decision; a launch is not.

**A launch needs a user gesture, and the app's own script would forge one.** `preview_link::require_gesture` refuses an `OpenExternally` whose navigation reports no `is_user_gesture()`. On WebKitGTK 2.54.1 under `cage`, a real pointer click reports a gesture. With `enable-javascript-markup` off, a document's `<script>` click and `<img onerror>` click raise no navigation at all, and with markup on each raises a `LinkClicked` with no gesture.

A click the app itself makes through `evaluate_javascript` reports a gesture, so no app script may click a link. macOS's public `WKNavigationAction` reports no gesture, which is why the check is GNOME's alone.

**No smoke observes a launch.** Under `cage`, `gtk::UriLauncher` does nothing observable ([why](present-limitations.md)), and on a developer's host a smoke clicking an `https:` link would open their browser. The refused-link smoke clicks an `ssh:` link instead and reads the refusal.

**The base URI names the source file, never its directory, and carries no trailing slash** — `file:///home/u/proj/alpha.md`, percent-encoded. Relative-reference resolution replaces the last segment, so a `beta.md` in the document answers `file:///home/u/proj/beta.md`. Both trailing-slash mistakes fail quietly rather than loudly: a slash after the filename resolves one level too deep, and naming the directory without one resolves against its parent.

**The file origin is a security surface, not only a convenience.** A relative `![](img.png)` resolving from disk is its benign half. The other half is that `wolf_core::markdown` passes raw HTML blocks through verbatim, so a previewed document can name an image anywhere on disk, and it loads: the policy leaves images unrestricted. An absolute-path `<script src>` or `<link rel="stylesheet">` is refused by the policy, and script markup is off.

**The bound is as load-bearing as the hazard.** This crate sets only `enable-javascript-markup` on `webkit6::Settings`, so `allow-file-access-from-file-urls` and `allow-universal-access-from-file-urls` keep their `FALSE` defaults: script-initiated cross-origin access is gated, the declarative loads above are not. Such a document can show local images but cannot read local files back out.

Dropping the base URI to narrow that origin would take every relative link with it. `load_preview_document`'s doc comment in [`src/pane_view/preview.rs`](../../crates/wolf-gnome/src/pane_view/preview.rs) carries the termination hazard `load_html`'s API documentation warns of, the method that measures it, and that method's reading, which is of an unsandboxed web process.

**A source switch needs a full load, and the head-offset guard cannot see one.** The rendered `<head>` is byte-identical across files by design, which is exactly why the in-place body swap's own guard is blind to a link follow. `preview_ui::document_update` is a separate conjunct ahead of it, keyed on the source bufnr; without it a linked file's body lands in a document whose base URI still names the previous file's directory.

The same rule forces a full load whenever a cross-file fragment is waiting, and that coupling is the whole mechanism: `load-changed`/`Finished` fires for a real `load_html` and never for a body swap, so the scroll would otherwise have no edge to fire on. A successful repoint always writes the pending slot, to the clicked fragment or to nothing — writing only a fragment leaves a stale anchor for the next file to be scrolled to.

**macOS's "a load is in flight" rule is deliberately not ported.** Porting it means porting the in-flight counter, both failure callbacks and the superseded-load reasoning, for a hazard that predates the link path and is not made worse by it. It is a known divergence, recorded rather than built.
