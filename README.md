# Wolf

Wolf is a Markdown editor based on [Neovim](https://github.com/neovim/neovim).

On both platforms each tab has its own captive Neovim. If that Neovim crashes or stops responding, its tab does not freeze silently: Wolf detects the failure (a three-state Alive / NotResponding / Dead liveness model), tells you, and restarts that tab's Neovim in place, leaving every other tab alone — reopening the files that were open and recovering unsaved edits via Neovim's built-in swap files.

**Both front-ends surface this**, as a crash/stall overlay with a "Restart Neovim" button, and both halves of it — a Neovim that died and one that stopped responding — are reachable on each. One Linux-specific limit is worth stating plainly rather than in the small print: the Linux app restores only the set of open files, so a crash while a tab was split comes back as a single pane. See [Architecture](specs/architecture.md) for the full model and its known limits.

A folder tab's Neovim runs in a session server, so closing the tab, its window or the app detaches from it and leaves it running, with its unsaved buffers and terminals, and the next launch reattaches it. End Session, in the File menu on macOS and the primary menu on Linux, and `:qa` end a session, and refuse while a buffer is unsaved or a terminal runs a program, which End Session then offers to override. See [Sessions](specs/sessions.md).

Each editor pane keeps its own back/forward history of the files you visited in it, including navigation Neovim itself performs such as `:e` or a jump to a definition. It is per-pane rather than per-window, it is not saved between launches, and it is separate from Neovim's own cursor jumplist (`<C-o>` / `<C-i>`), which is untouched.

Both front-ends surface it as two toolbar buttons and as Back and Forward items in the window's menu, with keyboard equivalents: `⌘[` and `⌘]` on macOS, `Alt+Left` and `Alt+Right` on Linux. The macOS History menu also lists the pane's recent files so you can jump straight to one; the Linux menu carries no such list.

An edit pane can edit a Markdown file in place: it shows the document rendered, with the block under the cursor, or every block a Visual selection covers, as raw source that you type into. Edit in Place, from the command palette, `:WolfEditInPlace` or the macOS View menu, makes the active edit pane or preview pane edit in place, and Edit makes it a plain edit pane again. The page scrolls under the wheel, Vim's scroll commands act on what it shows, search matches show on the rendered text, and a click places the cursor. See [Edit in place](specs/pane-model.md#edit-in-place).

On macOS the window's toolbar ends with Edit, Edit in Place and Preview, which show the active pane's kind and switch it with a click. See [Window toolbar](specs/window-toolbar.md).

## System requirements

- Linux: Only NixOS is supported. The Rust core (and the GTK front-end) build with Cargo under Nix.
- macOS: The Rust core builds with Bazel (via bazelisk), using the host Xcode SDK.
- macOS app: The `wolf-macos` AppKit app requires macOS 27 or newer and Xcode 27 or newer. It ships its own pinned Neovim bundled inside `Wolf.app`, so it needs no separately-installed Neovim and double-clicking it works with no shell environment. See [Building Wolf](build.md).

## Building Wolf

- See [Building Wolf](build.md).
- See [macOS follow-ups](notes/macos-followups.md) for cross-platform findings a task could not close.

## Architecture

- See [Architecture](specs/architecture.md).
- See [Command lifecycle](specs/command-lifecycle.md) for where a command is configured and how it reaches Neovim.
- See [Edit in place](specs/edit-in-place.md) for what passes between Neovim, core and a front-end for a pane that edits in place.
- See [Edit-in-place page](specs/edit-in-place-page.md) for what the page of a pane that edits in place shows raw and how it scrolls, and [Page projection](specs/page-projection.md) for what it paints.
- See [Preview](specs/preview.md) for what core hands a front-end for a preview pane or an edit-in-place page: the windows' entries, the bodies, the page, the preview commands, the content width and the cursor a page follows.
