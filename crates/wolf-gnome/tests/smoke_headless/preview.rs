//! Markdown-preview smokes: opening a preview and returning to the source, an unsaved buffer's
//! preview, and a preview made again after `:bd`, whose page its keys scroll.

use super::edit_in_place_frames::{near, FR_HELPERS};
use super::extras::EXTRAS_HELPERS;
use super::frame_stats::{
    parse_frame_stats_blocks, sum_frame_stats_counts, FRAME_STATS_INTERVAL_SECS,
};
use super::preview_pager::{
    pg_env, pg_require_success, pg_script, write_pg_doc, write_pg_script, PgLog, PG_DOC_FILE,
    PG_HELPERS, PG_PARAGRAPHS,
};
use super::preview_trust::pt_check;
use super::*;

// Markdown-preview fixtures: the in-place Preview hides the source, so only WebKit draws the body.
// See notes/crates/wolf-gnome/tests/smoke_headless/preview.rs.md#markdown-preview-fixtures

/// Markdown-preview smoke: the SOURCE file, opened in the split pane and then
/// replaced by its own preview.
///
/// Its name contains neither [`PREVIEW_OCR_BODY`] nor [`PREVIEW_OCR_STATUS`], so the
/// sidebar row and the `:e` toast that both spell `pvsrc.md` can satisfy no
/// assertion of this smoke's.
pub(crate) const PREVIEW_SOURCE_FILE: &str = "pvsrc.md";

/// Heading written into [`PREVIEW_SOURCE_FILE`]; lowercased it contains
/// [`PREVIEW_OCR_BODY`].
///
/// An `h1`, deliberately: `wolf_core`'s preview stylesheet sets `body` to 16 px and
/// `h1` to 32 px, and the asserted term has to survive `tesseract` at whatever size
/// WebKit rasterizes it — which is the ONE glyph source in this binary that is not the
/// pinned editor face. If this ever reads unreliably, make the heading LOWERCASE (the
/// shapes tesseract reads best, per [`SIDEBAR_FILLER_FILES`]) before touching the
/// assertion.
pub(crate) const PREVIEW_SOURCE_HEADING: &str = "# ZZBODYOSCAR";

/// The paragraph under [`PREVIEW_SOURCE_HEADING`], for page density INSIDE the web
/// view — the [`SIDEBAR_FILLER_COUNT`] hazard, aimed at the one region of this
/// capture the filler files do not reach.
///
/// Every word is checked against `ASSERTED_OCR_TERMS` by
/// `restore_fixture_names_cannot_satisfy_their_own_assertions`: this body is
/// RENDERED text, so a word carrying an asserted term would satisfy that assertion
/// from the preview with the heading never drawn.
pub(crate) const PREVIEW_SOURCE_PARAGRAPH: &str = "victor whiskey juliett mike, romeo sierra.";

/// Lowercased substring OCR MUST find in BOTH captures: the rendered heading of the
/// previewed document, which only the web view can draw.
pub(crate) const PREVIEW_OCR_BODY: &str = "zzbodyoscar";

/// Markdown-preview smoke: the OTHER file, opened in the starting pane and drawn by
/// the editor throughout the first capture.
pub(crate) const PREVIEW_OTHER_FILE: &str = "pvoth.md";

/// Heading written into [`PREVIEW_OTHER_FILE`]; lowercased it contains
/// [`PREVIEW_OCR_OTHER`].
pub(crate) const PREVIEW_OTHER_HEADING: &str = "# ZZOTHERTANGO";

/// Lowercased substring OCR MUST find in capture A: the editor pane's own file,
/// which is this capture's proof of life and its proof that the preview took over
/// exactly ONE of the two panes.
pub(crate) const PREVIEW_OCR_OTHER: &str = "zzothertango";

/// Lowercased substring OCR MUST find in capture A: the word a preview pane's
/// statusbar leads with.
///
/// It is [`wolf_gnome::preview_ui::PREVIEW_STATUS_PREFIX`]'s first word, re-typed
/// here as a literal per this binary's re-declare-do-not-import discipline. Reading the
/// crate's own constant would make the assertion a comparison with itself and would
/// hold for whatever that constant became — including the `[No Name]` a preview
/// window's `WolfCore::pane_status` answers, which is the value this assertion exists
/// to rule out.
///
/// **It is an ordinary English word**, unlike every other term in
/// `ASSERTED_OCR_TERMS`, so the usual "no fixture may be named after it" rule is
/// not enough on its own: the rendered document, the paragraph above and both
/// filenames are checked against it too.
pub(crate) const PREVIEW_OCR_STATUS: &str = "preview";

/// Typed (in insert mode, after Edit Source has put the source back in a pane) into
/// the SOURCE buffer while the preview pane is live — the keystrokes whose only route
/// to a pixel is the JSON body swap.
///
/// An `h1` for the same OCR reason [`PREVIEW_SOURCE_HEADING`] is.
pub(crate) const PREVIEW_LIVE_MARKER: &str = "# ZZLIVEKILO";

/// Lowercased substring OCR MUST find in capture B: [`PREVIEW_LIVE_MARKER`] as the
/// web view rendered it.
pub(crate) const PREVIEW_OCR_LIVE: &str = "zzlivekilo";

/// Typed into the palette's search entry to reach the `Preview` row.
///
/// ## Why it is a SUBSEQUENCE rather than a prefix
///
/// `wolf_core::rank_matches` matches a term as a case-insensitive SUBSEQUENCE, and
/// `prv` selects every palette title that starts with `Preview`: `Preview`,
/// `Preview in Another Pane` and the Preview Theme commands' titles. No other title
/// carries `p`, then `r`, then `v`.
///
/// The literal `preview` would work too and is deliberately NOT used: it is
/// [`PREVIEW_OCR_STATUS`], so a palette that failed to CLOSE would leave the typed
/// query on screen and satisfy the statusbar assertion with no preview pane in
/// existence. `prv` cannot.
///
/// ## The `Preview` rows are NOT separable, so this query relies on the RANKING
///
/// `Preview in Another Pane` and the Preview Theme commands are dispatched too, so the
/// palette's classification filter removes none of their rows, and no query can separate
/// them from `Preview`: it is a PREFIX of each of their titles, so every subsequence of it
/// is a subsequence of theirs. What makes the preview smokes deterministic is that
/// `Preview` ranks FIRST — the rows tie on every ranking key down to display LENGTH,
/// where the shorter title wins — and that Enter activates the preselected top row.
///
/// That premise is pinned executably in the fast suite by
/// `palette::tests::palette_rows_for_the_preview_smoke_rank_the_named_command_first`,
/// so a registry change reddens THAT rather than making these smokes stochastic. It
/// also pins a state that inverts the order: a command MRU holding
/// `preview_in_other_pane` puts that row first, because an MRU hit outranks every
/// match-quality key, and an MRU holding a Preview Theme command's id would do the same.
/// These smokes are safe from both only because [`smoke_state_dir`] gives each run a
/// fresh store and no scenario that types this query activates one of those commands
/// from the palette before it.
pub(crate) const PREVIEW_QUERY: &str = "prv";

/// Typed into the palette's search entry to reach the `Preview in Another Pane` row.
///
/// Every smoke that needs the preview BESIDE its source types this rather than
/// [`PREVIEW_QUERY`], and the reason is the whole pane model: `Preview` binds the
/// preview into the ACTIVE pane, so from a one-pane window it leaves the preview
/// alone on screen with no editor pane, no control band and no right half. Only the
/// other-pane command splits, and a split is what every derived rectangle in those
/// scenarios is measured against.
///
/// `prvan` is a subsequence of `Preview in Another Pane` and of the Preview Theme:
/// Manuscript and Preview Theme: Traditional titles, never of `Preview`, which carries
/// no `a` after its `v`. It too rests on a ranking, `Preview in Another Pane` first
/// while the command MRU holds neither theme command, which the fast suite pins in
/// `palette::tests::palette_rows_for_the_preview_smoke_rank_the_named_command_first`
/// alongside the other two.
pub(crate) const PREVIEW_OTHER_PANE_QUERY: &str = "prvan";

/// Typed into the palette's search entry to reach the `Edit in Another Pane` row.
///
/// `ednap` is a subsequence of `Edit in Another Pane` and of no other palette title,
/// actionable or not — `Preview in Another Pane`, the one title that shares its tail,
/// carries no `d` before its `n`. Unlike [`PREVIEW_QUERY`] and
/// [`PREVIEW_OTHER_PANE_QUERY`] it really is UNIQUE — one row, not a top row — which is
/// why its unit-test row claims an unfiltered floor and an actionable row count of one.
///
/// It reaches the OTHER-PANE Edit rather than the in-place one because the live-edit
/// leg needs the source in a window WITHOUT losing the preview: the in-place
/// `edit_source` replaces the preview it is fired from, which would leave steps 6
/// onward with no preview pane to observe.
pub(crate) const EDIT_QUERY: &str = "ednap";

/// The two canonical `CommandSpec::id`s the palette records when the `Preview` and
/// `Edit in Another Pane` rows are activated — the smoke's proof that the two queries
/// reached the rows they name.
///
/// A PRECONDITION rather than a discriminator, and the ordering is why:
/// `palette::activate_row` records BEFORE it dispatches, so a hit here says
/// the right row was activated and says nothing about what `shell::perform` then did
/// with it. `command_palette_chord_runs_the_selected_command_under_cage` is where
/// the `record` call itself is discriminated.
///
/// `palette::tests::palette_rows_for_the_preview_smoke_rank_the_named_command_first`
/// pins the same two ids against the same two queries in the fast suite, which is the
/// join that keeps this literal honest.
const PREVIEW_MRU_KEYS: [&str; 2] = ["preview", "edit_in_other_pane"];

/// Name of the file the captive Neovim writes its window/buffer list into AFTER the
/// Preview leg. It lands in the temp cwd, so the sidebar draws its name — hence the
/// `RELAUNCH_FIXTURE_NAMES` registration and the `pv` prefix that keeps it clear of
/// every asserted term.
pub(crate) const PREVIEW_READBACK_A_NAME: &str = "pvwinsa.txt";

/// Name of the same readback taken again AFTER the Edit-in-another-pane leg.
pub(crate) const PREVIEW_READBACK_B_NAME: &str = "pvwinsb.txt";

/// The prefix `runtime/nvim/init.lua`'s `wolf_ensure_preview_buf` gives a preview
/// scratch buffer, before the source's cwd-relative path.
///
/// Re-typed here rather than imported from `wolf_gnome::preview_ui`, and the
/// distinction is not pedantry: the string this smoke reads back is NEOVIM's buffer
/// NAME, produced by the Lua, while the crate's constant is what the front-end's
/// STATUSBAR prints. They are two ends of one contract, and importing one to check
/// the other would make the readback assertion hold by construction.
pub(crate) const PREVIEW_READBACK_PREFIX: &str = "Preview: ";

