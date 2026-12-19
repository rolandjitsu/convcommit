//! End-to-end CLI integration tests for `convcommit`.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_convcommit"))
}

#[test]
fn validates_message_flag_valid_and_invalid() {
    let ok = bin()
        .args(["--no-config", "--message", "feat(cli): add range check"])
        .output()
        .expect("run convcommit");
    assert!(
        ok.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&ok.stderr)
    );

    let bad = bin()
        .args(["--no-config", "--message", "fix: added broken check"])
        .output()
        .expect("run convcommit");
    assert_eq!(bad.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(stderr.contains("use base form 'add'"), "stderr: {stderr}");
}

#[test]
fn validates_positional_commit_file_with_comments() {
    let dir = TempDir::new().expect("tempdir");
    let msg_path = dir.path().join("COMMIT_EDITMSG");
    fs::write(
        &msg_path,
        "docs(readme): clarify usage\n\n# Comment line\n# ------------------------ >8 ------------------------\ndiff --git a/x b/x\n",
    )
    .expect("write msg");

    let out = bin()
        .arg("--no-config")
        .arg(&msg_path)
        .output()
        .expect("run convcommit");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn validates_stdin_and_json_format() {
    let mut child = bin()
        .args(["--no-config", "--stdin", "--format", "json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn convcommit");

    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(b"feat: token metrics\n")
        .expect("write stdin");

    let output = child.wait_with_output().expect("wait");
    assert_eq!(output.status.code(), Some(1));

    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("valid JSON output");
    assert_eq!(parsed["ok"], false);
    assert_eq!(parsed["failed"], 1);
    assert_eq!(
        parsed["results"][0]["violations"][0]["rule"],
        "imperative-mood"
    );
}

#[test]
fn emits_github_annotations() {
    let out = bin()
        .args([
            "--no-config",
            "--format",
            "github",
            "--message",
            "fix: wrote broken parser",
        ])
        .output()
        .expect("run convcommit");
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("::error title=convcommit (imperative-mood)::"),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("use base form 'write'"), "stdout: {stdout}");
}

#[test]
fn validates_git_commit_range_and_discovers_repo_config() {
    let dir = TempDir::new().expect("tempdir");
    let repo = dir.path();

    run_git(repo, &["init", "-b", "main"]);
    run_git(repo, &["config", "user.name", "Test User"]);
    run_git(repo, &["config", "user.email", "test@example.com"]);

    fs::write(
        repo.join("convcommit.toml"),
        "extra_verbs = [\"frobnicate\"]\nsubject_length = 60\n",
    )
    .expect("write config");
    run_git(repo, &["add", "convcommit.toml"]);
    run_git(repo, &["commit", "-m", "chore: add convcommit config"]);
    let base_sha = git_stdout(repo, &["rev-parse", "HEAD"]);

    fs::write(repo.join("a.txt"), "one\n").expect("write a");
    run_git(repo, &["add", "a.txt"]);
    run_git(repo, &["commit", "-m", "feat: frobnicate first widget"]);

    let ok = bin()
        .args([
            "--repo",
            repo.to_str().unwrap(),
            "--range",
            &format!("{base_sha}..HEAD"),
        ])
        .output()
        .expect("run convcommit");
    assert!(
        ok.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&ok.stdout),
        String::from_utf8_lossy(&ok.stderr)
    );

    fs::write(repo.join("b.txt"), "two\n").expect("write b");
    run_git(repo, &["add", "b.txt"]);
    run_git(repo, &["commit", "-m", "fix: added non-imperative commit"]);

    let bad = bin()
        .args([
            "--repo",
            repo.to_str().unwrap(),
            "--range",
            &format!("{base_sha}..HEAD"),
        ])
        .output()
        .expect("run convcommit");
    assert_eq!(bad.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(
        stderr.contains("1 of 2 commit(s) invalid"),
        "stderr: {stderr}"
    );
}

#[test]
fn print_config_outputs_valid_toml() {
    let out = bin()
        .args(["--no-config", "--print-config"])
        .output()
        .expect("run convcommit");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("subject_length = 50"));
    assert!(text.contains("imperative = true"));
}

