# AGENTS.md

Guidance for AI coding agents in this repo. Human contributors: see [CONTRIBUTING.md](./CONTRIBUTING.md).

## Workflow

- Clarify the design before implementing non-trivial changes.
- One unit of change per commit. Never mix unrelated changes. Present changes for review before
  committing.
- Every change ships with tests. Run local CI before calling it done, and do not claim it passes
  without running it.
- Verify against the code and the tools: read before you answer, run before you assert.

Local CI:

```shell
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
cargo llvm-cov --workspace --all-features --locked --summary-only --fail-under-lines 90
```

## Writing: code, comments, docs, commits

- Keep it minimal: the least that is correct and complete, no essays. Explain the non-obvious;
  do not narrate the obvious.
- ASCII only. No em-dash and no `--`; write `-`. Use `->` not the arrow glyph, `!=` not the
  not-equal glyph, straight quotes for curly ones, and the same for every other non-ASCII glyph.
- Comments justify *why*, not *what*. Delete any comment that restates the code.
- Do not use the word "seam"; say boundary, interface, or extension point. Do not use "bespoke";
  say "custom". Use "etc.", not "...", when a list trails off.

## Commits

- Conventional Commits (see [CONTRIBUTING.md](./CONTRIBUTING.md)) enforced by `convcommit` itself
  via [convcommit.toml](./convcommit.toml).
- The description must start with a present-tense imperative verb (`add`, `fix`, `update`,
  `parse`, `verify`, etc.): `feat: add scope allowlist`, not `added`, `adds`, or a noun phrase.
- Keep the body minimal, or omit it. Add a body only for what the code cannot show (why, a
  trade-off, or a non-obvious consequence).
- Subject <= 50 characters; wrap body lines at ~72 columns.
- When resolving an issue, include `Closes #<number>` in the footer (or `Refs #<number>` when
  partially addressing).
- Disclose AI with an `Assisted-by: <provider>:<model>` trailer (for example
  `Assisted-by: Gemini:gemini-4-neon`). Never `Co-Authored-By`, and never add a human's
  `Signed-off-by`.

## Tests

- Unit tests inline (`#[cfg(test)] mod tests`); end-to-end CLI tests in `crates/convcommit/tests/`.
- Put helpers *after* the tests that use them.
- Line coverage must stay >= 90%. Measure with
  `cargo llvm-cov --workspace --all-features --locked --summary-only`.
- Keep test fixtures generic and self-contained; do not reference external projects.

## Architecture & code conventions

- `convcommit-core` is the brain: parsing, configuration, rules, embedded WordNet lexicon, and the
  pluggable `ImperativeChecker` trait (`Arc<dyn ImperativeChecker>`) live there. Keep validation
  logic out of the CLI crate.
- Keep hot paths allocation-free where practical (raw-byte binary search in `lexicon.rs`, `Cow`
  fast paths in `conventional.rs` and `imperative.rs`).
- Document every public item in `convcommit-core` with rustdoc; `#![warn(missing_docs)]` is on.
- Use 2018+ module file paths (`foo.rs` and `foo/*.rs`), never legacy `mod.rs`.
  `clippy::mod_module_files` is enabled at workspace level.
- Do not use `super::` in production code; use absolute `crate::` paths instead.
- Keep dependencies minimal and pure-Rust where practical. Centralize all dependencies in root
  `[workspace.dependencies]`; members use `foo.workspace = true`.

## CI workflows

- GitHub Actions live in `.github/workflows`. Write workflow `name:`, job names, and named steps
  in Sentence case.
- Keep workflows minimal and scoped to one purpose; prefer the built-in `GITHUB_TOKEN` and OIDC
  trusted publishing over long-lived secrets.
- Release automation runs via `knope` (`knope.toml`) on pushes to `main`. Keep `versioned_files`
  in `knope.toml` in sync if new workspace crates are added.
