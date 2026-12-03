# `tools/lint/BUILD.bazel`

Last verified at commit `80879f8cb636c766c09a173e297d5d5663b6fb97`.

## The rustfmt writer's fixture query

`:rustfmt.fix` is the rules_rust writer, which looks one dependency level deep, so it misses the `.rs` fixtures that a filegroup stages. No gate sees the writer reach those fixtures, so after a `rules_rust` bump, rerun this query and confirm that it prints `0`, meaning no `tools/doc-lint/tests/fixtures/` path appears:

```sh
bazel query 'filter("^//.*\.rs$", kind("source file", deps(attr(edition, ".*", //...), 1)))' \
  | grep -c 'tools/doc-lint/tests/fixtures/'
```

It is a superset of the writer's own query at the same `deps(…, 1)` depth: the writer, `tools/rustfmt/src/main.rs` in rules_rust, queries each edition and the unset one, and drops the targets tagged `no-format`, `no-rustfmt` or `norustfmt` and those with a `crate` attribute. If a bump changes that depth or target set, run the changed form instead.

## Which rustfmt

`:rustfmt_files.fix` stages `@rules_rust//rust/toolchain:current_rustfmt_toolchain` because the `rust_toolchain`'s own `rustfmt` aborts at load time, unable to find its `librustc_driver`, and `@rules_rust//tools/upstream_wrapper:rustfmt` passes no `--edition`, so rustfmt's default of 2015 rejects `async fn`.
