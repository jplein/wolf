# Retrospective: a use stamp orders the buffer picker, and fixes its flake

Last verified at commit `eaad1b24906f32362a8930025e15d4a598ef52dd`.

The task gave each buffer a counter stamp, `b:wolf_last_use`, taken by `init.lua` on `BufWinEnter` and on a Normal-mode `SafeState`, and made `rank_buffers` order by it. That fixed the person's bug, where two switches within one second left the current buffer off row 0, and the flake of `buffer_picker_lists_switches_and_restores_view`. The three GNOME smokes lost `MRU_GAP`, `BufInfo.lastused` became `last_use` and `PROTOCOL_VERSION` went to 31.

It cost $33.53 in 5 invocations and about 112 minutes of agent time (measured: each `result` record). `architect-1` took $24.98 of it, 74%, in 207 turns and 59 minutes. The rest: `reviewer-1` $4.27 (10 minutes), `coder-1` $2.21 (34 minutes), `technical-writer-1` $1.06 (2 minutes) and `test-writer-1` $1.01 (8 minutes).

There was no round trip. Each of Regina's gates passed on its first run on both workers, and review 1 approved with no notes to fix, so the flow came straight here from the reviewer: no notes pass ran, and so neither `check-implementation-notes`, `check-implementation-notes-last` nor `check-documentation-notes` ran.

## What went well

- **The plan-diff tool carried the work without one departure.** `test-writer-1` and `coder-1` each applied their part with `tools/plan-diff.sh extract … | git apply` and `apply`, and review 1 §1 checked with `git apply -R --check` that the landed code is exactly the plan's two diffs, 614 changed lines. The test writer and the coder cost $3.23 together. Keep the tool and its `tools/README.md` section.
- **The Neovim probe measured a draft without a build.** `tools/nvim-probe.sh --lua` loaded plan 1's draft stamp after `init.lua`, so `moments.sh` measured all fifteen rows of the moments table on both platforms before any code existed (plan 1 M2). Every falsifier then went red as predicted in its assertion (`coder-1`'s reds, review 1 §4).
- **The stamp rode a call that already existed.** `getbufinfo()` already returns `variables`, so `list_buffers` reads the stamp with no new request (plan 1 Decision 2, review 1 §2). This was the instructions' unmeasured lead, and the architect measured it with one probe command.
- **Wiring a real-Neovim test is one line.** `wolf_nvim_test(name = "buffer_use_stamp")` in `crates/wolf-core/BUILD.bazel`, the macro `notes/test-discovery.md` names, and the macOS gate's `bazel test //...` ran its four cases (review 1 §3).
- **The standing rules from earlier reports held.** The coder diff, gzipped and base64-encoded, was 6,700 bytes, so `test-writer-1` ran its tests against it on Linux. `reds.sh` dry-ran with `RUN=true` over the drafted tree, so no edit was `skipped`. Every stress count came from nextest's `Summary` line.

## What did not go well