/// Milliseconds `wtype` waits between the keystrokes of step 6's live-edit burst,
/// handed to the scenario as `TYPE_DELAY_MS`.
///
/// **Coupled to [`PREVIEW_TRAILING_DELAY`], and the coupling is what makes assertion
/// 11 reach the coalescer's trailing edge at all.** At `wtype`'s default rate the
/// whole marker can land inside one flush and be carried by a single leading-edge
/// render, so the smoke would stay green with the coalescer arming nothing. Paced
/// BELOW the trailing delay, the `o` takes the leading edge, the marker's characters
/// coalesce, and only a fire after the LAST of them carries the complete word onto
/// the page.
///
/// Raise it above the trailing delay and every keystroke becomes its own leading
/// edge again: the smoke stays green and stops discriminating, with nothing in the
/// run naming the number that disarmed it. That is what
/// [`preview_burst_delay_stays_below_the_coalescer_trailing_delay`] refuses.
///
/// The number lives HERE and nowhere else — the scenario reads it out of the
/// environment rather than assigning it, so `set -u` aborts the run if it fails to
/// arrive instead of silently typing at the default rate.
const PREVIEW_TYPE_DELAY_MS: u64 = 40;

/// The text of the SUSTAINED burst step 9 types, handed to the scenario as
/// `PREVIEW_CAP_FILLER`.
///
/// Sixty characters at [`PREVIEW_TYPE_DELAY_MS`] is 2.70-2.76 seconds of unbroken
/// typing, measured under `cage` rather than multiplied out: `wtype` paces SLOWER
/// than the delay it is given, by a near-constant ~5.5 ms a key — 45.8 ms measured at
/// `-d 40` and 35.2 ms at `-d 30` — so every burst here runs about a seventh longer
/// than its nominal length. That is what forces the staleness cap: the trailing timer never fires
/// inside a burst that long, because every arm is superseded before it elapses, so
/// every render during it is a cap render. Measured, this burst pays FOUR renders
/// with the cap against ONE without it, which is the whole of assertion 13's
/// discrimination. The marker leg cannot do that job — at thirteen keys it is one
/// trailing delay's worth of typing, and a leading edge plus one trailing fire carry
/// all of it.
///
/// **It reaches no capture and no disk.** Both `grim` calls are already done when it
/// is typed, and the buffer it goes into is never written, so it can neither satisfy
/// nor corrupt an OCR term — which is also why it needs no
/// `RELAUNCH_FIXTURE_NAMES` row. It is ONE repeated letter for the same reason:
/// a run of a single character spells no word at all, so the property holds however
/// the fixture-naming rules are read.
///
/// Written as SIX GROUPS OF TEN rather than one run, so its length is countable by
/// eye: the arithmetic in [`PREVIEW_CAP_RENDER_FLOOR`] rests on how many keystrokes
/// it is, and a run of sixty identical characters is exactly the thing a reader
/// cannot check.
const PREVIEW_CAP_FILLER: &str = concat!(
    "xxxxxxxxxx",
    "xxxxxxxxxx",
    "xxxxxxxxxx",
    "xxxxxxxxxx",
    "xxxxxxxxxx",
    "xxxxxxxxxx"
);

/// This smoke's own frame-time report file, under the resolved `XDG_RUNTIME_DIR`
/// rather than in the temp cwd, for the reason `FRAME_STATS_FILE_NAME` gives.
const PREVIEW_FRAME_STATS_FILE_NAME: &str = "wolf_gnome_preview_frame_stats.txt";

/// The bucket label assertion 12 sums, re-typed as a LITERAL.
///
/// It is `wolf_gnome::frame_stats::Bucket::PrevRender`'s label — one body core pushed,
/// read from the snapshot for a due pane, alone, and the only row of the report that
/// counts the bodies GNOME applies. Re-typed rather than imported for this binary's usual reason, and
/// deliberately not indexed out of `FRAME_STATS_ABSENT_LABELS`, where the same
/// string carries the opposite requirement.
const PREVIEW_RENDER_LABEL: &str = "prev.render";

/// The ceiling assertion 12 holds the summed `prev.render` count to.
///
/// **MEASURED at both ends.** Three things move the source's `changedtick` here, and
/// nothing else does: the cold open, step 6's thirteen-key marker burst, and step 9's
/// sixty-key [`PREVIEW_CAP_FILLER`] burst. Coalesced, the whole run reads SEVEN or
/// EIGHT — 7, 7 and 8 over three runs, broken down per leg in
/// [`PREVIEW_CAP_RENDER_FLOOR`]. With the render pass called on every request,
/// uncoalesced — the per-wake render, and the 15.6 % of wall clock
/// `notes/wolf-gnome/frame-time-instrumentation.md` records — the same scenario reads
/// SIXTY-ONE.
///
/// Twenty sits between the two and excludes each end for its own reason. It is twelve
/// above the coalesced reading, which no plausible pacing closes: `wtype` running
/// slower than it asks for stretches step 9's burst and so ADDS cap renders, but at
/// one per `wolf_core::preview::coalescer::PREVIEW_MAX_STALENESS` that burst would have to last
/// some six seconds longer than the couple of seconds it does. And it is forty-one below the
/// uncoalesced reading, so no per-keystroke build can hide under it.
///
/// Deliberately NOT a ratio against the report's `keys=` counter: the scenario also
/// types two ~150-character `:call writefile(…)` lines, which bump no source tick and
/// would swamp any ratio.
///
/// Raise it only if a real COALESCED run exceeds it, and never to admit an
/// uncoalesced one — that single edit is what would turn this assertion off.
const PREVIEW_RENDER_BUDGET: u64 = 20;

/// The floor assertion 13 holds the same sum to: the count below which the
/// STALENESS CAP cannot have fired.
///
/// **MEASURED at both ends.** A capped run reads SEVEN or EIGHT — 7, 7 and 8 over
/// three runs: the cold open pays one, step 6's marker leg two, and step 9's sustained
/// burst four or five — its leading edge, two or three cap renders and the trailing
/// fire after its last key, read block by block out of the report. With the cap gone —
/// `delay` the trailing delay alone, the `min` against the cap's remainder dropped —
/// the same run reads FOUR, and step 9's burst pays one.
///
/// Six is what separates them, and the exclusion rests on an argument rather than on
/// this host's timing: with no cap, no burst in this scenario can pay more than its
/// leading edge and one trailing fire, so the whole run cannot exceed one for the open
/// plus two for the marker plus two for the sustained burst — five, whatever the
/// pacing does. Six refuses every reading a cap-less build can produce and still
/// leaves the capped reading a render of margin.
///
/// It carries [`PREVIEW_RENDER_BUDGET`]'s non-vacuity as well: a build that renders
/// nothing at all reads ZERO, and no ceiling refuses that. There is no second, weaker
/// floor beside this one — one number cannot honestly carry two derivations, and a
/// floor of six implies every weaker one.
///
/// **The margin here is one render, the thinnest in this smoke: green runs read 7, 7
/// and 8. If it ever flakes, lengthen [`PREVIEW_CAP_FILLER`] — never lower the
/// floor.** A longer burst buys margin honestly, at one more cap render per
/// `wolf_core::preview::coalescer::PREVIEW_MAX_STALENESS` of typing, and it moves the capped
/// reading alone. Lowering the floor moves it toward the five a cap-less run can
/// reach, and at five it stops separating the two readings at all — which is the
/// whole of the cap's end-to-end evidence, turned off by one character.
const PREVIEW_CAP_RENDER_FLOOR: u64 = 6;

/// The MARKDOWN-PREVIEW scenario, run as a single `sh -c` string inside `cage` (the
/// `PALETTE_SCENARIO` shape, with `STATUS_SCENARIO`'s `<C-w>v` split and
/// `BUFPICK_SCENARIO`'s `wait_file`): launch + poll, settle, open the OTHER file,
/// park the block cursor, `<C-w>v`, open the SOURCE in the new pane, drive Preview
/// through the palette, capture A, read the window list back, freeze the state database,
/// drive Edit Source through the palette, read the window list back again, type the
/// live marker into the source, hide the source behind the other file, capture B, and
/// then — with every pixel and every readback already on disk — type one SUSTAINED
/// burst into the source, which is what forces the coalescer's staleness cap.
///
/// ## The two budgets that are not settles
///
/// `PREVIEW_SETTLE` is measured FROM THE CALL, not from `LoadEvent::Started`, which fires
/// only once WebKit's WebProcess has spawned, so a `Started`-anchored figure hides part of a
/// cold open. Measured on the Linux gate worker, a cold preview open costs about a tenth of a
/// second call→`Finished`, and the value here is over an order of magnitude more.
/// Steady-state reloads have no such gap — the body swap itself takes milliseconds — but the
/// same budget is spent after the live edit, because what has to land there is a keystroke,
/// a notification, core's render, a wake and a JavaScript evaluation.
///
/// ## The live edit is PACED, and the pacing is load-bearing
///
/// Step 6 types the marker with `wtype -d "$TYPE_DELAY_MS"` rather than at `wtype`'s
/// default rate, because at the default rate the whole burst can land inside one
/// flush and be carried by a single LEADING-EDGE render — under which assertion 11
/// passes with the preview coalescer arming nothing at all. Paced below
/// [`PREVIEW_TRAILING_DELAY`], the `o` takes the leading edge, the marker's
/// characters coalesce, and only a fire after the last of them carries the complete
/// word onto the page. See [`PREVIEW_TYPE_DELAY_MS`] for the coupling and for the
/// guard that keeps it.
///
/// The premise underneath is `wtype`'s own: that `-d` spaces the key events it
/// synthesizes rather than merely delaying the first. It is not taken on trust —
/// assertion 12's uncoalesced red run measures it, at 61 renders against a green
/// run's 7 or 8. A burst that still arrived inside one flush could not produce that
/// number under any revert.
///
/// Step 9's burst runs at the same pace for a different property. There the pacing
/// has to hold for long enough that the trailing timer never elapses at all, which is
/// what leaves the staleness cap as the only thing that can render during it. See
/// [`PREVIEW_CAP_FILLER`].
///
/// ## Why the block cursor is parked in only ONE pane
///
/// The convention is to park it off every ASSERTED row. In the starting pane it is
/// parked the usual way (`o` then Escape), because that pane's heading is asserted in
/// capture A. The split pane needs no park at all: by capture time it is a PREVIEW
/// pane, and `draw_pane` skips the grid, the scrollbar and the cursor for one — so
/// there is no block to sit anywhere, and everything asserted in it is either web-view
/// pixels or the statusbar strip.
///
/// ## Exit codes
///
/// * `11` — the app died before it was ready for input (the shared convention). A
///   LAUNCH failure; nothing else in this smoke is about the preview.
/// * `14` — a window-list readback the captive Neovim was told to write never
///   appeared, so the leg it belongs to cannot be checked at all.
/// * `16` — no `wolf.sqlite` existed to freeze while the preview pane was live.
///   DISTINCT from "the persisted leaf is wrong", which exits 0 and fails an
///   assertion: this one means nothing was persisted at all.
const PREVIEW_SCENARIO: &str = r#"
set -eu

