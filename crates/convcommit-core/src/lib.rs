//! Core library for validating Conventional Commits and present-tense
//! imperative commit subjects.
//!
//! # Example
//!
//! ```
//! use convcommit_core::{Config, ValidationOutcome, Validator};
//!
//! let validator = Validator::new(Config::default());
//! assert_eq!(
//!     validator.validate("feat(cli): add imperative mood check"),
//!     ValidationOutcome::Valid,
//! );
//! ```

#![warn(missing_docs)]

pub mod config;
pub mod conventional;
pub mod imperative;
pub mod lexicon;
pub mod trailers;

use std::sync::Arc;

use serde::Serialize;

pub use crate::config::{Capitalization, Config, ConfigError, TrailerFormat};
pub use crate::conventional::{
    Footer, ParseError, ParsedCommit, clean_commit_message, parse_conventional,
};
pub use crate::imperative::{ImperativeChecker, ImperativeVerdict, LexiconChecker};
pub use crate::trailers::{CommitMetadata, parse_name_email};

/// Identifier for a validation rule that produced a [`Violation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rule {
    /// Commit does not follow Conventional Commits 1.0.0 syntax.
    ConventionalSyntax,
    /// Commit type is not lowercase or not in `allowed_types`.
    AllowedType,
    /// Commit scope is not in `allowed_scopes`.
    AllowedScope,
    /// Subject exceeds `subject_length`.
    SubjectLength,
    /// Description capitalization violates `subject_capitalized`.
    SubjectCapitalization,
    /// Subject ends with a trailing period.
    SubjectNoPeriod,
    /// Description does not begin with a present-tense imperative verb.
    ImperativeMood,
    /// Missing blank line between subject and body.
    BodyBlankLine,
    /// Body line exceeds `body_line_length`.
    BodyLineLength,
    /// Required trailer token is missing from the commit footers.
    RequiredTrailer,
    /// Trailer token is disallowed or outside `allowed_trailers`.
    DisallowedTrailer,
    /// Trailer value does not match its expected [`TrailerFormat`].
    TrailerFormat,
    /// Trailer violates hygiene rules (non-canonical casing, duplicate, or stranded in body).
    TrailerHygiene,
    /// Attribution trailer conflicts with git commit author or committer metadata.
    TrailerAuthor,
}

/// A single validation rule violation on a commit message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Violation {
    /// Which rule was violated.
    pub rule: Rule,
    /// Human-readable explanation of the failure.
    pub message: String,
    /// 1-based line number within the cleaned commit message, if applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// Optional concrete fix suggestion (for example the imperative base verb).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

/// Outcome of validating a single commit message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ValidationOutcome {
    /// Commit message passed all configured rules.
    Valid,
    /// Commit message was skipped by an ignore rule (merge, revert, fixup, or WIP).
    Skipped {
        /// Why the commit was skipped.
        reason: String,
    },
    /// Commit message violated one or more rules.
    Invalid {
        /// All violations detected for this commit message.
        violations: Vec<Violation>,
    },
}

impl ValidationOutcome {
    /// Return `true` if the commit is [`ValidationOutcome::Valid`] or
    /// [`ValidationOutcome::Skipped`].
    pub fn is_ok(&self) -> bool {
        !matches!(self, Self::Invalid { .. })
    }
}

/// Commit message validator combining Conventional Commits syntax, formatting
/// hygiene, and a pluggable [`ImperativeChecker`].
///
/// Cloning a `Validator` is cheap because the [`ImperativeChecker`] is shared
/// via [`Arc`].
#[derive(Clone)]
pub struct Validator {
    config: Config,
    imperative_checker: Arc<dyn ImperativeChecker>,
}

impl Validator {
    /// Create a validator using the built-in [`LexiconChecker`].
    pub fn new(config: Config) -> Self {
        let checker = LexiconChecker::from_config(&config);
        Self {
            config,
            imperative_checker: Arc::new(checker),
        }
    }

    /// Create a validator with a custom shared [`ImperativeChecker`] implementation.
    pub fn with_imperative_checker(
        config: Config,
        imperative_checker: Arc<dyn ImperativeChecker>,
    ) -> Self {
        Self {
            config,
            imperative_checker,
        }
    }

