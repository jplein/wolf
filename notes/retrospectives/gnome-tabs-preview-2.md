# Retrospective: worker facts and three wordings in regina's agent definitions

Last verified at commit `4ef9feef61637fcfd5386684939aa1c5ea9aefa7`.

The task added six worker facts to the definitions under `.claude/skills/regina/agents/` and fixed three wordings, each taken from a recommendation or finding of an earlier `cleanup-*` report. The coder's commit `006c193` changed seven definition files, and the technical writer's `4ef9fee` added a "Two clippies." caveat to `tools/lint/README.md`. All nine items were made.

Four invocations cost about $6.77 and 23 minutes of agent time. There was no round trip: one plan, one review that approved with no notes to fix, and every gate passed on both workers on its first run. `architect-1` was $3.97 and 10.5 minutes of that, `coder-1` $0.59, `technical-writer-1` $0.49 and `reviewer-1` $1.72.

## What went well

- **A plan that quoted every old and new text made the edits cheap.** Plan 1 §3 gave each replacement as exact text, with which copies of a shared paragraph it went to. `coder-1` applied all of them with one script that asserted each old text matched exactly once, and finished in 14 turns for $0.59; its report says nothing made the work harder.
- **`tools/lint/regina_sections_check.sh` made the shared copies safe to edit.** Items 1 and 3 each touched a paragraph copied into four or six definitions. The architect read the script to learn the copy groups, plan 1 §1 named them, and the `regina-sections` step passed on both workers on the first run, so no copy drifted.
- **Every premise was measured before it was written down.** `architect-1` ran three `regina on linux` probes and two zsh probes, which gave plan 1 P1 to P3, and left the one it could not settle, whether `target/` keeps a file, to `coder-1` as M1. `reviewer-1` confirmed each new sentence from those probe logs rather than taking it on trust, and found nothing wrong.
- **The coder followed the rule it was writing.** Plan 1 §6 step 3 applied item 6 to this change: it builds nothing on Linux, so `coder-1` ran only the narrow Linux checks and no `regina on linux -- ./gates.sh`. Regina's Linux gate then passed, which is evidence for the rule on a prose-only change.

## What did not go well

- **`build.md` is stale on which smokes need the `wolf` command.** `build.md` § Linux and NixOS, Building and testing, says "The file-open smokes run the `wolf` command", but `tab_move.rs` also calls `wolf_command_bin()`, from `995959d`, an earlier task of this request. Review 1 found this. So item 4's new sentence in `coder.md` and `test-writer.md` says the cage smokes as a whole need the prebuild, which is safe but imprecise, and the task could not fix `build.md` because the instructions did not open it.
- **When a coder runs the whole Linux gate is still undecided.** Review 1 notes that `coder.md` § Building, testing and linting says to prefer the narrow commands "rather than the whole Linux gate", while § The Linux worker says how to run that gate but not when. A change to `flake.nix` or the Linux branch of `gates.sh`, which no narrow command reaches, has no stated rule.
- **Which paragraphs are regina's protocol was checked twice, outside the repository.** `.claude/skills/regina/README.md`, `agents/` entry, lists the protocol sections, but `architect-1` and `reviewer-1` each walked to the running regina's store source and grepped `res/definitions/*.md` to confirm that no edited paragraph was one. It cost a few turns each and found nothing the README did not say; this is a guess at the cause, since neither transcript says why the README was not enough.

## Recommendations

1. **Rewrite `build.md`'s smoke prebuild sentence to name the property, not the files.** It should say that a smoke calling `wolf_command_bin` needs `cargo build -p wolf-core --bin wolf` first, so the next smoke that runs `wolf` does not make it stale again. Then the sentence in `coder.md` and `test-writer.md` § The Linux worker can cite it as exact. Evidence: review 1's first note; the same prebuild came up in [`cli-open-2-3`](cli-open-2-3.md).
2. **Decide in `coder.md` when the whole Linux gate is run.** Name the changes no narrow command reaches, such as `flake.nix` and the Linux branch of `gates.sh`, and say that those run `regina on linux -- timeout 585 ./gates.sh` before Regina's gate. Evidence: review 1's second note; this task's item 6 settled only the change that builds nothing on Linux.
3. **Say in `.claude/skills/regina/README.md` how to check the protocol list against the running regina, or that it need not be.** Its `agents/` entry pins the copy at regina `7b72b1e`, and two agents of this task each repeated the check against the store source. One sentence saying whether that pin is kept true, and by what, would save both the walk and the doubt.
