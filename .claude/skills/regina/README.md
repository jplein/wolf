# The regina harness

This directory runs wolf's tasks through regina, checked out at `~/dev/jplein/regina`, with this Mac as the primary worker and `mugatu` as a Linux secondary. It owns the `regina` skill, whose procedure is [`SKILL.md`](SKILL.md), the regina alternative to `/orchestrate`; `regina-run.sh`, which starts, finishes and cleans up a run; and the tool a run reads at its start: the configuration template, the flow and the agent definitions. It owns neither regina itself nor the `/orchestrate` team in `.claude/agents/` and `.claude/commands/`.

[build.md](../../../build.md#under-regina) has what `gates.sh` needs from a regina environment. The reasons behind the decisions below are in [`notes/.claude-skills-regina-decisions.md`](../../../notes/.claude-skills-regina-decisions.md).

The Markdown here and under `.claude/agents/` and `.claude/commands/` gates on both workers: prettier, the markdown checker, and doc-lint's `md-link` and `md-anchor`. Prettier reaches it through `tools/lint/prettier_claude.sh`, which `gates.sh`'s `prettier-claude` step and both documentation gates run, since `.prettierignore` keeps `.claude/` out of the tree-wide step. Format a file here with `prettier --ignore-path /dev/null --write <file>`.

doc-lint's comment rules check `regina-run.sh` as shell, `flow.yaml` as YAML and `regina.conf.template` as an [rc file](../../../tools/doc-lint/README.md#languages), matched by its full name: regina's config parser takes only a full-line `#` as a comment. `workflow-ref` reads those comments too, so one names an agent by its id, never `test-writer`, or names its work. No gate runs `regina flow validate` ([why](../../../notes/.claude-skills-regina-decisions.md#no-flow-validation)). Nothing checks the rest of `.claude/`.

## Runs

`regina-run.sh` takes `start BRANCH`, `finish BRANCH LABEL` and `clean [BRANCH...]`, as [`SKILL.md`](SKILL.md#workflow) steps 3, 8 and 9 use them; `clean` with no branch sweeps `.worktrees/`. It exits 1 on a refusal, a `failed` line or an unremoved named branch, never for a sweep's skips. `start` writes the run's `regina.conf` from `regina.conf.template`.

- `regina-run.sh` keeps the state root, `~/.local/state/wolf-regina/KEY`, outside the run directory, and `start` refuses a canonical root over `state_max` bytes ([why](../../../notes/.claude-skills-regina-decisions.md#state-root)).
- `clean` compares physical paths, and merged means an ancestor of local `main`. Untracked files count as changes and ignored ones such as `bazel-*` do not. Only a held `<state>/regina.lock` marks a live run, and a worktree with a missing directory is skipped and stays registered ([why](../../../notes/.claude-skills-regina-decisions.md#clean)).
- `clean` keeps the run directory and the state root. Remove the state root by hand after `chmod -R u+w`, as its Bazel output roots are read-only.
- In `regina.conf.template`, the Linux worker runs `profile = host` ([why](../../../notes/.claude-skills-regina-decisions.md#profile)), and its `timeout = 3600` covers session, push and image provisioning besides the gate ([why](../../../notes/.claude-skills-regina-decisions.md#timeout)). Its `ssh` gives the session and the push `ConnectTimeout` and `ServerAlive` keepalives, which fail a host that never answers without cutting a silent gate ([why](../../../notes/.claude-skills-regina-decisions.md#ssh)).
- Each worker has a documentation gate of its own: macOS runs Bazel's `//tools/lint:markdown` and doc-lint, Linux `markdown_all.sh` and doc-lint through Cargo ([why](../../../notes/.claude-skills-regina-decisions.md#two-documentation-gates)). Each also runs `markdown_size_check.sh` after its markdown checker ([why](../../../notes/gates.sh.md#gate-order)).
- `gate-implementation` sets `WOLF_GATES_DOCS_PENDING=1`, leaving `doc-anchor` to the documentation gates ([why](../../../notes/gates.sh.md#doc-anchor)); the Linux worker inherits it.
- The template's comments never spell a placeholder, which `start`'s `sed` would replace.

## Agents

`flow.yaml` is regina's five-agent flow less its `final` gate, plus a retrospective agent whose reports go to `notes/retrospectives/`, a documentation-only route and a notes pass. `agents/` holds the definitions it names.

- `flow.yaml` names a test directory with a README below its top by file pattern, as `/crates/*/tests/**/*.rs` and `/crates/wolf-macos/Tests/**/*.swift`, which keeps every README under it in `docs`. A fixture under `crates/*/tests/` outside `testdata/` is the coder's ([why](../../../notes/.claude-skills-regina-decisions.md#write-sets)).
- The `wiring` set is the test writer's and the coder's, and `specs/` is no set: the definitions allow a spec edit only when the task names the spec ([why](../../../notes/.claude-skills-regina-decisions.md#write-sets)).
- `documentation-only` runs `./gates.sh` on the tree before the technical writer, with no coder ([why](../../../notes/.claude-skills-regina-decisions.md#documentation-only)).
- An approval with notes runs the `-notes` states from the first owner of a note, then the retrospective, with no second review. A `changes-covered` check before each of the pass's gates skips it when no file is dirty and every committed path is judged ([why](../../../notes/.claude-skills-regina-decisions.md#the-notes-pass)).
- The definitions are in `agents/`, not `.claude/agents/` ([why](../../../notes/.claude-skills-regina-decisions.md#agent-definitions)).
- Regina's protocol, copied verbatim at regina a9ceabc from `res/definitions/<agent>.md` or, for the retrospective, `.claude/agents/retrospective.md`, is the opening paragraph, `## What Regina tells you`, `## Why you were invoked`, `## Results`, `## The plan`, `## The gates` and the first `## Rules` bullets, but for the sentences wolf changed, most on its flow's states. The rest is wolf's own. Re-copy the protocol at each regina upgrade, keeping wolf's sentences; the copy must pass this directory's gates.
- A shared rule is copied into each definition, never linked ([why](../../../notes/.claude-skills-regina-decisions.md#agent-definitions)). The table below is the exception, which `## The project` tells every agent to read. [`regina_sections_check.sh`](../../../tools/lint/regina_sections_check.sh) fails the gate when two copies of a section or paragraph it lists differ, and takes a checkout root, by default its own, so that it can check a scratch copy.
- The `/orchestrate` team in `.claude/agents/` states some of the same rules, kept in line in the same task: the sections check holds the paragraphs it lists from its reviewer and technical writer, and the rest is kept by hand. A `#[cfg(test)]` block is the coder's here and the test writer's under `/orchestrate` ([why](../../../notes/.claude-skills-regina-decisions.md#agent-definitions)).

## Who writes which document

The write sets in `flow.yaml` say which paths an agent may write; this table says which agent writes each kind of document, and `## The project` in every definition links it.

| Document                                                                                    | Its writer                                                                                                                                                                |
| ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A `README.md`, a test directory's included, `build.md`, and `notes/` but for the rows below | The technical writer                                                                                                                                                      |
| A heading of a test file's `notes/` mirror that a comment in the test links                 | The test writer, in the change that adds the comment; the technical writer writes the rest of the mirror, the coder none of it                                            |
| A heading of a code file's `notes/` mirror that a code comment links                        | The coder, in the change that adds the comment: `doc-ref` fails a missing mirror at the implementation gate, and `doc-anchor` a missing heading at the documentation gate |
| A Markdown link that a deleted file breaks                                                  | The coder, whoever deleted the file, since `md-link` fails it at the implementation gate                                                                                  |
| A heading in a document the technical writer writes, which a link the coder adds needs      | The coder writes it bare, in the change that adds the link, since `md-anchor` fails the link at the implementation gate; the technical writer writes what goes under it   |
| A spec under `specs/`                                                                       | The coder, and only a spec the task instructions name and say what it must come to say                                                                                    |
| A comment or doc comment                                                                    | The coder in code, the test writer in a test, and never the technical writer                                                                                              |
| A report under `notes/retrospectives/`                                                      | The retrospective agent, its own task's alone                                                                                                                             |
| `CLAUDE.md`                                                                                 | No agent: its edits need the user's approval                                                                                                                              |
