# In-place-rest task 4: a web-view probe for WKWebView and WebKitGTK

Last verified at commit `5ae8119f491a4c6bcc33da25b98c10169c56d2be`.

The task added `tools/webview-probe.sh`, a `swift_binary` `//crates/wolf-macos:webview_probe`, a wolf-gnome example `webview_probe`, the bridge function `wolf_ffi_markdown_page` and `tools/lint/webview_probe_test.sh` in both gates. It also used the probe to answer the highlight-API question in `notes/edit-in-place-plan.md`.

It carries [edit-in-place-10](edit-in-place-10.md) recommendation 3, [unit-window-9](unit-window-9.md) recommendation 3 and [unit-window-6](unit-window-6.md) recommendation 2, and met all three; the CoreText half of the last became an `fc-query` recipe, for the reason plan 1 §1 gives.

There was one round trip: `technical-writer-1` rejected a code comment, which cost plan 2, `coder-2`, a second implementation gate and `technical-writer-2`. Both gates passed on both workers at every run. Review 1 approved with nothing to fix, so no notes pass ran, and none of `check-implementation-notes`, `check-implementation-notes-last` or `check-documentation-notes` ran. The task took 86 minutes of wall time, from 13:21 to 14:47 (measured: file times).

| Invocation           | Cost   | Turns | Minutes |
| -------------------- | ------ | ----- | ------- |
| `architect-1`        | $11.30 | 107   | 28.2    |
| `test-writer-1`      | $1.31  | 32    | 2.6     |
| `coder-1`            | $3.84  | 74    | 23.0    |
| `technical-writer-1` | $2.29  | 45    | 3.9     |
| `architect-2`        | $1.75  | 27    | 5.6     |
| `coder-2`            | $0.39  | 12    | 2.1     |
| `technical-writer-2` | $0.43  | 11    | 1.2     |
| `reviewer-1`         | $3.30  | 42    | 6.0     |
| Total                | $24.61 | 350   | 72.6    |

Measured: each transcript's `result` record.

## What went well

