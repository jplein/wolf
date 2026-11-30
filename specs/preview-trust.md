# Preview trust

A previewed document is untrusted input. Its Markdown may carry raw HTML, which pulldown-cmark passes through, and its math may carry markup through `\text{…}`. This spec states what such a document is allowed to do, as the contract core and both front-ends keep: in the in-app preview on macOS and GNOME, and in the pages the browser preview serves. The browser preview server's own hardening extends it.

## 1. The content security policy

Every document [`render_html`](../crates/wolf-core/src/markdown.rs) emits carries `PREVIEW_CSP` as a `<meta http-equiv="Content-Security-Policy">`, first in its head after the charset. Its directives, each with its reason:

| Directive                   | Why                                                                                                              |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `script-src 'sha256-…'`     | No document script runs, inline or by file. The one hash admits the browser preview's reload script (section 4). |
| `object-src 'none'`         | An `<object>` or `<embed>` loads a document of its own, as a frame does.                                         |
| `frame-src 'none'`          | No frame loads another page into the preview.                                                                    |
| `form-action 'none'`        | No form submission navigates.                                                                                    |
| `base-uri 'none'`           | A `<base href>` cannot redirect a clicked relative link. Neither front-end's base URI is a `<base>` element.     |
| `style-src 'unsafe-inline'` | The inlined stylesheet and the highlight spans' `style` attributes apply, and a linked stylesheet file does not. |
| `font-src data:`            | The inlined `data:` faces load, and no other font does.                                                          |

The policy sets no `default-src`, so images and media are unrestricted. A relative `![](img.png)` keeps resolving from disk and from the browser preview's server. The cost is that a document can load a remote image and so learn that it was previewed.

The policy is a constant, so the head stays byte-identical across renders, as [Output: preview](architecture.md#output-preview-core--front-end) requires. A browser enforces every policy a page carries, so a policy a document adds in its body can only narrow this one, never loosen it.

## 2. Page script is off

Each in-app preview web view runs no script the document carries:

- macOS sets `allowsContentJavaScript = false` on the preview configuration's default webpage preferences.
- GNOME builds each preview view with `enable-javascript-markup` off, through `preview_ui::preview_settings`, and leaves `enable-javascript` on.

The app's own scripts keep running: its document-start user scripts, its script message handlers, and every script it evaluates. On macOS they all live in the private content world named `PreviewSeam.contentWorldName`, which page script cannot reach, so a document cannot post to the app's handlers. On GNOME they run in the default world, and markup off stops a document's script elements and handler attributes there.

## 3. Navigation

A front-end lets a navigation of a preview view through only when it answers a load the front-end issued into that view. Such a navigation has type `Other` and the URL of that load's base, or `about:blank` for a load with none, and each issued load admits one navigation. Each front-end loads into a preview view only core's render, through its one recording path: `loadPreviewDocument` on macOS, `load_preview_document` on GNOME.

A clicked link is cancelled and followed out of band, by the front-end's link handling, under the rules of [section 5](#5-following-a-clicked-link). Everything else is cancelled: a meta refresh, a scripted location change, a form submission, a reload, a history step and a frame. A meta refresh to the document itself arrives as a reload, and one to another URL as `Other` with a URL no load was issued for, so neither matches.

## 4. The browser preview

Every HTML page the browser preview serves carries the policy. The pinned document and a linked Markdown file carry the head `render_html` emits, and the fallback page a failed render serves carries only the charset and the policy. Any other file under the served root is sent as its raw bytes and carries no policy.

The pinned page carries a live-reload script, whose text is a constant and whose SHA-256 is the one `script-src` source of the policy. It takes the render-time tick from its element's `data-wolf-tick` attribute rather than from its text, so the hash holds across renders. A document that embeds the identical text gains only the same poll of `/tick` and the same reload.

## 5. Following a clicked link

A link clicked in an in-app preview is classified by the front-end's link seam, `PreviewLinkSeam` on macOS and `preview_link` on GNOME. The click scrolls to an anchor, previews a local file through core's `preview_file`, hands the link to the system, or does nothing. A launch runs whatever claims the link, and the document holding it is one the user merely previewed, such as a README in a cloned repository, so the seams hand the system only these links:

- Only an `http`, `https` or `mailto` link reaches the system's handler, the browser or the mail client. A link of any other scheme, such as `ssh:`, `vscode:` or `smb:`, is refused, since its handler can be any installed application.
- A `file:` link names a local file only when its host is empty or `localhost`. Any other host is refused, since core would read the link's path on this machine.
- A local file core declines to preview never reaches the system's default application. Files `git clone` writes carry no quarantine attribute, so Gatekeeper would let a linked `.command` file, app bundle or executable run in one click. On macOS a regular file whose first `PreviewLinkSeam.textSniffLength` bytes hold no zero byte opens as text in the clicked pane, and any other file or directory is revealed in Finder. On GNOME it is refused.
- On GNOME a link reaches the launcher only for a navigation WebKitGTK reports as a user gesture: a real click reports one, and a document's scripted click does not. On macOS `WKNavigationAction` reports no gesture publicly, and with page script off a document has no way to click a link. No script of the app's clicks one on either platform, since WebKitGTK counts a click the app's own script makes as a gesture.

A link refused for its scheme, its host or a missing gesture says why in the message toast, through core's `echo_error`.
