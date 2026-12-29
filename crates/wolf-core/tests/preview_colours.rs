//! Tests of a preview page's colours as core resolves them from the live colorscheme, each down
//! its fallback chain to `Normal`'s, as specs/markdown-stylesheet.md#colours gives them: what
//! `Snapshot::preview_colours` answers once Neovim has reported its groups on `wolf_theme`.
//!
//! Each case installs a colorscheme of its own, `wolftest`, from a temp directory it prepends to
//! `runtimepath` ([`install_scheme`]). The scheme clears every group, sets `g:colors_name`,
//! without which `:set background` does not re-source it, and never sets `background` itself. It
//! sets `Normal`, and every other group a chain reads explicitly: a colour, or `{}` for unset.
//!
//! Premises about Neovim, measured on the pinned 0.12.6 with `nvim --headless --clean`:
//!
//! - A group set to `{}` is defined and empty, so it reads unset and stops the walk from a
//!   treesitter group to its parent. A dotted name the colorscheme never defines reads its
//!   parent's colours (`@markup.quote.markdown` takes `@markup.quote`'s), and an earlier lookup of
//!   that name does not stop the walk.
//! - With `g:colors_name` set, `:set background=light` sources the colorscheme again, under the
//!   new `background`.
//! - `nvim_get_hl` reports at most one underline style: a group set to `underline` and
//!   `undercurl` reads `undercurl` alone. `nvim_set_hl` replaces a group's whole definition.
//! - The pinned Lighthouse, under `background=dark`, sets the link label's group to an underline
//!   and an `sp` of its palette's `commentFG`, with no colour, and `Normal` to its `foreground`
//!   on its `background`.
//!
//! `Search` and `CurSearch` are read as the grid draws them, from the highlight Neovim's
//! `hl_group_set` last named for each, so a plain `:hi` of either reaches the page with no
//! `ColorScheme`; `tools/nvim-probe.sh --ui 40x8 --wolf --only hl_group_set,hl_attr_define --ex
//! 'hi Search guifg=#123456 guibg=#abcdef'` prints the `hl_group_set` such a change sends.
//!
//! [`install_scheme`] refuses a scheme that sets one colour twice, so a colour taken from the
//! wrong group names that group in a failure. A link's face is the label group's alone, so the
//! schemes that set `@markup.link.markdown_inline` give it a colour no link may take. The
//! `wolf_theme` notification arrives out of band, so each case polls the snapshot
//! ([`wait_for_colours`]).
//!
//! Each case runs in process and, as `<name>_through_server`, on a session client, whose replica
//! takes the decoded notification from the server's `editor` records.
//!
//! | ID | Test |
//! | --- | --- |
//! | P1 | [`the_first_group_of_each_chain_gives_its_colour`] |
//! | P2 | [`each_colour_falls_back_to_the_next_group_of_its_chain`] |
//! | P3 | [`each_colour_falls_back_to_normal`] |
//! | P4 | [`a_treesitter_group_takes_its_parents_colour_until_it_defines_its_own`] |
//! | P5 | [`set_background_re_reports_the_colours`] |
//! | P6 | [`a_code_block_group_linked_at_a_markdown_filetype_is_reported`] |
//! | P7 | [`a_markdown_filetype_with_nothing_changed_sends_nothing`] |
//! | P8 | [`the_first_group_of_each_chain_gives_its_colour_through_server`] |
//! | P9 | [`each_colour_falls_back_to_the_next_group_of_its_chain_through_server`] |
//! | P10 | [`each_colour_falls_back_to_normal_through_server`] |
//! | P11 | [`a_treesitter_group_takes_its_parents_colour_until_it_defines_its_own_through_server`] |
//! | P12 | [`set_background_re_reports_the_colours_through_server`] |
//! | P13 | [`a_code_block_group_linked_at_a_markdown_filetype_is_reported_through_server`] |
//! | P14 | [`a_markdown_filetype_with_nothing_changed_sends_nothing_through_server`] |
//! | P15 | [`lighthouse_gives_a_link_normals_colour_and_a_comment_underline`] |
//! | P16 | [`lighthouse_gives_a_link_normals_colour_and_a_comment_underline_through_server`] |
//! | P17 | [`reverse_strikethrough_and_each_underline_style_reach_a_link`] |
//! | P18 | [`reverse_strikethrough_and_each_underline_style_reach_a_link_through_server`] |
//! | P19 | [`the_search_colours_are_the_grids_search_groups`] |
//! | P20 | [`a_reverse_search_group_resolves_as_the_grid_draws_it`] |
//! | P21 | [`the_search_colours_are_the_grids_search_groups_through_server`] |
//! | P22 | [`a_reverse_search_group_resolves_as_the_grid_draws_it_through_server`] |

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use common::{
    count_notifications, ex_command, notification_count, probe_values, resolve_test_runfile,
    FlushWaiter, DEFAULT_COLS, DEFAULT_ROWS, FLUSH_TIMEOUT, POLL_INTERVAL,
};
use wolf_core::{CoreApi, LinkFace, PreviewColours, Rgb, ThemeFace, UnderlineStyle};
use wolf_test_support::{Background, Lighthouse, LIGHTHOUSE_DIR_ENV};

/// The heading groups, level 1 to 6.
const HEADINGS: [&str; 6] = [
    "@markup.heading.1.markdown",
    "@markup.heading.2.markdown",
    "@markup.heading.3.markdown",
    "@markup.heading.4.markdown",
    "@markup.heading.5.markdown",
    "@markup.heading.6.markdown",
];

/// The link label's group, which gives a link its face.
const LINK_LABEL: &str = "@markup.link.label.markdown_inline";

/// The group of a link's brackets and destination, which a link's face never reads.
const LINK: &str = "@markup.link.markdown_inline";

/// Inline code's group.
const INLINE_CODE: &str = "@markup.raw.markdown_inline";

/// The code-block background chain's first group, orlando's.
const CODE_BLOCK: &str = "OrlandoCodeBlock";

/// The code-block background chain's second group.
const RAW_BLOCK: &str = "@markup.raw.block.markdown";

/// The block quote's group.
const QUOTE: &str = "@markup.quote.markdown";

/// The group of table borders and the rule.
const SEPARATOR: &str = "WinSeparator";