    /// Borrow the active configuration.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Validate a raw commit message (git `#` comments and scissors are stripped).
    pub fn validate(&self, raw_message: &str) -> ValidationOutcome {
        self.validate_with_metadata(raw_message, &CommitMetadata::default())
    }

    /// Validate a raw commit message together with optional git author/committer metadata.
    pub fn validate_with_metadata(
        &self,
        raw_message: &str,
        metadata: &CommitMetadata<'_>,
    ) -> ValidationOutcome {
        let cleaned = crate::conventional::clean_commit_message_cow(raw_message);
        let first_line = cleaned.lines().next().unwrap_or("");

        if let Some(reason) = self.skip_reason(first_line) {
            return ValidationOutcome::Skipped { reason };
        }

        let parsed = match parse_conventional(&cleaned) {
            Ok(parsed) => parsed,
            Err(err) => {
                return ValidationOutcome::Invalid {
                    violations: vec![Violation {
                        rule: Rule::ConventionalSyntax,
                        message: err.to_string(),
                        line: Some(1),
                        suggestion: None,
                    }],
                };
            }
        };

        let mut violations = Vec::new();
        self.check_type(&parsed, &mut violations);
        self.check_scope(&parsed, &mut violations);
        self.check_subject_length(&parsed, &mut violations);
        self.check_subject_capitalization(&parsed, &mut violations);
        self.check_subject_period(&parsed, &mut violations);
        self.check_imperative(&parsed, &mut violations);
        self.check_body(&cleaned, &parsed, &mut violations);
        crate::trailers::check_trailers(&self.config, &cleaned, &parsed, metadata, &mut violations);

        if violations.is_empty() {
            ValidationOutcome::Valid
        } else {
            ValidationOutcome::Invalid { violations }
        }
    }

    fn skip_reason(&self, subject: &str) -> Option<String> {
        if self.config.ignore_merge_commits && crate::conventional::is_merge_commit(subject) {
            return Some("merge commit".to_string());
        }
        if self.config.ignore_revert_commits && crate::conventional::is_revert_commit(subject) {
            return Some("revert commit".to_string());
        }
        if self.config.ignore_fixup_commits && crate::conventional::is_fixup_commit(subject) {
            return Some("autosquash commit".to_string());
        }
        if self.config.ignore_wip_commits && crate::conventional::is_wip_commit(subject) {
            return Some("WIP commit".to_string());
        }
        None
    }

    fn check_type(&self, parsed: &ParsedCommit<'_>, violations: &mut Vec<Violation>) {
        if parsed.commit_type.chars().any(|c| c.is_ascii_uppercase()) {
            let lower = parsed.commit_type.to_ascii_lowercase();
            violations.push(Violation {
                rule: Rule::AllowedType,
                message: format!("commit type '{}' must be lowercase", parsed.commit_type),
                line: Some(1),
                suggestion: Some(lower),
            });
            return;
        }

        if !self.config.allowed_types.is_empty()
            && !self
                .config
                .allowed_types
                .iter()
                .any(|allowed| allowed == parsed.commit_type)
        {
            violations.push(Violation {
                rule: Rule::AllowedType,
                message: format!(
                    "commit type '{}' is not allowed (allowed: {})",
                    parsed.commit_type,
                    self.config.allowed_types.join(", ")
                ),
                line: Some(1),
                suggestion: None,
            });
        }
    }

    fn check_scope(&self, parsed: &ParsedCommit<'_>, violations: &mut Vec<Violation>) {
        let Some(allowed_scopes) = &self.config.allowed_scopes else {
            return;
        };
        let Some(scope) = parsed.scope else {
            return;
        };
        if !allowed_scopes.iter().any(|allowed| allowed == scope) {
            violations.push(Violation {
                rule: Rule::AllowedScope,
                message: format!(
                    "commit scope '{scope}' is not allowed (allowed: {})",
                    allowed_scopes.join(", ")
                ),
                line: Some(1),
                suggestion: None,
            });
        }
    }

