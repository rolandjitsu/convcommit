//! In-process latency benchmarks for `convcommit-core`.
//!
//! Run with: `cargo bench -p convcommit-core`

use std::hint::black_box;
use std::time::Instant;

use convcommit_core::{Config, Validator, lexicon};

const ROUNDS: usize = 15;
const LOOKUP_ITERS: u64 = 200_000;
const VALIDATE_ITERS: u64 = 100_000;

fn main() {
    let validator = Validator::new(Config::default());

    let words = ["add", "bound", "clarify", "verify"];
    let valid_msgs = [
        "feat(core): add parser",
        "fix: bound worker fan-out",
        "docs(readme): clarify usage",
        "refactor: deduplicate git event parsing",
    ];
    let invalid_msgs = [
        "fix: added missing field",
        "feat: wrote tests",
        "fix: found a memory leak",
        "feat: token metrics",
    ];

    println!("convcommit-core in-process benchmarks ({ROUNDS} rounds):");

    bench_ns("lexicon::is_wordnet_verb", LOOKUP_ITERS, |i| {
        black_box(lexicon::is_wordnet_verb(black_box(words[(i as usize) & 3])));
    });

    bench_ns("Validator::validate (valid)", VALIDATE_ITERS, |i| {
        black_box(validator.validate(black_box(valid_msgs[(i as usize) & 3])));
    });

    bench_ns("Validator::validate (invalid)", VALIDATE_ITERS, |i| {
        black_box(validator.validate(black_box(invalid_msgs[(i as usize) & 3])));
    });
}

fn bench_ns(name: &str, iters: u64, mut f: impl FnMut(u64)) {
    // Warmup
    for i in 0..(iters / 10).max(1) {
        f(i);
    }

    let mut samples = Vec::with_capacity(ROUNDS);
    for _ in 0..ROUNDS {
        let start = Instant::now();
        for i in 0..iters {
            f(i);
        }
        let elapsed_ns = start.elapsed().as_nanos() as f64 / iters as f64;
        samples.push(elapsed_ns);
    }

    samples.sort_by(f64::total_cmp);
    let min = samples[0];
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!("  {name:<34} min {min:6.1} ns | median {median:6.1} ns | p95 {p95:6.1} ns");
}
