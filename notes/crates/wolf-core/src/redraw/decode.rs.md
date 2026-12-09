# `crates/wolf-core/src/redraw/decode.rs`

Last verified at commit `3fb021a297ae7f460cdb7d8247f805737617fb21`.

## Fs change events

A `wolf_fs_changed` notification is not render state, so the fold names no facet and no wake for it: it takes no snapshot lock, bumps no `seq` and fires no wake of its own. The registry's debounced rescan fires a session's wake when, and only when, a swap lands.

The single argument is one msgpack array, the `[event_name, abs_path]` pair, like the other single-payload `wolf_*` events. The path is canonicalized to match the canonical paths in a session's `seen` set, with a raw fallback because canonicalization fails for a just-deleted path; a mismatch only fails open to an extra walk.

`force` marks the unconditional events. Only `BufWritePost` depends on the path being new to a session, so the path-less refocus events (`ShellCmdPost` and `FocusGained`, arriving as `[event, ""]`) need no extra decoding: `force` short-circuits before the path matters.

## Open-file real paths

A `wolf_open_files` name is resolved to its real path only in a notification whose predecessor did not carry it, and a name a notification drops is forgotten. So a buffer resolves once while it stays listed under one name, a focus or buffer event resolves nothing, and a buffer resolves again once it is renamed or listed anew. The cost is that a link retargeted, or a file deleted, while its buffer stays listed keeps the real path it first resolved to.

A name that fails to resolve, because its file does not exist yet, is kept as it is too. Neovim already names a buffer by the real path of its directory: on the pinned Neovim, on macOS and Linux, `:badd link/new.txt` with `link` a symlink to `one` names the buffer `one/new.txt`, file or no file, and so does `:edit` through a linked directory. Its name is therefore its real path once the file is written, unless the file itself is a link.

A restart's clone of the handler shares the decoder, and with it the map, so the restarted Neovim's first notification keeps the real path the dead one's last notification carried for each name both list.
