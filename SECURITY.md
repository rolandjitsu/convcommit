# Security Policy

## Reporting a vulnerability

Please report security vulnerabilities **privately** through GitHub's
[private vulnerability reporting](https://github.com/rusty-crab-labs/convcommit/security/advisories/new)
(the repository's **Security -> Report a vulnerability** tab). We aim to acknowledge a report
within a few days and will keep you updated as we work on a fix. Please do not open a public
issue for a security problem.

## Supported versions

`convcommit` is pre-1.0 and under active development. Security fixes land on the latest release;
pin a version and upgrade to pick them up.

## Scope

Report privately as above:

- any command or script injection in `action.yml` via untrusted pull request titles, commit
  messages, branch names, or workflow inputs;
- any bypass of SHA256 checksum verification when `action.yml` downloads release binaries;
- a panic, crash, or resource-exhaustion issue when parsing untrusted commit messages or
  `convcommit.toml` files.
