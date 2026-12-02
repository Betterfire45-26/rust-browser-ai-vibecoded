#![forbid(unsafe_code)]

//! Rust browser foundation.
//!
//! This crate deliberately starts with a small, safe, auditable core.
//! Rendering and JavaScript functionality are implemented incrementally
//! behind tested modules instead of wrapping an existing engine as a shortcut.
