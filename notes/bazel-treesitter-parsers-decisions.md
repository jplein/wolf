# Decisions of `bazel/treesitter-parsers/`

Last verified at commit `c387ce60d4a194641d655c5d0c540af52f60e883`.

The rationale for the decisions in [`bazel/treesitter-parsers/README.md`](../bazel/treesitter-parsers/README.md). Why the parsers are host-compiled at all is in [`extensions.bzl`](../bazel/treesitter-parsers/extensions.bzl)'s docstring.

## Host-compiled parsers

The compiled `.so`s are `MH_DYLIB` Mach-O shared libraries with `NOUNDEFS`, self-contained and needing no runtime symbol resolution, which `dlopen` and `vim.treesitter.language.add` accept. At their pinned revisions the grammars carry ABI versions 14 and 15. The toolchain that builds them is the apple_support host-Xcode one that also builds `wolf-core`'s bundled SQLite.

## Swift

`parsers.lua` pins swift at `35245fb`, which commits no `src/parser.c` (`generate = true`). So the pin is `82bb3a5`, the `0.7.4-with-generated-files` tag, the nearest generated-files tag after that revision. Its source commit, `171fa3b`, is three commits newer than `35245fb`: `scanner.c` is identical, while `grammar.js` differs (Swift 6 syntax).

Linux builds the `35245fb` grammar, and `:queries_compile_test` is what shows the vendored swift queries still compile against the tag's grammar.
