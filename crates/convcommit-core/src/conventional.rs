//! Conventional Commits 1.0.0 parser and special-commit classification.

use std::borrow::Cow;

use thiserror::Error;

/// A parsed git trailer / Conventional Commits footer (`Token: value` or `Token #value`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footer<'a> {
    /// Footer token (for example `BREAKING CHANGE`, `Closes`, `Assisted-by`).
    pub token: &'a str,
    /// Separator used (`": "` or `" #"`).
    pub separator: &'a str,
    /// Footer value (may span multiple lines).
    pub value: &'a str,
}

/// A parsed Conventional Commit message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCommit<'a> {
    /// Commit type (for example `feat`, `fix`, `docs`).
    pub commit_type: &'a str,
    /// Optional scope inside parentheses (for example `core` in `fix(core): ...`).
    pub scope: Option<&'a str>,
    /// Whether `!` was present before `:`.
    pub breaking_mark: bool,
    /// Commit description following `: `.
    pub description: &'a str,
    /// Full first line (subject).
    pub subject: &'a str,
    /// Optional commit body (excluding parsed footers).
    pub body: Option<&'a str>,
    /// Parsed footers at the end of the commit message.
    pub footers: Vec<Footer<'a>>,
    /// Whether there are non-empty lines after the subject without a separating blank line.
    pub missing_body_blank_line: bool,
}

impl ParsedCommit<'_> {
    /// Return `true` if this commit marks a breaking change via `!` or a
    /// `BREAKING CHANGE` / `BREAKING-CHANGE` footer.
    pub fn is_breaking(&self) -> bool {
        self.breaking_mark
            || self
                .footers
                .iter()
                .any(|f| f.token == "BREAKING CHANGE" || f.token == "BREAKING-CHANGE")
    }
}

/// Structural parse errors for Conventional Commits 1.0.0.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
    /// The commit message has no non-empty lines.
    #[error("commit message is empty")]
    EmptyMessage,
    /// Subject line does not contain a `:` separator.
    #[error("subject must follow '<type>[optional scope]: <description>' (missing ':')")]
    MissingColon,
    /// Type before `(` or `:` is empty.
    #[error("commit type is empty")]
    EmptyType,
    /// Type contains invalid characters.
    #[error("commit type '{found}' must contain only ASCII letters, digits, '-' or '_'")]
    InvalidType {
        /// The offending type string.
        found: String,
    },
    /// Opening `(` had no matching `)`.
    #[error("unclosed scope '(' before ':'")]
    UnclosedScope,
    /// Parentheses were empty (`feat(): ...`).
    #[error("commit scope cannot be empty ('()')")]
    EmptyScope,
    /// Extra characters appeared between `)` and `:` other than `!`.
    #[error("unexpected characters '{found}' after scope before ':'")]
    TrailingAfterScope {
        /// The unexpected slice.
        found: String,
    },
    /// Missing space immediately after `:`.
    #[error("expected a single space after ':' before description")]
    MissingSpaceAfterColon,
    /// Description after `: ` is empty or whitespace-only.
    #[error("commit description after ':' cannot be empty")]
    EmptyDescription,
}

/// Strip git comment lines (`# ...`) and scissors sections
/// (`# ------------------------ >8 ------------------------`) from raw commit text.
pub fn clean_commit_message(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n");
    let mut lines = Vec::new();
    for line in normalized.lines() {
        if is_scissors_line(line) {
            break;
        }
        if line.starts_with('#') {
            continue;
        }
        lines.push(line);
    }

    // Trim leading and trailing blank lines.
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }

    lines.join("\n")
}

/// Zero-allocation fast path for [`clean_commit_message`] when `raw` has no
/// `\r`, no `#` comment lines, and no leading/trailing whitespace-only lines.
pub(crate) fn clean_commit_message_cow(raw: &str) -> Cow<'_, str> {
    if !raw.contains('\r') {
        let trimmed = raw.trim_matches('\n');
        let needs_clean = trimmed.lines().any(|line| line.starts_with('#'))
            || trimmed
                .lines()
                .next()
                .is_some_and(|line| line.trim().is_empty())
            || trimmed
                .lines()
                .next_back()
                .is_some_and(|line| line.trim().is_empty());
        if !needs_clean {
            return Cow::Borrowed(trimmed);
        }
    }
    Cow::Owned(clean_commit_message(raw))
}