    fn check_subject_length(&self, parsed: &ParsedCommit<'_>, violations: &mut Vec<Violation>) {
        let max = self.config.subject_length;
        if max == 0 {
            return;
        }
        let len = parsed.subject.chars().count();
        if len > max {
            violations.push(Violation {
                rule: Rule::SubjectLength,
                message: format!("subject is {len} characters (maximum is {max})"),
                line: Some(1),
                suggestion: None,
            });
        }
    }

    fn check_subject_capitalization(
        &self,
        parsed: &ParsedCommit<'_>,
        violations: &mut Vec<Violation>,
    ) {
        let Some(first) = parsed.description.chars().next() else {
            return;
        };
        if !first.is_alphabetic() {
            return;
        }
        match self.config.subject_capitalized {
            Capitalization::Disallow if first.is_uppercase() => {
                violations.push(Violation {
                    rule: Rule::SubjectCapitalization,
                    message: "commit description must start with a lowercase letter".to_string(),
                    line: Some(1),
                    suggestion: None,
                });
            }
            Capitalization::Require if first.is_lowercase() => {
                violations.push(Violation {
                    rule: Rule::SubjectCapitalization,
                    message: "commit description must start with an uppercase letter".to_string(),
                    line: Some(1),
                    suggestion: None,
                });
            }
            _ => {}
        }
    }

    fn check_subject_period(&self, parsed: &ParsedCommit<'_>, violations: &mut Vec<Violation>) {
        if self.config.subject_no_period && parsed.subject.ends_with('.') {
            violations.push(Violation {
                rule: Rule::SubjectNoPeriod,
                message: "subject must not end with a trailing period".to_string(),
                line: Some(1),
                suggestion: None,
            });
        }
    }

    fn check_imperative(&self, parsed: &ParsedCommit<'_>, violations: &mut Vec<Violation>) {
        if !self.config.imperative {
            return;
        }
        match self.imperative_checker.check(parsed.description) {
            ImperativeVerdict::Valid => {}
            ImperativeVerdict::Inflected { word, suggestion } => {
                violations.push(Violation {
                    rule: Rule::ImperativeMood,
                    message: format!("'{word}' is inflected (use base form '{suggestion}')"),
                    line: Some(1),
                    suggestion: Some(suggestion),
                });
            }
            ImperativeVerdict::NotImperative { word } => {
                violations.push(Violation {
                    rule: Rule::ImperativeMood,
                    message: format!("'{word}' is not a present-tense imperative verb"),
                    line: Some(1),
                    suggestion: None,
                });
            }
            ImperativeVerdict::Empty => {
                violations.push(Violation {
                    rule: Rule::ImperativeMood,
                    message: "commit description is empty".to_string(),
                    line: Some(1),
                    suggestion: None,
                });
            }
        }
    }

    fn check_body(
        &self,
        cleaned: &str,
        parsed: &ParsedCommit<'_>,
        violations: &mut Vec<Violation>,
    ) {
        if self.config.require_body_blank_line && parsed.missing_body_blank_line {
            violations.push(Violation {
                rule: Rule::BodyBlankLine,
                message: "body must be separated from subject by a blank line".to_string(),
                line: Some(2),
                suggestion: None,
            });
        }

        let max = self.config.body_line_length;
        if max == 0 {
            return;
        }

        let mut in_code_fence = false;
        for (idx, line) in cleaned.lines().enumerate().skip(1) {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                in_code_fence = !in_code_fence;
                continue;
            }
            if in_code_fence {
                continue;
            }
            if should_exempt_body_line(line) {
                continue;
            }
            let len = line.chars().count();
            if len > max {
                violations.push(Violation {
                    rule: Rule::BodyLineLength,
                    message: format!(
                        "body line {} is {len} characters (maximum is {max})",
                        idx + 1
                    ),
                    line: Some(idx + 1),
                    suggestion: None,
                });
            }
        }
    }
}

