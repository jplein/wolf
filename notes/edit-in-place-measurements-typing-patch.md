# Typing in a long document: the patch

Last verified at commit `6fa12c883b64f8af6ffc1261ce765e8dde2333ab`.

A part of [Typing in a long document](edit-in-place-measurements-typing.md), whose commands take these readings: of core's patch, of the page logic that takes it, in each theme, and of the preview's patch rule.

## The patch

These are of the renderer that records each body's parts table, on 2026-12-25 on the workers [The readings](edit-in-place-measurements-typing.md#the-readings) names, where the line `patch from the body before a typed character` times [`patch`](../crates/wolf-core/src/markdown/patch.rs) from the body before a typed character to the body that holds it.

`typing_cost` at `-c opt` on macOS:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.989ms median=13.949ms p90=16.200ms
a backspace that joins two lines to its presentation: n=100 least=10.694ms median=14.099ms p90=18.204ms
a move to the next unit to its presentation: n=100 least=11.447ms median=17.987ms p90=21.109ms
render_body_with_projection of the text: n=20 least=14.743ms median=14.943ms p90=15.151ms, a body of 3289202 bytes
an edit after a pause to its body's publication: n=20 least=70.545ms median=93.250ms p90=95.101ms
that publication to the frame that names the body: n=20 least=2.894ms median=4.687ms p90=4.973ms
patch from the body before a typed character: n=200 least=0.098ms median=0.101ms p90=0.109ms, a string of 2312 bytes over a body of 3289203
presentation::build with a search highlighted: n=200 least=0.011ms median=0.011ms p90=0.013ms, a string of 5949 bytes over a body of 3289202
search_paint with a search highlighted: n=200 least=0.285ms median=0.295ms p90=0.318ms, 5000 matches, a string of 107483 bytes
```

`cargo run --release` on Linux:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=11.571ms median=14.325ms p90=19.996ms
a backspace that joins two lines to its presentation: n=100 least=10.879ms median=14.548ms p90=22.642ms
a move to the next unit to its presentation: n=100 least=11.245ms median=13.798ms p90=15.586ms
render_body_with_projection of the text: n=20 least=18.668ms median=18.743ms p90=18.949ms, a body of 3289202 bytes
an edit after a pause to its body's publication: n=20 least=81.561ms median=84.253ms p90=86.638ms
that publication to the frame that names the body: n=20 least=4.909ms median=6.379ms p90=8.684ms
patch from the body before a typed character: n=200 least=0.709ms median=0.714ms p90=0.722ms, a string of 2312 bytes over a body of 3289203
presentation::build with a search highlighted: n=200 least=0.012ms median=0.013ms p90=0.013ms, a string of 5949 bytes over a body of 3289202
search_paint with a search highlighted: n=200 least=0.330ms median=0.336ms p90=0.340ms, 5000 matches, a string of 107483 bytes
```

## With the patch

These are of the page logic that takes core's patch, on 2026-12-25 on the same workers, where the lines `a new body by a patch` and `a split by a patch` time the `patch` group against `a new body: swap() and present()`.

`tools/page-cost.sh` on macOS:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 396680 px tall
cost                                               best ms median ms
swap() of the whole body                              37.0      38.0
the layout after the swap                            332.0     332.0
a new body: swap() and present()                     370.0     371.0
a new body: the layout after them                      0.0       0.0
a new body by a patch: patch() and present()          11.0      11.0
a split by a patch: patch() and present()             28.0      30.0
present() of the unit after the active one             2.0       3.0
present() of the unit before it                        2.0       3.0
the slot loses a row, near the top                     0.0       1.0
the slot gains a row, near the top                     0.0       1.0
the slot loses a row, in the middle                    0.0       1.0
the slot gains a row, in the middle                    0.0       0.0
a paragraph replaced by a copy, near the top           1.0       2.0
a paragraph replaced by half, near the top             3.0       4.0
a paragraph replaced by a copy, in the middle          1.0       2.0
a paragraph replaced by half, in the middle            2.0       3.0
the turn to the window shown whole                     0.8       0.9
a typed redraw shown whole                             0.2       0.2
the turn back                                          0.4       0.6
a landing with a row                                   2.0       3.0
a layout of the whole body                           287.5     288.0
present() of a typed character                         0.1       0.2
view() after it                                        0.0       0.1
swap() after the typed group                          37.0      38.0
```

On Linux:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 383192 px tall
cost                                               best ms median ms
swap() of the whole body                              98.0     101.0
the layout after the swap                            744.0     751.0
a new body: swap() and present()                     855.0     862.0
a new body: the layout after them                      0.0       0.0
a new body by a patch: patch() and present()          32.0      32.0
a split by a patch: patch() and present()             78.0      79.0
present() of the unit after the active one             6.0       7.0
present() of the unit before it                        8.0       8.0
the slot loses a row, near the top                     2.0       2.0
the slot gains a row, near the top                     2.0       3.0
the slot loses a row, in the middle                    1.0       2.0
the slot gains a row, in the middle                    2.0       2.0
a paragraph replaced by a copy, near the top           4.0       4.0
a paragraph replaced by half, near the top            11.0      11.0
a paragraph replaced by a copy, in the middle          3.0       4.0
a paragraph replaced by half, in the middle            6.0       6.0
the turn to the window shown whole                     2.3       2.3
a typed redraw shown whole                             0.5       0.6
the turn back                                          1.3       1.3
a landing with a row                                   7.0       8.0
a layout of the whole body                           618.0     624.5
present() of a typed character                         0.5       0.5
view() after it                                        0.1       0.1
swap() after the typed group                          96.0     101.0
```

