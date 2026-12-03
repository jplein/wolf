# The regina harness

This directory runs wolf's tasks through regina, checked out at `~/dev/jplein/regina`, with this Mac as the primary worker and `mugatu` as a Linux secondary. [`SKILL.md`](SKILL.md) is the procedure; [build.md](../../../build.md#under-regina) has what `gates.sh` needs from a regina environment.

The Markdown here and under `.claude/agents/` and `.claude/commands/` gates on both workers: prettier, the markdown checker, and doc-lint's `md-link` and `md-anchor`. Prettier reaches it through `tools/lint/prettier_claude.sh`, which `gates.sh`'s `prettier-claude` step and both documentation gates run, since `.prettierignore` keeps `.claude/` out of the tree-wide step. Format a file here with `prettier --ignore-path /dev/null --write <file>`.

doc-lint's comment rules check `regina-run.sh` as shell, `flow.yaml` as YAML and `regina.conf.template` as an [rc file](../../../tools/doc-lint/README.md#languages), matched by its full name, since regina's config parser takes only a full-line `#` as a comment. `workflow-ref` reads those comments too, so one names an agent by its id, never `test-writer`, or names its work. No gate runs `regina flow validate`: the dev shell has no `regina`, and the flake cannot fetch one, since regina's source is only a checkout on each machine, which no worker can read. Nothing checks the rest of `.claude/`.

#### `SKILL.md`

Purpose: the `regina` skill, the procedure an interactive session follows to carry a request from task files to an integration branch. It is the regina alternative to `/orchestrate`.

#### `regina-run.sh`

Purpose: starts and finishes a run with a tool fixed at its start, and removes merged branches' worktrees.

**Public API** — `start BRANCH`, `finish BRANCH LABEL` and `clean [BRANCH...]`, as [`SKILL.md`](SKILL.md#workflow) steps 3, 8 and 9 use them; `clean` with no branch sweeps `.worktrees/`. It exits 1 on a refusal, a `failed` line or an unremoved named branch, never for a sweep's skips.

**Decisions**

- The state root, `~/.local/state/wolf-regina/KEY`, is outside the run directory: Bazel's `TEST_TMPDIR` nests under it, and `short_tempdir` (`crates/wolf-core/tests/common/mod.rs`) refuses one over `SHORT_TEMP_ROOT_MAX`. So `start` refuses a canonical root over `state_max` bytes.
- `clean` compares physical paths, so a symlink under `.worktrees` cannot lead it outside.
- Merged means an ancestor of local `main`, which a just-started branch is.
- Untracked files count as changes; ignored ones such as `bazel-*` do not, or no built worktree would qualify.
- Only a held `<state>/regina.lock` marks a live run, as the file outlives every command.
- A worktree with a missing directory is skipped and stays registered: `git worktree prune` would also drop records `clean` never chose.
- The run directory and state root stay for a later `start`; remove the state root after `chmod -R u+w`, as its Bazel output roots are read-only.

#### `regina.conf.template`

Purpose: the configuration `start` writes into the run directory.

**Decisions**

- `profile = host`: Podman refuses `seatbelt-default`, and under `light` 3 to 6 cage smokes die of `SIGBUS` on Podman's 64 MB `/dev/shm`, which `host` lifts from regina 7b72b1e, and starve on 2 CPUs and 4 GiB.
- `timeout = 3600` covers session, push and image provisioning besides the gate, measured at about 2 minutes for the first image build and 3m51s for a cold Linux gate.
- `ssh` gives the session and the push `ConnectTimeout=30`, ample for a local banner's second, and `ServerAliveInterval=30` with `ServerAliveCountMax=4`. A host sending no banner hung requests 20 minutes; against a silent listener ssh failed in 30.00 s, and without `ConnectTimeout` waited past 120 s. `sshd` answers ServerAlive whatever the gate prints, so a lost host fails in 2 minutes, a silent gate never; four misses ride out a blip.
- Two documentation gates: macOS, with no Cargo and a Linux-only `markdown_all.sh`, runs Bazel on the task's warm output root. Linux's gawk checks every Markdown file git knows of, more than Bazel's filegroups and the macOS awk see, and no implementation gate follows a documentation-only round.
- `gate-implementation` sets `WOLF_GATES_DOCS_PENDING=1`, leaving `doc-anchor` and `readme-entry` to the documentation gates ([why](../../../notes/gates.sh.md#doc-anchor)); the Linux worker inherits it.
- The comments never spell a placeholder, which `start`'s `sed` would replace.

#### `flow.yaml`

Purpose: regina's five-agent flow less its `final` gate, plus a retrospective agent whose reports go to `notes/retrospectives/`, a documentation-only route and a notes pass.

**Decisions**

- Sets use gitignore semantics, where a directory a set matches takes every file under it, whatever a later `!` says. So a test directory with a README below its top is named by file, as `/crates/*/tests/**/*.rs` and `/crates/wolf-macos/Tests/**/*.swift`, which keeps every README under it in `docs`; a fixture under `crates/*/tests/` outside `testdata/` is the coder's.
- `wiring` is the test writer's and the coder's: wiring a test is part of writing it, and the coder needs `BUILD.bazel` for `compile_data` and deps.
- `specs/` cannot be a set, since a set cannot read the task body: the definitions allow a spec edit only when the task names the spec.
- `documentation-only` runs `./gates.sh` before the technical writer, so a plan of documentation alone reaches review with both gates passed and no coder.
- An approval with notes runs the `-notes` states from the first owner of a note, then the retrospective with no second review, so a note is fixed before the task lands. A `changes-covered` check before each of the pass's gates skips it when no file is dirty and every committed path is judged, as when its owners had no note.

#### `agents/`

Purpose: the six agent definitions the flow names.

**Decisions**

- They are not under `.claude/agents/`, where Claude Code would load them as this session's subagents and clash by name with the `/orchestrate` team.
- Regina's protocol, copied verbatim at regina a9ceabc from `res/definitions/<agent>.md` or, for the retrospective, `.claude/agents/retrospective.md`, is the opening paragraph, `## What Regina tells you`, `## Why you were invoked`, `## Results`, `## The plan`, `## The gates` and the first `## Rules` bullets, but for the sentences wolf changed, most on its flow's states. The rest is wolf's own. Re-copy the protocol at each regina upgrade, keeping wolf's sentences; the copy must pass this directory's gates.
- A shared rule is copied into each definition, never linked: both harnesses send a definition verbatim as the system prompt, so a linked rule reaches only an agent that reads it. The table below is the exception, which `## The project` tells every agent to read.
- [`regina_sections_check.sh`](../../../tools/lint/README.md#regina_sections_checksh) fails the gate when two copies of a section it lists differ.
- The `/orchestrate` team in `.claude/agents/` states some of the same rules on tests, kept in line by hand in the same task. A `#[cfg(test)]` block is the coder's here, since write sets go by path, and the test writer's under `/orchestrate`.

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
