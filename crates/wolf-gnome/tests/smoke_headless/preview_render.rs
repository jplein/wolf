//! Preview rendering smokes, read from raw pixels: fenced-code highlighting, and the code
//! block's background in each appearance.

use super::config::{APPEARANCE_FORCED_DARK, APPEARANCE_FORCED_LIGHT};
use super::preview::{PREVIEW_OTHER_PANE_QUERY, PREVIEW_READBACK_PREFIX};
use super::preview_appearance::{
    preview_theme_band_rows, preview_theme_editor_columns, preview_theme_preview_columns,
    preview_theme_scan_rows, PREVIEW_THEME_EXITS, PREVIEW_THEME_SCENARIO,
};
use super::*;

/// The markdown file the code-highlight smoke opens and then previews.
///
/// Nothing in this smoke is OCR'd — its observables are chromatic pixels inside a
/// rendered `pre` block and a `writefile` readback the captive Neovim produces — so
/// this name carries none of the [`SIDEBAR_FILLER_FILES`] hazard and contributes no
/// row to `RELAUNCH_FIXTURE_NAMES`. That mirrors `PREVIEW_THEME_SOURCE_FILE`
/// exactly, which is absent from that table for the same stated reason: a sidebar row
/// is TEXT, and text can satisfy no assertion whose subject is a colour.
const CODEHL_SOURCE_FILE: &str = "cbhl.md";

/// The leading paragraph of [`codehl_source_body`]: NATO words, no markdown syntax.
///
/// ## Why a leading paragraph
///
/// It puts a line of prose between the pane's statusbar strip and the first `pre`, so the
/// first block's run starts well inside the scan, which begins at the pane area's top, and
/// cannot merge with anything the strip draws.
///
/// ## Why it carries no markdown syntax
///
/// A heading or a link would put a second colour into the document, and the whole
/// discriminator here is that the only CHROMATIC ink on the page comes from the
/// highlighter. Prose is `Normal`'s `#e0e2ea` on `#14161b`, chroma 10 and 7, so it contributes
/// none at [`CODEHL_CHROMA_MIN`].
///
/// At the pinned output this paragraph WRAPS, which pushes both `pre` blocks down. Nothing
/// asserts that offset — the blocks are located from the pixels — but a longer paragraph
/// pushes them further, and the scan only reaches [`preview_theme_band_rows`]'s last row
/// (600 at the pinned output).
///
/// ## The scan margin, and what it rules out
///
/// The rows left between the second block's end and that bound are the margin this
/// paragraph and [`CODEHL_FENCE_BODY`] share. The fence carries FOUR code lines because a
/// taller fence spends the margin below the second block, and a wrapped line more HERE
/// would then clip it. A clipped control block is not a missing block: it is still exactly
/// one run, so the run count cannot see it, and the smaller rectangle can only LOWER the
/// control's chroma count. That silent under-count is what the equal-height check in
/// assertion 5 of [`preview_highlights_a_fenced_code_block_under_cage`] exists to catch.
///
/// Growing this paragraph or that fence spends the margin, so re-check it if either
/// changes.
const CODEHL_PARAGRAPH: &str =
    "alfa bravo charlie delta echo foxtrot golf hotel india juliett kilo lima.";

/// The body of BOTH fenced blocks in [`codehl_source_body`] — four lines of Go.
///
/// ONE const interpolated twice, so the two blocks carry byte-identical text BY
/// CONSTRUCTION rather than by a coincidence a later edit could break on one side.
/// That identity is what makes block 2 an IN-CAPTURE CONTROL: the two blocks differ
/// in their fence's language and in nothing else, so antialiasing, glyph shapes and
/// every other rendering variable except the highlighter's answer are held constant.
/// Do NOT "simplify" the two fences into two literals — the identity would then be a
/// coincidence one edit could break on one side, which is what this const prevents.
///
/// ## Why THIS Go, and not any four lines of it
///
/// MEASURED against the pinned Neovim with the vendored trees: under this colorscheme
/// Go has only THREE chromatic token colours — chroma 108 (function names and calls,
/// and the builtin types, so `string`, `int`, `len`, `Sprintf`), chroma 89 (struct
/// field members) and chroma 67 (string literals). Keywords, numbers, operators,
/// punctuation, user type names and package identifiers are all `#e0e2ea`, chroma 10,
/// and comments are chroma 9. A fence led by comments or by a `const` block therefore
/// buys almost no chromatic ink. Density of CALLS, TYPES and STRING
/// LITERALS is what [`CODEHL_MIN_CHROMA_PX`]'s headroom is bought with; more lines of
/// the wrong tokens buy nothing.
///
/// The height is four code lines because of the scan margin [`CODEHL_PARAGRAPH`]
/// records, not because four is special.
///
/// Line 3 begins with a literal TAB, as `gofmt` writes it. It is spelt `\t` rather than
/// typed, so no editor or formatter can silently turn it into spaces.
///
/// **Do NOT reason about the two blocks' INK masses.** They are not equal — MEASURED
/// at about two thousand non-background pixels each, a few percent apart, despite
/// byte-identical text — because chromatic
/// ink produces more pixels that differ from the background than neutral ink does.
/// The CHROMA comparison below is the sound one; an ink comparison would not be.
const CODEHL_FENCE_BODY: &str = "import \"fmt\"\n\
                                 func Greet(a string, b string) string {\n\
                                 \treturn fmt.Sprintf(\"hi %s and %s\", a, b)\n\
                                 }";

/// The language of the HIGHLIGHTED fence, and the language whose injected child
/// langtree the readback asks the captive Neovim about.
///
/// ## This choice is the single most likely way this smoke gets silently disarmed
///
/// The pinned Neovim ships seven parsers with `highlights` queries — `c`, `lua`,
/// `markdown`, `markdown_inline`, `query`, `vim`, `vimdoc` ([`NVIM_BUILTIN_PARSERS`]).
/// A fence in ANY of those seven would highlight with nothing vendored at all, so a
/// gate whose environment fallback is gone from `init.lua` would leave this smoke
/// GREEN — a check aimed at the right property, looking somewhere the defect cannot
/// appear. `go` is not one of the seven and IS one of the sixteen `flake.nix` vendors,
/// which is exactly the combination the discriminator needs.
///
/// The smoke asserts the "not a builtin" half mechanically before it launches
/// anything, because the rule and the assertion it can disarm are hundreds of lines
/// apart.
const CODEHL_HL_LANG: &str = "go";

/// The language of the CONTROL fence: a coined string no grammar exists for, on
/// either platform.
///
/// `render_source_html` degrades per block to the plain render when no parser answers,
/// so this block still renders as a `pre` — MEASURED, and load-bearing: an unknown
/// language that produced NO block at all would leave one run where the smoke expects
/// two, and the control would be missing rather than plain.
///
/// It must not be a real language under any spelling. Being absent from the seven
/// builtins is checked mechanically; being absent from `flake.nix`'s sixteen is not,
/// because re-typing that list here would be a second copy to keep in step. The `zzz`
/// prefix is this binary's convention for a coined term precisely so the answer is
/// visible without a lookup.
const CODEHL_PLAIN_LANG: &str = "zzznotalang";

/// The languages the pinned Neovim ships a parser AND a `highlights` query for, with
/// nothing vendored.
///
/// MEASURED against the pinned Neovim with `--clean` (a probe without `--clean` reads
/// the developer's own `~/.local/share/nvim/site/parser/*.so` and reports false
/// positives). Re-typed here rather than imported, because there is nothing to import
/// it from and because the point of the list is to constrain a FIXTURE.
const NVIM_BUILTIN_PARSERS: &[&str] = &[
    "c",
    "lua",
    "markdown",
    "markdown_inline",
    "query",
    "vim",
    "vimdoc",
];

/// The whole body of [`CODEHL_SOURCE_FILE`], in this exact order: the leading
/// paragraph, the [`CODEHL_HL_LANG`] fence, then the [`CODEHL_PLAIN_LANG`] fence.
///
/// The ORDER is fixed and asserted on: run 1 of the located blocks is the highlighted
/// one and run 2 is the control, so swapping the two fences would invert the
/// discriminator and its control while still compiling.
fn codehl_source_body() -> String {
    format!(
        "{CODEHL_PARAGRAPH}\n\n\
         ```{CODEHL_HL_LANG}\n{CODEHL_FENCE_BODY}\n```\n\n\
         ```{CODEHL_PLAIN_LANG}\n{CODEHL_FENCE_BODY}\n```"
    )
}

/// Name suffix of the code-highlight smoke's config directory sibling.
const CODEHL_SUFFIX: &str = "-codehl";

/// The code-highlight smoke's capture.
///
/// Under `XDG_RUNTIME_DIR` rather than in the smoke's cwd, so the app's own
/// `FileSearch` never lists it and it never becomes a tree-sidebar row — which would
/// change the page the editor pane draws for no reason.
const CODEHL_PNG_NAME: &str = "wolf_gnome_code_highlight.png";

/// File the captive Neovim writes its window/buffer list into. See
/// [`CODEHL_PNG_NAME`] for why it lives outside the cwd.
const CODEHL_WINS_NAME: &str = "wolf_gnome_code_highlight_wins.txt";

/// File the captive Neovim writes the INJECTED-LANGTREE answer into.
const CODEHL_LANGTREE_NAME: &str = "wolf_gnome_code_highlight_langtree.txt";

/// The marker the langtree readback's Lua writes when the source buffer's markdown
/// langtree has an injected [`CODEHL_HL_LANG`] child.
///
/// Re-typed as a literal rather than imported from
/// `crates/wolf-ffi/tests/treesitter_highlight.rs`'s `MARK_OK`: each `tests/*.rs` is
/// its own crate, and the two files state the same contract independently on purpose.
const CODEHL_LANGTREE_OK: &str = "OK";

