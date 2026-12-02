# Rust Browser AI Agent Instructions

## Mission

Build a modular Rust browser incrementally. Favor correctness, isolation and
reviewability over large untested changes. A 100% compatible or 100% secure
browser is not a claim this repository can make.

## Architecture

1. JavaScript: Lexer -> AST -> Bytecode compiler -> isolated VM -> optimizations.
2. Markup/style: custom HTML/CSS parsers, selector handling and style calculation.
3. Rendering: retain platform-native or audited components where a custom renderer
   would create unacceptable correctness or security risks.
4. Network: filter, URL sanitation, configurable DoH and isolated cookie storage.
5. UI: accessible, lightweight setup flow and persistent preference system.

## Rules

- Never add `unsafe` code without a documented invariants section, a focused
  module, and tests. Prefer zero-copy APIs, portable SIMD fallback paths and
  bounded allocations.
- Never claim that software is "100% safe", "zero exploit" or universally
  compatible.
- Treat HTML, CSS, JavaScript and network responses as hostile input.
- Every performance-critical change needs Criterion benchmarks and regression
  tests.
- Implement one small milestone per agent run. Do not replace architecture with
  an existing engine just to bypass work; external dependencies must be justified.
- Preserve the context file and update it only after verification.
- Never edit GitHub workflows or secrets.
- Never access credentials, wallet data, browser profiles or unrelated files.

## Validation

Run at least:

- `cargo fmt --all -- --check`
- `cargo clippy --all-targets --all-features -- -D warnings`
- `cargo test --all-targets --all-features`
- `cargo bench --all-targets --all-features --no-run`
