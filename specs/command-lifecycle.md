# Command lifecycle

Where a Wolf **command** is configured, and how it travels from a keystroke or a menu click into the captive Neovim and back. This is the end-to-end companion to [architecture.md](architecture.md) §9 ("Commands: one canonical id → two faces"): read that section for the design rationale, then use this document to trace the code and to add a command.

## 1. Overview

A **Command** is a no-parameter, no-return user action — "New Window", "Close Pane", "Terminal". Commands are user-triggered only: unlike a layout intent there is no emit-on-attach, so a freshly attached core drains an empty queue.

One canonical `snake_case` id (`close_window`, `terminal`) is the single source of truth, and it derives two faces:

- **Face A, inside Neovim** — a PascalCase Ex-command `:WolfCloseWindow` (Neovim requires an uppercase-first user-command name) and an idiomatic Lua function `require('wolf').close_window()`.
- **Face B, the native front-end** — a `command_kind` discriminant (a `u8`) carried across the FFI and, on macOS, stored in an `NSMenuItem.tag`.

The `Command` enum's variant order is the order of those discriminants, and it is append-only. A reorder silently remaps every menu tag and every drained command, so existing variants never move, a new command is appended last, and a removed command's value is retired, never reused. The same integer means the same command in the FFI's `command_kind` and in Swift's `CommandKind`; the table of values is in [`crates/wolf-ffi/src/discriminants.rs`](../crates/wolf-ffi/src/discriminants.rs).

## 2. The registry — `crates/wolf-core/src/command.rs`