/// The `background-color` of `body.wolf-markdown pre` in DARK, as `(r, g, b)`: the built-in
/// colorscheme's dark `CursorLine` background, which [`CODE_BLOCK_SEED`] links `OrlandoCodeBlock`
/// to, as orlando does.
///
/// RE-TYPED here as a literal, never imported, for the reason [`PREVIEW_DARK_BG`]'s
/// doc comment gives at length: reading the value out of the crate that produced the
/// pixels would make the assertion a comparison with itself.
///
/// It is what LOCATES the two code blocks: a `pre` paints this colour across the
/// document's whole content width, while the 24 px gap between two blocks is all the page's
/// background and none of this, so the gap breaks a run cleanly.
///
/// MEASURED on the pinned Neovim under `--clean`: `nvim_get_hl` reads `CursorLine`'s bg as
/// `#2c2e33` under `background=dark`, and through the seeded link `OrlandoCodeBlock`'s too.
///
/// A `pre` shows it only under that seed. Without it, no group of the code background's chain
/// sets a background under the built-in colorscheme, measured under the app's `init.lua`, and a
/// `pre` paints `Normal`'s, so a smoke takes this colour only from [`seed_code_block`].
const CODEHL_PRE_BG: Rgb8 = (0x2c, 0x2e, 0x33);

/// The Lua [`seed_code_block`] appends to a smoke's Neovim's `init_user.lua`, through
/// [`seed_smoke_highlights`].
///
/// The first line is orlando's own default, which no checkout runs: `OrlandoCodeBlock` linked to
/// `CursorLine`, so a code block's background is `CursorLine`'s. The second gives code text a
/// neutral colour: under the built-in colorscheme `@markup.raw.markdown_inline` resolves to the
/// chromatic `#8cf8f7`, which would put chroma into an unhighlighted block.
const CODE_BLOCK_SEED: &str = "vim.api.nvim_set_hl(0, \"OrlandoCodeBlock\", \
     { link = \"CursorLine\", default = true })\n\
     vim.api.nvim_set_hl(0, \"@markup.raw.markdown_inline\", { fg = 0xe6e6e6 })";

/// The `pre` backgrounds a page shows under [`CODE_BLOCK_SEED`], one per appearance, as
/// [`seed_code_block`] returns them.
pub(crate) struct SeededPreBg {
    /// Under `appearance: dark`, [`CODEHL_PRE_BG`].
    pub(crate) dark: Rgb8,
    /// Under `appearance: light`, [`CODEBG_LIGHT_PRE_BG`].
    pub(crate) light: Rgb8,
}

/// Appends [`CODE_BLOCK_SEED`] to the `init_user.lua` of the smoke whose state dir is
/// `state_dir`, through [`seed_smoke_highlights`], and returns the `pre` backgrounds it gives.
///
/// The colours hold only under the seed, so they are private to this module and a smoke takes
/// them from here, which it cannot do without seeding.
pub(crate) fn seed_code_block(state_dir: &Path) -> SeededPreBg {
    seed_smoke_highlights(state_dir, CODE_BLOCK_SEED);
    SeededPreBg {
        dark: CODEHL_PRE_BG,
        light: CODEBG_LIGHT_PRE_BG,
    }
}

/// The least CHROMA a pixel must carry to count as highlighter ink.
///
/// `chroma = max(r, g, b) - min(r, g, b)`, so a neutral pixel is 0 whatever its
/// brightness. Every colour in an UNHIGHLIGHTED block is near neutral — [`CODE_BLOCK_SEED`]'s
/// `#e6e6e6` ink on [`CODEHL_PRE_BG`], chroma 0 and 7 — and a blend of two colours carries no
/// more chroma than the more chromatic of them, so an unhighlighted block cannot produce chroma
/// at this threshold.
///
/// ## What this threshold separates is NOT antialiasing
///
/// A HIGHLIGHTED block is not chromatic throughout, so reading this constant as a guard
/// against antialiasing gets it wrong. MEASURED: inside the highlighted block the keywords,
/// numbers, operators, punctuation and plain identifiers are `#e0e2ea` — chroma 10 — and
/// only function names, builtin types, struct fields and string literals carry real colour,
/// at chroma 108, 89 and 67. What this constant separates is therefore real token colour
/// from the near-neutral BULK of the same block, and the histogram cliff between them is
/// sharp: chroma bucket 10 holds on the order of a hundred pixels and bucket 11 about a
/// tenth as many. The legal window is [11, 67] — above the near-neutral spike, at or below
/// the weakest real token colour. 32 sits 3.2x above the spike and 2.1x below that weakest
/// colour, near the window's log-midpoint.
///
/// MEASURED chromatic-pixel counts inside the highlighted block at rising thresholds: a
/// couple of thousand at `>= 1`, about a thousand at `>= 32` and about five hundred at
/// `>= 64`, maximum chroma 108. Any threshold in [12, 64] leaves several hundred or more,
/// so no floor in the low hundreds can be flipped by the choice.
///
/// Only ONE of the two ways to get this wrong is self-announcing on this host. Too HIGH
/// — past 67 — and the count collapses towards zero, which fires on the highlighted
/// block in the GREEN run. Too LOW fires on the control only at or below 7, the chroma of the
/// [`CODEHL_PRE_BG`] its whole background carries; above that, this host's antialiasing is
/// grayscale, and it becomes self-announcing only on a host whose subpixel antialiasing puts
/// colour on glyph edges, where the control's count lifts through [`CODEHL_MAX_CHROMA_PX`].
/// Between the two the [11, 67] window is what protects the choice, not the control.
const CODEHL_CHROMA_MIN: u16 = 32;

/// The fewest chromatic pixels the HIGHLIGHTED block must carry.
///
/// MEASURED about a thousand at [`CODEHL_CHROMA_MIN`] over the block's 354 x 144 = 50,976
/// pixels, some three times this floor. An ACCEPTANCE CRITERION and not a tuned number: it
/// is 12x above the smallest floor [`codehl_chroma_thresholds_are_separated`] admits, and
/// it stays clear by about half again at the most pessimistic threshold
/// [`CODEHL_CHROMA_MIN`]'s legal window allows (about five hundred at `>= 64`). A block
/// that lost its highlighting reads 0 rather than a smaller positive number — the control
/// block measures exactly that, in the same capture.
///
/// Do NOT lower it to make a run pass. [`codehl_chroma_thresholds_are_separated`]
/// exists because a floor set below the CONTROL block's own ceiling would let a
/// de-highlighted block clear it, which is the one way this pair of assertions can be
/// disarmed without either of them going red.
const CODEHL_MIN_CHROMA_PX: usize = 300;

/// The most chromatic pixels the CONTROL block may carry.
///
/// MEASURED none — at every threshold down to `>= 1`, over all 50,976 pixels of the
/// block, when its ink and background were both of chroma 0; [`CODEHL_PRE_BG`]'s chroma of 7
/// is below [`CODEHL_CHROMA_MIN`]. This host's antialiasing is grayscale and contributes no
/// chroma at all, so the separation between the two blocks is unbounded rather than merely
/// sufficient,
/// and the "not at least 5x apart, therefore not shippable" clause the design
/// reserved never fired.
///
/// A small non-zero ceiling rather than an exact 0 because subpixel antialiasing on
/// another host would put a handful of chromatic pixels on any glyph edge, and a
/// smoke that failed on a font-rendering setting would be reporting the wrong thing.
/// Five is far below [`CODEHL_MIN_CHROMA_PX`] and far below what a single coloured
/// token draws.
const CODEHL_MAX_CHROMA_PX: usize = 5;

/// The fewest rows a majority-[`CODEHL_PRE_BG`] run must span to count as a code
/// block.
///
/// TWO baseline units. A `pre` holding [`CODEHL_FENCE_BODY`]'s four lines is
/// 24 (padding) + 4 x 24 (lines) + 24 (padding) = 144 rows, and the gap between the two
/// blocks is 24 rows of pure background. MEASURED: both bridged blocks the derived 144 rows
/// tall, separated by a 24-row gap that holds no [`CODEHL_PRE_BG`].
///
/// The floor is a third of a real block and many times the one- or two-row artifact at
/// a block's own antialiased edge that it exists to discard, so it discriminates
/// without sitting near either. It is a floor on a run's height and NOT a check that a
/// run is the right height — a run truncated by the scan limit clears it comfortably,
/// which is why the smoke also compares the two runs' heights to each other.
const CODEHL_MIN_BLOCK_ROWS: usize = 48;

/// The tallest gap, in rows, that [`bridged_majority_runs`] closes between two majority runs of
/// [`CODEHL_PRE_BG`] in the code-highlight smoke. A quarter of the 24 px baseline unit.
///
/// The lower side of the margin is the text's own ink. A line of [`CODEHL_FENCE_BODY`] reaches
/// past the sampled columns' midpoint, so on its densest stroke rows the glyphs can leave the
/// `pre` colour a minority even though the block is painted behind them. MEASURED: a row or two
/// in each block, which without the bridge splits each block in two.
///
/// The upper side is the 24-row gap between the two blocks, which holds no [`CODEHL_PRE_BG`]
/// (see [`CODEHL_MIN_BLOCK_ROWS`]). A bridge that tall would close it, and the two blocks would
/// read as one run.
///
/// The smoke's `readings:` line prints the unbridged strips, so measure the gaps there before
/// changing this.
const CODEHL_MAX_INK_GAP_ROWS: usize = 6;

/// A pixel's CHROMA: `max(r, g, b) - min(r, g, b)`.
///
/// Computed in `u16` and widened BEFORE the subtraction, mirroring `is_link_blue`'s
/// stated reason: a `u8` subtraction can wrap and silently classify a pixel as the
/// opposite of what it is. Here the wrap would turn a neutral pixel into a maximally
/// chromatic one, which would make the control assertion fail on a good render and —
/// worse — could make the discriminator pass on a de-highlighted one.
fn chroma(pixel: Rgb8) -> u16 {
    let (r, g, b) = pixel;
    let (r, g, b) = (u16::from(r), u16::from(g), u16::from(b));
    r.max(g).max(b) - r.min(g).min(b)
}

