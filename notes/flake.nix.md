# `flake.nix`

Last verified at commit `d73a3076575aaf2ed5ae4b25117131998e0035cf`.

## Single nixpkgs input

nixpkgs supplies the GTK stack, the runtime assets the package ships (Neovim, ripgrep and nvim-treesitter), and the Zig 0.17 that builds libghostty-vt, so `nix flake update nixpkgs` moves them together. An update that drops `zig_0_17`, like a libghostty-vt bump that needs another Zig minor, moves both `wolfGhosttyVt`'s Zig and `//bazel/zig`. The Rust toolchain is rust-overlay's build of [the pinned version](#rust-toolchain-pin), for the devShell and the package alike: rustc, cargo, clippy, rustfmt, and the `rust-src` and `rust-analyzer` extensions.

nixpkgs also supplies `cargo-nextest`, the Linux gate's test runner, to the Linux shell alone. An update that moves it moves the output format that `gates.sh`'s [failure excerpt](gates.sh.md#failure-output) matches, so check the excerpt against a red nextest log after one.

The single input is deliberate: do not split the runtime assets into an input of their own. An update that moves Neovim owes the full verification gate in `build.md`, because [`runtime/nvim/README.md`](../runtime/nvim/README.md), [`specs/init-lua-contract.md`](../specs/init-lua-contract.md), [`specs/edit-in-place.md`](../specs/edit-in-place.md), [the init.lua notes](runtime/nvim/init.lua.md) and the test comments state measured claims per Neovim version.

macOS pins its own Neovim and nvim-treesitter under `bazel/`, matched by hand to this lock, so an update that moves either also owes the matching `bazel/nvim` or `bazel/nvim-treesitter` bump and a run of `//bazel/treesitter-parsers:queries_compile_test` on the macOS host.

The input must not lag the host. The GTK process dlopens the host's Mesa from `/run/opengl-driver`, and that Mesa needs a glibc at least as new as the system's. A `nixpkgs` lock older than the NixOS host leaves the process on an older glibc, the driver fails to load, and WebKit's web process aborts with `Could not create default EGL display: EGL_BAD_PARAMETER`, which shows as a blank Markdown preview.

## Rust toolchain pin

One Rust version builds both platforms. `rustToolchain` names it as `rust-bin.stable."<version>"` for the devShell and the package, `MODULE.bazel` as `rust.toolchain`'s `versions`, and the workspace `Cargo.toml`, whose members inherit it, and `tools/doc-lint/Cargo.toml` as `rust-version`.

A lint or API one platform's compiler accepts is then one the other's accepts, cargo refuses an older compiler, and resolver 3 prefers dependencies whose `rust-version` the pin satisfies. `gates.sh`'s `rust-version` step runs [`rust_version_check.sh`](../tools/lint/rust_version_check.sh), which fails when they differ.

The version is the newest stable that the pinned rules_rust ships archive hashes for, in its `rust/private/known_shas.bzl`, and that rust-overlay's locked revision provides. A later one moves them together. One that rules_rust has no hashes for needs a rules_rust bump, which moves crate_universe's own cargo and so the `Cargo.Bazel.lock` checksum, and owes the fixture query in [`notes/tools/lint/BUILD.bazel.md`](tools/lint/BUILD.bazel.md#the-rustfmt-writers-fixture-query). One that rust-overlay's lock lacks needs `nix flake update rust-overlay`, which by itself moves no toolchain.

## Darwin eval laziness

`rustToolchain`, `wolfPointerInject`, `iaWriterMono`, `wolfNerdFontsSymbols`, the three treesitter bindings, `wolfNeovim`, `wolfRipgrep`, `wolfOrlando`, `wolfLighthouse`, `wolfGhosttyVtDeps`, `wolfGhosttyVt`, `craneLib`, `wolfAuditableCargo`, `wolfGnomeInputs`, `wolfPackageDeps`, `wolfGnomePackage`, `wolfPackage` and the GTK and Neovim packages are forced only when `linuxShell` or the package output is evaluated.

On Darwin `devShells.default` resolves to `darwinShell`, which references none of them, so laziness keeps them off the Darwin eval path. `wolfPointerInject` is a Wayland program that cannot build on Darwin at all; `iaWriterMono` and `wolfNerdFontsSymbols` are arch-independent data and the grammars are ordinary C, so for those the argument is the weaker "safer there than here", but the rule is the same.

Do not add a top-level reference to any of them, and do not wrap any of them in a `lib.optional` guard, which would imply the laziness argument is unsound.

The `optionalAttrs` on the `packages` output is the one deliberate guard, and it is a different thing. The prohibition is about guarding a derivation inside `linuxShell.packages`, where laziness already does the work. The output attribute set is not lazy in the same way: without the guard, `packages.aarch64-darwin.default` would exist as an attribute naming a Wayland GTK application, and `nix flake show` and `nix flake check` would try to evaluate it. The guard is on the attribute's existence, not on the derivation's value.

## Darwin shell

`darwinShell` is `mkShellNoCC` because the C toolchain on macOS is Xcode, which apple_support drives through `DEVELOPER_DIR`; the shell needs only bazelisk, the `bazel` shim, git, starpls, prettier and `python3`. Measured under `mkShell`: `cc`, `ld` and `strip` resolve to the Nix clang-wrapper 21, `xcrun` to xcbuild's, which prints `unhandled Platform key` warnings on `xcrun --find swift-format`, and `SDKROOT` to a Nix apple-sdk 14.4. Under `mkShellNoCC` all four tools resolve under `/usr/bin` and `SDKROOT` is unset.

`python3` is the same `pkgs.python3` as `linuxShell`'s, a bare interpreter, so a script behaves alike on both workers and never runs the host's `/usr/bin/python3`, which is on `PATH` too. Do not swap either side for another attribute, such as `python3Minimal` or a `withPackages` set: the shells would run different interpreters, and `tools/lint/dev_shell_test.sh` would still pass on both.

`.bazelrc`'s `--incompatible_strict_action_env` already keeps the shell's `PATH` out of build actions, so what the shell protects is the client environment: `bazel run` targets run there and call `xcrun`.

Neither is the fix for the macOS 27 `E0463: can't find crate for thiserror_impl`, which comes from rustc's own strip step, not from any tool on `PATH`; see [the `.bazelrc` notes](.bazelrc.md#exec-strip).

## Vendored Lua trees

`wolfOrlando` installs exactly what `//bazel/orlando`'s `runtime_files` filegroup carries (`plugin/`, `lua/`, `doc/` and `LICENSE*`), and the exclusions are the point: `test/`, `flake.nix`, `flake.lock`, `.luarc.json` and `README.md` are dev-only, macOS does not bundle them, and vendoring on both platforms exists so both ship the same files. An inclusive `cp -r` would be a divergence nothing else reports; `crates/wolf-gnome/tests/packaged_layout.rs` asserts the exclusions took.

The output root is the tree itself (`$out/plugin/orlando.lua`), with no inner `orlando/` directory. That differs from the Bazel TreeArtifact on purpose: `rules_apple` strips a TreeArtifact's own top-level name when copying it into `Contents/Resources/`, so Bazel has to nest, while `wolfRuntimeInstall` names the destination directory explicitly.

Neither `wolfOrlando` nor `wolfLighthouse` is in `linuxShell.packages`. The devShell must keep running the compositor smokes with neither tree beside the checkout's `runtime/nvim/init.lua`, because that binary is the control leg of the packaged-artifact comparison in `crates/wolf-gnome/tests/smoke_headless/packaged.rs`'s `the_packaged_binary_loads_the_vendored_lighthouse_and_orlando_under_cage`. Adding either tree to the shell looks like a convenience and silently destroys that control. Both are Linux-only bindings under the [Darwin eval laziness](#darwin-eval-laziness) rule.

## shellHook exports

Every `export` in `linuxShell.shellHook` must be on one of the lists below, and `cargo test -p wolf-gnome --test flake_exports` checks it in seconds, with no compositor. The packaged smokes' scrub lists are in `crates/wolf-gnome/tests/smoke_headless/scrub_lists.rs`: `PACKAGED_SCRUB_ALWAYS` takes a variable the packaged artifact must supply for itself, `PACKAGED_SCRUB_GTK_RUNTIME` the GTK runtime data `wrapGAppsHook4` replaces, and `PACKAGED_SCRUB_FONT_STACK` the pinned font stack. `KEPT_FOR_THE_COMPOSITOR`, in `crates/wolf-gnome/tests/flake_exports.rs`, takes a variable `cage` itself needs.

The packaged smokes launch the store binary under `cage`, so an export they inherit turns a claim about the store artifact into a claim about the devShell, and the smoke stays green either way. Classify a new export by asking whether the artifact must supply it, and never put one on the keep list to silence the guard. The GTK and font lists stand apart from `PACKAGED_SCRUB_ALWAYS` because some packaged smokes keep them, each for the reason its doc comment gives.

`VENDORED_TREE_EXPORTS`, in the same test file, names the exports that must stay, `WOLF_TEST_ORLANDO_DIR` and `WOLF_TEST_LIGHTHOUSE_DIR`: without them the `wolf-ffi` tests that load the vendored Lua trees pass as no-ops.

`pkgs.python3`'s setup hook exports `PYTHONPATH` (its own `site-packages`), `PYTHONHASHSEED=0`, `PYTHONNOUSERSITE=1` and `DETERMINISTIC_BUILD=1` into both shells. They are not `shellHook` exports, so the guard neither sees nor classifies them, and the packaged smokes do not scrub them, which is harmless while nothing they launch runs Python. Bazel actions never see them, under `--incompatible_strict_action_env`. `PYTHONNOUSERSITE=1` hides a developer's user `site-packages` inside a direnv-loaded shell.

## Treesitter grammar set

`wolfTreesitterLanguages` is defined by the `srcs` of `bazel/treesitter-parsers/BUILD.bazel`, and the point of vendoring on Linux is cross-platform parity, so a divergence is the bug. `crates/wolf-gnome/tests/treesitter_languages.rs` enforces both the membership and that file's alphabetical order, reading this list as one quoted name per line. Adding a language means editing this list, that `srcs`, the grammar's pin in that package's `extensions.bzl`, and `MODULE.bazel` in one change.

`c` stays although the pinned Neovim ships its own `c` parser, because taking the parser and the highlights query from the same nvim-treesitter revision is more consistent, and macOS does the same. `markdown` and `markdown_inline` are absent: Neovim ships both, macOS excludes both, and a second copy would shadow Neovim's. `python` is absent because adding it on one side would make macOS the laggard; it goes to both sides in one change.

Do not use `pkgs.tree-sitter-grammars.tree-sitter-<lang>`. Its shared object is named `parser`, not `<lang>.so`, so Neovim never resolves it; its queries are flat and in the upstream tree-sitter dialect rather than nvim-treesitter's; and its grammar revisions do not match the queries Wolf ships.

## Treesitter parsers

Each `nvim-treesitter.parsers.<lang>` derivation contains exactly `parser/<lang>.so`, so the join is `$out/parser/<lang>.so`, the runtimepath layout Neovim resolves a parser from, and no two inputs can collide.

`nvim-treesitter.withPlugins` and `.withAllGrammars` build to the same store path as the bare plugin and only set `passthru.dependencies`, which nothing here materializes, so they would deliver no parsers at all. `withAllGrammars` also costs 249.9 MiB and 313 local builds for a set far wider than the curated one. The binding is Linux-only under the [Darwin eval laziness](#darwin-eval-laziness) rule.

## Treesitter plugin tree

Upstream nvim-treesitter keeps its queries at `runtime/queries/` while `lua/` and `plugin/` sit at the archive root, and a runtimepath entry must expose all three at its top level, so the tree is assembled.

`${pkgs.vimPlugins.nvim-treesitter}/runtime` satisfies the query lookup and silently drops the other two: `vim.cmd.runtime("plugin/nvim-treesitter.lua")` finds nothing, `:TSInstall` never registers, and the pcall'd `require("nvim-treesitter").setup` becomes a no-op, so the durable `parsers_user/` install dir is reachable on macOS and not on Linux. `crates/wolf-core/tests/parsers_user.rs` catches it.

The remap mirrors `bazel/nvim-treesitter/extensions.bzl`, which lifts `runtime/queries` back to `queries` and globs `lua/**` and `plugin/**`, so both platforms present the same tree shape.

Queries stay unfiltered, unlike the curated parser list, matching the macOS package, which globs them with no per-language filter: each parser is a compile, while queries are data that cost nothing to carry. The revision is nixpkgs'. `bazel/nvim-treesitter/extensions.bzl` pins the same commit by hand, and [Single nixpkgs input](#single-nixpkgs-input) says what an update that moves it owes.

## WebKitGTK and libsoup

webkitgtk does two jobs. At build time it supplies `webkitgtk-6.0.pc`, which `webkit6-sys`'s `system-deps` probe resolves; at run time it supplies the out-of-process `WebKitNetworkProcess` and `WebKitWebProcess` helpers a `WebKitWebView` spawns, and a web view that cannot spawn them renders nothing.

The helpers are found through an absolute path compiled into `libwebkitgtk-6.0.so.4`, not through `PATH` and not through `WEBKIT_EXEC_PATH`, a name that does not appear in the library at all. So the packaged wrapper needs no `PATH` entry and no execution variable of its own. That is measured: `smoke_headless/packaged.rs`'s preview smoke launches the store binary with the devShell's exports scrubbed and gets a rendered document.

`libsoup_3` is required and not transitive here. `webkitgtk-6.0.pc` declares `Requires: glib-2.0 gtk4 libsoup-3.0 javascriptcoregtk-6.0`, and `libsoup-3.0.pc` is otherwise absent from the devShell, so without it `soup3-sys` fails to configure and the build breaks.

## Crane

crane builds both packages: `wolfPackageDeps` through `buildDepsOnly`, then `wolfGnomePackage` and `wolfPackage` through `buildPackage`, with it as their `cargoArtifacts`. The input names crane's `v0.24.0` tag, because crane's changes after it drop support for Nix below 2.35.6, and regina's Linux worker runs Nix 2.34.8.

`craneLib` writes the manifests of the dependency build's source with nixpkgs' remarshal, which the binary cache holds, rather than with crane's default writer, `crane-utils`, which a builder compiles with nixpkgs' own Rust. On regina's Linux worker that compile fetched 464 MiB and took 14 s, against 1.5 MiB and 1 s for remarshal.

`wolfAuditableCargo` is the `cargo auditable` wrapper that nixpkgs' `buildRustPackage` adds by itself, over `rustToolchain`'s cargo, so that each binary keeps the `.dep-v0` section listing its crates. crane puts its own `cargo` after a derivation's `nativeBuildInputs`, so the wrapper comes first on `PATH` wherever it sits in the list.

`buildPackage` rewrites the store paths of the Rust toolchain and of the vendored crate sources out of the files it installs. With `doNotRemoveReferencesToRustToolchain` set, each package's closure holds `rustc` and `cargo`, and a `buildRustPackage` build's holds the whole toolchain with its C compiler: on regina's Linux worker, 3.34 GB for `wolf-gnome` and 2.30 GB for `wolf`, against 1.36 GB and 0.32 GB here. `crates/wolf-gnome/tests/packaged_layout.rs` and `crates/wolf-gnome/tests/packaged_wolf.rs` fail a closure that holds `rustc`, `cargo`, a vendored crate or the dependency build.

## Dependency build

`wolfPackageDeps` compiles every crates.io crate the packages use, from a source crane cuts down to `Cargo.lock` and the workspace manifests, so its derivation stays the same across an edit to wolf's own source. With it in the store, building `wolf-gnome` compiles only `wolf-vt`, `wolf-core` and `wolf-gnome`.

It builds the selection in `wolfGnomeCargoArgs` with `wolfGnomePackage`'s inputs, through `wolfGnomeInputs`, and the two must not diverge: under another `PKG_CONFIG_PATH` the `-sys` crates' build scripts run again, as crane's `buildPackage.nix` warns, and every crate above them recompiles. `buildPhaseCargoCommand` runs `cargo build` alone, because crane's default first runs a `cargo check` whose output only a crane check derivation reads.

`wolfPackage` shares it rather than having one of its own. Its narrower selection resolves features differently for some crates, such as `tokio`, `futures-util` and `rusqlite`, which it compiles again, and its build takes 22 s on regina's Linux worker. A second dependency build would cost the worker image, and every gate that lacks it, another compile of the crates.io graph.

The Linux shell exports the dependency build's store path as `WOLF_PACKAGE_DEPS`, which nothing reads: the reference makes `nix develop` build it, so regina's worker image, which realises the dev shell, carries it, and a gate's package steps build on top of it ([measured](gates.sh.md#package-gates)). `crates/wolf-gnome/tests/flake_exports.rs` fails when the export goes.

Regina's image tag hashes `flake.nix` and `flake.lock`, not `Cargo.lock` or a manifest. After a change to either with no flake change, the image's dependency build is stale, and each gate's `nix develop` builds the dependencies before its first step, until the flake next changes.

A flake change inside a request reaches no later task's image in that request, because regina builds the image from the user's checkout, which no task of the request moves. When the change moves the dependency build, those tasks' gates and Linux commands build the dependencies too.

`nix develop` on a Linux machine builds the dependencies once whenever they change, a release compile of every crates.io crate the packages use.

## No check phase

The suite `cargo test -p wolf-gnome` runs is not a headless unit suite, and running it in the Nix build is impossible, not merely slow. Most tests launch `cage`, a wlroots compositor needing a writable `XDG_RUNTIME_DIR` at mode 0700, alongside `wtype`, `grim`, `tesseract`, `wlr-randr` and `wolf-pointer-inject`; every real-nvim test needs `WOLF_NVIM_BIN`; and `wolf-core`'s swap-recovery test needs a writable `$HOME`. The sandbox has no `/run/user/<uid>`, no `/dev/dri` for GTK's GL renderer, and no session bus.

A curated subset would run only the pure seams the checkout's `cargo test` already covers and would say nothing about the artifact. Every piece of evidence about the artifact therefore comes from outside the sandbox, through the Linux gate's [package steps](gates.sh.md#package-gates) and `./tools/wolf-package-smoke.sh`: `crates/wolf-gnome/tests/packaged_layout.rs`, the ignored packaged smokes in `crates/wolf-gnome/tests/smoke_headless/packaged.rs`, and, for `packages.wolf`, whose suite needs Neovim too, `crates/wolf-gnome/tests/packaged_wolf.rs`.

## Wrapper environment

`wrapGAppsHook4` fills the `gappsWrapperArgs` array that the package's one wrap consumes, so these flags are appended to it. A second wrap would double-wrap and shadow the hook's own `--prefix XDG_DATA_DIRS`, `GSETTINGS_SCHEMA_DIR`, `GIO_EXTRA_MODULES` and `GDK_PIXBUF_MODULE_FILE`.

`dontWrapGApps` stops the hook wrapping every file in `bin/`, and `postFixup` wraps `bin/wolf-gnome` alone, from the same array. `bin/wolf` stays the bare command: it links no GTK, and a wrapper would only hand it the app's environment. The app it launches is the wrapped `bin/wolf-gnome`, which supplies its own.

As a session server, `bin/wolf` finds its runtime beside itself instead ([Finding the runtime](../specs/sessions.md#finding-the-runtime)). `wolfRuntimeInstall` installs it, the one `postInstall` snippet `wolf-gnome` shares with `packages.wolf`, the same command with no GTK: the captive `init.lua` with its vendored siblings, the terminfo entry, links to the pinned Neovim and `rg` in `libexec/wolf/`, and links to the treesitter trees as `share/wolf/nvim-treesitter` and `share/wolf/parsers`.

Those tree links sit outside `share/wolf/nvim/` because `init.lua` takes a sibling tree before its variable ([sibling first](runtime-nvim-decisions.md#sibling-first)). Beside `init.lua`, a tree would win over this wrapper's `--set-default` values and a developer's export in the app; outside it, only a session server reads them, through the variables it sets to them when they are unset.

`postFixup` wraps with `makeShellWrapper`'s `wrapProgramShell`, not the hook's `wrapGApp`, whose wrapper is a compiled `makeBinaryWrapper` binary. Its first flag is a `--run` that records the launch environment, as [Terminal sessions](../specs/terminal-panes.md#terminal-sessions) names it, before any later flag changes a variable, so terminal panes can undo the wrapper.

The binary wrapper has no `--run`, and its `--prefix` moves or keeps a value already present, so subtracting what it added cannot tell that from the user's own value. The record names each variable a `--set`, `--set-default`, `--unset`, `--prefix` or `--suffix` in the array touches, so a flag of another kind added to the array goes unrecorded.

Every flag is `--set-default`, for reasons that differ by group. `WOLF_NVIM_BIN`, `WOLF_RG_BIN` and `WOLF_TERMINFO_DIR` are macOS parity: `TabCore.swift` sets each only when it is unset, so a developer's own export wins there too. The treesitter directories follow for consistency, and so a developer testing a work-in-progress query tree can point the packaged binary at one. `FONTCONFIG_FILE` follows so the devShell's exclusionary pin keeps winning inside `nix develop`, which keeps `paint_golden.rs` and every OCR smoke reproducible; outside the shell the packaged additive config applies.

For the same reason a `./result/bin/wolf-gnome` run from the repository root, where an active direnv has exported the pin, draws the GTK chrome from the pinned DejaVu stack rather than the desktop's UI font, so `build.md` scrubs the variable for it and the wrapper's fragment applies, as in an installed run.

`WOLF_INIT_LUA` is never set here. Setting it would make the executable-relative branch of `init_lua::resolve_init_lua` dead code, since branch 1 always wins, and would make the development override unusable on the packaged binary.

## Packaged fontconfig

`FONTCONFIG_FILE` replaces fontconfig's root configuration, so the `share/wolf/fonts.conf` fragment includes `/etc/fonts/fonts.conf` to stay additive, with its `<dir>` after the include so system fonts win ties. Fontconfig never scans `XDG_DATA_DIRS`, so the wrapper gets no font `--prefix`.

The fragment ends with a last-resort `<match target="pattern">` that appends the bundled JetBrains Mono to every pattern's family list, at lowest priority. Without it, a host with no `/etc/fonts` leaves the fragment with no rules, and the web process never paints the preview document: the pane shows only the view's own background for the window's whole life, with the process alive and silent.

That is measured on regina's Linux worker with `the_packaged_binary_opens_a_preview_under_cage`, one rule apart on the same store build. A `serif` alias to JetBrains Mono paints, as does this match; aliases for `sans-serif` or `monospace` alone do not, nor does a `serif` alias to an absent face, nor an added DejaVu directory whose installed DejaVu Serif no rule names.

There `fc-match` answers JetBrains Mono for every generic family and every family the package does not install, with or without the rule, so the rule changes no face `fc-match` answers; it only names the face in the pattern. iA Writer Mono S, which the package installs, answers as itself. One inference, unmeasured, is that WebKit's Skia font manager rejects a match whose family the pattern never named.

`append_last` after the include keeps a host's own choices first: under a host configuration with DejaVu and fontconfig's `conf.d`, `fc-match` answers the same for every generic family with and without the rule. A `serif` alias with `<prefer>` would instead put the bundled face ahead of the host's serif choices. JetBrains Mono is the face fontconfig already returns on a host with no rules.

## Terminfo entry

`wolfGhosttyVt`'s `postInstall` compiles Ghostty's `xterm-ghostty` entry from the same release tarball it builds the library from: `bazel/ghostty-vt/terminfo.zig` writes the release's `src/terminfo/ghostty.zig` as terminfo source, and nixpkgs' `tic -x` compiles it into `$out/share/terminfo`, in ncurses' letter layout (`x/xterm-ghostty`).

A libghostty-vt `zig build` skips Ghostty's resources, so nothing else builds the entry. It runs inside this derivation rather than one of its own so that Zig stays a build input of the library's derivation only, as [Building libghostty-vt](../specs/terminal-panes.md#building-libghostty-vt) states. `-x` keeps the extended capabilities such as `setrgbf`, which Neovim reads for truecolour.

`wolfRuntimeInstall` copies the entry to the private `$out/share/wolf/terminfo`, in each package, not `$out/share/terminfo`, so it cannot collide with Ghostty's own `share/terminfo` when both are installed into one profile, and the wrapper points `WOLF_TERMINFO_DIR` there.

The devShell exports the same directory as `WOLF_TEST_TERMINFO_DIR` for the `terminal_terminfo` tests and smoke, and carries `pkgs.ncurses` for the `infocmp` they run in a pane's shell. No `wolf-gnome` code reads that variable, so the packaged smokes scrub it, as they scrub `WOLF_GHOSTTY_VT_DIR`.