- **A comment's unmeasured premise kept the flake alive across three requests.** The test's comment and the three scenarios' `MRU_GAP` comments said a gap of over a second keeps two buffers apart. Plan 1 M1 found in Neovim 0.12.6's source that `normal_redraw` restamps `lastused` after every Normal-mode command and event, so the gap did not keep them apart (measured: M1's `grep`, M2's row T1, M3). With the sleep removed, the base code failed 19 of 20 (`coder-1`, F1).
- **The plan's load script called a command the Linux container lacks.** Plan 1's `load.sh` started its load with `setsid`, which is not in the container. Its first run printed 60 passes with no load at all. `coder-1` caught it from a stray `setsid: command not found`, discarded the run (about 270 s) and reran with a `perl` `setsid` and a count of the load's processes (measured: `coder-1`'s report, review 1 note 3).
- **The architect was most of the cost, in model time over a growing context.** Of `architect-1`'s 3,534 s, its tool calls took 367 s, and its context grew from 27,592 tokens to 615,575 by its last turn (measured: the transcript's timestamps and `usage`). About 47 calls read Neovim's C source and probed, about 50 read the repository and about 85 drafted the diffs, three scripts and the 109,316-byte plan. Earlier reports found the same share, as [clamp-and-ghost-3](clamp-and-ghost-3.md) and [doc-model-docs-10](doc-model-docs-10.md) did, and which part drove it is a guess.
- **Two rows of the table that take no stamp have no test.** The instructions asked for "A case that each row of the plan's table that takes no stamp leaves the order as it was". No case covers T3, a request in Command-line mode, or T11, `nvim_buf_call` on a hidden buffer (review 1 §3, note 1). Plan 1's test plan never mapped its cases to rows, and T11 has no code site to guard.
- **One test's timing premise is unmeasured.** U3's first assertion, `crates/wolf-core/tests/buffer_use_stamp.rs:162-169`, needs Neovim to reach the `SafeState` that stamps the buffer moved to before it answers the next `list_buffers`. It passed in every run so far, but its rate under load is unmeasured (review 1 note 2 and §7 checks 1 and 2).
- **The stamp's edges are unmeasured.** Typed input with typeahead pending skips `SafeState`, and a re-source of `init.lua` would restart the counter below the stamps buffers hold (review 1 note 4). Nothing re-sources `init.lua` today.
- **One red came out in an order nobody explained.** Under U1's edit, which gives every stamp the value `1`, the rows read `q.txt` ahead of `p.txt`, though the `bufnr` tie-break should put `p.txt` first (review 1 note 5). `coder-1`'s account, that `Untitled.md` is never stamped, explains where `Untitled.md` falls but not that pair. The assertion the plan names tripped, so the red stands.
- **`specs/init-lua-contract.md` has almost no room left.** It went from 48,193 to 49,671 bytes, 329 under the 50,000 at which `./tools/lint/markdown_size_check.sh` fails a file that grows (measured: `wc -c` at `HEAD`, review 1 §5). The next task that adds a paragraph to it fails the gate.
- **`regina on linux` buried the output again.** `coder-1` reports that the dev shell's `copying path` and `building` lines come before a command's own output, so every log needed a filter. [list-updates-4](list-updates-4.md) recommendation 7 came up again.

### Decisions this task made

Repeated in full from plan 1. No agent added one of its own.

1. **The counter, not a clock.** Nothing measured stands against it, and the stamp reaches `getbufinfo()` as a Number: `nix develop --command tools/nvim-probe.sh --ui 80x24 --wolf --only '' --lua stamp.lua --keys ':e x.md<CR>' --eval 'type(getbufinfo(bufnr("%"))[0].variables.wolf_last_use)'`, with `stamp.lua` the file `moments.sh` writes, printed `0`.
2. **Where the stamp is kept and how it reaches core.** In `b:wolf_last_use`, read from the `variables` map of the `getbufinfo({buflisted=1})` call `list_buffers` already makes, so no request is added. The name lives in `nvim.rs` as `LAST_USE_VAR`.
3. **The moments.** `BufWinEnter`, but in the autocmd window, stamps the buffer it shows (M1's `enter_buffer` and `do_ecmd`); `SafeState` in Normal, Visual or Select mode stamps the current buffer (M1's `normal_redraw`). The mode check keeps T2, T3, T12 and T13 as today. The code lives at `init.lua`'s top level, since it needs no channel and holds from startup.
4. **`BufInfo` carries another field.** `lastused` becomes `last_use`, the stamp, `0` for none, so the answer to `Call::ListBuffers` changes and `PROTOCOL_VERSION` goes from 30 to 31, as its doc comment says.
5. **A buffer with no stamp** ranks after every stamped buffer, and those list by `bufnr` ascending, as today.
6. **The new cases** are a wolf-core file of their own, `crates/wolf-core/tests/buffer_use_stamp.rs`, through `WolfCore::switch_buffer(win, bufnr)`, which both front-ends' picker activation reaches, and which can bind into a window that is not current. The flaky test stays in wolf-ffi.
7. **The overlay scenario's `:e`s** are typed with plain `wtype`, not its `ex` helper, whose `SETTLE` waits for nothing the next `:e` needs. The readback keeps `ex`.
8. **"No MRU churn"** under `wolf_switch_buffer` means the recent files (`file_mru`), which only `InputEvent::Open` and `OpenAt` record (`pump.rs`). The spec says so and adds that the bind takes a use stamp; `wolf_edit_source`'s and `wolf_edit_in_other`'s "No MRU is recorded" become "It records no recent file".
9. **`notes/wolf-core/threading.md`'s `list_buffers` bullet** names use stamps where it names `lastused`, since it lists what the picker reads.