/// What one pass over a rectangle found: how many pixels cleared
/// [`CODEHL_CHROMA_MIN`], and the largest chroma seen at all.
///
/// The maximum is carried purely so a failure message can tell two very different
/// states apart: "there is ink, and it is neutral" (the highlighter did not run) from
/// "there is ink, and it is faintly coloured but below the threshold" (the threshold
/// or the palette moved). Without it both read as a bare count and the reader cannot
/// choose between them.
#[derive(Clone, Copy, Debug)]
struct ChromaSample {
    /// Pixels whose chroma is at least [`CODEHL_CHROMA_MIN`].
    count: usize,
    /// The largest chroma anywhere in the rectangle.
    max: u16,
}

/// Counts the chromatic pixels inside `rect`, and the largest chroma in it.
///
/// Takes a [`SampleRect`] rather than four `usize`s for the reason that struct's own
/// doc comment gives.
fn chroma_sample(capture: &Capture, rect: SampleRect) -> ChromaSample {
    let mut sample = ChromaSample { count: 0, max: 0 };
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            let c = chroma(capture.pixel(x, y));
            if c >= CODEHL_CHROMA_MIN {
                sample.count += 1;
            }
            sample.max = sample.max.max(c);
        }
    }
    sample
}

/// A maximal run of rows that pass [`majority_colour_runs`]'s colour test, half-open:
/// `y0 <= y < y1`.
#[derive(Clone, Copy, Debug)]
struct BlockRun {
    /// First row of the run.
    y0: usize,
    /// One past the last row of the run.
    y1: usize,
}

impl BlockRun {
    /// How many rows the run spans.
    fn rows(self) -> usize {
        self.y1 - self.y0
    }

    /// The run crossed with `columns`, as a rectangle the samplers take.
    fn rect(self, columns: (usize, usize)) -> SampleRect {
        SampleRect {
            x0: columns.0,
            x1: columns.1,
            y0: self.y0,
            y1: self.y1,
        }
    }
}

/// Whether pixels exactly `colour` are a STRICT MAJORITY of row `y`'s sampled columns.
///
/// A strict majority rather than "any" or "all". "Any" would call a single stray pixel
/// a block; "all" would be defeated by the code glyphs themselves, which are ink
/// ON the block's background and so are not the background colour.
///
/// The strict majority has a limit of its own. A line whose ink reaches past the sampled
/// columns' midpoint can leave `colour` a minority on its densest stroke rows, which splits one
/// block into several runs. A fixture with such lines is located with [`bridged_majority_runs`],
/// as [`CODEBG_FENCE_BODY`]'s and [`CODEHL_FENCE_BODY`]'s lines are.
fn row_is_majority(capture: &Capture, rect: SampleRect, y: usize, colour: Rgb8) -> bool {
    let width = rect.x1 - rect.x0;
    let hits = (rect.x0..rect.x1)
        .filter(|&x| capture.pixel(x, y) == colour)
        .count();
    hits * 2 > width
}

/// Every maximal run of majority-`colour` rows inside `rect`, in top-to-bottom order,
/// with runs shorter than `min_rows` discarded.
///
/// Its runs are what [`bridged_majority_runs`] joins into code blocks, with no magic constant:
/// the blocks are wherever the renderer put them, and the 24 px inter-block gap — all
/// [`PREVIEW_DARK_BG`], none [`CODEHL_PRE_BG`] — is what separates them. Runs that feed
/// [`bridged_majority_runs`] take a `min_rows` of 1, because it filters heights only after the
/// merge.
fn majority_colour_runs(
    capture: &Capture,
    rect: SampleRect,
    colour: Rgb8,
    min_rows: usize,
) -> Vec<BlockRun> {
    let mut runs: Vec<BlockRun> = Vec::new();
    let mut open: Option<usize> = None;
    for y in rect.y0..rect.y1 {
        if row_is_majority(capture, rect, y, colour) {
            if open.is_none() {
                open = Some(y);
            }
        } else if let Some(y0) = open.take() {
            runs.push(BlockRun { y0, y1: y });
        }
    }
    if let Some(y0) = open.take() {
        runs.push(BlockRun { y0, y1: rect.y1 });
    }
    runs.retain(|run| run.rows() >= min_rows);
    runs
}

/// The CODE-HIGHLIGHT scenario, run as a single `sh -c` string inside ONE `cage`:
/// `PREVIEW_THEME_SCENARIO`'s single-launch body with two readbacks instead of one.
///
/// ONE launch, at a forced `dark` appearance. Unlike the preview-appearance smoke, the
/// appearance is not this smoke's SUBJECT — it is a precondition for the two theme
/// colours the samplers compare against — so nothing here has to tell a pushed appearance from
/// a stuck one, and a second launch would buy nothing but runtime.
///
/// ## Exit codes, and why there are only two
///
/// * `11` — the app died before it was ready for input (the shared convention).
/// * `14` — a readback the captive Neovim was told to write never appeared, so the
///   assertion that reads it cannot be evaluated at all.
///
/// `12` ("still alive after `:qa!`") and `13` ("exited non-zero") are DELIBERATELY
/// absent, and their absence is not an oversight. Nothing here depends on a clean
/// exit: there is no second launch to isolate from the first, and no persisted state
/// any assertion reads back, so the scenario ends with `PREVIEW_SCENARIO`'s
/// best-effort `kill` + `wait` rather than a `:qa!` handshake. Adding those codes would
/// mean asserting on a shutdown this smoke makes no claim about.
///
/// ## Both readbacks are taken AFTER the capture, and that is load-bearing
///
/// Each is a typed Ex command, drawn by the window's command-line strip. Taken before
/// `grim`, the typed text would be in the PNG — and the second one is a 400-character
/// `:lua` line, which would redraw a large part of the window.
const CODEHL_SCENARIO: &str = r#"
set -eu

# SETTLE is the settle between steps; see SCENARIO.
WAIT_INTERVAL=0.2
SETTLE=1.0
FILE_TRIES=100
# PREVIEW_SETTLE -- budgeted FROM THE CALL, not from the web view's Started event;
# PREVIEW_SCENARIO's doc comment carries the measurement behind it. This spend is a
# cold open. Do not trim it.
PREVIEW_SETTLE=2.0

"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome code-highlight smoke"

wait_file() {
    f=$1
    t=0
    while [ "$t" -lt "$FILE_TRIES" ]; do
        if [ -s "$f" ]; then
            return 0
        fi
        t=$((t + 1))
        sleep "$WAIT_INTERVAL"
    done
    echo "wolf-gnome code-highlight smoke: readback file $f never appeared (or stayed empty)." >&2
    return 1
}

# --- Step 1: open the SOURCE in the window's ONE pane ------------------------
#
# One pane is what makes the geometry deterministic: the other-pane Preview below
# splits it, a split of ONE pane can only produce two, and the new pane is the RIGHT
# half -- so the derived rectangles mean what they say.
wtype -- ":e $SRC_FILE"
wtype -k Return
sleep "$SETTLE"

# --- Step 2: drive PREVIEW IN ANOTHER PANE through the command palette --------
#
# Ctrl+Shift+P, the query, Enter. The OTHER-PANE command and not plain Preview:
# Preview binds in place, so from this window's one pane it would leave no second
# pane and the derived rectangles below would name nothing. Neither has an
# accelerator row of its own, so the palette and the :Wolf* Ex commands are their
# only two routes.
wtype -M ctrl -M shift -k p -m shift -m ctrl
sleep "$SETTLE"
wtype -- "$PREVIEW_OTHER_PANE_QUERY"
sleep "$SETTLE"
wtype -k Return
sleep "$PREVIEW_SETTLE"

# --- Step 3: the capture, with the preview pane live -------------------------
grim "$OUT_PNG"

# --- Step 4: NEOVIM's own answer about what its windows hold -----------------
#
# Joined with a COMMA rather than a space because a preview scratch's own name
# contains one.
wtype -- ":call writefile([join(map(tabpagebuflist(), {_, b -> fnamemodify(bufname(b), ':t')}), ',')], '$WINS')"
wtype -k Return
wait_file "$WINS" || exit 14

# --- Step 5: NEOVIM's own answer about the SOURCE buffer's LANGTREE ----------
#
# The SOURCE buffer is found through b:wolf_preview_source_bufnr, which
# wolf_ensure_preview_buf sets on the preview scratch. `vim.fn.bufnr('<file>')` is
# WRONG here and must not be substituted: the scratch is named "Preview: <file>", so
# that pattern matches TWO buffers and bufnr() answers -1.
#
# The answer is the injected CHILD LANGTREE for the fenced language, primary check
# children()[lang] with a child:lang() fallback -- the same expression
# crates/wolf-ffi/tests/treesitter_highlight.rs uses. It is NOT
# `vim.treesitter.highlighter.active[buf]`: that reads true even with no wolf
# init.lua at all, because the pinned Neovim starts treesitter on markdown by
# itself, so it would pass with the gate not firing.
wtype -- ":lua local s=-1 for _,b in ipairs(vim.fn.tabpagebuflist()) do local v=vim.b[b].wolf_preview_source_bufnr if v~=nil then s=v end end local m='NO' if s>0 then local ok,p=pcall(vim.treesitter.get_parser, s) if ok and p then pcall(function() p:parse(true) local k=p:children() if k['$HL_LANG']~=nil then m='OK' else for _,c in pairs(k) do if c:lang()=='$HL_LANG' then m='OK' end end end end) end end vim.fn.writefile({m..' src='..s}, '$LANGTREE')"
wtype -k Return
wait_file "$LANGTREE" || exit 14

# Best-effort teardown: the app may already be gone.
set +e
kill "$app_pid" 2>/dev/null
wait "$app_pid" 2>/dev/null
exit 0
"#;

