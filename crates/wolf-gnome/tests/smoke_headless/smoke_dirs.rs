//! The directories each smoke's app runs in and what is seeded into them: the temp cwd and
//! its fixtures, the state, config, home and shader-cache directories, the font size,
//! appearance, family and line height the seeded config carries, the guard on its
//! appearance, and the path of the `wolf` command.

use super::*;

/// Font size (points) handed to the app via `WOLF_FONT_PT`. Larger than the
/// interactive default so the rendered glyphs are big enough for `tesseract` to
/// recognize reliably in a screenshot.
pub(crate) const SMOKE_FONT_PT: &str = "28";

/// The `appearance` every smoke's seeded `wolf-config.yaml` carries — see
/// [`write_smoke_config`], whose doc comment holds the reason the key is PINNED at
/// all and the reason it is pinned to this value in particular.
///
/// Only the two-launch appearance smoke passes anything else, and it passes both
/// of the other values in one run.
pub(crate) const SMOKE_APPEARANCE: &str = "dark";

/// The `line-height` (percent of the font size) every smoke's seeded
/// `wolf-config.yaml` carries — see [`smoke_config_dir`], which writes it, and
/// [`smoke_line_height`], which parses it back for this binary's own measurement.
///
/// ## Why this exact number
///
/// It is the value at which the configured cell height reproduces the
/// pre-config one EXACTLY, so no derived pixel target in this binary moves.
/// Measured on this host with the pinned DejaVu Sans Mono at
/// [`SMOKE_FONT_PT`]: the Pango context over a 1x1 `ImageSurface` reports no
/// resolution, so `CellMetrics::for_font` takes its 96 dpi arm and
/// `size_px = 28 * 96 / 72 = 37.3333`; `ascent` is 35, `descent` is 9, and
/// `metrics.height()` is 44, so the clamped `leading` is exactly 0. The cell
/// height the app computes is therefore `round(37.3333 * 1.18) = round(44.05) =
/// 44`, which is `ascent + descent` — byte-identical to the height the app used
/// before it read a config at all.
///
/// Two consequences, both load-bearing. Every pointer target, the pane-origin
/// precondition and the scroll threshold are derived from that cell size, so all
/// of them are unmoved. And because `cell_h == ascent + descent`, the baseline
/// offset `render::draw_glyph` applies (`baseline - ascent`, which is
/// `(cell_h - ascent - descent) / 2`) is exactly `0.0`, so every glyph paints at
/// the same coordinates it did before and no OCR assertion's calibration changes.
///
/// `117` and `119` round to 44 as well; `118` is chosen because it is the middle
/// of that run (`37.3333 x 1.18 = 44.0533`, `0.447` clear of the 44.5 boundary and
/// `0.553` clear of 43.5), so it is the most robust of the three to a float
/// difference in a later Pango. `117` gives `43.68`, only `0.18` from a boundary —
/// do not use it.
///
/// A `0` here would also reproduce today's cell height at any size, since the
/// measured leading is zero and the non-positive branch is then
/// `ceil(ascent + descent)`. It is deliberately NOT used: a positive percentage
/// exercises the shipped code path these smokes exist to protect, and a `0` would
/// leave that path untouched by any smoke at all.
///
/// **Changing this moves every derived pixel target in this binary.** Re-measure
/// before touching it; do not adjust it to make an assertion pass.
pub(crate) const SMOKE_LINE_HEIGHT: &str = "118";

/// How many tiny marker `.md` files `window_renders_typed_text_under_cage` drops
/// into its temp cwd before launching the app, purely so the tree sidebar has rows
/// of text to draw.
///
/// This is an OCR-robustness fixture, not a product requirement, and it weakens
/// nothing: the assertion, `OCR_WORD`, [`SMOKE_FONT_PT`], the `SCENARIO` string
/// and its timing knobs are all untouched.
///
/// ## Why the sidebar has to carry text
///
/// With an EMPTY cwd the app renders correctly and the assertion still fails: the
/// capture shows row 0 reading `hello` with the block cursor exactly ONE row below
/// it, and an ASCII pixel dump of that region shows `h e l l o` with correct
/// ascenders and no clipping — yet `tesseract` reports `ﬁello`, misclassifying the
/// isolated leading `h` as the ligature U+FB01 (`ﬁ`) when the rest of the page is
/// nearly blank. The decisive control: cropping a PASSING capture (one taken with a
/// densely populated sidebar) down to just the editor region reproduces `ﬁello` from
/// the very same pixels. The `hello` glyphs are therefore byte-identical in the
/// passing and failing cases; the only variable is how much other text is on the page
/// for the classifier to calibrate against. `--psm 3`, `4`, `6`, `11` and `12` were
/// all tried and all fail on the sparse page, so this is not a page-segmentation-mode
/// question and must not be "fixed" by changing psm.
///
/// ## Why this number
///
/// Measured on this host: 5 files is the FLOOR at which OCR reads `hello` reliably
/// (1 file and 3 files both fail; 5 files passed three runs in a row, 12 files
/// passed). Nine sits comfortably above that floor without slowing the file-search
/// traversal. If this ever regresses, add files — do not touch the assertion.
///
/// ## The window title is page text too, and is deliberately held CONSTANT
///
/// The `adw::HeaderBar` renders the app's WORKING DIRECTORY, so the title is part
/// of the page `tesseract` calibrates against — a third input to this fixture's
/// arithmetic, alongside the filler rows and the editor grid. It was measured to
/// matter, and the measurement is recorded here rather than left to be re-derived:
///
/// | arm | five consecutive capture md5s | size |
/// | --- | --- | --- |
/// | title rendering the run-varying temp path | all five DIFFERENT | 34.2–35.0 KB, varying |
/// | `set_title` suppressed (the base page) | `5ea4d070…` ×5, byte-identical | 26074 ×5 |
///
/// With a run-varying title — a directory named from `std::env::temp_dir()` + the
/// pid + a 19-digit nanosecond timestamp, so the header bar draws a different string
/// on every run — `window_renders_typed_text_under_cage`'s OCR is STOCHASTIC: the
/// isolated leading `h` of `OCR_WORD` misclassified (`ello` / `ﬁello`, the
/// documented signature above) in 2 of ~93 runs. With the title suppressed the
/// capture is bit-for-bit reproducible.
///
/// **The fix is not to raise this number.** [`make_temp_cwd`] and [`cage_command`]
/// hold the rendered title at the fixed string `~/project` for every smoke (a
/// fixed-name cwd under a `HOME` that is its own parent), so the captured page is
/// byte-identical across runs and the five-file floor measured above means what it
/// meant when it was measured. Letting a run-varying path back into the title
/// reintroduces that ~2% flake, and raising this count would NOT fix it: more filler
/// files can only make a stochastic page misread less often, never deterministically.
///
/// ## Why it belongs here at all
///
/// The assertion depends on the sidebar's page density — the five-file floor
/// measured above. Writing these files makes that dependency explicit and deliberate,
/// and mirrors what most other smokes get incidentally from the fixture files they
/// drop into their own temp cwds. (Five drop no fixture files at all: the empty-state
/// smoke hides the sidebar entirely, the `:qa` smoke asserts on an exit status rather
/// than OCR, and the click, drag and scroll pointer smokes build their buffer with
/// `:put` and assert on Neovim-written readback files rather than on pixels.)
///
/// Several smokes write these fillers DELIBERATELY rather than relying on their
/// own fixtures for density — the keyboard crash-recovery smoke and all three
/// state-persistence smokes, the last of which
/// (`window_title_shows_the_working_directory_under_cage`) asserts on a single
/// short header-bar title over an otherwise thin page.
pub(crate) const SIDEBAR_FILLER_COUNT: usize = 9;