### Cases for the person to decide

Repeated in full from plan 1. The task keeps today's order in each.

1. **A bind into a window that is not current** (T6), as a `wolf_switch_buffer` or a history move into a pane that is not active: the bound buffer ranks second, ahead of the buffer the person was in before, so a bare Return goes to the bound buffer.
2. **That bind in Insert or Command-line mode** (T12, T13): the bound buffer ranks first, ahead of the current one, until Normal mode stamps the current buffer again. A picker opened then preselects the current buffer.
3. **A restore of a tab** (T14): the focused pane's buffer ranks first and the other leaves follow in reverse depth-first order, each `:edit` stamping its leaf. Today those stamps tie and list by `bufnr`.

### The proof

On Linux, from `coder-1`'s report: with the sleep removed the base code failed 19 of 20 (`20/20 stress run iterations: 1 passed, 19 failed`). With the stamp the entry's filterset passed 60 of 60 alone (`Summary [  16.308s] 60/60 stress run iterations: 60 passed`), 60 of 60 beside the whole-suite loop at 180 to 196 s into its run and 60 of 60 at 90 to 107 s. The load average beside the loop was about 3 to 4, so those runs met a light part of the suite. The fix does not rest on timing.

## Recommendations

1. **Commit a flake-measuring harness under `tools/`.** [raw-cmdline-15](raw-cmdline-15.md) recommendation 1 came up a third time, after [raw-cmdline-16](raw-cmdline-16.md) recommendation 6 and [flakes-and-followups-6](flakes-and-followups-6.md) recommendation 2. Here plan 1 wrote `load.sh` from nothing, and its `setsid` cost `coder-1` a discarded run of about 270 s. A committed script that runs a nextest filterset beside a whole-suite loop, checks that its load started and reads the `Summary` line would have spared the script and the run (review 1 note 3).
2. **Split `specs/init-lua-contract.md` before a task opens it again.** At 49,671 bytes it has 329 left, so the next paragraph fails `markdown_size_check.sh`. Move a group of its sections, such as the buffer sections with `## The use stamp`, into a spec of its own, and retarget the links into them. This task's instructions and plan each had to budget the file's bytes; a split saves the next task that work and a likely failed gate.
3. **Have the smokes' buffer readback call `rank_buffers` instead of copying its sort.** `read_buffer_mru_order` in `crates/wolf-gnome/tests/smoke_headless/editor.rs:1103` sorts with its own copy of `rank_buffers`' rule, which `test-writer-1` had to rewrite in step with the field. Plan 1 had to argue that the copy is "the test's, not a site", so R1 and R2's edits to the real sort cannot redden G1 or G2. Calling `wolf_core::rank_buffers` on `BufInfo` rows would leave one copy, though what that saves a later change is a guess.
4. **Add the Command-line row's test once the person decides case 2.** Review 1 note 1: give `crates/wolf-core/tests/buffer_use_stamp.rs` a case for a request handled in Command-line mode (T3, T13) that pins whichever order the person chooses. Until then, a mode pattern that gained `c` would pass every test (review 1 §3).
5. **Measure U3's timing premise under load.** Run review 1 §7 checks 1 and 2: `cargo nextest run --locked --no-fail-fast -p wolf-core --test buffer_use_stamp --stress-count 60 --success-output final` on Linux alone and beside a load, and `--runs_per_test=20` of `//crates/wolf-core:buffer_use_stamp` on macOS. If it fails, have the case wait on a stamp it reads back instead of on `active_win`, and give `notes/known-flakes.md` an entry until it does.
6. **Send `regina on linux`'s dev-shell progress to stderr.** [list-updates-4](list-updates-4.md) recommendation 7 came up again in `coder-1`'s report, where every Linux log needed a filter for `copying path` and `building` lines.