# SETTLE is the settle between steps; see SCENARIO.
WAIT_INTERVAL=0.2
SETTLE=1.0
# How many WAIT_INTERVAL polls to allow for a readback file.
FILE_TRIES=100
#
# PREVIEW_SETTLE -- budgeted FROM THE CALL, not from the web view's Started event.
# The live-edit swap has to carry a keystroke through a notification, core's render, a
# wake and a JS evaluation.
# See the doc comment above before trimming it.
PREVIEW_SETTLE=2.0
#
# TYPE_DELAY_MS -- how long wtype waits between the keystrokes of step 6's burst.
# It is NOT assigned here: it arrives from the Rust side (PREVIEW_TYPE_DELAY_MS),
# so the number lives in exactly one place and `set -eu` aborts the run if it fails
# to arrive rather than quietly typing at wtype's default rate.
#
# It is COUPLED to wolf_core::preview::coalescer::PREVIEW_TRAILING_DELAY and must
# stay BELOW it. Above it, every keystroke of the burst is its own leading edge,
# the trailing edge stops being what puts the marker on screen, and assertion 11
# goes back to passing over a coalescer that arms nothing. The guard
# preview_burst_delay_stays_below_the_coalescer_trailing_delay is what keeps the
# two in step; PREVIEW_TYPE_DELAY_MS carries the rest of the reasoning.

# Launch the real app in the background; remember its pid.
"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome markdown-preview smoke"

# Poll for a readback file the captive Neovim writes. Nothing downstream may read a
# file we merely hope is there. (The STATUS_SCENARIO body, verbatim.)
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
    echo "wolf-gnome markdown-preview smoke: readback file $f never appeared (or stayed empty)." >&2
    return 1
}

# --- Step 1: the OTHER file in the starting pane -----------------------------
#
# It stays in this pane for the whole first half, so capture A has an EDITOR pane
# beside the preview pane -- which is what makes "the preview replaced exactly one
# of the two panes" observable at all.
wtype -- ":e $PREVIEW_OTHER_FILE"
wtype -k Return
sleep "$SETTLE"

# Park the block cursor off row 0 of THIS pane: its heading is asserted in capture
# A, and the inverted block corrupts the cell it covers.
wtype -- o
wtype -k Escape
sleep "$SETTLE"

# --- Step 2: split, and open the SOURCE in the new pane ----------------------
#
# The `<C-w>v` CHORD, never a typed `:vsplit`: the init.lua keymap is what emits the
# wolf_layout Split intent the front-end binds a new pane from. A typed `:vsplit`
# reaches the same split through init.lua's routing, but the chord is the path a user
# takes and the one every sibling split smoke drives.
wtype -M ctrl -k w -m ctrl
wtype -k v
sleep "$SETTLE"

wtype -- ":e $PREVIEW_SOURCE_FILE"
wtype -k Return
sleep "$SETTLE"

# --- Step 3: drive PREVIEW through the command palette -----------------------
#
# Ctrl+Shift+P, the query, Enter. Preview has no accelerator row of its own -- the
# palette and the :WolfPreview Ex command are its only routes -- so this is also the
# only end-to-end exercise `shell::perform`'s UiAction::OpenPreview arm gets.
wtype -M ctrl -M shift -k p -m shift -m ctrl
sleep "$SETTLE"
wtype -- "$PREVIEW_QUERY"
sleep "$SETTLE"
wtype -k Return

# The COLD open budget: the blocking open_preview RPC, the wake that carries the
# wolf_windows notification, the lazily-created WebView's WebProcess spawn, core's
# render of the pushed body and the full load_html.
sleep "$PREVIEW_SETTLE"

# --- Step 4: capture A, with the preview pane live ---------------------------
grim "$OUT_PNG_BEFORE"

# --- The first readback: NEOVIM's own answer about what its windows hold -----
#
# Taken AFTER the capture on purpose: the typed command line is drawn by the cmdline
# strip, and capture A must carry the `:e` toast rather than this path. Joined with a
# COMMA rather than a space because a preview scratch's own name contains one (it is
# "Preview: <cwd-relative path>"), and split back on the comma by the Rust side, which
# sorts before comparing -- so the assertion is on the SET of buffers and does not
# depend on which side of the split nvim put the new window.
wtype -- ":call writefile([join(map(tabpagebuflist(), {_, b -> fnamemodify(bufname(b), ':t')}), ',')], '$PREVIEW_READBACK_A')"
wtype -k Return
wait_file "$PREVIEW_READBACK_A" || exit 14

# --- Freeze the persisted layout while the preview pane is still live --------
#
# Persistence runs on every render wake, so the live window state is rewritten as soon
# as the Edit leg below lands -- at which point BOTH panes name the source and the
# editor-pane half of the assertion would prove nothing. Copying here is what pins the
# one moment where the two panes differ. The app is live, so a write may be in flight:
# SQLite's replay of the copied -wal drops a transaction that has no commit frame yet,
# so the copy holds the last committed window state rather than a torn one.
if ! freeze_state "$PREVIEW_STATE_SRC" "$PREVIEW_STATE_COPY"; then
    echo "wolf-gnome markdown-preview smoke: no wolf.sqlite in $PREVIEW_STATE_SRC." >&2
    echo "  Nothing was persisted at all, so this is not the preview flag: suspect" >&2
    echo "  open_state_store resolving no directory, or WOLF_STATE_DIR not reaching" >&2
    echo "  the app." >&2
    exit 16
fi

# --- Step 5: drive EDIT IN ANOTHER PANE through the same palette -------------
#
# The active pane IS the preview, with the other file's pane on its left, so the shell
# targets that pane: `edit_in_other` binds the source into it over the other file, moves
# focus there and leaves the preview standing. That puts the source in a window the next
# step can type into WITHOUT losing the preview the rest of this scenario observes —
# which the in-place `edit_source` would replace. Step 7's `:e` lands in that same pane.
wtype -M ctrl -M shift -k p -m shift -m ctrl
sleep "$SETTLE"
wtype -- "$EDIT_QUERY"
sleep "$SETTLE"
wtype -k Return
sleep "$SETTLE"

# The second readback, same shape as the first.
wtype -- ":call writefile([join(map(tabpagebuflist(), {_, b -> fnamemodify(bufname(b), ':t')}), ',')], '$PREVIEW_READBACK_B')"
wtype -k Return
wait_file "$PREVIEW_READBACK_B" || exit 14

# --- Step 6: the LIVE EDIT ---------------------------------------------------
#
# `G` to the last line, `o` to open one below it, then the marker. This is the ONLY
# step that reaches the body-swap branch: the first load into a view goes through
# load_html, and a payload encoded once instead of twice throws inside JSON.parse
# and leaves the previous document on screen.
#
# The marker is typed at TYPE_DELAY_MS per key rather than at wtype's default rate,
# and that pacing is load-bearing: unpaced, the whole burst can land inside one
# flush and be carried by a single leading-edge render, so this step would prove
# nothing about the coalescer's trailing edge. See the doc comment above.
wtype -- G
wtype -d "$TYPE_DELAY_MS" -- "o$PREVIEW_LIVE_MARKER"
wtype -k Escape
sleep "$PREVIEW_SETTLE"

# --- Step 7: take the source's RAW text back off the screen ------------------
#
# The marker was typed into a pane nvim is drawing, so without this the capture would
# carry it twice and an OCR hit would prove nothing about the web view. Opening the
# other file over it leaves the marker readable in exactly one place. The source
# buffer stays loaded and modified (nvim's 'hidden' default), so the preview keeps
# rendering from it.
wtype -- ":e $PREVIEW_OTHER_FILE"
wtype -k Return
sleep "$SETTLE"

# --- Step 8: capture B, with the swapped document live -----------------------
grim "$OUT_PNG"

# --- Step 9: a SUSTAINED burst, to force the STALENESS CAP -------------------
#
# It lands here and nowhere else. Everything read from a pixel is already on disk --
# both captures taken, both readbacks written, the state frozen back at step 4 --
# so a burst at this point can perturb no assertion above it. Beside the marker it
# would land inside an OCR'd capture instead, which is why it is not there.
#
# What it forces: PREVIEW_CAP_FILLER is sixty keys, and at TYPE_DELAY_MS that is
# roughly 2.4 seconds of CONTINUOUS typing. The trailing timer never elapses inside
# a burst that long -- every arm is superseded by the next keystroke -- so every
# render during it is a CAP render, one per the coalescer's maximum staleness.
# Without the cap the same burst can pay at most its leading edge and the trailing
# fire after its last key, and measured it pays ONE; with the cap it pays FOUR. That
# gap is what assertion 13 reads, and the marker leg cannot produce it: thirteen keys
# is one trailing delay's worth of typing, which a leading edge and a trailing fire
# already carry.
#
# Re-opening the source is a WINDOW SWITCH, not an edit. The buffer is still loaded
# and modified, `:e` on an already-loaded buffer does not re-read it from disk, and
# the preview's reload is keyed on the source's changedtick -- so the switch itself
# renders nothing. That is the same premise step 7 rests on, in the other direction.
wtype -- ":e $PREVIEW_SOURCE_FILE"
wtype -k Return
sleep "$SETTLE"

wtype -- G
wtype -- o
wtype -d "$TYPE_DELAY_MS" -- "$PREVIEW_CAP_FILLER"
wtype -k Escape

# At least PREVIEW_SETTLE, so the burst's own trailing fire has certainly landed
# before the report below is flushed: a render that has not happened yet is a render
# assertion 13 cannot count.
sleep "$PREVIEW_SETTLE"

# --- Step 10: force out the frame-stats report covering both bursts ----------
#
# The instrument arms no timer: a report is emitted from the LAST statement of the
# drain-loop body, so it rides a wake. With the app idle after the capture, the
# interval holding the burst's renders would be carried by the next wake -- and the
# teardown below signals the app, so flush_final never runs and that interval would
# never be written at all. Assertion 12 would then read a file missing exactly the
# rows it exists to count.
#
# The sleep exceeds WOLF_FRAME_STATS_INTERVAL (set on the Rust side) so the boundary
# has certainly passed, then a NORMAL-MODE Escape supplies the wake. Escape is the
# cheapest wake there is and the only key that can be pressed here safely: it edits
# no buffer, moves no cursor and draws no message, so it can satisfy nothing else in
# this smoke -- and both captures are already on disk in any case.
sleep 1.2
wtype -k Escape
sleep 0.3

