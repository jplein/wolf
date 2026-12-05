## Overview

If you are making more than a trivial change, use the `/regina` skill to ensure that tests are run and the deterministic quality gates are passed.

An agent inside a regina worker, which `REGINA_AGENT` in its environment marks, is the exception: regina runs the flow, so it does its own part and does not invoke the `/regina` skill.

## Tests

Prefer end-to-end and integration tests over mocks. The purpose of this application is to communicate with a Neovim process, so the tests should actually start a Neovim process and communicate with it.

Every new test must actually be run by the command that runs its suite: Bazel does not discover test files, so wire each new one into its target and confirm it runs. How each suite is wired is in [`notes/test-discovery.md`](notes/test-discovery.md).

## Documentation

The **authoritative documentation** is the source of truth in this repo. If the authoritative documentation and the implementation differ, that's a bug in one of the two, and must be addressed.

To understand how code works, start with the authoritative documentation, then the non-authoritative documentation, then the code itself. If the non-authoritative documentation differs from the code, that's a bug in the documentation, and must be addressed.

The authoritative documentation in this repo comprises:

- The root [README.md](README.md)
- The `specs/` directory
- The [build instructions](build.md)
- The source-directory README.md files
- Doc comments in code

The **non-authoritative documentation** comprises:

- The `notes/` directory
- Non-doc comments in code (see the "Code comments" section below).

### The `notes/` directory

`notes/` is the repo's committed memory. Verify a note against the code before relying on it, and when one is wrong, rewrite it in place. Every `notes/` file carries this line, after its H1 and a blank line, or on line 1 when the file has no H1:

```markdown
Last verified at commit `<40-hex sha>`.
```

The SHA is the commit whose tree you checked the file against — `git rev-parse HEAD` at the moment you verified it — never the commit that adds your edit. Bump it only after re-checking the whole file, not the one paragraph you touched. A file moved into `notes/` keeps the SHA of the last commit that touched it. A note whose subject the same change creates, such as the mirror of a new source file, also names `HEAD` at the moment you verified it, and you check it against the working tree, because no commit holds its subject yet.

`notes/` is exempt from the markdown checker's changelog rule, because some notes files might record history. Decisions files and mirrors (see the "Documentation files and directories" section below) should still use the present tense.

### What to document

For Markdown and non-doc comments in code, when deciding whether to document something, follow the **two-question test**:

1. Does it explain a decision or convention that a future agent, seeing only the code, would reasonably "simplify" and thereby break? Document it.
2. Is it something useful for understanding or using the code which can't be trivially discovered from the source? Document it.

"Useful" means that documenting it would be likely to prevent churn, errors, or confusion. If it's not documented, a reasonable user might misuse an API, hit a race condition, cause the application to behave incorrectly, read through many lines of source code over several files in order to understand how to use a public type, etc.

If you answered no to both questions, do not document it. Err on the side of writing too little documentation.

Good:

> Communication across this boundary is always done via JSON blobs. See specs/message-passing.md.

> The macOS UI is AppKit, and never SwiftUI.

Bad:

> `message.rs` holds the `Message` and `MessageSerde` types

Doc comments in code (see the "Code comments" section below) should follow the usual conventions for the code language, which will include documenting things that are obvious from reading the code.

### Documentation files and directories

- `specs/architecture.md` — the cross-crate view only: component boundaries, the contracts that cross them, and decisions that only make sense at the system level. It names a crate's local constraints and links; it never restates them.
- `specs/<topic>.md` — authoritative, one topic per file, owning the normative content for the files it names; `specs/command-lifecycle.md` and `specs/markdown-stylesheet.md` are examples. A spec may cover a contract internal to one crate, and that crate's README then links it.
- `build.md` — how to build, run and test, per platform: commands, environment, workflows.
- `<source directory>/README.md` — where present, it holds the outside view of this directory, along with conventions and decisions that affect it.
- `notes/<flattened source directory>-decisions.md` — the durable "why": rationale and background for the decisions and conventions in one source directory's README, e.g. `notes/crates-wolf-core-src-decisions.md` for `crates/wolf-core/src/README.md`. If it exists, read it before changing anything in that directory, and verify it like any note. How it is named, split and deleted is under "Decisions files in the `notes/` directory" below.
- `notes/<repo-relative source path>.md` — a mirror of one source file, e.g. `notes/crates/wolf-core/src/nvim.rs.md`, holding comment content too long for the comment itself (see "Code comments" below).

