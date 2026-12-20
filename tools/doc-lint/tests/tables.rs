//! Entry-by-entry tests of the word tables behind `workflow-ref`, `code-count` and
//! `history-word`.
//!
//! Each test spells its own word lists as literals, so a table edit that drops or misspells an
//! entry fails here: a list read back from the table under test would change along with it.

use doc_lint::{lint_source, Finding, Language};

const NUMBERS: [&str; 12] = [
    "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
    "both",
];

const ORDINALS: [&str; 11] = [
    "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
    "eleventh", "twelfth",
];

const PLURALS: [&str; 6] = [
    "smokes",
    "guards",
    "exemptions",
    "callers",
    "routes",
    "tests",
];

const SINGULARS: [&str; 6] = ["smoke", "guard", "exemption", "caller", "route", "test"];

const HISTORY_PHRASES: [&str; 7] = [
    "this change",
    "pre-change",
    "this increment",
    "earlier decision",
    "used to be",
    "until now",
    "previously",
];

/// One spelling of each `workflow-ref` pattern, with a number or an id where it takes one.
const WORKFLOW_REFS: [&str; 26] = [
    "note to coder",
    "note to the coder",
    "the coder",
    "the coders",
    "test-writer",
    "test writer",
    "test-writers",
    "test writers",
    "architect plan",
    "the architect",
    "per plan",
    "per the plan",
    "from the plan",
    "feature plan",
    "fix plan",
    "plan §",
    "plan section",
    "plan 1",
    "review 12",
    "task w03",
    "base code",
    "base run",
    "OD2",
    "OQ-1",
    "od-a",
    "oq3",
];

/// Spellings in capitals of the patterns that take a number or an id, and of the `base` ones.
const WORKFLOW_REFS_IN_CAPITALS: [&str; 5] =
    ["Plan 1", "REVIEW 2", "Task W03", "Base Code", "BASE RUN"];

/// Text that holds a pattern's words only inside a longer word or beside the wrong tail.
const WORKFLOW_LOOKALIKES: [&str; 10] = [
    "floorplan 3",
    "planned 3",
    "a review of 3 files",
    "database code",
    "codebase run",
    "plan 3a",
    "task w034",
    "task w3",
    "task 034",
    "base runs",
];

/// The findings of the rule `rule_id` for a one-line Rust comment that opens with `marker` and
/// holds `words`, then ` x`.
fn findings_for(marker: &str, words: &str, rule_id: &str) -> Vec<Finding> {
    let text = format!("{marker} {words} x\nfn a() {{}}\n");
    lint_source("t.rs", &text, Language::Rust)
        .into_iter()
        .filter(|f| f.rule.id() == rule_id)
        .collect()
}

/// `None` when `words` after `marker` gives exactly one `rule_id` finding whose message starts
/// with `prefix`, else a line naming the case and what it gave.
fn one_finding(marker: &str, words: &str, rule_id: &str, prefix: &str) -> Option<String> {
    let findings = findings_for(marker, words, rule_id);
    match findings.as_slice() {
        [f] if f.message.starts_with(prefix) => None,
        _ => Some(format!(
            "{marker} {words:?}: want one {rule_id} finding starting {prefix:?}, got {:?}",
            findings.iter().map(|f| &f.message).collect::<Vec<_>>()
        )),
    }
}

/// `None` when `words` after `marker` gives no `rule_id` finding, else a line naming the case
/// and its findings.
fn no_finding(marker: &str, words: &str, rule_id: &str) -> Option<String> {
    let findings = findings_for(marker, words, rule_id);
    (!findings.is_empty()).then(|| {
        format!(
            "{marker} {words:?}: want no {rule_id} finding, got {:?}",
            findings.iter().map(|f| &f.message).collect::<Vec<_>>()
        )
    })
}

