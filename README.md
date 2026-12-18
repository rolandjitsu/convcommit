# convcommit

[![CI](https://img.shields.io/github/actions/workflow/status/rusty-crab-labs/convcommit/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/rusty-crab-labs/convcommit/actions/workflows/ci.yml)
[![Coverage](https://img.shields.io/codecov/c/github/rusty-crab-labs/convcommit/main?style=flat-square)](https://codecov.io/gh/rusty-crab-labs/convcommit)
[![crates.io](https://img.shields.io/crates/v/convcommit?style=flat-square)](https://crates.io/crates/convcommit)
[![docs.rs](https://img.shields.io/docsrs/convcommit-core?style=flat-square&label=docs.rs)](https://docs.rs/convcommit-core)
[![License](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](./LICENSE)

A self-contained, single-binary Rust CLI (~1 MB, ~500 KB gzipped), library, git hook,
and GitHub Action for verifying
[Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/) and
**present-tense imperative** commit subjects. No Python, Node, or external NLP model
downloads required (only `git` on `PATH` for `--range`): ~10 ms CLI invocation and
sub-microsecond per-commit validation in `convcommit-core`.

```text
FAIL 3a9f1c2: fix: added missing field
  [imperative-mood] 'added' is inflected (use base form 'add')

Hint: start descriptions with a present-tense imperative verb
(for example: "add parser", not "added" or "adds").
```

## Features

- **Conventional Commits 1.0.0 validation**: type, optional scope, `!` breaking
  indicator, description, body, and footers.
- **Imperative present-tense mood check**: pure-Rust embedded WordNet 3.0 verb
  lexicon (~8,700 base verbs), 1,000+ irregular verb inflections, curated
  software verbs (`refactor`, `rebase`, `cherry-pick`, `deduplicate`, etc.), and
  English morphological lemmatization to suggest the base verb (`added -> add`,
  `wrote -> write`, `applies -> apply`, `pinned -> pin`).
- **Pluggable imperative engine**: `convcommit-core` exposes an
  `ImperativeChecker` trait so alternative backends (such as an ONNX POS tagger)
  can be plugged in as optional features without changing the validator API.
- **Formatting & hygiene rules**: configurable `allowed_types`, `allowed_scopes`,
  `subject_length`, `body_line_length` (auto-exempting URLs, code blocks, and
  git trailers), capitalization, trailing period, blank line before body, and
  skipping merge / revert / autosquash / WIP commits.
- **Trailer & `*-by` verification**: opt-in `verify_trailers`, `verify_signoff_author`,
  `required_trailers`, `disallowed_trailers`, `allowed_trailers`, and per-token
  `trailer_formats` (`name-email`, `provider-model`, `issue-ref`, `url`, `non-empty`),
  plus canonical token casing, duplicate detection, body-stranded trailer checks,
  and git author/committer matching in `--range` mode.
- **Multiple output formats**: `human`, `json`, and `github` (`::error::`
  annotations).

## Installation

Prebuilt binary via `cargo-binstall`:

```shell
cargo binstall convcommit
```

From crates.io:

```shell
cargo install convcommit
```

Or download an archive directly from GitHub Releases.

## CLI Usage

```shell
# Validate a commit message file (git commit-msg hook)
convcommit .git/COMMIT_EDITMSG
convcommit --file .git/COMMIT_EDITMSG

# Validate a git revision range or single commit
convcommit --range origin/main..HEAD
convcommit --range HEAD

# Validate a literal message (for example a PR title)
convcommit --message "feat(cli): add range check"

# Validate from stdin and emit structured JSON
echo "fix: wrote tests" | convcommit --stdin --format json

# Print the effective resolved configuration
convcommit --print-config
```

Exit codes: `0` = valid, `1` = validation failure, `2` = CLI / config / git error.

## Configuration

`convcommit` automatically searches upward from the working directory (stopping
at `.git`) for `convcommit.toml` or `.convcommit.toml`:

```toml
allowed_types = [
    "build", "chore", "ci", "docs", "feat",
    "fix", "perf", "refactor", "revert", "style", "test",
]
# allowed_scopes = ["core", "cli"]
subject_length = 50       # 0 disables
body_line_length = 72     # 0 disables
subject_capitalized = "disallow" # "disallow" | "require" | "ignore"
subject_no_period = true
require_body_blank_line = true
imperative = true
extra_verbs = []          # additional imperative verbs to allow
disallowed_verbs = []     # additional words to reject
ignore_merge_commits = true
ignore_revert_commits = true
ignore_fixup_commits = true
ignore_wip_commits = false
verify_trailers = false
verify_signoff_author = false
required_trailers = []    # e.g. ["Signed-off-by"]
disallowed_trailers = []  # e.g. ["Co-authored-by"]
# allowed_trailers = ["Signed-off-by", "Assisted-by"]
# [trailer_formats]
# Assisted-by = "provider-model"
```

## GitHub Action

### Validate all commits in a pull request

```yaml
name: Commit messages

on:
  pull_request:

jobs:
  commits:
    name: Commit messages
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0
      - uses: rusty-crab-labs/convcommit@v0
```

### Validate the PR title (squash-merge workflows)

Include `edited` under `on.pull_request.types` so title edits re-run the check:

```yaml
on:
  pull_request:
    types: [opened, synchronize, reopened, edited]

jobs:
  pr-title:
    name: PR title
    runs-on: ubuntu-latest
    steps:
      - uses: rusty-crab-labs/convcommit@v0
        with:
          mode: pr-title
```

Set `mode: both` to check both commits and the PR title. See [action.yml](./action.yml)
for all inputs (`range`, `config`, `args`, `version`).

`@v0` tracks the latest `0.x` release; pin an exact tag or a commit SHA for
immutable runs.

## Local git hooks (`prek` / `pre-commit`)

Add to `.pre-commit-config.yaml`:

```yaml
repos:
  - repo: https://github.com/rusty-crab-labs/convcommit
    rev: v0.1.3
    hooks:
      - id: convcommit
        stages: [commit-msg]
```

Then run `prek install --hook-type commit-msg` (or `pre-commit install --hook-type commit-msg`).

## Using `convcommit-core` as a Rust library

```rust
use convcommit_core::{Config, ValidationOutcome, Validator};

let validator = Validator::new(Config::default());
assert_eq!(
    validator.validate("feat(core): add lexicon checker"),
    ValidationOutcome::Valid,
);
```

To plug in a custom imperative mood backend, implement `convcommit_core::ImperativeChecker`
and construct `Validator::with_imperative_checker(config, Arc::new(my_checker))`.

## Comparison

| Capability | `convcommit` | [`committed`](https://github.com/crate-ci/committed) | [`cocogitto`](https://github.com/cocogitto/cocogitto) (`cog`) | [`commitlint`](https://commitlint.js.org/) / [`gitlint`](https://jorisroovers.com/gitlint/) |
| :--- | :--- | :--- | :--- | :--- |
| **Runtime & dependencies** | ~1 MB pure-Rust binary (no Node/Python or `libgit2`; uses `git` on `PATH` only for `--range`) | Rust binary linked against `libgit2` (C) | Rust binary linked against `libgit2` (C) | Node.js or Python runtime + package tree |
| **Conventional Commits 1.0.0** | Built-in | Built-in (`style = "conventional"`) | Built-in | Built-in (via preset) |
| **Imperative verb check** | **Built-in**: WordNet + irregulars + software verbs | **Built-in**: static `imperative` wordlist | No | No (third-party plugins only) |
| **Base-verb fix suggestions** | **Yes** (`wrote -> write`, `added -> add`, `pinned -> pin`) | No (pass/fail only) | No | No |
| **Pluggable NLP / POS backend** | **Yes** (`ImperativeChecker` trait in `convcommit-core`) | No | No | Custom JS/Python rule plugins |
| **Trailer & AI-disclosure rules** | **Built-in** (`*-by`, `Assisted-by`, author match) | No | Basic footer parsing | Custom plugins |
| **Changelog & version bumping** | No (pairs with `knope`, `release-plz`, etc.) | No | **Yes** (changelogs, semver tags, hooks) | Paired with `semantic-release` |
| **GitHub Action & `--format github`** | **First-party** (`commits`, `pr-title`, `both`, JSON) | Third-party / CLI | First-party Action | Third-party Actions |

### When to use which

- **Use `convcommit`** when you want a ~1 MB binary (or embeddable `convcommit-core` crate) without a Node/Python runtime (requiring `git` only for `--range`) that enforces Conventional Commits, **present-tense imperative verbs with concrete base-verb suggestions**, trailer/`Assisted-by` hygiene, and PR-title + commit validation across local hooks, coding-agent loops, and CI.
- **Use `committed`** when you want non-Conventional commit styles (such as traditional unprefixed capitalized subjects) alongside `libgit2`-based history checks.
- **Use `cocogitto` (`cog`)** when you want one tool to manage semver bumping, changelog generation, and release tagging, and do not need imperative-verb enforcement.
- **Use `commitlint` or `gitlint`** when your repository already standardizes on a Node.js or Python toolchain and relies on custom JS/Python lint plugins.

## Benchmarks

Run the zero-dependency in-process (`convcommit-core`) and end-to-end CLI invocation
benchmarks:

```shell
cargo bench --workspace --locked
```

## License

MIT. Embedded English verb tables derive from WordNet 3.0 via `spacy-lookups-data`;
see [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md).