`typing_cost` at `-c opt` on macOS:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.722ms median=14.325ms p90=29.476ms
a backspace that joins two lines to its presentation: n=100 least=10.994ms median=15.020ms p90=21.782ms
a move to the next unit to its presentation: n=100 least=10.822ms median=13.234ms p90=14.475ms
render_body_with_projection of the text: n=20 least=16.259ms median=16.752ms p90=16.952ms, a body of 3289202 bytes
an edit after a pause to its body's publication: n=20 least=59.411ms median=92.281ms p90=96.195ms
that publication to the frame that names the body: n=20 least=3.336ms median=4.428ms p90=5.380ms
patch from the body before a typed character: n=200 least=0.106ms median=0.120ms p90=0.121ms, a string of 2312 bytes over a body of 3289203
presentation::build with a search highlighted: n=200 least=0.011ms median=0.013ms p90=0.013ms, a string of 5949 bytes over a body of 3289202
search_paint with a search highlighted: n=200 least=0.307ms median=0.328ms p90=0.340ms, 5000 matches, a string of 107483 bytes
```

`cargo run --release` on Linux:

```text
the document: 21700 lines, 1199126 bytes
a typed character to its presentation: n=100 least=10.532ms median=14.300ms p90=17.909ms
a backspace that joins two lines to its presentation: n=100 least=10.708ms median=14.717ms p90=21.439ms
a move to the next unit to its presentation: n=100 least=11.420ms median=13.986ms p90=15.914ms
render_body_with_projection of the text: n=20 least=18.366ms median=18.467ms p90=18.567ms, a body of 3289202 bytes
an edit after a pause to its body's publication: n=20 least=71.567ms median=75.726ms p90=80.286ms
that publication to the frame that names the body: n=20 least=5.012ms median=7.811ms p90=10.060ms
patch from the body before a typed character: n=200 least=0.681ms median=0.789ms p90=0.794ms, a string of 2312 bytes over a body of 3289203
presentation::build with a search highlighted: n=200 least=0.012ms median=0.012ms p90=0.013ms, a string of 5949 bytes over a body of 3289202
search_paint with a search highlighted: n=200 least=0.322ms median=0.327ms p90=0.332ms, 5000 matches, a string of 107483 bytes
```

### In each theme

On 2026-12-26, `tools/page-cost.sh --theme NAME` loaded the page in each theme, and its page's line ends with the body's face. In each engine every cost of Modern and Manuscript reads within twice Traditional's, or within a millisecond of it where Traditional's reads 0.

`nix develop --command tools/page-cost.sh --theme traditional` on macOS:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 396680 px tall, in Source Serif 4
cost                                               best ms median ms
swap() of the whole body                              37.0      37.0
the layout after the swap                            323.0     324.0
a new body: swap() and present()                     362.0     364.0
a new body: the layout after them                      0.0       0.0
a new body by a patch: patch() and present()           9.0      10.0
a split by a patch: patch() and present()             26.0      27.0
a new body by the preview patch rule                  22.0      24.0
present() of the unit after the active one             2.0       2.0
present() of the unit before it                        2.0       3.0
the slot loses a row, near the top                     1.0       1.0
the slot gains a row, near the top                     0.0       1.0
the slot loses a row, in the middle                    0.0       1.0
the slot gains a row, in the middle                    0.0       0.0
a paragraph replaced by a copy, near the top           1.0       1.0
a paragraph replaced by half, near the top             3.0       3.0
a paragraph replaced by a copy, in the middle          1.0       1.0
a paragraph replaced by half, in the middle            2.0       2.0
the turn to the window shown whole                     0.8       0.9
a typed redraw shown whole                             0.1       0.2
the turn back                                          0.3       0.5
a landing with a row                                   2.0       2.0
a layout of the whole body                           278.5     280.5
present() of a typed character                         0.1       0.2
view() after it                                        0.0       0.0
swap() after the typed group                          36.0      37.0
```

