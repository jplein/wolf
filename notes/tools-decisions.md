# `tools/` decisions

Last verified at commit `d7482036c4f1aaf81c61cd08c3901bd11c8146d3`.

The rationale for the decisions in [`tools/README.md`](../tools/README.md).

## The Neovim probe

On macOS the probe's binary is always Bazel's, never an exported `WOLF_NVIM_BIN`, because the pinned Neovim there is the one the app bundles.

The client is Lua run by the pinned Neovim, which needs no other runtime: neither dev shell's `python3` has `msgpack`, and the Darwin shell has no `cargo`, `lua` or `luajit`. It speaks msgpack-rpc itself, over the pipes of a `vim.uv.spawn` child, with `vim.mpack`'s unpacker, which keeps a message cut between two reads. `jobstart` with `rpc` cannot carry a UI: measured on the pinned Neovim, an `nvim_ui_attach` over it fails with an empty error and the child exits 1.

Every read is a non-fast request, which Neovim answers only after it has consumed the keys fed before it, so no step sleeps. `--mode` reads `mode(1)` through `nvim_eval` for that reason: `nvim_get_mode` is `api-fast`, which Neovim may answer before the keys. A read prints from its request's handler, which runs where the answer arrives among Neovim's messages, so it keeps its place among the events.

With `--ui`, each step ends with an `nvim_exec_lua` of `nvim__redraw({ flush = true })`, which sends what Neovim drew before it answers. Measured on the pinned Neovim, a request that redraws, such as an `nvim_command` that sets a line, is answered before its `flush`, and without that request the last step's `flush` was lost in 20 runs of 20, the probe having killed Neovim first. With nothing drawn since the last `flush` it sends nothing, so it adds no `flush` of its own.

`--ui` starts Neovim without `--headless`, as core does, so that it reads its configuration only once the UI is attached: measured with `init.lua`, `_G.wolf_setup_layout` is nil before the attach and defined after it. `--wolf` needs `--ui` for that reason. Each request Neovim sends is answered with nil, since `init.lua`'s `wolf_sync_windows` waits on its `wolf_barrier` until core answers.

The probe holds its own copies of `ui_attach`'s options, `spawn`'s arguments and environment and `set_up`'s helpers, which `nvim_probe_test.sh` compares with `nvim.rs`, rather than reading `nvim.rs` as it runs. A change to how core starts Neovim then fails the gate of the change that makes it, and no probe run depends on the form of Rust source.

## The plan diff

`cut` takes each owner's paths from the architect rather than from `flow.yaml`'s write sets, which overlap: `README.md` is in the coder's set and the technical writer's, and `BUILD.bazel` in the test writer's and the coder's. Which owner edits a file is the plan's choice.

`cut` refuses a second block for an owner because `extract` prints the first, which a second cut would leave in force. `extract` prints nothing from a block with no closing line, so that its pipe into `git apply` never applies a truncated diff.

Markdown takes pairs and moves rather than a diff because `proseWrap: never` keeps each paragraph on one line, which a diff prints whole twice for a one-word edit. Over the writer's edits of commit `2a67d8719ad105e6431f26fdaea8f1cd23dbca48`, whose `-U0` diff is 221,448 bytes, three moves carried the split notes in 605 bytes and `pairs` the rest in 144 pairs of 63,173 bytes, which `apply` turned into the commit's files byte for byte under bash 3.2 and BSD awk; the one retargeted link of a 420-byte line took a pair of 182 bytes.

A pair's context is whole words, so that a pair reads as text, and grows only until its old text occurs once, which `apply` requires. Each line of a pair's text carries a `-` or a `+`, as a diff's does, so that a text holding `~~~` or three backticks never closes the block.

The moves come first because a moved passage is often edited after it moves, and a pair written against the moved text needs it in place; `pairs` makes the owner's moves on a copy of the checkout before it compares. `apply` edits copies in a scratch directory and writes only once every move and pair has applied, so a refused block leaves the checkout as it was, and the script sets `LC_ALL=C`, so that each length and match counts bytes and both awks cut a text at the same place.

## The web-view probe

One wrapper serves both platforms, so the command line, the step wrapping and the exit statuses have one copy, and each program only loads a page and runs the bodies it is given. The wrapper makes each step's JSON in the page, with `JSON.stringify`, so both engines print their own engine's text and no bridge converts a value: measured on both, `[1, null, 'a']` prints `[1,null,"a"]`, and `null` and `undefined` print `null`.

The fonts wait sits in the first step's function, since a `font-display: swap` face reads `error` until it loads ([Measuring the cell](crates-wolf-core-src-markdown-decisions-active-range.md#measuring-the-cell)). Without the wait, a first step that read `document.fonts.status` on a page whose text uses a `data:` woff2 face still read `loaded` in 5 runs of 5 on macOS, so no test checks the wait.

