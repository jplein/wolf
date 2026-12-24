# tools/doc-lint

`doc-lint` enforces the comment limits in [CLAUDE.md](../../CLAUDE.md) and the documentation rules a machine can check in comments, `notes/` and Markdown. Its library and lexers are in [`src/`](src/README.md), its tests in [`tests/`](tests/README.md), and the rationale for its decisions in [doc-lint's decisions](../../notes/tools-doc-lint-decisions.md).

## Command line

```sh
doc-lint --root <dir>            # every rule over the tree under <dir>
doc-lint --root <dir> --skip-doc-anchor   # every rule but doc-anchor
doc-lint --files <path>...       # the rules not marked under --root, relative to the cwd
doc-lint --root <dir> --files <path>...   # the same, relative to <dir>
doc-lint strip <file>            # the file with every comment removed
doc-lint same-code <old> <new>   # exit 0 when the two differ only in comments
doc-lint lost-sentences <before> <after> [<path>...]   # what a change of Markdown lost or doubled
```

`--skip-doc-anchor` drops that rule's findings and may be given once; an unknown or repeated flag is a usage error.

Findings go to stdout as `path:line: [rule] message`, sorted by path and then line, and a clean run prints nothing there. Exit status 0 is clean, 1 is findings or, for `same-code`, a code difference, or, for `lost-sentences`, a sentence lost or doubled, and 2 is a usage or I/O error. Paths are root-relative under `--root` alone and printed as given, less a leading `./`, under `--files`; a `--files` path with no language is skipped, and one that is not a regular file exits 2 before any file is linted.

`strip` removes every comment, doc comments included, and keeps strings verbatim; outside strings it trims trailing whitespace and drops blank lines. `same-code` strips both files with the language of `<new>`'s name and prints the first differing stripped line.

`lost-sentences` reads every `*.md` file under the trees `<before>` and `<after>`. For each file the two trees hold differently, or one alone, it prints `lost <path>: <sentence>` for each sentence the file held before that no file holds after, and `doubled <path> (<n> files): <sentence>` for one that more files hold after than before, then `<n> lost, <n> doubled`.

A `<path>`, a file or a directory of either tree, limits the files listed but not those searched, and one naming no Markdown file of either is a usage error. [`tools/lost-sentences.sh`](../README.md#the-sentence-check) makes the trees from a commit and the checkout ([why](../../notes/tools-doc-lint-decisions.md#lost-sentences)).

A sentence is a table row whole, or one of the sentences of another line outside fenced code, a table's rule row and the `Last verified at` line. A link or an image is written `[]`, its text and target dropped, a heading's or a list item's marker and every `**` are dropped, and each run of whitespace becomes one space. A sentence ends at `.`, `!` or `?` before a space and an ASCII capital, a backtick, `[`, `(` or `"`.

## Rules

A rule runs in both modes unless its entry names one, and one that reads comments reads doc comments too, but for the comment limits. `workflow-ref`, `code-count`, `history-word` and `registry-range` never read strings, match within one line, and report a line once, quoting its leftmost match as the source spells it. No rule has a suppression comment or a per-site allowlist.

- `comment-lines`: a non-doc comment block over `MAX_COMMENT_LINES` lines, reported at its first line.
- `comment-width`: a non-doc comment line over `MAX_COMMENT_WIDTH` chars.
- `doc-ref`: a Markdown or Swift path in any comment, or under `--root` an [anchored path elsewhere](#references-and-anchors), that does not exist.
- `doc-anchor`, under `--root` but not `--skip-doc-anchor`: the `#anchor` of a Markdown path in a comment, a string or a plain-text file, when it matches no heading of the file.
- `item-ref`, under `--root`: a `<file>.rs::<item>` code span in a comment or in a Markdown prose line outside `notes/retrospectives/`, whose item no file it names declares.
- `workflow-ref`: a comment line holding a pattern from [Workflow references](#workflow-references).
- `code-count`: a comment line, or under `--root` a `notes/` prose line, holding a count from [Counts](#counts).
- `history-word`: a comment line holding a phrase from [History words](#history-words).
- `registry-range`: a comment line, or under `--root` a Markdown prose line outside `notes/retrospectives/`, holding a range from [Registry ranges](#registry-ranges).
- `notes-orphan`, under `--root`: a mirror `notes/<P>.md` whose `<P>` does not exist.
- `notes-unlinked`, under `--root`: a `##` heading of a mirror that no comment in `<P>` links to.
- `md-link`, under `--root`: a relative link, image or reference definition whose target does not exist.
- `md-anchor`, under `--root`: a link fragment that matches no heading of the target Markdown file.
- `bazel-coverage`, under `--root`: a `BUILD.bazel` whose `//<dir>:comment_srcs` or `//<dir>:markdown_srcs` is not listed in `tools/lint/BUILD.bazel`.
- `readme-file-section`, under `--root`: a heading of a `README.md` below the root whose whole title is one code span holding a path.
- `decisions-link`, under `--root`: a decisions file that links no `README.md` linking it back, and a README's link to a decisions file that does not link back.

`bazel-coverage` runs only when the root has a `tools/lint/BUILD.bazel`, and the root package's labels are written `//:comment_srcs`. A label counts only when quoted in full.

### Comment limits

A full-line comment has only whitespace before its marker. Full-line line comments on consecutive lines with the same marker family and doc-ness form one block; Rust's `//`, `///` and `//!` are three families. A block comment is its own block, and so is a trailing comment, which never joins the comment lines after it.

Every physical line counts toward the limit, blank comment lines included, except a block comment's delimiter-only first or last line such as `*/`, or a Lua closer written with a leading `--`, as in `--]]` or `--]==]`.

Width is counted in chars, the marker included and trailing whitespace excluded, from the marker on a comment's first line and from the first non-space char on a block's later lines. The single-token and `See` exemptions are [CLAUDE.md's](../../CLAUDE.md#code-comments), with `See` and one space matched case-sensitively on any line of a block.

### Workflow references

The patterns are `note to coder`, `note to the coder`, `the coder`, `the coders`, `test-writer`, `test writer`, `test-writers`, `test writers`, `architect plan`, `the architect`, `per plan`, `per the plan`, `from the plan`, `feature plan`, `fix plan`, `plan §`, `plan section`, `base code` and `base run`; `plan` or `review` then one space and digits; `task` then one space, an ASCII letter and two digits; and `OD` or `OQ` followed by digits or by `-` and ASCII letters or digits.

Matching ignores ASCII case, and a match end that is alphanumeric or `_` must not touch another such char. An id's digits or letters are taken greedily before that check.

Bare `the plan`, `§`, and ids such as `D4` or `O2` are deliberately not patterns.

### Counts

`code-count` flags a count word directly before a noun naming a set of code. Matching ignores ASCII case. A word is a maximal run of ASCII alphanumerics, `_` and `-`, and each step between two words is exactly one space. A count is:

- `two` to `twelve`, or `both`, then `smokes`, `guards`, `exemptions`, `callers`, `routes` or `tests`;
- `second` to `twelfth`, then `smoke`, `guard`, `exemption`, `caller`, `route` or `test`, unless the word before it is `a`, `an` or `no`, which make it mean "another";
- `the one`, then one of those singular nouns.

In `notes/`, `notes/retrospectives/` is exempt, fenced code is skipped and inline code is blanked, so a count written as code is not one.

`first`, `one` without `the`, the nouns `block`, `sibling` and `body`, and digits are deliberately not patterns.

### History words

`history-word` flags these phrases: `this change`, `pre-change`, `this increment`, `earlier decision`, `used to be`, `until now` and `previously`. Matching ignores ASCII case, and words are split and joined as in [Counts](#counts).

`previously` after `the`, `a`, `an` or `no` is no match. Markdown's history wording is the Markdown checker's `changelog` rule's.

`now`, `no longer`, `the old`, `pre-existing`, `renamed from` and `base commit` are deliberately not patterns.

### Registry ranges

`registry-range` flags two code spans on one line joined as a range. Each span holds one token, `[A-Za-z0-9_]` runs optionally joined by `::` as in `Rule::A`, and between them, spaces trimmed, is `…`, `...` or `..`. An en dash `–` or a hyphen `-` joins them too, but only when both spans are all digits.

A range is no match when `"` directly precedes its first backtick and directly follows its last. A single span such as `0..n` is no range.

### Item references

A reference is a code span whose whole content is `<file>.rs::<item>`, optionally followed by `()`. The path runs over `[A-Za-z0-9_.@+/-]` and does not start with `/`, and the item is one Rust identifier. A span with a second segment, naming a variant, field or method, is not a reference; neither is a path into an excluded prefix.

The candidates are the walked `.rs` files whose root-relative path is the span's path or ends in `/` and it. The match is tree-wide, never relative to the citing file, and the reference passes when any candidate declares the item. A file declares a name that directly follows `fn`, `struct`, `enum`, `union`, `trait`, `type`, `const`, `static`, `static mut`, `mod` or `macro_rules!` in its code, with comments and strings blanked.

### References and anchors

A reference starts at a line start, whitespace or one of `` ` ' " ( [ < ``, begins with one of the directories `refs.rs` lists, runs over `[A-Za-z0-9_.@+/-]`, and is cut back to its last `.md` or `.swift` that no word char follows. An `#anchor` directly after a `.md` path counts; a `.swift` path is checked for existence alone. A token with no `.md` or `.swift` path is not a reference.

A path into an excluded prefix is no reference. References resolve against `--root`'s dir, or the cwd under `--files` without it. Anchors follow GitHub over `#`-style headings outside fenced code, as `heading_slug` computes them, and a repeated anchor takes `-1`, `-2` and so on.

Under `--root`, the anchored Markdown paths, `<path>.md#<anchor>`, in every string literal of a source file and on every line of a walked file that has no language, is not Markdown and holds no `\0` byte are references too. An anchorless path there is no reference, and the strings of files under `tools/doc-lint/` are never read. A Markdown file gets `md-link` and `md-anchor` instead, and its prose and code spans are not read for anchored paths.

Markdown links are inline links and images, including `<…>` destinations, and reference definitions, outside fenced and inline code, but never a bare `<…>` autolink. A target with a URI scheme such as `https:` or `mailto:` is skipped, a title is dropped and `%XX` escapes are decoded. A target resolves against the file's directory, or the root when it starts with `/`, and must exist as a file or a directory.

### Mirrors

`notes/<P>.md` is a mirror whenever `<P>`'s file name has a language. Any other `notes/` file is free-form.

### README sections and decisions files

`readme-file-section` reads headings of any level outside fenced code, and a title is a path when it is one code span whose trimmed content runs over `[A-Za-z0-9_.@+/-]` and holds a `.` or `/`.

A decisions file is a file at the root of `notes/` named `<name>-decisions.md`, or `<name>-decisions-<n>.md` for a number `<n>`, never a part ([why](../../notes/tools-doc-lint-decisions.md#readme-sections-and-decisions-files)). A README is any walked `README.md`, the root's included.

A link counts when its target resolves to the other file, as in [References and anchors](#references-and-anchors). A link to a decisions file that does not exist is `md-link`'s alone.

## Languages

A file's name gives its language, line marker and block comment:

- `Rust`, `*.rs`: `//` and nesting `/* */`.
- `Swift`, `*.swift`: `//` and nesting `/* */`.
- `C`, `*.c` and `*.h`: `//` and `/* */`.
- `Css`, `*.css`: `/* */` alone.
- `Lua`, `*.lua`: `--`, `---` included, and `--[[ ]]` or `--[==[ ]==]`.
- `Shell`, `*.sh`, `*.sh.tpl` and `.envrc`: `#` at a word start.
- `Starlark`, `BUILD.bazel`, `BUILD`, `*.bzl`, `MODULE.bazel` and `WORKSPACE*`: `#`.
- `Nix`, `*.nix`: `#` and `/* */`.
- `Toml`, `*.toml`: `#`.
- `Yaml`, `*.yaml` and `*.yml`: `#` at a line start or after a blank.
- `HashLine`, `.bazelrc`, `.bazelignore`, `.gitignore`, `.prettierignore` and `regina.conf.template`: `#` as the first non-space char.

The doc comments, which the limits exempt, are Rust's `///` (not `////`), `//!`, `/** */` (not `/**/` or `/***`) and `/*! */`, and Swift's `///` and `/** */`; no other language has one.

`COMMENT_LINT_PATTERNS` in [`tools/lint/defs.bzl`](../lint/defs.bzl) must match this list, as [Adding a package](../lint/README.md#adding-a-package) says. A file with no language gets no comment rule. Text inside a string is string content and is not linted, a heredoc body and a YAML block scalar's body included.

## Exclusions

The walk never follows symlinks, and skips the directories and prefixes `WalkConfig::repo_default()` lists, test fixtures, generated bindings and build output among them. Under `.claude/` it reads only `.claude/skills/regina/`, `.claude/agents/` and `.claude/commands/`.

## Building and testing

On Linux, [`gates.sh`](../../gates.sh)'s `fmt-doc-lint`, `clippy-doc-lint` and `doc-lint` steps give the Cargo commands, run from the repository root inside the devShell, and [`tests/`](tests/README.md) says how to run the tests. On macOS, `//tools/lint:comments` runs `doc-lint --files` over every package's `comment_srcs`; no Bazel test runs `--root`. `gates.sh` gates on all of these on both platforms.

## Decisions

- doc-lint is Rust, in a workspace of its own with no dependencies ([why](../../notes/tools-doc-lint-decisions.md#a-rust-workspace-of-its-own)). Its `Cargo.toml` sets `rust-version` to the pinned Rust version, which [`rust_version_check.sh`](../lint/rust_version_check.sh) holds equal to the root workspace's.
- No comment in doc-lint, its tests' included, spells a pattern of `workflow-ref`, `code-count` or `history-word`, even to explain it: the patterns live in string literals ([why](../../notes/tools-doc-lint-decisions.md#doc-lints-own-comments)).