- **The smokes held the whole Linux setup the probe needed.** `SMOKE_BUS_CONFIG_TEMPLATE` and `cage_command` in `crates/wolf-gnome/tests/smoke_headless/main.rs` gave the private bus, the `cage` backend and every environment variable, with the reason for each. Plan 1 §4.1 step 7 cites them rather than working them out, and the probe ran green under `cage` on its first Linux run in `coder-1` (measured: `coder-1`'s report).
- **One constructor for preview views made the probe the app's view.** The example takes its view from `wolf_gnome::pane_view::new_preview_view`, so it carries `ACTIVE_RANGE_SCRIPT` and page script off with no copy. Falsifiers WP4b and WP7b therefore edit the app's own `preview.rs` and `preview_ui.rs`, and both went red (measured: `coder-1`'s Linux command logs).
- **The Neovim probe's test was a template that fit.** `test-writer-1` modelled `webview_probe_test.sh` on `nvim_probe_test.sh`, helpers and wiring included, in 2.6 minutes and $1.31. `notes/test-discovery.md` already said a test whose probe runs Bazel gets a `run` line in each gate and no `sh_test`, and review 1 §3 found the wiring right from that sentence.
- **The plan's per-owner diffs applied cleanly a fourth time in this request.** `coder-1` and `coder-2` each began with `tools/plan-diff.sh extract … | git apply`, exit 0, and review 1 §1 found the diffs landed as given.

## What did not go well

- **An unmeasured premise of plan 1 became a code comment, and its own measurement did not reach it.** Plan 1 §4.1 step 6 gave `--workspace` the reason "that build's output serves it", marked it unmeasured, and sent the measurement to `coder-1`. `coder-1` wrote `# --workspace resolves features as the gate's --all-targets build does, so its output serves.` at transcript line 125, measured the claim false at line 353, and reported it false at line 492 without editing the comment (measured: `coder-1`'s transcript).

  `technical-writer-1` found it and rejected, since a code comment is not its file. The round trip cost `architect-2`, `coder-2` and `technical-writer-2`, $2.57 and 8.9 agent minutes, plus a second implementation gate of about five minutes (measured: `result` records; file times 14:34 to 14:39). This is the pattern of [in-place-rest-3](in-place-rest-3.md), where the notes came from plan 1's drafted prose, come up again in a costlier form: there it cost a notes pass, here a rejection.

- **A one-line comment fix went through the architect.** Plan 2 is two comment edits and a sweep, but the flow sends a technical writer's rejection to the architect, which spent $1.75 and 27 turns on it, reading `.claude/skills/regina/flow.yaml` to learn what becomes of the writer's uncommitted files (measured: `architect-2`'s transcript). Whether a shorter route would be safe is a question for Regina's flow, and the saving is a guess.
- **The architect still had to write WebKit probes from scratch, on both platforms.** `architect-1` measured M1 to M12 with six calls that built scratch Swift programs through `xcrun swiftc` and three Linux runs of a C program against `webkitgtk-6.0`, each carried to the Linux worker as a base64 argument (measured: `architect-1`'s transcript and its command requests). It was 46% of the task's cost, against 56% to 66% in the three tasks before it; the probe did not exist yet, so most of this was needed once.
- **The architect's definition does not let it use the new probe on Linux.** Its definition sends a WebKit premise to a scratch Swift program, and forbids on Linux any `cargo` command that compiles and any write under `target/`, which the probe's Linux build does (measured: `architect-1`'s system prompt). Plan 1 §9 and review 1's second note both name this. The request's later tasks, scrolling, search highlight and clicks, are the probe's reason to exist.
- **The falsifiers needed a hand-written runner again.** `coder-1` wrote a macOS edit, run, restore and checksum loop, and a Linux `env OLD0=… NEW0=… PERL=…` wrapper run through `regina on linux` seven times, and its report says the procedure "had to be written from scratch". This is [in-place-rest-3](in-place-rest-3.md) recommendation 5 come up again.
- **The bus configuration now lives in two places.** `tools/webview-probe.sh` writes, byte for byte, the configuration `SMOKE_BUS_CONFIG_TEMPLATE` holds, and repeats `cage_command`'s environment in shell (review 1 §1). `cage_guards.rs` guards the smokes' copy, and nothing ties the probe's to it; it cost nothing here, and its future cost is a guess.
- **The Linux step's place in the gate is unmeasured.** Review 1's first note: `webview-probe-test` runs after `writeback`'s `sync` and before `test`, so its own Cargo build's output lands after the flush that `notes/gates.sh.md`, "Linux gates", says protects `test`. The gate passed; whether it costs `test` anything needs a measurement.

## Recommendations

1. **Point the architect at the probe, and let it run the probe on Linux.** In `.claude/skills/regina/agents/architect.md`, name `tools/webview-probe.sh` where it sends a WebKit premise to a scratch Swift program, and allow on Linux the probe's own `cargo build --locked --workspace --example webview_probe`. Review 1's second note and plan 1 §9 ask for it; it would have saved most of `architect-1`'s scratch Swift programs and its three base64 runs, and serves each later task of this request.
2. **Keep an unmeasured premise out of the comment until it is measured.** In `.claude/skills/regina/agents/coder.md`, ask the coder, after a measurement the plan assigned it, to grep its own new comments for the premise it tested. In the architect's definition, ask a plan to give an unmeasured reason as conditional and say where it goes once measured. Either would have saved plan 2's round trip, $2.57 and one gate run.
3. **Build the shared falsifier driver.** [in-place-rest-3](in-place-rest-3.md) recommendation 5, with [split-frames-16](split-frames-16.md) recommendation 4 and [in-place-rest-1](in-place-rest-1.md) recommendation 2, came up again; this task wrote a fourth runner, the first for edits inside the Linux snapshot.
4. **Let `regina on linux` ship a scratch directory.** [in-place-rest-3](in-place-rest-3.md) recommendation 6 came up again: `architect-1`'s C probe reached Linux only as base64 arguments.
5. **Give the bus configuration one source.** Have `tools/webview-probe.sh` and `smoke_bus_config` in `crates/wolf-gnome/tests/smoke_headless/main.rs` read one file, or have a `cage_guards.rs` check compare the two. It would keep a change to the smokes' bus from leaving the probe on the old one.
6. **Measure where `webview-probe-test` belongs on Linux.** Review 1's first note: time `test` with the step before and after `writeback`, and move it if the flush matters. What it saves is a guess.
