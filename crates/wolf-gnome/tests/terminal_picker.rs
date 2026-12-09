//! Table-driven tests for `terminal_picker`'s pure half: a row's title, how a typed query
//! narrows the rows, each mode's placeholder, and when a picker refuses to open.
//!
//! No display, no Neovim and no session: every terminal is a hand-built `TerminalInfo`, and
//! every expected value is written out by hand. The cases are `TerminalPickerSeamTests.swift`'s,
//! with its home, ids and queries. What the lists do with these answers is the terminal-picker
//! cage smoke's.

use std::path::PathBuf;

use wolf_core::{TerminalId, TerminalInfo};
use wolf_gnome::terminal_picker::{open_refusal, rows, title, Mode};

/// The home directory every case abbreviates against.
const HOME: &str = "/Users/u";

/// A running terminal, hidden; `cwd` of `""` is an unknown directory.
fn terminal(id: u64, program: &str, cwd: &str, running: bool) -> TerminalInfo {
    TerminalInfo {
        id: TerminalId(id),
        program: program.to_owned(),
        cwd: (!cwd.is_empty()).then(|| PathBuf::from(cwd)),
        running,
        win: None,
        in_drawer: false,
    }
}

/// One terminal of each kind a row tells apart, in id order: under home at a prompt, under
/// home with a program running, an unknown directory at a prompt and running, and outside
/// home.
fn terminals() -> Vec<TerminalInfo> {
    vec![
        terminal(1, "sh", "/Users/u/proj", false),
        terminal(2, "zsh", "/Users/u/proj", true),
        terminal(3, "sh", "", false),
        terminal(4, "sh", "", true),
        terminal(5, "sh", "/tmp/x", false),
    ]
}

/// The title of each of [`terminals`], by id, written by hand.
const TITLES: [(u64, &str); 5] = [
    (1, "sh  ~/proj"),
    (2, "zsh  ~/proj  (running)"),
    (3, "sh"),
    (4, "sh  (running)"),
    (5, "sh  /tmp/x"),
];

/// A row names the terminal's program, then its directory with home as `~`, then whether a
/// program runs in it; an unknown directory is left out, and one outside home is verbatim.
#[test]
fn a_title_names_the_program_its_directory_and_a_running_program() {
    let got: Vec<(u64, String)> = terminals()
        .iter()
        .map(|terminal| (terminal.id.0, title(terminal, HOME)))
        .collect();
    let want: Vec<(u64, String)> = TITLES
        .iter()
        .map(|(id, text)| (*id, (*text).to_owned()))
        .collect();
    assert_eq!(
        got, want,
        "the titles of terminals 1 to 5 under home {HOME} are {got:?}, want {want:?}. A zsh row \
         with no \"(running)\" means a running program is not shown; \"/Users/u/proj\" where \
         \"~/proj\" is wanted that home is not abbreviated; a trailing separator on a bare \
         \"sh\" that an unknown directory is not left out"
    );
}

/// A query keeps the rows whose title holds every whitespace-separated word of it, ignoring
/// case, in the terminals' order; an empty or blank query keeps every row.
#[test]
fn a_query_keeps_the_rows_holding_every_word_ignoring_case() {
    let cases: [(&str, &[u64], &str); 5] = [
        (
            "",
            &[1, 2, 3, 4, 5],
            "an empty query must keep every row in id order",
        ),
        (
            "  ",
            &[1, 2, 3, 4, 5],
            "a blank query must keep every row, as an empty one does",
        ),
        (
            "PROJ",
            &[1, 2],
            "an upper-case word must match the lower-case ~/proj: [] means case is not ignored",
        ),
        (
            "zsh run",
            &[2],
            "a row must hold every word: [2, 4] means any one word keeps a row, as sh  (running) \
             holds run alone",
        ),
        ("nomatch", &[], "a word no title holds must keep no row"),
    ];
    let terminals = terminals();
    for (query, ids, meaning) in cases {
        let kept = rows(&terminals, query, HOME);
        let kept_ids: Vec<u64> = kept.iter().map(|row| row.id.0).collect();
        assert_eq!(
            kept_ids, ids,
            "query {query:?} kept ids {kept_ids:?}, want {ids:?}: {meaning}"
        );
        for row in &kept {
            let want = TITLES
                .iter()
                .find(|(id, _)| *id == row.id.0)
                .map(|(_, text)| *text);
            assert_eq!(
                Some(row.title.as_str()),
                want,
                "row {} under query {query:?} reads {:?}, want {want:?}: a row must show its \
                 terminal's title, the text the query was matched against",
                row.id.0,
                row.title
            );
        }
    }
}

/// Each mode's empty search entry names what choosing a row does, so the destructive picker
/// never reads as Show Terminal's.
#[test]
fn each_mode_has_its_own_placeholder() {
    for (mode, want) in [
        (Mode::Show, "Show terminal…"),
        (Mode::Kill, "Kill terminal…"),
    ] {
        let got = mode.placeholder();
        assert_eq!(
            got, want,
            "the {mode:?} picker's placeholder is {got:?}, want {want:?}: the other mode's text \
             means the two pickers read alike, so a user cannot tell the picker that hangs a \
             terminal up from the one that shows it"
        );
    }
}

/// A tab with no running terminal refuses each picker with that mode's own message, and a tab
/// with one opens either.
#[test]
fn a_tab_with_no_running_terminal_refuses_and_a_listed_one_opens() {
    let empty: [TerminalInfo; 0] = [];
    for (mode, want) in [
        (
            Mode::Show,
            "no terminal shown: this tab has no running terminal",
        ),
        (
            Mode::Kill,
            "no terminal killed: this tab has no running terminal",
        ),
    ] {
        let got = open_refusal(mode, &empty);
        assert_eq!(
            got,
            Some(want),
            "the {mode:?} picker over a tab with no running terminal answers {got:?}, want \
             Some({want:?}): None means it opens an empty list rather than refusing; the other \
             mode's message means the toast misnames what was refused"
        );
    }
    let listed = [terminal(7, "sh", "/Users/u/proj", false)];
    for mode in [Mode::Show, Mode::Kill] {
        let got = open_refusal(mode, &listed);
        assert_eq!(
            got, None,
            "the {mode:?} picker over a tab with one running terminal answers {got:?}, want \
             None: a message means it refuses a tab it could list"
        );
    }
}
