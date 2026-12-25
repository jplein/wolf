# `crates/wolf-gnome/tests/paint_golden.rs`

Last verified at commit `32c017d46b739ad0714d1f53e971ed5797c8a7da`.

## Measured cell height

`pangocairo::functions::context_get_resolution` returns -1.0 on a context created over an `ImageSurface`, which is measured rather than inferred, so `for_font`'s 96 dpi arm is the live path on every headless run and not a defensive guard. Every other cell-metric assertion in the file is relative (taller than, equal to, centred within) and would hold at any dpi applied consistently, so this test is the only one that pins it.

`SMOKE_PROBE_CELL_H` is measured for the pinned DejaVu Sans Mono at 28 pt and 118%, and it is also that face's `ascent + descent` at that size. A change means one of two things with different fixes: the dpi fallback stopped firing (a context that reports a real resolution, or a changed fallback condition), or the pinned font moved (a different `FONTCONFIG_FILE`, or a nixpkgs bump of `dejavu_fonts`). Re-measure before touching the literal.

## Separate face fixture

The face cases get a third fixture and render helper. The decoration cases are calibrated against a band below the baseline of a row of `x`, while the face cases use whole-cell ink counts and a left edge, a different glyph and a different band. Keeping the fixtures apart also keeps the falsifiers' evidence apart: a decoration leaking forward would reach face cells appended to the decoration fixture, so one red run would indict two independent pieces of painter state.

The pixel reader, the band helpers, `ink_count` and the colours are shared. `ink_count` measures against `DEFAULT_BG`, which is why the face fixture must keep `DEFAULT_FG` on `DEFAULT_BG`.

## One paint thread

Pango gives each thread a font map of its own, and libtest runs this binary's tests on parallel threads, so without `on_paint_thread` up to `RUST_TEST_THREADS` threads would load fonts at once in one fresh process. The paint thread makes every Pango and cairo call of the binary's paint tests, as wolf-gnome makes them on its main thread alone, and lives until the process exits, so no test thread makes or frees a font map.

On regina's Linux worker on 2026-12-24, a C program making the Pango calls of `CellMetrics::for_font` and of a layout's paint from 16 or 32 threads at once, each run a fresh process, crashed with `SIGSEGV` in `cairo_scaled_font_create`, called from `pango_context_get_metrics`. It read the `backend` of a font face that was freed or never set up. It crashed in about 1 of 50,000 runs whose fontconfig cache was removed before each, with 8 to 16 such loops at once on the 32-thread worker, and never in about 275,000 runs with the cache in place.

One crash came with every thread held until all had painted, so a font map freed at a thread's exit is not needed for it. A random delay of up to 0.3 ms around each call to `cairo_ft_font_face_create_for_pattern` and `cairo_scaled_font_create` gave no crash in about 20,000 runs without a cache, so the race is not at those calls.

The test binary crashed at the same frame on that worker, in 20 loops at once of runs with `RUST_TEST_THREADS=16` and the fontconfig cache removed before each. A build of this file without `on_paint_thread` crashed 2 times in 145,458 runs, reached from `pango_cairo_show_layout` through `pango_layout_get_size` on a libtest thread. With it, 219,019 runs gave none. A binary as prone as that build would give none in as many runs about one time in 20, so the helper rests on running every call on one thread rather than on that count.

Under `cargo nextest run`, the Linux gate's runner, each test is a process of its own with one test thread, so the race needs `cargo test`'s threads. `cell_text_paint.rs`, `cell_shapes_paint.rs`, `grid_canvas.rs`, `strikethrough_paint.rs`, `symbols_fallback.rs`, `terminal_paint.rs` and `smoke_headless`'s metric probes load fonts on libtest's threads too, and keep them: no failure of theirs is recorded.