fn assert_no_failures(failures: Vec<String>, meaning: &str) {
    assert!(
        failures.is_empty(),
        "{meaning}; {} failing case(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn every_number_word_before_every_plural_noun_is_a_count() {
    let mut failures = Vec::new();
    for number in NUMBERS {
        for noun in PLURALS {
            let words = format!("{number} {noun}");
            let prefix = format!("count \"{words}\"");
            failures.extend(one_finding("//", &words, "code-count", &prefix));
        }
    }
    assert_no_failures(
        failures,
        "a number word before a plural set noun must give one code-count quoting both words: a \
         case with no finding means that number word or that noun is missing from or misspelled \
         in its table, and more than one finding means the per-line dedupe is broken",
    );
}

#[test]
fn every_ordinal_before_every_singular_noun_is_a_count() {
    let mut failures = Vec::new();
    for ordinal in ORDINALS {
        for noun in SINGULARS {
            let words = format!("{ordinal} {noun}");
            let prefix = format!("count \"{words}\"");
            failures.extend(one_finding("//", &words, "code-count", &prefix));
        }
    }
    assert_no_failures(
        failures,
        "an ordinal before a singular set noun must give one code-count quoting both words: a \
         case with no finding means that ordinal or that noun is missing from or misspelled in \
         its table",
    );
}

#[test]
fn the_one_before_every_singular_noun_is_a_count() {
    let mut failures = Vec::new();
    for noun in SINGULARS {
        let words = format!("the one {noun}");
        let prefix = format!("count \"{words}\"");
        failures.extend(one_finding("//", &words, "code-count", &prefix));
    }
    assert_no_failures(
        failures,
        "the word one after the, before a singular set noun, must give one code-count quoting \
         all three words: every case failing means the one-after-the branch is broken, and one \
         case failing means that noun is missing from its table",
    );
}

#[test]
fn a_an_or_no_before_an_ordinal_is_no_count() {
    let mut failures = Vec::new();
    for article in ["a", "an", "no"] {
        for ordinal in ORDINALS {
            failures.extend(no_finding(
                "//",
                &format!("{article} {ordinal} test"),
                "code-count",
            ));
        }
    }
    assert_no_failures(
        failures,
        "an ordinal after a, an or no means another, not a count: a code-count finding means \
         that word is missing from the table of words that make an ordinal mean another",
    );
}

#[test]
fn words_outside_the_tables_are_no_count() {
    let mut failures = Vec::new();
    for words in [
        "thirteen tests",
        "first test",
        "one test",
        "two test",
        "second tests",
        "both test",
    ] {
        failures.extend(no_finding("//", words, "code-count"));
    }
    assert_no_failures(
        failures,
        "these pairs are outside the count tables or pair a number with the wrong noun form: a \
         code-count finding means a table holds a word it must not, such as thirteen, first or a \
         bare one, or a number word is matched before a singular or an ordinal before a plural",
    );
}

#[test]
fn every_history_phrase_is_reported() {
    let mut failures = Vec::new();
    for phrase in HISTORY_PHRASES {
        let prefix = format!("history word \"{phrase}\"");
        failures.extend(one_finding("//", phrase, "history-word", &prefix));
    }
    assert_no_failures(
        failures,
        "each history phrase alone in a comment must give one history-word quoting it: every \
         case failing means the rule does not run from lint_source or its message changed, and \
         one case failing means that phrase is missing from or misspelled in its table",
    );
}

#[test]
fn previously_after_the_a_an_or_no_is_not_history() {
    let mut failures = Vec::new();
    for article in ["the", "a", "an", "no"] {
        failures.extend(no_finding(
            "//",
            &format!("{article} previously"),
            "history-word",
        ));
    }
    assert_no_failures(
        failures,
        "the adverb after the, a, an or no describes a runtime state, not a change to the code: \
         a history-word finding means that word is missing from the exception table",
    );
}

#[test]
fn every_workflow_pattern_is_reported_in_a_line_and_a_doc_comment() {
    let mut failures = Vec::new();
    for marker in ["//", "///"] {
        for words in WORKFLOW_REFS.iter().chain(&WORKFLOW_REFS_IN_CAPITALS) {
            let prefix = format!("workflow reference \"{words}\"");
            failures.extend(one_finding(marker, words, "workflow-ref", &prefix));
        }
    }
    assert_no_failures(
        failures,
        "each workflow pattern alone in a line or doc comment must give one workflow-ref quoting \
         it as written: a case failing under one marker alone means that kind of comment is not \
         read, a case failing only in capitals means the match is not case-blind, and one case \
         failing means that pattern is missing from or misspelled in its table",
    );
}

#[test]
fn workflow_lookalikes_are_no_reference() {
    let mut failures = Vec::new();
    for marker in ["//", "///"] {
        for words in WORKFLOW_LOOKALIKES {
            failures.extend(no_finding(marker, words, "workflow-ref"));
        }
    }
    assert_no_failures(
        failures,
        "these hold a pattern's words inside a longer word, before another word char, or with an \
         id of the wrong shape: a workflow-ref finding means a match boundary is not checked, or \
         an id tail takes a shape the README does not list",
    );
}