/// A fenced code block in the rendered preview is SYNTAX HIGHLIGHTED, with an
/// identical unknown-language block beside it that is not.
///
/// ## What it proves that nothing else can
///
/// That the vendored treesitter parsers reach the RUNNING GTK application and put
/// colour on the screen. `crates/wolf-ffi/tests/code_block_highlight.rs` proves that
/// `wolf_core` produces styled spans for a `go` fence; it says nothing about whether
/// a preview pane shows them, and it stages its own sibling trees in a temp directory
/// rather than going through the delivery route the application uses. This smoke
/// launches the built binary, opens a real preview, and reads the pixels.
///
/// ## The two blocks are the SAME TEXT, and that is the design
///
/// [`CODEHL_FENCE_BODY`] is interpolated into both fences, so the only difference
/// between them is the fence's language. Block 2 is therefore an IN-CAPTURE CONTROL
/// rather than a second measurement: it is rendered by the same engine, in the same
/// document, in the same run, at the same font, and every rendering variable except
/// the highlighter's answer is held constant across the pair.
///
/// ## Chroma, not "more than one colour"
///
/// "A highlighted block contains more than one ink colour" cannot be counted as
/// distinct RGB values: antialiasing produces hundreds of intermediates and the count
/// would be large for a plain block too. The rigorous form of the same claim is
/// [`chroma`]: every colour in an unhighlighted block is NEUTRAL, and blending two
/// neutral colours channel-independently yields a neutral colour, so an unhighlighted
/// block cannot produce chroma at all. Treesitter's token colours are chromatic.
///
/// ## Row B's evidence, and the expression that is NOT it
///
/// Claim 8 is the only place in this repository where the vendored trees are observed
/// inside the running application. It asks the captive Neovim whether the SOURCE
/// buffer's markdown langtree has an injected child for [`CODEHL_HL_LANG`] — a fact
/// Neovim produces, that no pixel and no OCR term can satisfy, and that is MEASURED to
/// answer NO when the gate does not fire.
///
/// `vim.treesitter.highlighter.active[buf] ~= nil` is the expression NOT used, and it
/// was the obvious candidate. MEASURED under three conditions with `--clean`: bare
/// nvim with no wolf `init.lua` at all, wolf `init.lua` with the gate NOT firing, and
/// wolf `init.lua` with the gate firing — it reads true in ALL THREE, because the
/// pinned Neovim starts treesitter on markdown by itself. It is a tautology, and an
/// assertion on it would have passed with the gate not firing. The
/// injected langtree reads NO / NO / OK across the same three.
///
/// ## Claims 6, 7 and 8 are judged TOGETHER, and that is not a style choice
///
/// A chain of `assert!`s panics on the first one that fails, so a claim that only ever
/// fails alongside an earlier one has NO verbatim red of its own — nobody has ever read
/// its failure text, and nothing proves it can produce one. That is claim 8's position:
/// MEASURED, the langtree reads `NO src=2` whether the parsers or the queries miss the
/// runtimepath, because an injected child langtree needs the compiled parser as well as
/// the injections query. So every build that reddens claim 8 reddens claim 6 first.
///
/// The three claims are therefore accumulated and reported in one combined failure,
/// each naming itself and its feat-list row. That matters because claims 6 and 8 are
/// DIFFERENT rows — Row A's preview colour and Row B's editor-side injections — and a
/// shared failure that named only the first would name the wrong one, which is the same
/// argument that made these smokes separate in the first place. Row A also has
/// `crates/wolf-ffi/tests/code_block_highlight.rs` corroborating it; Row B's editor half
/// has no other evidence anywhere, so its own red text is the only text there is.
///
/// The preconditions (rows 0 to 5 below) are NOT accumulated: each one is what makes the
/// next meaningful, so evaluating past a failed precondition would report readings taken
/// from a rectangle that means nothing. They panic where they stand, and the code calls
/// them ASSERTIONS; rows 6, 7 and 8 are the accumulated ones and the code calls them
/// CLAIMS, so a message can be traced to its shape without counting.
///
/// ## Assertions, classified
///
/// | # | assertion (0–5) or claim (6–8) | kind |
/// | --- | --- | --- |
/// | 0 | [`CODEHL_HL_LANG`] is not one of [`NVIM_BUILTIN_PARSERS`], and the two fence languages differ | **tripwire on the fixture** — no `src/` falsifier by construction |
/// | 1 | `status.success()` | precondition — the cage scenario ran to completion |
/// | 2 | the PNG is present and decodes at exactly `CAGE_OUTPUT_W_EXPECTED` x `CAGE_OUTPUT_H_EXPECTED` | precondition — and what makes every derived rectangle mean what it says |
/// | 3 | `tabpagebuflist()`, sorted, is the preview scratch plus the source | precondition — a preview pane exists, and exactly two panes do |
/// | 4 | the block scan, the preview columns from the pane area's top to the sampled band's last row, lies inside the capture | precondition |
/// | 5 | exactly TWO bridged majority-[`CODEHL_PRE_BG`] runs, gaps of up to [`CODEHL_MAX_INK_GAP_ROWS`] rows closed, of at least [`CODEHL_MIN_BLOCK_ROWS`] rows, of EQUAL height | precondition — BOTH fences rendered as `pre` blocks, and NEITHER was clipped by the scan limit. The run COUNT cannot see a clipped block: a truncated run is still exactly one run, and a control rect short of its subject can only LOWER claim 7's count, which would make the control read stronger than it is. |
/// | 6 | run 1 carries at least [`CODEHL_MIN_CHROMA_PX`] chromatic pixels | **discriminator** — the vendored parsers reach the rendered document (feat-list row "Syntax-highlighted code blocks") |
/// | 7 | run 2 carries at most [`CODEHL_MAX_CHROMA_PX`] chromatic pixels | **in-capture control** — the chroma in run 1 comes from the highlighter and not from the renderer |
/// | 8 | the langtree readback's first token is [`CODEHL_LANGTREE_OK`] | **discriminator** — the vendored trees fire `init.lua`'s gate inside the running application (feat-list row "Vendored treesitter plugins and parsers", its editor half) |
///
/// ## The conventions it obeys
///
/// A fresh temp working directory ([`make_temp_cwd`], mandatory — the captive
/// Neovim's swap directory is keyed on it); [`require_smoke_env`]'s cage slot and runtime directory for the whole body; one
/// `sh -c` string through [`cage_command`], the single environment helper and the only
/// place the compositor is spawned; and a config directory of its own pinning the
/// appearance its `pre` colour is measured at.
///
/// It asserts no OCR term, so it contributes no row to `ASSERTED_OCR_TERMS`, and its
/// one fixture is read as text by nothing — the sidebar draws its NAME, and a name
/// cannot satisfy a claim about a colour — so it contributes no row to
/// `RELAUNCH_FIXTURE_NAMES` either. That is `PREVIEW_THEME_SOURCE_FILE`'s stated
/// precedent, which is absent from that table for the same reason.
#[test]
fn preview_highlights_a_fenced_code_block_under_cage() {
    const SMOKE: &str = "preview_highlights_a_fenced_code_block_under_cage";

    // Assertion 0 (tripwire on the fixture): before launch, since the rule and the assertion it can
    // disarm sit hundreds of lines apart.
    assert!(
        !NVIM_BUILTIN_PARSERS.contains(&CODEHL_HL_LANG),
        "{SMOKE}: the highlighted fence's language {CODEHL_HL_LANG:?} is one of \
         {NVIM_BUILTIN_PARSERS:?} — the parsers the pinned Neovim ships with a `highlights` query \
         and NOTHING vendored. A fence in one of those seven highlights on a bare checkout, so \
         claim 6 below would stay GREEN with `init.lua`'s environment fallback deleted, and \
         this smoke would prove nothing about the vendoring at all. Pick \
         a language that is in `flake.nix`'s sixteen and NOT in this list; `go` is the one this \
         fixture was measured with."
    );
    assert_ne!(
        CODEHL_HL_LANG, CODEHL_PLAIN_LANG,
        "{SMOKE}: both fences name the same language, so the document carries two highlighted \
         blocks or two plain ones and the in-capture control is a second copy of the \
         discriminator. The control fence must name a language NO grammar exists for."
    );
    assert!(
        !NVIM_BUILTIN_PARSERS.contains(&CODEHL_PLAIN_LANG),
        "{SMOKE}: the control fence's language {CODEHL_PLAIN_LANG:?} is one of \
         {NVIM_BUILTIN_PARSERS:?}, so the control block would be highlighted too and claim 7 \
         would fail on a perfectly good render. The control must name a language nothing can \
         parse."
    );

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");

    let cwd = make_temp_cwd();
    let body = codehl_source_body();
    write_relaunch_fixtures(SMOKE, &cwd, &[(CODEHL_SOURCE_FILE, body.as_str())]);
    let pre_bg = seed_code_block(&smoke_state_dir(&cwd)).dark;

    // Its own config at a forced dark appearance: the asserted colours are Neovim's dark ones, so a
    // re-pin of the shared seeded value would sample a light document while still finding rows.
    let config = smoke_config_dir_at(
        &cwd,
        CODEHL_SUFFIX,
        SMOKE_FONT_PT,
        APPEARANCE_FORCED_DARK,
        None,
    );

    let out_png = runtime_dir.join(CODEHL_PNG_NAME);
    let wins = runtime_dir.join(CODEHL_WINS_NAME);
    let langtree = runtime_dir.join(CODEHL_LANGTREE_NAME);
    for path in [&out_png, &wins, &langtree] {
        clear_evidence(path, SMOKE);
    }

    let mut cmd = cage_command(CODEHL_SCENARIO, &cwd, &runtime_dir);
    cmd.env("WOLF_BIN", bin)
        // Chained AFTER `cage_command`, deliberately winning over the shared config
        // directory it set — the same override other smokes make for `HOME`.
        .env("WOLF_CONFIG_DIR", &config)
        .env("SRC_FILE", CODEHL_SOURCE_FILE)
        .env("PREVIEW_OTHER_PANE_QUERY", PREVIEW_OTHER_PANE_QUERY)
        .env("HL_LANG", CODEHL_HL_LANG)
        .env("OUT_PNG", &out_png)
        .env("WINS", &wins)
        .env("LANGTREE", &langtree);

    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless code-highlight scenario");

    // --- Assertion 1 (precondition): the scenario ran to completion -----------
    assert!(
        status.success(),
        "{SMOKE}: the cage code-highlight scenario exited unsuccessfully ({status}). Exit 11: the \
         app died before it was ready for input. Exit 14: one of the two readbacks never appeared — \
         {} (the window list) or {} (the injected langtree); the second is a long typed `:lua` \
         line, so an empty file there means the command line did not execute as typed rather than \
         that treesitter answered anything. Codes 12 and 13 do not exist here on purpose: nothing \
         in this smoke depends on a clean exit, so the scenario ends with a best-effort kill. Any \
         OTHER status is `grim` or `wtype` failing under `set -eu`. Note this assertion says \
         nothing about whether a preview ever opened — the scenario exits 0 whatever the palette \
         did.",
        wins.display(),
        langtree.display()
    );

    // --- Assertion 2 (precondition): the capture decodes at the pinned size ---
    assert_png_present(SMOKE, &out_png);
    let capture = decode_capture(&out_png, SMOKE, "the code-highlight capture");

    // Assertion 3 (precondition): Neovim's own window buffer names, read before any pixel, since a band
    // inside a pane that never became a preview fails claim 6 for nothing.
    let want_windows = {
        let mut want = vec![
            format!("{PREVIEW_READBACK_PREFIX}{CODEHL_SOURCE_FILE}"),
            CODEHL_SOURCE_FILE.to_string(),
        ];
        want.sort();
        want
    };
    let got_windows = read_window_buffer_names(&wins, SMOKE);
    assert_eq!(
        got_windows, want_windows,
        "{SMOKE}: after the Preview leg the captive Neovim's windows hold {got_windows:?}, not \
         {want_windows:?} (both sorted, so window order is not the subject). A SINGLE entry naming \
         {CODEHL_SOURCE_FILE:?} means no preview was bound at all — the palette dispatched \
         nothing, or the {PREVIEW_OTHER_PANE_QUERY:?} query matched no row. A SINGLE entry naming \
         the preview scratch means the IN-PLACE Preview ran rather than the other-pane one, so the \
         preview replaced the window's only pane and there is no right half for the sampled \
         columns. THREE \
         entries mean it split twice. Every rectangle below assumes exactly two side-by-side \
         panes, so none of them means anything until this holds."
    );

    let preview_columns = preview_theme_preview_columns();
    let (preview_x0, preview_x1) = preview_columns;
    let (scan_y0, _) = preview_theme_scan_rows();
    let (_, band_y1) = preview_theme_band_rows();

    // --- Assertion 4 (precondition): the block scan lies inside the capture -----
    let block_scan = SampleRect {
        x0: preview_x0,
        x1: preview_x1,
        y0: scan_y0,
        y1: band_y1,
    };
    assert!(
        block_scan.y0 < block_scan.y1 && block_scan.y1 <= capture.height,
        "{SMOKE}: the block-scan rectangle {block_scan:?} is degenerate or runs off the bottom of \
         the {}x{} capture. It spans from the pane area's top to `preview_theme_band_rows`'s last \
         row, both derived from CAGE_OUTPUT_*_EXPECTED and OVERLAY_ORIGIN_*_EXPECTED, so two of \
         those have crossed.",
        capture.width,
        capture.height
    );

    // --- Assertion 5 (precondition): BOTH fences rendered as `pre` blocks -----
    let blocks = bridged_majority_runs(
        &capture,
        block_scan,
        pre_bg,
        CODEHL_MAX_INK_GAP_ROWS,
        CODEHL_MIN_BLOCK_ROWS,
    );
    let strips = majority_colour_runs(&capture, block_scan, pre_bg, 1);
    eprintln!(
        "{SMOKE} readings: CODEHL_PRE_BG bridged runs {blocks:?}; strips of any height, \
         unbridged, {strips:?}"
    );
    assert_eq!(
        blocks.len(),
        2,
        "{SMOKE}: found {} bridged majority-CODEHL_PRE_BG run(s) of at least \
         {CODEHL_MIN_BLOCK_ROWS} rows, gaps of up to CODEHL_MAX_INK_GAP_ROWS = \
         {CODEHL_MAX_INK_GAP_ROWS} rows closed, below the pane area's top (row {scan_y0}), \
         expected exactly 2: {blocks:?}. The unbridged strips of any height are {strips:?}. ZERO \
         means no code block rendered as a `pre` at all — the document is not the fixture, or \
         `CODEHL_PRE_BG` = {pre_bg:?}, the seeded `OrlandoCodeBlock`'s, is not the `pre` \
         background, or the appearance is not dark. ONE means the \
         two blocks merged, which needs the 24 px inter-block gap to have shrunk to \
         CODEHL_MAX_INK_GAP_ROWS or below — or means one fence did not render as a block, which \
         for the {CODEHL_PLAIN_LANG:?} one would say `render_source_html` stopped degrading an \
         unknown language to the plain render. MORE than two has two readings, told apart in the \
         strips: something else on the page paints that colour across the sampled width, or a \
         line's ink starved more consecutive rows than the bridge closes, which shows as a gap \
         of a few rows inside a block. Re-measure those strips before widening \
         CODEHL_MAX_INK_GAP_ROWS, because a bridge as tall as the inter-block gap merges the two \
         blocks. Both blocks are located from the PIXELS, so this says nothing about where the \
         renderer put them. Capture kept at {}. {}",
        blocks.len(),
        out_png.display(),
        row_hits_listing(block_scan, &capture.row_hits(block_scan, pre_bg))
    );

    // Same run count and same height: a run clipped by the scan limit is still one run, and a clipped
    // control samples fewer pixels, overstating claim 7 with nothing red.
    assert_eq!(
        blocks[0].rows(),
        blocks[1].rows(),
        "{SMOKE}: the two code blocks are {} and {} rows tall ({blocks:?}), and byte-identical \
         fence bodies must render at identical heights. Three readings, told apart by WHERE the \
         short one ends. Run 2 ending at exactly {} — the block scan's own last row — means the \
         document outgrew the scan: the control block is CLIPPED, so it samples fewer pixels than \
         the block it controls, and since a smaller rectangle can only lower a chroma count the \
         control below would read stronger than it is. The fix is to shorten the fixture — fewer \
         fence lines, or a shorter `CODEHL_PARAGRAPH` — never to raise the scan limit or lower a \
         threshold. Run 2 shorter but ending ABOVE that row means the two fences no longer carry \
         the same text, so the in-capture control has stopped being a control. Run 1 shorter means \
         the FIRST block is the clipped or altered one, which inverts the reading. Capture kept at \
         {}.",
        blocks[0].rows(),
        blocks[1].rows(),
        block_scan.y1,
        out_png.display()
    );

    let hl_rect = blocks[0].rect(preview_columns);
    let plain_rect = blocks[1].rect(preview_columns);
    let hl = chroma_sample(&capture, hl_rect);
    let plain = chroma_sample(&capture, plain_rect);

    // The langtree readback is read HERE, before any claim is judged, so that claim 8 is
    // evaluated from data already in hand rather than after two claims that could panic.
    let raw = read_readback(&langtree, SMOKE);
    let first = raw.split_whitespace().next().unwrap_or("");
    eprintln!(
        "{SMOKE} readings: highlighted block {hl_rect:?} {hl:?}; plain block {plain_rect:?} \
         {plain:?}; langtree readback {raw:?}"
    );

    // Claims 6, 7 and 8 are collected into one failure, since what reddens claim 8 reddens 6 first (see
    // the doc comment). Every claim must push on its failing branch, or it passes silently.
    let mut unmet: Vec<String> = Vec::new();

    // Claim 6 (Row A): the HIGHLIGHTED block carries chroma.
    if hl.count < CODEHL_MIN_CHROMA_PX {
        unmet.push(format!(
            "CLAIM 6 — feat-list row \"Syntax-highlighted code blocks\". The FIRST code block, the \
             {CODEHL_HL_LANG:?} fence at {hl_rect:?} ({} pixels), carries only {} pixels whose \
             chroma reaches {CODEHL_CHROMA_MIN}, below the {CODEHL_MIN_CHROMA_PX} floor; its \
             largest chroma anywhere was {}. The control block beside it read {} chromatic pixels \
             with a maximum of {}, and the two blocks carry BYTE-IDENTICAL text, so a reading at \
             the control's level means the block was not highlighted rather than that it rendered \
             differently.\n\
             The named cause is the vendored parsers not reaching the captive Neovim: \
             `runtime/nvim/init.lua`'s gate resolves `parsers/` from a sibling directory first and \
             `WOLF_PARSERS_DIR` second, and on Linux only the second exists. CLAIM 8 tells that \
             cause apart from a downstream one, and it is judged in this same run: if CLAIM 8 is \
             ALSO in this message, the gate did not deliver the trees at all and this is the \
             vendoring. If it is NOT, the parser is working and the colour was lost downstream, in \
             `wolf_core`'s `render_source_html` or in the inline `style=\"color:…\"` spans it \
             emits.\n\
             A max chroma near zero with plenty of ink means the block rendered NEUTRAL. A max \
             chroma above {CODEHL_CHROMA_MIN} with a count below the floor means the palette \
             moved rather than the highlighting stopped — a re-measurement, not a regression, and \
             the MEASURED headroom is about threefold, so one lost token cannot get you here. Do NOT lower \
             this floor: `codehl_chroma_thresholds_are_separated` exists because a floor below \
             the control's ceiling disarms the pair.",
            hl_rect.pixels(),
            hl.count,
            hl.max,
            plain.count,
            plain.max
        ));
    }

    // Claim 7 (in-capture control for claim 6): the plain block is the same text in the same run, so
    // any chroma the engine made on its own would appear in both.
    if plain.count > CODEHL_MAX_CHROMA_PX {
        unmet.push(format!(
            "CLAIM 7 — the IN-CAPTURE CONTROL that makes claim 6 evidence about the highlighter. \
             The SECOND code block, the {CODEHL_PLAIN_LANG:?} fence at {plain_rect:?}, carries {} \
             pixels whose chroma reaches {CODEHL_CHROMA_MIN}, above the {CODEHL_MAX_CHROMA_PX} \
             ceiling (largest chroma {}). The measured value is none, at every threshold down to 1, \
             so this is a real change and not drift. Two readings, told apart by the size of the \
             number. A count near the highlighted block's {} means a grammar was found for \
             {CODEHL_PLAIN_LANG:?} — which would make it a second measurement rather than a \
             control, and the fix is to rename the fence, never to raise this ceiling. A small \
             count means this host's antialiasing produces subpixel colour fringes where the \
             measurement host's produced none, at which point `CODEHL_CHROMA_MIN` is the constant \
             to re-derive: raise it until the control reads zero again and re-measure the \
             highlighted block against the new threshold.",
            plain.count, plain.max, hl.count
        ));
    }

    // Claim 8 (Row B): the injected langtree, from Neovim; no pixel can satisfy it.
    if first != CODEHL_LANGTREE_OK {
        unmet.push(format!(
            "CLAIM 8 — feat-list row \"Vendored treesitter plugins and parsers\", its EDITOR half. \
             The captive Neovim's langtree readback begins {first:?}, not {CODEHL_LANGTREE_OK:?}. \
             Raw contents were {raw:?} (the trailing `src=<n>` is the source buffer the preview \
             scratch's `b:wolf_preview_source_bufnr` named; `src=-1` means NO preview scratch \
             carried that variable, which is a different failure — the readback found no preview \
             at all, and assertion 3 above should have caught it).\n\
             What this asks: after a forced full parse, does the SOURCE buffer's markdown langtree \
             have an injected child for {CODEHL_HL_LANG:?}? That needs BOTH vendored trees on the \
             runtimepath — nvim-treesitter's `queries/markdown/injections.scm` to route the fenced \
             region, and a compiled `parser/{CODEHL_HL_LANG}.so` to parse it — so a NO means \
             `runtime/nvim/init.lua`'s gate did not deliver them. MEASURED: either probe losing its \
             environment fallback produces `NO src=2`, the queries one because the outer gate then does not fire at all \
             and neither tree lands, the parsers one because an injected child needs the compiled \
             parser too. Nothing here isolates which probe lost its environment fallback; read \
             `init.lua`'s gate to find out.\n\
             Do NOT replace this with `vim.treesitter.highlighter.active[buf] ~= nil`. MEASURED: \
             that reads true with no wolf `init.lua` at all, because the pinned Neovim starts \
             treesitter on markdown by itself — it is a tautology that would pass with the gate \
             not firing."
        ));
    }

    assert!(
        unmet.is_empty(),
        "{SMOKE}: {} of this smoke's three claims are unmet, and ALL of them are stated below. \
         They are reported together rather than chained because they belong to different \
         feat-list rows — claim 6 is Row A (the preview shows colour), claim 7 is claim 6's \
         in-capture control, and claim 8 is Row B's editor half, which has no other evidence \
         anywhere in this repository. A chain would panic on the first and name the wrong row. \
         Capture kept at {}; the langtree readback is kept at {}.\n\n{}",
        unmet.len(),
        out_png.display(),
        langtree.display(),
        unmet.join("\n\n")
    );
}

