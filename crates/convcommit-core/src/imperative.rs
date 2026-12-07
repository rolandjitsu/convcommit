//! Pluggable imperative-mood verification and built-in lexicon implementation.

use std::borrow::Cow;
use std::collections::HashSet;

use crate::config::Config;
use crate::lexicon::{
    irregular_verb_lemma, is_default_non_imperative, is_dev_verb, is_wordnet_verb,
};

/// Result of checking whether a commit description starts with a present-tense
/// imperative verb.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImperativeVerdict {
    /// Description begins with an accepted present-tense imperative verb.
    Valid,
    /// Leading word is an inflected verb form; `suggestion` is the base form.
    Inflected {
        /// The leading word as written (lowercased).
        word: String,
        /// Suggested imperative base form.
        suggestion: String,
    },
    /// Leading word is not a recognized present-tense imperative verb.
    NotImperative {
        /// The leading word as written (lowercased).
        word: String,
    },
    /// Description had no leading word to inspect.
    Empty,
}

/// Strategy interface for checking whether a commit description uses the
/// present-tense imperative mood.
///
/// The default [`LexiconChecker`] uses an embedded WordNet verb lexicon and
/// English morphological rules. Alternative backends (such as an ONNX POS
/// tagger) can implement this trait and plug into [`crate::Validator`].
pub trait ImperativeChecker: Send + Sync {
    /// Inspect the commit description (the text after `<type>(<scope>): `).
    fn check(&self, description: &str) -> ImperativeVerdict;
}

/// Pure-Rust imperative verb checker backed by WordNet's verb index,
/// irregular verb exceptions, software verbs, and morphological lemmatization.
#[derive(Debug, Clone, Default)]
pub struct LexiconChecker {
    extra_verbs: HashSet<String>,
    disallowed_verbs: HashSet<String>,
}

impl LexiconChecker {
    /// Create a checker with the built-in WordNet and software verb lexicons.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a checker configured from [`Config::extra_verbs`] and
    /// [`Config::disallowed_verbs`].
    pub fn from_config(config: &Config) -> Self {
        Self::with_overrides(
            config.extra_verbs.iter().map(String::as_str),
            config.disallowed_verbs.iter().map(String::as_str),
        )
    }

