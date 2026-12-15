//! Git log integration for reading commits across a revision range.

use std::path::Path;
use std::process::Command;

/// A commit message loaded from git history or another input source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitInput {
    /// Short or full commit hash when read from git history.
    pub sha: Option<String>,
    /// Git commit author name when read from git history.
    pub author_name: Option<String>,
    /// Git commit author email when read from git history.
    pub author_email: Option<String>,
    /// Git committer name when read from git history.
    pub committer_name: Option<String>,
    /// Git committer email when read from git history.
    pub committer_email: Option<String>,
    /// Raw commit message text.
    pub message: String,
}

/// Read commit messages and author/committer metadata from git for a revision
/// range (`base..head`) or a single revision (`HEAD`, commit SHA).
pub fn read_git_range(range: &str, repo: Option<&Path>) -> Result<Vec<CommitInput>, String> {
    let mut cmd = Command::new("git");
    if let Some(dir) = repo {
        cmd.arg("-C").arg(dir);
    }
    cmd.args(["log", "--format=%H%x1f%an%x1f%ae%x1f%cn%x1f%ce%x1f%B%x1e"]);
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
        let mut fields = record.splitn(6, '\x1f');
        let (
            Some(sha),
            Some(author_name),
            Some(author_email),
            Some(committer_name),
            Some(committer_email),
            Some(message),
        ) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        )
        else {
            continue;
        };
        commits.push(CommitInput {
            sha: Some(sha.trim().to_string()),
            author_name: Some(author_name.to_string()),
            author_email: Some(author_email.to_string()),
            committer_name: Some(committer_name.to_string()),
            committer_email: Some(committer_email.to_string()),
            message: message.to_string(),
        });
    }

    Ok(commits)
}