/// The chroma floor and the chroma ceiling are far enough apart that a de-highlighted
/// block cannot clear the floor.
///
/// ## What it closes
///
/// [`CODEHL_MIN_CHROMA_PX`] and [`CODEHL_MAX_CHROMA_PX`] are two numbers a thousand
/// lines from each other, and the pair of assertions they drive is only a
/// discriminator while the floor sits well ABOVE the ceiling. Set the floor at or
/// below what the CONTROL block itself reads, and a block that lost its highlighting
/// entirely would still clear it: both assertions would pass, the smoke would be green,
/// and nothing in it would name the constant that disarmed it.
///
/// Five times is an ACCEPTANCE CRITERION rather than a tuned number: it is the same
/// separation the design required of the two blocks' own measured counts before the
/// pixel assertion was allowed to ship. The measured values clear it with room —
/// 300 >= 25 — and the measured control is none, so the real separation is unbounded.
///
/// ## Why it asserts on a SHORTFALL rather than on the comparison
///
/// `assert!(CODEHL_MIN_CHROMA_PX >= CODEHL_MAX_CHROMA_PX * 5)` compares two constants,
/// and `clippy::assertions_on_constants` rejects an `assert!` whose whole condition is
/// constant — under `-D warnings` that is a build failure, and suppressing it with an
/// `#[allow]` would suppress the same lint for anything added here later. `assert_eq!`
/// is outside that lint entirely, which is why
/// [`the_shared_smoke_config_pins_the_appearance_every_ocr_smoke_assumes`] can compare
/// two constants directly. So the inequality is restated as an equality on the amount
/// by which the floor falls SHORT of the required separation: zero exactly when the
/// floor clears it, and the shortfall itself is a more useful number in the failure
/// than either operand. A `const {}` block would also compile away the lint, but it
/// would turn a named test failure into a compile error and lose the message below —
/// which is the whole point of the guard.
///
/// ## It is a tripwire on a pin, with NO `src/` falsifier by construction
///
/// It guards two constants in this test file, so both of its red runs are edits to
/// THIS file rather than to production code: lower [`CODEHL_MIN_CHROMA_PX`] below five
/// times [`CODEHL_MAX_CHROMA_PX`], or raise the ceiling past a fifth of the floor.
/// That is exactly the shape
/// [`the_shared_smoke_config_pins_the_appearance_every_ocr_smoke_assumes`] has, and it
/// is recorded as such rather than presented as coverage of anything the application
/// does.
///
/// ## What it needs
///
/// NO environment: no compositor, no [`require_smoke_env`], no cage slot, no
/// subprocess. It runs in microseconds and still guards on a machine where the smoke
/// toolchain is unavailable.
#[test]
fn codehl_chroma_thresholds_are_separated() {
    const GUARD: &str = "codehl_chroma_thresholds_are_separated";
    // The multiple of the CONTROL block's ceiling that the HIGHLIGHTED block's floor
    // must reach.
    const SEPARATION: usize = 5;

    let required_floor = CODEHL_MAX_CHROMA_PX * SEPARATION;
    let shortfall = required_floor.saturating_sub(CODEHL_MIN_CHROMA_PX);
    assert_eq!(
        shortfall, 0,
        "{GUARD}: CODEHL_MIN_CHROMA_PX is {CODEHL_MIN_CHROMA_PX} and CODEHL_MAX_CHROMA_PX is \
         {CODEHL_MAX_CHROMA_PX}, so the floor the HIGHLIGHTED block must clear falls {shortfall} \
         pixels short of {SEPARATION} times the ceiling the CONTROL block must stay under \
         ({required_floor}). At that separation \
         `preview_highlights_a_fenced_code_block_under_cage` stops discriminating: a block that \
         lost its highlighting completely reads at the control's level, and if that level clears \
         the floor then BOTH of its chroma claims pass on a document with no colour in it at all \
         — green, with nothing naming the constant that disarmed it. The measured values are about \
         a thousand chromatic pixels in the highlighted block and none in the control, so restore the floor and \
         the ceiling to values that keep this ratio rather than widening it to admit them."
    );
}