/// Names of the [`SIDEBAR_FILLER_COUNT`] marker files. Only the FILENAME is ever
/// rendered (they are listed in the sidebar and never opened), so the names are
/// word-like and all-lowercase — the shapes `tesseract` reads best — and short
/// enough to fit the sidebar pane without being ellipsized.
///
/// The naming constraint is load-bearing. No name may contain `OCR_WORD`: a filler
/// row in the sidebar would then satisfy this smoke's assertion on its own, and the
/// test would pass green while the editor drew nothing — a silent false positive.
/// They are likewise kept clear of every other smoke's OCR constants — the asserted
/// SUBSTRINGS, not the fixture filenames: `pickertarget`, `pickone`/`picktwo`,
/// `treenode`, `paneleft`/`paneright`, `htopfile`/`hbotfile`,
/// `focusone`/`focustwo`/`zzleft`, `closekeep`/`closegone`,
/// `triaone`/`tribtwo`/`tricthree`, `folder`, `zzfresh`/`newbufbase`,
/// `quitkeep`/`quitgone`, `chordkeep`/`chordgone`, `wedgestay`/`wedgeclick`,
/// `restorealfa`/`restorebravo`/`restorecharlie`, `solozulu`/`soloalfa`,
/// `titlezulu`/`titlehome`, `bufpickalfa`/`bufpickbravo`, `responding`,
/// `stallfixture`, `projsearchalfa`/`projsearchdelta`/`zzmango`/`psrxray`, `ortango`,
/// `navbackalfa`/`navbackbravo`, `sbtangoleaf`/`sidebarkeepalfa`,
/// `cdtango`/`cdrootzulu`/`cdouterhome`, `zzbodyoscar`/`zzothertango`/`zzlivekilo`,
/// the ordinary words `preview`, `changed`, `exited` and `no matches`,
/// `zzunsavedromeo`/`zzcoversierra`, `zzdrawermark`/`zzeditorfill`,
/// `zzlemur`/`zzbison`/`zzheron`/`zzwalrus`, and
/// `zztabalfa`/`zztabbravo` — so a stray filler can never satisfy one of those
/// either. `sidebar_filler_names_cannot_satisfy_any_smoke_assertion`
/// enforces this mechanically against `ASSERTED_OCR_TERMS`, which holds the consts
/// themselves; this list is a reader's summary and the test is the authority.
///
/// The NATO words `echo` and `hotel` are deliberately SKIPPED: they are the two in
/// the alphabet whose letters are closest to `hello`, and the whole point of this
/// fixture is an OCR classifier that already confuses letter shapes here.
pub(crate) const SIDEBAR_FILLER_FILES: [&str; SIDEBAR_FILLER_COUNT] = [
    "fillalfa.md",
    "fillbravo.md",
    "fillcharlie.md",
    "filldelta.md",
    "fillfoxtrot.md",
    "fillgolf.md",
    "fillindia.md",
    "filljuliett.md",
    "fillkilo.md",
];

/// Body written into every [`SIDEBAR_FILLER_FILES`] entry. Their CONTENTS are never
/// rendered — no scenario opens them — so this exists only so the files are not
/// zero-length.
pub(crate) const SIDEBAR_FILLER_BODY: &str = "# FILLER\n";

