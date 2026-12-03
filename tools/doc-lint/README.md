# tools/doc-lint

`doc-lint` enforces the comment limits in [CLAUDE.md](../../CLAUDE.md) and flags comments that cite planning documents absent from the repo or tell how the code changed. It flags counts of a set of code in comments and `notes/`, and registry ranges in comments and Markdown. It checks the doc paths written in comments and the `notes/` mirror conventions, and, over a whole checkout, relative links in Markdown, anchored doc paths in strings and plain-text files, the `<file>.rs::<item>` spans whose item no matching file declares, and that each source file has its entry in its directory's README.

It is a std-only Rust binary in a Cargo workspace of its own. The per-file view of the source is in [`src/README.md`](src/README.md), and the tests are described in [`tests/README.md`](tests/README.md).

## Command line

```sh
doc-lint --root <dir>            # every rule over the tree under <dir>
doc-lint --root <dir> [--skip-doc-anchor] [--skip-readme-entry]   # every rule but those named
doc-lint --files <path>...       # comment limits, workflow-ref, code-count, history-word, registry-range and doc-ref, relative to the cwd
doc-lint strip <file>            # the file with every comment removed
doc-lint same-code <old> <new>   # exit 0 when the two differ only in comments
```

Each `--skip-` flag may be given once, in any order, and drops its rule's findings; an unknown or repeated flag is a usage error. `gates.sh` passes both under `WOLF_GATES_DOCS_PENDING=1`, regina's implementation gate.

Findings go to stdout as `path:line: [rule] message`, sorted by path and then line, and a clean run prints nothing there. Exit status 0 is clean, 1 is findings or, for `same-code`, a code difference, and 2 is a usage or I/O error. Paths are root-relative under `--root` and printed as given, less a leading `./`, under `--files`; a `--files` path with no language is skipped.

`strip` removes every comment, doc comments included, and keeps strings verbatim; outside strings it trims trailing whitespace and drops blank lines, so deleting a comment block and the blank lines around it changes nothing. `same-code` strips both files with the language of `<new>`'s name and prints the first differing stripped line. It is how a comment-only edit proves it changed no code.

## Rules

