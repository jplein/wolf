# Building Wolf

Wolf builds one way per platform. On Linux (NixOS) Cargo builds the [`wolf-core`](crates/wolf-core/README.md) Rust core and the [`wolf-gnome`](crates/wolf-gnome/README.md) GTK front-end inside the flake devShell. On macOS, Bazel — driven by bazelisk against the host Xcode SDK — builds `wolf-core`, the [`wolf-ffi`](crates/wolf-ffi/README.md) swift-bridge crate, and the [`wolf-macos`](crates/wolf-macos/README.md) AppKit `.app`, which requires macOS Tahoe (26) or newer and Xcode 26+. Both platforms also build [`wolf-vt`](crates/wolf-vt/README.md), the binding over libghostty-vt.

Bazel is authoritative for everything it builds. The generated Xcode project is a debugging aid and never the build of record.

## Linux and NixOS (Cargo)

### Prerequisites

- NixOS. The Linux dev environment is the `flake.nix` devShell.
- Nix with flakes enabled (`experimental-features = nix-command flakes`).
- [`direnv`](https://direnv.net/) with [`nix-direnv`](https://github.com/nix-community/nix-direnv).

### Activating the dev environment

The repo ships an `.envrc` that runs `use flake` on both Linux and macOS. Activate it once per checkout:

```sh
direnv allow
```

The Linux shell supplies the pinned Rust toolchain (`rust-src`, `rust-analyzer`, `clippy`, `rustfmt`), a pinned hermetic Neovim exported as `WOLF_NVIM_BIN`, a pinned ripgrep exported as `WOLF_RG_BIN`, a plain `python3`, the GTK4, libadwaita and WebKitGTK stack `wolf-gnome` needs, and a generated `FONTCONFIG_FILE` that pins the font stack to vendored families with no host font directory, so the offscreen golden render is reproducible.

It also carries `curl`, which the captive Neovim runs to download a missing spell file ([why](runtime/nvim/README.md#decisions)), and `strace`, `procps` and `perl`, for investigating a stall on the worker.

A nixpkgs package's version, such as WebKitGTK's, is the one at `flake.lock`'s nixpkgs revision, which `nix eval --raw --inputs-from . 'nixpkgs#legacyPackages.x86_64-linux.webkitgtk_6_0.version'` prints from the repository root on either platform. Neovim and ripgrep are nixpkgs' own; the Rust toolchain is rust-overlay's build of the version `flake.nix` pins, which `MODULE.bazel` pins for Bazel too ([why](notes/flake.nix.md#rust-toolchain-pin)).

The `shellHook` generates that file by substituting store paths into `$PWD/crates/wolf-gnome/testdata/fonts.conf`, a repo-relative template, so every `nix develop` command in this document is run from the repository root. Started anywhere else the substitution has no template to read, and the font pinning every golden render rests on is gone. Do not reach for a system `cargo`, `rustc`, `nvim` or `rg` — `flake.nix` pins all four, and builds and tests must run inside the shell.

`WOLF_NVIM_BIN` is the only way core and its tests locate Neovim: never `PATH`, never a scan of `/nix/store`. Unset, `WolfCore::start` fails with `NvimError::BinNotSet` and the wolf-core and wolf-ffi integration tests panic loudly rather than skip, wolf-ffi's unless `WOLF_TEST_ALLOW_NVIM_SKIP=1`. `WOLF_RG_BIN` locates ripgrep the same way; unset, content search degrades to an empty session carrying an error.

Two more exports name vendored Neovim assets rather than binaries. `WOLF_NVIM_TREESITTER_DIR` points at a runtimepath-shaped nvim-treesitter tree, [assembled](notes/flake.nix.md#treesitter-plugin-tree) with `queries/`, `lua/` and `plugin/` as siblings, and `WOLF_PARSERS_DIR` at a `symlinkJoin` of compiled grammars laid out as `parser/<lang>.so`. The captive `init.lua` reads both as the fallback half of its treesitter gate — see [`runtime/nvim`](runtime/nvim/README.md), which owns the resolution order and what the gate delivers.

`WOLF_GHOSTTY_VT_DIR` names the libghostty-vt install prefix that `crates/wolf-vt/build.rs` links `lib/libghostty-vt.a` from, and unset, that build script panics. Unlike the two trees it is compiled: no binary cache holds it, so the first `nix develop` builds it locally with nixpkgs' Zig, which is an input of that derivation only and not of the shell. [Building libghostty-vt](specs/terminal-panes.md#building-libghostty-vt) owns the pin and the flags.

After editing `flake.nix`, run through `nix develop --command`. An already-loaded direnv environment is stale until the shell is re-entered, and a stale one has no GTK.

### Running the packaged release build

To run the packaged Nix release build without adding it as an input to your NixOS configuration, run these commands:

```sh
nix build .#wolf-gnome
env -u FONTCONFIG_FILE ./result/bin/wolf-gnome
```

`nix build` resolves `.` from the repository root, where an active direnv has exported the devShell's pinned `FONTCONFIG_FILE`. The wrapper sets that variable only as a default, so left exported it draws the GTK chrome from the pinned DejaVu stack rather than the desktop's UI font; scrubbing it lets the wrapper's fragment apply, as in an installed run.

### Building and testing

```sh
cargo build                                   # the whole workspace
cargo test                                    # every crate
cargo test -p wolf-core                       # one crate
cargo run -p wolf-core --example grid_dump    # headless dump of the rendered grid
nix develop --command cargo run -p wolf-gnome # the GTK application, unoptimized
```

On macOS the same example runs as `bazel run //crates/wolf-core:grid_dump`, staged with the pinned nvim and `init.lua` like the real-nvim tests.

These select cargo's default profiles — `dev` for a build or a run, `test` for a test target — and write into `target/debug`; [the optimized build](#the-optimized-build) is a separate command and a separate output directory.

Most tests spawn the pinned Neovim as a real child process rather than a mock, and they stay headless: `nvim --embed` speaks msgpack-RPC over stdio and needs no TTY, so the suite is safe to run unattended. Cargo discovers every `tests/*.rs`, so nothing needs wiring on this path. Each test binary runs at most the root `.cargo/config.toml`'s `RUST_TEST_THREADS` of its tests at once, and an exported value wins ([test threads](crates/wolf-test-support/README.md#test-threads)).

`cargo test` also runs the rustdoc doctests in `src/**`, which `rust_test` does not. A doctest is therefore Linux-only coverage, the exact mirror of the Bazel wiring gap under [Running the tests](#running-the-tests): a fenced or indented block in a `//!` or `///` comment compiles as Rust unless it is tagged `text` or `ignore`, and a prose list that only looks like code fails there and nowhere else.

The file-open smokes run the `wolf` command beside the app binary, `target/debug/wolf`, which `cargo build` and `cargo test` build for the whole workspace but a bare `cargo test -p wolf-gnome` does not: run `cargo build -p wolf-core --bin wolf` first, or the smokes fail naming it.

What each target covers lives with the tests: [`wolf-core/tests`](crates/wolf-core/tests/README.md), [`wolf-ffi/tests`](crates/wolf-ffi/tests/README.md), [`wolf-gnome/tests`](crates/wolf-gnome/tests/README.md). The GTK end-to-end smokes run in that suite rather than opting in: they launch the real window under `cage`, a headless Wayland compositor, and drive it with `wtype`, `grim`, `tesseract`, `wlr-randr`, which resizes the headless output, and [`wolf-pointer-inject`](tools/wolf-pointer-inject/README.md), each scenario under `dbus-run-session`. All of them come from the devShell, and the smokes fail loudly rather than skipping when one is missing, since absence means the suite is running outside `nix develop`.

Several cages run at once. `WOLF_SMOKE_JOBS=<n>` sets how many, and `1` runs them serially; unset, the count is `available_parallelism` divided by `DEFAULT_SMOKE_JOBS_CPUS_PER_CAGE`, clamped to between 1 and `DEFAULT_SMOKE_JOBS_CAP`, whose doc comment in `crates/wolf-gnome/tests/smoke_headless/main.rs` carries the measured wall times. Two `cargo test` runs share no socket or file, but each sizes its slots for the whole host, so never overlap them: together they oversubscribe the CPU and stretch the scenarios' fixed settles.

libtest's threads bound the cages too, so a `WOLF_SMOKE_JOBS` above that `RUST_TEST_THREADS` runs no more cages unless `RUST_TEST_THREADS` is exported as high, which fails wolf-core's `test_threads`, so export it only for a run without that test, such as `cargo test -p wolf-gnome` ([test threads](crates/wolf-test-support/README.md#test-threads)).

Where `TMPDIR` shares a journalled filesystem with `target/`, as on regina's Linux secondary, a real-Neovim wait in a `cargo test` started right after a relinking build can time out while that build's output is written back. Run `sync` between building and testing, as the gate does, for example `cargo test --no-run && sync && cargo test`. [The gate's notes](notes/gates.sh.md#linux-gates) have the measurement.

### The optimized build

From the repository root, for the reason [Activating the dev environment](#activating-the-dev-environment) gives, and because a checkout binary resolves the captive `init.lua` out of the checkout it was compiled in — the last of the three branches [Platform and build](notes/crates-wolf-gnome-decisions.md#platform-and-build) states, and the one [the Nix package](#the-nix-package) does not take:

```sh
nix develop --command cargo build --release
nix develop --command cargo run --release -p wolf-gnome
nix develop --command ./target/release/wolf-gnome  # no cargo in the process tree; what a profiling session wants
```

The profile is optimized, unwinding, and carries the line tables a profiler and a release panic backtrace need to resolve a `file:line`. The per-key reasons, and the list of keys deliberately left unset, are in [the `Cargo.toml` notes](notes/Cargo.toml.md#release-profile), which the comment above `[profile.release]` links — read them before retuning anything.

No cargo step of [the verification gate](#the-verification-gate) builds this profile into `target/release`. `cargo test`, `cargo clippy --workspace --all-targets` and `cargo build --workspace --all-targets` all select `dev` and `test`, so an optimized build never sweeps into an ordinary run — the Linux counterpart of `WolfRelease`'s `manual` tag. The Linux gate's `package` step builds it only inside the Nix build of [the package](#the-nix-package), which reuses nothing from `target/`, and `package-smokes` launches that binary. `cargo test --release` reuses the `target/release` artifacts, for the reason those notes give.

Two commands are the release evidence:

```sh
nix develop --command cargo test --release -p wolf-gnome --test release_profile -- --nocapture
nix develop --command cargo test --release -p wolf-gnome --test smoke_headless -- \
  --exact editor::window_renders_typed_text_under_cage \
          preview::preview_pane_renders_and_edit_source_returns_under_cage
```

What each of them covers belongs with the tests, in [`wolf-gnome/tests/smoke_headless`](crates/wolf-gnome/tests/smoke_headless/README.md).

Outside the devShell the binary resolves every library it links through store RPATHs, but lacks the environment, and fails along two paths. With no display it prints `Gtk-WARNING: Failed to open display` and exits 1. With a display but none of the devShell's exports it logs a `GLib-GIO-CRITICAL` about `g_settings_schema_source_lookup`, which is no abort, then `failed to start core: WOLF_NVIM_BIN is not set`, and exits 0 having opened no window.

### The Nix package

`packages.wolf-gnome`, and `packages.default` as the same derivation, is the installed Linux application. It exists on Linux systems only, behind an `optionalAttrs` guard that keeps a Wayland GTK derivation off the Darwin evaluation path.

```sh
nix build .#wolf-gnome --no-link --print-out-paths
```

Do not record the printed path as a fact: the derivation is input-addressed over everything under `crates/`, so editing a comment in a test file gives a different output. A cold build is a full release compile of the workspace with no `target/` reuse, so budget minutes rather than seconds.

| Path                    | Contents                                                                            |
| ----------------------- | ----------------------------------------------------------------------------------- |
| `bin/`                  | the app's wrapper, the binary it execs, and the unwrapped `wolf` command            |
| `share/wolf/nvim/`      | the captive `init.lua`, with sibling `orlando/` and `lighthouse/` trees             |
| `share/wolf/fonts.conf` | the additive fontconfig fragment `FONTCONFIG_FILE` defaults to                      |
| `share/wolf/terminfo/`  | the compiled `xterm-ghostty` entry `WOLF_TERMINFO_DIR` defaults to                  |
| `share/applications/`   | `org.wolf.Wolf.desktop`                                                             |
| `share/icons/hicolor/`  | `org.wolf.Wolf` at 48, 64, 128 and 256 px, plus a scalable SVG                      |
| `share/fonts/truetype/` | iA Writer Mono S, JetBrains Mono and Symbols Nerd Font Mono                         |
| `share/licenses/`       | iA Writer Mono S's licence, and Symbols Nerd Font Mono's licence and icon-set table |

The wrapper sets `WOLF_NVIM_BIN`, `WOLF_RG_BIN`, `WOLF_NVIM_TREESITTER_DIR`, `WOLF_PARSERS_DIR`, `WOLF_TERMINFO_DIR` and `FONTCONFIG_FILE` as defaults, so an exported value of any of them still wins ([why](notes/flake.nix.md#wrapper-environment)). It never sets `WOLF_INIT_LUA`.

A NixOS configuration consumes the flake as an input:

```nix
{
  inputs.wolf.url = "github:jplein/wolf";
  inputs.wolf.inputs.nixpkgs.follows = "nixpkgs";
  # then, from a module that has the flake in scope:
  environment.systemPackages = [ wolf.packages.${pkgs.system}.wolf-gnome ];
}
```

The `follows` line is not optional in practice. The application loads the host's graphics driver from `/run/opengl-driver`, and that driver needs a glibc at least as new as the system's. Built against an older `nixpkgs` than the host, the window still draws but WebKit's web process aborts with `Could not create default EGL display: EGL_BAD_PARAMETER`, leaving the Markdown preview blank. A `result` built from this repository's own lock has the same exposure, so run `nix flake update nixpkgs` when it falls behind the host.

That update moves Neovim, ripgrep and nvim-treesitter too, so run [the full verification gate](#the-verification-gate) after it. A consumer's `follows` line likewise makes the package take all three from the host's `nixpkgs` rather than the revision this repository tested.

Listing it in `fonts.packages` as well makes the two editor families available system-wide, because they are installed at the layout fontconfig scans; the application needs no such listing, since it resolves them through its own `FONTCONFIG_FILE`.

Nothing about the artifact is checked inside the build sandbox. `doCheck` is off, because the suite needs a compositor and a graphics device a Nix builder has none of, so the tests that read or launch the artifact run outside it. The Linux verification gate builds the package and runs them as steps of its own ([why](notes/gates.sh.md#package-gates)), and this script runs them alone:

```sh
./tools/wolf-package-smoke.sh
```

It prints the store path it resolved before it starts, since that path is the subject of everything the run reports, and it must not overlap another `cargo test`, for the reason [Building and testing](#building-and-testing) gives. What those tests assert belongs with them, in [`wolf-gnome/tests`](crates/wolf-gnome/tests/README.md).

## macOS (Bazel)

None of this can be built or verified from the Linux devShell. The cross-platform findings a task could not close are in [macos-followups.md](notes/macos-followups.md).

### Prerequisites

- macOS Tahoe (26) or newer with Xcode 26+ installed at `/Applications/Xcode.app`. The Bazel C and link toolchain (apple_support) drives the host Xcode SDK through `DEVELOPER_DIR`, which both `.bazelrc` and the dev shell set. This matters because `rusqlite`'s bundled SQLite is compiled from C through `cc`.
- Nix with flakes, plus `direnv` and `nix-direnv`, as on Linux.

### Activating the dev environment

The same `.envrc` selects the Darwin shell:

```sh
direnv allow
```

The Darwin shell supplies bazelisk (exposed as both `bazelisk` and a `bazel` shim), git, starpls, prettier and `python3`, and exports `DEVELOPER_DIR`. It deliberately carries no C toolchain, so `cc`, `strip`, `xcrun` and the SDK all resolve to Xcode ([why](notes/flake.nix.md#darwin-shell)), and no Rust toolchain and no GUI packages: `rules_rust` downloads rustc at the version the Linux shell's is pinned to, and the Rust dependencies resolve from the workspace `Cargo.toml` and `Cargo.lock` through `crate_universe`. It carries no Zig either: Bazel downloads the pinned Zig and builds libghostty-vt with it in a build action, [`//bazel/ghostty-vt`](bazel/ghostty-vt/README.md). Every command below is written `bazel`, which is the bazelisk shim.

bazelisk reads the Bazel version from `.bazelversion` and fetches it. `MODULE.bazel` (bzlmod) pins the rule sets and is authoritative for their versions; `MODULE.bazel.lock` and `Cargo.Bazel.lock` are committed, so a clean checkout builds without resolving anything.

### Building

```sh
bazel build //crates/wolf-core:wolf_core
bazel build //crates/wolf-ffi:wolf_ffi
```

### Repinning Rust dependencies

After changing a crate's Cargo dependencies, regenerate the `crate_universe` lock by repinning against any Rust target:

```sh
CARGO_BAZEL_REPIN=1 bazel build //crates/wolf-core:wolf_core
```

Commit the updated `Cargo.Bazel.lock`, and `MODULE.bazel.lock` when the repin moves it. Repin after a feature change too, not only after adding a crate: enabling a feature moves the Bazel lockfile even when no node joins the graph. A `rules_rust` bump needs the repin too, because the lock's checksum covers crate_universe's own version and its host cargo and rustc, which follow the `rules_rust` release.

## Building the macOS app

Two targets produce the same `Wolf.app`, code-signed ad-hoc for development, with a minimum OS of 26.0. They differ only in configuration.

### The development build

```sh
bazel build //crates/wolf-macos:Wolf
bazel run   //crates/wolf-macos:Wolf
```

This is the fast-iteration build: fastbuild, Swift at `-Onone`, Rust unoptimized. Every test target and the generated Xcode project build against it. It is substantially slower at runtime than the optimized build, so its timings are not what a user experiences.

### The optimized build

```sh
bazel build //crates/wolf-macos:WolfRelease
ZIP=$(bazel cquery --output=files //crates/wolf-macos:WolfRelease 2>/dev/null)
APP="${ZIP%.zip}_archive-root/Wolf.app"
```

`:WolfRelease` produces the same bundle as `:Wolf` with the whole graph — Swift, Rust, and the treesitter parsers — built at `-c opt`, without `-c opt` on the command line. Build this for real use, for installing, and for any performance measurement. The rule, and the reason it is a transition rather than an alias, are documented in [`crates/wolf-macos/release.bzl`](crates/wolf-macos/release.bzl) and [wolf-macos's decisions](notes/crates-wolf-macos-decisions.md#why-wolfrelease-is-a-custom-rule).

**Resolve the path from `cquery` every time; `bazel-bin` holds neither bundle.** `bazel-bin` symlinks the bin directory of the top-level configuration, and `macos_application` builds below a transition of its own, so `:Wolf` resolves under a `-fastbuild-macos-` output directory and `:WolfRelease` under an `-opt-macos-` one. Both names embed a platform hash that is not a stable contract, so use the command rather than a literal path.

For both targets `macos_application` declares `Wolf.zip` as its output; the unzipped bundle under `<name>_archive-root/` is an undeclared sibling that the bundling and signing action leaves in the same directory. Nothing tracks it, so if it is ever missing, `ditto -x -k "$ZIP" "${ZIP%.zip}_archive-root"` recreates it.

`WolfRelease` is tagged [`manual`](#running-the-tests), so its first build is a full rebuild in a second configuration — every Rust crate, both Swift modules, the treesitter parsers, actool, code signing — which roughly doubles the on-disk output footprint. Incremental rebuilds within either configuration are unaffected.

Nothing automated guards the transition, and the failure mode is silent: a broken one launches a working `-Onone` app. Two checks:

```sh
bazel aquery --output=text 'mnemonic("ExecutableSymlink", //crates/wolf-macos:WolfRelease)'
ls -l "$APP/Contents/MacOS/Wolf"
```

The aquery action's input path must contain `-opt-`; a `-fastbuild-` input is the bug. The action's own configuration reads `darwin_arm64-fastbuild`, which is the top-level target's config and is expected. The size check is the conclusive one: the main binary is about 8.26 MB optimized against about 25.4 MB for fastbuild, roughly three times smaller.

### Installing the app

```sh
bazel run //crates/wolf-macos:InstallWolf
```

Builds `:WolfRelease` and installs it to `~/Applications/Wolf.app`, replacing any bundle already there. Because the installer depends on `:WolfRelease` rather than on `:Wolf`, the installed app is always the optimized one; there is no separate build step to forget and no way to install an `-Onone` bundle by mistake. How it extracts and registers the bundle is in [its notes](notes/crates/wolf-macos/install_wolf.sh.md).

### The measured penalty

Measured on the dev host with the same capture protocol (steady-state window, typing only), fastbuild against `-c opt`:

| bucket        | default (`-Onone`) | `-c opt` (`-O`) | change |
| ------------- | ------------------ | --------------- | ------ |
| `ctrl.wake`   | 4.85 ms            | 0.51 ms         | -89%   |
| `prev.render` | 25.63 ms           | 6.17 ms         | -76%   |
| `draw`        | 21.87 ms           | 14.64 ms        | -33%   |
| `pane.glyphs` | 18.96 ms           | 14.00 ms        | -26%   |
| `pane.read`   | 0.67 ms            | 0.07 ms         | -90%   |
| `prev.html`   | 2.23 ms            | 2.31 ms         | ~0%    |

Main-thread busy falls from 73% to 34%; per keystroke, roughly 70 ms to roughly 36 ms. Two buckets act as controls and are what make this credible: `prev.html` is flat because it is a `loadHTMLString` call into WebKit, a system framework that is already optimized, and `pane.glyphs` gains least because its cost is dominated by CoreText. `prev.render` at -76% is the Rust side, so the transition is not a Swift-only story.

### Regenerating the swift-bridge bindings

The Swift and C bindings under `crates/wolf-ffi/generated/` are committed. After changing the `#[swift_bridge::bridge]` module, regenerate and commit them:

```sh
bazel run //crates/wolf-ffi:gen_bindings
```

`gen_bindings` writes in-tree because it reads `BUILD_WORKSPACE_DIRECTORY`, which only `bazel run` provides — a genrule cannot write into the source tree. Until they are regenerated, [`//crates/wolf-ffi:generated_bindings`](crates/wolf-ffi/tests/generated_bindings.rs) fails, under `bazel test //...` and `cargo test` alike.

### Generating the Xcode project

```sh
bazel run //crates/wolf-macos:xcodeproj
```

The output `.xcodeproj` is uncommitted and `.gitignore`d, and exists for LLDB and IDE debugging only.

### What the bundle ships

The `.app` is self-contained, so a double-clicked bundle runs with no shell environment. [`crates/wolf-macos/README.md`](crates/wolf-macos/README.md) has the inventory, with a link to the `//bazel` package behind each entry, and `bundle_layout_test` asserts it. Exported `WOLF_NVIM_BIN`, `WOLF_RG_BIN`, `WOLF_TERMINFO_DIR` and `WOLF_INIT_LUA` values override their bundled counterparts, so a development override still wins.

## The `wolf` command

The [`wolf` command](specs/cli-and-file-open.md) is a binary of `wolf-core`, built on each platform as:

```sh
cargo build -p wolf-core --bin wolf    # Linux: target/debug/wolf
bazel build //crates/wolf-core:wolf    # macOS: bazel-bin/crates/wolf-core/wolf
```

Run the built binary by its path from the directory a relative `PATH` should resolve against. `bazel run` would start it in its runfiles tree, where a relative `PATH` resolves instead.

On macOS, `:Wolf` and `:WolfRelease` bundle it at `Wolf.app/Contents/Resources/bin/wolf`, through the `:wolf_cli_tree` copy of `//crates/wolf-core:wolf`, and the app's Install `wolf` Command links `/usr/local/bin/wolf` to it ([`crates/wolf-macos`](crates/wolf-macos/README.md#the-wolf-command-and-finder)).

The command reaches Wolf through a socket in `state_dir()`, which `WOLF_STATE_DIR` overrides, and both apps listen on it from launch. With nothing listening, the command on macOS launches `Wolf.app` by bundle identifier unless `WOLF_STATE_DIR` is set, and on Linux it starts the `wolf-gnome` beside it, whatever `WOLF_STATE_DIR` says; with no `wolf-gnome` there it exits `2` saying Wolf is not running ([why](notes/wolf-core/opening-files.md#opening-files-from-outside-wolf)).

## Running the pinned Neovim

The Linux dev shell exports the pinned binary as `WOLF_NVIM_BIN` ([Activating the dev environment](#activating-the-dev-environment)). The Darwin shell exports none and puts no `nvim` on `PATH`, so on macOS build its tree and print the binary's absolute path, from the repository root. `--symlink_prefix=/` keeps the build from making `bazel-*` links in the checkout:

```sh
nvim=$(nix develop --command sh -c 'bazel build --symlink_prefix=/ //bazel/nvim:nvim_tree && echo "$(bazel info execution_root)/$(bazel cquery --output=files //bazel/nvim:nvim_tree)/nvim/bin/nvim"')
```

[`tools/nvim-probe.sh`](tools/README.md#the-neovim-probe) asks that Neovim a question on either platform. It starts it headless and clean in a scratch directory, runs the steps it is given in order, and prints one line per read. This prints `42`, `"i"` and `["hello"]`, one to a line:

```sh
nix develop --command tools/nvim-probe.sh --keys ':let g:x = 6 * 7<CR>ihello' --eval g:x --mode --lines
```

## Reading a crate's source

On macOS, Bazel fetches a crate's source into its output base: any crate `Cargo.Bazel.lock` pins, a Linux-only one such as `gdk4` too. A task's output base starts with no `external/`, so fetch the crate first. Neither command writes in the checkout, and `--lockfile_mode=error` keeps them from rewriting `MODULE.bazel.lock`:

```sh
nix develop --command bazel fetch --lockfile_mode=error --repo=@@rules_rust++crate+crates__<crate>-<version>
nix develop --command sh -c 'ls "$(bazel info --lockfile_mode=error output_base)/external/rules_rust++crate+crates__<crate>-<version>"'
```

On Linux, Cargo keeps a fetched crate in its registry, since the dev shell sets no `CARGO_HOME` and the repository vendors nothing. On regina's Linux secondary a task's `$HOME` starts with no `.cargo`, so the registry holds a crate only once a `cargo` command of the task has fetched it:

```sh
ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/<crate>-<version>
```

The C headers a `-sys` crate binds come from the dev shell: `pkg-config --variable=includedir gtk4` prints GTK's include directory.

## Running the tests

This section is the macOS Bazel path. On Linux the whole suite is `cargo test`, under [Building and testing](#building-and-testing) above. On either platform `./gates.sh` runs the suite together with every other gate; see [The verification gate](#the-verification-gate).

Flakes not yet fixed, with their signatures and rates, are listed in [`notes/known-flakes.md`](notes/known-flakes.md).

Let Bazel expand the pattern rather than naming targets one by one:

```sh
bazel test //...              # everything
bazel test //crates/...       # the Rust and Swift crate tests
bazel test //bazel/...        # the vendored-asset tree tests
bazel test //crates/wolf-core:state_unit --test_output=all \
  --test_arg=--exact --test_arg=state_dir_honors_env_override   # one Rust test
bazel test //crates/wolf-macos:WolfKeyMapTests --test_output=all \
  --test_filter=FrameStatsTests/testIsEnabledTable              # one XCTest
```

`--test_filter=<Class>/<method>` selects one XCTest method, and `--test_filter=<Class>` one class; `--test_arg=--exact` filters no XCTest. rules_swift treats the filter as a regular expression and runs every test whose `<Class>/<method>` contains a match, so `PaneTree` also selects `PaneTreeWeightsTests`. A comma-separated list matches nothing: it fails with `ERROR: No tests were executed` and exits 3. Select several classes with an alternation, as `'--test_filter=^(CellMetricsMathTests|FrameStatsTests)/'`.

A real-Neovim target runs at most `NVIM_TEST_THREADS` of its tests at once ([test threads](crates/wolf-test-support/README.md#test-threads)).

Targets tagged `manual` are excluded from wildcard expansion: the optimized `//crates/wolf-macos:WolfRelease` build with `:InstallWolf`, which is built on it, and the `//tools/lint` fix targets. A plain `bazel test //...` therefore never pulls in an opt rebuild or rewrites a file, while it does run every `//tools/lint` check. Run the `manual` targets explicitly.

Tests run in the default configuration, not `-c opt`, and that is deliberate rather than an oversight. `bazel test -c opt //crates/wolf-macos:WolfKeyMapTests` fails to build, because `@testable import` requires `-enable-testing`, which rules_swift passes only in non-opt compilation modes. Test in the default configuration and ship the optimized build. `//crates/wolf-macos:bundle_layout_test` runs against `:Wolf` for a related reason: bundle layout is configuration-independent, so a release variant would add a full opt build to every sweep for no added coverage.

Bazel does not discover test files, or any other file. A new `tests/*.rs` or Swift test file runs only once it is wired into a target in the owning `BUILD.bazel`, and until then it is a silent macOS-only gap that `cargo test` hides. A non-Rust asset a module `include_str!`s likewise needs the owning `rust_library`'s `compile_data` glob widened, or it compiles under Cargo and fails under Bazel.

The rule is in [`CLAUDE.md`](CLAUDE.md); the runfiles and tags each kind of Rust test needs are in the "Adding a test file" sections of [`wolf-core/tests`](crates/wolf-core/tests/README.md), [`wolf-ffi/tests`](crates/wolf-ffi/tests/README.md) and [`wolf-vt/tests`](crates/wolf-vt/tests/README.md), and the Swift `srcs` lists are described in [`wolf-macos/Tests`](crates/wolf-macos/Tests/README.md#adding-a-test-file).

What each target covers belongs with the code it tests:

| Suite                                                                                    | Covers                                                                                   |
| ---------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| [`//crates/wolf-core:*`](crates/wolf-core/tests/README.md)                               | Core against a real pinned Neovim, plus the headless pure modules.                       |
| [`//crates/wolf-ffi:*`](crates/wolf-ffi/tests/README.md)                                 | The bridge surface, most of it live across the FFI boundary.                             |
| [`//crates/wolf-vt:*`](crates/wolf-vt/tests/README.md)                                   | The libghostty-vt binding, headless.                                                     |
| [`//crates/wolf-macos:WolfKeyMapTests`](crates/wolf-macos/README.md)                     | The AppKit-free Swift seams, through XCTest.                                             |
| [`//crates/wolf-macos:WolfMacOSTests`](crates/wolf-macos/Tests/WolfMacOSTests/README.md) | What AppKit views from `WolfMacOS` draw, rendered offscreen, through XCTest.             |
| `//crates/wolf-macos:bundle_layout_test`                                                 | The built `.app`'s resource layout, `wolf` command, document types and version.          |
| `//crates/wolf-macos:install_wolf_test`                                                  | The installer, run on a synthetic archive with a temporary home and a fake `lsregister`. |
| [`//bazel/...`](#repinning-a-vendored-asset)                                             | One test per vendored asset, asserting the assembled tree.                               |

### The app-launch smoke

```sh
./tools/wolf-macos-app-smoke.sh                        # inside the dev shell
nix develop --command ./tools/wolf-macos-app-smoke.sh  # outside it
```

It builds `//crates/wolf-macos:Wolf` and launches the real bundle twice, checking the drained Ex-command route and a zoom across quit and relaunch; the module docstring of [`tools/wolf-macos-app-smoke.py`](tools/wolf-macos-app-smoke.py) has what it covers. Run it after changing that route, Zoom Pane, state persistence or the launch restore.

It is not a Bazel target and no gate runs it, because `bazel test //...` and a gate must never take over the desktop. It refuses with exit 2 outside this user's unlocked GUI session, and [its notes](notes/tools/wolf-macos-app-smoke.sh.md#why-these-refusals) list every refusal. Running it inside tmux is fine.

**It takes over the desktop for a few minutes.** It needs an unlocked screen, opens Wolf windows and drives them, so type nothing into them until it exits.

Its exit codes, and the run directory a failure keeps, are in the module docstring of `tools/wolf-macos-app-smoke.py`.

## Repinning a vendored asset

Every third-party asset the app bundles or links, and the Zig that builds libghostty-vt, is downloaded by a bzlmod module extension under `bazel/`, sha256-pinned, with no system or `PATH` dependency. Each package owns its pin, its assembly, and its bump procedure:

| Package                                                                              | Pinned                                           | Test                                          |
| ------------------------------------------------------------------------------------ | ------------------------------------------------ | --------------------------------------------- |
| [`//bazel/nvim`](bazel/nvim/README.md)                                               | Neovim, per-arch release tarball                 | `:nvim_version_test`                          |
| [`//bazel/rg`](bazel/rg/README.md)                                                   | ripgrep, per-arch release tarball                | `:rg_version_test`                            |
| [`//bazel/orlando`](bazel/orlando/README.md)                                         | The orlando plugin                               | `:orlando_tree_test`                          |
| [`//bazel/lighthouse`](bazel/lighthouse/README.md)                                   | The lighthouse colorscheme                       | `:lighthouse_tree_test`                       |
| [`//bazel/nvim-treesitter`](bazel/nvim-treesitter/README.md)                         | The markdown queries provider                    | `:nvim_treesitter_tree_test`                  |
| [`//bazel/nvim-treesitter-textobjects`](bazel/nvim-treesitter-textobjects/README.md) | The textobjects plugin                           | `:nvim_treesitter_textobjects_tree_test`      |
| [`//bazel/treesitter-parsers`](bazel/treesitter-parsers/README.md)                   | The host-compiled grammars                       | `:parsers_tree_test`, `:queries_compile_test` |
| [`//bazel/jetbrains-mono`](bazel/jetbrains-mono/README.md)                           | JetBrains Mono                                   | `:jetbrains_mono_tree_test`                   |
| [`//bazel/ia-writer-mono`](bazel/ia-writer-mono/README.md)                           | iA Writer Mono S                                 | `:ia_writer_mono_tree_test`                   |
| [`//bazel/nerd-fonts-symbols`](bazel/nerd-fonts-symbols/README.md)                   | Symbols Nerd Font Mono                           | `:nerd_fonts_symbols_tree_test`               |
| [`//bazel/zig`](bazel/zig/README.md)                                                 | Zig, per-arch release tarball, a build tool only | `:zig_version_test`                           |
| [`//bazel/ghostty-vt`](bazel/ghostty-vt/README.md)                                   | libghostty-vt, source and deps tarballs          | `//crates/wolf-vt:binding`                    |

Every bump has the same four steps, and each package README gives the exact commands for its own archive layout: change the version or commit in that package's `extensions.bzl`, recompute and update the sha256, regenerate and commit `MODULE.bazel.lock` (a plain build does this, since `.bazelrc` sets `--lockfile_mode=update`), then re-run that package's test.

Some of them move together. `//bazel/nvim-treesitter` and `//bazel/treesitter-parsers` are bumped in one change, with the re-runs [its README](bazel/nvim-treesitter/README.md) lists, plus `//crates/wolf-ffi:treesitter_parser_abi`, the proof that a shipped parser is ABI-compatible with the pinned Neovim.

The libghostty-vt release is pinned twice, in `//bazel/ghostty-vt` and as `wolfGhosttyVtPin` in `flake.nix`, and a bump changes both. A bump to a release that needs another Zig minor also moves `//bazel/zig` and the flake's `zig_0_17`; [Building libghostty-vt](specs/terminal-panes.md#building-libghostty-vt) owns that rule.

## Logging (`WOLF_LOG`)

`wolf-core` emits `tracing` diagnostics gated by `WOLF_LOG`, using standard [`EnvFilter`](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html) directive syntax and defaulting to `warn`. The process-global subscriber writes to stderr. It is installed by the first `wolf_ffi_start` call on macOS, where `bazel run` launches the inner binary with stderr inherited, and by `wolf_gnome::app::run` on Linux, so in both the lines land in the terminal:

```sh
WOLF_LOG=wolf_core=debug bazel run //crates/wolf-macos:Wolf                  # macOS
WOLF_LOG=wolf_core=debug nix develop --command cargo run -p wolf-gnome    # Linux
```

The default `warn` level surfaces the RPC-timeout warning naming the wedged call, and every error Neovim answers an input event's request with. `wolf_core=debug` adds per-RPC timing and file-search root resolution.

## Frame-time instrumentation

Both front-ends carry an off-by-default measurement of the keystroke-to-pixel path, over the same three variables: `WOLF_FRAME_STATS=1` arms it, `WOLF_FRAME_STATS_INTERVAL` sets the report period in seconds, and `WOLF_FRAME_STATS_FILE` appends every report to a file as well as writing it to stderr. The line prefix and the column layout are identical on both, so two reports `diff` as text. Reports are activity-gated, so an idle application prints the enabled header and nothing more.

### macOS

The bucket set, the report format and most per-bucket caveats are on [`FrameStats.swift`](crates/wolf-macos/Sources/WolfKeyMap/FrameStats.swift)'s doc comments; the caveats on reading `wakes/key` and `prev.html` are in [WolfKeyMap's decisions](notes/crates-wolf-macos-Sources-WolfKeyMap-decisions.md#frame-time-instrumentation).

**Double-clicking `Wolf.app` shows nothing.** A bundle launched from the Finder is started by `launchd`, so it inherits `launchd`'s stderr, which reaches no terminal, and it does not inherit the shell environment either — so the flag would not even be set.

**Measure `WolfRelease`, not `:Wolf`.** Numbers from the development build are `-Onone` Swift and unoptimized Rust; several buckets differ by three to ten times (see the table above), so they are comparable to nothing captured under `-c opt`.

The capture path is to exec the bundle's inner binary directly. It inherits the terminal's stderr and environment while `Bundle.main` still resolves to the `.app`, so the bundled Neovim, fonts and `init.lua` load normally:

```sh
bazel build //crates/wolf-macos:WolfRelease
ZIP=$(bazel cquery --output=files //crates/wolf-macos:WolfRelease 2>/dev/null)
APP="${ZIP%.zip}_archive-root/Wolf.app"
WOLF_FRAME_STATS=1 "$APP/Contents/MacOS/Wolf"
```

`bazel run //crates/wolf-macos:WolfRelease` also launches the app and passes the environment through, since the rules_apple runner invokes the inner binary as a direct child. It is a poor measurement: it unzips a temporary copy to a path that changes every launch, which macOS treats as a different app for TCC prompts and saved window state, and its output interleaves with Bazel's client output.

For an app that is genuinely double-clicked, or for a persistent log to `diff` between runs, write to a file and tail it:

```sh
WOLF_FRAME_STATS=1 WOLF_FRAME_STATS_FILE=/tmp/wolf-frame-stats.txt \
  "$APP/Contents/MacOS/Wolf" &
tail -f /tmp/wolf-frame-stats.txt
```

**A headless measure.** With `WOLF_FRAME_STATS=1`, [`EditorPaneRepaintTests`](crates/wolf-macos/Tests/WolfMacOSTests/EditorPaneRepaintTests.swift)' `testEveryRowOfATextFullGridInksItsGlyphs` prints a report of its full draws and one of a replaced cell's repaint. Tests run in the default configuration, not `-c opt` ([why](#running-the-tests)), so its numbers compare only with another run of itself. `--nocache_test_results` keeps a cached pass from printing nothing:

```sh
bazel test //crates/wolf-macos:WolfMacOSTests --nocache_test_results \
  --test_env=WOLF_FRAME_STATS=1 --test_output=all \
  '--test_filter=^EditorPaneRepaintTests/testEveryRowOfATextFullGridInksItsGlyphs'
```

### Linux

The bucket set is [`frame_stats.rs`](crates/wolf-gnome/src/frame_stats.rs)'s; the cadence, the `wakes/key` caveat and the measured reading are [Frame-time instrumentation](notes/wolf-gnome/frame-time-instrumentation.md)'s.

**Measure the release binary, and leave it where cargo put it.** A `dev` build's numbers mean nothing, and a checkout binary reaches its captive `init.lua` through the `CARGO_MANIFEST_DIR` branch, so a copy moved elsewhere — with no installed `share/wolf/nvim/` beside it and no `WOLF_INIT_LUA` naming one — is launched against a path to nothing.

```sh
nix develop --command cargo build --release
nix develop --command env WOLF_FRAME_STATS=1 ./target/release/wolf-gnome
```

For a log to `diff` between runs, write to a file and tail it:

```sh
nix develop --command env WOLF_FRAME_STATS=1 WOLF_FRAME_STATS_INTERVAL=2 \
  WOLF_FRAME_STATS_FILE=/tmp/wolf-frame-stats.txt \
  ./target/release/wolf-gnome &
tail -f /tmp/wolf-frame-stats.txt
```

**On a host with no display session, drive it under `cage` and `wtype`**, the recipe the measured reading came from. Run the scenario under `dbus-run-session`, so a launch cannot hand off to a running `wolf-gnome`, in a fixture project outside the checkout holding one large prose file, with `HOME` its parent, so the run cannot touch the real state or config. It settles, opens the file, jumps to its end, and types several `wtype -d 30` bursts over roughly thirty seconds.

**Do not set `WOLF_FONT_PT`** in that scenario. The smokes' 28 pt exists for OCR and would understate every per-cell cost. Record the grid size, the font size, the pane count and whether a preview was open beside any number taken this way, and run each scenario twice: only a difference larger than the spread between two runs of the same scenario is a signal.

## Linting and formatting

The lint and format targets live in [`//tools/lint`](tools/lint/README.md): clippy and rustfmt for Rust, swift-format for Swift, a markdown checker for the documentation rules in [`CLAUDE.md`](CLAUDE.md), and the comment checks of [doc-lint](tools/doc-lint/README.md). Each has a check target run with `bazel test` and, where a fixer exists, a fix target run with `bazel run`.

```sh
bazel test //tools/lint:check     # every check
bazel run  //tools/lint:fix       # every fixer, in place
bazel build --config=lint //...   # clippy and rustfmt over every Rust target, tests included
```

The checks gate on both platforms, under `bazel test //...` on macOS and through [the verification gate](#the-verification-gate) on Linux. The `--config=lint` build gates on macOS through the verification gate's `lint-rust` step. How each runs, its toolchain and its caveats are in [`tools/lint/README.md`](tools/lint/README.md).

Linux has no Bazel, so the Rust fixers run through the devShell instead:

```sh
cargo clippy --workspace --fix   # apply clippy's suggestions
cargo fmt                        # rewrite in place
```

These cover `wolf-gnome` too, which the Bazel targets deliberately skip. swift-format has no Cargo equivalent and needs a macOS host.

On macOS, wolf-gnome files are formatted by naming them to the Bazel toolchain's rustfmt, with paths relative to the repository root. Linux's `fmt` gate stays the judge, since it runs a different rustfmt; [`tools/lint/README.md`](tools/lint/README.md#toolchains-and-binaries) says how far the two agree.

```sh
bazel run //tools/lint:rustfmt_files.fix -- [--check] <file.rs>…
```

The markdown checker runs standalone, which is how to check a document on a host without Bazel, `markdown_all.sh` runs it over the scope that [`tools/lint/README.md`](tools/lint/README.md#what-markdown-checks) defines, and `markdown_size_check.sh` fails a file of that scope that grew against `HEAD` while over a size limit of the checker, `big-file`'s or a README's `big-readme`, or that is new and over one:

```sh
./tools/lint/markdown_check.sh <files>
./tools/lint/markdown_all.sh
./tools/lint/markdown_size_check.sh                    # the working tree against HEAD
```

doc-lint runs standalone too: `doc-lint --files <files>` checks comments in the named files, and `--root .` runs every rule over the checkout. Its rules and commands are in [`tools/doc-lint/README.md`](tools/doc-lint/README.md).

## The verification gate

`./gates.sh`, at the repository root, is the definition of green on both platforms. It detects the host and runs every deterministic gate for it; on Linux its last steps build [the Nix package](#the-nix-package) and run the packaged tests against it. Each platform's list, and why it runs in that order, is in [its notes](notes/gates.sh.md).

```sh
./gates.sh                          # inside the dev shell, or outside it with nix on PATH
nix develop --command ./gates.sh    # after a flake.nix edit
```

Outside the dev shell it needs only `nix`, and enters the shell itself. Inside a direnv environment loaded before a `flake.nix` edit it runs with the stale tools, so after such an edit run it through `nix develop --command`. It takes no arguments, and runs every doc-lint rule; with `WOLF_GATES_DOCS_PENDING=1` in its environment, as regina's implementation gate sets it, the `doc-lint` step skips `doc-anchor` ([why](notes/gates.sh.md#doc-anchor)).

Its `markdown-size` step judges the working tree against `HEAD`, so it sees a documentation change only before the change is committed, and on a clean tree it checks nothing ([why](notes/gates.sh.md#gate-order)).

The gate refuses a lockfile it would rewrite, through Bazel's `--lockfile_mode=error` and cargo's `--locked`. After a dependency change, build once outside the gate and commit the refreshed lockfiles ([why](notes/gates.sh.md#lockfiles)).

Every gate runs even after one fails, and stdout carries a `<gate> <exit-status>` line as each one finishes. After each package step, passed or failed, stdout also carries its store path or libtest result lines, prefixed with the step's name ([why](notes/gates.sh.md#package-gates)). Then, for each failed gate, a block runs from `--- <gate> (exit <n>): <log> ---` to `--- end <gate> ---`, holding the gate's log, or for a long log an excerpt and its last 150 lines. The last line is `logs: <dir>`, and each gate's whole output is in `target/gates/<gate>.log`.

The exit status is 0 when every gate passed and 1 when any failed. It is 2 for a setup error before any gate ran: an argument, an unknown platform, no `nix` outside the dev shell, a `nix develop` that failed or whose shell does not export the `WOLF_DEV_SHELL` marker, or, on macOS, an Xcode whose `xcrun` cannot find `swift-format`. An interrupt ends it with 130, and a `TERM` with 143.

### Under regina

`WOLF_GATES_DOCS_PENDING=1 ./gates.sh` is the implementation gate of a regina run, and regina starts every gate of a `workflow = nix` project inside `nix develop`, so `gates.sh` runs its gates directly there. The base branch must hold `gates.sh` with mode `100755` and the `WOLF_DEV_SHELL` export in `flake.nix`. The harness that runs this repository's tasks through regina — its configuration, flow and agent definitions — is [`.claude/skills/regina`](.claude/skills/regina/README.md).

On macOS the Xcode a worker reads, regina's `xcode` key or else whatever `xcode-select -p` names, must resolve to `/Applications/Xcode.app`, the one the dev shell and `.bazelrc` name, or `gates.sh` exits 2. Regina gives each task its own Bazel output root, so a task's first gate builds cold, while the repository cache is shared. Bazel's `darwin-sandbox` cannot nest inside Seatbelt and falls back to the process-wrapper sandbox by itself, so no sandbox flag is needed.

On the Linux secondary `gates.sh` runs under rootless Podman with no device nodes.

## The dependency boundary

`wolf-core` must compile with no GUI toolkit in its dependency tree; how that is checked, and why, is in [wolf-core's decisions](notes/crates-wolf-core-decisions.md#the-one-hard-rule). After any dependency or feature change, repin `crate_universe` as described above.

`wolf-gnome` is deliberately given no Bazel target, which is what keeps the GTK stack out of the Bazel graph; see [wolf-gnome's decisions](notes/crates-wolf-gnome-decisions.md#platform-and-build).