# Best-effort teardown: the app may already be gone.
set +e
kill "$app_pid" 2>/dev/null
wait "$app_pid" 2>/dev/null
exit 0
"#;

// Unsaved-buffer preview smoke: a scenario of its own, so one exit code never covers two features
// and the calibrated captures of `NEWBUF_SCENARIO` and `PREVIEW_SCENARIO` stay put.

/// Unsaved-preview smoke: the file opened OVER the untitled buffer's pane just before
/// the capture, so the marker's raw text is off screen and an OCR hit can only have
/// come from the web view.
///
/// [`PREVIEW_SCENARIO`] step 7's proven move. The untitled buffer stays loaded and
/// modified under nvim's `hidden` default, so the preview keeps rendering from it.
pub(crate) const UNSAVED_COVER_FILE: &str = "uncov.md";

/// Heading written into [`UNSAVED_COVER_FILE`]; lowercased it contains
/// [`UNSAVED_OCR_COVER`]. Deliberately UNLIKE the filename, so neither the sidebar row
/// nor nvim's `:e` toast — both of which spell `uncov.md` — can satisfy the assertion
/// that reads it.
pub(crate) const UNSAVED_COVER_HEADING: &str = "# ZZCOVERSIERRA";

/// Lowercased substring OCR MUST find: the EDITOR pane's own file, drawn by this
/// crate's painter.
///
/// Two jobs, and the second is what licenses the marker assertion: the window was
/// painting when `grim` ran, and the `:e` really landed — so the untitled buffer's raw
/// text is no longer in any pane and only WebKit can be drawing it.
pub(crate) const UNSAVED_OCR_COVER: &str = "zzcoversierra";

/// Typed as an `h1` into the never-saved Ctrl+Shift+N buffer.
///
/// An `h1` for the reason [`PREVIEW_SOURCE_HEADING`] gives: `wolf_core`'s preview
/// stylesheet sets `body` to 16 px and `h1` to 32 px, and this term has to survive
/// `tesseract` at whatever size WebKit rasterizes it.
pub(crate) const UNSAVED_MARKER: &str = "# ZZUNSAVEDROMEO";

/// Lowercased substring OCR MUST find: [`UNSAVED_MARKER`] as the web view rendered it.
///
/// The buffer it was typed into was NEVER WRITTEN TO DISK, so no file on the filesystem
/// carries this word, no sidebar row can spell it, and by capture time no editor pane
/// is showing it either.
pub(crate) const UNSAVED_OCR_MARKER: &str = "zzunsavedromeo";

/// The name `runtime/nvim/init.lua`'s `_G.wolf_new_untitled` gives the Ctrl+Shift+N
/// buffer, as the readback's `fnamemodify(bufname(b), ':t')` reports it.
///
/// **`Untitled 2.md`, not `Untitled.md`**, and the difference is the naming rule rather
/// than an off-by-one: index 1 is un-numbered, so the VimEnter autocmd has already
/// named the STARTUP buffer `Untitled.md`, and the next free name collides up the
/// sequence. MEASURED under `cage` on 2026-08-06 in a fresh temp cwd:
/// `nvim_buf_get_name` answered `…/project/Untitled 2.md` with `filetype=markdown`, and
/// the preview bound as `Preview: Untitled 2.md`.
///
/// The fresh cwd is load-bearing for that measurement: the collision check also
/// consults on-disk files and swap files, so a reused directory holding a stale
/// `Untitled.md` swap would push the name further along the sequence. Every smoke gets
/// one from [`make_temp_cwd`].
pub(crate) const UNSAVED_BUFFER_NAME: &str = "Untitled 2.md";

/// Name of the file the captive Neovim writes its window/buffer list into.
pub(crate) const UNSAVED_READBACK_NAME: &str = "unwins.txt";

/// The UNSAVED-BUFFER PREVIEW scenario, run as a single `sh -c` string inside `cage`
/// (`NEWBUF_SCENARIO`'s shape with [`PREVIEW_SCENARIO`]'s palette leg, its
/// `wait_file` and its step 7).
///
/// Launch and poll; Ctrl+Shift+N; type the marker as an `h1` and Escape; drive Preview
/// through the palette; read the window list back; move to the SOURCE pane and open
/// the cover file over it; capture.
///
/// ## Why there is a focus move before the `:e`
///
/// `wolf_preview_in_other` splits, binds the preview into the NEW (right) window and
/// hands focus back to the source, so the current window after the Preview leg is
/// already the original pane, the one the cover file must land in. `<C-w>h` is a
/// guard: should focus ever land on the preview, a `:e` typed there would replace the
/// preview scratch itself and the smoke would be capturing an ordinary editor pane.
///
/// ## Exit codes
///
/// * `11` — the app died before it was ready for input (the shared convention).
/// * `14` — the window-list readback never appeared, so the Preview leg cannot be
///   checked at all.
const UNSAVED_PREVIEW_SCENARIO: &str = r#"
set -eu

# SETTLE is the settle between steps; see SCENARIO.
WAIT_INTERVAL=0.2
SETTLE=1.0
# How many WAIT_INTERVAL polls to allow for a readback file.
FILE_TRIES=100
# PREVIEW_SETTLE -- budgeted FROM THE CALL, not from the web view's Started event.
# PREVIEW_SCENARIO's doc comment carries the measurement behind it.
PREVIEW_SETTLE=2.0

# Launch the real app in the background; remember its pid.
"$WOLF_BIN" &
app_pid=$!
wait_ready "$app_pid" 11 "wolf-gnome unsaved-preview smoke"

# Poll for a readback file the captive Neovim writes. (The PREVIEW_SCENARIO body,
# verbatim.)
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
    echo "wolf-gnome unsaved-preview smoke: readback file $f never appeared (or stayed empty)." >&2
    return 1
}

# --- Step 1: a brand new, NEVER-SAVED buffer ---------------------------------
#
# Ctrl+Shift+N -> win.new-buffer -> InputEvent::NewBuffer -> _G.wolf_new_untitled,
# which does :enew AND names the buffer "Untitled N.md" with filetype=markdown --
# without ever writing it to disk. The name is what the preview gate and the base URI
# both need; a plain :enew leaves the buffer nameless and non-markdown.
wtype -M ctrl -M shift -k n -m shift -m ctrl
sleep "$SETTLE"

# --- Step 2: type the marker as an h1, then leave insert mode ----------------
wtype -- "i$UNSAVED_MARKER"
wtype -k Escape
sleep "$SETTLE"

# --- Step 3: drive PREVIEW IN ANOTHER PANE through the command palette --------
#
# Ctrl+Shift+P, the query, Enter on the only matching row. The OTHER-PANE command and
# not plain Preview: this window has ONE pane, and the in-place Preview would bind the
# scratch into it and leave the untitled buffer displayed nowhere -- so step 4's
# two-window readback could not hold. Neither command has an accelerator row of its
# own; the palette and the :Wolf* Ex commands are their only routes.
wtype -M ctrl -M shift -k p -m shift -m ctrl
sleep "$SETTLE"
wtype -- "$PREVIEW_OTHER_PANE_QUERY"
sleep "$SETTLE"
wtype -k Return
sleep "$PREVIEW_SETTLE"

# --- Step 4: NEOVIM's own answer about what its windows hold -----------------
#
# Joined with a COMMA rather than a space, because both names contain one: the preview
# scratch is "Preview: <path>" and the untitled buffer is "Untitled N.md".
wtype -- ":call writefile([join(map(tabpagebuflist(), {_, b -> fnamemodify(bufname(b), ':t')}), ',')], '$UNSAVED_READBACK')"
wtype -k Return
wait_file "$UNSAVED_READBACK" || exit 14

# --- Step 5: move to the SOURCE pane -----------------------------------------
#
# The Preview leg hands focus back to the source; this guards the :e below against
# focus on the preview, where it would replace the preview scratch itself.
wtype -M ctrl -k w -m ctrl
wtype -k h
sleep "$SETTLE"

# --- Step 6: take the marker's RAW text off the screen -----------------------
#
# The marker was typed into a pane nvim is drawing, so without this the capture would
# carry it twice and an OCR hit would prove nothing about the web view. The untitled
# buffer stays loaded and MODIFIED under nvim's 'hidden' default, so the preview keeps
# rendering from it.
wtype -- ":e $UNSAVED_COVER_FILE"
wtype -k Return
sleep "$SETTLE"

# Park the block cursor off row 0 of this pane: its heading is asserted, and the
# inverted block corrupts the cell it covers.
wtype -- o
wtype -k Escape
sleep "$SETTLE"

# --- Step 7: capture, with the preview of a never-saved buffer live ----------
grim "$OUT_PNG"

# Best-effort teardown: the app may already be gone.
set +e
kill "$app_pid" 2>/dev/null
wait "$app_pid" 2>/dev/null
exit 0
"#;