/// Creates a fresh, unique temp directory to serve as the launched app's working
/// directory. The app derives `CoreConfig.cwd` from `std::env::current_dir()`, so
/// this is the directory the file-search traversal walks and the directory the
/// captive nvim runs in (the recent-files MRU lives in the global
/// `state_dir()/wolf.sqlite`, not under the cwd).
///
/// The cage smokes derive their working directory from this — the window
/// title smoke and the typed-`:cd` smoke use the result as the base for the NESTED
/// directories their `~` abbreviation needs, the per-pane statusbar smoke hangs its
/// fixture directory off the parent, and the relaunch smokes share one of these
/// directories across BOTH of their launches, which is the whole scenario. A fresh
/// cwd per run is MANDATORY, not tidiness:
///
/// * The captive nvim keeps a DURABLE, per-project swap dir keyed on the cwd
///   (`wolf_core::state::swap_dir_for` → `state_dir()/swap/<hash of cwd>`), which
///   deliberately survives the process so a fresh nvim can recover a crashed
///   nvim's unsaved edits.
/// * Every scenario ends by `kill`ing the app, so its nvim never cleans up its
///   swap files.
/// * At a FIXED cwd those two facts compose into a self-poisoning test: run N
///   leaves a stale `%…%Untitled.md.swp` behind, and run N+1 finds it at startup.
///   Naming the startup buffer `<cwd>/Untitled.md` then collides with that swap
///   inside `nvim_buf_set_name`, which raises a BLOCKING ATTENTION dialog that
///   eats the first keystroke — so the smoke goes red for whatever change happens
///   to be in flight, and its own failure message points at the wrong cause. A
///   test whose fixture is its own previous run's leftovers is order-dependent and
///   non-idempotent.
///
/// The product-level guard for that collision is deliberate, headless and lives
/// elsewhere:
/// `crates/wolf-core/tests/swap_recovery.rs::stale_untitled_swap_does_not_block_a_fresh_start`.
/// Isolating the cwd here does not remove coverage; it moves it from accidental to
/// deliberate.
///
/// Not auto-deleted: keeping it around aids post-mortem inspection of a failed
/// run, mirroring the wolf-core/common `fresh_cwd` rationale. Each run therefore
/// also leaves one new `<state dir>/swap/<hash>/` holding at most one `.swp`;
/// harmless, because no future run resolves to that hash — and that state dir is
/// this cwd's own sibling ([`smoke_state_dir`]) rather than the developer's real
/// `~/.local/state/wolf/`.
///
/// ## Why the returned directory has a FIXED name under a unique parent
///
/// The returned path is `<unique>/project`, not `<unique>`: the uniqueness lives
/// entirely in the PARENT, and the component the app ever renders is the constant
/// [`TEMP_CWD_BASENAME`]. That split exists for one reason, and it is an OCR
/// determinism reason rather than a filesystem one.
///
/// The `adw::HeaderBar` renders the app's working directory, so the temp
/// directory's NAME is page text in every capture. While
/// that name was `<tmpdir>/wolf-gnome-smoke-<pid>-<19-digit nanos>` the captured page
/// therefore differed on every run, and it was measured to differ:
///
/// | arm | five consecutive capture md5s | size |
/// | --- | --- | --- |
/// | title rendering the run-varying temp path | all five DIFFERENT | 34.2–35.0 KB, varying |
/// | `set_title` suppressed (the base page) | `5ea4d070…` ×5, byte-identical | 26074 ×5 |
///
/// `tesseract` classifies a word by the whole page (see [`SIDEBAR_FILLER_COUNT`]), so
/// a page that changes every run makes every OCR assertion stochastic:
/// `window_renders_typed_text_under_cage` failed 2 of ~93 runs with the documented
/// signature, the isolated leading `h` of `OCR_WORD` misclassifying as `ello` /
/// `ﬁello`. Before the title existed that capture was bit-for-bit reproducible.
///
/// Pairing this fixed basename with [`cage_command`]'s `HOME` — which is exactly
/// `<unique>`, this directory's parent — makes `title::display_title` abbreviate the
/// whole varying part to `~`, so the header bar renders the constant string
/// **`~/project`** in every smoke. Short, so the added glyph mass is small; constant,
/// so the page is byte-identical across runs again. **Do not put a run-varying
/// component back into this path, and do not stop `cage_command` setting `HOME`**:
/// either one reintroduces the ~2% flake above, which no amount of extra filler files
/// can fix.
///
/// Everything a smoke writes into "the temp cwd" still lands in the returned
/// directory unchanged, and every caller builds its paths with `cwd.join(...)`, so
/// nothing downstream sees the extra level.
pub(crate) fn make_temp_cwd() -> PathBuf {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system time is before the unix epoch")
        .as_nanos();
    let seq = TEMP_CWD_SEQ.fetch_add(1, Ordering::Relaxed);
    // The unique part is the parent, drawn as `~` because it is the app's `HOME`. Created
    // non-recursively, so smokes computing the same name fail here instead of sharing a cwd.
    let parent = std::env::temp_dir().join(format!("{TEMP_CWD_PREFIX}{pid}-{nanos}-{seq}"));
    let dir = parent.join(TEMP_CWD_BASENAME);
    for level in [&parent, &dir] {
        std::fs::create_dir(level)
            .unwrap_or_else(|e| panic!("failed to create temp cwd {}: {e}", level.display()));
    }
    dir
}

/// Distinguishes the [`make_temp_cwd`] directories of one test process, which run
/// concurrently and can read the same nanosecond clock value.
static TEMP_CWD_SEQ: AtomicUsize = AtomicUsize::new(0);

/// The fixed leading part of every [`make_temp_cwd`] directory's UNIQUE PARENT; the
/// rest is the process id, a nanosecond timestamp and a sequence number, i.e. ASCII
/// digits and `-` only.
///
/// It is a named const rather than an inline literal because it is a FIXTURE with the
/// same hazard as [`SIDEBAR_FILLER_FILES`]: the window title renders the app's working
/// directory, so a path component can become page text.
///
/// This one is NOT normally drawn. [`cage_command`] sets `HOME` to the directory this
/// prefix names, so `title::display_title` abbreviates it — and the pid/nanos tail
/// with it — to `~`, and the header bar shows [`TEMP_CWD_BASENAME`] alone. The guard
/// covers it anyway, in both directions and for two reasons: a smoke may override
/// `HOME` (two do), and if the abbreviation ever regresses the FULL path is what gets
/// drawn, at which point a prefix carrying an asserted term would turn a real bug into
/// a mysterious pass or a mysterious spurious failure instead of a clean red.
/// `temp_cwd_name_cannot_satisfy_any_smoke_assertion` keeps it clear of every
/// `ASSERTED_OCR_TERMS` entry, and reads it from here so a rename cannot drift past
/// the guard.
pub(crate) const TEMP_CWD_PREFIX: &str = "wolf-gnome-smoke-";

/// The FIXED basename of every [`make_temp_cwd`] directory — the app's actual working
/// directory, and the only part of it the header-bar title ever renders (as
/// `~/project`, because [`cage_command`] makes the unique parent the app's `HOME`).
///
/// Being fixed is the whole point: it is what makes the captured page byte-identical
/// across runs, which every OCR assertion in this binary depends on. See
/// [`make_temp_cwd`] for the measurement that forced it and
/// [`SIDEBAR_FILLER_COUNT`] for why page stability matters at all.
///
/// Because it IS drawn, it carries the [`SIDEBAR_FILLER_FILES`] hazard for real:
/// were it named `folder`, `empty_state_shows_open_folder_button_under_cage` would
/// be satisfied by the header bar with no status page drawn at all.
/// `temp_cwd_name_cannot_satisfy_any_smoke_assertion` checks it against every
/// `ASSERTED_OCR_TERMS` entry, in both directions.
///
/// It must also stay SHORT and word-like: it is added glyph mass on every page, and
/// a long or noisy title would move the OCR calibration this binary's fixtures are
/// measured against.
pub(crate) const TEMP_CWD_BASENAME: &str = "project";

/// The state directory one smoke's app is given via `WOLF_STATE_DIR`: a **sibling**
/// of `cwd`, named after it with a `-state` suffix, created eagerly.
///
/// For a plain smoke that is `<unique>/project-state`, next to the
/// `<unique>/project` [`make_temp_cwd`] returns — i.e. it sits INSIDE the directory
/// [`cage_command`] hands the app as `HOME`, which is harmless (nothing walks `HOME`;
/// the app's `FileSearch` is rooted at the cwd) and keeps the whole run in one
/// deletable tree. Nothing derives the state dir from `HOME`: `state_dir()` resolves
/// `WOLF_STATE_DIR` first.
///
/// ## Why this exists at all
///
/// `wolf_core::state::state_dir()` resolves `WOLF_STATE_DIR` first and otherwise
/// falls back to `$XDG_STATE_HOME/wolf` — on Linux `~/.local/state/wolf`. Without
/// this override every smoke writes into the DEVELOPER'S REAL state directory:
/// the durable per-project swap dir (`swap/<hash of cwd>/`) and `wolf.sqlite`.
/// That last one is not untidiness. `wolf.sqlite` holds the developer's real saved
/// windows, working directories and pane layouts, so without this helper running
/// the test suite would read it at launch and then CLOBBER it on quit with a
/// throwaway one-pane temp-cwd layout. [`cage_command`] is the single place it is
/// set, and [`cage_is_only_spawned_through_the_isolating_helper`] is what keeps it
/// single.
///
/// ## Why a SIBLING and not a child
///
/// A child of `cwd` would be walked by the app's own `FileSearch`, which excludes
/// only `.git/` and `.wolf/`. `wolf.sqlite` and every `swap/<hash>/*.swp` would then
/// appear as rows in the file-tree sidebar and as picker candidates. That changes
/// the page density every OCR assertion is calibrated against (see
/// [`SIDEBAR_FILLER_COUNT`], whose measured floor exists precisely because tesseract
/// classifies a word by the whole page) and adds filenames that could satisfy — or
/// spuriously fail — an assertion. Naming it after `cwd` keeps the pairing obvious
/// when reading a post-mortem, and like the temp cwd it is deliberately not deleted.
pub(crate) fn smoke_state_dir(cwd: &Path) -> PathBuf {
    smoke_state_dir_at(cwd, "")
}

