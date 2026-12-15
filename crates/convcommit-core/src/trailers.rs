//! Git trailer and Conventional Commits footer validation rules.

use crate::config::{Config, TrailerFormat};
use crate::conventional::{Footer, ParsedCommit, parse_footer_line};
use crate::{Rule, Violation};

/// Built-in attribution trailers that expect `Name <email@domain>`.
const BUILTIN_NAME_EMAIL_TRAILERS: &[&str] = &[
    "Signed-off-by",
    "Co-authored-by",
    "Reviewed-by",
    "Acked-by",
    "Reported-by",
    "Tested-by",
    "Suggested-by",
    "Helped-by",
];

/// Additional well-known footer tokens recognized when scanning for trailers
/// stranded in the commit body.
const BUILTIN_OTHER_KNOWN_TRAILERS: &[&str] = &[
    "Assisted-by",
    "BREAKING CHANGE",
    "BREAKING-CHANGE",
    "Closes",
    "Fixes",
    "Resolves",
    "Refs",
];

/// Author and committer identity attached to a git commit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitMetadata<'a> {
    /// Git author name (`git log --format=%an`).
    pub author_name: Option<&'a str>,
    /// Git author email (`git log --format=%ae`).
    pub author_email: Option<&'a str>,
    /// Git committer name (`git log --format=%cn`).
    pub committer_name: Option<&'a str>,
    /// Git committer email (`git log --format=%ce`).
    pub committer_email: Option<&'a str>,
}

impl CommitMetadata<'_> {
    fn has_identity(&self) -> bool {
        (self.author_name.is_some() && self.author_email.is_some())
            || (self.committer_name.is_some() && self.committer_email.is_some())
    }

    fn matches_person(&self, name: &str, email: &str) -> bool {
        let matches_author = self.author_name.is_some_and(|an| an.trim() == name)
            && self
                .author_email
                .is_some_and(|ae| ae.trim().eq_ignore_ascii_case(email));
        let matches_committer = self.committer_name.is_some_and(|cn| cn.trim() == name)
            && self
                .committer_email
                .is_some_and(|ce| ce.trim().eq_ignore_ascii_case(email));
        matches_author || matches_committer
    }
}

/// Validate parsed footers, body-stranded trailers, and author consistency.
pub(crate) fn check_trailers(
    config: &Config,
    cleaned: &str,
    parsed: &ParsedCommit<'_>,
    metadata: &CommitMetadata<'_>,
    violations: &mut Vec<Violation>,
) {
    if !has_any_trailer_rule(config) {
        return;
    }

    for required in &config.required_trailers {
        if !parsed
            .footers
            .iter()
            .any(|f| f.token.eq_ignore_ascii_case(required))
        {
            violations.push(Violation {
                rule: Rule::RequiredTrailer,
                message: format!("missing required trailer '{required}'"),
                line: None,
                suggestion: None,
            });
        }
    }

    for (idx, footer) in parsed.footers.iter().enumerate() {
        let line = line_of_substr(cleaned, footer.token);

        if is_disallowed(config, footer.token, line, violations) {
            continue;
        }

        if config.verify_trailers {
            if let Some(canonical) = canonical_token(config, footer.token)
                && canonical != footer.token
            {
                violations.push(Violation {
                    rule: Rule::TrailerHygiene,
                    message: format!(
                        "trailer token '{}' must use canonical casing '{canonical}'",
                        footer.token
                    ),
                    line,
                    suggestion: Some(canonical.to_string()),
                });
            }

            let trimmed_val = footer.value.trim();
            if parsed.footers[..idx].iter().any(|prev| {
                prev.token.eq_ignore_ascii_case(footer.token) && prev.value.trim() == trimmed_val
            }) {
                violations.push(Violation {
                    rule: Rule::TrailerHygiene,
                    message: format!(
                        "duplicate trailer '{}{}{trimmed_val}'",
                        footer.token, footer.separator
                    ),
                    line,
                    suggestion: None,
                });
            }
        }

        if let Some(format) = expected_format(config, footer.token)
            && let Err(expected_desc) = validate_trailer_value(footer, format)
        {
            violations.push(Violation {
                rule: Rule::TrailerFormat,
                message: format!("trailer '{}' must match {expected_desc}", footer.token),
                line,
                suggestion: None,
            });
        }

        if config.verify_trailers
            && footer.token.eq_ignore_ascii_case("Co-authored-by")
            && footer.separator == ": "
            && let Some((_name, email)) = parse_name_email(footer.value)
            && metadata
                .author_email
                .is_some_and(|ae| !ae.trim().is_empty() && ae.trim().eq_ignore_ascii_case(email))
        {
            violations.push(Violation {
                rule: Rule::TrailerAuthor,
                message: format!(
                    "trailer '{}' duplicates commit author email '{email}'",
                    footer.token
                ),
                line,
                suggestion: None,
            });
        }
    }

    if config.verify_signoff_author && metadata.has_identity() {
        check_signoff_author(cleaned, parsed, metadata, violations);
    }

    if config.verify_trailers
        && let Some(body) = parsed.body
    {
        check_stranded_body_trailers(config, cleaned, body, violations);
    }
}