/// A Markdown preview pane RENDERS its source, names it in its statusbar, persists
/// as a preview leaf, updates LIVE as the source is typed into, and hands the source
/// back to the other pane when Edit Source is run.
///
/// ## What it covers that no other smoke does
///
/// The whole preview path, and nothing else in this repository touches any of it:
/// `shell::perform`'s `OpenPreview` / `EditSource` arms and the two blocking RPCs
/// beneath them, `preview_ui`'s two placement seams carried out by a real Neovim,
/// `pane_view`'s lazily-created `webkit6::WebView` inside the per-pane overlay host,
/// the `previews` × `markdown_ticks` join that decides a reload, the JSON body swap
/// that performs one, the preview-only statusbar built from `preview_ui::preview_status`,
/// and the preview kind core's `captured_tab` saves per pane. Measured before this smoke existed:
/// with `AppShell::open_preview` neutered by an early `return`, the whole workspace
/// stayed green.
///
/// Preview and Edit Source have no `actions::ACTION_TABLE` row, so the command
/// palette and the `:WolfPreview` / `:WolfEdit` Ex commands are their only routes —
/// which is why both legs go through the palette.
///
/// ## The premises, and where each is measured
///
/// **The placement is `active`.** Two panes, an editor active, no other preview, so
/// `wolf_open_preview` replaces the source pane's buffer and the source's raw text is
/// drawn NOWHERE. That is what makes assertion 6 a statement about WebKit's pixels
/// rather than about nvim's. It is not assumed: assertions 5 and 8 both fail if a
/// third pane appeared instead. Assertion 5 is ordered AHEAD of the two OCR assertions for
/// exactly that reason — the premise is established before it is used.
///
/// **Each palette query ranks the row it names FIRST.** Pinned in the fast suite by
/// `palette::tests::palette_rows_for_the_preview_smoke_rank_the_named_command_first`,
/// which also pins that the two rows still carry the ids assertion 3 reads back, and
/// which states an MRU state that would invert `prv`. A screenshot cannot rank
/// palette rows — the overlay is closed before `grim` fires.
///
/// **The live edit takes the SWAP branch, not `load_html`.** The first body into a
/// view is a full load; a later body for the same source is swapped in place
/// (`preview_ui::document_update`). Every page of a theme carries the head `preview_head` builds
/// once for it, and the smoke's pane stays in Traditional, which is the premise that branch
/// rests on.
///
/// ## Assertions, classified
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | `status.success()` | precondition — the scenario ran to completion |
/// | 2 | both captures present | precondition — `grim` produced two images |
/// | 3 | the command MRU holds both [`PREVIEW_MRU_KEYS`] | precondition — both palette rows were ACTIVATED (`record` runs before the dispatch) |
/// | 4 | capture A carries [`PREVIEW_OCR_OTHER`] | precondition — the window is drawing, and the preview took over exactly ONE of the two panes |
/// | 5 | readback A is `{Preview: <source>, <other>}` | **discriminator** — Neovim really bound a preview scratch, of the right source, in one of two windows |
/// | 6 | capture A carries [`PREVIEW_OCR_BODY`] | **discriminator** — the web view rendered the document |
/// | 7 | capture A carries [`PREVIEW_OCR_STATUS`] | **discriminator** — a preview pane's statusbar comes from `preview_ui::preview_status` |
/// | 8 | the frozen save's two panes | **discriminator** — core's `captured_tab` persists the per-pane preview kind, against the SOURCE path |
/// | 9 | readback B is `{Preview: <source>, <source>}` | **discriminator** — Edit-in-another-pane bound the source into the OTHER pane, over the other file, WITHOUT replacing the preview or splitting |
/// | 10 | capture B carries [`PREVIEW_OCR_BODY`] | precondition — the preview still shows its document after the Edit leg, so a red assertion 11 is about the body swap and not a blank or lost pane |
/// | 11 | capture B carries [`PREVIEW_OCR_LIVE`] | **discriminator** — the LIVE EDIT reached the DOM through the JSON body swap |
/// | 12 | the summed `prev.render` count in this run's own frame-stats report is at most [`PREVIEW_RENDER_BUDGET`] | **discriminator** — the bursts were COALESCED: the whole scenario applied a handful of pushed bodies rather than one per keystroke |
/// | 13 | the same sum is at least [`PREVIEW_CAP_RENDER_FLOOR`] | **discriminator** — the STALENESS CAP fired: step 9's ~2.4-second burst rendered several times DURING the typing, not only at its ends. Also row 12's non-vacuity half, since a build that renders nothing reads zero and no ceiling refuses that |
///
/// Assertion 11 is the highest-value assertion of the set and the reason the scenario
/// has a second half at all: it is the ONLY one that reaches the body-swap branch, and
/// the single-encoding bug it guards shipped green past every other check here.
///
/// Assertions 12 and 13 are the only ones that read a NUMBER rather than a page, and
/// the only evidence anywhere that the render is coalesced rather than merely
/// correct. They are two ends of ONE band around ONE sum, far enough apart that
/// neither `wtype`'s real pacing nor a stray wake decides either: 12 excludes a
/// per-keystroke render and 13 excludes a coalescer with no staleness cap. A green
/// run sits at 7 or 8 between them, against 61 for the first regression and 4 for the
/// second. Both bounds are measured at both ends, and each constant's doc carries its
/// own readings and what they exclude.
#[test]
fn preview_pane_renders_and_edit_source_returns_under_cage() {
    const SMOKE: &str = "preview_pane_renders_and_edit_source_returns_under_cage";

    let runtime_dir = require_smoke_env();

    // Locate the freshly built binary under test.
    let bin = env!("CARGO_BIN_EXE_wolf-gnome");

    // The source's paragraph is density inside the web view, which the sidebar fillers cannot reach.
    let cwd = make_temp_cwd();
    let source_body = format!("{PREVIEW_SOURCE_HEADING}\n\n{PREVIEW_SOURCE_PARAGRAPH}");
    write_relaunch_fixtures(
        SMOKE,
        &cwd,
        &[
            (PREVIEW_SOURCE_FILE, source_body.as_str()),
            (PREVIEW_OTHER_FILE, PREVIEW_OTHER_HEADING),
        ],
    );

    // The state dir `cage_command` hands the app as WOLF_STATE_DIR — the same one the
    // scenario freezes a copy of and the same one the command MRU lands in.
    let smoke_state = smoke_state_dir(&cwd);

    let frozen = frozen_state_dir(&runtime_dir, "wolf_gnome_preview_state", SMOKE);
    let frozen_state_file = frozen.join(STATE_DB_NAME);

    let readback_a = cwd.join(PREVIEW_READBACK_A_NAME);
    let readback_b = cwd.join(PREVIEW_READBACK_B_NAME);
    let out_png_before = runtime_dir.join("wolf_gnome_preview_open_smoke.png");
    let out_png = runtime_dir.join("wolf_gnome_preview_live_smoke.png");
    // Assertions 12 and 13's evidence: the report the running app appends to, in this
    // smoke's own fresh runtime directory, so no earlier run's renders are in it.
    let stats_path = runtime_dir.join(PREVIEW_FRAME_STATS_FILE_NAME);
    for path in [&readback_a, &readback_b, &out_png_before, &out_png] {
        clear_evidence(path, SMOKE);
    }

    let status = cage_command(PREVIEW_SCENARIO, &cwd, &runtime_dir)
        .env("WOLF_BIN", bin)
        .env("OUT_PNG_BEFORE", &out_png_before)
        .env("OUT_PNG", &out_png)
        .env("PREVIEW_SOURCE_FILE", PREVIEW_SOURCE_FILE)
        .env("PREVIEW_OTHER_FILE", PREVIEW_OTHER_FILE)
        .env("PREVIEW_QUERY", PREVIEW_QUERY)
        .env("EDIT_QUERY", EDIT_QUERY)
        .env("PREVIEW_LIVE_MARKER", PREVIEW_LIVE_MARKER)
        // The scenario does not assign it, so `set -u` aborts rather than typing at wtype's default rate,
        // which would disarm assertion 11 and shorten step 9's burst below the staleness cap.
        .env("TYPE_DELAY_MS", PREVIEW_TYPE_DELAY_MS.to_string())
        .env("PREVIEW_CAP_FILLER", PREVIEW_CAP_FILLER)
        .env("PREVIEW_READBACK_A", &readback_a)
        .env("PREVIEW_READBACK_B", &readback_b)
        .env("PREVIEW_STATE_SRC", &smoke_state)
        .env("PREVIEW_STATE_COPY", &frozen)
        // For assertion 12 alone, which sums across reports, so sharing the frame-stats interval is safe.
        .env("WOLF_FRAME_STATS", "1")
        .env("WOLF_FRAME_STATS_INTERVAL", FRAME_STATS_INTERVAL_SECS)
        .env("WOLF_FRAME_STATS_FILE", &stats_path)
        .status()
        .expect("failed to spawn `cage` for the headless markdown-preview smoke scenario");

    // --- Assertion 1 (precondition): the scenario ran to completion -----------
    assert!(
        status.success(),
        "{SMOKE}: the cage markdown-preview scenario exited unsuccessfully ({status}). Exit 11: \
         the app died before it was ready for input — a LAUNCH failure, and nothing below is about \
         the preview. Exit 14: a window-list readback never appeared, so the captive Neovim never \
         ran the typed Ex command. Exit 16: the app had created no wolf.sqlite while the \
         preview pane was live, so it opened no state store, which is upstream of the preview \
         flag. Otherwise wtype, grim or cp failed. Note this assertion says nothing about \
         whether a preview ever opened: the scenario exits 0 whatever the palette did. Captures \
         expected at {} and {}.",
        out_png_before.display(),
        out_png.display()
    );

    // --- Assertion 2 (precondition): both captures exist ----------------------
    assert_png_present(SMOKE, &out_png_before);
    assert_png_present(SMOKE, &out_png);

    // Assertion 3 (precondition): both palette rows were activated. `palette::activate_row` records
    // the key before dispatch, and every assertion below rests on it.
    let recent = CommandMru::open(&smoke_state).recent();
    for key in PREVIEW_MRU_KEYS {
        assert!(
            recent.iter().any(|k| k == key),
            "{SMOKE}: the command MRU at {} does not hold {key:?}; it holds {recent:?}. Both \
             palette rows must have been activated — {PREVIEW_QUERY:?} for `preview` and \
             {EDIT_QUERY:?} for `edit_in_other_pane`. An EMPTY list means neither palette ever opened or Enter \
             activated nothing; a list holding ONE of the two names which leg failed; a list \
             holding some OTHER id means a query matched a row it does not name, which \
             `palette::tests::palette_rows_for_the_preview_smoke_rank_the_named_command_first` \
             would also have caught in the fast suite.",
            smoke_state.join("wolf.sqlite").display()
        );
    }

    let ocr_before = ocr_to_lowercase(&out_png_before);

    // Assertion 4 (precondition): the window was painting and the preview replaced one of two panes, so
    // assertion 6 cannot fail ambiguously between "no preview" and "no window".
    assert!(
        ocr_before.contains(PREVIEW_OCR_OTHER),
        "{SMOKE}: capture A did not contain {PREVIEW_OCR_OTHER:?} — the heading of \
         {PREVIEW_OTHER_FILE}, which the EDITOR pane held throughout the first half. The likely \
         causes, in order: (a) the app was not drawing at all when grim fired; (b) the `<C-w>v` \
         chord never split, so there is one pane and the preview replaced the only file on screen; \
         (c) the preview opened into the wrong pane. Note the fixture's NAME does not contain this \
         term, so a sidebar row cannot satisfy it — only the rendered buffer can. PNG kept at {}. \
         OCR output was:\n{ocr_before}",
        out_png_before.display()
    );

    // Assertion 5: Neovim's own window buffer names. Read before the OCR assertions,
    // because it establishes assertion 6's premise that the source text is off screen.
    let want_open = {
        let mut want = vec![
            format!("{PREVIEW_READBACK_PREFIX}{PREVIEW_SOURCE_FILE}"),
            PREVIEW_OTHER_FILE.to_string(),
        ];
        want.sort();
        want
    };
    let got_open = read_window_buffer_names(&readback_a, SMOKE);
    assert_eq!(
        got_open, want_open,
        "{SMOKE}: after the Preview leg the captive Neovim's windows hold {got_open:?}, not \
         {want_open:?} (both sorted, so window order is not the subject). {PREVIEW_SOURCE_FILE:?} \
         in place of the preview scratch means NO preview was bound — the palette dispatched \
         nothing, or `shell::perform` has no `OpenPreview` arm. THREE entries mean the placement \
         split a new pane instead of replacing the active one, which would also leave the source \
         on screen and make assertion 6 below vacuous. A preview scratch naming a DIFFERENT file \
         means the wrong buffer was previewed."
    );

    // Assertion 6: the in-place placement leaves the source in no pane and `pvsrc.md`
    // lacks the word, so only WebKit can draw it, given assertion 5.
    assert!(
        ocr_before.contains(PREVIEW_OCR_BODY),
        "{SMOKE}: capture A did not contain {PREVIEW_OCR_BODY:?} — the rendered heading of \
         {PREVIEW_SOURCE_FILE}, which after an `active` placement only the WEB VIEW can draw. The \
         likely causes, in order: (a) no `load_preview_document` ran, so the view holds \
         `about:blank`; (b) the view was never created, or was created and then unparented by a \
         pane-tree rebuild; (c) core pushed no body for the source, so the pane had no page to \
         load; (d) WebKit drew the document \
         but tesseract misread it at the stylesheet's 32 px h1 — check the retained PNG BEFORE \
         touching the assertion, and if the web view's glyphs are the problem, lowercase the \
         fixture heading rather than weakening this. Assertion 5 above answers the same question \
         without pixels and is the first thing to read beside this one. PNG kept at {}. OCR output \
         was:\n{ocr_before}",
        out_png_before.display()
    );

    // Assertion 7: `pane_status` answers `[No Name]` for a preview, so only
    // `preview_status` draws this word. The query is `prv`, so an open palette cannot satisfy it.
    assert!(
        ocr_before.contains(PREVIEW_OCR_STATUS),
        "{SMOKE}: capture A did not contain {PREVIEW_OCR_STATUS:?}, so no pane's statusbar named \
         itself a preview. The likely causes, in order: (a) `refresh_pane_state` took \
         `core.pane_status` for the preview pane, which answers `[No Name]`; (b) the pane was \
         never recognised as a preview at all, in which case assertion 6 above is red too and THAT \
         is the finding; (c) the strip drew the text but tesseract misread it — the sibling \
         per-pane statusbar smoke reads strip text at this same font size, so suspect this last. \
         PNG kept at {}. OCR output was:\n{ocr_before}",
        out_png_before.display()
    );

    // Assertion 8: read from the frozen copy; the live state is rewritten on every
    // wake and, after the Edit leg, both panes name the source.
    let saved = frozen_window_state(&frozen, SMOKE, "the save frozen while the preview was live");
    let window = saved.windows.first().unwrap_or_else(|| {
        panic!(
            "{SMOKE}: the frozen window state carries NO windows at all, so nothing was \
             persisted. File: {}",
            frozen_state_file.display()
        )
    });
    let tab = window.tabs.first().unwrap_or_else(|| {
        panic!(
            "{SMOKE}: the persisted window carries NO tabs. `state_seam::window_entry` \
             contributes no window without a tab. File: {}",
            frozen_state_file.display()
        )
    });
    match &tab.content.root {
        Some(Node::Layout(Layout {
            orientation,
            children,
            ..
        })) => {
            assert_eq!(
                *orientation,
                PaneOrientation::Vertical,
                "{SMOKE}: the frozen state persisted a {orientation:?} layout for a `<C-w>v`, which \
                 divides WIDTH and must persist as Vertical. File: {}",
                frozen_state_file.display()
            );
            // Compared as a set: which side holds which pane is the divider smoke's subject, not this one's.
            let mut got: Vec<(Option<&str>, Option<bool>)> = children
                .iter()
                .map(|child| (leaf_tail(child), leaf_preview(child)))
                .collect();
            got.sort();
            let mut want = vec![
                (Some(PREVIEW_OTHER_FILE), Some(false)),
                (Some(PREVIEW_SOURCE_FILE), Some(true)),
            ];
            want.sort();
            assert_eq!(
                got,
                want,
                "{SMOKE}: the frozen state persisted panes {got:?}, not {want:?} (each entry is \
                 `(file name, preview kind)`, sorted). `Some(false)` on BOTH is a stubbed flag \
                 — core's `captured_tab` writing every leaf as an edit pane, so a \
                 preview pane is saved as kind `edit`, restored with `:edit`, and the next launch \
                 reopens the SOURCE where the preview was. A `None` NAME on the preview pane \
                 means `preview_status`'s `abs_path` came back empty or relativized, which the \
                 restore cannot open, since it opens a pane's path as saved. THREE entries mean \
                 the placement split a third pane. The \
                 comparison is on the file NAME rather than the whole path because /tmp may \
                 resolve through a symlink. File: {}",
                frozen_state_file.display()
            );
        }
        other => panic!(
            "{SMOKE}: the frozen state persisted `root: {other:?}` for two side-by-side panes, \
             not a two-child Vertical layout. A `None` means the tab was saved as an empty tab. A \
             lone pane means the split never reached the pane tree at all, or core refused \
             every capture and kept writing its last good tab — which implicates \
             `captured_tab`'s contents, which must resolve a preview leaf through `previews`, \
             since a preview window is not in `win_buffers`. File: {}",
            frozen_state_file.display()
        ),
    }

    // Assertion 9: the preview's left neighbour is the other file's pane, so
    // `edit_in_other` binds the source over the other file there; no third window appears.
    let want_edit = {
        let mut want = vec![
            format!("{PREVIEW_READBACK_PREFIX}{PREVIEW_SOURCE_FILE}"),
            PREVIEW_SOURCE_FILE.to_string(),
        ];
        want.sort();
        want
    };
    let got_edit = read_window_buffer_names(&readback_b, SMOKE);
    assert_eq!(
        got_edit, want_edit,
        "{SMOKE}: after the Edit-in-another-pane leg the captive Neovim's windows hold \
         {got_edit:?}, not {want_edit:?} (both sorted). THREE entries with {PREVIEW_OTHER_FILE:?} \
         among them mean the shell asked core to split (a target of 0) although the other file's \
         pane sat beside the preview, rather than reusing that pane. TWO entries with \
         {PREVIEW_OTHER_FILE:?} and the preview scratch mean the leg did nothing at all — check \
         `edit_press`'s preview gate and the shell's no-target refusal. TWO entries \
         `{{{PREVIEW_OTHER_FILE}, {PREVIEW_SOURCE_FILE}}}` mean the IN-PLACE `edit_source` ran \
         instead of `edit_in_other`: the source replaced the preview it was fired from, and \
         steps 6 onward have no preview left to observe — check `shell::perform`'s \
         `EditInOtherPane` arm and that {EDIT_QUERY:?} still selects the other-pane row."
    );

    let ocr_live = ocr_to_lowercase(&out_png);

    // Assertion 10 (precondition): the preview still shows its document. Green here with 11 red
    // is a frozen preview, the single-encoding signature; both red is a blank or lost view.
    assert!(
        ocr_live.contains(PREVIEW_OCR_BODY),
        "{SMOKE}: capture B did not contain {PREVIEW_OCR_BODY:?}, so the preview pane is not \
         showing its document at all any more — and assertion 11 below cannot be read, since a \
         blank pane fails it for a reason that has nothing to do with the body swap. The likely \
         causes: the pane stopped being a preview (Edit bound the source into it — but then \
         assertion 9 above is red and that is the finding), the Edit leg's relayout unparented \
         or blanked the view, or the swap replaced the body with nothing. PNG kept at {}. OCR \
         output was:\n{ocr_live}",
        out_png.display()
    );

    // Assertion 11: the only one reaching `preview_swap_payload`; step 7 covered the
    // marker's raw text, so it is on screen in one place only.
    assert!(
        ocr_live.contains(PREVIEW_OCR_LIVE),
        "{SMOKE}: capture B did not contain {PREVIEW_OCR_LIVE:?} — the marker typed into the \
         SOURCE buffer while the preview pane was live — although assertion 10 just proved the \
         preview is still rendering its document. That pair is the SINGLE-ENCODING signature: with \
         `preview_swap_payload` encoding once instead of twice, the JS literal's value is the HTML \
         itself, `JSON.parse` is handed `<` and throws `Unrecognized token '<'`, and the view \
         keeps showing the document it already had. Check the app's stderr for `preview body swap \
         failed`. The other candidates, in order: core pushed no body for the edit; or no reload \
         fired (the join of `previews` to the pushed bodies is keyed on the SOURCE bufnr, and \
         nothing on that path may be gated on `Snapshot::seq`). A swap that fell back to a full \
         `load_html` would still show the marker, so a MISSING marker is never that. PNG kept at {}. OCR output was:\n{ocr_live}",
        out_png.display()
    );

    // Assertion 12: the applied bodies' ceiling. 11 is green either way, so this
    // and 13 are the only measures of what the preview cost.
    let stats_text = std::fs::read_to_string(&stats_path).unwrap_or_else(|e| {
        panic!(
            "{SMOKE}: could not read the frame-stats report {}: {e}. `frame_metrics::install()` \
             opens it create/append as the FIRST statement of `app::run`, and the install header \
             is written the moment the flag is read — before any interval can elapse — so an \
             ABSENT file means the flag never reached the app (this smoke's `cage_command` is what \
             sets WOLF_FRAME_STATS and WOLF_FRAME_STATS_FILE) rather than that no render was \
             recorded. Note assertions 1 through 11 above passed, so the app ran and the preview \
             worked; this is about the instrument, not about the feature.",
            stats_path.display()
        )
    });
    let stats_blocks = parse_frame_stats_blocks(&stats_text, &stats_path, SMOKE);
    assert!(
        !stats_blocks.is_empty(),
        "{SMOKE}: the frame-stats report {} holds NO report blocks, so the counts below would be \
         summed over nothing and would read zero whatever the application did. A report is emitted \
         from the last statement of the drain-loop body and so rides a wake; step 10's normal-mode \
         Escape exists to supply one after the last burst. Its absence means either that no \
         interval ever closed (check WOLF_FRAME_STATS_INTERVAL, passed as \
         {FRAME_STATS_INTERVAL_SECS:?}) or that the flush key never reached the app. File \
         contents were:\n{stats_text}",
        stats_path.display()
    );

    let renders = sum_frame_stats_counts(&stats_blocks, PREVIEW_RENDER_LABEL, &stats_path, SMOKE);
    eprintln!(
        "{SMOKE} readings: {} report block(s); {PREVIEW_RENDER_LABEL} {renders} (budget \
         {PREVIEW_RENDER_BUDGET}, floor {PREVIEW_CAP_RENDER_FLOOR})",
        stats_blocks.len()
    );

    assert!(
        renders <= PREVIEW_RENDER_BUDGET,
        "{SMOKE}: the report at {} counts {renders} {PREVIEW_RENDER_LABEL:?} samples over \
         all {} report block(s), above the budget of {PREVIEW_RENDER_BUDGET}. Three things move \
         the source's `changedtick` in this scenario: the cold open, step 6's paced burst of \
         {PREVIEW_LIVE_MARKER:?}, and step 9's sixty-key sustained burst. Coalesced, this scenario \
         reads 7 or 8; a count around sixty is one render PER KEYSTROKE, which is the uncoalesced \
         per-wake render and the 15.6 % of wall clock \
         `notes/wolf-gnome/frame-time-instrumentation.md` records — measured at 61 under \
         exactly that revert. \
         Every assertion above stays green under it, so this and assertion 13 are the only things \
         in either suite that can see it. \
         Do NOT raise PREVIEW_RENDER_BUDGET to admit the reading: read its doc comment first, \
         which says which of the two directions is allowed. File contents were:\n{stats_text}",
        stats_path.display(),
        stats_blocks.len()
    );

    // Assertion 13: the staleness cap fired. Only step 9's long burst exercises it,
    // and the floor is also 12's non-vacuity half, since a build that renders nothing reads zero.
    assert!(
        renders >= PREVIEW_CAP_RENDER_FLOOR,
        "{SMOKE}: the report at {} counts {renders} {PREVIEW_RENDER_LABEL:?} sample(s) over all {} \
         report block(s), below the {PREVIEW_CAP_RENDER_FLOOR} a run whose staleness cap fires \
         cannot fall under. Step 9 types sixty keys at {PREVIEW_TYPE_DELAY_MS} ms — about 2.4 \
         seconds of unbroken typing, during which the trailing timer NEVER elapses, since every arm \
         is superseded by the next keystroke. So every render inside that burst is a cap render, \
         and measured it pays FOUR of them where a green run reads 7 or 8 in total. Classify the \
         reading: a count of four or five is the CAP GONE — `request` computing its delay as the \
         trailing delay alone, with the `min` against the cap's remainder dropped, which measured \
         reads exactly 4 — under which the burst pays only its ends, and a reader typing a long \
         paragraph watches a frozen preview until they pause. A count near ZERO is something far \
         coarser: no `prev.render` row at all, which `summarize`'s zero-count skip makes mean no \
         pushed body's read was timed. Check that the `Bucket::PrevRender` region still wraps the \
         read of a pushed body. Assertions 6 and 11 above passed, so documents DID reach the web \
         view. The unit test \
         `wolf_core::preview::coalescer::tests::the_delay_is_capped_by_the_staleness_deadline` \
         covers the same rule from values; this is its only end-to-end evidence. File contents were:\n\
         {stats_text}",
        stats_path.display(),
        stats_blocks.len()
    );
}