/// Parse a normalized commit message (with `\n` line endings and comments already
/// stripped) according to Conventional Commits 1.0.0.
pub fn parse_conventional(message: &str) -> Result<ParsedCommit<'_>, ParseError> {
    let trimmed_end = message.trim_end_matches(['\r', '\n']);
    if trimmed_end.trim().is_empty() {
        return Err(ParseError::EmptyMessage);
    }

    let (subject, rest) = match trimmed_end.split_once('\n') {
        Some((first, after)) => (first.trim_end_matches('\r'), Some(after)),
        None => (trimmed_end.trim_end_matches('\r'), None),
    };

    if subject.trim().is_empty() {
        return Err(ParseError::EmptyMessage);
    }

    let (prefix, after_colon) = subject.split_once(':').ok_or(ParseError::MissingColon)?;

    let (commit_type, scope, breaking_mark) = parse_prefix(prefix)?;

    if after_colon.is_empty() {
        return Err(ParseError::EmptyDescription);
    }
    if !after_colon.starts_with(' ') {
        return Err(ParseError::MissingSpaceAfterColon);
    }
    let description = after_colon[1..].trim_start();
    if description.is_empty() {
        return Err(ParseError::EmptyDescription);
    }

    let mut missing_body_blank_line = false;
    let (body, footers) = match rest {
        None => (None, Vec::new()),
        Some(after_subject) => {
            if after_subject.trim().is_empty() {
                (None, Vec::new())
            } else {
                let first_after = after_subject.lines().next().unwrap_or("");
                if !first_after.trim().is_empty() {
                    missing_body_blank_line = true;
                }
                let body_block = after_subject.trim_start_matches(['\r', '\n']);
                split_body_and_footers(body_block)
            }
        }
    };

    Ok(ParsedCommit {
        commit_type,
        scope,
        breaking_mark,
        description,
        subject,
        body,
        footers,
        missing_body_blank_line,
    })
}

/// Return `true` if the subject is a git-generated merge commit.
pub fn is_merge_commit(subject: &str) -> bool {
    subject.starts_with("Merge ")
        || subject.starts_with("Merge branch ")
        || subject.starts_with("Merge pull request ")
        || subject.starts_with("Merge remote-tracking branch ")
        || subject.starts_with("Merge tag ")
}

/// Return `true` if the subject is a git-generated revert commit (`Revert "..."`).
pub fn is_revert_commit(subject: &str) -> bool {
    subject.starts_with("Revert \"") || subject.starts_with("Reapply \"")
}

/// Return `true` if the subject is a git autosquash commit (`fixup!`, `squash!`, `amend!`).
pub fn is_fixup_commit(subject: &str) -> bool {
    subject.starts_with("fixup! ")
        || subject.starts_with("squash! ")
        || subject.starts_with("amend! ")
}

/// Return `true` if the subject is a WIP commit (`WIP`, `wip`, `WIP: ...`, `[WIP] ...`).
pub fn is_wip_commit(subject: &str) -> bool {
    let trimmed = subject.trim();
    trimmed.eq_ignore_ascii_case("wip")
        || trimmed
            .get(..4)
            .is_some_and(|p| p.eq_ignore_ascii_case("wip ") || p.eq_ignore_ascii_case("wip:"))
        || trimmed
            .get(..5)
            .is_some_and(|p| p.eq_ignore_ascii_case("[wip]"))
}

fn is_scissors_line(line: &str) -> bool {
    line.starts_with("# ") && line.contains(">8") && line.contains("----")
}

fn parse_prefix(prefix: &str) -> Result<(&str, Option<&str>, bool), ParseError> {
    if prefix.is_empty() {
        return Err(ParseError::EmptyType);
    }

    if let Some(open_idx) = prefix.find('(') {
        let commit_type = &prefix[..open_idx];
        validate_type_syntax(commit_type)?;

        let after_open = &prefix[open_idx + 1..];
        let close_offset = after_open.find(')').ok_or(ParseError::UnclosedScope)?;
        let scope = &after_open[..close_offset];
        if scope.trim().is_empty() {
            return Err(ParseError::EmptyScope);
        }

        let after_close = &after_open[close_offset + 1..];
        let breaking_mark = match after_close {
            "" => false,
            "!" => true,
            other => {
                return Err(ParseError::TrailingAfterScope {
                    found: other.to_string(),
                });
            }
        };

        Ok((commit_type, Some(scope), breaking_mark))
    } else {
        let (commit_type, breaking_mark) = match prefix.strip_suffix('!') {
            Some(stripped) => (stripped, true),
            None => (prefix, false),
        };
        validate_type_syntax(commit_type)?;
        Ok((commit_type, None, breaking_mark))
    }
}