/// Validate a name and email string formatted as `Name <email@domain>`.
pub fn parse_name_email(raw: &str) -> Option<(&str, &str)> {
    let trimmed = raw.trim();
    if trimmed.contains(['\r', '\n']) {
        return None;
    }
    let without_close = trimmed.strip_suffix('>')?;
    let (name_part, email_part) = without_close.rsplit_once(" <")?;
    let name = name_part.trim();
    if name.is_empty() || name.contains(['<', '>']) {
        return None;
    }
    if !is_valid_email(email_part) {
        return None;
    }
    Some((name, email_part))
}

fn has_any_trailer_rule(config: &Config) -> bool {
    config.verify_trailers
        || config.verify_signoff_author
        || !config.required_trailers.is_empty()
        || !config.disallowed_trailers.is_empty()
        || config.allowed_trailers.is_some()
        || !config.trailer_formats.is_empty()
}

fn is_disallowed(
    config: &Config,
    token: &str,
    line: Option<usize>,
    violations: &mut Vec<Violation>,
) -> bool {
    if config
        .disallowed_trailers
        .iter()
        .any(|d| d.eq_ignore_ascii_case(token))
    {
        violations.push(Violation {
            rule: Rule::DisallowedTrailer,
            message: format!("trailer '{token}' is not allowed"),
            line,
            suggestion: None,
        });
        return true;
    }

    if let Some(allowed) = &config.allowed_trailers
        && !is_breaking_token(token)
        && !allowed.iter().any(|a| a.eq_ignore_ascii_case(token))
    {
        violations.push(Violation {
            rule: Rule::DisallowedTrailer,
            message: format!(
                "trailer '{token}' is not allowed (allowed: {})",
                allowed.join(", ")
            ),
            line,
            suggestion: None,
        });
        return true;
    }

    false
}

fn canonical_token<'a>(config: &'a Config, token: &str) -> Option<&'a str> {
    // Prefer user-configured token spelling so repository policy overrides built-in defaults.
    if let Some(found) = config
        .required_trailers
        .iter()
        .find(|t| t.eq_ignore_ascii_case(token))
    {
        return Some(found.as_str());
    }
    if let Some(allowed) = &config.allowed_trailers
        && let Some(found) = allowed.iter().find(|t| t.eq_ignore_ascii_case(token))
    {
        return Some(found.as_str());
    }
    if let Some((found, _)) = config
        .trailer_formats
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(token))
    {
        return Some(found.as_str());
    }

    if token.eq_ignore_ascii_case("BREAKING CHANGE") {
        return Some("BREAKING CHANGE");
    }
    if token.eq_ignore_ascii_case("BREAKING-CHANGE") {
        return Some("BREAKING-CHANGE");
    }
    if token.eq_ignore_ascii_case("Assisted-by") {
        return Some("Assisted-by");
    }
    BUILTIN_NAME_EMAIL_TRAILERS
        .iter()
        .copied()
        .find(|builtin| token.eq_ignore_ascii_case(builtin))
}

