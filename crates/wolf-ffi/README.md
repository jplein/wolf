# wolf-ffi

The swift-bridge surface over [`wolf-core`](../wolf-core/README.md). It exposes core's API to Swift as a C-and-Swift ABI, and it is the only crate swift-bridge touches.

The rationale for this directory's decisions is in [wolf-ffi's decisions](../../notes/crates-wolf-ffi-decisions.md). **Most of this crate is an ABI contract, so a change that compiles can still break the Swift side silently.** The bridge's conventions are in [`src/README.md`](src/README.md), with a decisions file of its own.

## Decisions

- swift-bridge stays in this crate's dependency graph and never enters `wolf-core`'s ([why](../../notes/crates-wolf-ffi-decisions.md#containment)).
- `generated/` is committed: swift-bridge's output, beside the hand-written `module.modulemap` and `wolf_ffi_wake.h`, which `gen_bindings` does not write. A change to `mod ffi` commits the regenerated output in the same change, and `//crates/wolf-ffi:generated_bindings` fails until it does. `:gen_bindings` is a `bazel run` binary, never a genrule ([why](../../notes/crates-wolf-ffi-decisions.md#generated-bindings-are-committed)).

## Layout

| Path                        | Contents                                                                                |
| --------------------------- | --------------------------------------------------------------------------------------- |
| [`src/`](src/README.md)     | `lib.rs`, the whole bridge surface, plus the codegen binary.                            |
| `generated/`                | Committed swift-bridge output plus the hand-written `module.modulemap` and wake header. |
| [`tests/`](tests/README.md) | Integration tests, most driving a real pinned Neovim.                                   |

## Bazel targets

| Target                | What it is                                                                                                                                                                  |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `:wolf_ffi`           | The `rlib`, used by the Rust integration tests.                                                                                                                             |
| `:wolf_ffi_staticlib` | `libwolf_ffi.a`, linked into the app.                                                                                                                                       |
| `:wolf_ffi_cc`        | A `cc_library` exposing the generated headers and the wake header as the `WolfFFI` Clang module, and linking the archive. Consumed by the Swift targets.                    |
| `:generated_swift`    | A filegroup of the generated Swift glue, compiled into wolf-macos's `wolf_key_map` module.                                                                                  |
| `:gen_bindings`       | The codegen binary. Run with `bazel run`, never built as a genrule — see [wolf-ffi's decisions](../../notes/crates-wolf-ffi-decisions.md#generated-bindings-are-committed). |

Every other target in `BUILD.bazel` is an integration test named after its source file; [`tests/README.md`](tests/README.md) says what the tests cover and how to add one.

## Regenerating

[`build.md`](../../build.md) has the commands: [regenerating the bindings](../../build.md#regenerating-the-swift-bridge-bindings) after a change to the bridge module, and [repinning](../../build.md#repinning-rust-dependencies) after a Cargo dependency change.

## Testing

[`tests/README.md`](tests/README.md) says how to run the tests and how to add one.
