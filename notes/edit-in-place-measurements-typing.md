# Typing in a long document

Last verified at commit `6fa12c883b64f8af6ffc1261ce765e8dde2333ab`.

It and its parts hold what typing in a long document costs an edit pane that edits in place: the commands that time the page, Neovim and core on the long document, what each read on the macOS and Linux workers, and the orchestrator's readings of the page before any fix. A user reported that changes can take several seconds to display after typing in a novel of 1.2 MB in about 21,700 lines, and a later task designs from these readings.

Each reading names its document. The long document is what `generate` in [`long_document.rs`](../crates/wolf-core/src/markdown/long_document.rs) writes, by default `DEFAULT_LINES` lines: a title, then `##` chapters of paragraphs hard-wrapped at `WRAP` columns, most of them short, each chapter with one list, one block quote and one footnote. The orchestrator's file had the user's file's shape and is in no tree, and [The turn to a window shown whole](edit-in-place-measurements-whole-page.md) generates a book of its own with an `awk` line.

This file holds the commands and the first readings, of a body with no part. [The parts](edit-in-place-measurements-typing-parts.md) holds those of a body in parts, [the patch](edit-in-place-measurements-typing-patch.md) those of core's patch and of each theme, and [the causes](edit-in-place-measurements-typing-causes.md) the live ranges of `view()`, the readings before any fix and the causes they found.

## The commands

From the repository root, for the long document of `DEFAULT_LINES` lines, or with `--lines N` or `-- N` for another count:

```sh
nix develop --command tools/page-cost.sh
nix develop --command bazel run -c opt //crates/wolf-core:typing_cost                   # macOS
nix develop --command cargo run --release --locked -p wolf-core --example typing_cost   # Linux
```

`tools/page-cost.sh` loads the document through `tools/webview-probe.sh --markdown` in the view of its `size` under its `root_style`, a capped page's, those of the orchestrator's readings below, and runs [`page-cost.js`](../tools/page-cost.js) in the page, after `PREVIEW_PATCH_JS` cut from `markdown.rs` as `previewPatch`. Its first step defines the groups of costs and answers the page's shape and its body's face, which `--theme` sets, and each later step runs one group. A group runs once untimed and then `RUNS` times, and a line gives a cost's best and median in milliseconds.

A cost is its calls and the layout after them, which a read of `document.documentElement.scrollHeight` forces, but for the `swap` and `frame` groups, whose layouts have lines of their own. A cost under a few milliseconds is a loop of `LOOP` calls divided, since the page's clock reads whole milliseconds in `WKWebView` and in WebKitGTK. Each cost stands at the first paragraph from the middle on whose neighbours are paragraphs a blank line away, and a cost near the top at the sixth paragraph. The groups, in the order the command runs them:

