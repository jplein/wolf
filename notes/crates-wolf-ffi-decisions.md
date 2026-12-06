# wolf-ffi decisions

Last verified at commit `4fb7537e754f6c190e146c5db7a0fd34f19fffd5`.

The rationale behind the decisions of [`crates/wolf-ffi/README.md`](../crates/wolf-ffi/README.md).

## Containment

swift-bridge is confined to this crate's dependency graph and never enters [`wolf-core`](../crates/wolf-core/README.md)'s tree. That is what keeps core's one hard rule enforceable; see [wolf-core's decisions](crates-wolf-core-decisions.md#the-one-hard-rule).

## Generated bindings are committed

`generated/` holds the swift-bridge output plus hand-written files:

- `SwiftBridgeCore.swift` / `SwiftBridgeCore.h` — the shared swift-bridge runtime.
- `wolf-ffi.swift` / `wolf-ffi.h` — this crate's bridge.
- `wolf_ffi_wake.h` — the hand-written wake registrations.
- `module.modulemap` — exposes the C headers to Swift as the `WolfFFI` module, matching the `import WolfFFI` line `gen_bindings` prepends to the generated Swift and the `swift_interop_hint` in `BUILD.bazel`.

The commands are in [`build.md`](../build.md#regenerating-the-swift-bridge-bindings).

`gen_bindings` must be a `bazel run` binary rather than a genrule: it writes in-tree by reading `BUILD_WORKSPACE_DIRECTORY`, which only `bazel run` provides, and a genrule cannot write into the source tree.

Swift compiles against the committed files, and C linkage carries no types, so a `lib.rs` signature changed without a regeneration still compiles and links, then corrupts arguments at run time. `//crates/wolf-ffi:generated_bindings` therefore regenerates into a scratch tree and fails on any difference from `generated/`.
