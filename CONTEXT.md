# Rust Browser — project direction and autonomous work plan

## North-star goal

Build a Rust-based browser application that pursues excellent compatibility, speed, security, accessibility, and user-facing features. Treat these as measurable engineering goals, not claims of perfection. The browser must not claim universal site support, zero defects, or superiority to Thorium without reproducible evidence.

## Architecture strategy

- Prefer integrating and contributing to mature, auditable open-source Rust/browser components over reimplementing every subsystem. Evaluate Servo and related projects for rendering, DOM, CSS, JavaScript integration, platform support, project health, license compatibility, and build feasibility before choosing.
- Reuse does not mean blindly downloading or executing arbitrary repositories. Pin dependencies, review licenses and provenance, audit advisories, inspect build scripts, and run untrusted tests/builds without API keys or write tokens.
- Keep the browser shell, navigation, profiles, settings, UI, and product-specific features modular around the chosen engine.
- Use existing engines such as Boa only when their compatibility and performance fit; be explicit that they are existing components. Cranelift is not a drop-in JIT for Boa; investigate integration separately and benchmark it before adoption.
- Minimize unsafe code in project-owned modules. Document any necessary unsafe block and its safety invariants. Audit unsafe dependencies as a separate task.

## Agent rules for every scheduled/manual run

1. Read `LAST_ERROR.log` first if present; find its unresolved root cause before taking another feature task.
2. Read `BENCHMARKS.md`, the architecture docs, tests, and current issue/backlog.
3. Implement one small, independent, verifiable milestone per run. Do not attempt the whole browser in one change.
4. Add tests for behavior, security boundaries, failure cases, and relevant compatibility. Add a representative benchmark only for performance-sensitive code.
5. Never edit workflow/security policy, remove or weaken tests, fabricate benchmark results, or claim functionality not implemented.
6. Keep dependencies minimal and pinned by `Cargo.lock`; justify each new dependency and check license, maintenance, provenance, and known advisories.
7. The workflow validates the candidate in parallel without secrets. Only passing changes are committed directly to `main`. If a check fails, do not publish the candidate; logs/artifacts explain the failure.
8. Do not expose `GEMINI_API_KEY` or a write token to compilation, tests, benchmarks, dependency build scripts, or generated code.

## Staged product roadmap

### Phase 0 — foundation
- [ ] Decide whether to build on Servo or another maintained rendering engine; document trade-offs and licenses.
- [ ] Define supported first platform, Rust toolchain, build instructions, and MVP acceptance tests.
- [ ] Add CI for formatting, Clippy, tests, benchmark reporting, and dependency audit.
- [ ] Establish reproducible build metadata and dependency policy.

### Phase 1 — usable browser shell
- [ ] Window, tabs, address/search bar, navigation, back/forward/reload, progress, stop, and error pages.
- [ ] History, bookmarks, downloads, find-in-page, zoom, print, and keyboard shortcuts.
- [ ] Profiles, persistent/private sessions, clear-data controls, and user settings.
- [ ] Accessible UI, localization foundations, and robust platform packaging/updating.

### Phase 2 — web platform and compatibility
- [ ] Integrate selected DOM/HTML, CSS/layout/paint, JavaScript, image, font, media, and web API components.
- [ ] Add Web Platform Tests coverage and a curated real-site compatibility suite.
- [ ] Track pass rates by test category and platform; fix regressions before adding broad claims.
- [ ] Test forms, storage, workers, canvas, WebAssembly, WebGL/WebGPU, media, service workers, and international text according to supported engine capabilities.

### Phase 3 — networking and privacy
- [ ] HTTP/1.1, HTTP/2, HTTP/3 where supported; TLS certificate validation and clear error handling.
- [ ] Proxy configuration, optional verified DoH, DNS caching, safe redirects, and resource limits.
- [ ] Content blocking with maintainable lists, transparent exceptions, and false-positive tests.
- [ ] Tracking-parameter cleanup using an explicit list; preserve URL semantics.
- [ ] Cookie/storage isolation by origin and private profile; clear site data and permission controls.
- [ ] Permissions for camera, microphone, location, notifications, clipboard, and downloads; deny by default where appropriate.

### Phase 4 — security and reliability
- [ ] Process/site isolation and sandboxing using supported OS boundaries.
- [ ] Threat model, security disclosure process, fuzzing of parsers and protocols, and regression corpus.
- [ ] Dependency/license/advisory monitoring, SBOM, reproducible release builds, and signing.
- [ ] Safe handling of malformed content, decompression limits, timeouts, memory limits, and crash recovery.
- [ ] Accessibility/security reviews and privacy tests before release.

### Phase 5 — performance
- [ ] Establish repeatable same-machine benchmarks for startup, navigation, DOM/layout, JavaScript, memory, and scrolling.
- [ ] Benchmark against pinned browser versions and identical settings/data; include cold/warm runs and uncertainty.
- [ ] Optimize measured bottlenecks only. Require correctness tests and before/after evidence for optimizations.
- [ ] Evaluate parallelism, caching, SIMD, zero-copy, GPU paths, and JIT only where profiling demonstrates value and safe fallbacks exist.