    /// Create a checker with custom allowed and disallowed verb overrides.
    pub fn with_overrides<'a>(
        extra_verbs: impl IntoIterator<Item = &'a str>,
        disallowed_verbs: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        let extra_verbs = extra_verbs
            .into_iter()
            .map(|w| w.trim().to_ascii_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        let disallowed_verbs = disallowed_verbs
            .into_iter()
            .map(|w| w.trim().to_ascii_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        Self {
            extra_verbs,
            disallowed_verbs,
        }
    }

    #[inline]
    fn is_extra_verb(&self, word: &str) -> bool {
        !self.extra_verbs.is_empty() && self.extra_verbs.contains(word)
    }

    #[inline]
    fn is_disallowed(&self, word: &str) -> bool {
        (!self.disallowed_verbs.is_empty() && self.disallowed_verbs.contains(word))
            || is_default_non_imperative(word)
    }

    #[inline]
    fn is_allowed_base_verb(&self, word: &str) -> bool {
        if self.is_extra_verb(word) {
            return true;
        }
        if self.is_disallowed(word) {
            return false;
        }
        is_wordnet_verb(word) || is_dev_verb(word)
    }

    fn lemmatize_verb(&self, word: &str) -> Option<String> {
        if let Some(base) = irregular_verb_lemma(word)
            && base != word
            && self.is_allowed_base_verb(base)
        {
            return Some(base.to_string());
        }

        // Order matters: try more specific suffixes before shorter ones, and
        // preserve silent-e verbs (e.g. "hoping" -> "hope", "updated" -> "update")
        // while keeping double-consonant bases (e.g. "filled" -> "fill") intact
        // before collapsing doubled consonants ("pinned" -> "pin").
        if let Some(stem) = word.strip_suffix("ies")
            && !stem.is_empty()
        {
            let candidate = format!("{stem}y");
            if self.is_allowed_base_verb(&candidate) {
                return Some(candidate);
            }
        }

        if let Some(stem) = word.strip_suffix('s')
            && !stem.is_empty()
            && self.is_allowed_base_verb(stem)
        {
            return Some(stem.to_string());
        }

        if let Some(stem) = word.strip_suffix("es")
            && !stem.is_empty()
            && self.is_allowed_base_verb(stem)
        {
            return Some(stem.to_string());
        }

        if let Some(stem) = word.strip_suffix("ied")
            && !stem.is_empty()
        {
            let candidate = format!("{stem}y");
            if self.is_allowed_base_verb(&candidate) {
                return Some(candidate);
            }
        }

        if let Some(stem) = word.strip_suffix("cked")
            && !stem.is_empty()
        {
            let candidate = format!("{stem}c");
            if self.is_allowed_base_verb(&candidate) {
                return Some(candidate);
            }
        }

        if let Some(stem) = word.strip_suffix("ed")
            && !stem.is_empty()
        {
            let with_e = format!("{stem}e");
            if self.is_allowed_base_verb(&with_e) {
                return Some(with_e);
            }
            if self.is_allowed_base_verb(stem) {
                return Some(stem.to_string());
            }
            if let Some(deduped) = strip_doubled_consonant(stem)
                && self.is_allowed_base_verb(deduped)
            {
                return Some(deduped.to_string());
            }
        }

        if let Some(stem) = word.strip_suffix("ying")
            && !stem.is_empty()
        {
            let candidate = format!("{stem}ie");
            if self.is_allowed_base_verb(&candidate) {
                return Some(candidate);
            }
        }

        if let Some(stem) = word.strip_suffix("cking")
            && !stem.is_empty()
        {
            let candidate = format!("{stem}c");
            if self.is_allowed_base_verb(&candidate) {
                return Some(candidate);
            }
        }

        if let Some(stem) = word.strip_suffix("ing")
            && !stem.is_empty()
        {
            let with_e = format!("{stem}e");
            if self.is_allowed_base_verb(&with_e) {
                return Some(with_e);
            }
            if self.is_allowed_base_verb(stem) {
                return Some(stem.to_string());
            }
            if let Some(deduped) = strip_doubled_consonant(stem)
                && self.is_allowed_base_verb(deduped)
            {
                return Some(deduped.to_string());
            }
        }

        None
    }
}

impl ImperativeChecker for LexiconChecker {
    fn check(&self, description: &str) -> ImperativeVerdict {
        let Some(raw_first) = description.split_whitespace().next() else {
            return ImperativeVerdict::Empty;
        };

        // Strip trailing clause punctuation (e.g. "add, update, and remove")
        // without stripping backticks or quotes that mark code identifiers.
        let trimmed = raw_first.trim_end_matches([',', ';', ':']);
        if trimmed.is_empty() {
            return ImperativeVerdict::NotImperative {
                word: raw_first.to_lowercase(),
            };
        }

        let first_word = lowercase_cow(trimmed);

        if self.is_extra_verb(&first_word) {
            return ImperativeVerdict::Valid;
        }

        if self.is_disallowed(&first_word) {
            if let Some(suggestion) = irregular_verb_lemma(&first_word)
                && suggestion != first_word.as_ref()
                && self.is_allowed_base_verb(suggestion)
            {
                return ImperativeVerdict::Inflected {
                    word: first_word.into_owned(),
                    suggestion: suggestion.to_string(),
                };
            }
            return ImperativeVerdict::NotImperative {
                word: first_word.into_owned(),
            };
        }

        if is_wordnet_verb(&first_word) || is_dev_verb(&first_word) {
            return ImperativeVerdict::Valid;
        }

        if let Some(suggestion) = self.lemmatize_verb(&first_word)
            && suggestion != first_word.as_ref()
        {
            return ImperativeVerdict::Inflected {
                word: first_word.into_owned(),
                suggestion,
            };
        }

        ImperativeVerdict::NotImperative {
            word: first_word.into_owned(),
        }
    }
}

#[inline]
fn lowercase_cow(s: &str) -> Cow<'_, str> {
    if s.bytes().all(|b| b.is_ascii() && !b.is_ascii_uppercase()) {
        Cow::Borrowed(s)
    } else {
        Cow::Owned(s.to_lowercase())
    }
}

