//! CLI entry point for `convcommit`.

mod git;

use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{ArgGroup, Parser, ValueEnum};
use convcommit_core::{
    CommitMetadata, Config, Rule, ValidationOutcome, Validator, clean_commit_message,
};
use serde::Serialize;

use crate::git::{CommitInput, read_git_range};

/// Verify Conventional Commits and present-tense imperative commit subjects.
#[derive(Debug, Parser)]
#[command(name = "convcommit", version, about)]
#[command(group(
    ArgGroup::new("input")
        .required(true)
        .args(["commit_file", "file", "range", "message", "stdin", "print_config"])
))]
struct Cli {
    /// Path to a commit message file (positional shorthand for git commit-msg hooks).
    #[arg(value_name = "COMMIT_MSG_FILE")]
    commit_file: Option<PathBuf>,

    /// Path to a commit message file.
    #[arg(short = 'f', long = "file", value_name = "PATH")]
    file: Option<PathBuf>,

    /// Git revision range (for example `origin/main..HEAD`) or single revision (`HEAD`).
    #[arg(short = 'r', long = "range", value_name = "REV_RANGE")]
    range: Option<String>,

    /// Validate a literal commit message string (for example a PR title).
    #[arg(short = 'm', long = "message", value_name = "TEXT")]
    message: Option<String>,

    /// Read a single commit message from standard input.
    #[arg(long = "stdin")]
    stdin: bool,

    /// Print the effective resolved configuration as TOML and exit.
    #[arg(long = "print-config")]
    print_config: bool,

    /// Path to a configuration file (`convcommit.toml`).
    #[arg(short = 'c', long = "config", value_name = "PATH")]
    config: Option<PathBuf>,

    /// Ignore repository configuration files and use built-in defaults.
    #[arg(long = "no-config")]
    no_config: bool,

    /// Repository directory used for `--range` and config discovery.
    #[arg(long = "repo", value_name = "DIR")]
    repo: Option<PathBuf>,

    /// Output format.
    #[arg(long = "format", value_enum, default_value_t = OutputFormat::Human)]
    format: OutputFormat,

    /// Suppress success output.
    #[arg(short = 'q', long = "quiet")]
    quiet: bool,

    /// Disable the present-tense imperative mood check.
    #[arg(long = "no-imperative")]
    no_imperative: bool,

    /// Override maximum subject length (`0` disables).
    #[arg(long = "subject-length", value_name = "N")]
    subject_length: Option<usize>,

    /// Override maximum body line length (`0` disables).
    #[arg(long = "body-line-length", value_name = "N")]
    body_line_length: Option<usize>,

    /// Additional imperative verb to allow (repeatable).
    #[arg(long = "allow-verb", value_name = "VERB")]
    allow_verbs: Vec<String>,

    /// Additional word to reject as non-imperative (repeatable).
    #[arg(long = "disallow-verb", value_name = "VERB")]
    disallow_verbs: Vec<String>,

    /// Replace allowed commit types (repeatable).
    #[arg(long = "allow-type", value_name = "TYPE")]
    allow_types: Vec<String>,

    /// Skip WIP commits (`WIP`, `wip`, `[WIP]`).
    #[arg(long = "ignore-wip")]
    ignore_wip: bool,

    /// Enable trailer hygiene and built-in `*-by` value format checks.
    #[arg(long = "verify-trailers")]
    verify_trailers: bool,

    /// Verify `Signed-off-by` matches the git commit author or committer in `--range` mode.
    #[arg(long = "verify-signoff-author")]
    verify_signoff_author: bool,

    /// Require a trailer token on every commit (repeatable).
    #[arg(long = "require-trailer", value_name = "TOKEN")]
    require_trailers: Vec<String>,

    /// Reject a trailer token when present (repeatable).
    #[arg(long = "disallow-trailer", value_name = "TOKEN")]
    disallow_trailers: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    Human,
    Json,
    Github,
}

#[derive(Debug, Serialize)]
struct CommitReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    sha: Option<String>,
    subject: String,
    #[serde(flatten)]
    outcome: ValidationOutcome,
}

