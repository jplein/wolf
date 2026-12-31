# wolf-gnome/tests/smoke_headless decisions

Last verified at commit `b163dafd735756e06139260d1d0e58c03e2dac02`.

The rationale behind the decisions of [`crates/wolf-gnome/tests/smoke_headless/README.md`](../crates/wolf-gnome/tests/smoke_headless/README.md), under the heading of each of its groups. Why the app writes the readiness file the smokes wait on is in [the decisions of wolf-gnome's `src/`](crates-wolf-gnome-src-decisions.md#the-readiness-file).

## The headless smoke test

The GTK glue is covered by end-to-end smokes that launch the real binary under `cage`, the headless wlroots compositor, drive it with `wtype` and [`wolf-pointer-inject`](../tools/wolf-pointer-inject/README.md), screenshot the live window with `grim`, read it back with `tesseract`, and resize it by resizing the headless output with `wlr-randr`. They prove the stack actually draws a window a human could see. They are not opt-in: they run in the ordinary `cargo test` suite, which is most of why it is slow.

A missing precondition fails loud rather than skipping quietly, because absence means the smoke toolchain was not provisioned; the environment they need is [`build.md`](../build.md)'s.

The `#[ignore]`d smokes of `packaged.rs` drive the installed store artifact through the same helper, scrubbing from the child every devShell export that artifact must supply for itself. They are ignored because their precondition is a built package, and they live in this binary because they launch through `cage_command` and hold a `CAGE_SLOTS` slot like every other smoke.

The following details are load-bearing. Every scenario runs under `dbus-run-session`, so each cage has exactly one session bus, private to it and gone when it exits. That is what stops a launch reaching the developer's own bus and handing off to their running `wolf-gnome`, which would make the smoke test the wrong process.

That bus activates nothing: its configuration is generated per cage with no service directory, so no desktop portal can answer on it. A bus built from an installed `session.conf` activates the host's portal through the inherited `XDG_DATA_DIRS`, and that portal supplies the `gtk-xft-dpi` whose absence blanks a preview created on a not-yet-allocated host, so it masks that defect on a NixOS host while every container shows it. The app pins that dpi itself ([`app.rs`](../crates/wolf-gnome/src/app.rs)), and the smokes stay portal-less so the pin stays under test.

With no portal GTK also leaves its font and xft settings unset, which leaves host-dependent glyph residue in a capture. Each cage therefore gets a generated `gtk-4.0/settings.ini` as its only `XDG_CONFIG_DIRS` entry, pinning those keys and never the dpi, which would satisfy the app's pin and hide its removal; `XDG_CONFIG_HOME` points at the smoke home so no user-level file overrides it. `GSETTINGS_BACKEND=memory` keeps the backend the same on every host, off a dconf writer the bus cannot activate.

Every cage also gets a private mode-0700 `XDG_RUNTIME_DIR`, which separates its Wayland socket, WebKit's proxy sockets and its runtime files from every other cage's. It is defence in depth for the hand-off as well: the developer's own runtime directory holds their session `bus`, which GLib falls back to wherever no address is set.

Every smoke holds one of a bounded number of cage slots for its whole body, `CAGE_SLOTS`' under `cargo test` and the `cage-smokes` test group's under nextest, because load stretches the scenarios' fixed settles; [Running the smokes](../crates/wolf-gnome/tests/smoke_headless/README.md#running-the-smokes) owns the count.

Two runs share no socket or file, but each sizes its bound on the cages for the whole host, so together they oversubscribe it. Each scenario runs inside `cage` as a single shell command, since `cage` exports its `WAYLAND_DISPLAY` only to its own child process tree. And every smoke's environment comes from one helper, which is the only thing keeping a smoke run out of the developer's real state and configuration directories.

Why a smoke that nextest runs outside the group fails rather than skips, and why its group slot is checked against `DEFAULT_SMOKE_JOBS_CAP` and not `smoke_jobs()`, is in the doc of `require_nextest_cage_group` in `crates/wolf-gnome/tests/smoke_headless/main.rs`.

## Launching

Why each cage is isolated is under [The headless smoke test](#the-headless-smoke-test). A cage smoke lives in a module `main.rs` declares because `CAGE_SLOTS` bounds concurrency only within its process, and under nextest the `cage-smokes` group's filter selects this binary alone.

There is no fixed launch budget before `wait_ready`, because launch latency grows with load, and no delivery margin after it, because a key lost past readiness is a missing readiness condition that a margin would hide. `every_launch_waits_for_readiness_before_its_first_input` checks the launch side only, and nothing mechanical keeps a margin out after the call.

Whenever the app reaches a session bus, GTK takes the desktop-portal route for a `gtk::FileDialog`, and `cage` implements no `zxdg_exporter_v2` to export a window handle through, so the request goes to whichever portal that bus offers. Each cage's bus activates no portal, and `GDK_DEBUG=no-portals` keeps GTK's in-process chooser, the one the smokes were measured against, without resting on that: should the isolation regress, it is what stops a modal file dialog opening on the developer's own desktop and hanging the smoke.

The fallback was measured to present under `cage` and to answer its callback, and the export is per-smoke scenario environment, never production behaviour.

A command MRU carrying another command a query matches puts that command first, so Enter would run it instead: for `prv`, Preview in Another Pane would bind the preview into another pane rather than the active one, and for either query a Preview Theme command would set a theme. The smokes that type `prv` or `prvan` are safe only because each run gets a fresh `WOLF_STATE_DIR` and none of them activates one of those commands from the palette first; `palette::tests::palette_rows_for_the_preview_smoke_rank_the_named_command_first` says why and asserts the inversion Preview in Another Pane makes.

`ednap` matches exactly one title in the registry, so it rests on uniqueness rather than on a ranking. `prvan` also matches the Preview Theme: Manuscript and Preview Theme: Traditional titles, and rests on the ranking that test pins, which puts Preview in Another Pane first. Plain Preview binds into the active pane, and from a one-pane window would leave no editor half for a control band to sample, which is why a smoke needing the preview beside its source types `prvan`.

A session server process outlives the app that started it, holding its state directory and a Neovim. That is why `cage_command` removes `WOLF_INIT_LUA`: a development app then cannot start a server, so a developer's export cannot turn every smoke into one that starts servers. A smoke that sets it, or runs the package, starts servers for its folder tabs, so its scenario marks its exit, from an `EXIT` trap or through `sessions.rs`'s `marking_exit`, and the test ends the servers then, before it waits for `cage`.

`registry::socket_path` refuses a session socket path over `OPEN_SOCKET_PATH_MAX`, and `smoke_state_dir` sits under a parent no assertion bounds: under the Linux gate's `TMPDIR` a session socket there measured over the limit. `CageRuntime::fresh` asserts the runtime directory's length against `RUNTIME_DIR_MAX_BYTES`, which bounds a socket inside it, so a smoke of session servers keeps its state directory there.

A `new-` command answers once its window has opened ([§3](../specs/wolf-command.md#3-commands)), not once its Neovim takes keys, and a key typed before the new window has the keyboard reaches the window that had it. A single typed attempt could then pass on the wrong Neovim or be lost, and a fixed sleep is the budget the launch rules keep out.

`wait_nvim_count` cannot stand in for the readback, since it counts only the app's own Neovim children, and a tab on a session server process has none. So the readback names its Neovim, as `sc_type_until`'s `getcwd()` reads back the `--dir` session's directory, and is retried until it lands.

A timer armed in a tab's Neovim before the click that selects another tab races that click: should it fire while its own tab is still selected, its commands drain at once. On regina's Linux worker on 2026-12-24, with a `sleep 3` put between the arming line and the click, the `close_tab` batch smoke on a fixed timer exited 166 in 3 of 3 runs, its tab 1 closed alone, and on the go file passed 3 of 3. On the timer, it had passed 20 of 20 runs beside the gate's whole-suite `cargo nextest run`, so the race needs a delay of seconds, which that load seldom gives.

So the trigger waits on conditions: a readback from tab 2 proves its click selected it, a go file the scenario creates only then releases the trigger, and a marker the trigger writes after both commands proves they queued. A settle still stands before the premise check, because what it waits for is an absence, a third Neovim that a queue drained before its selection would start, which no file can signal.

A one-window app's Quit commits the tree its last window's close would, so a relaunch smoke may end its first run with `quit_app`.

A smoke resizes the window only through the output because `cage` maximizes every parentless toplevel to the output, and injects no pointer event after a resize because every pixel model here holds at the launch size only.

## Fixtures and OCR

The sidebar draws every file in the cwd by name and `:e` echoes it, so a fixture carrying the asserted word satisfies the assertion whether or not the feature did anything: a permanent silent pass, not a flake. Fixture names and asserted terms are therefore deliberately unlike, and a heading lives only in a file's content. The rule has mechanical guards because the fixture and the assertion it can disarm sit in different files.

Each guard's tables are built from the assertion constants rather than retyped, so they cannot drift, and every term is checked lowercase because the OCR output is lowercased before comparison. `restore_fixture_names_cannot_satisfy_their_own_assertions` reaches past names to the fixture bodies an assertion's line, column or rendered text is derived from, and to the crossed pairs behind every exemption, in which neither member may carry the other's term.

The preview-link smoke's source and target live in a subdirectory because the captive Neovim resolves a relative path against its working directory. With both at the project root, a missing base URI resolves the raw href to the same file the correct base does, and the smoke stays green with the feature reverted, so moving either fixture back to the root silently disarms it.

A new scenario parks the cursor off the asserted row because the block cursor turns the glyph beneath it into noise, and keeps the sparse-text segmentation because the default mode reads nothing on the light-on-dark grid. A terminal marker gets a row of its own because a pane resize makes readline redraw and clear the prompt row. An OCR term on an edit-in-place page sits outside the cursor's unit because the slot shows that unit as raw source in the code face.

A `pango-view` render is no measure of an OCR term: it reads the search status's `failed:` intact, where the sidebar's capture reads `faile` on every run.

A colour claim is read from pixels because OCR cannot tell light-on-dark from dark-on-light. A colour smoke's control band is what rules out a coincidence: without it, a colour the whole window paints would satisfy the assertion. Where the colour is the editor's own, as a preview page's background is, ink in the page is what shows the document rendered.

A seeded highlight group that the editor draws in as well as the page, as every treesitter group is, colours both, because the preview's colours are the editor's by design: Neovim's treesitter highlighter draws an editor's level-1 Markdown heading in `@markup.heading.1.markdown`, the group a page's `h1` takes. So a control half over an editor pane that shows the seeded element reads the page's ink, which is why `PICKOVER_OTHER_HEADING` is a level-2 heading.

## Evidence

A doc or message gives a reading off a capture as a bound or an order of magnitude because an exact reading goes stale with every face, theme or chrome change while the claim it supports holds. A face change makes every exact reading a re-measurement, which cost a whole round in [regina-land-source-fonts](retrospectives/regina-land-source-fonts.md). A bound says what the assertion needs, so a render that moves inside it changes no prose. A timing reading goes stale with the host and its load as a pixel reading does with a face, so it is given the same way.

A red-run demonstration is a deliverable, not a formality, because a check can be aimed at the right property and still look somewhere the defect cannot appear. A press-and-release at two different cells enters visual mode by itself, so a drag assertion needs a round trip whose press and release are at the same cell to discriminate drag events at all.

A wrapper that refuses to exec is never named `nvim`, so a child-name scan cannot see an uncapped retry loop, and a centered button spans the same midpoint whatever width it requests, so a center-derived click point is blind to a width regression. Only running the revert exposes any of them.

An edit aimed at one leg can go red at an earlier one, since a scenario exits at its first failed readback and the Rust side stops at its first failing assertion. So a leg table records nothing a run decides, and exact readings stay out of it for the same reason. Its disabling edits and reds live in the plan and the coder's report, and [`falsifier-text`](../tools/lint/README.md#falsifier_text) keeps them out of the source, because there both go stale on the next change.

A doc outside a smoke names the smoke whose assertion it cites because assertion numbers repeat across smokes: a search for a bare `assertion 6` matches every smoke's assertion of that number, so only a citation that carries its smoke's name is found when that assertion is deleted or renumbered. A smoke's doc states its own reason rather than pointing at a heading in another file by its words, because nothing checks such a pointer: `tools/lint/rustdoc_links.sh` runs `cargo doc --workspace`, which skips integration tests, so a heading renamed or deleted leaves the pointer naming nothing.

A process that vanishes because the main loop panicked looks exactly like one that shut down cleanly, so "exited non-zero" gets its own code rather than joining "still alive". Frozen evidence is read before the exit status for the same reason: a later failure also exits non-zero. Likewise "the app died with its Neovim", "not exactly one live child" and "the killed child never left the process table" are each distinct: folding two causes into one code destroys evidence.

The pairs of bands `SHARED_EXIT_BANDS` lists share codes because the 8-bit exit status leaves no code free for either band of a pair, outside every band and the codes the preambles and `quit_app` share. That costs little: a smoke reads its exit against its own band alone, so a shared code is ambiguous only in a message that spells both bands out.

A tab served inside the app asks its Neovim on close, which refuses while any of its buffers is modified, so a smoke clears the flag before it closes one. A focus chord is an intent core's pane model applies on a later wake's sync, while a click's `focus_win` rides the ordered input channel ahead of the keys that follow it, so only a click puts those keys in the pane.

A smoke runs a script in a page through the page-script action because nothing else reaches the app's page with a number the smoke sets: a wheel scrolls by what WebKit makes of a detent, and the active-range log reads a page only when the pane sends it a script. The action reads the script from a file the smoke names, so no JavaScript is quoted inside a GVariant inside a shell string, and its answer line lets the scenario wait on the script rather than on a settle.

## The stylesheet's DOM tests

Screenshot smokes that count pixels of a colour per row test the stylesheet's layout only indirectly: a face or theme change moves their counts with no rule broken. A page reports its own layout, so the DOM tests read the boxes, computed styles and faces the rules constrain, and the smokes keep what only the running app shows. Why the rules are checked from the DOM, and once for both front-ends, is in [the decisions of wolf-core's `src/markdown/`](crates-wolf-core-src-markdown-decisions.md#checking-the-stylesheet-from-the-dom).

One test loads every fixture of the directory, so that no fixture goes untested for want of a test written for it. A fixture holds no image but a `data:` one, and nothing clicks a link in one, since the view belongs to no pane: the active-range fixture `paint.markdown` holds a `data:` image and a link to a fragment, and passes under `cage`.

The link tests' payload starts `wolf-pointer-inject` before GTK, as the pointer smokes start it before the app, so the seat has a pointer when GTK binds it. It parks the pointer at the output's last pixel, off the links, for the first reading. It then maps the first link's centre from the page to the output through the view's point in the window and the window's surface transform, since the view sits below the window's titlebar, some tens of pixels tall (measured under `cage` with WebKitGTK 2.54.1).

They live in this binary because a cage is spawned only through `cage_command`, as `cage_is_only_spawned_through_the_isolating_helper` enforces, and the cages' bound, `CAGE_SLOTS` or nextest's group, covers this binary alone. A web view needs the cage's display, which `cage` exports only to its own child process tree, so each fixture's run starts this binary again inside a cage of its own, on an `#[ignore]`d payload, as wolf-core's re-executed payloads do. The payload returns at once when its page variable is unset, so a run of the ignored tests outside a cage passes it.

The payload runs the script its test writes beside the page, so the active range's DOM tests take the same cage path, for the same reasons, and both measure the page a pane loads.

The active range's tests cap the page's root, because an edit-in-place page's root is capped by default, and only a root with a side margin tells a left edge `slot()` answers in the document's coordinates from one read against the root. `cell.markdown` also runs on a full-width root so that `metrics()` is judged on one as well as on a capped one.

No app, Neovim or input runs, so the scenario waits for no readiness: its `exec` line carries arguments, which `is_launch_line` does not take for a launch. The view comes from the app's own `new_preview_view` and the page from `preview_page`, with the app's scheme, settings, script and content security policy, so the tests measure the page a pane loads rather than a copy of it.

The payload also pins the dpi through the app's `pin_unset_xft_dpi`, without which a view created on a host not yet allocated reports a 0×0 viewport ([Pinning gtk-xft-dpi](crates/wolf-gnome/src/app.rs.md#pinning-gtk-xft-dpi)).

## Pixels and the pointer

A green run establishes band membership, not equality: the band around the derived origin is wider than a cell, so it cannot tell a stale `PANE_ORIGIN_X_EXPECTED` or `PANE_ORIGIN_Y_EXPECTED` from a current one, and only the derivation by hand can.

A probe click reports a Neovim cell, so what it establishes is the text grid's corner, while the crash overlay's corner, the pane area's, is measured its own way and carries its own provenance. The per-pane chrome is the gap between them, and a click derived from the wrong one lands a whole statusbar strip and padding low, outside the button it was aimed at. Re-deriving the geometry after the run does not catch that: the re-derivation moves with the same anchor, so both sides stay self-consistent while the click misses.

A modelled press on a divider lands because GTK's grab area reaches several pixels either side of the one-pixel separator Adwaita draws. The `pointer.rs` divider smokes' model starts from `PANE_ORIGIN_X_EXPECTED`, the text grid's corner, and cannot see each handle's width along a chain of dividers, as the comment above `BISECT_SEED_MARGIN_PX` says, so the positions it derives are seeds only.

A click that lands on the handle changes no window, so without the reset to the low bound before each probe the outcome reads as whichever pane the previous probe focused, and the search converges on the wrong side.

The header bar's controls and the search panel's toggles are clicked at targets built from libadwaita's metrics rather than from a probe, which is safe only because a click that misses changes no state, so the capture that should show the change does not and the smoke fails. A click that misses the preview theme control opens no list, so the keys that would choose from it go to the pane, where they change no theme and the reading of the page fails.

## Neovim readbacks

Resizing a grid changes the window's grid width, which `winwidth()` reports, and leaves its layout width, which `nvim_win_get_width()` reports, untouched, so a readback built on the latter is blind to a divider drag and drifts on its own across a relaunch. `init.lua`'s `do_split` keeps Neovim's default split sides, which is why a split's new window comes first in `winnr` order, while `PaneTree::split` draws it right of or below its origin.

## Diagnosing a smoke

Each cage has its own runtime directory, Wayland socket and session bus. What the cages share on purpose is the shader cache in `XDG_CACHE_HOME`, the fontconfig cache and the X11 display numbers, so a failure seen only when they run together is most likely load stretching a settle.

## Pointer injection

Neovim's mouse API transports only the button code through the typeahead, while the position rides on globals the handler overwrites, so in-gesture commands landing a fraction of a millisecond apart all resolve at the last position. That is why they are paced, and why a flaking drag smoke wants a longer interval rather than a looser assertion.

libwayland's client debug output prints `interface#id.event`, so a grep of it for `@` matches nothing, which reads like no events delivered.

Each write through a fresh descriptor would close the FIFO and hand the helper a spurious end of file, which is why the scenario holds the write end open for its whole run. Its cleanup kills the helper before the app so that shutdown never races an event.