/// The group of the table header's background.
const STATUS_LINE: &str = "StatusLine";

/// The group of the search matches.
const SEARCH: &str = "Search";

/// The group of the current search match.
const CUR_SEARCH: &str = "CurSearch";

/// `Normal`'s `(fg, bg)` in [`full_scheme`].
const NORMAL_COLOURS: (u32, u32) = (0x00d0_d1d2, 0x0010_1112);

/// Each heading group's `(fg, bg)` in [`full_scheme`], level 1 to 6.
const HEADING_COLOURS: [(u32, u32); 6] = [
    (0x00e1_0101, 0x0021_0101),
    (0x00e2_0202, 0x0022_0202),
    (0x00e3_0303, 0x0023_0303),
    (0x00e4_0404, 0x0024_0404),
    (0x00e5_0505, 0x0025_0505),
    (0x00e6_0606, 0x0026_0606),
];

/// [`LINK_LABEL`]'s `(fg, bg)` in [`full_scheme`].
const LINK_LABEL_COLOURS: (u32, u32) = (0x004a_7001, 0x000a_7011);

/// [`LINK`]'s `(fg, bg)` in [`full_scheme`].
const LINK_COLOURS: (u32, u32) = (0x004b_7002, 0x000b_7012);

/// [`INLINE_CODE`]'s `(fg, bg)` in [`full_scheme`].
const INLINE_CODE_COLOURS: (u32, u32) = (0x006d_ce01, 0x002d_2e01);

/// [`CODE_BLOCK`]'s `(fg, bg)` in [`full_scheme`].
const CODE_BLOCK_COLOURS: (u32, u32) = (0x007c_7c01, 0x0025_2501);

/// [`RAW_BLOCK`]'s `(fg, bg)` in [`full_scheme`].
const RAW_BLOCK_COLOURS: (u32, u32) = (0x007d_7d02, 0x0026_2602);

/// [`QUOTE`]'s `(fg, bg)` in [`full_scheme`].
const QUOTE_COLOURS: (u32, u32) = (0x00ff_de01, 0x003f_3e01);

/// [`SEPARATOR`]'s `(fg, bg)` in [`full_scheme`].
const SEPARATOR_COLOURS: (u32, u32) = (0x007f_7f8c, 0x003f_3f4c);

/// [`STATUS_LINE`]'s `(fg, bg)` in [`full_scheme`].
const STATUS_LINE_COLOURS: (u32, u32) = (0x000c_0b05, 0x00c2_bfa5);

/// [`SEARCH`]'s `(fg, bg)` in [`full_scheme`].
const SEARCH_COLOURS: (u32, u32) = (0x005a_5a03, 0x001a_1a03);

/// [`CUR_SEARCH`]'s `(fg, bg)` in [`full_scheme`].
const CUR_SEARCH_COLOURS: (u32, u32) = (0x005b_5b04, 0x001b_1b04);

/// The colours P19 gives [`SEARCH`] after the scheme, with a plain `:hi`.
const SEARCH_CHANGED: (u32, u32) = (0x005c_5c05, 0x001c_1c05);

/// The one colour P20 gives a `reverse` [`SEARCH`], its foreground.
const SEARCH_REVERSED_FG: u32 = 0x0042_4207;

/// P4's `@markup.heading` foreground, the parent of every heading group.
const HEADING_PARENT_FG: u32 = 0x00cd_5c5c;

/// P4's `@markup.quote` foreground, the parent of [`QUOTE`].
const QUOTE_PARENT_FG: u32 = 0x00aa_bbcc;

/// The foreground P4 gives [`QUOTE`] itself, after the scheme.
const QUOTE_OWN_FG: u32 = 0x0001_0203;

/// P6's `CursorLine` background, which orlando's default link gives [`CODE_BLOCK`].
const CURSOR_LINE_BG: u32 = 0x0031_3a45;

/// What [`light_tone`] flips in each colour of the dark scheme.
const LIGHT_FLIP: u32 = 0x0080_8080;

/// P15's label foreground after Lighthouse, and its `sp`.
const STYLED_LABEL: (u32, u32) = (0x003c_9a01, 0x00b3_2c02);

/// P17's label foreground, which `reverse` makes the link's background.
const REVERSED_LABEL_FG: u32 = 0x005e_a103;

/// The key of Lighthouse's comment colour in its palettes, which its label's `sp` is.
const LIGHTHOUSE_COMMENT: &str = "commentFG";

/// One group a scheme sets: its name, its packed `fg`, `bg` and `sp`, `None` for a channel it
/// leaves unset, and the boolean attributes it sets true. A group with none of them is set to
/// `{}`, defined and empty.
#[derive(Clone, Copy, Debug)]
struct Def {
    group: &'static str,
    fg: Option<u32>,
    bg: Option<u32>,
    sp: Option<u32>,
    attrs: &'static [&'static str],
}

/// A group set to both colours.
const fn both(group: &'static str, (fg, bg): (u32, u32)) -> Def {
    Def {
        group,
        fg: Some(fg),
        bg: Some(bg),
        sp: None,
        attrs: &[],
    }
}

/// A group set to `{}`: defined, with no colour.
const fn unset(group: &'static str) -> Def {
    Def {
        group,
        fg: None,
        bg: None,
        sp: None,
        attrs: &[],
    }
}

/// A group set to a foreground alone.
const fn fg_only(group: &'static str, fg: u32) -> Def {
    Def {
        fg: Some(fg),
        ..unset(group)
    }
}

