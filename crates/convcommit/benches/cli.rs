//! End-to-end CLI process invocation benchmarks for `convcommit`.
//!
//! Run with: `cargo bench -p convcommit`

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

const WARMUP: usize = 5;
const RUNS: usize = 40;

fn main() {
    let bin = resolve_release_binary();
    let repo_root = workspace_root();

    println!(
        "convcommit CLI end-to-end benchmarks ({RUNS} runs, binary: {}):",
        bin.display()
    );

    bench_cli(
        "--no-config -m (valid)",
        &bin,
        &repo_root,
        &["--no-config", "-m", "feat(cli): add range check"],
        0,
    );
    bench_cli(
        "-m with convcommit.toml (valid)",
        &bin,
        &repo_root,
        &["-m", "feat(cli): add range check"],
        0,
    );
    bench_cli(
        "--no-config -m (invalid)",
        &bin,
        &repo_root,
        &["--no-config", "-m", "fix: added broken check"],
        1,
    );
    bench_cli("--range HEAD", &bin, &repo_root, &["--range", "HEAD"], 0);
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn resolve_release_binary() -> PathBuf {
    if let Some(custom) = std::env::var_os("CONVCOMMIT_BENCH_BIN") {
        return PathBuf::from(custom);
    }

    let root = workspace_root();
    let status = Command::new("cargo")
        .current_dir(&root)
        .args(["build", "--release", "--bin", "convcommit", "--locked"])
        .status()
        .expect("run cargo build --release");
    assert!(status.success(), "cargo build --release failed");

    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    let bin = target_dir
        .join("release")
        .join(format!("convcommit{}", std::env::consts::EXE_SUFFIX));
    assert!(
        bin.is_file(),
        "release binary not found at {}",
        bin.display()
    );
    bin
}

fn bench_cli(name: &str, bin: &Path, cwd: &Path, args: &[&str], expected_code: i32) {
    for _ in 0..WARMUP {
        run_once(bin, cwd, args, expected_code);
    }

    let mut samples_ms = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let start = Instant::now();
        run_once(bin, cwd, args, expected_code);
        samples_ms.push(start.elapsed().as_secs_f64() * 1000.0);
    }

    samples_ms.sort_by(f64::total_cmp);
    let min = samples_ms[0];
    let median = samples_ms[samples_ms.len() / 2];
    let p95 = samples_ms[(samples_ms.len() * 95 / 100).min(samples_ms.len() - 1)];
    println!("  {name:<34} min {min:5.2} ms | median {median:5.2} ms | p95 {p95:5.2} ms");
}

fn run_once(bin: &Path, cwd: &Path, args: &[&str], expected_code: i32) {
    let status = Command::new(bin)
        .current_dir(cwd)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("spawn convcommit");
    assert_eq!(
        status.code(),
        Some(expected_code),
        "unexpected exit code for {args:?}"
    );
}
