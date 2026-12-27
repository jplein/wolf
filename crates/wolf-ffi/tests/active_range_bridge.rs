//! Headless coverage of the active range's bridge: `wolf_ffi_active_range_script`,
//! `wolf_ffi_active_range_fixture_names`, `wolf_ffi_active_range_fixture` and
//! `wolf_ffi_active_range_scenario` cross wolf-core's `ACTIVE_RANGE_SCRIPT`, every active-range
//! fixture of its directory and each fixture's scenario as core and the files hold them, and
//! `wolf_ffi_active_range_check` answers a line for whatever leaves `check` judging nothing, so
//! only the empty answer passes.
//!
//! Each case compares the bridge's answer with core's own for the same input, so it checks the
//! crossing and not the rules, which the front-ends' active-range tests judge in a real page.
//!
//! Needs no Neovim.
//!
//! | ID | Test |
//! | --- | --- |
//! | AB1 | [`the_logic_and_each_scenario_are_cores`] |
//! | AB2 | [`the_bridge_serves_every_fixture_of_the_directory`] |
//! | AB3 | [`a_reading_core_cannot_judge_answers_one_line`] |

use std::path::{Path, PathBuf};

use wolf_core::markdown::active_range::ACTIVE_RANGE_SCRIPT;
use wolf_core::markdown::active_range_metrics::{check, Fixture};
use wolf_ffi::{
    wolf_ffi_active_range_check, wolf_ffi_active_range_fixture,
    wolf_ffi_active_range_fixture_names, wolf_ffi_active_range_scenario,
    wolf_ffi_active_range_script,
};

/// The variable Bazel names wolf-core's active-range fixtures' runfiles in, separated by spaces.
const FIXTURES_ENV: &str = "WOLF_TEST_ACTIVE_RANGE_FIXTURES";

/// Every `.markdown` fixture of wolf-core's `tests/testdata/active-range/` as (file stem, text),
/// sorted by stem: under Bazel the runfiles [`FIXTURES_ENV`] lists, relative to the test's
/// working directory, else the directory beside `CARGO_MANIFEST_DIR`. Panics as a premise when
/// it finds none, so that no test over them passes on an empty read.
fn fixtures() -> Vec<(String, String)> {
    let paths: Vec<PathBuf> = match std::env::var(FIXTURES_ENV) {
        Ok(listed) if !listed.trim().is_empty() => {
            listed.split_whitespace().map(PathBuf::from).collect()
        }
        _ => {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../wolf-core/tests/testdata/active-range");
            std::fs::read_dir(&dir)
                .unwrap_or_else(|e| panic!("premise: failed to list {}: {e}", dir.display()))
                .map(|entry| {
                    entry
                        .unwrap_or_else(|e| {
                            panic!("premise: failed to read {}: {e}", dir.display())
                        })
                        .path()
                })
                .collect()
        }
    };
    let mut found: Vec<(String, String)> = paths
        .into_iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "markdown"))
        .map(|path| {
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_else(|| panic!("premise: {} has no UTF-8 stem", path.display()))
                .to_string();
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("premise: failed to read {}: {e}", path.display()));
            (stem, text)
        })
        .collect();
    found.sort();
    assert!(
        !found.is_empty(),
        "premise: no `.markdown` fixture was read, from {FIXTURES_ENV} under Bazel or from \
         wolf-core's testdata/active-range/ under Cargo, so every test over the fixtures would \
         pass on none"
    );
    found
}

/// The fixture `name` as core parses it.
fn parsed(name: &str) -> Fixture {
    let (_, text) = fixtures()
        .into_iter()
        .find(|(stem, _)| stem == name)
        .unwrap_or_else(|| panic!("premise: wolf-core's fixture directory has no {name}"));
    Fixture::parse(&text)
        .unwrap_or_else(|e| panic!("premise: {name}.markdown must parse in core: {e}"))
}

