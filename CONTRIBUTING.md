# Contributing

Thanks for contributing to `convcommit`. These guidelines keep history clean and review fast.

## Ground rules

1. Commits follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/) and
   [convcommit.toml](./convcommit.toml).
2. Keep commits small and self-contained so each can be reviewed on its own. Split large changes
   into incremental commits/PRs; never mix unrelated changes in one commit.
3. Every change ships with tests. Line coverage must stay >= 90%.
4. CI must be green before review: formatting, clippy, tests, coverage, and typos.
5. Address review feedback by amending the relevant commit and rebasing, not with follow-up
   `fix: typo` commits. Keep history linear.

## Commit messages

Use a Conventional Commits subject in the present tense, imperative voice (`feat: add scope
allowlist`, not `added` or `adds`), <= 50 characters. Add an optional body wrapped at ~72 columns
to explain *why* when it is not obvious, ASCII only (no em-dash, no `--`).

AI-assisted commits disclose the assistant with an `Assisted-by:` trailer, following the kernel
[coding-assistants guidance](https://docs.kernel.org/process/coding-assistants.html). Do not use
`Co-Authored-By`.

```text
feat(core): support custom scope allowlists

Projects with fixed module names want to reject typos in commit scopes early
in local hooks and CI.

Assisted-by: Gemini:gemini-4-neon
```

Agents have extra rules in [AGENTS.md](./AGENTS.md).

## Development

Requires Rust 1.85+.

```shell
cargo build
cargo test --workspace --all-features --locked
cargo fmt --all
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo llvm-cov --workspace --all-features --locked --summary-only --fail-under-lines 90
```

Install [prek](https://github.com/j178/prek) and enable the git hooks once. They run `typos` and
`rustfmt` on commit, `convcommit` on the commit message, and `clippy` on push:

```shell
brew install prek   # or: cargo install --locked prek
prek install
```

## Rust style

Follow the [Rust Style Guide](https://doc.rust-lang.org/nightly/style-guide/); `rustfmt` and
`clippy` are enforced in CI. Prefer idiomatic, minimal, pure-Rust code. Keep comments concise and
reserved for the non-obvious; do not narrate the code. Document every public item in
`convcommit-core` with rustdoc.
