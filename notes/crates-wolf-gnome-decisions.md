# wolf-gnome decisions

Last verified at commit `b163dafd735756e06139260d1d0e58c03e2dac02`.

The rationale behind the decisions of [`crates/wolf-gnome/README.md`](../crates/wolf-gnome/README.md). Its directories have decisions files of their own: [`src/`'s](crates-wolf-gnome-src-decisions.md), [`src/pane_view/`'s](crates-wolf-gnome-src-pane_view-decisions.md), [`src/preview/`'s](crates-wolf-gnome-src-preview-decisions.md), [`src/sidebar/`'s](crates-wolf-gnome-src-sidebar-decisions.md), [`tests/`'s](crates-wolf-gnome-tests-decisions.md) and [`tests/smoke_headless/`'s](crates-wolf-gnome-tests-smoke_headless-decisions.md).

## Scope

This is the GTK 4 / libadwaita front-end: a runnable multi-window application that consumes [`wolf-core`](../crates/wolf-core/README.md) as an ordinary Rust crate dependency. It renders Neovim natively rather than embedding a terminal, so every pixel outside a preview comes from a Cairo/Pango paint of a core `Snapshot`, or of a session's `TerminalFrame` in a terminal pane. One process holds N windows of N tabs and one captive Neovim per tab; [The coordinator and its windows](wolf-gnome/the-coordinator-and-its-windows.md) owns that split.

Splits, closes, focus moves, zoom and the drawer are core's pane model's, whose published layout the pane view paints ([Pane model](../specs/pane-model.md)); a divider drag is the `gtk::Paned` handle's own gesture, sent to core as a resize of its pair, or for the terminal drawer's divider of the drawer's share.