/// AB1: the page logic crosses as core's `ACTIVE_RANGE_SCRIPT`, each fixture's scenario as core
/// composes it, and an unknown fixture's scenario as nothing.
#[test]
fn the_logic_and_each_scenario_are_cores() {
    let script = wolf_ffi_active_range_script();
    assert!(
        script == ACTIVE_RANGE_SCRIPT,
        "wolf_ffi_active_range_script() must answer core's ACTIVE_RANGE_SCRIPT: it answers {} \
         byte(s) against core's {}. Empty is the call's neutral value; any other length is \
         another script",
        script.len(),
        ACTIVE_RANGE_SCRIPT.len()
    );
    for (stem, _) in fixtures() {
        let core = parsed(&stem).scenario_script();
        let crossed = wolf_ffi_active_range_scenario(stem.clone());
        assert!(
            crossed == core,
            "wolf_ffi_active_range_scenario({stem:?}) must answer core's scenario_script() of \
             {stem}.markdown, {} byte(s): it answers {} byte(s). Empty means the bridge has no \
             fixture by that stem or failed to parse it; another length is another scenario",
            core.len(),
            crossed.len()
        );
    }
    let unknown = wolf_ffi_active_range_scenario("no-such-fixture".to_owned());
    assert!(
        unknown.is_empty(),
        "wolf_ffi_active_range_scenario(\"no-such-fixture\") must answer the empty string, which \
         a test reads as no scenario: it answers {} byte(s), starting {:?}",
        unknown.len(),
        unknown.chars().take(40).collect::<String>()
    );
}

/// AB2: the bridge names exactly the fixtures of wolf-core's directory, and each name crosses as
/// its file's text, so a test that runs every name the bridge gives runs every fixture.
#[test]
fn the_bridge_serves_every_fixture_of_the_directory() {
    let files = fixtures();
    let stems: Vec<String> = files.iter().map(|(stem, _)| stem.clone()).collect();
    let mut names = wolf_ffi_active_range_fixture_names();
    names.sort();
    assert_eq!(
        names, stems,
        "wolf_ffi_active_range_fixture_names(), sorted, on the left, must be the file stems of \
         wolf-core's tests/testdata/active-range/, sorted, on the right. A stem only on the \
         right is a fixture the macOS tests never run; a name only on the left is one with no \
         file behind it"
    );
    for (stem, text) in &files {
        let crossed = wolf_ffi_active_range_fixture(stem.clone());
        assert!(
            crossed == *text,
            "wolf_ffi_active_range_fixture({stem:?}) must answer {stem}.markdown's {} byte(s): \
             it answers {} byte(s), starting {:?}. Empty means the bridge has no fixture by that \
             stem; other text means it serves another file under it",
            text.len(),
            crossed.len(),
            crossed.chars().take(40).collect::<String>()
        );
    }
    let unknown = wolf_ffi_active_range_fixture("no-such-fixture".to_owned());
    assert!(
        unknown.is_empty(),
        "wolf_ffi_active_range_fixture(\"no-such-fixture\") must answer the empty string, which \
         a test reads as no fixture: it answers {} byte(s), starting {:?}",
        unknown.len(),
        unknown.chars().take(40).collect::<String>()
    );
}

/// AB3: readings core's `check` cannot judge, and an unknown fixture, each answer one line, so a
/// check that judged nothing never reads as a pass.
#[test]
fn a_reading_core_cannot_judge_answers_one_line() {
    let core = check(&parsed("kinds"), "{}");
    assert!(
        core.is_err(),
        "premise: core's check of kinds on `{{}}`, which holds none of the readings' keys, must \
         err, so the bridge's answer to an error is what is compared: core answered {core:?}"
    );
    let cases = [
        ("kinds", "readings core's check refuses"),
        ("no-such-fixture", "an unknown fixture"),
    ];
    for (fixture, what) in cases {
        let lines = wolf_ffi_active_range_check(fixture.to_owned(), "{}".to_owned());
        assert!(
            lines.len() == 1 && !lines[0].is_empty(),
            "wolf_ffi_active_range_check({fixture:?}, \"{{}}\"), {what}, must answer exactly one \
             non-empty line saying why nothing was judged: it answers {} line(s), {lines:?}. No \
             line reads as a pass",
            lines.len()
        );
    }
}
