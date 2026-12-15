//! Configuration schema and discovery for `convcommit`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Default Conventional Commit types accepted when `allowed_types` is not overridden.
pub const DEFAULT_ALLOWED_TYPES: &[&str] = &[
    "build", "chore", "ci", "docs", "feat", "fix", "perf", "refactor", "revert", "style", "test",
];

/// Config filenames searched during upward directory discovery, in priority order.
pub const CONFIG_FILENAMES: &[&str] = &["convcommit.toml", ".convcommit.toml"];

/// Errors returned when loading or parsing a configuration file.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// Failed to read the configuration file from disk.
    #[error("failed to read config file {path}: {source}")]
    Io {
        /// Path that failed to read.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// Failed to parse the configuration TOML.
    #[error("failed to parse config TOML: {0}")]
    Parse(#[from] toml::de::Error),
}

/// Policy for capitalization of the first letter of the commit description
/// (the text immediately following `<type>(<scope>): `).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capitalization {
    /// Require the description to start with a lowercase character (`feat: add foo`).
    #[default]
    Disallow,
    /// Require the description to start with an uppercase character (`feat: Add foo`).
    Require,
    /// Allow either lowercase or uppercase.
    Ignore,
}

/// Expected value format for a git trailer / Conventional Commits footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrailerFormat {
    /// `Name <email@domain>` (for example `Jane Doe <jane@example.com>`).
    NameEmail,
    /// `<provider>:<model>` without whitespace (for example `Gemini:gemini-4-carbon`).
    ProviderModel,
    /// `#123`, `owner/repo#123`, `PROJ-123`, or an `http://` / `https://` URL.
    IssueRef,
    /// `http://` or `https://` URL without whitespace.
    Url,
    /// Any non-empty value after trimming whitespace.
    NonEmpty,
}

/// Complete validation configuration for `convcommit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Allowed Conventional Commit types (empty list allows any valid lowercase type).
    pub allowed_types: Vec<String>,
    /// Optional allowlist of scopes (when `Some`, scopes must be in this list).
    pub allowed_scopes: Option<Vec<String>>,
    /// Maximum character length of the subject line (`0` disables the check).
    pub subject_length: usize,
    /// Maximum character length of body lines (`0` disables the check).
    pub body_line_length: usize,
    /// Capitalization policy for the start of the commit description.
    pub subject_capitalized: Capitalization,
    /// Reject subjects ending with a trailing period (`.`).
    pub subject_no_period: bool,
    /// Require an empty line between the subject and the commit body.
    pub require_body_blank_line: bool,
    /// Verify that the commit description starts with a present-tense imperative verb.
    pub imperative: bool,
    /// Additional imperative verbs to accept (case-insensitive).
    pub extra_verbs: Vec<String>,
    /// Additional words to reject as non-imperative (case-insensitive).
    pub disallowed_verbs: Vec<String>,
    /// Skip validation for merge commits (`Merge ...`).
    pub ignore_merge_commits: bool,
    /// Skip validation for git-generated revert commits (`Revert "..."`).
    pub ignore_revert_commits: bool,
    /// Skip validation for autosquash commits (`fixup!`, `squash!`, `amend!`).
    pub ignore_fixup_commits: bool,
    /// Skip validation for work-in-progress commits (`WIP` / `wip`).
    pub ignore_wip_commits: bool,
    /// Enable trailer hygiene checks and built-in value format checks for standard `*-by` footers.
    pub verify_trailers: bool,
    /// Require `Signed-off-by` (when present) to match the git commit author or committer.
    pub verify_signoff_author: bool,
    /// Trailer tokens required on every validated commit (matched case-insensitively).
    pub required_trailers: Vec<String>,
    /// Trailer tokens rejected when present (matched case-insensitively).
    pub disallowed_trailers: Vec<String>,
    /// Optional allowlist of permitted trailer tokens (matched case-insensitively).
    pub allowed_trailers: Option<Vec<String>>,
    /// Per-token trailer value format rules (matched case-insensitively; overrides built-ins).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub trailer_formats: BTreeMap<String, TrailerFormat>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            allowed_types: DEFAULT_ALLOWED_TYPES
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            allowed_scopes: None,
            subject_length: 50,
            body_line_length: 72,
            subject_capitalized: Capitalization::Disallow,
            subject_no_period: true,
            require_body_blank_line: true,
            imperative: true,
            extra_verbs: Vec::new(),
            disallowed_verbs: Vec::new(),
            ignore_merge_commits: true,
            ignore_revert_commits: true,
            ignore_fixup_commits: true,
            ignore_wip_commits: false,
            verify_trailers: false,
            verify_signoff_author: false,
            required_trailers: Vec::new(),
            disallowed_trailers: Vec::new(),
            allowed_trailers: None,
            trailer_formats: BTreeMap::new(),
        }
    }
}

