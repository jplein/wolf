# Build recipes

Last verified at commit `5f184d91a066448627a0e7e84558c34000824820`.

Recipes and readings that [`build.md`](../build.md) links rather than holds. No gate runs any of them.

## Compiling a scratch Rust probe

On macOS, the stable Rust toolchain that `MODULE.bazel` pins compiles a scratch file outside the checkout, such as a probe of how a system call behaves. Fetch its repository as a crate's is fetched, then print the `bin/` directory that holds its `rustc` and `clippy-driver`. The repository's name carries the host, here an Apple silicon Mac's:

```sh
nix develop --command bazel fetch --lockfile_mode=error --repo=@@rules_rust++rust+rust_macos_aarch64__aarch64-apple-darwin__stable_tools
nix develop --command sh -c 'echo "$(bazel info --lockfile_mode=error output_base)/external/rules_rust++rust+rust_macos_aarch64__aarch64-apple-darwin__stable_tools/bin"'
```

Run either binary through `nix develop --command` with `--edition 2021`, the edition `MODULE.bazel` sets: `rustc` compiles the file, and `clippy-driver` compiles it with clippy's lints.

## Running a script in a web view

[The web-view probe](../tools/README.md#the-web-view-probe) answers a question about how `WKWebView` or WebKitGTK lays out a page, with no scratch program. On the macOS worker, from the repository root, this prints `[480,360]` and `"Wolf"`, one to a line:

```sh
nix develop --command tools/webview-probe.sh --size 480x360 --markdown README.md --js 'return [window.innerWidth, window.innerHeight]' --js "return document.querySelector('h1').textContent"
```

On the Linux worker, through `regina on linux`, this prints `null`, the first step's answer, then `100`:

```sh
nix develop --command tools/webview-probe.sh --markdown README.md --js "window.scrollTo(0, 100)" --js "return window.scrollY"
```

## Whether a bundled face has a glyph

On the Linux worker, `fc-query` prints the code points fontconfig counts a face file as covering, as hexadecimal ranges. `--index 0` reads the first face, where a variable face otherwise prints a line per named instance. The Darwin shell has no fontconfig.

```sh
nix develop --command fc-query --index 0 --format '%{charset}\n' crates/wolf-core/src/markdown/assets/ia-writer-mono-s-regular.woff2
```

Its line starts `20-7e a0-a3 a5-17e`, so the face has U+00E9, `é`. It also lists `→` and Cyrillic, and none of `ა` (U+10D0), `漢`, `☃`, `ก`, `א`, `╭`, `█`, U+E0B0, braille or emoji.

## Measuring frame times

[Frame-time instrumentation](../build.md#frame-time-instrumentation) has the variables both front-ends read.

### macOS

The bucket set, the report format and most per-bucket caveats are on [`FrameStats.swift`](../crates/wolf-macos/Sources/WolfKeyMap/FrameStats.swift)'s doc comments; the caveats on reading `wakes/key` and `prev.html` are in [WolfKeyMap's decisions](crates-wolf-macos-Sources-WolfKeyMap-decisions.md#frame-time-instrumentation).

**Double-clicking `Wolf.app` shows nothing.** A bundle launched from the Finder is started by `launchd`, so it inherits `launchd`'s stderr, which reaches no terminal, and it does not inherit the shell environment either — so the flag would not even be set.

**Measure `WolfRelease`, not `:Wolf`.** Numbers from the development build are `-Onone` Swift and unoptimized Rust; several buckets differ by three to ten times ([the measured penalty](crates-wolf-macos-decisions.md#the-measured-penalty)), so they are comparable to nothing captured under `-c opt`.

The capture path is to exec the bundle's inner binary directly. It inherits the terminal's stderr and environment while `Bundle.main` still resolves to the `.app`, so the bundled Neovim, fonts and `init.lua` load normally:

```sh
bazel build //crates/wolf-macos:WolfRelease
ZIP=$(bazel cquery --output=files //crates/wolf-macos:WolfRelease 2>/dev/null)
APP="${ZIP%.zip}_archive-root/Wolf.app"
WOLF_FRAME_STATS=1 "$APP/Contents/MacOS/Wolf"
```

For an app that is genuinely double-clicked, or for a persistent log to `diff` between runs, write to a file and tail it:

```sh
WOLF_FRAME_STATS=1 WOLF_FRAME_STATS_FILE=/tmp/wolf-frame-stats.txt \
  "$APP/Contents/MacOS/Wolf" &
tail -f /tmp/wolf-frame-stats.txt
```

**A headless measure.** With `WOLF_FRAME_STATS=1`, [`EditorPaneRepaintTests`](../crates/wolf-macos/Tests/WolfMacOSTests/EditorPaneRepaintTests.swift)' `testEveryRowOfATextFullGridInksItsGlyphs` prints a report of its full draws and one of a replaced cell's repaint. Tests run in the default configuration, not `-c opt` ([why](crates-wolf-macos-decisions.md#tests-run-in-the-default-configuration)), so its numbers compare only with another run of itself. `--nocache_test_results` keeps a cached pass from printing nothing:

```sh
bazel test //crates/wolf-macos:WolfMacOSTests --nocache_test_results \
  --test_env=WOLF_FRAME_STATS=1 --test_output=all \
  '--test_filter=^EditorPaneRepaintTests/testEveryRowOfATextFullGridInksItsGlyphs'
```

### Linux

The bucket set is [`frame_stats.rs`](../crates/wolf-gnome/src/frame_stats.rs)'s; the cadence, the `wakes/key` caveat, and the measured reading with the headless recipe it came from are [Frame-time instrumentation](wolf-gnome/frame-time-instrumentation.md)'s.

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

## Running the release binary outside the dev shell

Outside the devShell the release binary resolves every library it links through store RPATHs, but lacks the environment, and fails along two paths. With no display it prints `Gtk-WARNING: Failed to open display` and exits 1. With a display but none of the devShell's exports it logs a `GLib-GIO-CRITICAL` about `g_settings_schema_source_lookup`, which is no abort, then `failed to start core: WOLF_NVIM_BIN is not set`, and exits 0 having opened no window.
