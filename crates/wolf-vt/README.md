# wolf-vt

A safe Rust binding over libghostty-vt, Ghostty's terminal-emulation library: program output goes in as bytes, and the screen comes back out as cells, a cursor and colours. Input goes the other way, through the key, mouse, paste and focus encoders. It is GUI-free, since libghostty-vt parses VT sequences and keeps screen state but draws nothing, and it holds every `unsafe` line and all the link wiring between Wolf and the library.

[`wolf-core`](../wolf-core/README.md) depends on it for its terminal sessions. [Terminal panes](../../specs/terminal-panes.md) is their design, and its [Building libghostty-vt](../../specs/terminal-panes.md#building-libghostty-vt) section owns the pin, the build flags, and why this is a crate of its own.

[`src/`](src/README.md) holds the safe API and the C declarations behind it, and [`tests/`](tests/README.md) the binding tests, which are headless.

`Terminal` is `Send` and not `Sync`. libghostty-vt's handles have no thread affinity, so a terminal may move to the thread that reads its pty, but the library does not synchronize them, so every mutating call takes `&mut self` and a shared terminal needs a lock around it.

## Linking

Both builds link libghostty-vt's static archive, each its own way.

- Cargo runs `build.rs`, which links `lib/libghostty-vt.a` under `WOLF_GHOSTTY_VT_DIR`, the install prefix the Linux dev shell exports, and panics when the variable is unset or names a prefix with no archive.
- Bazel never runs `build.rs`. `//crates/wolf-vt:wolf_vt` takes [`//bazel/ghostty-vt:ghostty_vt`](../../bazel/ghostty-vt/README.md) through `link_deps` rather than `deps`, because rules_rust 0.71 deprecates a C++ library in `deps`.

`Cargo.toml` declares `links = "ghostty-vt"` and no dependencies, so no crates.io crate enters either lock through this crate.

## Building and testing

```sh
nix develop --command cargo test -p wolf-vt   # Linux, where WOLF_GHOSTTY_VT_DIR is set
bazel test //crates/wolf-vt:all              # macOS
```

On macOS, clippy and rustfmt reach the crate through `//tools/lint:clippy_vt` and `:rustfmt_vt`; see [`tools/lint`](../../tools/lint/README.md).