fn expected_format(config: &Config, token: &str) -> Option<TrailerFormat> {
    if let Some((_, &fmt)) = config
        .trailer_formats
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(token))
    {
        return Some(fmt);
    }
    if !config.verify_trailers {
        return None;
    }
    if BUILTIN_NAME_EMAIL_TRAILERS
        .iter()
        .any(|b| b.eq_ignore_ascii_case(token))
    {
        return Some(TrailerFormat::NameEmail);
    }
    if token.eq_ignore_ascii_case("Assisted-by") {
        return Some(TrailerFormat::ProviderModel);
    }
    if is_breaking_token(token) {
        return Some(TrailerFormat::NonEmpty);
    }
    None
}

fn validate_trailer_value(footer: &Footer<'_>, format: TrailerFormat) -> Result<(), &'static str> {
    let val = footer.value.trim();
    match format {
        TrailerFormat::NameEmail => {
            if footer.separator != ": " || parse_name_email(val).is_none() {
                return Err("'Name <email@domain>'");
            }
        }
        TrailerFormat::ProviderModel => {
            if footer.separator != ": " || !is_valid_provider_model(val) {
                return Err("'<provider>:<model>'");
            }
        }
        TrailerFormat::IssueRef => {
            if !is_valid_issue_ref_list(footer.separator, val) {
                return Err("issue reference ('#123', 'owner/repo#123', 'KEY-123', or URL)");
            }
        }
        TrailerFormat::Url => {
            if footer.separator != ": " || !is_valid_url(val) {
                return Err("an 'http://' or 'https://' URL");
            }
        }
        TrailerFormat::NonEmpty => {
            if val.is_empty() {
                return Err("a non-empty value");
            }
        }
    }
    Ok(())
}

fn check_signoff_author(
    cleaned: &str,
    parsed: &ParsedCommit<'_>,
    metadata: &CommitMetadata<'_>,
    violations: &mut Vec<Violation>,
) {
    let mut first_signoff_line = None;
    let mut any_valid_signoff = false;
    let mut matched = false;

    for footer in &parsed.footers {
        if !footer.token.eq_ignore_ascii_case("Signed-off-by") || footer.separator != ": " {
            continue;
        }
        if let Some((name, email)) = parse_name_email(footer.value) {
            any_valid_signoff = true;
            if first_signoff_line.is_none() {
                first_signoff_line = line_of_substr(cleaned, footer.token);
            }
            if metadata.matches_person(name, email) {
                matched = true;
                break;
            }
        }
    }

    if any_valid_signoff && !matched {
        violations.push(Violation {
            rule: Rule::TrailerAuthor,
            message: "trailer 'Signed-off-by' must match commit author or committer identity"
                .to_string(),
            line: first_signoff_line,
            suggestion: None,
        });
    }
}

fn check_stranded_body_trailers(
    config: &Config,
    cleaned: &str,
    body: &str,
    violations: &mut Vec<Violation>,
) {
    let mut in_code_fence = false;
    for raw_line in body.lines() {
        let trimmed_start = raw_line.trim_start();
        if trimmed_start.starts_with("```") || trimmed_start.starts_with("~~~") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence {
            continue;
        }
        let trimmed = raw_line.trim();
        if let Some(candidate) = parse_footer_line(trimmed)
            && is_known_or_configured_trailer(config, candidate.token)
        {
            violations.push(Violation {
                rule: Rule::TrailerHygiene,
                message: format!(
                    "trailer '{}' must appear in the final footer paragraph, not the commit body",
                    candidate.token
                ),
                line: line_of_substr(cleaned, candidate.token),
                suggestion: None,
            });
        }
    }
}

fn is_known_or_configured_trailer(config: &Config, token: &str) -> bool {
    BUILTIN_NAME_EMAIL_TRAILERS
        .iter()
        .any(|t| t.eq_ignore_ascii_case(token))
        || BUILTIN_OTHER_KNOWN_TRAILERS
            .iter()
            .any(|t| t.eq_ignore_ascii_case(token))
        || config
            .required_trailers
            .iter()
            .any(|t| t.eq_ignore_ascii_case(token))
        || config
            .disallowed_trailers
            .iter()
            .any(|t| t.eq_ignore_ascii_case(token))
        || config
            .allowed_trailers
            .as_ref()
            .is_some_and(|list| list.iter().any(|t| t.eq_ignore_ascii_case(token)))
        || config
            .trailer_formats
            .keys()
            .any(|t| t.eq_ignore_ascii_case(token))
}

fn is_breaking_token(token: &str) -> bool {
    token.eq_ignore_ascii_case("BREAKING CHANGE") || token.eq_ignore_ascii_case("BREAKING-CHANGE")
}

fn is_valid_email(email: &str) -> bool {
    if email.is_empty() || email.contains(char::is_whitespace) || email.contains(['<', '>']) {
        return false;
    }
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

fn is_valid_provider_model(val: &str) -> bool {
    if val.is_empty() || val.contains(char::is_whitespace) {
        return false;
    }
    let Some((provider, model)) = val.split_once(':') else {
        return false;
    };
    let valid_provider = !provider.is_empty()
        && provider
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && provider
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    let valid_model = !model.is_empty()
        && !model.starts_with(':')
        && !model.ends_with(':')
        && model.bytes().all(|b| b.is_ascii_graphic());
    valid_provider && valid_model
}

fn is_valid_url(val: &str) -> bool {
    if val.contains(char::is_whitespace) {
        return false;
    }
    let rest = val
        .strip_prefix("https://")
        .or_else(|| val.strip_prefix("http://"));
    rest.is_some_and(|r| !r.is_empty() && !r.starts_with('/'))
}

fn is_valid_issue_ref_list(separator: &str, val: &str) -> bool {
    if val.is_empty() {
        return false;
    }
    if separator == " #" {
        // `Footer` stripped the leading ` #`, so the first item is bare digits.
        let mut parts = val.split(',');
        let first = parts.next().unwrap_or("");
        if !is_digits(first.trim()) {
            return false;
        }
        return parts.all(|p| is_single_issue_ref(p.trim()));
    }
    val.split(',').all(|part| is_single_issue_ref(part.trim()))
}

fn is_single_issue_ref(item: &str) -> bool {
    if item.is_empty() {
        return false;
    }
    if let Some(num) = item.strip_prefix('#') {
        return is_digits(num);
    }
    if is_valid_url(item) {
        return true;
    }
    if let Some((repo_part, num)) = item.split_once('#') {
        return is_digits(num) && is_valid_owner_repo(repo_part);
    }
    if let Some((key, num)) = item.split_once('-') {
        return is_digits(num)
            && key.len() >= 2
            && key.bytes().next().is_some_and(|b| b.is_ascii_uppercase())
            && key
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    }
    false
}

fn is_valid_owner_repo(s: &str) -> bool {
    let Some((owner, repo)) = s.split_once('/') else {
        return false;
    };
    let ok_seg = |seg: &str| {
        !seg.is_empty()
            && !seg.contains('/')
            && seg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    ok_seg(owner) && ok_seg(repo)
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn line_of_substr(whole: &str, sub: &str) -> Option<usize> {
    let whole_start = whole.as_ptr() as usize;
    let sub_start = sub.as_ptr() as usize;
    let offset = sub_start.checked_sub(whole_start)?;
    if offset > whole.len() {
        return None;
    }
    let line = whole.as_bytes()[..offset]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1;
    Some(line)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::config::{Config, TrailerFormat};
    use crate::trailers::{CommitMetadata, line_of_substr, parse_name_email};
    use crate::{Rule, ValidationOutcome, Validator, Violation};

    #[test]
    fn validates_builtin_name_email_and_assisted_by_formats() {
        let config = Config {
            verify_trailers: true,
            ..Config::default()
        };
        let validator = Validator::new(config);

        let valid = "feat: add parser\n\n\
            Signed-off-by: dependabot[bot] <support@github.com>\n\
            Reviewed-by: Jane Doe <jane.doe@example.org>\n\
            Assisted-by: Gemini:gemini-4-carbon";
        assert_eq!(validator.validate(valid), ValidationOutcome::Valid);

        let bad_email = "feat: add parser\n\nSigned-off-by: Jane Doe <not-an-email>";
        assert_has_rule(&validator.validate(bad_email), Rule::TrailerFormat);

        let bad_assisted = "feat: add parser\n\nAssisted-by: Gemini without colon";
        assert_has_rule(&validator.validate(bad_assisted), Rule::TrailerFormat);

        let bad_sep = "feat: add parser\n\nSigned-off-by #42";
        assert_has_rule(&validator.validate(bad_sep), Rule::TrailerFormat);
    }

    #[test]
    fn enforces_required_disallowed_and_allowed_trailers() {
        let config = Config {
            verify_trailers: true,
            required_trailers: vec!["Signed-off-by".to_string()],
            disallowed_trailers: vec!["Co-authored-by".to_string()],
            allowed_trailers: Some(vec!["Signed-off-by".to_string(), "Assisted-by".to_string()]),
            ..Config::default()
        };
        let validator = Validator::new(config);

        // Missing required trailer
        assert_has_rule(
            &validator.validate("feat: add parser"),
            Rule::RequiredTrailer,
        );

        // Disallowed trailer (case-insensitive) skips secondary casing noise
        let outcome = validator.validate(
            "feat: add parser\n\nSigned-off-by: Jane <jane@example.com>\nCo-Authored-By: Bob <bob@example.com>",
        );
        let violations = violations_of(&outcome);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, Rule::DisallowedTrailer);
        assert_eq!(violations[0].line, Some(4));

        // Trailer outside allowlist is rejected, while BREAKING CHANGE remains allowed
        assert_has_rule(
            &validator
                .validate("feat: add parser\n\nSigned-off-by: Jane <jane@example.com>\nRefs: #12"),
            Rule::DisallowedTrailer,
        );
        assert_eq!(
            validator.validate(
                "feat!: add parser\n\nBREAKING CHANGE: output changed\nSigned-off-by: Jane <jane@example.com>",
            ),
            ValidationOutcome::Valid,
        );
    }

    #[test]
    fn checks_canonical_casing_duplicates_and_stranded_trailers() {
        let config = Config {
            verify_trailers: true,
            ..Config::default()
        };
        let validator = Validator::new(config);

        // Non-canonical casing yields a suggestion
        let outcome = validator.validate("feat: add parser\n\nassisted-by: Gemini:gemini-4-carbon");
        let violations = violations_of(&outcome);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, Rule::TrailerHygiene);
        assert_eq!(violations[0].suggestion.as_deref(), Some("Assisted-by"));
        assert_eq!(violations[0].line, Some(3));

        // Duplicate trailer followed by non-duplicate trailer
        assert_has_rule(
            &validator.validate(
                "feat: add parser\n\nAssisted-by: Gemini:gemini-4\nAssisted-by: Gemini:gemini-4\nRefs: #1",
            ),
            Rule::TrailerHygiene,
        );

        // Stranded trailer in body (followed by stray prose), while code fence and Note: are ignored
        let stranded = "feat: add parser\n\n\
            Note: plain body note.\n\n\
            ```text\n\
            Signed-off-by: Example <example@example.com>\n\
            ```\n\n\
            Assisted-by: Gemini:gemini-4\n\
            Stray non-indented line after trailer.";
        let stranded_out = validator.validate(stranded);
        let violations = violations_of(&stranded_out);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, Rule::TrailerHygiene);
        assert_eq!(violations[0].line, Some(9));
    }

    #[test]
    fn validates_custom_trailer_formats_and_config_casing_override() {
        let mut formats = BTreeMap::new();
        formats.insert("Closes".to_string(), TrailerFormat::IssueRef);
        formats.insert("Docs-Url".to_string(), TrailerFormat::Url);
        formats.insert("Change-Id".to_string(), TrailerFormat::NonEmpty);

        let config = Config {
            verify_trailers: true,
            allowed_trailers: Some(vec![
                "Co-Authored-By".to_string(),
                "Closes".to_string(),
                "Docs-Url".to_string(),
                "Change-Id".to_string(),
            ]),
            trailer_formats: formats,
            ..Config::default()
        };
        let validator = Validator::new(config);

        // User-configured 'Co-Authored-By' casing overrides built-in 'Co-authored-by'
        let valid = "feat: add parser\n\n\
            Co-Authored-By: Jane Doe <jane@example.com>\n\
            Closes #42, org/repo#7, PROJ-99, https://example.com/issues/1\n\
            Docs-Url: https://example.com/docs\n\
            Change-Id: I1234567890abcdef";
        assert_eq!(validator.validate(valid), ValidationOutcome::Valid);

        let valid_colon_issue = "feat: add parser\n\nCloses: #42, PROJ-9";
        assert_eq!(
            validator.validate(valid_colon_issue),
            ValidationOutcome::Valid
        );

        assert_has_rule(
            &validator.validate("feat: add parser\n\nCloses: not-an-issue"),
            Rule::TrailerFormat,
        );
        assert_has_rule(
            &validator.validate("feat: add parser\n\nCloses: invalid"),
            Rule::TrailerFormat,
        );
        assert_has_rule(
            &validator.validate("feat: add parser\n\nCloses:"),
            Rule::TrailerFormat,
        );
        assert_has_rule(
            &validator.validate("feat: add parser\n\nCloses: #42, "),
            Rule::TrailerFormat,
        );
        assert_has_rule(
            &validator.validate("feat: add parser\n\nCloses: badrepo#42"),
            Rule::TrailerFormat,
        );
        assert_has_rule(
            &validator.validate("feat: add parser\n\nCloses: A-12"),
            Rule::TrailerFormat,
        );
        assert_has_rule(
            &validator.validate("feat: add parser\n\nCloses: p1-12"),
            Rule::TrailerFormat,
        );
        assert_has_rule(
            &validator.validate("feat: add parser\n\nCloses: P$-12"),
            Rule::TrailerFormat,
        );
        assert_has_rule(
            &validator.validate("feat: add parser\n\nCloses #abc"),
            Rule::TrailerFormat,
        );
        assert_has_rule(
            &validator.validate("feat: add parser\n\nDocs-Url: ftp://example.com"),
            Rule::TrailerFormat,
        );
        assert_has_rule(
            &validator.validate("feat: add parser\n\nDocs-Url: https://example.com/a b"),
            Rule::TrailerFormat,
        );
        assert_has_rule(
            &validator.validate("feat: add parser\n\nChange-Id:   "),
            Rule::TrailerFormat,
        );
    }

    #[test]
    fn checks_commit_author_and_signoff_metadata() {
        let config = Config {
            verify_trailers: true,
            verify_signoff_author: true,
            ..Config::default()
        };
        let validator = Validator::new(config);

        let meta = CommitMetadata {
            author_name: Some("Jane Doe"),
            author_email: Some("jane@example.com"),
            committer_name: Some("Merge Bot"),
            committer_email: Some("bot@example.com"),
        };

        // Matching author passes
        let ok_author = "feat: add parser\n\nSigned-off-by: Jane Doe <jane@example.com>";
        assert_eq!(
            validator.validate_with_metadata(ok_author, &meta),
            ValidationOutcome::Valid
        );

        // Committer-only metadata with two Signed-off-by lines where second matches
        let committer_only = CommitMetadata {
            author_name: None,
            author_email: None,
            committer_name: Some("Merge Bot"),
            committer_email: Some("bot@example.com"),
        };
        let two_signoffs = "feat: add parser\n\n\
            Signed-off-by: Contributor <contrib@example.com>\n\
            Signed-off-by: Merge Bot <bot@example.com>";
        assert_eq!(
            validator.validate_with_metadata(two_signoffs, &committer_only),
            ValidationOutcome::Valid
        );

        // Mismatched sign-off fails; malformed sign-off reports TrailerFormat without panicking
        let bad_signoff = "feat: add parser\n\nSigned-off-by: Someone Else <other@example.com>";
        assert_has_rule(
            &validator.validate_with_metadata(bad_signoff, &meta),
            Rule::TrailerAuthor,
        );
        let malformed_signoff = "feat: add parser\n\nSigned-off-by: malformed";
        assert_has_rule(
            &validator.validate_with_metadata(malformed_signoff, &meta),
            Rule::TrailerFormat,
        );

        // Redundant Co-authored-by matching commit author email fails
        let dup_author = "feat: add parser\n\n\
            Signed-off-by: Jane Doe <jane@example.com>\n\
            Co-authored-by: Jane D <JANE@example.com>";
        assert_has_rule(
            &validator.validate_with_metadata(dup_author, &meta),
            Rule::TrailerAuthor,
        );
    }

    #[test]
    fn covers_name_email_breaking_casing_and_substr_edge_cases() {
        assert_eq!(
            parse_name_email("Jane Doe <jane@example.com>"),
            Some(("Jane Doe", "jane@example.com"))
        );
        assert_eq!(parse_name_email("Jane\nDoe <jane@example.com>"), None);
        assert_eq!(parse_name_email("<jane@example.com>"), None);
        assert_eq!(parse_name_email("Jane <Bad> <jane@example.com>"), None);
        assert_eq!(parse_name_email("Jane <jane@example>"), None);
        assert_eq!(parse_name_email("Jane <jane@.example.com>"), None);
        assert_eq!(parse_name_email("Jane <ja ne@example.com>"), None);

        let unrelated = String::from("outside");
        assert_eq!(line_of_substr("hello\nworld", &unrelated), None);
        let shared = "ab\ncdef";
        assert_eq!(line_of_substr(&shared[..2], &shared[3..]), None);

        // Required trailers with verify_trailers = false leaves unconfigured formats unchecked
        let minimal_cfg = Config {
            verify_trailers: false,
            required_trailers: vec!["Req-Tok".to_string()],
            ..Config::default()
        };
        assert_eq!(
            Validator::new(minimal_cfg).validate("feat: add parser\n\nReq-Tok: anything"),
            ValidationOutcome::Valid
        );

        // Canonical casing from trailer_formats (without allowed_trailers) and stranded custom tokens
        let mut custom_formats = BTreeMap::new();
        custom_formats.insert("Fmt-Tok".to_string(), TrailerFormat::NonEmpty);
        let config = Config {
            verify_trailers: true,
            required_trailers: vec!["Custom-Token".to_string()],
            disallowed_trailers: vec!["Ban-Tok".to_string()],
            allowed_trailers: Some(vec![
                "Custom-Token".to_string(),
                "Allow-Tok".to_string(),
                "Fmt-Tok".to_string(),
            ]),
            trailer_formats: custom_formats.clone(),
            ..Config::default()
        };
        let validator = Validator::new(config);

        let stranded_custom = "feat: add parser\n\n\
            Custom-Token: a\n\
            Ban-Tok: b\n\
            Allow-Tok: c\n\
            Fmt-Tok: d\n\
            Stray body prose.\n\n\
            Custom-Token: ok";
        let stranded_out = validator.validate(stranded_custom);
        assert_eq!(violations_of(&stranded_out).len(), 4);
        assert!(violations_of(&ValidationOutcome::Valid).is_empty());

        let fmt_only_cfg = Config {
            verify_trailers: true,
            trailer_formats: custom_formats,
            ..Config::default()
        };
        let fmt_only = Validator::new(fmt_only_cfg);
        assert_has_rule(
            &fmt_only.validate("feat: add parser\n\nNote: plain\nFmt-Tok: stranded\nStray prose."),
            Rule::TrailerHygiene,
        );
        let fmt_out = fmt_only.validate(
            "feat: add parser\n\nfmt-tok: ok\nbreaking-change: dropped flag\nbreaking change: bad",
        );
        let violations = violations_of(&fmt_out);
        assert!(
            violations
                .iter()
                .any(|v| v.suggestion.as_deref() == Some("Fmt-Tok"))
        );
        assert!(
            violations
                .iter()
                .any(|v| v.suggestion.as_deref() == Some("BREAKING-CHANGE"))
        );
        assert!(
            violations
                .iter()
                .any(|v| v.suggestion.as_deref() == Some("BREAKING CHANGE"))
        );
    }

    fn violations_of(outcome: &ValidationOutcome) -> &[Violation] {
        match outcome {
            ValidationOutcome::Invalid { violations } => violations,
            ValidationOutcome::Valid | ValidationOutcome::Skipped { .. } => &[],
        }
    }

    fn assert_has_rule(outcome: &ValidationOutcome, expected: Rule) {
        assert!(
            matches!(outcome, ValidationOutcome::Invalid { violations } if violations.iter().any(|v| v.rule == expected)),
            "expected rule {expected:?}, got {outcome:?}"
        );
    }
}