// --- The code block's background in each configured appearance ---------------------------------

/// The markdown file the code-background smoke opens and then previews.
///
/// Nothing in this smoke is OCR'd, so this name contributes no row to
/// `RELAUNCH_FIXTURE_NAMES`, for the reason [`CODEHL_SOURCE_FILE`] states.
const CODEBG_SOURCE_FILE: &str = "pvcodebg.md";

/// The body of the one fenced block in [`codebg_source_body`]: four lines of plain words.
///
/// No info string goes on the fence, so no highlighter is on the path and every span inside
/// the block is the plain render's. No tab and no markdown syntax, so each line's width is its
/// character count at the monospace advance.
///
/// ## Why every line is between 32 and 44 characters
///
/// The lower bound is what lets the smoke see a background painted BEHIND the text. A line's
/// inline box starts left of [`preview_theme_preview_columns`], so a colour painted on it is a
/// strict majority of the sampled columns only when the line reaches well past their midpoint.
/// A short line would leave such a colour a minority on every row, and the `pre` colour would
/// still read as one unbroken run with `pre code` no longer transparent.
/// The same width puts ink across most of the sampled columns, which is why the smoke bridges
/// short gaps between runs: see [`CODEBG_MAX_INK_GAP_ROWS`].
///
/// The upper bound keeps each line inside the `pre`'s content box. The `pre` has
/// `overflow: auto`, so a longer line would add a horizontal scrollbar, whose track is not the
/// `pre` colour, along the block's bottom edge.
///
/// Assertion 0 checks both bounds before anything launches.
const CODEBG_FENCE_BODY: &str = "alfa bravo charlie delta echo foxtrot\n\
                                 golf hotel india juliett kilo lima mike\n\
                                 november oscar papa quebec romeo sierra\n\
                                 tango uniform victor whiskey xray yankee";

/// The fewest characters a line of [`CODEBG_FENCE_BODY`] may have. See its doc comment.
const CODEBG_LINE_MIN_CHARS: usize = 32;

/// The most characters a line of [`CODEBG_FENCE_BODY`] may have. See its doc comment.
const CODEBG_LINE_MAX_CHARS: usize = 44;

/// The tallest gap, in rows, that [`bridged_majority_runs`] closes between two majority runs of
/// the `pre` colour. A quarter of the 24 px baseline unit.
///
/// The lower side of the margin is the text's own ink. Every fence line reaches past the sampled
/// columns' midpoint (see [`CODEBG_FENCE_BODY`]), so on the densest stroke rows of a line, such
/// as its x-height top, the glyphs can leave the `pre` colour a minority for a row or two even
/// though the block is painted behind them. Without the bridge those rows split one block in two.
///
/// The upper side is what row 6c reads. A background painted behind the lines covers
/// each line's whole content area, most of its line box, so the gaps it leaves in the `pre`
/// colour are many times this bridge, and closing ink gaps does not close them.
///
/// Widening the bridge towards a line box disarms row 6c. Each launch's `readings:` line prints
/// the unbridged strips, so measure the gaps there before changing this.
const CODEBG_MAX_INK_GAP_ROWS: usize = 6;

/// The whole body of [`CODEBG_SOURCE_FILE`]: [`CODEHL_PARAGRAPH`], then the fence.
///
/// The leading paragraph is there for the reason [`CODEHL_PARAGRAPH`] gives, and it puts the
/// block where the code-highlight smoke's first block lands, well clear of the scan's last row.
fn codebg_source_body() -> String {
    format!("{CODEHL_PARAGRAPH}\n\n```\n{CODEBG_FENCE_BODY}\n```")
}