The test for whether something belongs in `specs/architecture.md`: would it still be true if you deleted one crate? A boundary or a contract survives; a crate's internal constraint does not, and belongs to that crate. The test does not decide whether a contract may be a spec.

#### Source directory READMEs

This README doesn't always need to exist:

- A helper subdirectory with no consumer of its own — `tests/common/`, `src/bin/`, `examples/` — is documented by its parent's README (if it exists) rather than getting one of its own.
- If there are no important decisions or conventions to document (because you would answer no to both questions in the two-question test), and a human reader or agent can quickly read and understand everything in the source directory, the README does not need to be here at all.

This README, if it exists, should contain a short description of the responsibilities of the code in this directory: what it owns, what it does not. It may contain details useful to a consumer of the code in this directory: the layout of its subdirectories, with links to their READMEs, and its important public types, functions, etc. and what they do. It must not hold an exhaustive list of its public API, or a listing of its source files. A test directory's README holds what its tests cover, how to run them, and the conventions a new test must follow.

This README should also contain any important decisions and conventions related to its function or its use, affecting the directory as a whole or any of its source files: constraints that the source must follow, the threading model, decisions with a long shelf-life, etc. The rationale and background for the decisions and conventions don't belong here, but in the directory's decisions file, which this README links when it exists. A decision about a single file names that file in its text; the README has no section per file.

A source-directory README should stay under 15 KB. The markdown checker's limit is far above that and is a backstop, not the target. When a README passes 15 KB, cut what fails the two-question test, and move any rationale in it to the decisions file.

A directory with its own README is its own source directory, with its own decisions file: a crate root and its `src/` are two.

#### Decisions files in the `notes/` directory

Not every source directory needs a decisions file. It exists only while its source directory's README documents decisions or conventions whose rationale or background is worth recording. When a change removes the last such decision, or the README itself, delete the decisions file in the same change, along with any parts it was split into.

The file should exist at the root of the `notes/` directory, without intervening directories. For example, the decisions file for a source directory `crates/serde/json/` should be `notes/crates-serde-json-decisions.md`. This method for computing the decision file's filename can lead to name collisions (e.g., `crates/serde/json` and `crates/serde-json` would resolve to the same filename), so append a suffix with a number, e.g., `notes/crates-serde-json-decisions-2.md` in the event of a collision with an existing file.

A decisions file over about 30 KB should be broken out into separate files which are linked to from the original decisions file. These may be placed into a subdirectory of the `notes` directory, or given names like `notes/crates-serde-json-decisions-part-1.md` or `notes/crates-serde-json-decisions-macos.md` - choose any names you want, but try to avoid potential name collisions with other decisions files as subdirectories are added or renamed in the future.

Include a link to the original source directory's README from the decisions file. The bidirectional link is how we resolve name collisions and ambiguities.

### Never document

In Markdown and code comments, never document:

- Control flow the code shows plainly
- Layout constants, colors, timings, magic numbers — cite the named constant instead
- How many callers, routes, or tests use a thing, as in "the one route to a terminal pane". The next one makes the count false; name or link them instead
- History: what something used to be, was renamed from, or no longer does. Present tense only; git holds the past. Never write "now", "no longer", "the old", "previously", "this increment". There is no such thing as a limitation "in this increment" — real limitations are present-tense limitations. The exception is a `notes/` file that records history, such as a retrospective.

Additionally, in Markdown, never document:

- Private methods
- Internal call ordering

In Markdown and non-doc comments, never document anything documented elsewhere. Link to it instead.

A doc comment may briefly restate a convention documented somewhere else, because an editor shows doc comments as help for a type, function, constant, etc.

### Editing an existing doc

