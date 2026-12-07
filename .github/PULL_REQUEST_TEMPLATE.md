**What kind of change does this PR introduce?**
- [ ] fix
- [ ] feat
- [ ] refactor
- [ ] perf
- [ ] docs
- [ ] test
- [ ] build / ci
- [ ] chore

**Summary**
Explain the motivation. What problem does this solve? Link any related issue.

**Tests**
- [ ] Added / updated tests (unit and/or CLI integration tests)
- [ ] Not relevant, because:

**Checklist**
- [ ] Local CI is green: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`, `cargo test --workspace --all-features --locked`, `cargo llvm-cov --workspace --all-features --locked --summary-only --fail-under-lines 90`
- [ ] Commits follow Conventional Commits and imperative voice; AI-assisted commits carry an `Assisted-by:` trailer (see CONTRIBUTING.md / AGENTS.md)
- [ ] Preserves invariants: no new dependency without reason, hot paths stay allocation-free where practical, and untrusted commit/config input parses without panicking
- [ ] rustdoc / README updated if the public API, CLI, or action behavior changed

**Breaking change?**
If yes, describe the impact and migration path (public API, CLI flags, config schema, or GitHub Action inputs).