#[test]
fn supports_cli_overrides_quiet_and_all_rule_slugs() {
    // Overrides allow non-imperative, custom types, disabled lengths, and WIP
    let ok = bin()
        .args([
            "--no-config",
            "--no-imperative",
            "--subject-length",
            "0",
            "--body-line-length",
            "0",
            "--allow-type",
            "custom",
            "--quiet",
            "--message",
            "custom: added a very long subject exceeding fifty characters without failing",
        ])
        .output()
        .expect("run convcommit");
    assert!(ok.status.success());
    assert!(ok.stdout.is_empty());

    // --allow-verb, --disallow-verb, --ignore-wip
    let wip_ok = bin()
        .args(["--no-config", "--ignore-wip", "--message", "WIP: draft"])
        .output()
        .expect("run convcommit");
    assert!(wip_ok.status.success());
    assert!(String::from_utf8_lossy(&wip_ok.stdout).contains("(1 skipped)"));

    let verb_override = bin()
        .args([
            "--no-config",
            "--allow-verb",
            "frobnicate",
            "--disallow-verb",
            "add",
            "--message",
            "feat: frobnicate cache",
        ])
        .output()
        .expect("run convcommit");
    assert!(verb_override.status.success());

    let verb_blocked = bin()
        .args([
            "--no-config",
            "--disallow-verb",
            "add",
            "--message",
            "feat: add cache",
        ])
        .output()
        .expect("run convcommit");
    assert_eq!(verb_blocked.status.code(), Some(1));

    // Trigger multiple rules (including line > 1) in both human and github formats
    let dir = TempDir::new().expect("tempdir");
    let cfg_path = dir.path().join("custom.toml");
    fs::write(&cfg_path, "allowed_scopes = [\"core\"]\n").expect("write config");

    let bad_msg = "yolo(bad): Added a very long subject that exceeds fifty characters.\nmissing blank line\n\nThis body line is intentionally written to exceed seventy-two characters in length.";
    for format in ["human", "github"] {
        let out = bin()
            .args([
                "--config",
                cfg_path.to_str().unwrap(),
                "--format",
                format,
                "--message",
                bad_msg,
            ])
            .output()
            .expect("run convcommit");
        assert_eq!(out.status.code(), Some(1));
    }

    // Syntax failure + github success output
    let syntax_bad = bin()
        .args([
            "--no-config",
            "--format",
            "github",
            "--message",
            "no colon here",
        ])
        .output()
        .expect("run convcommit");
    assert_eq!(syntax_bad.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&syntax_bad.stdout).contains("convcommit (conventional-syntax)")
    );

    let github_ok = bin()
        .args([
            "--no-config",
            "--format",
            "github",
            "--message",
            "feat: add check",
        ])
        .output()
        .expect("run convcommit");
    assert!(github_ok.status.success());
    assert!(String::from_utf8_lossy(&github_ok.stdout).contains("OK: 1 commit(s) verified"));
}