/// The live-edit burst is typed FASTER than the coalescer's trailing delay, so its
/// keystrokes really do coalesce.
///
/// ## What it closes
///
/// [`PREVIEW_TYPE_DELAY_MS`] and [`PREVIEW_TRAILING_DELAY`] live in different crates —
/// one is this smoke's typing pace, the other is core's render tuning — and
/// [`preview_pane_renders_and_edit_source_returns_under_cage`]'s assertion 11 only
/// reaches the trailing edge while the first sits below the second. Raise the pace
/// past the delay and every keystroke of the burst becomes its own LEADING edge: the
/// marker still reaches the page, the smoke still passes, and the assertion quietly
/// stops saying anything about the coalescing. That is the same shape as
/// `codehl_chroma_thresholds_are_separated` — a constant a thousand lines from the
/// assertion it can disarm, with nothing in a green run naming it.
///
/// ## Why it IMPORTS the crate's constant
///
/// This binary's usual discipline is to re-type a production constant rather than read
/// it, so an assertion cannot follow a renamed value silently. The discipline is
/// aimed at ASSERTED TERMS, and this is its opposite: the whole content of the check
/// is that the two numbers stay in a relation, so reading the real one is the point.
/// A re-typed copy would go stale exactly when the tuning moved, which is the moment
/// the guard exists for.
///
/// ## What it needs
///
/// NO environment: no compositor, no [`require_smoke_env`], no cage slot, no
/// subprocess. It runs in microseconds and still guards on a machine with no smoke
/// toolchain at all.
#[test]
fn preview_burst_delay_stays_below_the_coalescer_trailing_delay() {
    const GUARD: &str = "preview_burst_delay_stays_below_the_coalescer_trailing_delay";

    // Bound to locals because `clippy::assertions_on_constants` rejects a constant condition, and no
    // `#[allow]` may be added (see `codehl_chroma_thresholds_are_separated`).
    let burst_delay = Duration::from_millis(PREVIEW_TYPE_DELAY_MS);
    let trailing = PREVIEW_TRAILING_DELAY;
    assert!(
        burst_delay < trailing,
        "{GUARD}: the preview smoke types its live-edit burst {burst_delay:?} per key, which is \
         not below `wolf_core::preview::coalescer::PREVIEW_TRAILING_DELAY` ({trailing:?}). At that \
         pace each \
         keystroke arrives after the previous one's trailing fire has already run, so each is its \
         own LEADING edge and nothing coalesces. \
         `preview_pane_renders_and_edit_source_returns_under_cage` then stays green while its \
         assertion 11 proves only that a single render reached the DOM — the trailing edge stops \
         being what puts the marker on screen, and a coalescer that arms nothing stops \
         reddening anything. Restore the pace below the delay; do not widen this guard to admit \
         it, and if the coalescer's tuning is what moved, re-derive the pace from the new value."
    );
}

