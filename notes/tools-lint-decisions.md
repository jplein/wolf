# `tools/lint/` decisions

Last verified at commit `d907e0667ac5ac1fb8aac4de038f9feececceb4c`.

The rationale for the decisions and conventions in [`tools/lint/README.md`](../tools/lint/README.md).

## Checks with no target

A Bazel test action cannot run git on the checkout, write into the source tree, or run Bazel in its own workspace, whose server is busy running that test. A check or test that needs one of these is a `gates.sh` step of its own, with no target.

- `markdown_size_check.sh` runs git ([more](gates.sh.md#gate-order)). Its base size is `git cat-file -s`'s blob size, which equals `wc -c` of the checked-out file, as `big-file` and `big-readme` measure it, only while no `.gitattributes` filter rewrites the file.
- `bazelignore_check.sh` writes a probe package under `.worktrees/` of the checkout and runs `bazel query` over `//...`.
- On macOS, `nvim_probe_test.sh`'s probe builds and queries the pinned Neovim through Bazel, and `webview_probe_test.sh`'s and `page_cost_test.sh`'s subjects build and locate their programs through Bazel.
- `wolf_core_deps_check.sh` reads the listing `gates.sh` pipes in from a `bazel query` of the workspace, or on Linux from `cargo tree`.
- `regina_sections_check.sh`, `rust_version_check.sh` and `prettier_claude.sh` have none for the reasons [the macOS gates](gates.sh.md#macos-gates) give, and `rustdoc_links.sh` and its test run on Linux alone, for the reason [the Linux gates](gates.sh.md#linux-gates) give.

## The Markdown scope

`CLAUDE.md` is out of the checker's scope because it quotes the changelog words it bans. The rest of `.claude/`, outside the directories the scope names, is `/orchestrate`'s scratch and Claude Code's own files.

## The wording check

Hand-run greps miss sites: [retro-fixes-5](retrospectives/retro-fixes-5.md) records a sweep of wolf-gnome's macOS mentions in which they missed two, so the rule is a gate. `crates/wolf-gnome/tests/` is out of its scope because no sweep has reviewed the mentions there.

The `NS` pattern is `\bNS[A-Z]` written so BSD and GNU grep agree: `NSOutlineView` is a hit and `DNSServer` is not.

An allowlist entry is keyed by its line's trimmed text. A line number would break on any edit above the site, and the bare match would excuse every later `macOS` in the same file, while an edit to the listed line itself fails, which is the point.

## Empty trees

Under Bazel a checker's sources arrive only through `data`, so a broken data list would hand it an empty tree, which would pass. That is why the wording check and the test-source checks exit 2 when the tree holds none of a kind of file they read.

## The test-source checks

`nvim_test_macro` reads only a file directly under `tests/`, because one in a subdirectory is a module of a test, and keeps its names per crate, because a wolf-ffi target stages nothing for a wolf-core file.

`falsifier_text`'s header rule reads only header rows, because a body cell may read `edit`, and only tests, because a `src/` table may have a real `edit` column. Its record rule matches labels, never the word, because test-design prose names falsifiers too.

`shared_helpers` has no allowlist, so that one name means one contract in a crate's tests. A column-0 Swift `func` in a test file fails because a file-scope function is shared by nature and belongs in a helper file. A helper file's type members are not covered names: matched by name, members of unrelated types share names such as `shutdown` and `start`.

## Prettier over `.claude/`

`.prettierignore` holds `.claude/` for `/orchestrate`'s scratch, and with the default ignore files prettier 3.9.10 drops every match of `prettier_claude.sh`'s globs and still exits 0. So the script passes `--ignore-path .gitignore`, which keeps a gitignored file out, as `markdown_all.sh` does.

## `.bazelignore`

Each entry keeps a tree that is not this repository's source out of `//...`, which `bazel build`, `bazel test` and the rustfmt writer's internal query expand. `.workspace` and `.worktrees` belong to the regina harness, [`.claude/skills/regina`](../.claude/skills/regina/README.md).

- `.direnv`: the nix and direnv symlink tree, whose links into the Nix store break the rustfmt writer's query.
- `.workspace`: regina's run directories. The `state` link in each reaches the run's state root, which holds every task's full checkout.
- `.worktrees`: regina's integration-branch worktrees, nested in the main checkout at `.worktrees/<branch>`. Each is a full copy of the repo with its own `BUILD.bazel` files, and after a build there it also holds Bazel's convenience symlinks into another output base's execroot, external repositories included. Without the entry, `//...` in the main checkout picks up duplicate targets and those of external repositories, such as rules_rust's integration tests, which fail.
