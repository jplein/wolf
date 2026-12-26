# tools

Build-time developer tooling, part of no shipped artifact. The rationale for the decisions below is in [the decisions of `tools/`](../notes/tools-decisions.md).

- [`doc-lint/`](doc-lint/README.md) — the comment-limit, doc-reference, `notes/` mirror and Markdown link checker; a standalone Rust workspace run by both platforms' gates.
- [`lint/`](lint/README.md) — the Bazel lint and format targets for the macOS host, and the checks `gates.sh` runs on both platforms.
- [`wolf-pointer-inject/`](wolf-pointer-inject/README.md) — a long-lived Wayland `zwlr_virtual_pointer_v1` client that holds the seat's pointer capability open and injects motion / button / axis events; Linux-only, built by `flake.nix` into the devShell, used by the `wolf-gnome` cage pointer smokes.

Of the scripts here only `refresh-xcode.sh` has a Bazel target, [`//:refresh_xcode`](../build.md#after-an-xcode-update), and no gate runs the smokes among them.

`wolf-macos-app-smoke.sh` runs [the app-launch smoke](../build.md#the-app-launch-smoke) on macOS through its stdlib-only Python harness, whose module docstring holds the scenario and each check. `wolf-package-smoke.sh` runs [the packaged artifact's tests](../build.md#the-nix-package) on any Linux host. `page-cost.sh` times an edit-in-place page on wolf-core's long document or a file, as its usage and [the readings](../notes/edit-in-place-measurements-typing.md) say.

## The Neovim probe

`nvim-probe.sh [OPTION...] STEP...` asks the pinned Neovim a question on either platform, in the dev shell, as [`build.md`](../build.md#running-the-pinned-neovim) shows. It runs the steps in order against one embedded Neovim, `nvim --embed --headless --clean` unless an option below says otherwise, started in a scratch directory under `TMPDIR` that holds Neovim's state, temporary files and socket, and that it removes:

- `--lua FILE` runs the file and prints its return value, unless that is nil. A relative `FILE` resolves against the caller's directory.
- `--ex CMD` runs an Ex command.
- `--keys KEYS` feeds keys in `<>` notation through `nvim_input`, as core does.
- `--eval EXPR` prints a Vimscript expression's value.
- `--mode` prints `mode(1)`.
- `--lines` prints the current buffer's lines.
- `--resize GRID COLSxROWS` resizes a window's grid through `nvim_ui_try_resize_grid`, as a front-end does. A window's grid is the first argument of its `win_pos`.

Each read prints one line of JSON. It exits 0 when every step ran; 1 when Neovim answers a request with an error, exits before it answers, or does not answer within `STEP_TIMEOUT_MS`, or `nvim_input` takes fewer bytes than given; and 2 on a usage or setup error, such as a run outside the dev shell, no executable Neovim, a Bazel failure or an option that needs `--ui` without it.

The options apply to the whole run, wherever they stand. Each but `--ui` needs `--ui`, as `--resize` does:

- `--ui COLSxROWS` attaches a UI of that size with the options `ui_attach` in [`nvim.rs`](../crates/wolf-core/src/nvim.rs) passes, and starts Neovim without `--headless`, so that it starts only once the UI is attached, as core's does.
- `--wolf` starts Neovim with [Wolf's runtime](../runtime/nvim/README.md), the arguments `spawn` in `nvim.rs` passes and the environment it always sets, each directory in the scratch one, then runs the `wolf_setup_*` helpers core's `set_up` runs, in its order. `wolf_setup_commands` takes an empty list, so no Wolf command is defined. On macOS it builds the vendored treesitter trees, which Linux's dev shell exports.
- `--only NAMES` prints only the redraw events, notifications and requests its comma-separated list names, so that `--only grid_line,flush` hides `wolf_refit` too, and `--hide NAMES` none of those its list names, even ones `--only` names. `--only ''` prints the reads alone.
- `--hl` prints each `grid_line` row as runs of cells that share a highlight id, each `[text, id]`.

With `--ui` the probe also prints, in arrival order among the reads, each redraw event, notification and request Neovim sends: its name, then its arguments as JSON, one line per call of a redraw event. A `grid_line` prints as `grid_line GRID ROW COL "TEXT"`, the cells it carries from its column on, a `flush` as `flush`, and a buffer, window or tabpage handle as its number. It answers each of Neovim's requests, such as `init.lua`'s `wolf_barrier`, with nil.

After the attach and its setup, and after each step, it has Neovim flush what it drew and waits for the answer, so a step's events print before the next step runs and a read prints after the events of the steps before it ([why](../notes/tools-decisions.md#the-neovim-probe)).

It takes Linux's `WOLF_NVIM_BIN`, and on macOS always builds `//bazel/nvim:nvim_tree`, never reading an exported `WOLF_NVIM_BIN`. It writes nothing in the checkout. Its client, `nvim-probe.lua`, is Lua that the pinned Neovim runs as `nvim --clean -l`, and every read, `--mode` included, is a request Neovim answers only after the keys fed before it, so no step sleeps ([why](../notes/tools-decisions.md#the-neovim-probe)).

[`lint/nvim_probe_test.sh`](lint/nvim_probe_test.sh) tests it in both platforms' gates, and fails when `ui_attach` in `nvim.rs` passes an option the probe's attach lacks or sets one to another value, when the probe's `--wolf` arguments differ from `spawn`'s, when `spawn` sets a variable the probe leaves unset, or when the probe's helpers or their order differ from `set_up`'s. A difference outside these, such as an option only the probe passes or a variable's value, does not fail it.

What a probe cannot show:

- Without `--ui` no UI is attached, so a behavior that rests on core's `ext_messages` UI can differ.
- A key that waits for another, such as a lone `g`, leaves the next read unanswered until the step timeout, and with `--ui` the flush after its own step.
- A fed command that itself takes events, such as `:sleep`, lets a read be answered before the keys after it.
- What Neovim sends after the flush that ends a step, as from a timer, prints among a later step's events, or not at all after the last step.

## The web-view probe

`webview-probe.sh [--size WIDTHxHEIGHT] [--root-style STYLE] (--html FILE | --markdown FILE) STEP...`, with each `STEP` a `--js BODY` or a `--js-file FILE`, loads a page into the platform's web view in the dev shell, runs each step in it and prints each step's answer, as [`build.md`](../build.md#running-a-script-in-a-web-view) shows. Options and steps stand in any order, and a relative `FILE` resolves against the caller's directory.

- `--html FILE` loads the file as it is.
- `--markdown FILE` loads core's page of an edit pane for the file's text, ended with a newline when it lacks one: `preview_page` around `render_body`, under `--root-style`'s style. Every code block is plain, since core highlights a block through Neovim, which the probe does not start.
- `--size` is the view's size in CSS pixels, `800x600` unless given.

The steps run in order on one loaded page. Each is the body of an async function, and prints one line: the JSON `JSON.stringify` writes for its awaited value, or `null` when it writes none, as for `undefined`. The probe waits for the page's load, then for `document.fonts.ready` inside the first step's function, before that step's body; a face nothing on the page uses yet stays `unloaded` after it ([Measuring the cell](../notes/crates-wolf-core-src-markdown-decisions-active-range.md#measuring-the-cell)).

The steps run as the front-end runs its own, with page script off ([Preview trust §2](../specs/preview-trust.md#2-page-script-is-off)). On macOS, `//crates/wolf-macos:webview_probe` runs them through `callAsyncJavaScript` in `PreviewSeam.contentWorldName`'s world, with `ACTIVE_RANGE_SCRIPT` its only user script, in a window never shown.

On Linux, the `webview_probe` example of wolf-gnome runs them through `call_async_javascript_function` in the default world of a view from `new_preview_view`, with every script that installs, under `cage`'s headless backend with a private session bus, as the smokes run. Neither needs a display.

It exits 0 when every step answered. It exits 1, with a `webview-probe.sh:` line, when the page does not load, a step throws, rejects or answers what `JSON.stringify` cannot serialize, or the load or a step outruns the step timeout, `stepTimeout` in `main.swift` and `STEP_TIMEOUT` in the example, and the steps after it do not run.

It exits 2 on a usage or setup error: a run outside the dev shell, a bad option, a failed build, no `cage` or `dbus-run-session` on Linux, or a program that exits another way, whose log's tail it prints. The answers printed before a failure stay on stdout, which carries nothing else ([why](../notes/tools-decisions.md#the-web-view-probe)).

It builds its program with the build the platform's gate uses, Bazel on macOS and `cargo build --locked --workspace --example webview_probe` on Linux. It writes nothing in the checkout but Cargo's output under `target/`, and everything else in a scratch directory under `TMPDIR` that it removes.

What it cannot show:

- The page has no base URI, so a relative image or link loads nothing.
- On macOS no animation frame runs in a window never shown, so a step that awaits `requestAnimationFrame` times out. Under `cage` frames run.
- No input event reaches the page.
- In `WKWebView`, `performance.now()` answers whole milliseconds, so two readings less than a millisecond apart are equal and a step times nothing finer ([measured](../notes/tools-decisions.md#the-web-view-probe)).

[`lint/webview_probe_test.sh`](lint/webview_probe_test.sh) tests it in both platforms' gates.

## The plan diff

`plan-diff.sh` carries the edits a regina plan hands an owner: a diff, as [the architect's definition](../.claude/skills/regina/agents/architect.md#before-you-plan) and the owners' say, and for Markdown, whose diff prints a changed paragraph's one line twice, text pairs and moved passages. The form of each block is this script's alone.

- `extract PLAN AGENT` prints the diff in `PLAN`'s first block for `AGENT`, for `git apply`. It prints nothing and exits 1 when `PLAN` holds no closed block for `AGENT`.
- `cut TREE PLAN AGENT PATH...`, run from the checkout, cuts `AGENT`'s diff from `TREE` by the `PATH`s, checks it with `git apply --check` against the checkout, prints its diffstat and appends its block to `PLAN`, after a `## Diffs` heading it adds when `PLAN` has none. It appends nothing and exits 1 when a `PATH` has no change in `TREE`, the diff does not apply, or `PLAN` already holds a block for `AGENT`.
- `pairs TREE PLAN AGENT PATH...`, run from the checkout, appends `AGENT`'s pairs block as `cut` appends a diff, its pairs turning each `PATH` of the checkout, after `AGENT`'s moves, into `TREE`'s. A pair holds the changed text and only as many whole words around it as make its old text occur once where it applies. It appends nothing and exits 1 when a `PATH` has no change in `TREE`, is new or deleted there or is empty in the checkout, when `PLAN` already holds a pairs block for `AGENT`, or unless the block gives `TREE`'s copy of each `PATH`, and of each file the moves touch, byte for byte.
- `apply PLAN AGENT`, run from the checkout, makes `AGENT`'s moves, then its pairs, and writes every file they touch or none. It writes nothing and exits 1, with a `FAIL:` line naming the file and the move or pair, when a heading or line a move names occurs nowhere or more than once, a `to` heading comes before its `from`, a move with no `after` line names a file that exists, a pair's old text occurs nowhere or more than once, or a file they name is missing, and when `PLAN` holds neither block for `AGENT`.
- `replace FILE OLD NEW`, with which the architect drafts each edit in `TREE`, replaces the text the file `OLD` holds with the text the file `NEW` holds, in `FILE`. Each text drops its trailing newlines first, so that one a heredoc wrote matches mid-line, and `FILE` is written in place, so that it keeps its mode. It changes nothing and exits 1 unless `FILE` holds `OLD`'s text exactly once, an overlapping match counted.

A `~~~pairs AGENT` block holds, for each pair, a line `@@ PATH`, then each line of its old text after a `-` and each line of its new text after a `+`, a text being its lines joined by newlines, so that no line of a text, a fence included, can close the block. A `~~~moves AGENT` block, written by hand, holds for each move the lines `move SOURCE`, `from HEADING`, an optional `to HEADING`, `into DEST` and an optional `after LINE`. The passage from the `from` heading up to the `to` heading, or to the end of `SOURCE`, goes after `DEST`'s `after` line, or makes `DEST` when there is none.

An owner runs `apply` before `git apply`, and its diff names no file its moves or pairs touch, since `cut` checks a diff against the checkout alone. To draft a move, write its block and run `apply` from `TREE`, which makes it there before the edits that `pairs` then carries ([why](../notes/tools-decisions.md#the-plan-diff)).

`TREE` is a copy of the checkout made a git repository of its own, with everything staged before any draft goes in. `cut` diffs `TREE` against that index, so an edit to the checkout since the copy can fail the check, and it writes the index, so `TREE` lies outside the checkout. The plan names each owner's `PATH`s ([why](../notes/tools-decisions.md#the-plan-diff)).

Every mode exits 2, with an `ERROR:` line, on a usage error; each but `replace` too on a `PLAN` that does not exist, `cut` on a `TREE` inside the checkout, `pairs` on a `TREE` that is no directory, `pairs` and `apply` on a malformed block, and `replace` on a `FILE`, `OLD` or `NEW` that does not exist or an `OLD` with no text. The script runs under macOS `/bin/bash` 3.2 and BSD awk as well as the dev shell's tools, and [`lint/plan_diff_test.sh`](lint/plan_diff_test.sh) tests it in both platforms' gates, under bash 3.2 and BSD awk on macOS.

## The sentence check

`lost-sentences.sh BASE [PATH...]`, run in the dev shell, lists each sentence that a Markdown file changed since the commit `BASE` held there and that no Markdown file holds after the change, as `lost`, and each that more files hold than before, as `doubled`, then the counts. It runs [doc-lint's `lost-sentences`](doc-lint/README.md#command-line), which says what a sentence is, over `BASE`'s Markdown and the checkout's, tracked or untracked, which it copies under `TMPDIR` and removes after. A `PATH`, relative to the checkout's root, limits the changed files listed, never the files searched.

It runs doc-lint as the platform's gate builds it, with Bazel on macOS and Cargo on Linux, or the binary `WOLF_DOC_LINT` names. It exits as doc-lint does, 0 when nothing is lost or doubled, 1 when something is and 2 on an error, and 2 when doc-lint does not build or `BASE` names no commit. [`lint/lost_sentences_test.sh`](lint/lost_sentences_test.sh) tests it in both platforms' gates.
