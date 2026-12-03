# Browser benchmark policy

## Current status

`benches/baseline.rs` is a Criterion smoke test for byte scanning. It is not representative of a browser, JavaScript engine, rendering pipeline, or network stack. Do not use it to claim browser speed.

## CI benchmark procedure

The benchmark job runs the base revision and candidate on the same hosted runner, saves a Criterion baseline, then compares the candidate. It also runs all benchmark targets and uploads output. GitHub-hosted runners are noisy and not fixed hardware; treat small deltas as inconclusive. Significant Criterion regressions fail validation, but absence of a detected regression is not proof of no slowdown.

## Add meaningful benchmarks as features land

- Lexer/tokenizer: representative scripts, multiple input sizes, correctness checked outside the timed loop.
- HTML/CSS parsing and selector matching: stable fixtures with small, medium, and large documents.
- JavaScript execution: fixed representative workloads, warm-up and cold-start reported separately.
- Navigation/rendering: repeatable pages, same cache state, timing milestones, and resource totals.
- Memory: document method and report peak/resident memory separately from elapsed time.

## Rules

- Preserve input fixtures and benchmark names between candidate and baseline.
- Never benchmark a different workload and call it a regression/improvement.
- Record Rust version, commit, runner/OS, command, fixture, sample size, estimate, confidence interval, and Criterion report artifact.
- Avoid fragile thresholds on shared hosted runners. Use dedicated, stable hardware before making hard performance gates.
- Pair each optimization with correctness tests and a benchmark showing the relevant workload.
- Compare browser competitors only at pinned versions, on the same machine, with equivalent settings, profiles, caches, network, and display conditions.
- Optimize the measured bottleneck; do not add unsafe/SIMD/JIT complexity without evidence and a safe fallback.
