# wolf-vt/tests

Integration tests for [`wolf-vt`](../README.md), against the real linked libghostty-vt. They need no Neovim, no pty and no runfiles.

```sh
nix develop --command cargo test -p wolf-vt   # Linux
bazel test //crates/wolf-vt:all              # macOS
```

## What the tests cover

Each file's `//!` doc says what it covers and lists the premises about libghostty-vt it measures. Together they cover the linked version, text, the cursor, colours and resizing; cell styles and widths, per-row dirty state and the rows a read shares with the one before, cursor styles, the selection, scrollback and the `DEC` modes core routes input by; the key, mouse, paste and focus encoders; and the effects the library queues, with Kitty graphics off.

## Adding a test file

Cargo discovers every `tests/*.rs`. **Bazel does not.** A new file needs a matching `rust_test` in [`../BUILD.bazel`](../BUILD.bazel), a copy of `:binding`, or it runs under `cargo test` alone, which makes it a silent macOS-only gap. A test here links the static archive and nothing else, so its target takes no `data`, no env and no `no-sandbox` tag.
