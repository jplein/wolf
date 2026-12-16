# wolf-ffi/src

`lib.rs` is the crate root: one `#[swift_bridge::bridge] mod ffi`, the definition of every opaque type and free function it bridges, `guarded` and the wake registrations. The methods of the opaque types are in one module per feature, as `WolfCoreHandle`'s are in `core_handle.rs` ([why](../../../notes/crates-wolf-ffi-src-decisions.md#the-crate-root-keeps-the-bridges-shape)). `mod ffi` stays in `lib.rs`, the one file `gen_bindings` parses.

The crate builds as a `staticlib`, which the app links through the generated Swift, and as an `rlib`, which the Rust tests drive with no Swift runtime present. `bin/gen_bindings.rs`'s `//!` doc says how `bazel run //crates/wolf-ffi:gen_bindings` lays out `generated/`.

The doc comment on each public item carries its contract. What a call does to the editor is `WolfCore`'s, and the contracts both front-ends consume are in [`architecture.md`](../../../specs/architecture.md#the-corefront-end-contract).

The rationale for these conventions is in [the bridge's decisions](../../../notes/crates-wolf-ffi-src-decisions.md); the crate's own decisions are in [`../README.md`](../README.md).

## Crossing the boundary

- Anything returned inside a `Vec`, or carrying an owned `String`, is an opaque `extern "Rust"` type read through accessors. The transparent `swift_repr = "struct"` structs carry scalars and are re-exported at the crate root, so rlib consumers can name them ([why](../../../notes/crates-wolf-ffi-src-decisions.md#opaque-types-and-transparent-structs)).
- Every entry point is infallible across the boundary. A shut-down core yields an empty-backed value — a `0x0` frame, an empty `Vec`, `""`, `false`, `0`.
- Every function `mod ffi` declares, and every `extern "C"` function in `src/`, is one call of `guarded`, which catches a panic, logs it and returns the call's neutral value: what the call returns when it has nothing to give, as for a shut-down core. A `WolfCoreHandle` method passes it `Some(self)`, so a panic there also takes the core out and fires its wake. It kills the core as `kill` does, so `liveness` reads `DEAD` and `restart` answers `false`, or detaches a handle from a daemon's session, which then reads `connection_lost` ([Sessions](#sessions)). `//crates/wolf-ffi:guard_rule` checks both over every `.rs` file in `src/` ([why](../../../notes/crates-wolf-ffi-src-decisions.md#every-bridged-call-is-guarded)).
- Colours reach Swift resolved in Rust against the snapshot's `HighlightTable`; Swift never re-resolves a highlight id.
- A `wolf_ffi_*` free function needs no core, but those that make a handle: `wolf_ffi_start_served`, `wolf_ffi_attach`, `wolf_ffi_attach_remote`, and `wolf_ffi_start` and `attach_stream`, which the bridge does not declare.
- `WolfCoreHandle` is main-thread-only, since `WolfCore` is not `Send`, and so are the session handles `FfiFileSearch`, `FfiSearch`, `FfiCommandPalette` and `FfiBufferPicker`. An `FfiSessionEnder` may be used on any thread.
- Iterating a `RustVec` only borrows its items, and dropping the vec drops every item still in it. An item that must outlive the vec is taken out with `pop()`, as `wolf_ffi_open_drain`'s doc requires for an `FfiOpenItem` holding a wait or a command.

## Wakes

The `wolf_ffi_set_*wake` registrations are `extern "C"` functions declared in the hand-written `generated/wolf_ffi_wake.h`, outside `mod ffi`, so the rlib links with no Swift runtime. An unregistered wake is a no-op ([why](../../../notes/crates-wolf-ffi-src-decisions.md#the-wake-is-a-registered-c-function-pointer-not-extern-swift)).

Each per-core wake carries its core's token, minted by the function that made the handle. Tokens start at 1, leaving 0 as the front-end's "no core", and the process-wide open wake carries 0.

A wake fires on whichever thread made the change, the caller's own inside a core call included. So a registered callback defers to the main queue and touches no handle.

A new `WolfCoreHandle` method rides an existing wake. Only a new streaming channel adds a registration, which the front-end must register ([why](../../../notes/crates-wolf-ffi-src-decisions.md#wake-channels)).

## Render and frame

`grid_frame` shares core's published frame and the snapshot's highlight table, so taking one copies no cell. A row crosses as one `FfiGridRow` of flat per-cell arrays, each cell resolved once, and the frame's cursor comes from the same snapshot as its rows ([why](../../../notes/crates-wolf-ffi-src-decisions.md#editor-frames-cross-shared-a-row-at-a-time)).

A site that needs only a grid's size, the default colours, the cursor's grid or a viewport reads `grid_size`, `default_fg` and `default_bg`, `cursor_grid` or `grid_viewport`, never `read_frame_for_grid`, which resolves and copies every cell.

`wolf_ffi_cell_shapes` gives core's cell shapes for one code point and cell size, one column per kind, which a front-end caches rather than asking per cell ([why](../../../notes/crates-wolf-ffi-src-decisions.md#cell-shapes-cross-as-columns)).

## Discriminants

The constants of the discriminant modules in `discriminants.rs`, such as `mod kind` and `mod command_kind`, are the ABI: Swift decodes raw integers and mirrors each table by value. Values are appended, never renumbered or reused, and each module's doc comment says what it packs or mirrors ([why](../../../notes/crates-wolf-ffi-src-decisions.md#discriminant-tables-are-append-only)).

A discriminant module declares its constants through `discriminants!`, which also lists them in the module's `ALL`, and `DISCRIMINANT_TABLES` names every module. `BridgeDiscriminantTests` checks every Swift mirror against its module, name for name and value for value, through `wolf_ffi_discriminant_tables`, `wolf_ffi_discriminant_names` and `wolf_ffi_discriminant`, which the app does not call. A module missing from `DISCRIMINANT_TABLES` leaves its `ALL` unused, which clippy fails as dead code ([why](../../../notes/crates-wolf-ffi-src-decisions.md#every-mirror-is-checked-over-the-bridge)).

`mod command_kind` is the Rust side's record of each `wolf_core::Command` discriminant, contiguous from 0 but for its retired values. A removed command's value is retired: it joins `command_kind::RETIRED`, is never renumbered or reused, and Swift decodes it as it decodes any unknown value ([why](../../../notes/crates-wolf-ffi-src-decisions.md#discriminant-tables-are-append-only)).

`CommandSeamTests` checks Swift's decode through `wolf_ffi_command_kind_end`, `wolf_ffi_command_kind_retired` and `wolf_ffi_command_kind`, which the app does not call.

## Panes

`sync_panes`, `pane_layout` and the `pane_*` operations bridge core's [pane model](../../../specs/pane-model.md), which says when a front-end calls each. `FfiPaneLayout` crosses the published tree in pre-order as parallel columns of per-node values, and the bound panes as parallel columns of their own.

## Preview

Core pushes a preview's body, and `FfiPreview.body_version` moves with each push. `preview_body` reads that body for an in-place swap and `preview_page` the page around it for a full load, both from the snapshot, with no Neovim call. `preview_asset` answers a `wolf-preview:` image request under core's guard ([Preview trust §5](../../../specs/preview-trust.md#5-the-image-url-scheme)). Swift keeps no copy of core's link classification, scheme or marker stride: it reads them through `wolf_ffi_classify_preview_link`, `wolf_ffi_preview_scheme` and `wolf_ffi_marker_column_stride`.

`wolf_ffi_dom_measure_script`, `wolf_ffi_dom_fixture` and `wolf_ffi_dom_check` give the macOS stylesheet tests wolf-core's `MEASURE_SCRIPT`, a fixture by name and `check`'s violations; the app does not call them.

`is_markdown_active()` is true from launch, because the startup buffer is the Markdown-typed `Untitled.md`, and it stays true across a Markdown-to-Markdown `:e`. So it never shows that a file opened: wait on `current_file()` for that.

## The open channel

`wolf_ffi_open_listen` binds core's listener and has it take the `new-`, `close-` and `focus-` commands, which `wolf_ffi_open_drain` drains with the open requests, in arrival order. Each `FfiOpenItem` is an open request or a command, which `command()`'s `mod window_command` discriminant tells apart.

An open request's `session_id()` is the `WOLF_SESSION_ID` its `wolf` ran with, and a `new-` command's `command_session()` and `command_dir()` are its `--session` and `--dir`. An item's `machine()` is `--host`'s machine, `""` for this one, and an open request's `kind()` and `path()` are then that machine's, as `wolf` resolved them through its broker. A command's item answers it once, through `answer`, which takes the session of the tab it opened, `answer_not_found` or `answer_refused`, and an item dropped unanswered answers it `unreachable`.

`wolf_ffi_open_answer_windows` has the bound listener answer `list-` and `get-` from the shared app-state store, and `wolf_ffi_app_state_set_focused` records the focused window there, saving nothing. Attaching the store is a call of its own, so binding the listener opens no store ([why](../../../notes/crates-wolf-ffi-src-decisions.md#the-open-channel)).

## Application state

The windows a commit submits cross as a builder of free functions; `wolf_ffi_app_state_begin`'s doc gives the order of calls. A tab a core holds goes by its tab ID alone, since `assign_tab_id` has its core post its own tab to the shared store, and only a saved tab no core holds replays its tree, in post order ([why](../../../notes/crates-wolf-ffi-src-decisions.md#the-application-state-builder)). What only the front-end holds of a tab, its folder flag, sidebar and preview scrolls, it hands the core through the handle's setters, and `capture_views` captures every pane at the moments the front-end owns.

Every window shares one process-wide store, and `shutdown` does not flush it: the final write is the front-end's `wolf_ffi_app_state_flush`, before any Neovim exits.

## Sessions

A `WolfCoreHandle` drives a `HandleCore`: the client of a session server the handle owns, from `wolf_ffi_start_served`, whose session ends with the handle; the client of a daemon's [session](../../../specs/sessions.md), from `wolf_ffi_attach`'s `FfiAttach`, or of one on another machine, from `wolf_ffi_attach_remote`'s, each of which `detaches()`; or a `WolfCore` in process, from `wolf_ffi_start`, which only wolf-ffi's tests call. Every core method reaches each alike through `CoreApi`. `shutdown`, `kill` and a caught panic end an owned server's session or an in-process core with the handle, and detach a daemon's client, leaving its session running ([why](../../../notes/crates-wolf-ffi-src-decisions.md#a-handles-core)).

An `FfiAttach` gives its handle once through `take_handle()`, else says why in `error()` and, in `other_version()`, whether the session's server speaks another protocol version, which `wolf_ffi_session_restart` mends on either machine ([Versions](../../../specs/sessions.md#versions), [why](../../../notes/crates-wolf-ffi-src-decisions.md#an-attach-says-why)).

`session_ended()` reads that the server announced the session's end, and `connection_lost()` that the connection dropped otherwise, so a front-end closes the tab on the first and reconnects on the second. `end_session` is the client's `end`, and `session_ender` hands out an `FfiSessionEnder`, whose own `end_session` is the same off the main thread. `is_driver` and `take_driver` are [the driver](../../../specs/sessions.md#the-driver)'s.

`assign_tab_id` on a detaching handle makes its tab name the session in the shared store, through `AppStateStore::serve_tab`, so the store writes neither that session's row nor its directory's project state, which the server writes. `wolf_ffi_app_state_serve_tab` does the same for a saved tab whose attach failed, and `wolf_ffi_app_state_tab_session` reads the session a tab's reference names.

A handle from `wolf_ffi_attach_remote` names its machine in `machine()`, which is `""` for every other handle. Its `record_recent_dir` records the folder with its machine, which `wolf_ffi_recent_folders` and the palette's Open Recent rows list among every machine's, and its `assign_tab_id` names the machine in the store through `AppStateStore::serve_remote_tab`, which `wolf_ffi_app_state_tab_machine` reads back ([why](../../../notes/crates-wolf-ffi-src-decisions.md#a-handle-on-another-machine)).

On a handle that is not attached, `assign_tab_id` gives the session the store holds for the tab, `AppStateStore::session_of`, as the ID its terminals carry, and `terminal_session_id` reads the ID a handle's terminals carry ([`WOLF_SESSION_ID`](../../../specs/cli-and-file-open.md#wolf_session_id)).

The registry's free functions, `wolf_ffi_session_open`, `wolf_ffi_session_ensure`, `wolf_ffi_session_running`, `wolf_ffi_find_session` and `wolf_ffi_list_sessions`, block on sockets and on a server's start and touch no handle, so they may run off the main thread, and `wolf_ffi_list_sessions` should, since it waits on a wedged server. `wolf_ffi_session_restart` must, since it waits for the session's end.

The broker's free functions, `wolf_ffi_remote_open`, `wolf_ffi_remote_ensure` and `wolf_ffi_remote_running`, wait on `ssh` and touch no handle, so a front-end calls them off the main thread once a window shows. They and `wolf_ffi_attach_remote` share one process-wide `Remotes`, built on first use with the `remote-wolf` paths of the configuration `wolf_ffi_load_config` loaded before it.
