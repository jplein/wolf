//! Entry-by-entry tests of the word tables behind `code-count` and `history-word`.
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

/// The findings of the rule `rule_id` for a one-line Rust comment holding `words`, then ` x`.
fn findings_for(words: &str, rule_id: &str) -> Vec<Finding> {
    let text = format!("// {words} x\nfn a() {{}}\n");
    lint_source("t.rs", &text, Language::Rust)
        .into_iter()
        .filter(|f| f.rule.id() == rule_id)
        .collect()
}

/// `None` when `words` gives exactly one `rule_id` finding whose message starts with `prefix`,
/// else a line naming the case and what it gave.
fn one_finding(words: &str, rule_id: &str, prefix: &str) -> Option<String> {
    let findings = findings_for(words, rule_id);
    match findings.as_slice() {
        [f] if f.message.starts_with(prefix) => None,
        _ => Some(format!(
            "{words:?}: want one {rule_id} finding starting {prefix:?}, got {:?}",
            findings.iter().map(|f| &f.message).collect::<Vec<_>>()
        )),
    }
}

/// `None` when `words` gives no `rule_id` finding, else a line naming the case and its findings.
fn no_finding(words: &str, rule_id: &str) -> Option<String> {
    let findings = findings_for(words, rule_id);
    (!findings.is_empty()).then(|| {
        format!(
            "{words:?}: want no {rule_id} finding, got {:?}",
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
            failures.extend(one_finding(&words, "code-count", &prefix));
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
            failures.extend(one_finding(&words, "code-count", &prefix));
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
        failures.extend(one_finding(&words, "code-count", &prefix));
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
        failures.extend(no_finding(words, "code-count"));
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
        failures.extend(one_finding(phrase, "history-word", &prefix));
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
        failures.extend(no_finding(&format!("{article} previously"), "history-word"));
    }
    assert_no_failures(
        failures,
        "the adverb after the, a, an or no describes a runtime state, not a change to the code: \
         a history-word finding means that word is missing from the exception table",
    );
}