impl Config {
    /// Parse configuration from a TOML string.
    pub fn from_toml_str(input: &str) -> Result<Self, ConfigError> {
        Ok(toml::from_str(input)?)
    }

    /// Load configuration from a TOML file on disk.
    pub fn from_file(path: &Path) -> Result<Self, ConfigError> {
        let content = fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml_str(&content)
    }

    /// Search `start_dir` and its ancestors for `convcommit.toml` or `.convcommit.toml`,
    /// stopping at the repository root (`.git`) if encountered.
    pub fn discover(start_dir: &Path) -> Result<Option<(PathBuf, Self)>, ConfigError> {
        let mut dir = Some(start_dir);
        while let Some(current) = dir {
            for filename in CONFIG_FILENAMES {
                let candidate = current.join(filename);
                if candidate.is_file() {
                    let config = Self::from_file(&candidate)?;
                    return Ok(Some((candidate, config)));
                }
            }
            if current.join(".git").exists() {
                break;
            }
            dir = current.parent();
        }
        Ok(None)
    }

    /// Serialize this configuration as pretty-printed TOML.
    pub fn to_toml_string(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::config::{Capitalization, Config, TrailerFormat};

    #[test]
    fn default_config_roundtrips_toml() {
        let cfg = Config::default();
        let rendered = cfg.to_toml_string().expect("serialize default config");
        let parsed = Config::from_toml_str(&rendered).expect("parse rendered config");
        assert_eq!(cfg, parsed);
    }

    #[test]
    fn partial_toml_uses_defaults() {
        let cfg = Config::from_toml_str("subject_length = 72\nextra_verbs = [\"myverb\"]\n")
            .expect("parse partial config");
        assert_eq!(cfg.subject_length, 72);
        assert_eq!(cfg.body_line_length, 72);
        assert_eq!(cfg.subject_capitalized, Capitalization::Disallow);
        assert_eq!(cfg.extra_verbs, vec!["myverb"]);
        assert!(cfg.imperative);
    }

    #[test]
    fn unknown_field_is_rejected() {
        let err = Config::from_toml_str("subjet_length = 50\n").unwrap_err();
        assert!(err.to_string().contains("unknown field"));
    }

    #[test]
    fn loads_from_file_and_reports_io_error() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let missing = dir.path().join("missing.toml");
        let err = Config::from_file(&missing).unwrap_err();
        assert!(err.to_string().contains("failed to read config file"));

        let path = dir.path().join("convcommit.toml");
        std::fs::write(&path, "subject_length = 64\n").expect("write config");
        let cfg = Config::from_file(&path).expect("load config");
        assert_eq!(cfg.subject_length, 64);
    }

    #[test]
    fn discovers_config_upward_and_stops_at_git_root() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let outer = dir.path();
        std::fs::write(outer.join("convcommit.toml"), "subject_length = 99\n").expect("write");

        let repo = outer.join("repo");
        let nested = repo.join("a/b");
        std::fs::create_dir_all(&nested).expect("mkdir");
        std::fs::create_dir(repo.join(".git")).expect("mkdir .git");

        // Stops at `.git` root, so it must NOT pick up outer/convcommit.toml.
        assert_eq!(Config::discover(&nested).expect("discover"), None);

        // Hidden `.convcommit.toml` inside repo is found from nested dir.
        let hidden = repo.join(".convcommit.toml");
        std::fs::write(&hidden, "subject_length = 60\n").expect("write");
        let (found_path, cfg) = Config::discover(&nested)
            .expect("discover")
            .expect("config found");
        assert_eq!(found_path, hidden);
        assert_eq!(cfg.subject_length, 60);
    }

    #[test]
    fn trailer_config_fields_roundtrip_toml() {
        let mut formats = BTreeMap::new();
        formats.insert("Assisted-by".to_string(), TrailerFormat::ProviderModel);
        formats.insert("Closes".to_string(), TrailerFormat::IssueRef);

        let cfg = Config {
            verify_trailers: true,
            verify_signoff_author: true,
            required_trailers: vec!["Signed-off-by".to_string()],
            disallowed_trailers: vec!["Co-authored-by".to_string()],
            allowed_trailers: Some(vec![
                "Signed-off-by".to_string(),
                "Assisted-by".to_string(),
                "Closes".to_string(),
            ]),
            trailer_formats: formats,
            ..Config::default()
        };

        let rendered = cfg.to_toml_string().expect("serialize trailer config");
        let parsed = Config::from_toml_str(&rendered).expect("parse trailer config");
        assert_eq!(cfg, parsed);
    }
}