/// The preview of a NEVER-SAVED buffer renders, and its pane names the unsaved file.
///
/// ## What it proves that nothing else can
///
/// That the anonymous-buffer naming path and the preview path compose end to end. A
/// Ctrl+Shift+N buffer is not a nameless buffer: `runtime/nvim/init.lua`'s
/// `_G.wolf_new_untitled` gives it a real, absolute `Untitled N.md` name and a
/// `markdown` filetype WITHOUT ever writing it to disk. Both halves are load-bearing
/// and both are invisible to every other test here — `wolf_open_preview` returns 0
/// unless `vim.bo.filetype == "markdown"`, and `preview_ui::preview_press` gates on
/// `markdown_active`, so a plain `:enew` buffer never reaches a preview at all.
///
/// `new_untitled_buffer_replaces_open_file_under_cage` covers the naming and
/// [`preview_pane_renders_and_edit_source_returns_under_cage`] the preview, and
/// NEITHER covers the join: the first never opens a preview and the second only ever
/// previews a file that exists on disk.
///
/// ## Why this is its own scenario rather than a leg of one of those two
///
/// `NEWBUF_SCENARIO`'s assertions are about the new buffer replacing the old, and a
/// preview leg would move its calibrated capture. `PREVIEW_SCENARIO` is already the
/// longest scenario in this binary, with eleven assertions and a calibrated A/B pair.
/// Two independent features behind one exit code contradicts this binary's rule that
/// exit codes carry meaning.
///
/// ## The premises, and where each is measured
///
/// **The buffer is named `Untitled 2.md`, not `Untitled.md`.** Index 1 is un-numbered
/// and the `VimEnter` autocmd has already given it to the STARTUP buffer, so
/// Ctrl+Shift+N collides up the sequence. MEASURED under `cage` on 2026-08-06 in a
/// fresh temp cwd; see [`UNSAVED_BUFFER_NAME`] for why the freshness matters.
///
/// **The palette's `prvan` row is the one that runs.** [`PREVIEW_OTHER_PANE_QUERY`]
/// ranks `Preview in Another Pane` first, which the fast suite pins in
/// `palette::tests::palette_rows_for_the_preview_smoke_rank_the_named_command_first`.
///
/// ## Assertions, classified
///
/// | # | assertion | kind |
/// | --- | --- | --- |
/// | 1 | `status.success()` | precondition — the scenario ran to completion |
/// | 2 | the capture is present | precondition — `grim` produced an image |
/// | 3 | the readback is `{Preview: Untitled 2.md, Untitled 2.md}` | **discriminator** — the naming autocmd ran, the markdown filetype gate passed, and the preview BOUND, all three in one exact comparison |
/// | 4 | OCR carries [`UNSAVED_OCR_COVER`] | precondition — the window is drawing AND the `:e` landed, so the marker's raw text is off screen and only the web view can be drawing it |
/// | 5 | OCR carries [`UNSAVED_OCR_MARKER`] | **discriminator** — the web view rendered a document that exists ONLY in an unsaved buffer |
#[test]
fn preview_of_an_unsaved_buffer_renders_under_cage() {
    const SMOKE: &str = "preview_of_an_unsaved_buffer_renders_under_cage";

    let runtime_dir = require_smoke_env();

    let bin = env!("CARGO_BIN_EXE_wolf-gnome");

    let cwd = make_temp_cwd();
    write_relaunch_fixtures(SMOKE, &cwd, &[(UNSAVED_COVER_FILE, UNSAVED_COVER_HEADING)]);

    let readback = cwd.join(UNSAVED_READBACK_NAME);
    let out_png = runtime_dir.join("wolf_gnome_unsaved_preview_smoke.png");
    for path in [&readback, &out_png] {
        clear_evidence(path, SMOKE);
    }

    let status = cage_command(UNSAVED_PREVIEW_SCENARIO, &cwd, &runtime_dir)
        .env("WOLF_BIN", bin)
        .env("OUT_PNG", &out_png)
        .env("UNSAVED_MARKER", UNSAVED_MARKER)
        .env("UNSAVED_COVER_FILE", UNSAVED_COVER_FILE)
        .env("UNSAVED_READBACK", &readback)
        .env("PREVIEW_OTHER_PANE_QUERY", PREVIEW_OTHER_PANE_QUERY)
        .status()
        .expect("failed to spawn `cage` for the headless unsaved-buffer preview scenario");

    // --- Assertion 1 (precondition): the scenario ran to completion -----------
    assert!(
        status.success(),
        "{SMOKE}: the cage unsaved-buffer preview scenario exited unsuccessfully ({status}). Exit \
         11: the app died before it was ready for input — a LAUNCH failure, and nothing below is \
         about the preview. Exit 14: the window-list readback never appeared, so the captive \
         Neovim never ran the typed Ex command, which is a KEYBOARD failure rather than a preview \
         one. Otherwise wtype or grim failed. Note this assertion says nothing about whether a \
         preview ever opened: the scenario exits 0 whatever the palette did. Capture expected at \
         {}.",
        out_png.display()
    );

    // --- Assertion 2 (precondition): the capture exists -----------------------
    assert_png_present(SMOKE, &out_png);

    // Assertion 3: `Preview: Untitled 2.md` proves the naming autocmd ran, the filetype
    // gate passed and the scratch is in a window. Read before the OCR assertions it licenses.
    let want = {
        let mut want = vec![
            format!("{PREVIEW_READBACK_PREFIX}{UNSAVED_BUFFER_NAME}"),
            UNSAVED_BUFFER_NAME.to_string(),
        ];
        want.sort();
        want
    };
    let got = read_window_buffer_names(&readback, SMOKE);
    assert_eq!(
        got, want,
        "{SMOKE}: after the Preview leg the captive Neovim's windows hold {got:?}, not {want:?} \
         (both sorted, so window order is not the subject). A single entry with no \
         `{PREVIEW_READBACK_PREFIX}` row means the palette dispatched nothing: check that \
         {PREVIEW_OTHER_PANE_QUERY:?} still selects `Preview in Another Pane` (the fast suite \
         pins it) and that `shell::perform` still has its `PreviewInOtherPane` arm. A DIFFERENT `Untitled N.md` index \
         means the collision check found something in the temp cwd — a stale swap file or an \
         on-disk `Untitled.md` — which would make this a fixture problem rather than a preview \
         one; `make_temp_cwd` gives every run a fresh directory precisely so that cannot happen. \
         A SINGLE entry naming only the preview scratch means the IN-PLACE Preview ran instead \
         of the other-pane one, so the untitled buffer is displayed nowhere. Note a buffer the naming autocmd never named does not reach this assertion at all: an \
         unnamed buffer makes `fnamemodify(bufname(b), ':t')` the empty string, and \
         `read_window_buffer_names` panics on it first with \"a window is bound to an unnamed \
         buffer\" — which is the same finding said one step earlier, not a different one."
    );

    let ocr_text = ocr_to_lowercase(&out_png);

    // Assertion 4 (precondition): the window was painting and the cover file's `:e` landed, so only the
    // web view can draw the marker, which licenses assertion 5.
    assert!(
        ocr_text.contains(UNSAVED_OCR_COVER),
        "{SMOKE}: the capture did not contain {UNSAVED_OCR_COVER:?} — the heading of \
         {UNSAVED_COVER_FILE}, which the EDITOR pane must hold by capture time. The likely \
         causes, in order: (a) the app was not drawing at all when grim fired; (b) the `<C-w>h` \
         never moved the current window, so the `:e` replaced the PREVIEW scratch instead and \
         there is no preview left — in which case assertion 5 below is red too and THAT is the \
         finding; (c) the `:e` did not run. Note the fixture's NAME does not contain this term, \
         so a sidebar row cannot satisfy it — only the rendered buffer can. Without this \
         assertion, a marker found by assertion 5 could have come from the editor grid rather \
         than from WebKit. PNG kept at {}. OCR output was:\n{ocr_text}",
        out_png.display()
    );

    // --- Assertion 5: the web view rendered the UNSAVED buffer
    assert!(
        ocr_text.contains(UNSAVED_OCR_MARKER),
        "{SMOKE}: the capture did not contain {UNSAVED_OCR_MARKER:?} — the marker typed into a \
         buffer that was NEVER WRITTEN TO DISK. Nothing on the filesystem carries that word, no \
         sidebar row can spell it, and assertion 4 above just proved the editor pane is showing \
         {UNSAVED_COVER_FILE} rather than the untitled buffer — so the web view is the only thing \
         on this page that could have drawn it. The likely causes, in order: (a) the preview \
         bound but never rendered, i.e. core pushed no body for it or \
         `load_preview_document` was not called; (b) the web view was never created; (c) WebKit \
         drew the document but tesseract misread it at the stylesheet's 32 px h1 — check the \
         retained PNG BEFORE touching the assertion, and if the glyphs are the problem, lowercase \
         the marker rather than weakening this. This assertion has no failure of its own apart \
         from assertion 3's: everything that stops the preview binding also stops it \
         rendering. PNG kept at {}. OCR output was:\n{ocr_text}",
        out_png.display()
    );
}