/// [`smoke_state_dir`] with an extra name suffix, so ONE scenario can hand its two
/// launches two DIFFERENT state directories — exactly the split
/// [`smoke_config_dir_at`] already is, and derived here for the same reason: the
/// sibling-not-child rule lives in one place.
///
/// ## When a shared state dir is right, and when it is a coupling
///
/// [`cage_command`] hands both launches of a two-launch scenario the one directory
/// this returns for `""`, and for the RELAUNCH smokes that sharing IS the
/// scenario: launch 2 must read exactly the window state launch 1 wrote.
///
/// For a two-launch smoke whose subject is not restore, the same sharing is a
/// coupling that silently changes what launch 2 is measuring.
/// `preview_document_follows_the_configured_appearance_under_cage` is the case
/// that forced this split: its launch 1 quits with a preview pane open, so its
/// saved window state records a two-pane layout with a live preview pane, and launch 2
/// would then restore TWO panes before its own Preview press. That press's
/// split would make THREE panes rather than two, and every derived rectangle in that
/// smoke — all of which assume the preview is the RIGHT half of two — would be aimed
/// at the wrong pane. Worse, it would make a colour claim depend on
/// the restore path, which is the restore smokes' subject, not this one's.
///
/// A suffix per launch is what keeps each launch's own persistence its own.
pub(crate) fn smoke_state_dir_at(cwd: &Path, suffix: &str) -> PathBuf {
    let name = cwd.file_name().unwrap_or_else(|| {
        panic!(
            "smoke cwd {} has no final path component, so no `<name>-state` sibling can be \
             derived for it. Every smoke's cwd comes from `make_temp_cwd`, which always produces \
             one.",
            cwd.display()
        )
    });
    let parent = cwd.parent().unwrap_or_else(|| {
        panic!(
            "smoke cwd {} has no parent directory, so no SIBLING state dir can be derived for it. \
             A child would be walked by the app's own `FileSearch` and is not an acceptable \
             fallback; see `smoke_state_dir`.",
            cwd.display()
        )
    });
    let dir = parent.join(format!("{}-state{suffix}", name.to_string_lossy()));
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| {
        panic!(
            "failed to create the smoke state dir {}: {e}. Without it the app under cage falls \
             back to the developer's real state dir and would read and overwrite their real \
             wolf.sqlite.",
            dir.display()
        )
    });
    seed_smoke_spell_override(&dir);
    dir
}

/// The `init_user.lua` every smoke's Neovim is given, which turns spell checking
/// back OFF. Written into the per-run state dir, never into a real one.
///
/// Clearing the augroup is what disables it. The option is set from a `FileType`
/// autocmd on `WolfSpell`, so assigning `spell = false` here alone would be
/// overwritten on the next buffer that autocmd sees. This file is sourced LAST, after
/// every Wolf default, so the group exists by the time it runs. The window sweep
/// covers any buffer that reached its filetype before this point.
const SMOKE_INIT_USER_LUA: &str = "\
-- Seeded by the wolf-gnome smoke harness; see `seed_smoke_spell_override`.
vim.api.nvim_create_augroup(\"WolfSpell\", { clear = true })
for _, win in ipairs(vim.api.nvim_list_wins()) do
\tvim.wo[win].spell = false
end
";

/// Pins every smoke's Neovim to spell-OFF, through the app's own user-override hook.
///
/// ## Why the smokes cannot run with spell on
///
/// The captive `init.lua` turns window-local `'spell'` ON for markdown, and EVERY
/// fixture heading these smokes OCR is a coined word — `SOLOZULU`, `STALLFIXTURE`,
/// `PROJECTNEEDLE` — so nvim draws a red undercurl along the glyph baseline. The
/// page is drawn correctly; tesseract is what cannot read it. Measured: six OCR
/// smokes failed with their heading plainly legible in the retained PNG, each
/// reporting "the GTK pane did not paint it" about a pane that had.
///
/// Pinned rather than inherited, for the reason `GTK_IM_MODULE` is pinned in
/// [`cage_command`]: every OCR threshold in this binary was calibrated against an
/// undercurl-free page, so leaving spell on would leave the heading assertions
/// nearer their margin than the number each was tuned to, and the ones that still
/// passed would be passing by luck.
///
/// ## Why this is a seed and not an app change
///
/// Spell on prose IS the shipped behaviour and has its own coverage in
/// `wolf-core`'s `spell.rs` and `spell_durable.rs`. What belongs here is the smokes'
/// observation channel, not the editor's defaults, so the override goes in through
/// `runtime_user/init_user.lua` exactly as a user's would. A pre-existing
/// `init_user.lua` is sourced and never rewritten by the app, so seeding it before
/// launch also suppresses the template the app would otherwise write there.
///
/// Called from [`smoke_state_dir_at`], the one place smoke state dirs are derived,
/// and from the typed-`:cd` smoke, which builds its own. A file it has already seeded is left
/// as it is, so what [`seed_smoke_highlights`] appends survives every later derivation of the
/// same state dir, [`cage_command`]'s included.
pub(crate) fn seed_smoke_spell_override(state_dir: &Path) {
    let dir = state_dir.join("runtime_user");
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| {
        panic!(
            "failed to create the smoke runtime_user dir {}: {e}. It carries the seeded \
             init_user.lua that turns spell checking off; without it every OCR assertion on a \
             coined fixture heading reads an undercurl. See `seed_smoke_spell_override`.",
            dir.display()
        )
    });
    let file = dir.join("init_user.lua");
    let seeded =
        std::fs::read_to_string(&file).is_ok_and(|text| text.starts_with(SMOKE_INIT_USER_LUA));
    if seeded {
        return;
    }
    std::fs::write(&file, SMOKE_INIT_USER_LUA).unwrap_or_else(|e| {
        panic!(
            "failed to seed the smoke init_user.lua at {}: {e}. See \
             `seed_smoke_spell_override`.",
            file.display()
        )
    });
}