fn should_exempt_body_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return true;
    }
    // Exempt lines containing URLs, single unbroken tokens, or git trailers.
    if trimmed.contains("http://") || trimmed.contains("https://") {
        return true;
    }
    if !trimmed.contains(char::is_whitespace) {
        return true;
    }
    crate::conventional::parse_footer_line(trimmed).is_some()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::config::{Capitalization, Config};
    use crate::imperative::{ImperativeChecker, ImperativeVerdict};
    use crate::{Rule, ValidationOutcome, Validator};

    #[test]
    fn accepts_valid_imperative_commit_examples() {
        let config = Config {
            subject_length: 72,
            ..Config::default()
        };
        let validator = Validator::new(config);

        let valid = [
            "feat: add metrics to dashboard and scheduler",
            "docs: clarify imperative verb rule in readme",
            "ci: verify imperative commit subjects",
            "fix(core): prevent reconciliation duplicates",
            "chore: prepare release 0.1.0",
            "docs(adr): record architecture decision in docs",
            "fix(connectors): audit token accounting and pricing",
            "chore(deps): bump toml to 1",
            "fix(deps): update url to 2.5.9",
            "docs: set MSRV to 1.85",
            "docs: embed walkthrough screencast in readme",
            "fix: bound worker fan-out",
            "refactor: deduplicate git event parsing",
            "feat: unapprove pending review",
        ];

        for msg in valid {
            assert_eq!(
                validator.validate(msg),
                ValidationOutcome::Valid,
                "expected valid: {msg}"
            );
        }
    }

    #[test]
    fn rejects_non_imperative_commit_examples() {
        let config = Config {
            subject_length: 72,
            ..Config::default()
        };
        let validator = Validator::new(config);

        let invalid = [
            "feat: metrics on summary card and scheduler",
            "fix: added missing field",
            "feat: adds support for metrics",
            "refactor: adding helper function",
            "fix: found a memory leak",
            "fix: bug in parser",
            "feat: feature for dashboard",
            "chore: initial commit",
            "feat: cross-day cache invalidation",
            "feat(mcp): storage patch and publish tools",
            "feat(mcp): stdio server transport",
            "feat: did something",
            "fix: wrote tests",
        ];

        for msg in invalid {
            match validator.validate(msg) {
                ValidationOutcome::Invalid { violations } => {
                    assert!(
                        violations.iter().any(|v| v.rule == Rule::ImperativeMood),
                        "expected ImperativeMood violation for {msg}, got {violations:?}"
                    );
                }
                other => panic!("expected invalid for {msg}, got {other:?}"),
            }
        }
    }

    #[test]
    fn enforces_formatting_and_hygiene_rules() {
        let validator = Validator::new(Config::default());

        // Type not allowed
        assert_has_rule(&validator.validate("yolo: add stuff"), Rule::AllowedType);
        // Uppercase type
        assert_has_rule(&validator.validate("Feat: add stuff"), Rule::AllowedType);
        // Subject > 50 chars
        assert_has_rule(
            &validator
                .validate("feat(core): add a very long commit subject that exceeds fifty chars"),
            Rule::SubjectLength,
        );
        // Capitalized description
        assert_has_rule(
            &validator.validate("feat: Add support"),
            Rule::SubjectCapitalization,
        );
        // Trailing period
        assert_has_rule(
            &validator.validate("feat: add support."),
            Rule::SubjectNoPeriod,
        );
        // Missing blank line before body
        assert_has_rule(
            &validator.validate("feat: add support\nmissing blank line"),
            Rule::BodyBlankLine,
        );
        // Body line > 72 chars
        assert_has_rule(
            &validator.validate(
                "feat: add support\n\nThis body line is deliberately written to exceed seventy-two characters in total length.",
            ),
            Rule::BodyLineLength,
        );
        // URL line in body is exempted from body_line_length
        assert_eq!(
            validator.validate(
                "feat: add support\n\nSee https://example.com/some/very/long/documentation/url/that/exceeds/seventy-two/characters for details."
            ),
            ValidationOutcome::Valid,
        );
        // Footer line is exempted from body_line_length
        assert_eq!(
            validator.validate(
                "feat: add support\n\nAssisted-by: SomeProvider:some-very-long-model-identifier-that-goes-past-seventy-two-chars"
            ),
            ValidationOutcome::Valid,
        );
    }

    #[test]
    fn skips_configured_special_commits() {
        let validator = Validator::new(Config::default());
        assert!(matches!(
            validator.validate("Merge pull request #7 from user/branch"),
            ValidationOutcome::Skipped { .. }
        ));
        assert!(matches!(
            validator.validate("Revert \"feat: add foo\""),
            ValidationOutcome::Skipped { .. }
        ));
        assert!(matches!(
            validator.validate("fixup! feat: add foo"),
            ValidationOutcome::Skipped { .. }
        ));
    }

    #[test]
    fn supports_pluggable_imperative_checker() {
        struct AlwaysReject;
        impl ImperativeChecker for AlwaysReject {
            fn check(&self, _description: &str) -> ImperativeVerdict {
                ImperativeVerdict::NotImperative {
                    word: "custom".to_string(),
                }
            }
        }

        let validator =
            Validator::with_imperative_checker(Config::default(), Arc::new(AlwaysReject));
        let cloned = validator.clone();
        assert_eq!(cloned.config(), &Config::default());
        assert_has_rule(&cloned.validate("feat: add feature"), Rule::ImperativeMood);
    }

    #[test]
    fn capitalization_modes_and_scope_allowlist() {
        let config = Config {
            subject_capitalized: Capitalization::Require,
            allowed_scopes: Some(vec!["core".to_string(), "cli".to_string()]),
            ..Config::default()
        };
        let validator = Validator::new(config);
        assert_eq!(
            validator.validate("feat(core): Add feature"),
            ValidationOutcome::Valid
        );
        assert_has_rule(
            &validator.validate("feat(core): add feature"),
            Rule::SubjectCapitalization,
        );
        assert_has_rule(
            &validator.validate("feat(other): Add feature"),
            Rule::AllowedScope,
        );
    }

    #[test]
    fn covers_disable_flags_code_fences_wip_and_empty_checker() {
        let config = Config {
            subject_length: 0,
            body_line_length: 0,
            imperative: false,
            ignore_wip_commits: true,
            subject_capitalized: Capitalization::Ignore,
            ..Config::default()
        };
        let validator = Validator::new(config);
        assert!(validator.validate("WIP: work in progress").is_ok());
        assert!(validator.validate("feat: Added a very long non-imperative subject that exceeds fifty characters easily").is_ok());

        // Syntax error path
        let bad = validator.validate("not a conventional commit");
        assert!(!bad.is_ok());
        assert_has_rule(&bad, Rule::ConventionalSyntax);

        // Code fence and single unbroken token exempted from body line length
        let default_validator = Validator::new(Config::default());
        let with_fence = "feat: add sample\n\n```text\nthis line inside a fenced code block is intentionally much longer than seventy-two characters\n```\n\n~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~\n\nsuper_long_single_unbroken_identifier_without_any_whitespace_exceeding_seventy_two_chars";
        assert_eq!(
            default_validator.validate(with_fence),
            ValidationOutcome::Valid
        );

        // Non-alphabetic description start does not trigger capitalization error
        let non_alpha = default_validator.validate("feat: `foo` helper");
        assert_has_rule(&non_alpha, Rule::ImperativeMood);

        // Custom checker returning Empty verdict
        struct AlwaysEmpty;
        impl ImperativeChecker for AlwaysEmpty {
            fn check(&self, _description: &str) -> ImperativeVerdict {
                ImperativeVerdict::Empty
            }
        }
        let empty_validator =
            Validator::with_imperative_checker(Config::default(), Arc::new(AlwaysEmpty));
        assert_has_rule(
            &empty_validator.validate("feat: add feature"),
            Rule::ImperativeMood,
        );
    }

    fn assert_has_rule(outcome: &ValidationOutcome, expected: Rule) {
        match outcome {
            ValidationOutcome::Invalid { violations } => {
                assert!(
                    violations.iter().any(|v| v.rule == expected),
                    "expected rule {expected:?}, got {violations:?}"
                );
            }
            other => panic!("expected Invalid({expected:?}), got {other:?}"),
        }
    }
}