fn validate_type_syntax(commit_type: &str) -> Result<(), ParseError> {
    if commit_type.is_empty() {
        return Err(ParseError::EmptyType);
    }
    let valid = commit_type
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && commit_type
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic());
    if !valid {
        return Err(ParseError::InvalidType {
            found: commit_type.to_string(),
        });
    }
    Ok(())
}

fn split_body_and_footers(block: &str) -> (Option<&str>, Vec<Footer<'_>>) {
    // Conventional Commits 1.0.0 footers live in the final paragraph separated
    // by a blank line (or the entire trailing block if there is no body).
    let trimmed = block.trim_end();
    if trimmed.is_empty() {
        return (None, Vec::new());
    }

    // Locate the start of the last paragraph.
    let (body_part, candidate_paragraph) = match trimmed.rfind("\n\n") {
        Some(idx) => (Some(trimmed[..idx].trim_end()), &trimmed[idx + 2..]),
        None => (None, trimmed),
    };

    let footers = parse_footer_paragraph(candidate_paragraph);
    if !footers.is_empty() {
        let body = body_part.filter(|b| !b.is_empty());
        (body, footers)
    } else {
        (Some(trimmed), Vec::new())
    }
}

fn parse_footer_paragraph(paragraph: &str) -> Vec<Footer<'_>> {
    let mut footers = Vec::new();
    let mut lines = paragraph.lines().peekable();

    // Every footer paragraph must start with a valid footer line; continuation
    // lines (indented or plain lines after a footer) attach to the last footer.
    let Some(first) = lines.next() else {
        return footers;
    };
    let Some(first_footer) = parse_footer_line(first) else {
        return footers;
    };
    footers.push(first_footer);

    for line in lines {
        if let Some(next_footer) = parse_footer_line(line) {
            footers.push(next_footer);
        } else if !line.starts_with(' ') && !line.starts_with('\t') {
            // Non-indented non-footer line means this paragraph is prose, not footers,
            // unless it is continuing a BREAKING CHANGE value.
            if footers
                .last()
                .is_some_and(|f| f.token == "BREAKING CHANGE" || f.token == "BREAKING-CHANGE")
            {
                continue;
            }
            return Vec::new();
        }
    }

    footers
}

/// Return `true` if a line looks like a git trailer / Conventional Commit footer.
pub fn parse_footer_line(line: &str) -> Option<Footer<'_>> {
    if let Some((token, value)) = line.split_once(": ")
        && (is_valid_footer_token(token) || token.eq_ignore_ascii_case("BREAKING CHANGE"))
    {
        return Some(Footer {
            token,
            separator: ": ",
            value,
        });
    }

    if let Some(token) = line.strip_suffix(':')
        && (is_valid_footer_token(token) || token.eq_ignore_ascii_case("BREAKING CHANGE"))
    {
        return Some(Footer {
            token,
            separator: ":",
            value: "",
        });
    }

    if let Some((token, value)) = line.split_once(" #")
        && is_valid_footer_token(token)
        && !value.is_empty()
    {
        return Some(Footer {
            token,
            separator: " #",
            value,
        });
    }

    None
}