/// Name suffix of run 1's config and state directory siblings.
const CODEBG_DARK_SUFFIX: &str = "-codebg-dark";

/// Name suffix of run 2's config and state directory siblings. Must differ from
/// [`CODEBG_DARK_SUFFIX`].
const CODEBG_LIGHT_SUFFIX: &str = "-codebg-light";

/// Run 1's capture, under `XDG_RUNTIME_DIR` for the reason [`CODEHL_PNG_NAME`] gives.
const CODEBG_DARK_PNG_NAME: &str = "wolf_gnome_code_bg_dark.png";

/// Run 2's capture. See [`CODEBG_DARK_PNG_NAME`].
const CODEBG_LIGHT_PNG_NAME: &str = "wolf_gnome_code_bg_light.png";

/// Run 1's window-list readback. See [`CODEBG_DARK_PNG_NAME`].
const CODEBG_DARK_WINS_NAME: &str = "wolf_gnome_code_bg_wins_1.txt";

/// Run 2's window-list readback. See [`CODEBG_DARK_PNG_NAME`].
const CODEBG_LIGHT_WINS_NAME: &str = "wolf_gnome_code_bg_wins_2.txt";

/// The `background-color` of `body.wolf-markdown pre` in LIGHT, as `(r, g, b)`: the built-in
/// colorscheme's light `CursorLine` background, through [`CODE_BLOCK_SEED`]'s link. The dark one
/// is [`CODEHL_PRE_BG`].
///
/// MEASURED on the pinned Neovim under `--clean`: `nvim_get_hl` reads `CursorLine`'s bg as
/// `#c4c6cd` under `background=light`, and through the seeded link `OrlandoCodeBlock`'s too.
const CODEBG_LIGHT_PRE_BG: Rgb8 = (0xc4, 0xc6, 0xcd);

/// One launch's evidence, so the per-launch assertions read as one loop rather than two copies
/// that can drift.
///
/// Named fields rather than a tuple, for the reason `ThemeLaunch`'s doc comment gives: a
/// transposed `pre_bg` / `other_pre_bg` would turn assertion 6 into its own negation while
/// still compiling.
struct CodeBgLaunch<'a> {
    /// How a failure names this launch, matching the scenario's own stderr labels.
    label: &'a str,
    /// The launch's decoded capture.
    capture: &'a Capture,
    /// The `pre` background this launch's appearance should have produced.
    pre_bg: Rgb8,
    /// The const name of `pre_bg`, for the failure message.
    pre_bg_name: &'a str,
    /// The OTHER appearance's `pre` background.
    other_pre_bg: Rgb8,
    /// The const name of `other_pre_bg`, for the failure message.
    other_pre_bg_name: &'a str,
}

/// The rendered preview's fenced code block is painted in Neovim's code-block colour, `#2c2e33`
/// under `appearance: dark` and `#c4c6cd` under `appearance: light`, behind every line of its
/// text.
///
/// The configured appearance reaches the page's code background through Neovim's `background`,
/// which recolours `CursorLine`, the seeded `OrlandoCodeBlock`'s link, and through the page's
/// `--wolf-pre-bg`. [`CODEHL_PRE_BG`] and [`CODEBG_LIGHT_PRE_BG`] state both as literals.
///
/// ## The pair is what discriminates
///
/// Without `push_background` both launches render Neovim's own `background`, so one of them
/// still reads the colour it expects and only the other fires. Neither launch may be dropped as
/// redundant: a push stuck at either value fails only the launch of the other.
///
/// ## It runs the appearance smoke's scenario verbatim
///
/// [`PREVIEW_THEME_SCENARIO`] is reused unchanged against this smoke's own fixture, with no
/// live capture path set, so the two launches are that smoke's two launches, exit codes included. Its cage log therefore carries
/// that scenario's "preview-appearance" labels: a line naming that smoke in this smoke's output
/// is expected, not a sign the wrong test ran. Its fixture is not reused, because
/// `PREVIEW_THEME_SOURCE_BODY` must stay one paragraph for that smoke's band arithmetic and for
/// the packaged smoke that shares it.
///
/// ## The control, and the premise under it
///
/// Assertion 6 reads bridged majority-colour rows across the preview pane. Assertion 5 reads the
/// same rows across the editor pane and requires no run of the launch's `pre` colour there. That is
/// not a formality: orlando fills a fenced block's rows with `OrlandoCodeBlock`, so an editor
/// running orlando would draw the source's fence in exactly the colour asserted on. Under this
/// harness no orlando runs and `cursorline` is off, so the editor paints `CursorLine` nowhere;
/// assertion 5 measures that premise rather than assuming it.
///
/// ## Assertions, classified
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 0 | [`CODEBG_FENCE_BODY`] is four lines of [`CODEBG_LINE_MIN_CHARS`] to [`CODEBG_LINE_MAX_CHARS`] characters, with no tab | tripwire on the fixture |
/// | 1 | `status.success()` | precondition — the two-launch cage scenario ran to completion |
/// | 2 | both PNGs present, each decoding at the pinned output size | precondition |
/// | 3 | each launch's `tabpagebuflist()`, sorted, is the preview scratch plus the source | precondition — exactly two panes, the right one a preview |
/// | 4 | the block scan and the control, the preview's and the editor's columns from the pane area's top to the sampled band's last row, lie inside the capture | precondition |
/// | 5 | no bridged majority run of the launch's `pre` colour, of at least [`CODEHL_MIN_BLOCK_ROWS`] rows, in the editor pane | control, self-checking |
/// | 6a | exactly one bridged majority run of it in the preview pane, run 1 (dark) | **discriminator** |
/// | 6b | the same, run 2 (light) | **discriminator** |
/// | 6c | the same, behind every line | **discriminator** |
#[test]
fn preview_code_block_background_follows_the_configured_appearance_under_cage() {
    const SMOKE: &str =
        "preview_code_block_background_follows_the_configured_appearance_under_cage";

    // Assertion 0 (tripwire on the fixture): a line outside the bounds disarms row 6c silently.
    let lines: Vec<&str> = CODEBG_FENCE_BODY.lines().collect();
    assert_eq!(
        lines.len(),
        4,
        "{SMOKE}: CODEBG_FENCE_BODY has {} lines, not 4: {lines:?}. The block's height is what \
         keeps it clear of the scan's last row below a wrapped CODEHL_PARAGRAPH, and a block \
         clipped there would still read as one run.",
        lines.len()
    );
    for line in &lines {
        let chars = line.chars().count();
        assert!(
            (CODEBG_LINE_MIN_CHARS..=CODEBG_LINE_MAX_CHARS).contains(&chars)
                && !line.contains('\t'),
            "{SMOKE}: the fence line {line:?} is {chars} characters, or carries a tab; every line \
             must be {CODEBG_LINE_MIN_CHARS} to {CODEBG_LINE_MAX_CHARS} characters with no tab. \
             Too short and a background painted behind the text is never a majority of the \
             sampled columns, so assertion 6 stays green with `pre code`'s transparency gone. Too \
             long and the `pre` grows a scrollbar. A tab's width is not its character count."
        );
    }

    let runtime_dir = require_smoke_env();
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");

    let cwd = make_temp_cwd();
    let body = codebg_source_body();
    write_relaunch_fixtures(SMOKE, &cwd, &[(CODEBG_SOURCE_FILE, body.as_str())]);

    // Both launches run at SMOKE_FONT_PT: the appearance is the one variable.
    let config_dark = smoke_config_dir_at(
        &cwd,
        CODEBG_DARK_SUFFIX,
        SMOKE_FONT_PT,
        APPEARANCE_FORCED_DARK,
        None,
    );
    let config_light = smoke_config_dir_at(
        &cwd,
        CODEBG_LIGHT_SUFFIX,
        SMOKE_FONT_PT,
        APPEARANCE_FORCED_LIGHT,
        None,
    );
    let state_dark = smoke_state_dir_at(&cwd, CODEBG_DARK_SUFFIX);
    let state_light = smoke_state_dir_at(&cwd, CODEBG_LIGHT_SUFFIX);
    let pre_bg_dark = seed_code_block(&state_dark).dark;
    let pre_bg_light = seed_code_block(&state_light).light;

    assert_ne!(
        config_dark,
        config_light,
        "{SMOKE}: both runs were pointed at the SAME config directory {}, so they would read the \
         same appearance and one of the two launches could never see its own `pre` colour. The \
         two suffixes ({CODEBG_DARK_SUFFIX:?} and {CODEBG_LIGHT_SUFFIX:?}) must differ.",
        config_dark.display()
    );
    assert_ne!(
        state_dark,
        state_light,
        "{SMOKE}: both runs were pointed at the SAME state directory {}. Launch 1 quits with a \
         preview pane open, so launch 2 would restore that two-pane layout, split a second time \
         and put its preview where none of the sampled columns is aimed. See \
         `smoke_state_dir_at`.",
        state_dark.display()
    );

    let png_dark = runtime_dir.join(CODEBG_DARK_PNG_NAME);
    let png_light = runtime_dir.join(CODEBG_LIGHT_PNG_NAME);
    let wins_dark = runtime_dir.join(CODEBG_DARK_WINS_NAME);
    let wins_light = runtime_dir.join(CODEBG_LIGHT_WINS_NAME);
    for path in [&png_dark, &png_light, &wins_dark, &wins_light] {
        clear_evidence(path, SMOKE);
    }

    let mut cmd = cage_command(PREVIEW_THEME_SCENARIO, &cwd, &runtime_dir);
    cmd.env("WOLF_BIN", bin)
        .env("SRC_FILE", CODEBG_SOURCE_FILE)
        .env("PREVIEW_OTHER_PANE_QUERY", PREVIEW_OTHER_PANE_QUERY)
        .env("CONFIG_DIR_DARK", &config_dark)
        .env("CONFIG_DIR_LIGHT", &config_light)
        .env("STATE_DIR_DARK", &state_dark)
        .env("STATE_DIR_LIGHT", &state_light)
        .env("OUT_PNG_DARK", &png_dark)
        .env("OUT_PNG_LIGHT", &png_light)
        .env("WINS_DARK", &wins_dark)
        .env("WINS_LIGHT", &wins_light);

    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless code-background scenario");

    // --- Assertion 1 (precondition): the scenario ran to completion -----------
    assert!(
        status.success(),
        "{SMOKE}: the cage scenario, PREVIEW_THEME_SCENARIO run verbatim, exited unsuccessfully \
         ({status}); its stderr labels this smoke's launches \"preview-appearance\". \
         {PREVIEW_THEME_EXITS} Run 1 (`appearance: {APPEARANCE_FORCED_DARK}`) writes its \
         readback at {}, run 2 (`appearance: {APPEARANCE_FORCED_LIGHT}`) at {}. \
         {QUIT_APP_EXITS} Any other \
         status is `grim` or `wtype` failing under `set -eu`. This assertion says nothing about \
         whether a preview opened or what it painted.",
        wins_dark.display(),
        wins_light.display()
    );

    // --- Assertion 2 (precondition): both captures decode at the pinned size --
    assert_png_present(SMOKE, &png_dark);
    assert_png_present(SMOKE, &png_light);
    let dark = decode_capture(&png_dark, SMOKE, "run 1 (appearance: dark)");
    let light = decode_capture(&png_light, SMOKE, "run 2 (appearance: light)");

    // Assertion 3 (precondition): Neovim's own window buffer names, read before any pixel, since a
    // pane that never became a preview fails assertion 6 for nothing.
    let want_windows = {
        let mut want = vec![
            format!("{PREVIEW_READBACK_PREFIX}{CODEBG_SOURCE_FILE}"),
            CODEBG_SOURCE_FILE.to_string(),
        ];
        want.sort();
        want
    };
    for (label, path) in [
        ("run 1 (appearance: dark)", &wins_dark),
        ("run 2 (appearance: light)", &wins_light),
    ] {
        let got = read_window_buffer_names(path, SMOKE);
        assert_eq!(
            got, want_windows,
            "{SMOKE}: after {label}'s Preview leg the captive Neovim's windows hold {got:?}, not \
             {want_windows:?} (both sorted). A SINGLE entry naming {CODEBG_SOURCE_FILE:?} means \
             no preview was bound: the palette dispatched nothing, or the \
             {PREVIEW_OTHER_PANE_QUERY:?} query matched no row. A SINGLE entry naming the preview \
             scratch means the in-place Preview ran, so there is no editor pane for assertion 5 \
             and no right half for assertion 6. THREE entries mean it split twice. Every \
             rectangle below assumes exactly two side-by-side panes."
        );
    }

    // Asserts per launch, so a red run reports only the first failing one; the second capture is on
    // disk regardless, so read it before concluding it was green.
    for launch in [
        CodeBgLaunch {
            label: "run 1 (appearance: dark)",
            capture: &dark,
            pre_bg: pre_bg_dark,
            pre_bg_name: "CODEHL_PRE_BG",
            other_pre_bg: pre_bg_light,
            other_pre_bg_name: "CODEBG_LIGHT_PRE_BG",
        },
        CodeBgLaunch {
            label: "run 2 (appearance: light)",
            capture: &light,
            pre_bg: pre_bg_light,
            pre_bg_name: "CODEBG_LIGHT_PRE_BG",
            other_pre_bg: pre_bg_dark,
            other_pre_bg_name: "CODEHL_PRE_BG",
        },
    ] {
        assert_code_bg_launch(SMOKE, &launch);
    }
}