/// Gives the Neovim of a smoke whose state dir is `state_dir` the highlight definitions `lua`
/// sets, by appending it to the seeded `init_user.lua`.
///
/// `init_user.lua` runs at Neovim's startup, before core sets up theme tracking, so the first
/// `wolf_theme` already carries the groups and a preview's colours follow them from its first
/// page. A group set here keeps its colour across a `background` flip under the built-in
/// colorscheme, measured on the pinned Neovim, so a seeded link such as `OrlandoCodeBlock`'s to
/// `CursorLine` follows the flip.
pub(crate) fn seed_smoke_highlights(state_dir: &Path, lua: &str) {
    seed_smoke_spell_override(state_dir);
    let file = state_dir.join("runtime_user").join("init_user.lua");
    let mut text = std::fs::read_to_string(&file).unwrap_or_else(|e| {
        panic!(
            "failed to read the seeded smoke init_user.lua at {}: {e}",
            file.display()
        )
    });
    text.push_str(lua);
    text.push('\n');
    std::fs::write(&file, text).unwrap_or_else(|e| {
        panic!(
            "failed to append highlights to the smoke init_user.lua at {}: {e}",
            file.display()
        )
    });
}

/// The config directory one smoke's app is given via `WOLF_CONFIG_DIR`: a
/// **sibling** of `cwd`, named after it with a `-config` suffix, created eagerly
/// and SEEDED with a `wolf-config.yaml`.
///
/// ## Why this exists at all — it is isolation, not hygiene
///
/// `wolf_core::preferences_dir()` resolves `WOLF_CONFIG_DIR` first and otherwise
/// falls back to `dirs::config_dir()`, which honours **`XDG_CONFIG_HOME`** ahead of
/// `$HOME/.config`. [`cage_command`] points both at the smoke home's `.config`, so
/// the developer's real `wolf-config.yaml` is out of reach either way; a smoke that
/// spawned `cage` without that helper would inherit the developer's `XDG_CONFIG_HOME`
/// and read — and, on a first run, WRITE — their file.
///
/// Worse, and true on every host: `load_or_create` CREATES the file when it is
/// absent. An unisolated smoke that found no config would be handed one carrying
/// `default_config()` — family `iA Writer Mono S`, size 10 — and that family
/// resolves under the pinned `FONTCONFIG_FILE`, which exposes it. Every glyph in
/// every OCR smoke would change shape, and the change would arrive on whichever
/// machine happened not to have the file yet.
///
/// ## Why the file is SEEDED rather than left absent
///
/// A seeded file makes `load_or_create` READ rather than write, so the smoke is
/// deterministic and leaves nothing behind that a second run would read
/// differently. It pins the family to [`SMOKE_FONT_FAMILY`] — the one
/// [`cell_metrics_for_smoke`] measures against — the line-height to
/// [`SMOKE_LINE_HEIGHT`], whose doc comment carries the measurement behind the
/// number, and the appearance to [`SMOKE_APPEARANCE`], whose reason lives in
/// [`write_smoke_config`]. The `font-size` it carries is inert while
/// `WOLF_FONT_PT` wins (`config_seam::resolve_font_pt`'s documented precedence),
/// and is written anyway so the file is honest about what it configures.
///
/// It carries no `gtk-titlebar-style`, so every smoke runs under the key's default, `tabs`,
/// unless it pins a style through [`titlebar_pinned_config_dir`].
///
/// ## Why a SIBLING and not a child
///
/// The same reason [`smoke_state_dir`] is: a child of `cwd` would be walked by the
/// app's own `FileSearch`, so `wolf-config.yaml` would appear as a tree-sidebar row
/// and a picker candidate, changing the page density every OCR assertion is
/// calibrated against.
pub(crate) fn smoke_config_dir(cwd: &Path) -> PathBuf {
    smoke_config_dir_at(cwd, "", SMOKE_FONT_PT, SMOKE_APPEARANCE, None)
}

/// [`smoke_config_dir`] with an extra name suffix, an explicit `font-size` and
/// `appearance`, and a `gtk-titlebar-style` when `titlebar_style` is `Some`.
///
/// Some smokes need TWO seeded config directories in one scenario, such as
/// `config_font_size_changes_the_grid_under_cage` at two different font sizes
/// and `configured_appearance_reaches_neovims_background_under_cage` at two
/// different appearances. Deriving them all here keeps the sibling-not-child rule
/// and the seeded file's shape in one place; see [`smoke_config_dir`] for why each
/// matters.
pub(crate) fn smoke_config_dir_at(
    cwd: &Path,
    suffix: &str,
    font_pt: &str,
    appearance: &str,
    titlebar_style: Option<&str>,
) -> PathBuf {
    let name = cwd.file_name().unwrap_or_else(|| {
        panic!(
            "smoke cwd {} has no final path component, so no `<name>-config` sibling can be \
             derived for it. Every smoke's cwd comes from `make_temp_cwd`, which always produces \
             one.",
            cwd.display()
        )
    });
    let parent = cwd.parent().unwrap_or_else(|| {
        panic!(
            "smoke cwd {} has no parent directory, so no SIBLING config dir can be derived for \
             it. A child would be walked by the app's own `FileSearch` and is not an acceptable \
             fallback; see `smoke_config_dir`.",
            cwd.display()
        )
    });
    let dir = parent.join(format!("{}-config{suffix}", name.to_string_lossy()));
    write_smoke_config(&dir, font_pt, appearance, titlebar_style);
    dir
}

/// `gtk-titlebar-style`'s value that keeps the tab bar in its own row below the header bar.
pub(crate) const GTK_TITLEBAR_NATIVE: &str = "native";

/// `gtk-titlebar-style`'s value that makes the tab bar of a window of two or more tabs the
/// header bar's title widget. The shared seeded file carries no key, so it is every smoke's
/// effective style.
pub(crate) const GTK_TITLEBAR_TABS: &str = "tabs";

/// A sibling config directory whose file is [`smoke_config_dir`]'s plus
/// `gtk-titlebar-style: {style}`, for a smoke to hand its app as `WOLF_CONFIG_DIR` after
/// [`cage_command`] set the shared one; a later `.env` wins.
///
/// A smoke pins [`GTK_TITLEBAR_NATIVE`] when, with two or more tabs open, it clicks or reads the
/// tab bar's own row, or derives a size or position that includes it: `tabs` moves that row into
/// the header bar.
pub(crate) fn titlebar_pinned_config_dir(cwd: &Path, style: &str) -> PathBuf {
    smoke_config_dir_at(
        cwd,
        &format!("-{style}"),
        SMOKE_FONT_PT,
        SMOKE_APPEARANCE,
        Some(style),
    )
}

