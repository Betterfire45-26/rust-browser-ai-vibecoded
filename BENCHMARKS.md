# Rust Browser benchmark notes

## Current baseline

The `baseline/ascii_byte_scan` Criterion benchmark in `benches/baseline.rs` is a smoke-test benchmark only. It is not representative of browser or JavaScript-engine performance.

## Rules

- Run with `cargo bench --all-targets --all-features` on a consistent runner.
- Keep benchmark fixtures and workloads stable when comparing commits.
- Pair every performance benchmark with correctness tests.
- The current CI runs benchmarks and retains Criterion output in the job logs. It does not claim to detect regressions automatically because there is no trustworthy stored baseline/threshold yet.
- Record significant measured results here, including commit, toolchain, hardware/runner, command, input fixture, and result.
- Optimize the slowest measured module first, unless `LAST_ERROR.log` describes a correctness failure that must be fixed first.