Read a document first. Never append a new sentence alongside a stale one: if a sentence is wrong, rewrite it; if it describes something that was deleted, delete it.

Expect to run net-negative as often as net-positive. A doc that only ever grows is a defect.

When the authoritative documentation differs from the implementation, which side to correct depends on what just changed: the prose doesn't automatically win. When the implementation was just changed deliberately, the doc needs to be updated.

### Format

- Paragraphs are at most 4 sentences, separated by blank lines. No paragraph over about 600 characters.
- No ALL-CAPS emphasis. Use bold sparingly, for genuine warnings only.

`bazel test //tools/lint:markdown` checks the mechanical half of these rules: line length (in effect paragraph length, because prettier keeps each paragraph on one line), banned changelog words, ALL-CAPS runs and the `notes/` header line, and it warns about a file over 50,000 bytes. It is not advisory and not `manual`: it gates on both platforms through [`gates.sh`](gates.sh), under `bazel test //...` on macOS and through `./tools/lint/markdown_all.sh` on Linux. The script also runs standalone — `./tools/lint/markdown_check.sh <files>` — which is how to check a doc on a host without Bazel. `./gates.sh` also runs `./tools/lint/markdown_size_check.sh`, which fails a file over that size when it grows, and a new file over it.

## Code comments

A non-doc comment is at most two lines, and each line is at most 100 characters, counted from the comment marker, the marker included. Doc comments are exempt: Rust `///`, `//!`, `/** */` and `/*! */`, and Swift `///` and `/** */`. Plain `//`, `#`, `--` and `/* */` are in scope. A line whose text after the marker is a single token with no whitespace, such as a URL or a long path, is exempt from the width limit but still counts as a line, and so is a line of `See` followed by one such token, as a comment's link to its mirror is.

When a comment is over the limit, apply the two-question test to every sentence, in this order: cut what the test says not to document, shorten what is left to fit in two lines, and only then move the remainder into the file's mirror, `notes/<repo-relative path>.md`, under a `##` heading. The comment keeps the constraint and links the heading on its second line, as `See notes/<path>.md#<anchor>`. When the remainder is the rationale for a decision or convention the directory's README states, it goes to the directory's decisions file instead, and the comment links that heading.

The rule against counts under "Never document" applies to doc comments too. doc-lint's [`code-count`](tools/doc-lint/README.md#counts) flags the common forms in comments and `notes/`, a count word directly before a noun such as `tests` or `callers`, but not every wording, so the rule still applies where the check is silent.

A comment or doc never restates a registry's length, its last entry or a range of its discriminants, such as "`0` … `30`" or "`NEW_WINDOW` .. `ZOOM_PANE`"; it names or links the registry instead. Nothing keeps such a copy true, and appending an entry makes it false.

A Markdown or Swift path written in a comment is root-relative, and when it starts with `notes/`, `specs/`, `crates/`, `tools/`, `runtime/`, `bazel/` or `resources/`, doc-lint checks that it exists, and for a Markdown path that its anchor matches a heading. There is no suppression comment. Never convert a comment to a doc comment to escape the limit.

The limits are enforced by [doc-lint](tools/doc-lint/README.md), which gates on both platforms through [`gates.sh`](gates.sh): `//tools/lint:comments` under `bazel test //...` and the checkout-wide `doc-lint --root` on macOS, and every rule through Cargo on Linux. `./gates.sh` runs every rule, the anchor check `doc-anchor` included. Regina's implementation gate sets `WOLF_GATES_DOCS_PENDING=1`, which skips `doc-anchor`, so that a comment can link a README heading while the technical writer has yet to write it; regina's documentation gate runs it ([why](notes/gates.sh.md#doc-anchor)).

## Markdown

When editing Markdown files, avoid adding hard line breaks in a single paragraph.

After editing a Markdown file, reformat it using `prettier --write`.

Note that `.prettierrc` sets `proseWrap: never` for Markdown, so prettier will not break up a long paragraph — it preserves it as a single long line. Shortening paragraphs is an authorial act, not a formatting one.
