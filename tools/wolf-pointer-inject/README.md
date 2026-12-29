# tools/wolf-pointer-inject

**Linux-only.** A long-lived Wayland [`zwlr_virtual_pointer_v1`](https://gitlab.freedesktop.org/wlroots/wlr-protocols/-/blob/master/unstable/wlr-virtual-pointer-unstable-v1.xml) client that both **holds the seat's pointer capability open** and **injects** absolute motion, button press/release and axis events on command. It exists so the `wolf-gnome` cage smoke tests can drive real pointer input into the real GTK front-end running under a headless compositor.

Built by [`flake.nix`](../../flake.nix) into the Linux devShell as `wolf-pointer-inject`. It is not part of any shipped artifact. The rationale for the decisions below is in [its decisions file](../../notes/tools-wolf-pointer-inject-decisions.md).

## Why it must be long-lived

It creates one virtual pointer at startup and keeps it for the whole scenario, because under `cage` with `WLR_BACKENDS=headless` wlroots advertises the seat's pointer capability only while some pointer device exists ([why](../../notes/tools-wolf-pointer-inject-decisions.md#a-long-lived-pointer)).

A scenario starts it first, waits for its `ready` line, and only then launches the GTK app, so the seat already carries `WL_SEAT_CAPABILITY_POINTER` when GTK does its first `wl_seat` roundtrip and calls `get_pointer` at bind time.

## Why not `wlrctl` or `ydotool`

`wlrctl` must stay out of `flake.nix`: under headless `cage` it delivers no event and exits `0` regardless, and it has no press/release split, so it cannot express a drag. `ydotool` writes to a uinput kernel device, which headless `cage` never reads. [The measurements](../../notes/tools-wolf-pointer-inject-decisions.md#wlrctl-and-ydotool) are in the decisions file.

## Command grammar

One command per line on stdin. Blank lines are ignored and do not advance the sequence counter.

| Line                                                 | Wayland requests emitted, in order                                                         |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `motion <x> <y>` (uints, `0 <= x < W`, `0 <= y < H`) | `motion_absolute(time, x, y, extent_w, extent_h)` -> `frame`                               |
| `press <button>` (uint)                              | `button(time, button, PRESSED)` -> `frame`                                                 |
| `release <button>` (uint)                            | `button(time, button, RELEASED)` -> `frame`                                                |
| `axis <value>` (double)                              | `axis_source(CONTINUOUS)` -> `axis(time, VERTICAL_SCROLL, value)` -> `frame`               |
| `axis <value> <discrete>`                            | `axis_source(WHEEL)` -> `axis_discrete(time, VERTICAL_SCROLL, value, discrete)` -> `frame` |
| `sync`                                               | none — a pure barrier (roundtrip + ack)                                                    |
| `quit`                                               | `destroy` the pointer, flush, disconnect, exit 0                                           |

`axis_discrete` carries **both** the continuous `value` and the `discrete` step count in one request (its arguments are `time, axis, value, discrete`), so no separate `axis` call is needed alongside it. `discrete` must be non-zero; its sign gives the scroll direction. WebKitGTK animates a detent's scroll under `cage`, so a page's scroll report fires at several frames for one `axis <value> <discrete>` line, and a smoke asserts where the page ends, never how many reports came between ([measurement](../../notes/preview-navigation-measurements-scroll.md#a-wheels-scroll)).

Button codes are the `<linux/input-event-codes.h>` values, which `main.c` defines itself: `BTN_LEFT` = `272` (`0x110`), `BTN_RIGHT` = `273` (`0x111`), `BTN_MIDDLE` = `274` (`0x112`).

### The `frame` requirement

Every command above that emits events ends with a `frame`, and must: GTK's Wayland backend converts `wl_pointer` events into `GdkEvent`s only on `wl_pointer.frame`, so without it GTK delivers nothing ([why](../../notes/tools-wolf-pointer-inject-decisions.md#the-frame-requirement)).

## Ack protocol

stdout is set unbuffered (`setbuf(stdout, NULL)`) as the very first statement in `main`, or no line reaches a reader through a file or a pipe ([why](../../notes/tools-wolf-pointer-inject-decisions.md#unbuffered-stdout)). If a scenario hangs on the first poll, check this first.

- `ready extents=<W>x<H> manager_version=<v> outputs=<n>` — printed once, after the virtual pointer has been created and round-tripped. `<W>x<H>` is the resolved motion extent, the authoritative output size for the scenario: read it rather than assume 1280x720.
- `ok <seq>` — command `<seq>` (1-based, counting non-blank lines) has been processed. The ack is printed after a `wl_display_roundtrip`, so it means the compositor has processed the event, not that the bytes left the buffer. `quit`'s ack follows a `wl_display_flush` and `wl_display_disconnect` instead, since a roundtrip there would turn a normal teardown race into a spurious exit `8`.
- `err <seq> <message>` — fatal. The message goes to both stdout and stderr, and the process exits.

## Options

- `-e WxH` — override the motion extents. Default: the single bound output's current mode.
- `-v` — echo each received command to stderr.
- `-h` / `--help` — print the grammar and exit 0. This is also the build-verification entry point: `nix develop --command wolf-pointer-inject --help`.

## Exit codes

| Code | Meaning                                                                         |
| ---- | ------------------------------------------------------------------------------- |
| `0`  | clean exit — `quit`, or EOF on stdin                                            |
| `1`  | bad command-line usage                                                          |
| `2`  | could not connect to the Wayland display (check `WAYLAND_DISPLAY`)              |
| `3`  | the compositor does not advertise `zwlr_virtual_pointer_manager_v1`             |
| `4`  | the compositor does not advertise `wl_seat`                                     |
| `5`  | no `wl_output` was advertised and no `-e WxH` was given                         |
| `6`  | more than one `wl_output` — the coordinate model assumes exactly one            |
| `7`  | the resolved extents are zero in at least one axis (the server divides by them) |
| `8`  | `wl_display_roundtrip` failed                                                   |
| `9`  | unknown or malformed command                                                    |
| `10` | a `motion` coordinate lies outside the resolved extents                         |

Exit `10` is the counterpart of exit `6`: a point at or beyond the extents is an error rather than a clamp, since wlroots would place it off-output and the client would receive nothing while the tool acked `ok` ([why](../../notes/tools-wolf-pointer-inject-decisions.md#out-of-range-motion)). The message names the offending coordinate and the resolved extents.

Exit `3` answers whether `cage` advertises the virtual-pointer manager at all. There are no signal handlers: default `SIGTERM`/`SIGINT` termination is what a scenario's teardown relies on. The process also exits on stdin EOF and on a failed roundtrip, so an orphaned helper reaps itself when the compositor tears the socket down.

## Coordinate model

`motion` takes absolute **output** pixels, `(0, 0)` at the top left. The extents default to the single output's current mode (read from `wl_output.mode` with the `WL_OUTPUT_MODE_CURRENT` flag set) and are reported on the readiness line; `-e WxH` overrides them.

Both coordinates must lie strictly inside those extents — `0 <= x < W` and `0 <= y < H`. A negative or out-of-range coordinate is fatal (exit `9` and exit `10` respectively), never clamped.

When the manager binds at version 2 or newer and exactly one output was bound, the pointer is created with `create_virtual_pointer_with_output(seat, output)` rather than `create_virtual_pointer(seat)`, which pins `motion_absolute`'s coordinate space to that output ([why](../../notes/tools-wolf-pointer-inject-decisions.md#one-output)). More than one output is an error (exit `6`) rather than a guess.

## How it is built

`wolfPointerInject` in [`flake.nix`](../../flake.nix) builds it: `wayland-scanner` generates the client code of the protocol XML that `wlr-protocols` ships, and `$CC -Wall -Wextra` compiles `main.c` against `wayland-client`. Its comments say why the XML is not vendored, why no other XML is scanned and why there is no `-Werror`. Only `linuxShell.packages` forces the derivation, so do not add a top-level reference to it ([why](../../notes/flake.nix.md#darwin-eval-laziness)).

No formatter, C linter or unit test reaches `main.c`. doc-lint checks only its comments, and the cage pointer smokes, which the Linux gate runs, drive it end to end. Its only compile-time check is the derivation's `-Wall -Wextra`, which makes `nix develop` its gate.

## Who uses it

The pointer smokes in [`crates/wolf-gnome/tests/smoke_headless/`](../../crates/wolf-gnome/tests/smoke_headless/), which start it inside `cage` before the app, drive it over a FIFO with a poll-for-ack protocol, and assert on files the captive Neovim writes about its own state. It is listed in `REQUIRED_TOOLS` in that binary's `main.rs`, so a devShell without it fails the suite loudly rather than skipping.
