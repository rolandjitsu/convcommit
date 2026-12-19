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

const LOG_FORMAT: &str = "--format=%H%x1f%an%x1f%ae%x1f%cn%x1f%ce%x1f%B%x1e";

/// Read commit messages and author/committer metadata from git for a revision
/// range (`base..head`) or a single revision (`HEAD`, commit SHA).
///
/// When `base` is not a commit in the repository (the first push before
/// `origin/main` exists, or a CI push event whose `before` was replaced by a
/// force-push), this reads the commits on `head` that are not on another
/// remote-tracking branch instead, and prints a warning.
pub fn read_git_range(range: &str, repo: Option<&Path>) -> Result<Vec<CommitInput>, String> {
    let revs = match missing_base_head(range, repo) {
        Some((base, head_sha)) => {
            let revs = unpushed_revs(&head_sha, repo)?;
            eprintln!(
                "warning: range base '{base}' is not a commit in this repository; \
                 checking commits not on another remote branch instead"
            );
            revs
        }
        None if range.contains("..") => vec![range.to_string()],
        None => vec!["-n".into(), "1".into(), range.to_string()],
    };

    let stdout = git_stdout(
        git(repo).args(["log", LOG_FORMAT]).args(&revs),
        &format!("git log failed for range '{range}'"),
    )?;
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

/// Returns `base` and the resolved `head` SHA when `range` is `base..head`,
/// `base` is not a commit here, and `head` is.
fn missing_base_head<'a>(range: &'a str, repo: Option<&Path>) -> Option<(&'a str, String)> {
    let (base, head) = range.split_once("..")?;
    // `base...head` (symmetric difference) and an implicit `HEAD` base keep
    // git's own handling.
    if base.is_empty() || head.starts_with('.') {
        return None;
    }
    let head = if head.is_empty() { "HEAD" } else { head };
    if resolve_commit(base, repo).is_some() {
        return None;
    }
    Some((base, resolve_commit(head, repo)?))
}

fn resolve_commit(rev: &str, repo: Option<&Path>) -> Option<String> {
    let sha = git_stdout(
        git(repo)
            .args(["rev-parse", "--verify", "--quiet", "--end-of-options"])
            .arg(format!("{rev}^{{commit}}")),
        "git rev-parse failed",
    )
    .ok()?;
    Some(sha.trim().to_string())
}

/// `head` minus every remote-tracking branch, except branches whose tip is
/// `head`: in CI that is the branch being pushed, which would hide every
/// commit.
fn unpushed_revs(head_sha: &str, repo: Option<&Path>) -> Result<Vec<String>, String> {
    let refs = git_stdout(
        git(repo).args([
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/remotes",
        ]),
        "git for-each-ref failed",
    )?;

    let mut revs = vec![head_sha.to_string(), "--not".to_string()];
    revs.extend(
        refs.lines()
            .filter_map(|line| line.split_once(' '))
            .filter(|(sha, _)| *sha != head_sha)
            .map(|(_, refname)| refname.to_string()),
    );
    Ok(revs)
}

fn git(repo: Option<&Path>) -> Command {
    let mut cmd = Command::new("git");
    if let Some(dir) = repo {
        cmd.arg("-C").arg(dir);
    }
    cmd
}

/// Runs `cmd` and returns its stdout, or `context` and git's stderr when it
/// fails.
fn git_stdout(cmd: &mut Command, context: &str) -> Result<String, String> {
    let output = cmd
        .output()
        .map_err(|err| format!("failed to execute git: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{context}: {}", stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use crate::git::{git, git_stdout, missing_base_head};

    #[test]
    fn symmetric_and_implicit_base_ranges_keep_git_handling() {
        assert_eq!(missing_base_head("a...b", None), None);
        assert_eq!(missing_base_head("..HEAD", None), None);
    }

    #[test]
    fn git_without_repo_uses_current_directory() {
        assert_eq!(git(None).get_args().count(), 0);
    }

    #[test]
    fn spawn_failure_is_reported() {
        let err = git_stdout(&mut Command::new("convcommit-missing-git"), "unused").unwrap_err();
        assert!(err.starts_with("failed to execute git:"), "{err}");
    }
}
