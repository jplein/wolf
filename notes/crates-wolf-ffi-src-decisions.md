# wolf-ffi/src decisions

Last verified at commit `9514d5ecf40094f3ccd2f5c26358f8280b60674e`.

The rationale behind the conventions of [`crates/wolf-ffi/src/README.md`](../crates/wolf-ffi/src/README.md). Most of the bridge is an ABI contract, so a change that compiles can still break a consumer silently.

## The crate root keeps the bridge's shape

[`architecture.md`](../specs/architecture.md#the-corefront-end-contract) places the FFI-level shape of each contract, the Swift-facing signatures and the opaque handle types, in `lib.rs`. So `lib.rs` keeps `mod ffi` and the definition of every opaque type and free function it names, and the methods of the opaque types live in modules of their own. A struct defined at the crate root lends its private fields to every module of the crate, so a method in another module builds and reads it with no field widened.

## Opaque types and transparent structs

swift-bridge emits `Vec` support only for opaque types, and a transparent `swift_repr = "struct"` cannot hold a `String`. So anything returned inside a `Vec`, or carrying an owned `String`, crosses as an opaque type read through accessors.

## Every bridged call is guarded

A panic that unwinds out of an `extern "C"` function aborts the process. Measured with rustc 1.96.1, an `extern "C" fn` that panics bare exits 134 with `panic in a function that cannot unwind`, while one whose body runs the panic under `catch_unwind` returns its neutral value. Every swift-bridge shim is `extern "C"`, and one macOS process holds every window, so a panic in any bridged call would end every tab. The guard needs rustc's default unwinding panic strategy, which the Bazel build of the library keeps by setting none.

swift-bridge generates the shims, so the guard wraps the body each shim calls: a body that is one call of `guarded` leaves nothing outside the catch. A call with no core is only logged and answered. A panic in a `WolfCoreHandle` method leaves that core's state unknown, so the guard takes the core out of the handle, and every later call takes the branch a shut-down core already has. That needs no dead flag beside it, and the front-end shows the core as it shows a Neovim that died.

The guard kills the core rather than shutting it down, because `shutdown` sends `qa!`, which deletes the swap files of unsaved buffers, and a kill keeps them, as an unchecked close does. A killed core fires no wake of its own, so the guard fires it, and the front-end reads `DEAD` at once rather than at an unrelated wake. A handle on a daemon's session detaches instead ([A handle's core](#a-handles-core)).

`guarded` is public so that `crates/wolf-ffi/tests/panic_guard.rs` can declare its own panicking `extern "C"` entry point: `cfg(test)` never reaches an integration test, and a Cargo feature would need a second Bazel library target and be off under `cargo test --workspace`. So no build of the library holds a deliberate panic.

`//crates/wolf-ffi:guard_rule` checks the rule over the text of every `.rs` file in `src/`, in the layout rustfmt gives, because the crate has no Rust parser among its dependencies and adding one would move both lockfiles. It reads every file so that a definition split out of `lib.rs` stays checked. The `_free` and `Vec` shims swift-bridge generates per opaque type are outside the rule: they run no function the crate defines, since no type in `src/` implements `Drop`, and a macOS tab runs `kill` or `shutdown` before it drops its handle.

## The wake is a registered C function pointer, not `extern "Swift"`

```c
void wolf_ffi_set_wake(void (*wake)(uint64_t token));   // generated/wolf_ffi_wake.h
```

The obvious design is an `extern "Swift"` symbol, and it is wrong here: a Rust-only integration test could never resolve one at link time. Registration keeps a handle-making function linkable and runnable with no Swift runtime present, which is what lets the real-nvim tests drive the bridge at all. An unregistered wake is a harmless no-op.

Each per-core callback carries the firing core's wake token, a `u64` minted in a handle-making function, so one process-global callback routes each wake to the right core without clobbering. The token identifies one core, which on macOS is one tab's captive Neovim, and the front-end hands the wake to that tab.

The wake fires on whichever thread made the change: a tokio worker for a redraw, the caller's thread for a liveness change inside `block_on_rpc` or `restart_nvim`, for a content search started with no `WOLF_RG_BIN` and for a `WolfCoreHandle` call that panicked, which on macOS is the main thread, and a terminal session's `wolf-term-<id>` reader thread for its frames. So the registered thunk always defers to the main queue and never runs the pass inline: off the main thread the pass would touch AppKit, and on it the pass would run in the middle of the core call that fired the wake.

The wake must not touch the `!Send` handle, which is precisely why identity crosses the boundary as a plain `Send` scalar rather than a pointer. The registered thunk must stay `@convention(c)`, so it can capture nothing but globals.

## Wake channels

Each is registered independently:

| Registration                   | Fires for                                                             |
| ------------------------------ | --------------------------------------------------------------------- |
| `wolf_ffi_set_wake`            | The editor render stream and terminal frame publishes                 |
| `wolf_ffi_set_filesearch_wake` | File-picker traversal                                                 |
| `wolf_ffi_set_tree_wake`       | File-tree traversal                                                   |
| `wolf_ffi_set_search_wake`     | Content-search results                                                |
| `wolf_ffi_set_open_wake`       | An open request or a window command the listener took, with token `0` |

The open wake is process-wide, because one listener serves the app rather than one core, so its token is always `0`, and it fires on the listener's connection threads rather than on tokio's.

This distinction governs regeneration. An additive `WolfCoreHandle` method rides an existing wake and its regen touches only `wolf-ffi.swift` and `wolf-ffi.h`, leaving `wolf_ffi_wake.h` byte-identical. Only a genuinely new streaming channel adds a registration, and that is the change worth scrutiny — it means a new callback the front-end must register and a new thread-safety question to answer.

## Discriminant tables are append-only

The discriminant modules in [`src/discriminants.rs`](../crates/wolf-ffi/src/discriminants.rs) are the ABI, and each module's doc comment says what it packs or mirrors. Swift decodes raw integers, so renumbering an existing value silently changes behavior on the other side of the boundary rather than failing to compile.

Append at the end, never renumber or reuse. `command_kind` is the Rust side's record of each `wolf_core::Command` discriminant, contiguous from `0` but for its retired values. The `//crates/wolf-ffi:commands` test requires the `COMMAND_SPECS` rows to drain as the values in order, past the retired ones, which it writes as a literal, so a renumbering or a reorder fails it, and `CommandSeamTests` checks Swift's decode against it over the bridge.

A removed command's value is retired rather than reclaimed: `command_kind::RETIRED` holds it, no constant takes it again, and Swift decodes it as it decodes any value no case holds, reporting and refusing it. Renumbering every later command at each removal would move every menu tag and every value Swift mirrors, which is worse than a gap in the values.

## Every mirror is checked over the bridge

Swift cannot import a Rust module, so only a test that reads Rust's values over the bridge can compare a mirror with its module, as `CommandSeamTests` reads `command_kind`. `DISCRIMINANT_TABLES` and the free functions that read it extend that check to every module, with no text scan, codegen or build step beside it.

The check is only as complete as its two lists. `discriminants!` declares each constant and its `ALL` entry from one list, so no constant escapes `ALL`. A module `DISCRIMINANT_TABLES` does not name leaves its `ALL` unused, which clippy's `dead_code` fails under `-D warnings`: measured with rustc 1.96.1 and clippy 0.1.96, an unregistered module failed and a registered one passed. On the Swift side a mirror is a `CaseIterable` enum, so the test enumerates its cases as `ALL` enumerates Rust's.

The macro's `$name as u32` stays a cast: `u32::from($name)` inside a `const` fails with `E0658`, since `From` is not const, measured with the same rustc.

## Editor frames cross shared, a row at a time

`grid_frame` shares core's published `Arc<GridFrame>` and a clone of the same snapshot's `HighlightTable`, whose entries core keeps behind an `Arc` (`HighlightTable::attrs` in `crates/wolf-core/src/render.rs`). So taking a frame copies no cell or entry and holds no lock afterwards, and a held frame keeps resolving as it did when taken.

A row crosses as one `FfiGridRow` of flat arrays, each cell resolved once, because an opaque object per cell costs an allocation and a bridge call per accessor. Its text is one string with byte ends. `FfiSearchProjection` crosses as flat columns for the same reason, so a version crosses in a fixed number of calls whatever its row count.

The cursor crosses on the frame as `FfiGridFrame::cursor`, read from the same snapshot, so the painter's cursor and rows describe one flush.

A site that needs only a grid's size, the default colours, the cursor's grid or a viewport reads that accessor, because `read_frame_for_grid` resolves and copies every cell.

## Cell shapes cross as columns

`FfiCellShapes` carries one `Vec<f64>` column per primitive kind, with `polygon_ends` closing each polygon, rather than one list of tagged primitives. A cell's primitives all draw in its one foreground colour, so their order across kinds does not matter, and with no tag there is no discriminant table for Swift to mirror. `Vec<f64>` crosses as swift-bridge's `Vectorizable` `Double`.

A cell is drawn many times per frame, so the front-end caches each answer by code point and device-pixel cell size, rather than crossing once per cell. `wolf_ffi_cell_shapes_first` lets it skip the crossing for ordinary text below `wolf_core::FIRST_SHAPED_CHAR`.

## The open channel

`wolf_ffi_open_answer_windows` attaches the store to the listener as a call of its own, after `wolf_ffi_open_listen`, rather than inside it. The shared store opens at its first use, in whatever `state_dir()` then names, so a listen that attached it would open the store in the user's own state directory for any test that binds the listener without setting `WOLF_STATE_DIR`, and that store would then stay the process's.

## The application-state builder

A recursive tree cannot cross a scalar bridge as one value, so the front-end replays a tab's tree through free functions as post-order tokens, and the builder reassembles it on the Rust side. Only a saved tab the front-end builds crosses so, as Open Folder's queries do. A tab a core holds crosses as its ID, since that core captures and posts its own tab ([why](wolf-core/layout-and-state.md#core-captures-the-saved-tab)).

A saved tab the store read crosses back as the `FfiAppTab` it was read as, through `wolf_ffi_app_state_add_loaded_tab`, so every field it holds reaches the store, those Swift never reads included. Such is a tab read at launch whose core failed to start or whose session could not be attached, which macOS keeps so the next launch tries it again ([why](crates-wolf-macos-Sources-WolfKeyMap-decisions.md#a-tab-the-store-read-is-written-as-read)).

The scratch keeps a core tab as a tab with directory `""` and nothing to restore, so Open Folder's queries over the scratch, which it fills with whole tabs of the live directories, see only those.

## A handle's core

`WolfCoreHandle` holds a `HandleCore` rather than a `WolfCore`, and `HandleCore` derefs to `dyn CoreApi`, so every method of the handle drives an in-process core and a session client through one call. Each variant is boxed, since clippy's `large_enum_variant` fires on either one unboxed. `HandleCore` carries its own `shutdown` and `kill`, because `CoreApi::shutdown` takes `self` and cannot be called through `dyn CoreApi`.

A client of a daemon's session `detaches`, so its `shutdown`, its `kill` and a caught panic close the connection and leave the session running: a tab's close loses nothing there, as [application-state §9](../specs/application-state.md#9-closing-a-window-and-quitting) gives, and a panic in the app must not end a session other clients may show. A client of a server the handle owns, a tab's that no session's own server holds, does not detach, so its session ends with the handle as an in-process core does, and a panic kills it.

The bridge does not declare `wolf_ffi_start`, so no Swift code, the app's or a test's, can run a core in process, which the applications never do ([application-state §8](../specs/application-state.md#8-one-neovim-per-tab)). The Rust function stays for wolf-ffi's own tests, which test the handle's conversions over a `WolfCore` as core's tests drive one: a `WolfCore` and a client reach those alike through `HandleCore`'s `Deref` to `dyn CoreApi`, and `session_handle.rs` covers the served handle.

After a caught panic a detached handle sets `lost`, so `connection_lost()` reads true although its client was dropped cleanly, and the front-end reconnects the tab as it does after a dropped connection. `connection_lost()` is false once `session_ended()` is true, because a client whose server announced the end also loses its connection, and the tab must close rather than reconnect.

## A handle on another machine

`record_recent_dir` records the machine with the folder, so Open Recent reopens it on that machine rather than as a path of this one.

`command_palette` reads its Open Recent rows from the process-wide store `wolf_ffi_recent_folders` reads, not from the core's `recent_dirs`, which lists this machine's folders alone, so the palette's Open Recent rows are the folders File > Open Recent lists.

`Remotes` is process-wide, so every tab of a machine shares one broker channel, as the core's [One Remote per machine](crates-wolf-core-src-session-decisions-remote.md#one-remote-per-machine) gives. `wolf_ffi_load_config` hands it the configuration's `remote-wolf` paths, rather than `Remotes` reading the preferences itself, so a test that never loads the configuration touches no preferences directory.

## An attach says why

`wolf_ffi_attach` and `wolf_ffi_attach_remote` answer an `FfiAttach` rather than an optional handle, because a front-end must tell a server of another protocol version, which a restart mends, from every other failure, and must refuse with the error's text ([Versions](../specs/sessions.md#versions)). An optional handle carries neither. `take_handle()` hands the handle out once, so the `FfiAttach` that Swift drops afterwards owns nothing, and its `error()` and `other_version()` stay readable after the take.

`FfiEndReply::error` says why `wolf_ffi_session_restart` got no answer, since a restart that fails to reach or start the session is a refusal whose reason the person sees, and the default reply, not ended with no reason, would read as a refused `end` with nothing to prompt for.
