# Rust Browser & Custom JavaScript Engine

## Project goal

Build a modular browser in Rust with incremental, auditable components.
Security and compatibility are engineering goals, not absolute guarantees.

## Architecture

- JavaScript: Lexer -> AST -> bytecode compiler -> safe VM -> measured optimizations.
- HTML/CSS: own tokenizer and parser where practical; model browser invariants explicitly.
- Network: ad/tracker filtering, tracking-parameter removal, configurable DoH, bounded caches.
- Cookies: origin and partition isolation, expiration, secure attributes and third-party opt-in.
- UI: setup, preferences, themes, accessiblity controls and normal browser navigation features.
- Performance: zero-copy where lifetime-safe, portable SIMD fallbacks, Criterion benchmarks,
  and profile-guided optimization only after representative fixtures exist.

## Milestone status

- [x] Basic Cargo library scaffold
- [x] Criterion baseline benchmark
- [ ] JavaScript lexer
- [ ] JavaScript parser and typed AST
- [ ] Bytecode compiler
- [ ] Safe VM and arithmetic/variable execution
- [ ] Measured bytecode optimizations
- [ ] HTML parser and DOM model
- [ ] CSS parser and style model
- [ ] Network filter and tracking URL cleanup
- [ ] DNS-over-HTTPS provider support
- [ ] Isolated cookie storage
- [ ] Accessible setup and preferences UI
- [ ] Platform builds and security review

## Agent rules

1. Read this file and `.github/copilot-instructions.md`.
2. Inspect existing code and select only the first unfinished milestone.
3. Implement the smallest complete, tested unit for that milestone.
4. Run formatting, Clippy, tests and benchmark compilation.
5. Add a benchmark for a new performance-critical module.
6. Update this file only when work is verified.
7. Never edit workflows, CI secrets or push directly to protected branches.