`nix develop --command tools/page-cost.sh --theme modern` on macOS:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 398696 px tall, in Source Sans 3
cost                                               best ms median ms
swap() of the whole body                              37.0      37.0
the layout after the swap                            364.0     365.0
a new body: swap() and present()                     404.0     405.0
a new body: the layout after them                      0.0       0.0
a new body by a patch: patch() and present()          10.0      10.0
a split by a patch: patch() and present()             26.0      27.0
a new body by the preview patch rule                  23.0      24.0
present() of the unit after the active one             2.0       2.0
present() of the unit before it                        2.0       2.0
the slot loses a row, near the top                     0.0       1.0
the slot gains a row, near the top                     0.0       1.0
the slot loses a row, in the middle                    0.0       0.0
the slot gains a row, in the middle                    1.0       1.0
a paragraph replaced by a copy, near the top           2.0       2.0
a paragraph replaced by half, near the top             3.0       3.0
a paragraph replaced by a copy, in the middle          1.0       2.0
a paragraph replaced by half, in the middle            2.0       2.0
the turn to the window shown whole                     0.8       0.9
a typed redraw shown whole                             0.1       0.1
the turn back                                          0.5       0.5
a landing with a row                                   2.0       2.0
a layout of the whole body                           321.0     321.5
present() of a typed character                         0.1       0.2
view() after it                                        0.1       0.1
swap() after the typed group                          37.0      38.0
```

`nix develop --command tools/page-cost.sh --theme manuscript` on macOS:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 448482 px tall, in iA Writer Mono S
cost                                               best ms median ms
swap() of the whole body                              37.0      38.0
the layout after the swap                            269.0     270.0
a new body: swap() and present()                     307.0     308.0
a new body: the layout after them                      0.0       0.0
a new body by a patch: patch() and present()           9.0       9.0
a split by a patch: patch() and present()             27.0      28.0
a new body by the preview patch rule                  22.0      23.0
present() of the unit after the active one             2.0       2.0
present() of the unit before it                        2.0       2.0
the slot loses a row, near the top                     0.0       1.0
the slot gains a row, near the top                     0.0       1.0
the slot loses a row, in the middle                    0.0       0.0
the slot gains a row, in the middle                    0.0       1.0
a paragraph replaced by a copy, near the top           1.0       2.0
a paragraph replaced by half, near the top             3.0       3.0
a paragraph replaced by a copy, in the middle          1.0       1.0
a paragraph replaced by half, in the middle            2.0       2.0
the turn to the window shown whole                     0.8       0.9
a typed redraw shown whole                             0.2       0.2
the turn back                                          0.4       0.5
a landing with a row                                   2.0       2.0
a layout of the whole body                           224.5     225.0
present() of a typed character                         0.1       0.2
view() after it                                        0.0       0.1
swap() after the typed group                          36.0      38.0
```

