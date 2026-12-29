# Preview trust

A previewed document is untrusted input. Its Markdown may carry raw HTML, which pulldown-cmark passes through, and its math may carry markup through `\text{…}`. This spec states what such a document is allowed to do, as the contract core and both front-ends keep in the in-app preview on macOS and GNOME. The page of an edit pane that edits in place ([Edit in place](pane-model.md#edit-in-place)) is hosted as a preview's is, so every rule here holds for its web view, except where [section 4](#4-following-a-clicked-link) says otherwise.

## 1. The content security policy

Every page core composes for a preview carries `PREVIEW_CSP` as a `<meta http-equiv="Content-Security-Policy">`, first in the head [`preview_head`](../crates/wolf-core/src/markdown.rs) builds, after the charset. Its directives, each with its reason:

| Directive                   | Why                                                                                                                                                                                                                                    |
| --------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `script-src 'none'`         | No document script runs, inline or by file.                                                                                                                                                                                            |
| `object-src 'none'`         | An `<object>` or `<embed>` loads a document of its own, as a frame does.                                                                                                                                                               |
| `frame-src 'none'`          | No frame loads another page into the preview.                                                                                                                                                                                          |
| `form-action 'none'`        | No form submission navigates.                                                                                                                                                                                                          |
| `base-uri 'none'`           | A `<base href>` cannot redirect a clicked relative link. Neither front-end's base URI is a `<base>` element.                                                                                                                           |
| `style-src 'unsafe-inline'` | The theme's inlined stylesheets, the highlight spans' `style` attributes and the root element's style a front-end sets, which carries the colours, the link face and the editor's cells, apply, and a linked stylesheet file does not. |
| `font-src data:`            | The inlined `data:` faces load, and no other font does.                                                                                                                                                                                |

The policy sets no `default-src`, so images and media are unrestricted. A relative `![](img.png)` resolves through the image URL scheme of [section 5](#5-the-image-url-scheme). The cost is that a document can load a remote image and so learn that it was previewed.

The policy is part of the head core builds once, which every page of a theme shares, as [Loading a page](preview.md#loading-a-page) requires. A browser enforces every policy a page carries, so a policy a document adds in its body can only narrow this one, never loosen it.

## 2. Page script is off

Each in-app preview web view runs no script the document carries:

- macOS sets `allowsContentJavaScript = false` on the preview configuration's default webpage preferences.
- GNOME builds each preview view with `enable-javascript-markup` off, through `preview_ui::preview_settings`, and leaves `enable-javascript` on.

The app's own scripts keep running: its document-start user scripts, its script message handlers, and every script it evaluates. On macOS they all live in the private content world named `PreviewSeam.contentWorldName`, which page script cannot reach, so a document cannot post to the app's handlers. On GNOME they run in the default world, and markup off stops a document's script elements and handler attributes there.

The page logic reads the text each raw-markup block shows from the engine's DOM and hands it to core, which takes it as the document's content: it checks and bounds every answer, as [What core takes](raw-markup-text.md#what-core-takes) says.

## 3. Navigation

A front-end lets a navigation of a preview view through only when it answers a load the front-end issued into that view. Such a navigation has type `Other` and the URL of that load's base, or `about:blank` for a load with none, and each issued load admits one navigation. A load's base is the preview's `wolf-preview:` URI of [section 5](#5-the-image-url-scheme). Each front-end loads into a preview view only the page core composes, through its one recording path: `loadPreviewDocument` on macOS, `load_preview_document` on GNOME.

A clicked link is cancelled and followed out of band, by the front-end's link handling, under the rules of [section 4](#4-following-a-clicked-link). Everything else is cancelled: a meta refresh, a scripted location change, a form submission, a reload, a history step and a frame. A meta refresh to the document itself arrives as a reload, and one to another URL as `Other` with a URL no load was issued for, so neither matches.

## 4. Following a clicked link

A link clicked in an in-app preview is classified by core's [`wolf_core::preview::link`](../crates/wolf-core/src/preview/link.rs), which GNOME calls and macOS reaches through the bridge and decodes in `PreviewLinkSeam`. The click scrolls to an anchor, previews a local file through core's `preview_file`, hands the link to the system, or does nothing. A launch runs whatever claims the link, and the document holding it is one the user merely previewed, such as a README in a cloned repository, so core hands the system only these links:

- Only an `http`, `https` or `mailto` link reaches the system's handler, the browser or the mail client. A link of any other scheme, such as `ssh:`, `vscode:` or `smb:`, is refused, since its handler can be any installed application.
- A `file:` or `wolf-preview:` link names a local file only when its host is empty or `localhost`. Any other host is refused, since core would read the link's path on this machine.
- A local file core declines to preview never reaches the system's default application. Files `git clone` writes carry no quarantine attribute, so Gatekeeper would let a linked `.command` file, app bundle or executable run in one click. On macOS a regular file whose first `PreviewLinkSeam.textSniffLength` bytes hold no zero byte opens as text in the clicked pane, and any other file or directory is revealed in Finder. On GNOME it is refused.
- On GNOME a link reaches the launcher only for a navigation WebKitGTK reports as a user gesture, which core's `require_gesture` checks: a real click reports one, and a document's scripted click does not. On macOS `WKNavigationAction` reports no gesture publicly, and with page script off a document has no way to click a link. No script of the app's clicks one on either platform, since WebKitGTK counts a click the app's own script makes as a gesture.

A link refused for its scheme, its host or a missing gesture says why in the message toast, through core's `echo_error`.

In the page of an edit pane that edits in place, a clicked local file is never previewed, since previewing it would make the pane a preview pane. It takes the fate this section gives a file core declines to preview, so on macOS a text file, a Markdown file among them, opens in that pane, which keeps its mode.

## 5. The image URL scheme

A preview page's base is `wolf-preview://` followed by the percent-encoded absolute path of its source, with an empty authority, as `wolf-preview:///home/u/proj/alpha.md`. A relative link or image in the page resolves against it, so a previewed document reaches no `file://` URL through its base and has no `file:` origin. A source with no absolute path has no base.

Each front-end registers a handler for the `wolf-preview` scheme on its preview web views, and the handler asks core for each request, as [`WolfCore::preview_asset`](../crates/wolf-core/src/api.rs) for the requesting window, a preview's or that of an edit pane that edits in place ([Edit-in-place pages](preview.md#edit-in-place-pages)).

Core serves a file only from the preview's root, the source's repository root: the nearest directory at or above the source's directory holding a `.git`, a directory or, in a linked worktree or a submodule, a file. A source in no repository has its own directory as its root, and a source with no absolute path has no root and gets nothing. Core refuses:

- a request that is not a `wolf-preview` URI with an empty authority, or whose path is outside the root;
- an absolute request path, once made relative to the root, and any `..` component;
- a target whose canonical path, once symlinks resolve, is outside the canonical root;
- anything but a regular file of an image type: `png`, `jpg`, `jpeg`, `gif`, `svg`, `webp`, `bmp`, `ico` or `avif`;
- a file over `PREVIEW_ASSET_MAX_BYTES`.

A refused request is answered as not found.

Through a session client the request goes to the session's server ([sessions.md](sessions.md#the-client)), whose core reads the file on its own machine under these rules.