/// Creates `dir` and writes a `wolf-config.yaml` into it pinning
/// [`SMOKE_FONT_FAMILY`], `font_pt`, [`SMOKE_LINE_HEIGHT`] and `appearance`, and
/// `gtk-titlebar-style` when `titlebar_style` is `Some`. `None` writes no key, so the
/// app takes the key's default, `tabs`.
///
/// Split out from [`smoke_config_dir`] because some smokes need the same file at
/// two DIFFERENT values — such as `config_font_size_changes_the_grid_under_cage`
/// at two font sizes and `configured_appearance_reaches_neovims_background_under_cage`
/// at two appearances — and the seeded shape must not be written twice by hand.
/// The three font fields are required by `wolf_core`'s `ConfigSection`: a partial
/// section fails to deserialize and `load_or_create` then falls back to the
/// built-in defaults, which is exactly the `iA Writer Mono S` outcome this whole
/// helper exists to prevent.
///
/// ## Why `appearance` is pinned, and why to [`SMOKE_APPEARANCE`]
///
/// `appearance` is a seeded field that is NOT required — `wolf_core`'s
/// `ConfigSection` gives it a `#[serde(default)]` of `auto` — so an unpinned file
/// leaves every smoke running in `auto`. That is the same class of hazard the
/// family and the size are pinned against, one step further out: in `auto` the
/// resolved appearance comes from libadwaita's reading of the desktop, and under
/// `cage` there is no settings portal and no xsettings bridge to read. The
/// rendered page would then depend on the compositor's ABSENT theme state, which
/// is not a value this suite controls and not one it could re-derive after a
/// failure.
///
/// `dark` specifically, because it is what Neovim already defaults to under
/// `--embed`: pinning it pushes the grid to the background it was already at, so
/// NO OCR page moves. Pinning `light` would invert every one of the OCR smokes at
/// once, and their sparse-text segmentation is calibrated on a light-on-dark grid.
/// Changing this is therefore a change to every OCR assertion in this binary; do not
/// adjust it to make one of them pass.
fn write_smoke_config(dir: &Path, font_pt: &str, appearance: &str, titlebar_style: Option<&str>) {
    std::fs::create_dir_all(dir).unwrap_or_else(|e| {
        panic!(
            "failed to create the smoke config dir {}: {e}. Without it the app under cage resolves \
             its preferences directory from XDG_CONFIG_HOME or $HOME and would read — or create — \
             the developer's real wolf-config.yaml.",
            dir.display()
        )
    });
    let path = dir.join(CONFIG_FILE_NAME);
    let mut yaml = format!(
        "config:\n  font-family: {SMOKE_FONT_FAMILY}\n  font-size: {font_pt}\n  \
         line-height: {SMOKE_LINE_HEIGHT}\n  appearance: {appearance}\n"
    );
    if let Some(style) = titlebar_style {
        yaml.push_str(&format!("  gtk-titlebar-style: {style}\n"));
    }
    std::fs::write(&path, yaml).unwrap_or_else(|e| {
        panic!(
            "failed to write the smoke config {}: {e}. An absent file is NOT a benign fallback: \
             `load_or_create` would create one carrying `default_config()` — family \
             `iA Writer Mono S`, size 10 — and that family resolves under the pinned \
             FONTCONFIG_FILE, so every glyph in every OCR smoke would change.",
            path.display()
        )
    });
}

/// The `HOME` one smoke's app is given: the PARENT of `cwd`.
///
/// For a plain smoke that is the `<unique>` directory [`make_temp_cwd`] built, whose
/// fixed-name child `<unique>/project` is the cwd — so `title::display_title`
/// abbreviates the varying part away and the header bar renders exactly
/// `~/project`. See [`cage_command`] for why that constancy is load-bearing.
///
/// Borrows from `cwd` rather than allocating; `&Path` is an `AsRef<OsStr>`, which is
/// all `Command::env` needs.
pub(crate) fn smoke_home(cwd: &Path) -> &Path {
    cwd.parent().unwrap_or_else(|| {
        panic!(
            "smoke cwd {} has no parent directory, so no HOME can be derived for it. Every \
             smoke's cwd comes from `make_temp_cwd`, which always produces a fixed-name child of \
             a unique parent precisely so this is total; see `cage_command` for why HOME must be \
             that parent.",
            cwd.display()
        )
    })
}

/// The `wolf` command beside the app binary, `target/<profile>/wolf`, which a smoke runs to
/// reach the app over its open channel.
///
/// Cargo sets no `CARGO_BIN_EXE_wolf` for another package's tests, so it is found beside
/// `CARGO_BIN_EXE_wolf-gnome`, where the workspace build puts it. Panics, naming the build
/// command, when it is absent: a bare `cargo test -p wolf-gnome` does not build it.
pub(crate) fn wolf_command_bin() -> PathBuf {
    let wolf = Path::new(env!("CARGO_BIN_EXE_wolf-gnome")).with_file_name("wolf");
    assert!(
        wolf.is_file(),
        "the wolf command {} does not exist beside the app binary. Build it with `cargo build \
         -p wolf-core --bin wolf`; `cargo test -p wolf-gnome` alone does not.",
        wolf.display()
    );
    wolf
}

/// The FIXED name of the one directory every smoke of a `cargo test` invocation
/// shares as its `XDG_CACHE_HOME` — see [`smoke_shader_cache_dir`], which is where the
/// rationale lives, and where the measured limit on how far that sharing reaches is
/// written down.
///
/// Deliberately does NOT begin with [`TEMP_CWD_PREFIX`], but that is a NAMING rule and
/// nothing more. It is not named to survive a `wolf-gnome-smoke-*` glob sweep, which
/// it could not: `std::env::temp_dir()` follows `TMPDIR`, which `nix develop --command`
/// rewrites per invocation, so this directory already lives inside the same
/// per-invocation temp tree as the `wolf-gnome-smoke-*` cwds and any sweep of that tree
/// takes it too. The reason to keep the name distinct is that it is SHARED by every
/// smoke, so it must not be read as one more per-smoke artifact when someone is pairing
/// directories to runs in a post-mortem. Losing it costs one cold launch, which is time
/// spent in `wait_ready` and nothing else.
const SHARED_SHADER_CACHE_DIR: &str = "wolf-smoke-shader-cache";