On Linux, through `regina on linux -- tools/page-cost.sh --theme traditional`:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 383192 px tall, in Source Serif 4
cost                                               best ms median ms
swap() of the whole body                              88.0      91.0
the layout after the swap                            726.0     735.0
a new body: swap() and present()                     821.0     826.0
a new body: the layout after them                      0.0       0.0
a new body by a patch: patch() and present()          27.0      27.0
a split by a patch: patch() and present()             71.0      72.0
a new body by the preview patch rule                  57.0      59.0
present() of the unit after the active one             6.0       6.0
present() of the unit before it                        8.0       8.0
the slot loses a row, near the top                     2.0       2.0
the slot gains a row, near the top                     2.0       3.0
the slot loses a row, in the middle                    1.0       2.0
the slot gains a row, in the middle                    1.0       2.0
a paragraph replaced by a copy, near the top           3.0       3.0
a paragraph replaced by half, near the top             9.0       9.0
a paragraph replaced by a copy, in the middle          4.0       4.0
a paragraph replaced by half, in the middle            5.0       5.0
the turn to the window shown whole                     2.0       2.1
a typed redraw shown whole                             0.6       0.7
the turn back                                          1.1       1.2
a landing with a row                                   7.0       7.0
a layout of the whole body                           614.0     615.0
present() of a typed character                         0.5       0.5
view() after it                                        0.1       0.1
swap() after the typed group                          92.0      94.0
```

On Linux, through `regina on linux -- tools/page-cost.sh --theme modern`:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 398696 px tall, in Source Sans 3
cost                                               best ms median ms
swap() of the whole body                              88.0      92.0
the layout after the swap                            779.0     781.0
a new body: swap() and present()                     879.0     881.0
a new body: the layout after them                      0.0       0.0
a new body by a patch: patch() and present()          27.0      28.0
a split by a patch: patch() and present()             73.0      74.0
a new body by the preview patch rule                  57.0      62.0
present() of the unit after the active one             6.0       6.0
present() of the unit before it                        6.0       7.0
the slot loses a row, near the top                     2.0       2.0
the slot gains a row, near the top                     2.0       2.0
the slot loses a row, in the middle                    2.0       2.0
the slot gains a row, in the middle                    1.0       2.0
a paragraph replaced by a copy, near the top           3.0       4.0
a paragraph replaced by half, near the top             9.0      11.0
a paragraph replaced by a copy, in the middle          3.0       3.0
a paragraph replaced by half, in the middle            5.0       6.0
the turn to the window shown whole                     2.0       2.2
a typed redraw shown whole                             0.2       0.8
the turn back                                          1.1       1.2
a landing with a row                                   7.0       7.0
a layout of the whole body                           667.5     671.5
present() of a typed character                         0.5       0.5
view() after it                                        0.1       0.1
swap() after the typed group                          94.0      96.0
```

On Linux, through `regina on linux -- tools/page-cost.sh --theme manuscript`:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 448482 px tall, in iA Writer Mono S
cost                                               best ms median ms
swap() of the whole body                              87.0      91.0
the layout after the swap                            572.0     577.0
a new body: swap() and present()                     669.0     676.0
a new body: the layout after them                      0.0       1.0
a new body by a patch: patch() and present()          27.0      27.0
a split by a patch: patch() and present()             72.0      73.0
a new body by the preview patch rule                  56.0      58.0
present() of the unit after the active one             6.0       6.0
present() of the unit before it                        7.0       8.0
the slot loses a row, near the top                     2.0       2.0
the slot gains a row, near the top                     2.0       2.0
the slot loses a row, in the middle                    1.0       2.0
the slot gains a row, in the middle                    2.0       2.0
a paragraph replaced by a copy, near the top           2.0       3.0
a paragraph replaced by half, near the top             8.0       9.0
a paragraph replaced by a copy, in the middle          2.0       3.0
a paragraph replaced by half, in the middle            5.0       6.0
the turn to the window shown whole                     2.2       2.3
a typed redraw shown whole                             0.4       0.6
the turn back                                          1.1       1.3
a landing with a row                                   6.0       7.0
a layout of the whole body                           463.0     463.5
present() of a typed character                         0.5       0.5
view() after it                                        0.1       0.1
swap() after the typed group                          95.0      97.0
```

## The preview's patch rule

On 2026-12-25 on the same workers, `a new body by the preview patch rule` times the `previewRule` group. Its time holds the parse of the whole new body, as a preview's update makes it.

`tools/page-cost.sh` on macOS, of its lines:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 396680 px tall
cost                                               best ms median ms
a new body by a patch: patch() and present()           9.0      10.0
a new body by the preview patch rule                  21.0      22.0
```

On Linux:

```text
the document: 21700 lines, 1199126 bytes
the body: 2666 child nodes, 2666 elements, 3289200 characters of HTML; the page 383192 px tall
cost                                               best ms median ms
a new body by a patch: patch() and present()          27.0      28.0
a new body by the preview patch rule                  58.0      60.0
```