- `swap`: with nothing active, `swap()` of the page's own body, then the layout after it.
- `frame`: what a front-end's script does when a frame names a new body, `swap()` and then `present()` with the scroll position read before, then the layout after them.
- `patch`: the paragraph near the top edited by a [patch](../specs/edit-in-place-page.md#the-patch) of its part, and that split in two with the lines of every later part moved, each over a fresh swap that names the body's version, then `present()` with the scroll position read before.
- `previewRule`: the paragraph near the top edited and brought in by the preview's patch rule, over a fresh swap and its layout, its new body parsed in the time; the body goes back after it.
- `neighbours`: `present()` of the paragraph after the active one, and of the one before it.
- `slot`: `present()` of the active range with one row fewer, then with the row back, near the top and in the middle.
- `replace`: a paragraph outside the range, the sixth or the second after the active one, replaced by a parse of its own HTML, then by a copy holding the first half of its text.
- `turns`: as `turns.js` presents them, the turn to the window shown whole, a typed redraw in it after a scroll of 500 px, the turn back, and a landing with row 10 on the paragraph 50 below.
- `layout`: the body 8 px narrower and back, a layout of the whole body each time.
- `typed`: `present()` of a typed character, the range unchanged and `act` raised, then `view()`.
- `swapAgain`: with nothing active, the `swap` group's `swap()` after the `typed` group, which a range its calls left would make dearer ([Live ranges from `view()`](edit-in-place-measurements-typing-causes.md#live-ranges-from-view)).

`typing_cost` starts a core on the pinned Neovim at `COLS` by `ROWS` cells, turns its first pane in place with Edit in Place, opens a temp copy of the document, and puts the cursor in insert mode at `COLUMN` of the first line of the first unit from the middle on that has two lines or more and a first line longer than `COLUMN + 10` characters. Its doc comment lists what it times, and each line gives the samples' count, their least, their median and their 90th percentile.

## The readings

On 2026-12-24. The macOS worker is an Apple M4 Pro under macOS 27.0.1, with WebKit 22625.1.29.11.28, and the Linux worker the `AMD RYZEN AI MAX+ 395 w/ Radeon 8060S` its `/proc/cpuinfo` names under Linux 7.3.8, with WebKitGTK 2.54.1 under `cage`'s headless backend. Neovim is v0.12.6 on both.

### The page

`tools/page-cost.sh` on macOS:

```text
the document: 21700 lines, 1199126 bytes
the body: 27451 child nodes, 24367 elements, 3137248 characters of HTML; the page 396680 px tall
cost                                               best ms median ms
swap() of the whole body                              48.0      51.0
the layout after the swap                            324.0     325.0
a new body: swap() and present()                     381.0     387.0
a new body: the layout after them                      0.0       1.0
present() of the unit after the active one           166.0     167.0
present() of the unit before it                      303.0     303.0
the slot loses a row, near the top                   277.0     280.0
the slot gains a row, near the top                     5.0       6.0
the slot loses a row, in the middle                  145.0     146.0
the slot gains a row, in the middle                    5.0       5.0
a paragraph replaced by a copy, near the top           8.0       9.0
a paragraph replaced by half, near the top           285.0     296.0
a paragraph replaced by a copy, in the middle         20.0      20.0
a paragraph replaced by half, in the middle          156.0     157.0
the turn to the window shown whole                     2.8       2.9
a typed redraw shown whole                             1.5       1.6
the turn back                                          1.1       1.1
a landing with a row                                 162.0     163.0
a layout of the whole body                           313.5     314.0
present() of a typed character                         3.9       5.6
view() after it                                        3.5       3.7
```

On Linux:

```text
the document: 21700 lines, 1199126 bytes
the body: 27451 child nodes, 24367 elements, 3137248 characters of HTML; the page 383192 px tall
cost                                               best ms median ms
swap() of the whole body                             105.0     111.0
the layout after the swap                            706.0     710.0
a new body: swap() and present()                     839.0     844.0
a new body: the layout after them                      0.0       1.0
present() of the unit after the active one           367.0     372.0
present() of the unit before it                      662.0     665.0
the slot loses a row, near the top                   577.0     580.0
the slot gains a row, near the top                    15.0      16.0
the slot loses a row, in the middle                  299.0     299.0
the slot gains a row, in the middle                   14.0      14.0
a paragraph replaced by a copy, near the top          18.0      20.0
a paragraph replaced by half, near the top           603.0     603.0
a paragraph replaced by a copy, in the middle         46.0      46.0
a paragraph replaced by half, in the middle          342.0     343.0
the turn to the window shown whole                     8.3       8.3
a typed redraw shown whole                             3.9       3.9
the turn back                                          3.9       4.1
a landing with a row                                 362.0     369.0
a layout of the whole body                           683.5     684.5
present() of a typed character                        10.3      14.1
view() after it                                        6.2       6.4
```

### Neovim and core

`typing_cost` at `-c opt` on macOS:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.459ms median=14.193ms p90=16.607ms
a backspace that joins two lines to its presentation: n=100 least=10.581ms median=14.316ms p90=33.298ms
a move to the next unit to its presentation: n=100 least=11.729ms median=17.799ms p90=22.787ms
render_body_with_projection of the text: n=20 least=13.439ms median=13.819ms p90=14.019ms, a body of 3137250 bytes
an edit after a pause to its body's publication: n=20 least=81.150ms median=92.680ms p90=95.115ms
that publication to the frame that names the body: n=20 least=3.163ms median=4.610ms p90=5.593ms
presentation::build with a search highlighted: n=200 least=0.011ms median=0.011ms p90=0.013ms, a string of 5949 bytes over a body of 3137250
search_paint with a search highlighted: n=200 least=0.295ms median=0.302ms p90=0.326ms, 5000 matches, a string of 107483 bytes
```

`cargo run --release` on Linux:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.722ms median=14.681ms p90=19.483ms
a backspace that joins two lines to its presentation: n=100 least=10.600ms median=14.520ms p90=19.793ms
a move to the next unit to its presentation: n=100 least=12.021ms median=13.987ms p90=15.727ms
render_body_with_projection of the text: n=20 least=15.412ms median=15.521ms p90=15.558ms, a body of 3137250 bytes
an edit after a pause to its body's publication: n=20 least=68.797ms median=77.641ms p90=83.707ms
that publication to the frame that names the body: n=20 least=5.046ms median=6.513ms p90=9.811ms
presentation::build with a search highlighted: n=200 least=0.012ms median=0.012ms p90=0.013ms, a string of 5949 bytes over a body of 3137250
search_paint with a search highlighted: n=200 least=0.322ms median=0.327ms p90=0.331ms, 5000 matches, a string of 107483 bytes
```