The Linux program is an example of wolf-gnome, not a binary, so that `cargo run -p wolf-gnome` ([`build.md`](../build.md#building-and-testing)) still names one binary, and the gate's `--all-targets` build compiles it. Cargo builds it with `--workspace`, which selects every member, as the gate's build does, so Cargo resolves the dependencies of the same members for both.

The gate's output serves the probe's build only in part: measured on the Linux worker, the probe's build right after the gate's compiled one crate, and after an edit to `wolf-core` it compiled `wolf-core`, `wolf-gnome` and `wolf-test-support` again, in 3 s, the two builds giving `wolf_core` different `-C metadata` hashes. Whether `-p wolf-gnome` would share more is unmeasured.

The macOS program sits in wolf-macos and links `WolfKeyMap`, so its world's name, its page logic and its page are the app's own sources, and the package's swift-format and comment globs reach it. It installs only `ACTIVE_RANGE_SCRIPT`, because the app's other preview scripts post to a pane's message handlers. It sets no activation policy: under Seatbelt `setActivationPolicy(.prohibited)` returned `false`, and the view loaded and answered without it.

Each program writes its answers and its error line to files the wrapper names, never to stdout, because under `cage` the program's stdout and stderr also carry GTK's accessibility-bus warning, WebKit's bubblewrap notice and wlroots' lines.

Measured with scratch programs that ran each script as the probe does, on macOS 27.0.1 and WebKitGTK 2.54.1:

- A 480×360 view reads `[innerWidth, innerHeight, devicePixelRatio]` as `[480,360,1]` on both engines, and a 2000×1500 view as `[2000,1500,1]` on Linux, which sizes the view with `set_size_request` and aligns it to `Start`.
- `window.scrollTo(0, 100)` in one call and `window.scrollY` in the next read `100` on both, so a scroll holds between steps.
- On both, a thrown `Error('boom')` and a rejected `Error('nope')` fail with the messages `Error: boom` and `Error: nope`, a rejected `'plain'` with `plain`, and a `BigInt` answer with `TypeError: JSON.stringify cannot serialize BigInt.`: macOS's `WKJavaScriptExceptionMessage` and Linux's `GError` message.
- A `requestAnimationFrame` raced against a 2 s timeout lost on macOS, in a window never shown, and won under `cage`.

On macOS, `nix develop --command tools/webview-probe.sh --markdown README.md --js 'const a = performance.now(); let b = a; while (b === a) { b = performance.now(); } return [a, b]'` printed two whole numbers a millisecond apart, `[1096,1097]`, which differ from run to run.

The probe's page has no root style, so its content starts higher than a pane's page by the top padding the pane's root style gives it: GNOME's `root_style` writes `box-sizing:border-box;padding:` at `EDITOR_PADDING_PX`, and macOS's `PreviewWidthSeam.rootStyle` pads the top by `EditorInset.padding`. So `--root-style 'box-sizing:border-box;padding:20px'` reproduces the place of `PreviewViewFixture`'s page in both engines, and a place that a test of a pane's page asserts is still measured in that pane's page.

With `$p/pager.md` the 120 one-line paragraphs `Paragraph N is one line of the pager document.` and `JS` the script of PN23's premise in `PreviewPagerTests.swift`, which reads the first paragraph's first character's box, `nix develop --command tools/webview-probe.sh --size 960x600 --markdown "$p/pager.md" --js "$JS"` printed `{"cell":24,"inner":600,"scrollHeight":2880,"p1":[1.03125,22.953125]}` on macOS on 2026-12-28.

With `--root-style 'box-sizing:border-box;padding:20px'` it printed `"scrollHeight":2920,"p1":[21.03125,42.953125]`, the fixture's place, and with `--root-style 'padding-top:20px'` `"scrollHeight":2900` and the same `p1`. On the Linux worker, `regina on linux` running the first two probes in WebKitGTK printed `{"cell":24,"inner":600,"p1":[1,23]}` and `{"cell":24,"inner":600,"p1":[21,43]}`.

## The page-cost command

`page-cost.sh` runs `page-cost.js` as the probe's first step and each group of costs as a step of its own, since the probe's step timeout bounds each step, and a slower machine or engine takes longer over the long document than the macOS worker. It runs the `swapAgain` group after the `typed` group, so that a range the page logic left behind its calls would show as a dearer `swap()` ([Live ranges from `view()`](edit-in-place-measurements-typing-causes.md#live-ranges-from-view)).

A cost holds the layout after its calls, which a read of `scrollHeight` forces, since what a block that changes height costs is the layout of the blocks below it. The view's size and the root style are those of the orchestrator's readings, so that a reading compares with them, and the scenario builds its presentations by hand, so that it needs no core. Its test, `page_cost_test.sh`, checks that every cost prints a time, and never a bound.