// --- A preview made again after `:bd` ----------------------------------------------------------

/// The readback of the pane's buffer after `:bd` in the preview.
const BD_C1_NAME: &str = "bdc1.txt";

/// The readings [`BD_BODY`] has the page answer, in order.
const BD_READINGS: [&str; 2] = ["B1", "B2"];

/// What each of [`BD_BODY`]'s exit codes means, for failure messages.
const BD_CODES: &str = "Exit 210: gdbus is not on PATH. 211: Neovim did not answer readback C1, \
     after `:bd`. 212 and 213: the page answered no reading B1 or B2: gdbus's Activate of the \
     page-script action exited non-zero, or the app logged no further answer line.";

/// Body of [`a_preview_made_again_after_bd_shows_its_page_and_scrolls_under_cage`], appended to
/// [`POINTER_PREAMBLE`], [`EXTRAS_HELPERS`], [`FR_HELPERS`] and [`PG_HELPERS`].
///
/// Open [`PG_DOC_FILE`] and preview it in place, then `:bd` in the preview and read C1; preview
/// the source again and click its page, B1; type `j`, B2.
///
/// ## Exit codes it adds to [`POINTER_PREAMBLE`]'s 11-15
///
/// | code | meaning |
/// | --- | --- |
/// | `210` | `gdbus` is not on `PATH` |
/// | `211` | Neovim did not answer readback C1 |
/// | `212`, `213` | the page answered no reading B1 or B2 |
const BD_BODY: &str = r#"
if ! command -v gdbus >/dev/null 2>&1; then
    echo "wolf-gnome preview smoke: gdbus is not on PATH; the dev shell's pkgs.glib installs it." >&2
    exit 210
fi

nvim_ex "e $PG_DOC"
nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
nvim_ex "bd"
read_back "$BD_C1" "[bufname('%')]" 211

nvim_ex "WolfPreview"
sleep "$FR_PAGE_SETTLE"
pg_click
pg_read "$BD_B1" 212
wtype -- j
sleep "$KEY_SETTLE"
pg_read "$BD_B2" 213

hsend quit
exit 0
"#;

/// **After `:bd` in a preview pane, a preview of its source again shows the source's page, and
/// `j` in it scrolls that page one cell.**
///
/// The scratch `:bd` takes from the pane is made again by the second preview, which must take
/// the preview's keys again.
///
/// ## The scenario
///
/// One launch in a lone pane at the default font, with `ACTIVE_RANGE_LOG_ENV` and
/// [`SMOKE_PAGE_SCRIPT_ENV`](wolf_gnome::coordinator::SMOKE_PAGE_SCRIPT_ENV) set. [`BD_BODY`]
/// previews [`PG_DOC_FILE`], deletes the preview's buffer, previews the source again and types
/// `j`, the page answering [`BD_READINGS`] in turn, as `preview_pager.rs`'s module doc describes
/// a reading. C1 reads `[bufname('%')]`.
///
/// ## Assertions
///
/// Preconditions panic first. The assertions are each evaluated and collected, and the test fails
/// at the end listing every failed one by its ID.
///
/// | ID | assertion | kind |
/// | --- | --- | --- |
/// | — | the scenario ran; C1 exists; every page-script line parses; both readings have an answer, from one window | precondition |
/// | — | C1 is [`PG_DOC_FILE`], so `:bd` left the pane on the source | premise |
/// | BD1 | B1 stands at 0 with a place for every paragraph: the preview made again shows the source's page | discriminator |
/// | BD2 | B2's `scrollY` is `round(B1's + cell)` | discriminator |
#[test]
fn a_preview_made_again_after_bd_shows_its_page_and_scrolls_under_cage() {
    const SMOKE: &str = "a_preview_made_again_after_bd_shows_its_page_and_scrolls_under_cage";

    let runtime_dir = require_smoke_env();
    let cwd = make_temp_cwd();
    write_pg_doc(SMOKE, &cwd);
    let out_png = runtime_dir.join("wolf_gnome_bd_unused.png");
    let c1_path = runtime_dir.join(format!("wolf_gnome_{BD_C1_NAME}"));
    clear_evidence(&c1_path, SMOKE);
    let scripts: Vec<(&str, PathBuf)> = BD_READINGS
        .iter()
        .map(|&label| {
            let script = pg_script(label, "", "");
            (
                label,
                write_pg_script(SMOKE, &runtime_dir, "wolf_gnome_bd", label, &script),
            )
        })
        .collect();

    let script = format!("{EXTRAS_HELPERS}\n{FR_HELPERS}\n{PG_HELPERS}\n{BD_BODY}");
    let mut cmd = pointer_command(&script, &cwd, &runtime_dir, &out_png);
    pg_env(&mut cmd, &runtime_dir);
    cmd.env("BD_C1", &c1_path);
    for (label, path) in &scripts {
        cmd.env(format!("BD_{label}"), path);
    }
    let status = cmd
        .status()
        .expect("failed to spawn `cage` for the headless preview :bd scenario");

    // --- Preconditions ----------------------------------------------------------------
    let log = PgLog::read(SMOKE, &runtime_dir, &[]);
    log.print(SMOKE);
    let c1 = std::fs::read_to_string(&c1_path).ok();
    eprintln!("{SMOKE} readings: C1 {c1:?}");
    pg_require_success(SMOKE, status, &BD_EXITS, BD_CODES, &cwd, &out_png);
    let r = |label: &str| {
        log.reading(label).unwrap_or_else(|| {
            panic!("{SMOKE}: precondition: the page answered no reading {label}")
        })
    };
    let (b1, b2) = (r("B1"), r("B2"));
    assert_eq!(
        log.win("B1"),
        log.win("B2"),
        "{SMOKE}: precondition: both readings must come from one window's page"
    );
    let c1 = c1.map(|text| text.trim_end().to_owned());
    assert_eq!(
        c1.as_deref(),
        Some(PG_DOC_FILE),
        "{SMOKE}: premise: after :bd in the preview, the pane must show its source {PG_DOC_FILE}, \
         from which the source is previewed again; C1, its bufname('%'), is {c1:?}, None for no \
         readback"
    );

    // --- The assertions, collected ------------------------------------------------------
    let mut failures = Vec::new();
    pt_check(
        &mut failures,
        "BD1",
        b1.scroll_y == 0.0 && b1.shows_every_paragraph(),
        || {
            format!(
                "the preview made again after :bd must show the source's page at its top, a \
                 place for each of its {PG_PARAGRAPHS} paragraphs; B1 is {}",
                b1.summary()
            )
        },
    );
    let want = b1.clamp((b1.scroll_y + b1.cell).round());
    pt_check(&mut failures, "BD2", near(b2.scroll_y, want), || {
        format!(
            "`j` in the preview made again after :bd must scroll its page one cell, to {want}; \
             B2 is {}. B1's scrollY means the scratch made again took no preview key",
            b2.summary()
        )
    });

    assert!(
        failures.is_empty(),
        "{SMOKE}: {} assertion(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