## Acceptance policy

A feature is complete only when its implementation, tests, error behavior, docs, and platform constraints are recorded. Performance claims require reproducible data. Compatibility is reported as measured coverage, not "any page". Security is continuously assessed and never described as perfect.

## Current implementation status

- `src/navigation.rs` implements initial Phase 1 address-bar input resolution (`resolve_address_input`), safe URL and origin validation (`ValidatedUrl`, `Origin` for ASCII `http`/`https` and `about:blank`), and bounded per-tab back/forward history (`NavigationHistory`) with unit tests covering behavior and security boundaries.
- `src/tabs.rs` implements Phase 1 in-memory tab strip and per-tab load-lifecycle management (`TabManager`, `Tab`, `TabId`, `LoadState`, `LoadKind`, `TabError`), including bounded tab limits, active-tab tracking, private-tab cleanup, back/forward/reload/stop/error state transitions, title/error sanitization, and unit tests.
- `src/bookmarks.rs` implements Phase 1 bounded in-memory bookmark management (`BookmarkManager`, `Bookmark`, `BookmarkId`, `BookmarkError`), including URL validation via `ValidatedUrl`, duplicate-URL rejection, folder organization, UTF-8-safe title/folder sanitization, bounded case-insensitive search, and unit tests.
- `src/downloads.rs` implements Phase 1 bounded in-memory download management (`DownloadManager`, `Download`, `DownloadId`, `DownloadState`, `DownloadError`), including `http`/`https` URL validation, configurable queue and byte-size limits, lifecycle state transitions, filename sanitization and deduplication, private/completed cleanup, and unit tests.
- `src/find.rs` implements Phase 1 bounded in-memory find-in-page search (`FindSession`, `FindOptions`, `FindMatch`, `FindLimits`, `FindError`), including configurable text/query/match limits, query control-character rejection, case-sensitive and Unicode-aware case-insensitive matching with UTF-8 char-boundary spans, whole-word boundary matching, wrap/no-wrap match navigation, and unit tests.
- `src/shortcuts.rs` implements Phase 1 bounded in-memory keyboard shortcut modeling and registry (`ShortcutManager`, `ShortcutBinding`, `KeyChord`, `Modifiers`, `Key`, `BrowserAction`, `Platform`, `ShortcutError`), including bounded chord string parsing/formatting, `Primary`/`Accel` platform resolution, conflict detection, rebinding, rejection of unsafe unmodified non-function keys, default bindings for `Standard` and `MacOs`, and unit tests.
- `src/history.rs` implements Phase 1 bounded in-memory browsing history (`HistoryManager`, `HistoryEntry`, `HistoryId`, `VisitKind`, `HistoryLimits`, `HistoryError`), including `http`/`https` URL validation, private-session exclusion, visit deduplication and least-recently-visited eviction, UTF-8-safe title sanitization, bounded case-insensitive search, clear-data controls (by ID, URL, host, origin, time range, and clear-all), unit tests, and a Criterion benchmark (`benches/history.rs`).
- `src/zoom.rs` implements Phase 1 bounded in-memory page zoom management (`ZoomManager`, `ZoomLevel`, `ZoomMode`, `PageZoomState`, `ZoomSource`, `ZoomLimits`, `SiteZoomEntry`, `ZoomError`), including `25%..=500%` bounds, scale-factor validation, standard preset stepping, bounded per-site LRU overrides, bounded ephemeral per-tab overrides with private-session isolation, and unit tests.
- `src/profiles.rs` implements Phase 1 bounded in-memory profile, private-session, user-settings, and clear-data management (`ProfileManager`, `Profile`, `ProfileId`, `PrivateSession`, `PrivateSessionId`, `ProfileSettings`, `SearchEngine`, `StartupBehavior`, `ClearDataCategories`, `ClearDataTimeframe`, `ClearDataRecord`, `ProfileLimits`, `ProfileError`), including safe ASCII storage slug validation/derivation, private-session isolation and cleanup across shell stores, clear-data validation/execution, and unit tests.
- `src/print.rs` implements Phase 1 bounded in-memory print configuration, page-range parsing, and print-job lifecycle management (`PrintManager`, `PrintJob`, `PrintJobId`, `PrintJobState`, `PrintSettings`, `PrintDestination`, `PaperSize`, `PageOrientation`, `PrintMargins`, `PrintScale`, `PrintColorMode`, `DuplexMode`, `PageRange`, `PageRangeSelection`, `parse_page_ranges`, `PrintLimits`, `PrintError`), including paper/margin/scale/copy validation, range normalization, destination path-traversal and reserved-name checks, finished-job eviction, private/tab cleanup, and unit tests.
- No windowing, platform key-event wiring, omnibox UI integration, viewport/DPI scaling integration, profile switcher UI, OS print-spooler/PDF-rasterizer/print-preview UI integration, cookie/cache storage, rendering engine integration, networking, disk I/O, persistent storage, or full WHATWG/IDNA URL support is implemented yet.