/// The `XDG_CACHE_HOME` every smoke's app is given: ONE directory —
/// `<std::env::temp_dir()>/wolf-smoke-shader-cache` — deliberately **not** unique per
/// smoke and deliberately **not** deleted.
///
/// ## How far the sharing actually reaches (measured, and NARROWER than it looks)
///
/// Read this before relying on the word "shared". `std::env::temp_dir()` reads
/// `TMPDIR`, and `build.md` mandates that every invocation of this suite runs under
/// `nix develop --command`, which sets a FRESH per-invocation
/// `TMPDIR=/tmp/nix-shell.XXXXXX`. So this path is stable WITHIN one `cargo test`
/// invocation and moves to a brand-new, empty directory on the next one.
///
/// Measured directly, not inferred: a 100-iteration loop with one
/// `nix develop --command` per iteration created exactly 100 DISTINCT freshly-populated
/// 4.9 MB caches, none of them reused; three consecutive
/// `nix develop --command sh -c 'echo $TMPDIR'` calls returned `/tmp/nix-shell.NESmku`,
/// `/tmp/nix-shell.0Gs0Ux`, `/tmp/nix-shell.RcvfBt`; and 724 such leftover directories
/// were counted on this host.
///
/// So state honestly what this buys and what it does not. It buys: the first cage
/// smoke of an invocation pays a cold cache and the rest run warm. It does NOT buy:
/// warmth across invocations — the first smoke of EVERY invocation is cold, which is
/// acceptable because a cold cache costs launch time, not correctness (below).
///
/// ## Why this exists (measured, not inferred)
///
/// Before [`cage_command`] set `HOME`, the app under `cage` inherited the developer's
/// real `$HOME`, and therefore their real, long-warm `~/.cache`. Redirecting `HOME` to
/// the per-run [`smoke_home`] — which is load-bearing for OCR determinism and must not
/// be undone — silently made `$HOME/.cache` a FRESH directory on every smoke, so mesa
/// rebuilt its shader cache (`mesa_shader_cache` + `radv_builtin_shaders`, ~4.9 MB)
/// from scratch on every single launch. That is pure added latency between spawning
/// the app and the window being able to accept keys. Measured as the shortest fixed
/// pre-input sleep that let the first keystroke land (20 iterations per cell), warm
/// launches needed between 0.20 and 0.25 s and cold ones between 0.30 and 0.35 s.
///
/// ## Why one cold launch per invocation is ACCEPTABLE, not a defect to fix
///
/// Because no scenario types on a fixed budget: `wait_ready` waits for the app's own
/// readiness file, so a cold cache makes that wait about a tenth of a second longer
/// and changes nothing else. Cross-invocation warmth is therefore a BONUS, not a
/// requirement, and chasing a `TMPDIR`-proof location would be a design change bought
/// with no measured benefit.
///
/// ## Why sharing is SAFE here, and why it is shared ON PURPOSE
///
/// [`make_temp_cwd`] and [`smoke_state_dir`] are per-run precisely to stop one run's
/// state reaching the next. **A GPU shader cache is not application state.** It is
/// content-addressed — keyed by a hash of the shader source plus the driver build —
/// and purely DERIVED: a hit hands back the compiled form of the exact same input a
/// miss would have recompiled, so the only difference a warm cache can make is
/// elapsed time. It cannot carry a fixture file, a Neovim buffer, an MRU row, a swap
/// file or a saved window state from one smoke into the next, so none of the coupling those
/// two helpers exist to prevent is reachable through it.
///
/// So this is shared **deliberately**. Do not "fix" it into a per-smoke directory to
/// match its neighbours: every launch would then rebuild the shaders, a cost paid on
/// every smoke for no isolation it does not already have.
///
/// ## What else `XDG_CACHE_HOME` reaches, and what it does not
///
/// Not the captive Neovim: `wolf_core::nvim::spawn` pins the child's `XDG_CACHE_HOME`
/// (with the other three `XDG_*` dirs) under the per-run `WOLF_STATE_DIR` state root,
/// so nvim keeps its own isolated, per-smoke cache regardless of what is set here. Not
/// fontconfig: `FONTCONFIG_FILE` pins both the font directory and its cache dir. Not
/// `wolf-gnome` itself, which reads no cache directory at all — `state_dir()` resolves
/// `WOLF_STATE_DIR` first and everything durable the app writes lives there. What is
/// left is the GPU/toolkit derived-artifact caches, which is exactly the target.
///
/// The one shape worth naming: on a shared machine another user may already own this
/// path. `create_dir_all` still returns `Ok` for an existing directory, and an
/// unwritable cache directory is a cache MISS rather than an error, so the expected
/// degradation is back to today's cold behaviour — not a failed run. `create_dir_all`
/// is therefore the only thing that can panic here, and only if the path exists as a
/// non-directory.
///
/// **That bounded failure mode is why a FIXED name is acceptable rather than reckless.**
/// The worst case of a name collision is a cold cache, which costs launch time inside
/// `wait_ready` and nothing else. A per-user or per-run name would buy nothing, while
/// giving up the one property this directory exists for.
pub(crate) fn smoke_shader_cache_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(SHARED_SHADER_CACHE_DIR);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| {
        panic!(
            "failed to create the shared smoke shader cache dir {}: {e}. It is handed to every \
             smoke as XDG_CACHE_HOME so mesa's shader cache stays warm across runs; without it \
             every launch rebuilds ~4.9 MB of shaders and waits that much longer to become ready \
             for input. See `smoke_shader_cache_dir`.",
            dir.display()
        )
    });
    dir
}

/// [`SMOKE_APPEARANCE`] re-typed here as a LITERAL, per this binary's
/// re-declare-do-not-import discipline (the `config_seam` tests'
/// `EXPECT_FALLBACK_FONT_PT` precedent).
///
/// Reading the const and comparing it to itself would hold for whatever value it
/// took, including the one that inverts every OCR page in this binary. Stating
/// `dark` independently means a change to the shared pin fails HERE, loudly and in
/// microseconds, rather than at every OCR assertion later.
const EXPECT_SMOKE_APPEARANCE: &str = "dark";