fn strip_doubled_consonant(stem: &str) -> Option<&str> {
    let bytes = stem.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let last = bytes[bytes.len() - 1];
    let prev = bytes[bytes.len() - 2];
    if last == prev
        && last.is_ascii_alphabetic()
        && !matches!(last, b'a' | b'e' | b'i' | b'o' | b'u')
    {
        Some(&stem[..stem.len() - 1])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use crate::imperative::{ImperativeChecker, ImperativeVerdict, LexiconChecker};

    #[test]
    fn accepts_valid_imperative_descriptions() {
        let checker = LexiconChecker::new();
        let valid = [
            "add metrics to dashboard and scheduler",
            "clarify imperative verb rule in readme",
            "verify imperative commit subjects",
            "prevent reconciliation duplicates",
            "prepare release 0.1.0",
            "record architecture decision in docs",
            "audit token accounting and pricing",
            "bump toml to 1",
            "update url to 2.5.9",
            "set MSRV to 1.85",
            "embed walkthrough screencast in readme",
            "bound worker fan-out",
            "deduplicate git event parsing",
            "unapprove pending review",
            "cherry-pick hotfix from main",
            "add, update, and remove hooks",
            "Add capitalized verb when case-folded",
        ];

        for desc in valid {
            assert_eq!(
                checker.check(desc),
                ImperativeVerdict::Valid,
                "expected valid: {desc}"
            );
        }
    }

    #[test]
    fn rejects_non_imperative_and_suggests_inflected_bases() {
        let checker = LexiconChecker::new();

        let inflected = [
            ("added missing field", "added", "add"),
            ("adds support for metrics", "adds", "add"),
            ("adding helper function", "adding", "add"),
            ("found a memory leak", "found", "find"),
            ("did something", "did", "do"),
            ("wrote tests", "wrote", "write"),
            ("updated dependencies", "updated", "update"),
            ("updates config schema", "updates", "update"),
            ("updating readme", "updating", "update"),
            ("fixes crash on empty input", "fixes", "fix"),
            ("applied lint suggestion", "applied", "apply"),
            ("applies formatting rules", "applies", "apply"),
            ("pinned action versions", "pinned", "pin"),
            ("dropping unused field", "dropping", "drop"),
            ("filled missing metadata", "filled", "fill"),
            ("refactored parser", "refactored", "refactor"),
            ("cherry-picked commit", "cherry-picked", "cherry-pick"),
            ("panicked on invalid utf-8", "panicked", "panic"),
            ("panicking on invalid utf-8", "panicking", "panic"),
            ("tying metrics together", "tying", "tie"),
            ("abetted regression", "abetted", "abet"),
            ("abhorring slow builds", "abhorring", "abhor"),
        ];

        for (desc, word, suggestion) in inflected {
            assert_eq!(
                checker.check(desc),
                ImperativeVerdict::Inflected {
                    word: word.to_string(),
                    suggestion: suggestion.to_string(),
                },
                "expected inflected for: {desc}"
            );
        }

        let non_imperative = [
            "metrics on summary card",
            "bug in parser",
            "feature for dashboard",
            "initial commit",
            "cross-day cache invalidation",
            "storage patch and publish tools",
            "stdio server transport",
            "`foo` helper module",
            "::: punctuation only",
        ];

        for desc in non_imperative {
            assert!(
                matches!(checker.check(desc), ImperativeVerdict::NotImperative { .. }),
                "expected non-imperative for: {desc}, got {:?}",
                checker.check(desc)
            );
        }
    }

    #[test]
    fn custom_overrides_take_precedence() {
        let checker = LexiconChecker::with_overrides(["frobnicate", "initial"], ["bump"]);
        assert_eq!(
            checker.check("frobnicate widgets"),
            ImperativeVerdict::Valid
        );
        assert_eq!(checker.check("initial commit"), ImperativeVerdict::Valid);
        assert_eq!(
            checker.check("frobnicated widgets"),
            ImperativeVerdict::Inflected {
                word: "frobnicated".to_string(),
                suggestion: "frobnicate".to_string(),
            }
        );
        assert_eq!(
            checker.check("bump version"),
            ImperativeVerdict::NotImperative {
                word: "bump".to_string(),
            }
        );
    }

    #[test]
    fn empty_description_returns_empty() {
        let checker = LexiconChecker::new();
        assert_eq!(checker.check("   "), ImperativeVerdict::Empty);
    }
}