fn is_valid_footer_token(token: &str) -> bool {
    !token.is_empty()
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

#[cfg(test)]
mod tests {
    use crate::conventional::{
        ParseError, clean_commit_message, is_fixup_commit, is_merge_commit, is_revert_commit,
        is_wip_commit, parse_conventional,
    };

    #[test]
    fn parses_simple_and_scoped_commits() {
        let parsed = parse_conventional("feat(core): add parser").expect("parse");
        assert_eq!(parsed.commit_type, "feat");
        assert_eq!(parsed.scope, Some("core"));
        assert!(!parsed.breaking_mark);
        assert_eq!(parsed.description, "add parser");
        assert!(parsed.body.is_none());
        assert!(parsed.footers.is_empty());
        assert!(!parsed.missing_body_blank_line);
    }

    #[test]
    fn parses_breaking_mark_body_and_footers() {
        let msg = "feat(api)!: change return type\n\nExplain why this changed.\n\nBREAKING CHANGE: returns Result now\nAssisted-by: Gemini:gemini-4\nCloses #42";
        let parsed = parse_conventional(msg).expect("parse");
        assert!(parsed.breaking_mark);
        assert!(parsed.is_breaking());
        assert_eq!(parsed.body, Some("Explain why this changed."));
        assert_eq!(parsed.footers.len(), 3);
        assert_eq!(parsed.footers[0].token, "BREAKING CHANGE");
        assert_eq!(parsed.footers[1].token, "Assisted-by");
        assert_eq!(parsed.footers[2].token, "Closes");
        assert_eq!(parsed.footers[2].value, "42");
    }

    #[test]
    fn detects_missing_blank_line_before_body() {
        let parsed = parse_conventional("fix: handle error\nbody right away").expect("parse");
        assert!(parsed.missing_body_blank_line);
        assert_eq!(parsed.body, Some("body right away"));
    }

    #[test]
    fn reports_specific_syntax_errors() {
        assert_eq!(parse_conventional(""), Err(ParseError::EmptyMessage));
        assert_eq!(
            parse_conventional("add feature"),
            Err(ParseError::MissingColon)
        );
        assert_eq!(
            parse_conventional(": add feature"),
            Err(ParseError::EmptyType)
        );
        assert_eq!(
            parse_conventional("feat(): add feature"),
            Err(ParseError::EmptyScope)
        );
        assert_eq!(
            parse_conventional("feat(core: add feature"),
            Err(ParseError::UnclosedScope)
        );
        assert_eq!(
            parse_conventional("feat:add feature"),
            Err(ParseError::MissingSpaceAfterColon)
        );
        assert_eq!(
            parse_conventional("feat:   "),
            Err(ParseError::EmptyDescription)
        );
    }

    #[test]
    fn cleans_comments_and_scissors() {
        let raw = "feat: add cli\n\n# Please enter the commit message\nBody line.\n# ------------------------ >8 ------------------------\n# Do not modify or remove the line above.\ndiff --git a/foo b/foo\n+bar\n";
        assert_eq!(clean_commit_message(raw), "feat: add cli\n\nBody line.");
    }

    #[test]
    fn classifies_special_commits() {
        assert!(is_merge_commit("Merge pull request #12 from user/branch"));
        assert!(is_revert_commit("Revert \"feat: add foo\""));
        assert!(is_fixup_commit("fixup! feat: add foo"));
        assert!(is_fixup_commit("squash! feat: add foo"));
        assert!(is_fixup_commit("amend! feat: add foo"));
        assert!(is_wip_commit("WIP: draft"));
        assert!(is_wip_commit("wip"));
        assert!(is_wip_commit("[WIP] draft"));
        assert!(!is_wip_commit("feat: wipe cache"));
    }

    #[test]
    fn parses_additional_syntax_and_footer_edge_cases() {
        // Breaking mark without scope
        let parsed = parse_conventional("feat!: drop legacy format").expect("parse");
        assert!(parsed.is_breaking());
        assert_eq!(parsed.scope, None);

        // Trailing characters after scope
        assert_eq!(
            parse_conventional("feat(core)oops: add foo"),
            Err(ParseError::TrailingAfterScope {
                found: "oops".to_string(),
            })
        );

        // Invalid commit type syntax
        assert_eq!(
            parse_conventional("123: add foo"),
            Err(ParseError::InvalidType {
                found: "123".to_string(),
            })
        );

        // Empty description when nothing follows ':'
        assert_eq!(
            parse_conventional("feat:"),
            Err(ParseError::EmptyDescription)
        );

        // Blank subject before body
        assert_eq!(
            parse_conventional("   \nbody"),
            Err(ParseError::EmptyMessage)
        );

        // Subject followed only by whitespace lines
        let parsed = parse_conventional("feat: add foo\n\n   \n").expect("parse");
        assert!(parsed.body.is_none());
        assert!(parsed.footers.is_empty());

        // Multi-line BREAKING-CHANGE footer with continuation line
        let msg = "feat: change config\n\nBREAKING-CHANGE: old key removed\nuse the new key instead\n  indented detail";
        let parsed = parse_conventional(msg).expect("parse");
        assert!(parsed.is_breaking());
        assert!(parsed.body.is_none());
        assert_eq!(parsed.footers.len(), 1);
        assert_eq!(parsed.footers[0].token, "BREAKING-CHANGE");

        // Paragraph starting with trailer-like line followed by plain prose is treated as body
        let msg =
            "docs: update guide\n\nNote: this starts with a colon\nbut continues as plain prose";
        let parsed = parse_conventional(msg).expect("parse");
        assert!(parsed.footers.is_empty());
        assert!(parsed.body.is_some());

        // Fast-path vs slow-path cleaning equivalence
        let clean = "feat: add foo\n\nBody text.";
        assert_eq!(
            crate::conventional::clean_commit_message_cow(clean).as_ref(),
            clean
        );
        let crlf = "\r\n  \r\nfeat: add foo\r\n# comment\r\n\r\n";
        assert_eq!(
            crate::conventional::clean_commit_message_cow(crlf).as_ref(),
            "feat: add foo"
        );
    }
}