#[derive(Debug, Serialize)]
struct RunReport {
    ok: bool,
    checked: usize,
    passed: usize,
    skipped: usize,
    failed: usize,
    results: Vec<CommitReport>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<bool, String> {
    let config = load_config(&cli)?;

    if cli.print_config {
        let rendered = config
            .to_toml_string()
            .map_err(|err| format!("failed to serialize config: {err}"))?;
        print!("{rendered}");
        return Ok(true);
    }

    let inputs = collect_inputs(&cli)?;
    let validator = Validator::new(config);

    let mut passed = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut results = Vec::with_capacity(inputs.len());

    for input in inputs {
        let cleaned = clean_commit_message(&input.message);
        let subject = cleaned.lines().next().unwrap_or("").to_string();
        let metadata = CommitMetadata {
            author_name: input.author_name.as_deref(),
            author_email: input.author_email.as_deref(),
            committer_name: input.committer_name.as_deref(),
            committer_email: input.committer_email.as_deref(),
        };
        let outcome = validator.validate_with_metadata(&input.message, &metadata);
        match &outcome {
            ValidationOutcome::Valid => passed += 1,
            ValidationOutcome::Skipped { .. } => skipped += 1,
            ValidationOutcome::Invalid { .. } => failed += 1,
        }
        results.push(CommitReport {
            sha: input.sha,
            subject,
            outcome,
        });
    }

    let report = RunReport {
        ok: failed == 0,
        checked: results.len(),
        passed,
        skipped,
        failed,
        results,
    };

    match cli.format {
        OutputFormat::Human => render_human(&report, cli.quiet),
        OutputFormat::Github => render_github(&report, cli.quiet),
        OutputFormat::Json => {
            let json = serde_json::to_string_pretty(&report)
                .map_err(|err| format!("failed to serialize JSON output: {err}"))?;
            println!("{json}");
        }
    }

    Ok(report.ok)
}

fn load_config(cli: &Cli) -> Result<Config, String> {
    let mut config = if let Some(path) = &cli.config {
        Config::from_file(path).map_err(|err| err.to_string())?
    } else if cli.no_config {
        Config::default()
    } else {
        let start = match &cli.repo {
            Some(dir) => dir.clone(),
            None => std::env::current_dir()
                .map_err(|err| format!("failed to read current directory: {err}"))?,
        };
        match Config::discover(&start).map_err(|err| err.to_string())? {
            Some((_path, cfg)) => cfg,
            None => Config::default(),
        }
    };

    if cli.no_imperative {
        config.imperative = false;
    }
    if let Some(len) = cli.subject_length {
        config.subject_length = len;
    }
    if let Some(len) = cli.body_line_length {
        config.body_line_length = len;
    }
    if !cli.allow_verbs.is_empty() {
        config.extra_verbs.extend(cli.allow_verbs.iter().cloned());
    }
    if !cli.disallow_verbs.is_empty() {
        config
            .disallowed_verbs
            .extend(cli.disallow_verbs.iter().cloned());
    }
    if !cli.allow_types.is_empty() {
        config.allowed_types = cli.allow_types.clone();
    }
    if cli.ignore_wip {
        config.ignore_wip_commits = true;
    }
    if cli.verify_trailers {
        config.verify_trailers = true;
    }
    if cli.verify_signoff_author {
        config.verify_signoff_author = true;
    }
    if !cli.require_trailers.is_empty() {
        config
            .required_trailers
            .extend(cli.require_trailers.iter().cloned());
    }
    if !cli.disallow_trailers.is_empty() {
        config
            .disallowed_trailers
            .extend(cli.disallow_trailers.iter().cloned());
    }

    Ok(config)
}

fn collect_inputs(cli: &Cli) -> Result<Vec<CommitInput>, String> {
    if let Some(path) = cli.file.as_deref().or(cli.commit_file.as_deref()) {
        let message = read_message_file(path)?;
        return Ok(vec![CommitInput {
            message,
            ..CommitInput::default()
        }]);
    }

    if let Some(message) = &cli.message {
        return Ok(vec![CommitInput {
            message: message.clone(),
            ..CommitInput::default()
        }]);
    }

    if cli.stdin {
        let mut buf = String::new();
        io::stdin()
            .read_to_string(&mut buf)
            .map_err(|err| format!("failed to read commit message from stdin: {err}"))?;
        return Ok(vec![CommitInput {
            message: buf,
            ..CommitInput::default()
        }]);
    }

    if let Some(range) = &cli.range {
        return read_git_range(range, cli.repo.as_deref());
    }

    Err("no input specified".to_string())
}

fn read_message_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|err| {
        format!(
            "failed to read commit message file {}: {err}",
            path.display()
        )
    })
}

