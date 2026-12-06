# bazel/treesitter-parsers

Hermetic, pinned, host-compiled treesitter parsers for bundling into `Wolf.app`.

This package downloads sha256-pinned GitHub source tarballs for a curated set of treesitter grammars, compiles each grammar's `src/parser.c` (plus an optional `src/scanner.c`) into a loadable shared object with the host (apple_support / Xcode) cc toolchain, and assembles them into a structure-preserving directory artifact. `//crates/wolf-macos:Wolf` bundles the result at `Contents/Resources/parsers/`, so each parser lands at `Contents/Resources/parsers/parser/<lang>.so`.

These parsers are vendored, shipped, and active on macOS: the captive `runtime/nvim/init.lua` prepends the sibling `parsers/` and `nvim-treesitter/` trees to `runtimepath`, so fenced-code injection is live in the `.app`. This package is the macOS half of a two-platform arrangement — Linux fires the same gate over a nix-built grammar set the flake devShell exports, and [`runtime/nvim`](../../runtime/nvim/README.md) owns the resolution order that serves both.

## Why host-compile, rather than nix-built or the parsers inside nvim

The parsers are compiled here from source, rather than taken from Nix or from the set the pinned Neovim ships, for the reasons [`extensions.bzl`](extensions.bzl)'s docstring gives, and [the decisions file](../../notes/bazel-treesitter-parsers-decisions.md#host-compiled-parsers) says what they compile to. Both platforms run the Neovim that [`bazel/nvim`](../nvim/README.md) keeps matched.

`//crates/wolf-ffi:treesitter_parser_abi` proves the ABI end to end: on the macOS Bazel path it drives the live pinned Neovim, `add`s the compiled `parser/go.so` by absolute path, and parses Go source with it.

## Provenance of the pins

Grammar repos and revisions come from `lua/nvim-treesitter/parsers.lua` at the commit [`bazel/nvim-treesitter`](../nvim-treesitter/README.md) pins, so each parser is the one its vendored queries were written against. `:queries_compile_test` is what proves the pairing: it compiles every vendored `highlights` and `injections` query against its pinned grammar, and a query naming a node type the grammar lacks fails it.

Swift is the exception. Its `parsers.lua` revision commits no `src/parser.c`, and Wolf compiles grammars without the tree-sitter CLI, so the pin is the nearest later `with-generated-files` tag. Linux builds the `parsers.lua` revision, so swift is the one parser the two platforms do not share ([why](../../notes/bazel-treesitter-parsers-decisions.md#swift)).

`markdown` and `markdown_inline` are deliberately left out, since the pinned Neovim already ships them at `Contents/Resources/nvim/lib/nvim/parser/`. Every grammar with a scanner has a C one at its pinned revision, so the overlay compiles only `scanner.c`.

## Dropping a grammar

A grammar that cannot compile hermetically after a genuine attempt is removed from `extensions.bzl`, from `use_repo(...)` in `MODULE.bazel`, and from the main BUILD's `copy_to_directory` srcs — and recorded here, with the reason. One grammar never blocks the rest.

The tree test and the bundle-layout test fail only on the low-risk core (go, rust, typescript, tsx, json); the higher-risk grammars (swift, kotlin, java) are noted rather than asserted, so a future drop does not break those tests. **Dropping one of the asserted grammars means updating the tree and bundle tests as well.**

## Adding a language

1. Find the grammar's repo URL and revision in `lua/nvim-treesitter/parsers.lua` at the pinned nvim-treesitter commit. An entry with `generate = true` commits no `src/parser.c`, so pin the nearest later commit that does, as swift does.
2. Download the tarball and compute `sha256`: `curl -L https://github.com/<repo>/archive/<rev>.tar.gz -o g.tar.gz && shasum -a 256 g.tar.gz`. Confirm whether it carries a `src/scanner.c`, and that the scanner is C rather than C++, at that revision.
3. Add a `(repo_name, gh_repo, rev, sha256, scanner?)` tuple to `root_grammars` in `extensions.bzl`, or a custom overlay like typescript's or yaml's, whose comments there say why each needs one.
4. Add its `ts_<lang>` to `use_repo(treesitter_parsers, ...)` in `MODULE.bazel` and its `@ts_<lang>//:<lang>_parser` to the `copy_to_directory` srcs in `BUILD.bazel`, on a line of its own in alphabetical order of language.
5. `bazel build @ts_<lang>//:<lang>.so` to verify it compiles; then regenerate `MODULE.bazel.lock` and re-run `bazel test //bazel/treesitter-parsers:parsers_tree_test //bazel/treesitter-parsers:queries_compile_test`.
6. Add the language to `wolfTreesitterLanguages` in `flake.nix`, which is the Linux half of the same set. The curated set is defined here and the flake mirrors it, so a one-sided edit is a cross-platform divergence rather than a preference. No host runs both builds, so neither build can see one; [`crates/wolf-gnome/tests/treesitter_languages.rs`](../../crates/wolf-gnome/tests/treesitter_languages.rs) fails under `cargo test` on Linux when the two lists differ, or when either is out of alphabetical order.

## Bumping a pinned grammar

Bump the grammar revisions together with the nvim-treesitter query pin, so queries and parsers stay version-matched. Update the grammar's `rev` and `sha256` in `extensions.bzl` (typescript's and yaml's revs appear a second time, in their overlay's archive-root argument), **re-verify the scanner extension at the new revision** (C or C++, and whether one exists at all), regenerate `MODULE.bazel.lock`, and re-run the tree, `:queries_compile_test` and ABI tests.