| Rule | Mode | Fails on | Message |
| --- | --- | --- | --- |
| `comment-lines` | both | A non-doc comment block over `MAX_COMMENT_LINES` (2) lines, reported at its first line. | `comment is N lines (max 2): cut it, shorten it, or move the rest to notes/<path>.md under a heading and link it` |
| `comment-width` | both | A non-doc comment line over `MAX_COMMENT_WIDTH` (100) chars, counted from the marker, the marker included. | `comment line is N chars (max 100), measured from the comment marker` |
| `doc-ref` | both | A Markdown or Swift path in any comment, doc comments included, that does not exist; under `--root`, an anchored Markdown path in a string or a plain-text file too, from [References and anchors](#references-and-anchors). | `<ref> does not exist` |
| `doc-anchor` | `--root`, not under `--skip-doc-anchor` | The `#anchor` of a Markdown path in a comment, a string or a plain-text file, when it matches no heading of the file. | `<site> path <file> has no heading with anchor #x`, `<site>` being `comment`, `string` or `text` |
| `item-ref` | `--root` | A `<file>.rs::<item>` code span in a comment, doc comments included, or in a Markdown prose line outside `notes/retrospectives/`, whose item no file it names declares, from [Item references](#item-references). | `"<span>": no <path> in the tree declares <ident>`, or `"<span>": no .rs file in the tree ends in <path>` when no file matches |
| `workflow-ref` | both | A comment line, doc comments included, holding a pattern from [Workflow references](#workflow-references). | `workflow reference "<matched text>": it cites a planning document that is not in the repo; state the reason in present tense or delete it` |
| `code-count` | both; `notes/` Markdown under `--root` | A comment line, doc comments included, or a `notes/` prose line, holding a count from [Counts](#counts). | `count "<match>": it goes false when the next one is added; name the members or drop the count` |
| `history-word` | both | A comment line, doc comments included, holding a phrase from [History words](#history-words). | `history word "<match>": it tells how the code changed, which git records; state what it does in present tense or delete it` |
| `registry-range` | both; Markdown under `--root` | A comment line, doc comments included, or a Markdown prose line outside `notes/retrospectives/`, holding a range from [Registry ranges](#registry-ranges). | `range "<match>": it goes false when the registry gains a member; name or link the registry instead` |
| `notes-orphan` | `--root` | A mirror `notes/<P>.md` whose `<P>` does not exist. | `notes/<P>.md mirrors <P>, which does not exist` |
| `notes-unlinked` | `--root` | A `##` heading of a mirror that no comment in `<P>` links to. | `heading "<text>" (#slug) is not linked from any comment in <P>` |
| `md-link` | `--root` | A relative link, image or reference definition whose target does not exist. | `<target> does not exist` |
| `md-anchor` | `--root` | A link fragment that matches no heading of the target Markdown file. | `<file> has no heading with anchor #x` |
| `readme-entry` | `--root`, not under `--skip-readme-entry` | A source file with no entry in its README, or an entry that repeats, leaves its directory, names a missing path or a file a deeper README owns, from [README entries](#readme-entries). | `<file> has no #### entry`, `<path> has a second entry; its first is at line N`, `<path> is outside <dir>/`, `<path> does not exist`, `<path> belongs to <dir>/README.md` |
| `bazel-coverage` | `--root` | A `BUILD.bazel` whose `//<dir>:comment_srcs` or `//<dir>:markdown_srcs` is not listed in `tools/lint/BUILD.bazel`. | `tools/lint/BUILD.bazel does not list "<label>"` |

`bazel-coverage` runs only when the root has a `tools/lint/BUILD.bazel`, and the root package's labels are written `//:comment_srcs`. A label counts only when quoted in full.

### Comment limits

A full-line comment has only whitespace before its marker. Full-line line comments on consecutive lines with the same marker family and doc-ness form one block; Rust's `//`, `///` and `//!` are three families. A block comment is its own block, and so is a trailing comment, which never joins the comment lines after it.

Every physical line counts toward the limit, blank comment lines included, except a block comment's delimiter-only first or last line such as `/*`, `*/`, `--[[`, `]]`, or a Lua closer written with a leading `--`, as in `--]]` or `--]==]`. Width is counted in chars, the marker included and trailing whitespace excluded, from the marker on a comment's first line and from the first non-space char on a block's later lines. A line whose text after the marker is a single token with no whitespace, such as a URL, is exempt from the width limit but still counts as a line. So is a line of `See`, one space and such a token, as a comment's link to its mirror is; `See` is matched case-sensitively, on any line of a block.

There is no suppression comment. The exemptions are structural: doc comments, the single-token and `See <token>` width exemptions, and the excluded paths below.

### Workflow references

The patterns are `note to coder`, `note to the coder`, `the coder`, `the coders`, `test-writer`, `test writer`, `test-writers`, `test writers`, `architect plan`, `the architect`, `per plan`, `per the plan`, `from the plan`, `feature plan`, `fix plan`, `plan §`, `plan section`, and `OD` or `OQ` followed by digits or by `-` and ASCII letters or digits. Strings and Markdown are never scanned.

Matching ignores ASCII case, and a match end that is alphanumeric or `_` must not touch another such char. An id's digits or letters are taken greedily before that check, so `plan §4`, `OD2.`, `oq-a` and `method-OQ-1` match while `COD2`, `OD2B`, `OD2_x`, `OQ-1_x`, a bare `OD-`, `lathe coder` and `the architecture` do not. Each line gets at most one finding, even when two comments share it, quoting the leftmost match, the longest at that position, as the source spells it.

Bare `the plan`, `§`, and ids such as `D4`, `O2`, `H1` or `S1` are not patterns, because the code uses them as domain terms: restore plans, `CSS 2.1 §10.8`, `-O2`, file-local heights and labels.

### Counts

A count of a set of code, such as its callers or a registry's members, goes false when the next member is added, so `code-count` flags a count word directly before a noun naming such a set. Matching ignores ASCII case and stays within one line. A word is a maximal run of ASCII alphanumerics, `_` and `-`, and each step between two words is exactly one space, so `two pinned smokes`, `smokestacks` and `rev-two tests` do not match. A count is:

- `two` to `twelve`, or `both`, then `smokes`, `guards`, `exemptions`, `callers`, `routes` or `tests`;
- `second` to `twelfth`, then `smoke`, `guard`, `exemption`, `caller`, `route` or `test`, unless the word before it is `a`, `an` or `no`, which make it mean "another", as in "a second test could race it";
- `the one`, then one of those singular nouns.

Each line gets at most one finding, quoting its leftmost match as the source spells it. Strings are never scanned. Under `--root` the rule also reads every `.md` file under `notes/`, outside fenced code and with inline code blanked, so a count written as code is not one. `notes/retrospectives/` is exempt: a retrospective reports one task's commits, a fixed past that no new member makes false, and the gates would otherwise fail it on counts that are correct. There is no per-site allowlist.

These are deliberately not patterns, because most of their hits are not counts of code: `first`, which mostly gives run order; `one` without `the`, which nearly always means "a single"; the nouns `block`, `sibling` and `body`, which mostly name Markdown blocks, sibling files and HTML bodies; and digits, as in `§7 smokes` or `row 13 tests`.

### History words

A comment that tells how the code changed states what git records, and goes stale with the next change, so `history-word` flags these phrases: `this change`, `pre-change`, `this increment`, `earlier decision`, `used to be`, `until now` and `previously`. Matching ignores ASCII case and stays within one line. Words are split as in [Counts](#counts) and each step between two words is exactly one space, so `previously-seen` and `pre-changed` do not match. Each line gets at most one finding, quoting its leftmost match as the source spells it.

`previously` after `the`, `a`, `an` or `no` is no match, because it then describes a runtime state, as in `the previously cached selection`. Strings and Markdown are never scanned: a README's history wording is the Markdown checker's `changelog` rule's, and `notes/` is exempt from that rule.

These are deliberately not patterns. Most comment hits of `now`, `no longer` and `the old` describe a runtime change of state, as in `a path that no longer exists`, and their history sense is written in the same construction, so no pattern narrower than `until now` separates the two. `pre-existing` names a file present before a test runs, `renamed from` a buffer renamed by `:saveas`, and `base commit` a git object that regina's documents name.

There is no per-site allowlist. For the excluded words it would list most of their comment hits, each correct in its runtime sense, and every new such comment would fail the gate until it was listed or reworded.

### Registry ranges

A comment or doc that restates a registry's range of discriminants goes false when the registry gains a member, so `registry-range` flags two code spans on one line joined as a range. Each span holds one token, `[A-Za-z0-9_]` runs optionally joined by `::` as in `Rule::A`, and between them, spaces trimmed, is `…`, `...` or `..`. An en dash `–` or a hyphen `-` joins them too, but only when both spans are all digits, because between names a dash is a subtraction or a pair.

A range is no match when `"` directly precedes its first backtick and directly follows its last, so a rule can quote its example, as `CLAUDE.md` quotes "`0` … `30`". A single span such as `0..n` is code, bare numbers in prose are not spans, and a span holding anything but a token, such as an HTML tag, does not match. Each line gets at most one finding, the leftmost, quoted from the first span's opening backtick to the second's closing one.

Strings are never scanned. Under `--root` the rule also reads the prose lines of every walked `.md` file, outside fenced code and with code spans kept, except under `notes/retrospectives/`, which reports a fixed past.

### Item references

A reference is a code span whose whole content is `<file>.rs::<item>`, optionally followed by `()`. The path runs over `[A-Za-z0-9_.@+/-]` and does not start with `/`, and the item is one Rust identifier. A span with a second segment, naming a variant, field or method, is not a reference, since none of those has a declaring keyword; neither is a path into an excluded prefix.

`item-ref` reads every comment line of a walked source file, doc comments included, and the prose lines of every walked `.md` file outside fenced code. `notes/retrospectives/` is exempt, because a retrospective cites the tree at its own commit.

The candidates are the walked `.rs` files whose root-relative path is the span's path or ends in `/` and it, and the reference passes when any candidate declares the item. The match is tree-wide because citations cross directories and crates: resolving against the citing file's directory or crate fails correct spans. Where a basename names two files, the item tells them apart.

A file declares a name that directly follows `fn`, `struct`, `enum`, `union`, `trait`, `type`, `const`, `static`, `static mut`, `mod` or `macro_rules!` in its code, with comments and strings blanked, so a name written only in a comment or a string is no declaration.

### References and anchors

A reference starts at a line start, whitespace or one of `` ` ' " ( [ < ``, begins with `notes/`, `specs/`, `crates/`, `tools/`, `runtime/`, `bazel/` or `resources/`, runs over `[A-Za-z0-9_.@+/-]`, and is cut back to its last `.md` or `.swift` that no word char follows, so `X.swift.md` is a Markdown path. An `#anchor` directly after a `.md` path counts; a `.swift` path is checked for existence alone. A token without either, such as the placeholder `notes/<crate>-decisions.md`, is not a reference, and neither is a path into an excluded prefix. References resolve against the root, or the cwd under `--files`.

Anchors follow GitHub: `#`-style headings outside fenced code, lowercased, with every char that is not alphanumeric, a space, `-` or `_` dropped and spaces turned into `-`; a repeated anchor takes `-1`, `-2` and so on. `heading_slug` computes one heading's anchor before that suffix.

Under `--root`, the anchored Markdown paths, `<path>.md#<anchor>`, in every string literal of a source file and on every line of a walked file that has no language, is not Markdown and holds no `\0` byte are references too. These are where a heading is cited that neither the comment rules nor `md-anchor` read, such as a test's failure message or an allowlist's `#` lines, so a removed heading they cite fails. A Markdown file gets `md-link` and `md-anchor` instead, and its prose and code spans are not read for anchored paths.

An anchorless path in a string or a text file is often test data and is no reference. The strings of files under `tools/doc-lint/` are never read, because doc-lint's tests write broken references into strings as the input they lint.

A heading named by its text in prose, as in `under "The verification gate"`, is no reference, and no rule checks it.

Markdown links are inline links and images, including `<…>` destinations, and reference definitions, outside fenced and inline code. A target with a URI scheme such as `https:` or `mailto:` is skipped, a title is dropped and `%XX` escapes are decoded. A target resolves against the file's directory, or the root when it starts with `/`, and must exist as a file or a directory.

### README entries

`readme-entry` checks [CLAUDE.md](../../CLAUDE.md)'s rule that exactly one document describes each file. Each walked `README.md` below the root owns the files under its directory, down to the next directory with a `README.md` of its own. So a helper subdirectory with none, such as `tests/common/`, is described by its parent under a relative path, as `common/mod.rs`, and a source file at a crate root, such as `crates/wolf-test-support/defs.bzl`, gets its entry in the crate's `README.md`. The root's own `README.md` holds no entries: it is the project overview, and the root's files are described in `build.md` and their `notes/` mirrors.

A source file is a walked file with a language from [Languages](#languages), less `Cargo.toml` and `BUILD.bazel`, which get no entry. Markdown, data files such as fonts, licences, PNG goldens and lock files, and files in a language doc-lint cannot lex, such as Python or Zig, need none; an entry for one passes when the file exists.

An entry is a `####` heading outside fenced code whose whole title is one code span holding a path with a `.` or a `/`, so a heading such as `` `wolf.setup(chan)` `` or `` `MAX_LINES` `` is no entry. The path resolves against the README's directory and must stay inside it and exist, and a file must not lie under a deeper README's directory. A path ending in `/` names a directory, which is exempt from that last rule. A missing entry is reported at the README's line 1, a bad one at its heading.

### Mirrors

`notes/<P>.md` is a mirror whenever `<P>`'s file name has a language, so `notes/src/a.rs.md` mirrors `src/a.rs`. Every `##` heading in a mirror must be the anchor of a reference to the mirror from a comment in `<P>`. Any other `notes/` file is free-form.

## Languages

| Language   | Files                                                                               | Line marker                          | Block comment            | Exempt doc forms                                                   |
| ---------- | ----------------------------------------------------------------------------------- | ------------------------------------ | ------------------------ | ------------------------------------------------------------------ |
| `Rust`     | `*.rs`                                                                              | `//`                                 | `/* */`, nesting         | `///` (not `////`), `//!`, `/** */` (not `/**/`, `/***`), `/*! */` |
| `Swift`    | `*.swift`                                                                           | `//`                                 | `/* */`, nesting         | `///`, `/** */`                                                    |
| `C`        | `*.c`, `*.h`                                                                        | `//`                                 | `/* */`                  | none                                                               |
| `Css`      | `*.css`                                                                             | none                                 | `/* */`                  | none                                                               |
| `Lua`      | `*.lua`                                                                             | `--`, `---` included                 | `--[[ ]]`, `--[==[ ]==]` | none                                                               |
| `Shell`    | `*.sh`, `*.sh.tpl`, `.envrc`                                                        | `#` at a word start                  | none                     | none                                                               |
| `Starlark` | `BUILD.bazel`, `BUILD`, `*.bzl`, `MODULE.bazel`, `WORKSPACE*`                       | `#`                                  | none                     | none                                                               |
| `Nix`      | `*.nix`                                                                             | `#`                                  | `/* */`                  | none                                                               |
| `Toml`     | `*.toml`                                                                            | `#`                                  | none                     | none                                                               |
| `Yaml`     | `*.yaml`, `*.yml`                                                                   | `#` at a line start or after a blank | none                     | none                                                               |
| `HashLine` | `.bazelrc`, `.bazelignore`, `.gitignore`, `.prettierignore`, `regina.conf.template` | `#` as first non-space               | none                     | none                                                               |

**The Bazel file list must match this table.** `COMMENT_LINT_PATTERNS` in [`tools/lint/defs.bzl`](../lint/defs.bzl) holds the patterns every package globs. The root `BUILD.bazel` adds the root-level names, globs the patterns under the `.claude/` directories the walk reads, and names `regina.conf.template`, which no pattern matches. A file missing from the patterns is checked on Linux and skipped on macOS.

A file with no language gets no comment rule. Under `--root`, a Markdown file gets the Markdown rules, and of any other file only its anchored references are read, as [References and anchors](#references-and-anchors) says. Text inside a string is string content, so shell comments in a Nix `''` string, a generated `BUILD` file in a Starlark `"""` string, a heredoc body, a YAML block scalar's body or a script in a Rust string are not linted.

## Exclusions

The walk never follows symlinks. It skips directories named `.git`, `target`, `.direnv`, `.worktrees`, `.workspace`, `.claude`, `node_modules`, `.wolf`, `bazel-*` and `*.xcodeproj`, and the prefixes `crates/wolf-ffi/generated/`, `tools/doc-lint/tests/fixtures/` and `tools/lint/testdata/`, which are not references either. The walk still reads `.claude/skills/regina/`, `.claude/agents/` and `.claude/commands/` in full, never through a symlink, so their Markdown gets `md-link` and `md-anchor` and their sources the comment rules; nothing else under `.claude/` is read. `WalkConfig::repo_default()` holds the three lists, and a fourth: `tools/doc-lint/`, whose strings are never read for references.

## Building and testing

On Linux, from the repository root inside the devShell:

```sh
cargo build --manifest-path tools/doc-lint/Cargo.toml
cargo test --manifest-path tools/doc-lint/Cargo.toml
cargo clippy --manifest-path tools/doc-lint/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path tools/doc-lint/Cargo.toml -- --check
cargo run --quiet --manifest-path tools/doc-lint/Cargo.toml -- --root .
```

On macOS, `bazel test //tools/doc-lint/...` runs the tests, and `//tools/lint:comments` runs `doc-lint --files` over every package's `comment_srcs`; no Bazel test runs `--root`. [`gates.sh`](../../gates.sh) gates on all of these on both platforms, `--root` with every rule, as the documentation gate runs it; see [`build.md`](../../build.md#the-verification-gate). Under `WOLF_GATES_DOCS_PENDING=1`, regina's implementation gate, it runs `--root <dir> --skip-doc-anchor --skip-readme-entry` instead, for the reason in [its notes](../../notes/gates.sh.md#doc-anchor).

## Decisions

- Rust rather than awk, because finding comments takes per-language string lexing: raw strings, Swift interpolation, Nix `''` strings, Lua long brackets, and shell's `$#`, `${x#y}` and heredocs. The same lexer powers `same-code`.
- A workspace of its own with no dependencies, so the root `Cargo.lock` and the `crate_universe` repin, which only macOS can run, are untouched, and Bazel builds it with plain `rust_library`. Its `Cargo.toml` sets `rust-version` to the pinned Rust version, which [`rust_version_check.sh`](../lint/README.md#rust_version_checksh) holds equal to the root workspace's.
- Width is measured from the marker, the marker included, so indentation never pushes a comment over the limit.
- `item-ref` runs under `--root` only, because a basename resolves against the walk's file list, which `--files` does not have. So does `readme-entry`, which matches that list against every README.
- Markdown links are checked under `--root` only, because a Bazel test's runfiles hold only declared inputs, never every link target. For the same reason `//tools/lint:comments` stages every package's Markdown as data, since `--files` resolves references against the cwd, which under Bazel is the runfiles root.