/// Assertions 4, 5 and 6 for ONE launch of
/// [`preview_code_block_background_follows_the_configured_appearance_under_cage`].
///
/// Split out so the two launches run the identical checks, for the reason
/// `assert_preview_theme_launch` gives.
fn assert_code_bg_launch(smoke: &str, launch: &CodeBgLaunch<'_>) {
    let label = launch.label;
    let capture = launch.capture;
    let (preview_x0, preview_x1) = preview_theme_preview_columns();
    let (editor_x0, editor_x1) = preview_theme_editor_columns();
    let (scan_y0, _) = preview_theme_scan_rows();
    let (_, band_y1) = preview_theme_band_rows();

    // Assertion 4 (precondition): from the pane area's top, as the strip holds no `pre` colour.
    let block_scan = SampleRect {
        x0: preview_x0,
        x1: preview_x1,
        y0: scan_y0,
        y1: band_y1,
    };
    let control_scan = SampleRect {
        x0: editor_x0,
        x1: editor_x1,
        ..block_scan
    };
    for (what, rect) in [("block scan", block_scan), ("control", control_scan)] {
        assert!(
            rect.x0 < rect.x1
                && rect.y0 < rect.y1
                && rect.x1 <= capture.width
                && rect.y1 <= capture.height,
            "{smoke}: {label}: the {what} rectangle {rect:?} is degenerate or falls outside the \
             {}x{} capture. It spans from the pane area's top to `preview_theme_band_rows`'s last \
             row, both derived from CAGE_OUTPUT_*_EXPECTED and OVERLAY_ORIGIN_*_EXPECTED, so two \
             of those have crossed.",
            capture.width,
            capture.height
        );
    }

    let bridged = |rect: SampleRect, colour: Rgb8| {
        bridged_majority_runs(
            capture,
            rect,
            colour,
            CODEBG_MAX_INK_GAP_ROWS,
            CODEHL_MIN_BLOCK_ROWS,
        )
    };
    let own = bridged(block_scan, launch.pre_bg);
    let own_strips = majority_colour_runs(capture, block_scan, launch.pre_bg, 1);
    let other = bridged(block_scan, launch.other_pre_bg);
    let control = bridged(control_scan, launch.pre_bg);
    eprintln!(
        "{smoke} readings: {label}: from row {scan_y0}; own {} bridged runs {own:?}; own strips of \
         any height, unbridged, {own_strips:?}; other {} bridged runs {other:?}; control bridged \
         runs {control:?}",
        launch.pre_bg_name, launch.other_pre_bg_name
    );

    // --- Assertion 5 (control, self-checking): the editor pane paints no block of this colour
    assert!(
        control.is_empty(),
        "{smoke}: {label}: the EDITOR pane, columns {editor_x0}..{editor_x1} over rows \
         {scan_y0}..{band_y1}, holds bridged majority runs of {} = {:?} of at least \
         {CODEHL_MIN_BLOCK_ROWS} rows, gaps of up to CODEBG_MAX_INK_GAP_ROWS = \
         {CODEBG_MAX_INK_GAP_ROWS} rows closed: {control:?}. So the captive Neovim paints the \
         preview's `pre` colour itself, and a run in the preview pane no longer proves the theme \
         painted it. The likely cause is the editor running orlando, which fills a fenced block \
         with `OrlandoCodeBlock`, or drawing `cursorline`; a single run spanning the whole scan \
         instead means the panes are the wrong way round. Re-derive the fixture or the columns; \
         do not drop this control.",
        launch.pre_bg_name,
        launch.pre_bg
    );

    // --- Assertion 6: one block of this appearance's colour, behind every line
    assert_eq!(
        own.len(),
        1,
        "{smoke}: {label}: the PREVIEW pane, columns {preview_x0}..{preview_x1} over rows \
         {scan_y0}..{band_y1}, holds {} bridged majority runs of {} = {:?} of at least \
         {CODEHL_MIN_BLOCK_ROWS} rows, gaps of up to CODEBG_MAX_INK_GAP_ROWS = \
         {CODEBG_MAX_INK_GAP_ROWS} rows closed, expected exactly 1: {own:?}. Over the same \
         rectangle the other appearance's {} = {:?} reads these bridged runs: {other:?}; and \
         this appearance's colour reads these unbridged runs of any height: {own_strips:?}. Read \
         them in this order. (a) One run of the OTHER colour: the configured appearance did not \
         reach Neovim's `background`, or the page kept the colour it was first sent. (b) Several \
         own strips, separated by gaps taller than CODEBG_MAX_INK_GAP_ROWS, \
         and no long run: the `pre` is this colour but something is painted behind each line \
         of text, which is `base.css`'s `pre code` losing `background: transparent` or a \
         highlight span gaining a background. (c) Nothing of either colour: the page's `pre` does \
         not take Neovim's code-block colour, `--wolf-pre-bg`, through the seeded \
         `OrlandoCodeBlock`, or no block rendered. (d) More than one long run: something else on the page paints this \
         colour across the sampled width, or a line's ink starved more consecutive rows than \
         the bridge closes, which shows as a gap of a few rows inside the block in the own \
         strips. Re-measure those strips before widening CODEBG_MAX_INK_GAP_ROWS, because \
         widening it towards a line box disarms the check that `pre code` stays \
         transparent. {}",
        own.len(),
        launch.pre_bg_name,
        launch.pre_bg,
        launch.other_pre_bg_name,
        launch.other_pre_bg,
        row_hits_listing(block_scan, &capture.row_hits(block_scan, launch.pre_bg))
    );
}

/// Every run of majority-`colour` rows inside `rect`, as [`majority_colour_runs`] reads them,
/// with each gap of at most `max_gap` rows merged into the run above it, and only then the runs
/// shorter than `min_rows` discarded.
///
/// The merge comes before the height filter because two ink-split halves of one block are each
/// a fragment of a real block: filtering first could drop a short half and leave the block read
/// as shorter, or as missing. See [`CODEBG_MAX_INK_GAP_ROWS`] for the margin on `max_gap`.
fn bridged_majority_runs(
    capture: &Capture,
    rect: SampleRect,
    colour: Rgb8,
    max_gap: usize,
    min_rows: usize,
) -> Vec<BlockRun> {
    let mut runs: Vec<BlockRun> = Vec::new();
    for run in majority_colour_runs(capture, rect, colour, 1) {
        match runs.last_mut() {
            Some(last) if run.y0 - last.y1 <= max_gap => last.y1 = run.y1,
            _ => runs.push(run),
        }
    }
    runs.retain(|run| run.rows() >= min_rows);
    runs
}