#[test]
fn handles_single_revision_and_error_exit_codes() {
    let dir = TempDir::new().expect("tempdir");
    let repo = dir.path();

    run_git(repo, &["init", "-b", "main"]);
    run_git(repo, &["config", "user.name", "Test User"]);
    run_git(repo, &["config", "user.email", "test@example.com"]);
    fs::write(repo.join("a.txt"), "hi\n").expect("write");
    run_git(repo, &["add", "a.txt"]);
    run_git(repo, &["commit", "-m", "feat: add initial file"]);

    // Single revision (no "..") checks only HEAD
    let ok = bin()
        .args([
            "--no-config",
            "--repo",
            repo.to_str().unwrap(),
            "--range",
            "HEAD",
        ])
        .output()
        .expect("run convcommit");
    assert!(ok.status.success());

    // Invalid git revision -> exit code 2
    let bad_rev = bin()
        .args([
            "--no-config",
            "--repo",
            repo.to_str().unwrap(),
            "--range",
            "nonexistent-ref-xyz",
        ])
        .output()
        .expect("run convcommit");
    assert_eq!(bad_rev.status.code(), Some(2));

    // Missing commit file -> exit code 2
    let bad_file = bin()
        .args(["--no-config", "--file", "/nonexistent/commit/msg"])
        .output()
        .expect("run convcommit");
    assert_eq!(bad_file.status.code(), Some(2));

    // Missing config file -> exit code 2
    let bad_cfg = bin()
        .args([
            "--config",
            "/nonexistent/convcommit.toml",
            "--message",
            "feat: add x",
        ])
        .output()
        .expect("run convcommit");
    assert_eq!(bad_cfg.status.code(), Some(2));
}

#[test]
fn validates_trailers_and_git_author_metadata_end_to_end() {
    // CLI flags cover required-trailer, disallowed-trailer, trailer-format, and trailer-hygiene
    let bad_msg =
        "feat: add parser\n\nCo-Authored-By: Bob <bob@example.com>\nassisted-by: missing-colon";
    let out = bin()
        .args([
            "--no-config",
            "--verify-trailers",
            "--require-trailer",
            "Signed-off-by",
            "--disallow-trailer",
            "Co-authored-by",
            "--format",
            "json",
            "--message",
            bad_msg,
        ])
        .output()
        .expect("run convcommit");
    assert_eq!(out.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).expect("parse json");
    let rules: Vec<&str> = report["results"][0]["violations"]
        .as_array()
        .expect("violations")
        .iter()
        .map(|v| v["rule"].as_str().expect("rule str"))
        .collect();
    assert!(rules.contains(&"required-trailer"), "rules: {rules:?}");
    assert!(rules.contains(&"disallowed-trailer"), "rules: {rules:?}");
    assert!(rules.contains(&"trailer-hygiene"), "rules: {rules:?}");
    assert!(rules.contains(&"trailer-format"), "rules: {rules:?}");

    // Human format exercises rule_slug rendering for all trailer rules
    let human_out = bin()
        .args([
            "--no-config",
            "--verify-trailers",
            "--require-trailer",
            "Signed-off-by",
            "--disallow-trailer",
            "Co-authored-by",
            "--message",
            bad_msg,
        ])
        .output()
        .expect("run convcommit");
    assert_eq!(human_out.status.code(), Some(1));
    let human_err = String::from_utf8_lossy(&human_out.stderr);
    for slug in [
        "[required-trailer]",
        "[disallowed-trailer",
        "[trailer-hygiene",
        "[trailer-format",
    ] {
        assert!(human_err.contains(slug), "missing {slug} in: {human_err}");
    }

    // End-to-end --range check with git author/committer metadata
    let dir = TempDir::new().expect("tempdir");
    let repo = dir.path();

    run_git(repo, &["init", "-b", "main"]);
    run_git(repo, &["config", "user.name", "Test User"]);
    run_git(repo, &["config", "user.email", "test@example.com"]);

    fs::write(repo.join("a.txt"), "1\n").expect("write a");
    run_git(repo, &["add", "a.txt"]);
    run_git(
        repo,
        &[
            "commit",
            "-m",
            "feat: add widget\n\nSigned-off-by: Test User <test@example.com>",
        ],
    );

    let signoff_ok = bin()
        .args([
            "--no-config",
            "--verify-trailers",
            "--verify-signoff-author",
            "--repo",
            repo.to_str().unwrap(),
            "--range",
            "HEAD",
        ])
        .output()
        .expect("run convcommit");
    assert!(
        signoff_ok.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&signoff_ok.stderr)
    );

    fs::write(repo.join("b.txt"), "2\n").expect("write b");
    run_git(repo, &["add", "b.txt"]);
    run_git(
        repo,
        &[
            "commit",
            "-m",
            "fix: handle edge case\n\nSigned-off-by: Wrong User <wrong@example.com>\nCo-authored-by: Test User <test@example.com>",
        ],
    );

    let signoff_bad = bin()
        .args([
            "--no-config",
            "--verify-trailers",
            "--verify-signoff-author",
            "--repo",
            repo.to_str().unwrap(),
            "--range",
            "HEAD",
        ])
        .output()
        .expect("run convcommit");
    assert_eq!(signoff_bad.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&signoff_bad.stderr);
    assert!(stderr.contains("[trailer-author"), "stderr: {stderr}");
}