Menu items, accelerators, and commands drained from Neovim all resolve through one `gio` action namespace, except a drained `close_tab`, which closes the tab whose Neovim queued it by handle ([Closing a tab asks its Neovim](crates-wolf-gnome-src-decisions-closing.md#closing-a-tab-asks-its-neovim)).

Files reach Neovim through `InputEvent::Open` and `InputEvent::OpenAt`, while a file from the `wolf` command, or one the picker, the sidebar or the open dialog opens while the drawer is the active pane, reaches its tab's core through `WolfCore::place_file`; [`README.md`](../crates/wolf-gnome/README.md) states each. What is durable here is that `InputEvent::OpenAt`'s edit and cursor move happen inside one input-pump step, so no other event can interleave between them.

## Platform and build

Linux only, built with Cargo inside the Nix devShell. Run everything through `nix develop --command`, because after a `flake.nix` edit an already-loaded direnv environment is stale and has no GTK.

This crate deliberately has no Bazel target at all. That absence is what keeps the GTK stack out of `wolf-core`'s Bazel dependency graph, so the one hard rule in [wolf-core's decisions](crates-wolf-core-decisions.md#the-one-hard-rule) holds under the macOS Bazel build as well as under `cargo tree`. Adding a `BUILD.bazel` here breaks that guarantee.

The devShell supplies the toolchain that the gtk-rs and `webkit6` `-sys` crates probe for (gtk4, cairo, pango, glib, gdk-pixbuf, graphene, harfbuzz, webkitgtk and libsoup), exports `WOLF_NVIM_BIN` so the pinned Neovim is never taken from `PATH`, and pins the font stack through a generated `FONTCONFIG_FILE`; [`testdata/fonts.conf`](../crates/wolf-gnome/testdata/fonts.conf)'s comments say what that file exposes and why it omits every host font directory.

The binary locates the captive `init.lua` in three branches, in order: the `WOLF_INIT_LUA` override, then `<exe dir>/../share/wolf/nvim/init.lua` when that file is there, then an `env!("CARGO_MANIFEST_DIR")` path into the checkout it was compiled in. The middle branch is what makes an installed binary work anywhere; the last is what keeps `cargo run` and every compositor smoke working, so it is passed unconditionally. The rule is a pure seam and only the two reads that feed it — the environment and `current_exe()` — belong to `app.rs`.

The override is deliberately not existence-checked while the executable-relative guess is, and the asymmetry is the point. A typed override is an instruction rather than a candidate: checking it would turn a typo into a silent fall-through to a different `init.lua`, where the failure that replaces the check is loud — Neovim launched with a missing `-u` never attaches, and the app prints `failed to start core` and opens no window.

The header bar's pane mode icons are found the same way, with no override: `<exe dir>/../share/wolf/icons` when that directory is there, else the checkout's `resources/icons/toolbar/` from `env!("CARGO_MANIFEST_DIR")`, which `pane_mode_ui.rs` adds to the display's icon theme.

This crate also has a package output, `packages.wolf-gnome` in `flake.nix`, whose install layout and the executable-relative constants are one contract rather than two. So are `bin/wolf` beside `bin/wolf-gnome` and the `wolf` command's launcher, which starts the app it finds beside its own executable. Its evidence comes from `#[ignore]`d tests that the Linux gate's package steps and a committed script run with the store path exported, not from the default suite, because a Nix builder can run none of them.

[`build.md`](../build.md) owns the commands and [`tests/packaged_layout.rs`](../crates/wolf-gnome/tests/packaged_layout.rs) the claims.

## The GUI denylist does not apply here

`wolf-core`'s "no GUI toolkit in the dependency tree" rule constrains core, not this crate. GTK is allowed here because the dependency runs `wolf-gnome` to `wolf-core` and never the reverse, so nothing this crate adds can enter core's tree.

## gtk-rs versions

The gtk-rs crates form one coherent release set: `gtk4` 0.11.x, `gdk4` 0.11.x, `libadwaita` 0.9.x, with `cairo-rs`, `pango`, and `pangocairo` at 0.22.x. `webkit6` 0.6.x belongs to that set too, requiring `gtk4` and `gdk4` at ^0.11 and `glib` and `gio` at ^0.22 — exactly what this workspace already locks. In the gtk-rs ecosystem the gtk4-rs repo and the core repo release together but carry different minor numbers, so the invariant is one coherent release set rather than one identical minor. Mismatched `-sys` minors fail to link.

`libadwaita` enables `v1_7`, which `adw::ToggleGroup`, the header bar's sidebar and pane mode controls, requires. That raises the minimum system libadwaita to 1.7; the flake pins 1.9.3, and the feature is scoped to this crate. The set builds against the flake's GTK 4.22, cairo 1.18, and pango 1.57.

`gtk4` enables `v4_12`, which the sidebar's `ListView::scroll_to` requires and which `webkit6` silently depends on as well: it names `gtk::Accessible`, a type `gtk4` gates behind `v4_10` from 0.11.4 onward, so trimming the feature below that breaks the build with an error naming accessibility and pointing at neither the feature nor `webkit6`. That raises the minimum system GTK to 4.12; the flake satisfies it, and the feature is scoped to this crate.

`cairo-rs` enables `png` for two consumers, and the second gates the suite: the ignored golden-regeneration dev aid writes a PNG with it, and the preview-appearance smoke decodes its `grim` captures with it.

## The pure seams

The crate is both a library and a binary, and the split is the most important structural fact about it. The binary is the window; the library holds every decision expressible as a function of values, so it can be unit-tested with no display server, no widget, and no Neovim.

Every seam is a free function or a plain value type. Each module's `//!` doc names its own pure seams, so the inventory sits beside the code and no cut to [`src/README.md`](../crates/wolf-gnome/src/README.md) can remove it.

The consequence is [this crate's testing posture](../crates/wolf-gnome/tests/README.md). Widget construction cannot be unit-tested at all, and is covered only by [the headless smokes](crates-wolf-gnome-tests-smoke_headless-decisions.md#the-headless-smoke-test). When you add behavior, put the decision in a seam and test it there: a rule left inside a widget closure is a rule the fast suite cannot execute, and on this platform that has repeatedly meant a rule nothing verified.

Several seams are deliberate ports of a macOS counterpart in [`WolfKeyMap`](../crates/wolf-macos/Sources/WolfKeyMap/README.md), so the two front-ends can be compared as values rather than as prose. Where one diverges, a test pins the divergence, and [`src/README.md`'s ports](../crates/wolf-gnome/src/README.md#ports-of-wolfkeymap-seams), a subdirectory's README or a doc comment states it.

Only such a divergence names the macOS front-end in this crate's sources, and its comment links the counterpart; [the wording check](../tools/lint/README.md#what-wolf_gnome_wording-checks) enforces that against a closed allowlist.

## Present limitations

What this front-end does not do, and why each gap stays, is listed in [Present limitations](wolf-gnome/present-limitations.md).