/// Enforces mechanically that the SHARED seeded `wolf-config.yaml` — the one
/// [`cage_command`] hands every smoke — pins `appearance` to `dark`.
///
/// ## The premise, and why it needs a guard rather than a comment
///
/// Every OCR smoke reads a light-on-dark grid, which
/// `notes/crates-wolf-gnome-tests-smoke_headless-decisions.md#fixtures-and-ocr` records
/// as the reason the smokes keep sparse-text segmentation. That grid is the captive Neovim's
/// default colorscheme responding to `&background`, and the front-end pushes
/// `&background` from the configured `appearance`. So the seeded value sits
/// upstream of every OCR assertion at once — and it is written in [`write_smoke_config`], in a
/// different file from every assertion it can disarm. That distance is the same reason the
/// fixture-name guards exist.
///
/// ## The two ways the premise dies, and both are covered
///
/// **The key stops being emitted.** `appearance` is the one seeded field
/// `wolf_core`'s `ConfigSection` does NOT require: it carries a
/// `#[serde(default)]` of `auto`, so an omitted key is not a parse error and not a
/// fallback to `default_config()` either. The file still loads, every font field
/// still applies, and the appearance silently becomes `auto` — resolved against a
/// settings portal that does not exist under `cage`. Nothing else in this binary
/// would notice.
///
/// **The value is re-pinned.** A containment check alone cannot see that, since
/// `appearance: light` is just as present as `appearance: dark`. Hence the literal
/// [`EXPECT_SMOKE_APPEARANCE`] rather than a comparison against the const itself.
///
/// ## Falsifiers
///
/// Delete the ` appearance: {appearance}\n` fragment from the `format!` in
/// [`write_smoke_config`] — assertion 2 fires. Re-pin [`SMOKE_APPEARANCE`] to
/// `"light"` — assertion 1 fires, ahead of the OCR smokes that would otherwise
/// invert together with no single failure naming the cause.
///
/// ## What it needs
///
/// NO environment: no compositor, no `require_smoke_env`, no cage slot, no
/// subprocess, and — unlike
/// [`the_column_cap_cannot_bind_at_the_ocr_smokes_geometry`] — no pinned
/// `FONTCONFIG_FILE`, because it measures no cell. It writes into a fresh temp
/// directory through the same [`smoke_config_dir`] every smoke's `cage_command`
/// call goes through, so what it reads back is the artifact itself rather than a
/// re-derivation of it.
#[test]
fn the_shared_smoke_config_pins_the_appearance_every_ocr_smoke_assumes() {
    const GUARD: &str = "the_shared_smoke_config_pins_the_appearance_every_ocr_smoke_assumes";

    // --- Assertion 1: the VALUE, stated independently -------------------------
    assert_eq!(
        SMOKE_APPEARANCE, EXPECT_SMOKE_APPEARANCE,
        "{GUARD}: SMOKE_APPEARANCE is {SMOKE_APPEARANCE:?}, but every OCR smoke in this binary is \
         calibrated on a light-on-dark grid and {EXPECT_SMOKE_APPEARANCE:?} is what produces one. \
         It is also what Neovim already defaults to under `--embed`, which is why pinning it moves \
         no page at all. Re-pinning to \"light\" inverts every OCR page simultaneously, \
         and no single one of their failures would name this const as the cause — which is exactly \
         why the expected value is re-typed here instead of read from the pin."
    );

    // Assertion 2: the seeded file carries it, read through `smoke_config_dir` like `cage_command`.
    let cwd = make_temp_cwd();
    let dir = smoke_config_dir(&cwd);
    let path = dir.join(CONFIG_FILE_NAME);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{GUARD}: could not read the shared seeded config {} that `smoke_config_dir` just \
             wrote: {e}. That helper is infallible by construction (it panics on a failed write), \
             so an unreadable file here means the path it returned is not the path it wrote.",
            path.display()
        )
    });
    let key = format!("appearance: {EXPECT_SMOKE_APPEARANCE}");
    assert!(
        text.contains(&key),
        "{GUARD}: the shared seeded config {} does not carry {key:?}. Its contents were:\n{text}\n\
         `appearance` is the one seeded field `wolf_core`'s ConfigSection does NOT require — it \
         has a `#[serde(default)]` of `auto` — so an omitted key does NOT fail the parse and does \
         NOT fall back to `default_config()`. The file loads, every font field applies, and the \
         appearance silently becomes `auto`, resolved against a settings portal that does not \
         exist under `cage`. Every OCR smoke would then depend on the compositor's absent theme \
         state. Restore the `appearance: {{appearance}}` line in `write_smoke_config`'s `format!`.",
        path.display()
    );
}

/// The monospace family the app measures its cell metrics with.
///
/// This is the family [`smoke_config_dir`] SEEDS into every smoke's own
/// `wolf-config.yaml`, so the const and the value the app reads live in one file
/// and cannot drift apart. `crates/wolf-gnome/tests/paint_golden.rs` carries the
/// same local const because it measures headlessly and seeds no config.
///
/// It is not the family `wolf_core::default_config()` names. That one is
/// `iA Writer Mono S`, which the pinned `FONTCONFIG_FILE` also resolves — so a
/// smoke whose config went missing would render legibly in the WRONG typeface
/// rather than failing to render at all. If this const and the seeded file ever
/// disagree, [`cell_metrics_for_smoke`] silently measures a different cell size,
/// every derived pixel target lands in the wrong cell, and the exact-delta
/// assertions are what catch it — which is why their failure messages name this
/// const.
pub(crate) const SMOKE_FONT_FAMILY: &str = "DejaVu Sans Mono";

/// Writes the markdown fixtures a smoke owns into `cwd`, plus the
/// [`SIDEBAR_FILLER_FILES`] page-density fixture.
///
/// Before writing any, it checks each of `files` through
/// `fixture_guards::assert_fixture_registered`, so a smoke that OCRs its captures fails here,
/// before its cage starts, when a fixture it writes has no `RELAUNCH_FIXTURE_NAMES` row. The
/// fillers are not checked: `sidebar_filler_names_cannot_satisfy_any_smoke_assertion` guards
/// them.
///
/// Each `contents` is a whole file, newline-terminated here rather than by the
/// caller. Most callers pass a bare heading; the divider smoke's right-hand fixture
/// passes a heading plus a body (`divider_right_fixture_body`), and the
/// markdown-preview smoke's source passes a heading plus a paragraph, whose density
/// is for the WEB VIEW rather than for the editor grid.
///
/// The fillers are FIXTURE, not assertion: the asserted terms in both relaunch
/// smokes are sparse, light-on-dark EDITOR text, which is exactly the case
/// [`SIDEBAR_FILLER_COUNT`] documents — below the measured five-file floor
/// `tesseract` misclassifies isolated glyphs on a nearly-blank page. Nothing
/// asserts on a filler, and
/// `sidebar_filler_names_cannot_satisfy_any_smoke_assertion` is what keeps one
/// from satisfying an assertion by accident.
pub(crate) fn write_relaunch_fixtures(smoke: &str, cwd: &Path, files: &[(&str, &str)]) {
    for (name, _) in files {
        fixture_guards::assert_fixture_registered(smoke, name);
    }
    for (name, contents) in files {
        let path = cwd.join(name);
        std::fs::write(&path, format!("{contents}\n"))
            .unwrap_or_else(|e| panic!("{smoke}: failed to write fixture {}: {e}", path.display()));
    }
    for name in SIDEBAR_FILLER_FILES {
        let filler = cwd.join(name);
        std::fs::write(&filler, SIDEBAR_FILLER_BODY).unwrap_or_else(|e| {
            panic!("{smoke}: failed to write filler {}: {e}", filler.display())
        });
    }
}