/// The colour channels `def` sets, by name.
fn channels(def: &Def) -> [(&'static str, Option<u32>); 3] {
    [("fg", def.fg), ("bg", def.bg), ("sp", def.sp)]
}

/// A link in `text` with nothing set: no background, no weight or style of its own, a solid
/// underline in its own colour and no strike.
fn plain_link(text: Rgb) -> LinkFace {
    LinkFace {
        text,
        background: None,
        bold: false,
        italic: false,
        underline: UnderlineStyle::Solid,
        underline_colour: text,
        strikethrough: false,
    }
}

/// A dark scheme's colour, unchanged.
fn dark_tone(packed: u32) -> u32 {
    packed
}

/// The light scheme's counterpart of a dark scheme's colour, distinct from every dark one.
fn light_tone(packed: u32) -> u32 {
    packed ^ LIGHT_FLIP
}

/// `Normal` and every group the chains read, each with both colours, each passed through `tone`.
fn full_scheme(tone: fn(u32) -> u32) -> Vec<Def> {
    let toned = |group, (fg, bg): (u32, u32)| both(group, (tone(fg), tone(bg)));
    let mut defs = vec![toned("Normal", NORMAL_COLOURS)];
    defs.extend(
        HEADINGS
            .iter()
            .zip(HEADING_COLOURS)
            .map(|(group, colours)| toned(group, colours)),
    );
    defs.extend([
        toned(LINK_LABEL, LINK_LABEL_COLOURS),
        toned(LINK, LINK_COLOURS),
        toned(INLINE_CODE, INLINE_CODE_COLOURS),
        toned(CODE_BLOCK, CODE_BLOCK_COLOURS),
        toned(RAW_BLOCK, RAW_BLOCK_COLOURS),
        toned(QUOTE, QUOTE_COLOURS),
        toned(SEPARATOR, SEPARATOR_COLOURS),
        toned(STATUS_LINE, STATUS_LINE_COLOURS),
        toned(SEARCH, SEARCH_COLOURS),
        toned(CUR_SEARCH, CUR_SEARCH_COLOURS),
    ]);
    defs
}

/// The colours [`full_scheme`] under `tone` gives a page: each chain's first group's, and a link
/// in the label's colours with a solid underline in its text's.
fn full_colours(tone: fn(u32) -> u32, dark: bool) -> PreviewColours {
    let colour = |packed: u32| Rgb::from_packed(tone(packed));
    PreviewColours {
        text: colour(NORMAL_COLOURS.0),
        background: colour(NORMAL_COLOURS.1),
        headings: HEADING_COLOURS.map(|(fg, _)| colour(fg)),
        link: LinkFace {
            background: Some(colour(LINK_LABEL_COLOURS.1)),
            ..plain_link(colour(LINK_LABEL_COLOURS.0))
        },
        code_text: colour(INLINE_CODE_COLOURS.0),
        code_background: colour(INLINE_CODE_COLOURS.1),
        block_background: colour(CODE_BLOCK_COLOURS.1),
        quote: colour(QUOTE_COLOURS.0),
        rule: colour(SEPARATOR_COLOURS.0),
        header_background: colour(STATUS_LINE_COLOURS.1),
        search_text: colour(SEARCH_COLOURS.0),
        search_background: colour(SEARCH_COLOURS.1),
        current_text: colour(CUR_SEARCH_COLOURS.0),
        current_background: colour(CUR_SEARCH_COLOURS.1),
        dark,
    }
}

/// Puts `def` in place of the group of its name in `defs`. Panics when `defs` sets no such group.
fn replace(defs: &mut [Def], def: Def) {
    let slot = defs
        .iter_mut()
        .find(|d| d.group == def.group)
        .unwrap_or_else(|| {
            panic!(
                "the scheme sets no {}, so there is none to replace",
                def.group
            )
        });
    *slot = def;
}

/// The Lua table entries of `defs`, one `{ name, attrs }` per line.
fn lua_defs(defs: &[Def]) -> String {
    defs.iter()
        .map(|def| {
            let attrs: Vec<String> = channels(def)
                .into_iter()
                .filter_map(|(key, value)| value.map(|v| format!("{key} = {v:#08x}")))
                .chain(def.attrs.iter().map(|attr| format!("{attr} = true")))
                .collect();
            format!("\t{{ {:?}, {{ {} }} }},", def.group, attrs.join(", "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Writes the `wolftest` colorscheme, which sets `dark_defs` under `background=dark` and
/// `light_defs`, or `dark_defs` when there are none, under `light`, prepends its directory to
/// `runtimepath` and runs `:colorscheme wolftest`. Panics when the scheme sets one colour twice.
/// The scheme lives as long as the returned directory.
fn install_scheme<C: CoreApi + ?Sized>(
    core: &C,
    dark_defs: &[Def],
    light_defs: Option<&[Def]>,
) -> tempfile::TempDir {
    let mut seen: BTreeMap<u32, String> = BTreeMap::new();
    for def in dark_defs.iter().chain(light_defs.unwrap_or_default()) {
        for (channel, value) in channels(def) {
            let Some(value) = value else { continue };
            let here = format!("{} {channel}", def.group);
            if let Some(first) = seen.insert(value, here.clone()) {
                panic!(
                    "premise: every colour the scheme sets is distinct, but {value:#08x} is both \
                     {first}'s and {here}'s"
                );
            }
        }
    }
    let dir = tempfile::tempdir().expect("failed to create the colorscheme dir");
    let colors = dir.path().join("colors");
    std::fs::create_dir(&colors).expect("failed to create the colors dir");
    let lua = format!(
        "vim.cmd(\"highlight clear\")\nvim.g.colors_name = \"wolftest\"\nlocal dark = {{\n{}\n}}\n\
         local light = {{\n{}\n}}\n\
         for _, def in ipairs(vim.o.background == \"light\" and light or dark) do\n\
         \tvim.api.nvim_set_hl(0, def[1], def[2])\nend\n",
        lua_defs(dark_defs),
        lua_defs(light_defs.unwrap_or(dark_defs)),
    );
    std::fs::write(colors.join("wolftest.lua"), lua).expect("failed to write wolftest.lua");
    ex_command(core, &format!("set rtp^={}", dir.path().display()));
    ex_command(core, "colorscheme wolftest");
    dir
}

/// `colour` as `#rrggbb`, with the group and channel of `defs` that set it, if any.
fn named(colour: Rgb, defs: &[Def]) -> String {
    let packed = (u32::from(colour.r) << 16) | (u32::from(colour.g) << 8) | u32::from(colour.b);
    let owner = defs.iter().find_map(|def| {
        channels(def)
            .into_iter()
            .find(|(_, value)| *value == Some(packed))
            .map(|(channel, _)| format!("{} {channel}", def.group))
    });
    let hex = format!("#{packed:06x}");
    owner.map_or_else(
        || format!("{hex}, set by no group"),
        |o| format!("{hex}, {o}"),
    )
}

/// Each field of `link` by name under `link.`, every colour [`named`] against `defs`.
fn link_fields(link: &LinkFace, defs: &[Def]) -> Vec<(String, String)> {
    vec![
        ("link.text".to_string(), named(link.text, defs)),
        (
            "link.background".to_string(),
            link.background
                .map_or_else(|| "none".to_string(), |bg| named(bg, defs)),
        ),
        ("link.bold".to_string(), link.bold.to_string()),
        ("link.italic".to_string(), link.italic.to_string()),
        (
            "link.underline".to_string(),
            format!("{:?}", link.underline),
        ),
        (
            "link.underline_colour".to_string(),
            named(link.underline_colour, defs),
        ),
        (
            "link.strikethrough".to_string(),
            link.strikethrough.to_string(),
        ),
    ]
}

/// Each field of `colours` by name, every colour [`named`] against `defs`.
fn fields(colours: &PreviewColours, defs: &[Def]) -> Vec<(String, String)> {
    let mut out = vec![
        ("text".to_string(), named(colours.text, defs)),
        ("background".to_string(), named(colours.background, defs)),
    ];
    for (level, heading) in colours.headings.iter().enumerate() {
        out.push((format!("headings[{level}]"), named(*heading, defs)));
    }
    out.extend(link_fields(&colours.link, defs));
    out.extend([
        ("code_text".to_string(), named(colours.code_text, defs)),
        (
            "code_background".to_string(),
            named(colours.code_background, defs),
        ),
        (
            "block_background".to_string(),
            named(colours.block_background, defs),
        ),
        ("quote".to_string(), named(colours.quote, defs)),
        ("rule".to_string(), named(colours.rule, defs)),
        (
            "header_background".to_string(),
            named(colours.header_background, defs),
        ),
        ("search_text".to_string(), named(colours.search_text, defs)),
        (
            "search_background".to_string(),
            named(colours.search_background, defs),
        ),
        (
            "current_text".to_string(),
            named(colours.current_text, defs),
        ),
        (
            "current_background".to_string(),
            named(colours.current_background, defs),
        ),
        ("dark".to_string(), colours.dark.to_string()),
    ]);
    out
}

/// Polls `core`'s snapshot until its preview colours are `want`. After [`FLUSH_TIMEOUT`] it
/// panics with `case` and each field that differs, every colour named by the group of `defs`
/// that sets it, or with the snapshot's `None`.
fn wait_for_colours<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    case: &str,
    want: PreviewColours,
    defs: &[Def],
) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let got = core.read_snapshot().preview_colours();
        if got == Some(want) {
            return;
        }
        if Instant::now() >= deadline {
            let Some(got) = got else {
                panic!(
                    "{case}: after {FLUSH_TIMEOUT:?} the snapshot still has no preview colours, \
                     so Neovim's Normal or a wolf_theme with its background never reached it"
                );
            };
            let wanted = fields(&want, defs);
            let differing: Vec<String> = fields(&got, defs)
                .into_iter()
                .zip(wanted)
                .filter(|(g, w)| g != w)
                .map(|((name, g), (_, w))| format!("{name}: got {g}; want {w}"))
                .collect();
            panic!(
                "{case}: after {FLUSH_TIMEOUT:?} the snapshot's preview colours differ from the \
                 chains' in {} field(s):\n{}",
                differing.len(),
                differing.join("\n")
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Neovim's background for `group` read through its links, `None` when unset.
fn nvim_bg<C: CoreApi + ?Sized>(core: &C, group: &str, probe: &Path) -> Option<u32> {
    let lookup = format!("vim.api.nvim_get_hl(0, {{name = '{group}', link = false}})");
    let expr = format!("luaeval(\"{lookup}.bg or -1\")");
    let value = probe_values(core, &[&expr], probe)
        .pop()
        .expect("probe_values returns one value per expression");
    let n: i64 = value
        .parse()
        .unwrap_or_else(|e| panic!("premise: Neovim reported {group}'s bg as {value:?}: {e}"));
    u32::try_from(n).ok()
}

/// Returns once every callback Neovim had scheduled before this call has run: it schedules one
/// that sets `g:wolf_test_mark` to `mark` and polls for it, as `vim.schedule` runs its callbacks in
/// the order they were scheduled. `mark` differs between calls in one case.
fn after_scheduled<C: CoreApi + ?Sized>(core: &C, mark: u32, probe: &Path) {
    ex_command(
        core,
        &format!("lua vim.schedule(function() vim.g.wolf_test_mark = {mark} end)"),
    );
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let seen = probe_values(core, &["get(g:, 'wolf_test_mark', 0)"], probe);
        if seen == [mark.to_string()] {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the callback scheduled to set g:wolf_test_mark to {mark} had not run after \
             {FLUSH_TIMEOUT:?}; the mark reads {seen:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Writes an empty `name` under `dir` and returns its path.
fn markdown_file(dir: &Path, name: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, "").expect("failed to write the Markdown file");
    path.display().to_string()
}

/// P1's body: with every group of every chain set, each colour is its chain's first group's.
fn first_group_case<C: CoreApi>(core: C, waiter: FlushWaiter) {
    let defs = full_scheme(dark_tone);
    let _scheme = install_scheme(&core, &defs, None);
    wait_for_colours(
        &core,
        &waiter,
        "every group of every chain set, under background=dark",
        full_colours(dark_tone, true),
        &defs,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// P1. Every group of every chain set, the later links included: each colour is its chain's
/// first group's, a link takes its label's colours with a solid underline in its text's and
/// nothing else, and the page is dark.
#[test]
fn the_first_group_of_each_chain_gives_its_colour() {
    let (core, waiter) = common::start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);
    first_group_case(core, waiter);
}

/// P8. P1 through a session server.
#[test]
fn the_first_group_of_each_chain_gives_its_colour_through_server() {
    let (client, waiter) = common::start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);
    first_group_case(client, waiter);
}

/// P2's body: with a chain's first group unset, its colour is the next group's, and a link with
/// its label unset is `Normal`'s, whatever `@markup.link.markdown_inline` sets.
fn next_group_case<C: CoreApi>(core: C, waiter: FlushWaiter) {
    let mut defs = full_scheme(dark_tone);
    replace(&mut defs, unset(LINK_LABEL));
    replace(&mut defs, unset(CODE_BLOCK));
    replace(&mut defs, fg_only(INLINE_CODE, INLINE_CODE_COLOURS.0));
    let _scheme = install_scheme(&core, &defs, None);
    let raw_block = Rgb::from_packed(RAW_BLOCK_COLOURS.1);
    let want = PreviewColours {
        link: plain_link(Rgb::from_packed(NORMAL_COLOURS.0)),
        block_background: raw_block,
        code_background: raw_block,
        ..full_colours(dark_tone, true)
    };
    wait_for_colours(
        &core,
        &waiter,
        "the link label and OrlandoCodeBlock set {} and inline code with no bg",
        want,
        &defs,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// P2. With `@markup.link.label.markdown_inline` and `OrlandoCodeBlock` set `{}`, and inline code
/// with a foreground only, the link takes `Normal`'s foreground with a solid underline in it and no
/// background, never `@markup.link.markdown_inline`'s colours, and both code backgrounds take
/// `@markup.raw.block.markdown`'s.
#[test]
fn each_colour_falls_back_to_the_next_group_of_its_chain() {
    let (core, waiter) = common::start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);
    next_group_case(core, waiter);
}

/// P9. P2 through a session server.
#[test]
fn each_colour_falls_back_to_the_next_group_of_its_chain_through_server() {
    let (client, waiter) = common::start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);
    next_group_case(client, waiter);
}

/// P3's body: with every group but `Normal` unset, every colour is `Normal`'s.
fn normal_case<C: CoreApi>(core: C, waiter: FlushWaiter) {
    let mut defs = vec![both("Normal", NORMAL_COLOURS)];
    defs.extend(HEADINGS.map(unset));
    defs.extend(
        [
            LINK_LABEL,
            LINK,
            INLINE_CODE,
            CODE_BLOCK,
            RAW_BLOCK,
            QUOTE,
            SEPARATOR,
            STATUS_LINE,
            SEARCH,
            CUR_SEARCH,
        ]
        .map(unset),
    );
    let _scheme = install_scheme(&core, &defs, None);
    let text = Rgb::from_packed(NORMAL_COLOURS.0);
    let background = Rgb::from_packed(NORMAL_COLOURS.1);
    let want = PreviewColours {
        text,
        background,
        headings: [text; 6],
        link: plain_link(text),
        code_text: text,
        code_background: background,
        block_background: background,
        quote: text,
        rule: text,
        header_background: background,
        search_text: text,
        search_background: background,
        current_text: text,
        current_background: background,
        dark: true,
    };
    wait_for_colours(
        &core,
        &waiter,
        "every group a chain reads set {}, Normal alone with colours",
        want,
        &defs,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// P3. With every group the scheme sets but `Normal` set `{}`, `Search` and `CurSearch` among them,
/// every text colour is `Normal`'s foreground, every background `Normal`'s background, and a
/// link, in `Normal`'s colour, is underlined in it.
#[test]
fn each_colour_falls_back_to_normal() {
    let (core, waiter) = common::start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);
    normal_case(core, waiter);
}

/// P10. P3 through a session server.
#[test]
fn each_colour_falls_back_to_normal_through_server() {
    let (client, waiter) = common::start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);
    normal_case(client, waiter);
}

/// P4's body: an undefined treesitter group takes its parent's colour until it gets its own.
fn parent_case<C: CoreApi>(core: C, waiter: FlushWaiter) {
    let mut defs: Vec<Def> = full_scheme(dark_tone)
        .into_iter()
        .filter(|def| def.group != QUOTE && !HEADINGS.contains(&def.group))
        .collect();
    defs.extend([
        fg_only("@markup.heading", HEADING_PARENT_FG),
        fg_only("@markup.quote", QUOTE_PARENT_FG),
    ]);
    let mut all = defs.clone();
    all.push(fg_only(QUOTE, QUOTE_OWN_FG));
    let _scheme = install_scheme(&core, &defs, None);
    let parents = PreviewColours {
        headings: [Rgb::from_packed(HEADING_PARENT_FG); 6],
        quote: Rgb::from_packed(QUOTE_PARENT_FG),
        ..full_colours(dark_tone, true)
    };
    wait_for_colours(
        &core,
        &waiter,
        "@markup.heading and @markup.quote set, their .markdown names undefined",
        parents,
        &all,
    );

    ex_command(
        &core,
        &format!("lua vim.api.nvim_set_hl(0, '{QUOTE}', {{ fg = {QUOTE_OWN_FG:#08x} }})"),
    );
    ex_command(&core, "doautocmd ColorScheme");
    let own = PreviewColours {
        quote: Rgb::from_packed(QUOTE_OWN_FG),
        ..parents
    };
    wait_for_colours(
        &core,
        &waiter,
        "@markup.quote.markdown then set to a colour of its own",
        own,
        &all,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// P4. A colorscheme that sets `@markup.quote` and `@markup.heading` but none of their `.markdown`
/// names gives the quote and every heading the parents' colours, and once
/// `@markup.quote.markdown` gets a colour of its own, the quote takes it.
#[test]
fn a_treesitter_group_takes_its_parents_colour_until_it_defines_its_own() {
    let (core, waiter) = common::start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);
    parent_case(core, waiter);
}

/// P11. P4 through a session server.
#[test]
fn a_treesitter_group_takes_its_parents_colour_until_it_defines_its_own_through_server() {
    let (client, waiter) = common::start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);
    parent_case(client, waiter);
}

/// P5's body: `:set background=light` reports the scheme's light colours and a light page.
fn background_case<C: CoreApi>(core: C, waiter: FlushWaiter) {
    let dark_defs = full_scheme(dark_tone);
    let light_defs = full_scheme(light_tone);
    let _scheme = install_scheme(&core, &dark_defs, Some(&light_defs));
    let both_tones: Vec<Def> = dark_defs.iter().chain(&light_defs).copied().collect();
    wait_for_colours(
        &core,
        &waiter,
        "wolftest under background=dark",
        full_colours(dark_tone, true),
        &both_tones,
    );

    ex_command(&core, "set background=light");
    wait_for_colours(
        &core,
        &waiter,
        ":set background=light, which sources wolftest's light branch",
        full_colours(light_tone, false),
        &both_tones,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// P5. From `wolftest` under `background=dark`, `:set background=light` re-sources the scheme,
/// whose light branch sets other colours, and the snapshot reports them and a light page.
#[test]
fn set_background_re_reports_the_colours() {
    let (core, waiter) = common::start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);
    background_case(core, waiter);
}

/// P12. P5 through a session server.
#[test]
fn set_background_re_reports_the_colours_through_server() {
    let (client, waiter) = common::start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);
    background_case(client, waiter);
}

/// P6's body: a link orlando's way at a markdown `FileType` reaches the code-block background.
fn filetype_link_case<C: CoreApi>(core: C, waiter: FlushWaiter) {
    let mut defs: Vec<Def> = full_scheme(dark_tone)
        .into_iter()
        .filter(|def| def.group != CODE_BLOCK)
        .collect();
    defs.push(Def {
        bg: Some(CURSOR_LINE_BG),
        ..unset("CursorLine")
    });
    let _scheme = install_scheme(&core, &defs, None);
    let before = PreviewColours {
        block_background: Rgb::from_packed(RAW_BLOCK_COLOURS.1),
        ..full_colours(dark_tone, true)
    };
    wait_for_colours(
        &core,
        &waiter,
        "OrlandoCodeBlock left untouched by the scheme, before any markdown FileType",
        before,
        &defs,
    );

    ex_command(
        &core,
        "lua vim.api.nvim_create_autocmd('FileType', { pattern = 'markdown', callback = \
         function() vim.api.nvim_set_hl(0, 'OrlandoCodeBlock', { link = 'CursorLine', \
         default = true }) end })",
    );
    let dir = tempfile::tempdir().expect("failed to create the Markdown dir");
    ex_command(
        &core,
        &format!("edit {}", markdown_file(dir.path(), "a.md")),
    );
    let probe = dir.path().join("probe.txt");
    let linked = nvim_bg(&core, CODE_BLOCK, &probe);
    assert_eq!(
        linked,
        Some(CURSOR_LINE_BG),
        "premise: after :edit a.md the test's FileType autocmd links OrlandoCodeBlock to \
         CursorLine, so Neovim reads its bg as CursorLine's {CURSOR_LINE_BG:#08x}; Neovim reads \
         {linked:?}"
    );
    let after = PreviewColours {
        block_background: Rgb::from_packed(CURSOR_LINE_BG),
        ..before
    };
    wait_for_colours(
        &core,
        &waiter,
        ":edit a.md, at whose FileType OrlandoCodeBlock is linked to CursorLine",
        after,
        &defs,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// P6. A colorscheme that leaves `OrlandoCodeBlock` alone gives a code block
/// `@markup.raw.block.markdown`'s background, and once a markdown buffer's `FileType` links the
/// group to `CursorLine`, as orlando does when it attaches, `CursorLine`'s, with no other change.
#[test]
fn a_code_block_group_linked_at_a_markdown_filetype_is_reported() {
    let (core, waiter) = common::start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);
    filetype_link_case(core, waiter);
}

/// P13. P6 through a session server.
#[test]
fn a_code_block_group_linked_at_a_markdown_filetype_is_reported_through_server() {
    let (client, waiter) = common::start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);
    filetype_link_case(client, waiter);
}

/// P7's body: a markdown `FileType` that changes no colour sends no `wolf_theme`.
fn unchanged_filetype_case<C: CoreApi>(core: C, waiter: FlushWaiter) {
    let defs = full_scheme(dark_tone);
    let _scheme = install_scheme(&core, &defs, None);
    wait_for_colours(
        &core,
        &waiter,
        "wolftest before the markdown buffers",
        full_colours(dark_tone, true),
        &defs,
    );
    let dir = tempfile::tempdir().expect("failed to create the Markdown dir");
    let probe = dir.path().join("probe.txt");
    ex_command(
        &core,
        &format!("edit {}", markdown_file(dir.path(), "a.md")),
    );
    after_scheduled(&core, 1, &probe);

    count_notifications(&core);
    ex_command(
        &core,
        &format!("edit {}", markdown_file(dir.path(), "b.md")),
    );
    after_scheduled(&core, 2, &probe);
    let filetype = probe_values(&core, &["&filetype"], &probe);
    assert_eq!(
        filetype,
        ["markdown"],
        "premise: :edit b.md gives its buffer the markdown filetype, so its FileType fired; \
         &filetype reads {filetype:?}"
    );
    let sent = notification_count(&core, "wolf_theme", &probe);
    assert_eq!(
        sent, 0,
        "a markdown buffer's FileType that changes no colour must send no wolf_theme, since each \
         one drops core's code-block highlights; left is how many Neovim sent after :edit b.md \
         and every callback it had scheduled"
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// P7. Once the colours have settled, opening another Markdown file sends no `wolf_theme`.
#[test]
fn a_markdown_filetype_with_nothing_changed_sends_nothing() {
    let (core, waiter) = common::start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);
    unchanged_filetype_case(core, waiter);
}

/// P14. P7 through a session server.
#[test]
fn a_markdown_filetype_with_nothing_changed_sends_nothing_through_server() {
    let (client, waiter) = common::start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);
    unchanged_filetype_case(client, waiter);
}

/// Polls `core`'s snapshot until `wolf_theme`'s report of the link label's group is `want`. After
/// [`FLUSH_TIMEOUT`] it panics with `case`, the report and `want`.
fn wait_for_label<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    case: &str,
    want: ThemeFace,
) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let got = core.read_snapshot().theme.preview.link_label;
        if got == want {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{case}: after {FLUSH_TIMEOUT:?} the snapshot's report of {LINK_LABEL} is not the \
             group Neovim holds, so init.lua reports or core decodes the label's colours or \
             attributes wrongly.\n   got: {got:?}\n  want: {want:?}"
        );
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Polls `core`'s snapshot until its preview colours give body text `text` and a link `want`.
/// After [`FLUSH_TIMEOUT`] it panics with `case` and each field that differs, every colour named
/// by the group of `defs` that sets it, or with the snapshot's `None`.
fn wait_for_link<C: CoreApi + ?Sized>(
    core: &C,
    waiter: &FlushWaiter,
    case: &str,
    text: Rgb,
    want: LinkFace,
    defs: &[Def],
) {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    loop {
        let got = core.read_snapshot().preview_colours();
        if got.is_some_and(|colours| colours.text == text && colours.link == want) {
            return;
        }
        if Instant::now() >= deadline {
            let Some(got) = got else {
                panic!(
                    "{case}: after {FLUSH_TIMEOUT:?} the snapshot still has no preview colours, \
                     so Neovim's Normal or a wolf_theme with its background never reached it"
                );
            };
            let mut wanted = vec![("text".to_string(), named(text, defs))];
            wanted.extend(link_fields(&want, defs));
            let mut found = vec![("text".to_string(), named(got.text, defs))];
            found.extend(link_fields(&got.link, defs));
            let differing: Vec<String> = found
                .into_iter()
                .zip(wanted)
                .filter(|(g, w)| g != w)
                .map(|((name, g), (_, w))| format!("{name}: got {g}; want {w}"))
                .collect();
            panic!(
                "{case}: after {FLUSH_TIMEOUT:?} the snapshot's link face differs from the one \
                 the label's group gives in {} field(s):\n{}",
                differing.len(),
                differing.join("\n")
            );
        }
        waiter.drain();
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// P15's body: Lighthouse's label gives a link `Normal`'s colour and a solid underline in its
/// comment colour, and a scheme whose label sets more moves the face to it.
fn lighthouse_case<C: CoreApi>(core: C, waiter: FlushWaiter) {
    let tree = resolve_test_runfile(LIGHTHOUSE_DIR_ENV).unwrap_or_else(|| {
        panic!(
            "premise: {LIGHTHOUSE_DIR_ENV} names no Lighthouse tree; Bazel's preview_colours \
             target stages //bazel/lighthouse:lighthouse_tree and the Linux devShell exports it"
        )
    });
    let lighthouse = Lighthouse::load(&tree);
    let colours = lighthouse.path().parent().and_then(Path::parent);
    let colours = colours
        .and_then(|root| root.canonicalize().ok())
        .unwrap_or_else(|| {
            panic!(
                "premise: {} sits in no colors/ directory of a tree that resolves",
                lighthouse.path().display()
            )
        });
    let palette = |key: &str| lighthouse.colour(Background::Dark, key);
    let (foreground, background) = (palette("foreground"), palette("background"));
    let comment = palette(LIGHTHOUSE_COMMENT);
    let defs = [
        both("Normal", (foreground, background)),
        Def {
            sp: Some(comment),
            ..unset(LINK_LABEL)
        },
    ];
    ex_command(&core, "set background=dark");
    ex_command(&core, &format!("set rtp^={}", colours.display()));
    ex_command(&core, "colorscheme lighthouse");
    wait_for_label(
        &core,
        &waiter,
        "Lighthouse under background=dark",
        ThemeFace {
            sp: Some(Rgb::from_packed(comment)),
            underline: Some(UnderlineStyle::Solid),
            ..ThemeFace::default()
        },
    );
    let text = Rgb::from_packed(foreground);
    wait_for_link(
        &core,
        &waiter,
        "Lighthouse under background=dark",
        text,
        LinkFace {
            underline_colour: Rgb::from_packed(comment),
            ..plain_link(text)
        },
        &defs,
    );

    let (label_fg, label_sp) = STYLED_LABEL;
    let styled = [
        both("Normal", NORMAL_COLOURS),
        Def {
            fg: Some(label_fg),
            sp: Some(label_sp),
            attrs: &["bold", "italic", "undercurl"],
            ..unset(LINK_LABEL)
        },
    ];
    let _scheme = install_scheme(&core, &styled, None);
    let case = ":colorscheme wolftest, whose label is bold italic undercurl in its fg and sp";
    wait_for_label(
        &core,
        &waiter,
        case,
        ThemeFace {
            fg: Some(Rgb::from_packed(label_fg)),
            sp: Some(Rgb::from_packed(label_sp)),
            bold: true,
            italic: true,
            underline: Some(UnderlineStyle::Wavy),
            ..ThemeFace::default()
        },
    );
    wait_for_link(
        &core,
        &waiter,
        case,
        Rgb::from_packed(NORMAL_COLOURS.0),
        LinkFace {
            bold: true,
            italic: true,
            underline: UnderlineStyle::Wavy,
            underline_colour: Rgb::from_packed(label_sp),
            ..plain_link(Rgb::from_packed(label_fg))
        },
        &styled,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// P15. Under the pinned Lighthouse, whose label sets an underline and an `sp` but no colour, the
/// label's report holds just those, and a link is in `Normal`'s foreground with a solid underline
/// in Lighthouse's `commentFG`. After `:colorscheme` to a scheme whose label is bold, italic and
/// undercurl in a colour and an `sp` of its own, the report and the link take each of them.
#[test]
fn lighthouse_gives_a_link_normals_colour_and_a_comment_underline() {
    let (core, waiter) = common::start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);
    lighthouse_case(core, waiter);
}

/// P16. P15 through a session server.
#[test]
fn lighthouse_gives_a_link_normals_colour_and_a_comment_underline_through_server() {
    let (client, waiter) = common::start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);
    lighthouse_case(client, waiter);
}

/// P17's body: `reverse` swaps a link's colours over `Normal`'s, `strikethrough` reaches it, and
/// each underline style the label sets is the link's.
fn attributes_case<C: CoreApi>(core: C, waiter: FlushWaiter) {
    let defs = [
        both("Normal", NORMAL_COLOURS),
        Def {
            fg: Some(REVERSED_LABEL_FG),
            attrs: &["reverse", "strikethrough", "underdouble"],
            ..unset(LINK_LABEL)
        },
    ];
    let _scheme = install_scheme(&core, &defs, None);
    let case = "wolftest's label reverse, struck through and underdouble in an fg of its own";
    wait_for_label(
        &core,
        &waiter,
        case,
        ThemeFace {
            fg: Some(Rgb::from_packed(REVERSED_LABEL_FG)),
            underline: Some(UnderlineStyle::Double),
            strikethrough: true,
            reverse: true,
            ..ThemeFace::default()
        },
    );
    let (text, background) = (
        Rgb::from_packed(NORMAL_COLOURS.0),
        Rgb::from_packed(NORMAL_COLOURS.1),
    );
    wait_for_link(
        &core,
        &waiter,
        case,
        text,
        LinkFace {
            background: Some(Rgb::from_packed(REVERSED_LABEL_FG)),
            underline: UnderlineStyle::Double,
            strikethrough: true,
            ..plain_link(background)
        },
        &defs,
    );

    for (attr, style) in [
        ("underdotted", UnderlineStyle::Dotted),
        ("underdashed", UnderlineStyle::Dashed),
    ] {
        ex_command(
            &core,
            &format!("lua vim.api.nvim_set_hl(0, '{LINK_LABEL}', {{ {attr} = true }})"),
        );
        ex_command(&core, "doautocmd ColorScheme");
        wait_for_link(
            &core,
            &waiter,
            &format!("the label then set to {attr} alone"),
            text,
            LinkFace {
                underline: style,
                ..plain_link(text)
            },
            &defs,
        );
    }
    core.shutdown().expect("shutdown should be Ok");
}

/// P17. A label set to `reverse`, `strikethrough` and `underdouble` in a foreground of its own is
/// reported with each, and gives a link `Normal`'s background as its colour, the label's
/// foreground as its background, a double underline in its colour and a strike. Set to
/// `underdotted` alone and then `underdashed` alone, it gives a link in `Normal`'s foreground with
/// a dotted and then a dashed underline in it, and no background or strike.
#[test]
fn reverse_strikethrough_and_each_underline_style_reach_a_link() {
    let (core, waiter) = common::start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);
    attributes_case(core, waiter);
}

/// P18. P17 through a session server.
#[test]
fn reverse_strikethrough_and_each_underline_style_reach_a_link_through_server() {
    let (client, waiter) = common::start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);
    attributes_case(client, waiter);
}

/// P19's body: the scheme's `Search` and `CurSearch` give the four search colours, and a plain
/// `nvim_set_hl` of `Search` after it changes the matches' two and leaves the current match's.
fn search_groups_case<C: CoreApi>(core: C, waiter: FlushWaiter) {
    let defs = full_scheme(dark_tone);
    let _scheme = install_scheme(&core, &defs, None);
    wait_for_colours(
        &core,
        &waiter,
        "every group of every chain set, Search and CurSearch with colours of their own",
        full_colours(dark_tone, true),
        &defs,
    );

    ex_command(
        &core,
        &format!(
            "lua vim.api.nvim_set_hl(0, '{SEARCH}', {{ fg = {:#08x}, bg = {:#08x} }})",
            SEARCH_CHANGED.0, SEARCH_CHANGED.1
        ),
    );
    let mut all = defs.clone();
    all.push(both("Search, changed", SEARCH_CHANGED));
    let changed = PreviewColours {
        search_text: Rgb::from_packed(SEARCH_CHANGED.0),
        search_background: Rgb::from_packed(SEARCH_CHANGED.1),
        ..full_colours(dark_tone, true)
    };
    wait_for_colours(
        &core,
        &waiter,
        "Search changed by nvim_set_hl with no ColorScheme, CurSearch left as the scheme set it",
        changed,
        &all,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// P19. The scheme's `Search` gives the matches' text and background, and `CurSearch` the current
/// match's, each its own and not the other's; a later change to `Search` alone, with no
/// `ColorScheme`, reaches the matches' colours and leaves the current match's.
#[test]
fn the_search_colours_are_the_grids_search_groups() {
    let (core, waiter) = common::start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);
    search_groups_case(core, waiter);
}

/// P21. P19 through a session server.
#[test]
fn the_search_colours_are_the_grids_search_groups_through_server() {
    let (client, waiter) = common::start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);
    search_groups_case(client, waiter);
}

/// P20's body: a `reverse` `Search` with a foreground alone, and a `CurSearch` with colours of its
/// own that a plain `nvim_set_hl` then sets `{}`.
fn reverse_case<C: CoreApi>(core: C, waiter: FlushWaiter) {
    let mut defs = full_scheme(dark_tone);
    replace(&mut defs, fg_only(SEARCH, SEARCH_REVERSED_FG));
    let _scheme = install_scheme(&core, &defs, None);
    ex_command(
        &core,
        &format!(
            "lua vim.api.nvim_set_hl(0, '{SEARCH}', {{ fg = {SEARCH_REVERSED_FG:#08x}, reverse = \
             true }})"
        ),
    );
    let text = Rgb::from_packed(NORMAL_COLOURS.0);
    let background = Rgb::from_packed(NORMAL_COLOURS.1);
    let own = PreviewColours {
        search_text: background,
        search_background: Rgb::from_packed(SEARCH_REVERSED_FG),
        ..full_colours(dark_tone, true)
    };
    wait_for_colours(
        &core,
        &waiter,
        "Search reverse with a fg alone, so Normal's bg fills its bg before the swap, and \
         CurSearch with colours of its own",
        own,
        &defs,
    );

    ex_command(
        &core,
        &format!("lua vim.api.nvim_set_hl(0, '{CUR_SEARCH}', {{}})"),
    );
    let cleared = PreviewColours {
        current_text: text,
        current_background: background,
        ..own
    };
    wait_for_colours(
        &core,
        &waiter,
        "CurSearch then set {} by nvim_set_hl with no ColorScheme, Search left as it was",
        cleared,
        &defs,
    );
    core.shutdown().expect("shutdown should be Ok");
}

/// P20. A `reverse` `Search` that sets only a foreground draws its matches in `Normal`'s
/// background on that foreground, `Normal`'s filling the channel it leaves unset before the swap,
/// as the grid draws them; and a `CurSearch` with colours of its own draws the current match in
/// them, and once it is set `{}`, in `Normal`'s.
#[test]
fn a_reverse_search_group_resolves_as_the_grid_draws_it() {
    let (core, waiter) = common::start_core_sized(DEFAULT_COLS, DEFAULT_ROWS);
    reverse_case(core, waiter);
}

/// P22. P20 through a session server.
#[test]
fn a_reverse_search_group_resolves_as_the_grid_draws_it_through_server() {
    let (client, waiter) = common::start_served_sized(DEFAULT_COLS, DEFAULT_ROWS);
    reverse_case(client, waiter);
}
