# Decisions of `tools/doc-lint/`

Last verified at commit `f84c96455e8e1d3fc4c39f77a864af628dc7a5c1`.

The rationale for the decisions and conventions in [`tools/doc-lint/README.md`](../tools/doc-lint/README.md).

## A Rust workspace of its own

Finding comments takes per-language string lexing: raw strings, Swift interpolation, Nix `''` strings, Lua long brackets, and shell's `$#`, `${x#y}` and heredocs. That is beyond awk, and the same lexer powers `same-code`.

With no dependencies and a workspace of its own, it never touches the root `Cargo.lock` or the `crate_universe` repin, which only macOS can run, and Bazel builds it with plain `rust_library`.

## Measuring width

Width is measured from the marker, the marker included, so indentation never pushes a comment over the limit.

## Rules that need `--root`

`item-ref` resolves a basename against the walk's file list, which `--files` does not have. The Markdown link rules need every link target, and a Bazel test's runfiles hold only its declared inputs.

`item-ref` matches tree-wide because citations cross directories and crates: resolving against the citing file's directory or crate fails correct spans.

## Item references

A span with a second segment is no reference, since a variant, field or method has no declaring keyword for `item-ref` to find.

## Doc-lint's own comments

`--root .` scans doc-lint's own comments, its tests' included, so a comment that spells a pattern, even to explain it, is a finding. Each rule's words therefore live only in its tables of string literals, and an expected count in a test goes in a string.

The strings of files under `tools/doc-lint/` are never read for references, because doc-lint's tests write broken references into strings as the input they lint.

## What is not a pattern

The code uses bare `the plan`, `§`, and ids such as `D4`, `O2`, `H1` or `S1` as domain terms: restore plans, `CSS 2.1 §10.8`, `-O2`, file-local heights and labels. So `plan`, `review` and `task` are patterns only before the number or id a regina run gives its plans, reviews and tasks, since bare they name a restore plan, a code review or an async runtime task.

Most hits of these are not counts of code: `first` mostly gives run order, `one` without `the` nearly always means "a single", the nouns `block`, `sibling` and `body` mostly name Markdown blocks, sibling files and HTML bodies, and digits appear as in `§7 smokes` or `row 13 tests`.

Most comment hits of `now`, `no longer` and `the old` describe a runtime change of state, as in `a path that no longer exists`, and their history sense is written in the same construction, so no pattern narrower than `until now` separates the two. `pre-existing` names a file present before a test runs, `renamed from` a buffer renamed by `:saveas`, and `base commit` a git object that regina's documents name.

There is no per-site allowlist. For the excluded words it would list most of their comment hits, each correct in its runtime sense, and every new such comment would fail the gate until it was listed or reworded.

## Retrospectives

`notes/retrospectives/` is exempt from `code-count`, `registry-range` and `item-ref`. A retrospective reports one task's commits, a fixed past that no new member makes false, and cites the tree at its own commit, so the gates would otherwise fail it on counts and references that are correct.

## README sections and decisions files

A decisions file's name takes only digits after `-decisions-`, the collision suffix of [CLAUDE.md](../CLAUDE.md#decisions-files-in-the-notes-directory), because a part a decisions file is split into, or a report, has no README of its own.

The README side is checked too, so a README that links a colliding name's decisions file, or another directory's, fails while that file does not name it. A README that cites another directory's decisions file keeps its anchor to the rationale, and the decisions file gains the link back, so every decisions file names each README that relies on it.

## References outside comments

The anchored paths in strings and plain-text files are read because they cite a heading where neither the comment rules nor `md-anchor` look, such as a test's failure message or an allowlist's `#` lines, so a removed heading they cite fails. An anchorless path there is often test data.

A bare `<…>` autolink is never a relative link: CommonMark requires a scheme there, and treating it as one would flag every `<crate>`-style placeholder in prose.

## Lost sentences

doc-lint starts no program, so it reads no commit: `tools/lost-sentences.sh` copies a commit's Markdown and the checkout's into two trees, and `lost-sentences` compares the trees, which keeps the crate free of git and of every dependency.

A link or an image is written `[]`, its text dropped with its target, as in the comparison that three agents ran by hand and agreed on ([in-place-rest-19](retrospectives/in-place-rest-19.md)). A passage moved to another file takes new targets and often a new text naming them, as `[Output: preview]` became `[Loading a page]` when that contract moved to `specs/preview.md`, and a kept text would report such a sentence lost.

Fenced code is read as the link rules read it: a fence closes only at a line of its opening character, at least as long, rather than at any line that starts like a fence.

Measured on the macOS worker over the change from commit `ee66cab65ee56c64d4db71b5c33b9da656e87bd2` to commit `fe41174478c0ea706d75e6a03711f6f064b1beb4`, in a clone checked out at the second, `tools/lost-sentences.sh ee66cab65ee56c64d4db71b5c33b9da656e87bd2` printed the 204 lost and 3 doubled sentences that the hand-run comparison's script printed, byte for byte. With each link's text kept, the command printed 213 lost, the 9 more each a sentence whose retargeted link took a new text.
