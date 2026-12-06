# bazel/ghostty-vt

libghostty-vt **1.0.0**, built on macOS from its sha256-pinned release tarballs with the Zig of [`//bazel/zig`](../zig/README.md), and linked statically into [`wolf-vt`](../../crates/wolf-vt/README.md). The same release supplies Ghostty's `xterm-ghostty` terminfo entry, which this package compiles for the app bundle. Linux builds both from the same release in `wolfGhosttyVt` in `flake.nix`. [Building libghostty-vt](../../specs/terminal-panes.md#building-libghostty-vt) owns the pin, the `zig build` flags, and why both platforms build from source.

`//bazel/ghostty-vt:ghostty_vt` is the archive as a `cc_import`, for `//crates/wolf-vt` only, and `:libghostty_vt` is the archive itself, which `//tools/lint`'s fix launchers also stage for Cargo ([why](../../tools/lint/clippy_fix.bzl)).

`:ghostty_terminfo` is the compiled entry, at `terminfo/78/xterm-ghostty` in its tree, nested in an inner `terminfo/` since `rules_apple` strips a bundled TreeArtifact's own top-level name. `//crates/wolf-macos:Wolf` bundles it at `Contents/Resources/terminfo/`, and the `terminal_terminfo` tests of `//crates/wolf-core` and `//crates/wolf-ffi` stage it as `WOLF_TEST_TERMINFO_DIR`.

The package has no test of its own: `//crates/wolf-vt:binding` links the archive and checks the version it reports, and `//crates/wolf-macos:bundle_layout_test` checks the bundled entry. [`defs.bzl`](defs.bzl)'s docstring says how each action builds its output.

## Reading the pinned source

Nothing needs downloading again to read the release's C headers. On macOS the source tarball sits under the output base once a build reaching `//bazel/ghostty-vt:libghostty_vt` or a fetch has run, and only then. No build leaves it extracted, because the action extracts into its own scratch directory and removes it, so read a header straight out of the tarball:

```sh
nix develop --command bazel fetch --repo=@ghostty_vt_src   # only if no build has run
src="$(nix develop --command bazel info output_base)/external/+ghostty_vt+ghostty_vt_src/file/libghostty-vt-1.0.0.tar.gz"
tar -tzf "$src" | grep '/include/ghostty/vt/'
tar -xzOf "$src" libghostty-vt-1.0.0/include/ghostty/vt/render.h
```

On Linux, inside `nix develop`, the built library installs the same headers under `$WOLF_GHOSTTY_VT_DIR/include/ghostty/vt/`, file for file. The tarball itself is in the store, at the path `nix-store --print-fixed-path sha256 <_SRC_SHA256> libghostty-vt-1.0.0.tar.gz` prints.

## Decisions

Where a decision below gives no reason, the docstrings of [`defs.bzl`](defs.bzl) and [`extensions.bzl`](extensions.bzl), or the comments of `build_archive.sh` and `build_terminfo.sh`, give it.

- The tarballs are `http_file`s, not `http_archive`s, and the archive action extracts them itself.
- Both actions take the resolved C toolchain's environment for a C compile, whose Xcode keys Bazel turns into `DEVELOPER_DIR` and `SDKROOT`, and neither uses `apple_support.run_shell`.
- `build_archive.sh` and `build_terminfo.sh` set their own `PATH=/usr/bin:/bin`, and both actions are `requires-darwin`.
- A `mktemp` shim leads the build's `PATH` and sends exactly `mktemp -d` into `TMPDIR`, so the pinned source stays unpatched.
- The empty global cache goes through `ZIG_GLOBAL_CACHE_DIR`, because Zig 0.17's `zig build` has no `--global-cache-dir` flag.
- Scratch lives beside the declared output, as `<out>.build`, and is removed on exit, never under a literal `/tmp`.
- Only the static archive leaves the archive action. `wolf-vt` declares the C API by hand and reads no header.
- The entry is compiled with the system `/usr/bin/tic -x`, which keeps its extended capabilities, such as `setrgbf` for truecolour, and writes the hex directory layout, `78/xterm-ghostty`, that the host's `/usr/lib/libncurses` reads. Linux compiles it with nixpkgs' `tic`, which writes the letter layout, `x/xterm-ghostty`, that nixpkgs' ncurses reads; core accepts either.
- `build_terminfo.sh` shows `tic`'s stderr only when `tic` fails.
- No compiled or generated copy of the entry is committed, so the entry always follows the pinned release.

## Bumping the pinned release

1. Change `_VERSION` in `extensions.bzl`, and `_SRC_SHA256` and `_DEPS_SHA256` to the sums in the release directory's `SHA256SUMS`.
2. Change `wolfGhosttyVtPin` in `flake.nix` to the same version and sums.
3. When the new `build.zig.zon`'s `minimum_zig_version` names another minor, bump [`//bazel/zig`](../zig/README.md#bumping-the-pinned-zig-version) and the flake's `zig_0_17` too.
4. Re-derive the `LIBRARY_LICENSES` rows in `crates/wolf-core/src/licenses.rs` from the new tarballs. Each row's provenance names a tarball sha256, and the linked third-party code is whatever the new `deps/libghostty-vt-third-party.json` lists.
5. Re-check `terminfo.zig` against the new `src/terminfo/Source.zig` and `ghostty.zig`: it calls `ghostty.ghostty.encode` and Zig's `std.Io` writer, either of which a release may move. Linux builds the entry from the same tarball in `wolfGhosttyVt`.
6. Regenerate and commit `MODULE.bazel.lock`, change `PINNED_VERSION` in `crates/wolf-vt/tests/binding.rs`, and run `bazel test //crates/wolf-vt:binding //crates/wolf-core:terminal_terminfo` here and the gate on Linux.