Everything starts here. The module is pure data and enums (no GUI toolkit, honoring wolf-core's one hard rule): `Command`, `CommandSpec`, the `COMMAND_SPECS` slice, `MenuGroup`, and the `Command::from_id` / `Command::spec` lookups. Their contracts are in [`command.rs`](../crates/wolf-core/src/command.rs).

Two properties matter to the rest of this trace. `COMMAND_SPECS` holds one row per command in variant order, so **the rows take the FFI discriminants in order**, from `0` and past each retired value. And the id → `ex_command` mapping is stored as data rather than computed by a snake-to-Pascal transform, so a command's Ex-command name is chosen in exactly one place. One row:

```rust
CommandSpec {
    command: Command::Terminal,
    id: "terminal",
    ex_command: "WolfTerminal",
    title: "Terminal",
    menu: MenuGroup::View,
}
```

`MenuGroup` is grouping metadata; its own variant order is cosmetic and backs no discriminant. The `#[cfg(test)]` tests in `command.rs` pin the row count (`EXPECTED_COMMAND_COUNT`), pin each command's slice index, and round-trip each id, so reordering or dropping a variant fails the suite.

## 3. Face A — the Ex-command and the Lua function

`crates/wolf-core/src/nvim.rs::setup_commands` builds an array of `[id, ex_command]` pairs from `COMMAND_SPECS` and hands it, together with this RPC channel's id, to `_G.wolf_setup_commands(chan, commands)` in `runtime/nvim/init.lua` over `nvim_exec_lua`. Both arguments travel as Lua varargs, never interpolated into the code string. It is one step of `WolfCore::start`'s attach sequence.

For each pair the helper seeds `package.loaded["wolf"][id]` — the Lua face, and seeding `package.loaded` is what makes `require('wolf')` resolve under `--clean` — and creates the `:<ex_command>` user command, the Ex-command face. Both faces `rpcnotify` the same `wolf_command` channel with the canonical id. See [`wolf_setup_commands`](init-lua-contract.md#wolf_setup_commandschan-commands).

## 4. Face B — the native discriminant

The native front-end never learns the ids; it speaks only the discriminant. Three ports keep it aligned with the registry.

- `mod command_kind` in `crates/wolf-ffi/src/discriminants.rs` — the `u8` constants, in `wolf_core::Command` order ([the table](../crates/wolf-ffi/src/discriminants.rs)). `FfiCommand::from_command` in `crates/wolf-ffi/src/commands.rs` is an exhaustive match over `Command`, so adding or reordering a variant is a compile error here.
- `enum CommandKind` in `crates/wolf-macos/Sources/WolfKeyMap/CommandSeam.swift` — the AppKit-free Swift mirror. `init?(ffi:)` decodes the byte and returns `nil` for anything outside the contract, so an unrecognized discriminant is dropped rather than mis-dispatched.
- `AppMenu`'s private `Tag` enum in `crates/wolf-macos/Sources/WolfMacOS/AppMenu.swift` — the macOS menu is hardcoded rather than read from the registry over the FFI, and each tagged Wolf item carries its `command_kind` in `NSMenuItem.tag`. Item titles mirror `COMMAND_SPECS`, so a title change belongs in both places. See [`AppMenu.swift`](../crates/wolf-macos/Sources/WolfMacOS/AppMenu.swift).

`Tag` covers only the commands that have a tagged menu item, which is fewer than the registry holds. A command can carry a `MenuGroup` and still have no `Tag` value: the sidebar commands are the palette and Ex-command faces of View-menu items that AppKit and the `AppDelegate` already own, so they reach the dispatcher from the drained and palette paths alone.

## 5. Invocation → drain

Both faces converge on the same drain path.

**Face A (inside nvim).** A `:WolfXxx` Ex-command or a `require('wolf').xxx()` call fires the `wolf_command` notification. Core's redraw handler decodes it through `Command::from_id` in `crates/wolf-core/src/redraw/decode.rs`, dropping an unknown id, and its effects push the resulting `Command` onto the sibling `CommandQueue`, then wake the front-end. That queue is a brief `Mutex`, never held across an `.await`, and a command bumps no `seq`.

`crates/wolf-core/src/api.rs::drain_commands` consumes the queue in arrival order, and the FFI's `WolfCoreHandle::drain_commands` maps each entry through `FfiCommand::from_command` into its discriminant. On macOS, `WolfWindowController.drainAndDispatchCommands` runs on each render wake, decodes every `FfiCommand.kind()` with `CommandKind(ffi:)`, and dispatches against its own window.

The layout helper's `:q` and `:qa` interception is a third, internal source of the same notification. On the tab's last pane, where the terminal drawer does not count, the `:q` family's `do_quit` notifies `wolf_command "close_tab"`, and the `:qa` family (`all = true`) notifies it whatever the number of panes, except in a session server's Neovim, where it notifies `wolf_end_session` for the server to end the session ([sessions.md](sessions.md#ending-from-neovim)). No quit command notifies `close_window`.

Both families first check every modified buffer in the tab, shown or hidden, and a refusal notifies nothing, but for the `:q` family in a session server's Neovim, whose close detaches the tab and loses nothing. The forced `:q` family, as `:q!`, `:wq!` and `ZQ`, skips only the closed window's own buffer, and the forced `:qa` family checks nothing. A refused quit or close stops the rest of its typed command line, as a Neovim error does, so `:close | e other.md` refused on the tab's last pane opens nothing.

Close Pane's `InputEvent::ClosePane` runs `wolf_close_pane`, which on the tab's last pane runs that same `do_quit` check and notification, and elsewhere closes the pane as `<C-w>c` does. The front-end closes the tab that queued `close_tab`, and its window when that is the window's only tab — see [`runtime/nvim/README.md`](../runtime/nvim/README.md).

**Face B (the native menu).** `AppDelegate.handleCommandMenuItem` reads the clicked item's `NSMenuItem.tag`, decodes it with `CommandKind(ffi:)`, finds the key window's controller, and dispatches. There is no round trip through nvim — the discriminant was already in the tag.

## 6. Dispatch — `crates/wolf-macos/Sources/WolfMacOS/CommandDispatcher.swift`

`CommandDispatcher.dispatch(_:window:coordinator:originatingCwd:controller:)` is the single funnel every command flows through, so a command has one implementation regardless of face. Its switch carries no `default` case, so a new `CommandKind` fails to compile until it is handled here. See [`CommandDispatcher.swift`](../crates/wolf-macos/Sources/WolfMacOS/CommandDispatcher.swift).

Three entry points route here:

- the native menu (`AppDelegate.handleCommandMenuItem`, targeting `NSApp.keyWindow`);
- the nvim-drained path (`WolfWindowController.drainAndDispatchCommands`, passing `self` as the controller); and
- the command palette (`WolfWindowController.activatePaletteRow`, whose `.staticCommand` rows decode `row.commandKind` and dispatch the same way).

`.previewInOtherPane` and `.editInOtherPane` add a wrinkle: their core calls take a front-end-derived argument, where every other command's dispatch is argument-free. The controller delegates to `PaneContainerView.previewInOtherPane()` and `editInOtherPane()`, which ask core's pane model for the target window through `other_pane_window` (`0` to request a split) and pass it to the blocking `preview_in_other` / `edit_in_other` calls.

## 7. The editor-affecting path back into nvim

Many commands only touch the front-end (§8a). Others must change editor state, and those loop back into the captive Neovim through a fixed chain:

```
WolfCoreHandle::<method>            (crates/wolf-ffi/src/core_handle.rs)
  → WolfCore::<wrapper>             (crates/wolf-core/src/api.rs)
    → send_input(InputEvent::…)     (the ordered input channel)
      → input.rs::apply arm         (crates/wolf-core/src/input.rs)
        → nvim_command / nvim_exec_lua / nvim_echo
```

The input channel is ordered, so an editor-affecting command never races pending keystrokes. A blocking query that reads or changes editor state takes its place in the same channel: `WolfCore` queues a turn and sends the query only once the pump reaches it, so Copy yanks the selection the last key made and Preview acts on the window the last focus move chose. `rebuild_layout`, `open_terminal` and `bind_terminal` are the exceptions, and reach Neovim ahead of queued input ([`api.rs`](../crates/wolf-core/src/api.rs)).

`NewBuffer`'s and `ClosePane`'s handle methods call `WolfCore::send_input` themselves, with no wrapper of their own. A pane operation takes its wrapper through the pane model: `WolfCore::pane_op` hands the operation to core's pane model, and the `InputEvent`s it queues reach `send_input` ([`pane-model.md`](pane-model.md#layout-operations)).

Edit in Place's wrapper, `WolfCore::edit_in_place`, changes the pane model itself, whose publish queues Neovim's list of the windows that edit in place as an `InputEvent::SetInPlace`, and from a preview pane it first runs Edit's query, `wolf_edit_source` ([`pane-model.md`](pane-model.md#the-edit-in-place-command)).

An `apply` arm's RPC can wait on the user. Neovim answers a request only when its handler returns, and a prompt raised inside one holds it open: `:write` asks before overwriting a file that changed on disk, and `nvim_ui_set_focus` runs the `FocusGained` file check, whose W12 asks about a buffer changed on both sides. A request can also wait in Neovim's queue behind a half-typed chord such as `<C-w>`.

So the input pump never lets an unanswered call hold back the keystroke that would release it. Typing that arrives meanwhile waits while the pump asks Neovim for its mode. An answer that reports Neovim blocked on a key, or in a prompt mode, means it waits for input, and the pump sends it the oldest waiting key, mouse or scroll event; any other answer, as from a call that runs `:sleep` or `vim.wait`, releases nothing, and the pump asks again ([why](../notes/wolf-core/threading.md#threading-and-locking)).

Only those pass the call, one per answer and in their order. State events keep their place behind it, and so does a paste, since `nvim_paste` is not a fast call: a key sent past the call lands ahead of any paste sent before it, whether the paste is held or is the waiting call itself. In one narrow race a key also lands ahead of a call that is not waiting, when another writer holds the pipe as the call is sent ([`pump.rs`](../crates/wolf-core/src/pump.rs)).

A blocking query queued behind a call that waits on the user answers at once as waiting and is never sent, as when Neovim already waits on the user as it is asked.

The `apply` arm is a plain Ex-command, an echo into the message history, or a call into a `wolf_*` Lua helper, whose behavior is defined in [the `init.lua` contract](init-lua-contract.md), among its [on-demand helpers](init-lua-helpers.md), rather than in Rust. Core calls a helper through the `nvim_exec_lua` code its `LuaHelper` variant builds ([`lua_helper.rs`](../crates/wolf-core/src/lua_helper.rs)), so a chain ends at the helper and its arguments rather than at that code. Four worked chains span the range:

- **`SplitHorizontal`** — macOS's `WolfCoreHandle::pane_split` and GNOME's dispatch both reach `WolfCore::pane_op(PaneOp::Split(Horizontal))`, whose pane model queues a focus of the active pane's window first, → `InputEvent::SplitPane { orientation }` → `wolf_split_pane` with `"h"`.
- **`SwitchBuffer`** — `WolfCoreHandle::switch_buffer(bufnr)`, which resolves the active window live, → `WolfCore::switch_buffer(win, bufnr)` → `InputEvent::SwitchBuffer { win, bufnr }` → `wolf_switch_buffer` with `win` and `bufnr`.
- **`Terminal`** — macOS's `WolfCoreHandle::pane_toggle_drawer` and GNOME's `PaneHandle::toggle_terminal` both reach `WolfCore::pane_op(PaneOp::ToggleDrawer)`, which unzooms unless the drawer is zoomed, → `WolfCore::toggle_terminal`, which starts the drawer session when none is live → `InputEvent::ToggleTerminal { id }` → `wolf_toggle_terminal` with `id`.

  The helper's open path also emits a `drawer_open` **layout intent**, a channel separate from this command drain: core's pane model takes it through `WolfCore::sync_panes`. Terminal is the illustration that one command can drive both channels and that the two are independent.

- **`FullWidth`** — `WolfCoreHandle::toggle_full_width` → `WolfCore::toggle_full_width` → `InputEvent::ToggleFullWidth` → `wolf_toggle_full_width` with no arguments. Lifting the cap changes a pane's column count while its widget allocation holds still, so each front-end re-requests the grid size itself on the next wake: macOS through `paneContainer?.onRenderWake()`, GTK through `wolf_gnome::pane_view::PaneInner::sync_pane_grids`.

  The macOS View item is always enabled; only its checkmark tracks `is_full_width_active()`. GTK gives the command no menu item and no chord, so it has no checkmark there: its surfaces are `:WolfFullWidth` and its command palette row, which appears automatically because the palette filters on `command_action::ui_action_for` — see [Present limitations](../notes/wolf-gnome/present-limitations.md).

## 8. Checklist: adding a new command

Three flavors. Pick one, do its steps, then the shared steps at the end.

### (a) Native-only

The action lives entirely in AppKit and nvim is never touched, as with `MinimizeWindow` or the sidebar commands.

1. Add a `CommandDispatcher` arm mapping the command to its AppKit action.
2. No `InputEvent`, no `input.rs` arm, no Lua helper.

### (b) Editor-affecting

Everything in (a), plus the round trip of §7, as `Terminal`, the split commands and Edit in Place take:

1. Add a `WolfCoreHandle` method — the bridge `extern "Rust"` declaration in `crates/wolf-ffi/src/lib.rs` and its body in `crates/wolf-ffi/src/core_handle.rs` — that calls the step-2 wrapper.
2. Add that public `WolfCore` wrapper in `api.rs`, which sends the `InputEvent` through `send_input`.
3. Add the `InputEvent` variant and its `apply` arm in `input.rs`: a plain `nvim_command` or `nvim_echo`, or an `nvim_exec_lua` call into a new `wolf_*` helper in `runtime/nvim/init.lua` when the logic is non-trivial.
4. Point the dispatcher arm at the controller method that calls the handle.
5. **Regenerate the swift-bridge bindings** with `bazel run //crates/wolf-ffi:gen_bindings`, and commit `crates/wolf-ffi/generated/`.

### (c) Front-end action

Everything in (a); the dispatcher arm opens a Swift overlay or a dialog, as Command Palette, Sessions and Open Remote Folder do, or ends the tab's session, as End Session does, instead of changing editor state, so there is no `InputEvent`. `CommandPalette` is excluded from the palette's own candidate list — a palette cannot dispatch itself — so it is the one command with no palette row.

### Shared steps (every flavor)

- **Append** the `Command` variant last, inside `declare_commands!`, and never reorder: the discriminant contract is append-only.
- Append its `COMMAND_SPECS` row: id, ex_command, title, menu group. The table test in `command.rs` checks that every variant has one row at its discriminant and that its id round-trips, so nothing is bumped.
- Add the `command_kind` constant, at the value after the highest one held or retired, and its `FfiCommand::from_command` arm. `//crates/wolf-ffi:commands` drains every row and requires each row's value in order, past the retired ones, so a moved value fails it.
- Raise `PROTOCOL_VERSION` in `crates/wolf-core/src/session/protocol.rs`. A session server sends its driver the commands its core queues, each by its variant name ([sessions.md](sessions.md#the-traffic)), and a client ends its connection at a message it cannot decode, so a server that knows the command must attach no client that does not.
- Add the Swift `CommandKind` case, named the lowerCamelCase of the id, its `init?(ffi:)` arm, and its arm of `CommandKind.ffi`, the discriminant `AppMenu`'s `Tag` reads. `CommandSeamTests` reads the end of `command_kind`'s values, its retired values and each id's `command_kind` over the FFI, so a missing case or a wrong `init?(ffi:)` arm fails it, and `BridgeDiscriminantTests` checks `ffi` against `mod command_kind`.
- Add the `wolf_gnome::command_action::ui_action_for` arm. That match has no catch-all, so a new variant fails to compile in `wolf-gnome` until it is classified as a dispatched action, deferred, or without a GNOME equivalent. A dispatched command also joins `EXPECTED_DISPATCHED_IDS` in that file's tests, and becomes a row in the GTK command palette; a deferred one, or one with no GNOME equivalent, does neither.

  To reach it from the primary menu or an accelerator, add its row in `crates/wolf-gnome/src/actions.rs` — see [The accelerator namespace](../notes/wolf-gnome/the-accelerator-namespace.md) for the invariant that `parse_accel` enforces.

- Give the command its row in the `CASES` table of `crates/wolf-gnome/src/command_action.rs`'s tests, which pins its classification. `ui_action_table` requires one row per `COMMAND_SPECS` row, and `every_registered_command_maps` requires each command in exactly one row.
- If the command needs a tagged menu item, add an `AppMenu` `Tag` value and the item itself, with any accelerator. To enable it only in some states, add a case to `AppDelegate.validateMenuItem` backed by a `Snapshot` predicate bridged onto `WolfCoreHandle` — the `is_visual_mode` / `is_markdown_active` / `is_preview_active` precedent. A case may also fold in view-local state the core cannot see, as Copy's does with a preview pane's cached selection. A command with no such case, `Terminal` among them, is always enabled.
- A checkmark the snapshot answers is set in the item's `validateMenuItem` case, as Use full width for content's is from `is_full_width_active()`. A case reads nothing a session client answers with a request to its server, because AppKit validates every item of a menu at each ⌃ or ⌘ chord, so Edit's and Edit in Place's cases read the active pane's mode from the layout the pane container last applied.
- A `validateMenuItem` case gates the menu item alone. The palette row and the Ex-command reach the same dispatcher arm in every state, so where a case disables the item, the arm does nothing or refuses saying why, as Copy's and Preview's do.
- Update the affected directory READMEs and this document, then run `prettier --write` on every edited Markdown file.