fn render_human(report: &RunReport, quiet: bool) {
    let use_color = io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    let (red, green, dim, reset) = if use_color {
        ("\x1b[31;1m", "\x1b[32;1m", "\x1b[2m", "\x1b[0m")
    } else {
        ("", "", "", "")
    };

    let mut had_imperative_error = false;
    for entry in &report.results {
        if let ValidationOutcome::Invalid { violations } = &entry.outcome {
            let label = match &entry.sha {
                Some(sha) => format!("FAIL {}", short_sha(sha)),
                None => "FAIL".to_string(),
            };
            eprintln!("{red}{label}{reset}: {}", entry.subject);
            for v in violations {
                if v.rule == Rule::ImperativeMood {
                    had_imperative_error = true;
                }
                let rule_name = rule_slug(v.rule);
                match v.line {
                    Some(line) if line > 1 => {
                        eprintln!("  {dim}[{rule_name} line {line}]{reset} {}", v.message);
                    }
                    _ => {
                        eprintln!("  {dim}[{rule_name}]{reset} {}", v.message);
                    }
                }
            }
        }
    }

    if report.failed > 0 {
        if had_imperative_error {
            eprintln!(
                "\nHint: start descriptions with a present-tense imperative verb \
                 (for example: \"add parser\", not \"added\" or \"adds\")."
            );
        }
        eprintln!(
            "{red}Failed{reset}: {} of {} commit(s) invalid ({} passed, {} skipped).",
            report.failed, report.checked, report.passed, report.skipped
        );
    } else if !quiet {
        let skipped_note = if report.skipped > 0 {
            format!(" ({} skipped)", report.skipped)
        } else {
            String::new()
        };
        println!(
            "{green}OK{reset}: {} commit(s) verified{skipped_note}.",
            report.passed
        );
    }
}

fn render_github(report: &RunReport, quiet: bool) {
    for entry in &report.results {
        if let ValidationOutcome::Invalid { violations } = &entry.outcome {
            let prefix = match &entry.sha {
                Some(sha) => format!("{}: {}", short_sha(sha), entry.subject),
                None => entry.subject.clone(),
            };
            for v in violations {
                let title = format!("convcommit ({})", rule_slug(v.rule));
                let body = format!("{prefix} - {}", v.message);
                println!(
                    "::error title={}::{}",
                    escape_github_property(&title),
                    escape_github_data(&body)
                );
            }
        }
    }

    if report.failed > 0 {
        eprintln!(
            "Failed: {} of {} commit(s) invalid ({} passed, {} skipped).",
            report.failed, report.checked, report.passed, report.skipped
        );
    } else if !quiet {
        println!(
            "OK: {} commit(s) verified ({} skipped).",
            report.passed, report.skipped
        );
    }
}

fn short_sha(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

fn rule_slug(rule: Rule) -> &'static str {
    match rule {
        Rule::ConventionalSyntax => "conventional-syntax",
        Rule::AllowedType => "allowed-type",
        Rule::AllowedScope => "allowed-scope",
        Rule::SubjectLength => "subject-length",
        Rule::SubjectCapitalization => "subject-capitalization",
        Rule::SubjectNoPeriod => "subject-no-period",
        Rule::ImperativeMood => "imperative-mood",
        Rule::BodyBlankLine => "body-blank-line",
        Rule::BodyLineLength => "body-line-length",
        Rule::RequiredTrailer => "required-trailer",
        Rule::DisallowedTrailer => "disallowed-trailer",
        Rule::TrailerFormat => "trailer-format",
        Rule::TrailerHygiene => "trailer-hygiene",
        Rule::TrailerAuthor => "trailer-author",
    }
}

fn escape_github_data(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

fn escape_github_property(s: &str) -> String {
    escape_github_data(s)
        .replace(':', "%3A")
        .replace(',', "%2C")
}
