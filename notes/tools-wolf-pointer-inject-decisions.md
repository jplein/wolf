# Decisions of `tools/wolf-pointer-inject/`

Last verified at commit `f2abd601c8e84ff2cf30aa79a5d1338d4bb8ad14`.

The rationale for the decisions in [`tools/wolf-pointer-inject/README.md`](../tools/wolf-pointer-inject/README.md).

## A long-lived pointer

Under `cage` with `WLR_BACKENDS=headless` there are no real input devices, and wlroots advertises `WL_SEAT_CAPABILITY_POINTER` on the seat only while some pointer device exists. A tool that creates a virtual pointer, injects, and destroys it flips the capability on and back off before any client can bind `wl_pointer`. One pointer kept for the whole scenario is what makes the seat carry the capability continuously.

## wlrctl and ydotool

`wlrctl` binds this same global, so it looks like the obvious choice. It was measured under cage and does not work: the `WAYLAND_DEBUG` trace shows `wl_seat.capabilities(3)` -> `get_pointer` -> `wl_seat.capabilities(2)` -> `release`, 59 microseconds apart. No `wl_pointer.button` event reached the GTK client, and `wlrctl` exited `0` regardless, the vacuous-success shape this repo keeps documenting. In the devShell it would be a tool that appears to work and silently delivers nothing.

`ydotool` writes to a uinput kernel device, and with `WLR_BACKENDS=headless` cage consumes no kernel input devices at all, so nothing `ydotool` writes is ever read.

## The frame requirement

GTK's Wayland backend buffers `wl_pointer` events and converts them into `GdkEvent`s only on `wl_pointer.frame`. Without it the compositor delivers bytes and GTK delivers nothing: a scenario looks like it injected input and in fact injected none.

## Unbuffered stdout

Redirected to a file or a pipe, stdout is block-buffered, so neither the readiness line nor any ack reaches the reader and every poll hangs.

## Out-of-range motion

`motion_absolute` takes coordinates as a fraction of the extents, so `x >= extent_w` normalises to `>= 1.0` and wlroots positions the pointer off-output. The compositor accepts the request, the tool would ack `ok`, and the client receives nothing. That is the same "exits 0, delivers nothing" shape that makes `wlrctl` unusable, so the tool refuses the point instead.

## One output

`create_virtual_pointer_with_output` pins the coordinate space to the output rather than to the layout, which `create_virtual_pointer` uses implicitly, so the extents are by definition the output's pixel size. Under headless cage the layout is that single output, so the two agree, and `_with_output` makes that a stated fact rather than a coincidence.
