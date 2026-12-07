//! Git log integration for reading commits across a revision range.

use std::path::Path;
use std::process::Command;

/// A commit message loaded from git history or another input source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInput {
    /// Short or full commit hash when read from git history.
    pub sha: Option<String>,
    /// Raw commit message text.
    pub message: String,
}

/// Read commit messages from git for a revision range (`base..head`) or a
/// single revision (`HEAD`, commit SHA).
pub fn read_git_range(range: &str, repo: Option<&Path>) -> Result<Vec<CommitInput>, String> {
    let mut cmd = Command::new("git");
    if let Some(dir) = repo {
        cmd.arg("-C").arg(dir);
    }
    cmd.args(["log", "--format=%H%x1f%B%x1e"]);
    if !range.contains("..") {
        cmd.args(["-n", "1"]);
    }
    cmd.arg(range);

    let output = cmd
        .output()
        .map_err(|err| format!("failed to execute git: {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "git log failed for range '{range}': {}",
            stderr.trim()
        ));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut commits = Vec::new();
    for record in stdout.split('\x1e') {
        let record = record.trim_start_matches(['\r', '\n']);
        if record.is_empty() {
            continue;
        }
        let Some((sha, message)) = record.split_once('\x1f') else {
            continue;
        };
        commits.push(CommitInput {
            sha: Some(sha.trim().to_string()),
            message: message.to_string(),
        });
    }

    Ok(commits)
}