#[test]
fn range_with_missing_base_checks_all_commits_without_remotes() {
    // First push: the pre-push hook range starts at `origin/main`, which does
    // not exist yet.
    let dir = TempDir::new().expect("tempdir");
    let repo = dir.path();
    init_repo(repo);
    commit(repo, "a.txt", "feat: add widget");
    commit(repo, "b.txt", "fix: added non-imperative commit");

    let out = check_range(repo, "origin/main..HEAD");
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("warning: range base 'origin/main' is not a commit"),
        "stderr: {stderr}"
    );
    assert!(
        stderr.contains("1 of 2 commit(s) invalid"),
        "stderr: {stderr}"
    );
}

#[test]
fn range_with_force_pushed_base_checks_commits_not_on_other_branches() {
    // CI push event after a force-push: `before` is gone, `origin/main` holds
    // older history, and `origin/feature` is the pushed branch (tip == HEAD).
    let dir = TempDir::new().expect("tempdir");
    let repo = dir.path();
    init_repo(repo);
    commit(repo, "a.txt", "fix: added legacy commit");
    run_git(repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    run_git(repo, &["switch", "-c", "feature"]);
    commit(repo, "b.txt", "feat: add widget");
    run_git(repo, &["update-ref", "refs/remotes/origin/feature", "HEAD"]);

    let missing = "0123456789abcdef0123456789abcdef01234567";
    let ok = check_range(repo, &format!("{missing}..HEAD"));
    assert!(
        ok.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&ok.stderr)
    );

    commit(repo, "c.txt", "fix: added another commit");
    run_git(repo, &["update-ref", "refs/remotes/origin/feature", "HEAD"]);
    let bad = check_range(repo, &format!("{missing}..HEAD"));
    assert_eq!(bad.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(
        stderr.contains("1 of 2 commit(s) invalid"),
        "stderr: {stderr}"
    );
}

#[test]
fn range_with_missing_base_and_head_reports_git_error() {
    let dir = TempDir::new().expect("tempdir");
    let repo = dir.path();
    init_repo(repo);
    commit(repo, "a.txt", "feat: add widget");

    let out = check_range(repo, "origin/main..missing");
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("git log failed for range 'origin/main..missing'"),
        "stderr: {stderr}"
    );
    assert!(!stderr.contains("warning:"), "stderr: {stderr}");
}

fn init_repo(repo: &Path) {
    run_git(repo, &["init", "-b", "main"]);
    run_git(repo, &["config", "user.name", "Test User"]);
    run_git(repo, &["config", "user.email", "test@example.com"]);
}

fn commit(repo: &Path, file: &str, message: &str) {
    fs::write(repo.join(file), message).expect("write file");
    run_git(repo, &["add", file]);
    run_git(repo, &["commit", "-m", message]);
}

fn check_range(repo: &Path, range: &str) -> Output {
    bin()
        .args([
            "--no-config",
            "--repo",
            repo.to_str().unwrap(),
            "--range",
            range,
        ])
        .output()
        .expect("run convcommit")
}

fn run_git(repo: &Path, args: &[&str]) -> Output {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn git_stdout(repo: &Path, args: &[&str]) -> String {
    let out = run_git(repo, args);
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}
