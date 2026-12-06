# wolf-gnome/tests/smoke_headless decisions

Last verified at commit `24af6404466d9cc099af52ccec8d7c89155bc6f5`.

The rationale behind the decisions of [`crates/wolf-gnome/tests/smoke_headless/README.md`](../crates/wolf-gnome/tests/smoke_headless/README.md). Why the app writes the readiness file the smokes wait on is in [the decisions of wolf-gnome's `src/`](crates-wolf-gnome-src-decisions.md#the-readiness-file).

## The headless smoke test

The GTK glue is covered by end-to-end smokes that launch the real binary under `cage`, the headless wlroots compositor, drive it with `wtype` and [`wolf-pointer-inject`](../tools/wolf-pointer-inject/README.md), screenshot the live window with `grim`, read it back with `tesseract`, and resize it by resizing the headless output with `wlr-randr`. They prove the stack actually draws a window a human could see. They are not opt-in: they run in the ordinary `cargo test` suite, which is most of why it is slow. See [`tests/smoke_headless/README.md`](../crates/wolf-gnome/tests/smoke_headless/README.md) for the full list.

A missing precondition fails loud rather than skipping quietly, because absence means the smoke toolchain was not provisioned; the environment they need is [`build.md`](../build.md)'s.

Three further smokes at the end of the same file drive the installed store artifact through the same helper, scrubbing from the child every devShell export that artifact must supply for itself. They are `#[ignore]`d because their precondition is a built package, and they live in that file rather than one of their own because `cage` may be spawned in one place only, and the guard that enforces it reads only that file.

The following details are load-bearing. Every scenario runs under `dbus-run-session`, so each cage has exactly one session bus, private to it and gone when it exits. That is what stops a launch reaching the developer's own bus and handing off to their running `wolf-gnome`, which would make the smoke test the wrong process.

That bus activates nothing: its configuration is generated per cage with no service directory, so no desktop portal can answer on it. A bus built from an installed `session.conf` activates the host's portal through the inherited `XDG_DATA_DIRS`, and that portal supplies the `gtk-xft-dpi` whose absence blanks a preview created on a not-yet-allocated host, so it masks that defect on a NixOS host while every container shows it. The app pins that dpi itself ([`app.rs`](../crates/wolf-gnome/src/README.md#apprs)), and the smokes stay portal-less so the pin stays under test.

With no portal GTK also leaves its font and xft settings unset, which leaves host-dependent glyph residue in a capture. Each cage therefore gets a generated `gtk-4.0/settings.ini` as its only `XDG_CONFIG_DIRS` entry, pinning those keys and never the dpi, which would satisfy the app's pin and hide its removal; `XDG_CONFIG_HOME` points at the smoke home so no user-level file overrides it. `GSETTINGS_BACKEND=memory` keeps the backend the same on every host, off a dconf writer the bus cannot activate.

Every cage also gets a private mode-0700 `XDG_RUNTIME_DIR`, which separates its Wayland socket, WebKit's proxy sockets and its runtime files from every other cage's. It is defence in depth for the hand-off as well: the developer's own runtime directory holds their session `bus`, which GLib falls back to wherever no address is set.

Every smoke holds one of a bounded number of cage slots for its whole body, because load stretches the scenarios' fixed settles; [`build.md`](../build.md#building-and-testing) owns the count. Each scenario runs inside `cage` as a single shell command, since `cage` exports its `WAYLAND_DISPLAY` only to its own child process tree. And every smoke's environment comes from one helper, which is the only thing keeping a smoke run out of the developer's real state and configuration directories.
