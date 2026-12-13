//! Bounded in-memory browsing history management for Phase 1 browser shell state.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::fmt;

use crate::navigation::{
    resolve_address_input, AddressBarAction, NavigationError, Scheme, ValidatedUrl,
};

/// Default maximum number of distinct URL entries retained in browsing history.
pub const DEFAULT_MAX_HISTORY_ENTRIES: usize = 10_000;

/// Default upper bound on results returned by a single history query.
pub const DEFAULT_MAX_SEARCH_RESULTS: usize = 200;

/// Maximum UTF-8 byte length stored for a sanitized history entry title.
pub const MAX_TITLE_BYTES: usize = 512;

/// Maximum UTF-8 byte length permitted for a history search query.
pub const MAX_SEARCH_QUERY_BYTES: usize = 512;

/// Non-zero opaque identifier assigned to a stored history entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HistoryId(u64);

impl HistoryId {
    /// Creates a [`HistoryId`] if `raw` is non-zero.
    pub const fn new(raw: u64) -> Option<Self> {
        if raw == 0 {
            None
        } else {
            Some(Self(raw))
        }
    }

    /// Returns the raw numeric identifier.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for HistoryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Classification of how a history visit occurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisitKind {
    Link,
    Typed,
    Bookmark,
    Reload,
}

/// Configurable bounds for [`HistoryManager`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryLimits {
    pub max_entries: usize,
    pub max_search_results: usize,
}

impl Default for HistoryLimits {
    fn default() -> Self {
        Self {
            max_entries: DEFAULT_MAX_HISTORY_ENTRIES,
            max_search_results: DEFAULT_MAX_SEARCH_RESULTS,
        }
    }
}

/// Aggregated browsing history record for a single normalized URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub id: HistoryId,
    pub url: ValidatedUrl,
    pub title: String,
    pub first_visited_ms: u64,
    pub last_visited_ms: u64,
    pub visit_count: u64,
    pub typed_count: u64,
    pub last_visit_kind: VisitKind,
}

/// Errors returned by [`HistoryManager`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryError {
    MaxEntriesZero,
    MaxSearchResultsZero,
    Navigation(NavigationError),
    SearchQueryCannotNavigate,
    UnsupportedScheme,
    EntryNotFound(HistoryId),
    QueryTooLong { len: usize, max: usize },
    QueryControlCharacter,
    InvalidTimeRange { start_ms: u64, end_ms: u64 },
    IdExhausted,
}

impl From<NavigationError> for HistoryError {
    fn from(err: NavigationError) -> Self {
        Self::Navigation(err)
    }
}

impl fmt::Display for HistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaxEntriesZero => write!(f, "history capacity must be greater than zero"),
            Self::MaxSearchResultsZero => {
                write!(f, "history search result limit must be greater than zero")
            }
            Self::Navigation(err) => write!(f, "invalid history URL: {err}"),
            Self::SearchQueryCannotNavigate => {
                write!(f, "search query input cannot be recorded as a history URL")
            }
            Self::UnsupportedScheme => {
                write!(f, "only http and https URLs can be recorded in history")
            }
            Self::EntryNotFound(id) => write!(f, "history entry {id} not found"),
            Self::QueryTooLong { len, max } => {
                write!(
                    f,
                    "history search query exceeds limit ({len} > {max} bytes)"
                )
            }
            Self::QueryControlCharacter => {
                write!(f, "history search query contains control characters")
            }
            Self::InvalidTimeRange { start_ms, end_ms } => {
                write!(f, "invalid history time range: {start_ms} > {end_ms}")
            }
            Self::IdExhausted => write!(f, "history identifier space exhausted"),
        }
    }
}

impl std::error::Error for HistoryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Navigation(err) => Some(err),
            _ => None,
        }
    }
}

/// Bounded, in-memory browsing history manager.
///
/// Private sessions are never recorded. Re-visiting an existing URL updates its
/// visit counts, timestamps, and sanitized title rather than duplicating rows.
/// When full, the least-recently-visited entry is evicted.
#[derive(Debug, Clone)]
pub struct HistoryManager {
    entries: Vec<HistoryEntry>,
    url_index: HashMap<String, usize>,
    id_index: HashMap<HistoryId, usize>,
    limits: HistoryLimits,
    next_id: u64,
}

impl Default for HistoryManager {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            url_index: HashMap::new(),
            id_index: HashMap::new(),
            limits: HistoryLimits::default(),
            next_id: 1,
        }
    }
}

impl HistoryManager {
    /// Creates an empty history manager with default limits.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty history manager with an explicit non-zero entry capacity.
    pub fn with_capacity(max_entries: usize) -> Result<Self, HistoryError> {
        Self::with_limits(HistoryLimits {
            max_entries,
            ..HistoryLimits::default()
        })
    }

    /// Creates an empty history manager with explicit non-zero limits.
    pub fn with_limits(limits: HistoryLimits) -> Result<Self, HistoryError> {
        if limits.max_entries == 0 {
            return Err(HistoryError::MaxEntriesZero);
        }
        if limits.max_search_results == 0 {
            return Err(HistoryError::MaxSearchResultsZero);
        }
        Ok(Self {
            entries: Vec::new(),
            url_index: HashMap::new(),
            id_index: HashMap::new(),
            limits,
            next_id: 1,
        })
    }

    /// Returns the number of stored history entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no history entries are stored.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the configured limits for this manager.
    pub fn limits(&self) -> HistoryLimits {
        self.limits
    }

    /// Records a visit for a validated URL.
    ///
    /// Returns `Ok(None)` without mutating state when `is_private` is `true`.
    /// Non-`http`/`https` URLs (such as `about:blank`) are rejected.
    pub fn record_visit(
        &mut self,
        url: ValidatedUrl,
        title: Option<&str>,
        visited_at_ms: u64,
        kind: VisitKind,
        is_private: bool,
    ) -> Result<Option<HistoryId>, HistoryError> {
        if !is_supported_history_url(&url) {
            return Err(HistoryError::UnsupportedScheme);
        }
        if is_private {
            return Ok(None);
        }

        let sanitized_title = title
            .map(|raw| sanitize_single_line(raw, MAX_TITLE_BYTES))
            .filter(|cleaned| !cleaned.is_empty());

        if let Some(&idx) = self.url_index.get(url.as_str()) {
            let entry = &mut self.entries[idx];
            entry.visit_count = entry.visit_count.saturating_add(1);
            if kind == VisitKind::Typed {
                entry.typed_count = entry.typed_count.saturating_add(1);
            }
            entry.first_visited_ms = entry.first_visited_ms.min(visited_at_ms);
            entry.last_visited_ms = entry.last_visited_ms.max(visited_at_ms);
            entry.last_visit_kind = kind;
            if let Some(new_title) = sanitized_title {
                entry.title = new_title;
            }
            return Ok(Some(entry.id));
        }

        let id = HistoryId::new(self.next_id).ok_or(HistoryError::IdExhausted)?;
        self.next_id = self.next_id.checked_add(1).unwrap_or(0);

        if self.entries.len() >= self.limits.max_entries {
            self.evict_least_recent();
        }

        let resolved_title = sanitized_title.unwrap_or_else(|| default_title_for_url(&url));
        let typed_count = u64::from(kind == VisitKind::Typed);
        let entry = HistoryEntry {
            id,
            url,
            title: resolved_title,
            first_visited_ms: visited_at_ms,
            last_visited_ms: visited_at_ms,
            visit_count: 1,
            typed_count,
            last_visit_kind: kind,
        };

        let idx = self.entries.len();
        self.url_index.insert(entry.url.as_str().to_string(), idx);
        self.id_index.insert(id, idx);
        self.entries.push(entry);

        Ok(Some(id))
    }

    /// Parses and validates raw address-bar input, then records a visit if it resolves to a URL.
    pub fn record_from_input(
        &mut self,
        raw_url: &str,
        title: Option<&str>,
        visited_at_ms: u64,
        kind: VisitKind,
        is_private: bool,
    ) -> Result<Option<HistoryId>, HistoryError> {
        let url = match resolve_address_input(raw_url)? {
            AddressBarAction::Navigate(url) => url,
            AddressBarAction::Search(_) => return Err(HistoryError::SearchQueryCannotNavigate),
        };
        self.record_visit(url, title, visited_at_ms, kind, is_private)
    }

    /// Looks up a history entry by [`HistoryId`].
    pub fn get(&self, id: HistoryId) -> Option<&HistoryEntry> {
        let &idx = self.id_index.get(&id)?;
        self.entries.get(idx)
    }

    /// Looks up a history entry by validated URL.
    pub fn find_by_url(&self, url: &ValidatedUrl) -> Option<&HistoryEntry> {
        let &idx = self.url_index.get(url.as_str())?;
        self.entries.get(idx)
    }

    /// Returns up to `limit` entries ordered by most recently visited first.
    pub fn recent(&self, limit: usize) -> Vec<&HistoryEntry> {
        let capped = limit.min(self.limits.max_search_results);
        if capped == 0 || self.entries.is_empty() {
            return Vec::new();
        }
        let mut refs: Vec<&HistoryEntry> = self.entries.iter().collect();
        refs.sort_by_key(|entry| (Reverse(entry.last_visited_ms), Reverse(entry.id)));
        refs.truncate(capped);
        refs
    }

    /// Searches URLs and titles case-insensitively, ordered by most recently visited first.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<&HistoryEntry>, HistoryError> {
        if query.len() > MAX_SEARCH_QUERY_BYTES {
            return Err(HistoryError::QueryTooLong {
                len: query.len(),
                max: MAX_SEARCH_QUERY_BYTES,
            });
        }
        if query.chars().any(char::is_control) {
            return Err(HistoryError::QueryControlCharacter);
        }

        let capped = limit.min(self.limits.max_search_results);
        if capped == 0 {
            return Ok(Vec::new());
        }

        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(self.recent(capped));
        }

        let needle_lower = trimmed.to_lowercase();
        let mut matches: Vec<&HistoryEntry> = self
            .entries
            .iter()
            .filter(|entry| {
                contains_case_insensitive(entry.url.as_str(), &needle_lower)
                    || contains_case_insensitive(&entry.title, &needle_lower)
            })
            .collect();

        matches.sort_by_key(|entry| (Reverse(entry.last_visited_ms), Reverse(entry.id)));
        matches.truncate(capped);
        Ok(matches)
    }

    /// Deletes a single entry by [`HistoryId`].
    pub fn delete_by_id(&mut self, id: HistoryId) -> Result<HistoryEntry, HistoryError> {
        let Some(&idx) = self.id_index.get(&id) else {
            return Err(HistoryError::EntryNotFound(id));
        };
        Ok(self.remove_at(idx))
    }

    /// Deletes the entry matching `url`, returning it if present.
    pub fn delete_by_url(&mut self, url: &ValidatedUrl) -> Option<HistoryEntry> {
        let &idx = self.url_index.get(url.as_str())?;
        Some(self.remove_at(idx))
    }

    /// Deletes all entries whose host matches `host` (ASCII case-insensitive).
    pub fn delete_by_host(&mut self, host: &str) -> usize {
        let normalized_host = host.trim();
        if normalized_host.is_empty() {
            return 0;
        }
        self.retain_with_count(|entry| match entry.url.host() {
            Some(entry_host) => !entry_host.eq_ignore_ascii_case(normalized_host),
            None => true,
        })
    }

    /// Deletes all entries sharing the same security origin as `url`.
    pub fn delete_by_origin(&mut self, url: &ValidatedUrl) -> usize {
        let target_origin = url.origin();
        self.retain_with_count(|entry| !target_origin.is_same_origin(&entry.url.origin()))
    }

    /// Deletes entries whose `last_visited_ms` falls within `[start_ms, end_ms]` (inclusive).
    pub fn clear_range(&mut self, start_ms: u64, end_ms: u64) -> Result<usize, HistoryError> {
        if start_ms > end_ms {
            return Err(HistoryError::InvalidTimeRange { start_ms, end_ms });
        }
        let removed =
            self.retain_with_count(|entry| !(start_ms..=end_ms).contains(&entry.last_visited_ms));
        Ok(removed)
    }

    /// Removes all history entries and returns how many were cleared.
    pub fn clear_all(&mut self) -> usize {
        let count = self.entries.len();
        self.entries.clear();
        self.url_index.clear();
        self.id_index.clear();
        count
    }

    fn evict_least_recent(&mut self) {
        if let Some((victim_idx, _)) = self
            .entries
            .iter()
            .enumerate()
            .min_by_key(|(_, entry)| (entry.last_visited_ms, entry.id))
        {
            self.remove_at(victim_idx);
        }
    }

    fn retain_with_count<F>(&mut self, mut keep: F) -> usize
    where
        F: FnMut(&HistoryEntry) -> bool,
    {
        let mut removed = 0;
        let mut idx = 0;
        while idx < self.entries.len() {
            if keep(&self.entries[idx]) {
                idx += 1;
            } else {
                self.remove_at(idx);
                removed += 1;
            }
        }
        removed
    }

    fn remove_at(&mut self, idx: usize) -> HistoryEntry {
        let removed = self.entries.swap_remove(idx);
        self.url_index.remove(removed.url.as_str());
        self.id_index.remove(&removed.id);

        if idx < self.entries.len() {
            let moved = &self.entries[idx];
            self.url_index.insert(moved.url.as_str().to_string(), idx);
            self.id_index.insert(moved.id, idx);
        }

        removed
    }
}

fn is_supported_history_url(url: &ValidatedUrl) -> bool {
    matches!(url.scheme(), Scheme::Http | Scheme::Https)
}

fn default_title_for_url(url: &ValidatedUrl) -> String {
    let raw = url.host().unwrap_or_else(|| url.as_str());
    truncate_utf8_bytes(raw, MAX_TITLE_BYTES).to_string()
}

fn contains_case_insensitive(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let needle_bytes = needle_lower.as_bytes();
        if needle_bytes.len() > haystack.len() {
            return false;
        }
        return haystack
            .as_bytes()
            .windows(needle_bytes.len())
            .any(|window| window.eq_ignore_ascii_case(needle_bytes));
    }
    haystack.to_lowercase().contains(needle_lower)
}

fn sanitize_single_line(input: &str, max_bytes: usize) -> String {
    let cleaned: String = input
        .chars()
        .filter_map(|ch| {
            if ch.is_control() {
                matches!(ch, '\n' | '\r' | '\t').then_some(' ')
            } else {
                Some(ch)
            }
        })
        .collect();
    let normalized = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_utf8_bytes(&normalized, max_bytes)
        .trim_end()
        .to_string()
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_url(raw: &str) -> ValidatedUrl {
        ValidatedUrl::parse(raw).expect("valid test URL")
    }

    #[test]
    fn history_id_rejects_zero_and_formats() {
        assert_eq!(HistoryId::new(0), None);
        let id = HistoryId::new(42).unwrap();
        assert_eq!(id.get(), 42);
        assert_eq!(id.to_string(), "42");
    }

    #[test]
    fn validates_zero_limits() {
        assert_eq!(
            HistoryManager::with_capacity(0).unwrap_err(),
            HistoryError::MaxEntriesZero
        );
        assert_eq!(
            HistoryManager::with_limits(HistoryLimits {
                max_entries: 10,
                max_search_results: 0,
            })
            .unwrap_err(),
            HistoryError::MaxSearchResultsZero
        );
    }

    #[test]
    fn records_deduplicates_and_updates_counts_and_titles() {
        let mut history = HistoryManager::new();

        let id1 = history
            .record_from_input(
                "https://example.com/docs",
                Some("Docs"),
                1_000,
                VisitKind::Typed,
                false,
            )
            .unwrap()
            .expect("normal visit should be recorded");

        let id2 = history
            .record_from_input(
                "https://example.com/docs",
                None,
                2_000,
                VisitKind::Reload,
                false,
            )
            .unwrap()
            .expect("revisit should be recorded");

        assert_eq!(id1, id2);
        assert_eq!(history.len(), 1);

        let entry = history.get(id1).unwrap();
        assert_eq!(entry.title, "Docs");
        assert_eq!(entry.first_visited_ms, 1_000);
        assert_eq!(entry.last_visited_ms, 2_000);
        assert_eq!(entry.visit_count, 2);
        assert_eq!(entry.typed_count, 1);
        assert_eq!(entry.last_visit_kind, VisitKind::Reload);

        history
            .record_from_input(
                "https://example.com/docs",
                Some("Updated\n\tDocs\u{0007}"),
                3_000,
                VisitKind::Link,
                false,
            )
            .unwrap();
        assert_eq!(history.get(id1).unwrap().title, "Updated Docs");
        assert_eq!(history.get(id1).unwrap().visit_count, 3);
    }

    #[test]
    fn private_sessions_never_persist_to_history() {
        let mut history = HistoryManager::new();

        let recorded = history
            .record_from_input(
                "https://secret.example.com/account",
                Some("Secret"),
                500,
                VisitKind::Typed,
                true,
            )
            .unwrap();

        assert_eq!(recorded, None);
        assert!(history.is_empty());
        assert!(history
            .find_by_url(&parse_url("https://secret.example.com/account"))
            .is_none());
    }

    #[test]
    fn rejects_unsupported_schemes_and_invalid_inputs() {
        let mut history = HistoryManager::new();

        let about_url = parse_url("about:blank");
        assert_eq!(
            history.record_visit(about_url, Some("Blank"), 100, VisitKind::Link, false),
            Err(HistoryError::UnsupportedScheme)
        );
        assert_eq!(
            history.record_from_input("about:blank", None, 100, VisitKind::Typed, false),
            Err(HistoryError::UnsupportedScheme)
        );
        assert_eq!(
            history.record_from_input("rust browser search", None, 100, VisitKind::Typed, false),
            Err(HistoryError::SearchQueryCannotNavigate)
        );
        assert!(matches!(
            history.record_from_input("   ", None, 100, VisitKind::Typed, false),
            Err(HistoryError::Navigation(_))
        ));
        assert!(matches!(
            history.record_from_input("javascript:alert(1)", None, 100, VisitKind::Typed, false),
            Err(HistoryError::Navigation(_))
        ));
        assert!(history.is_empty());
    }

    #[test]
    fn evicts_least_recently_visited_entry_when_at_capacity() {
        let mut history = HistoryManager::with_capacity(2).unwrap();

        let id_a = history
            .record_from_input("https://a.example/", Some("A"), 100, VisitKind::Link, false)
            .unwrap()
            .unwrap();
        let id_b = history
            .record_from_input("https://b.example/", Some("B"), 200, VisitKind::Link, false)
            .unwrap()
            .unwrap();

        // Re-visiting A makes it newer than B.
        history
            .record_from_input("https://a.example/", None, 300, VisitKind::Reload, false)
            .unwrap();

        let id_c = history
            .record_from_input("https://c.example/", Some("C"), 400, VisitKind::Link, false)
            .unwrap()
            .unwrap();

        assert_eq!(history.len(), 2);
        assert!(history.get(id_b).is_none());
        assert!(history.get(id_a).is_some());
        assert!(history.get(id_c).is_some());
    }

    #[test]
    fn sanitizes_and_truncates_utf8_titles_and_falls_back_to_host() {
        let mut history = HistoryManager::new();
        let long_title = "🦀".repeat(200);

        let id_long = history
            .record_from_input(
                "https://unicode.example/",
                Some(&long_title),
                100,
                VisitKind::Link,
                false,
            )
            .unwrap()
            .unwrap();
        let stored_title = &history.get(id_long).unwrap().title;
        assert!(stored_title.len() <= MAX_TITLE_BYTES);
        assert!(stored_title.chars().all(|c| c == '🦀'));

        let id_empty = history
            .record_from_input(
                "https://fallback.example/path",
                Some(" \n\t\u{0000} "),
                200,
                VisitKind::Link,
                false,
            )
            .unwrap()
            .unwrap();
        assert_eq!(history.get(id_empty).unwrap().title, "fallback.example");
    }

    #[test]
    fn searches_urls_and_titles_with_ordering_limits_and_bounds() {
        let mut history = HistoryManager::with_limits(HistoryLimits {
            max_entries: 10,
            max_search_results: 2,
        })
        .unwrap();

        history
            .record_from_input(
                "https://docs.rs/criterion",
                Some("Criterion Benchmarks"),
                100,
                VisitKind::Link,
                false,
            )
            .unwrap();
        history
            .record_from_input(
                "https://example.com/café",
                Some("Café Menu"),
                200,
                VisitKind::Link,
                false,
            )
            .unwrap();
        history
            .record_from_input(
                "https://rust-lang.org/",
                Some("Rust Programming Language"),
                300,
                VisitKind::Typed,
                false,
            )
            .unwrap();

        // Empty query returns recent entries capped by max_search_results.
        let recent = history.search("   ", 10).unwrap();
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].url.as_str(), "https://rust-lang.org/");
        assert_eq!(recent[1].url.as_str(), "https://example.com/café");

        // ASCII case-insensitive search matches URL and title.
        let rust_hits = history.search("RUST", 10).unwrap();
        assert_eq!(rust_hits.len(), 1);
        assert_eq!(rust_hits[0].title, "Rust Programming Language");

        let docs_hits = history.search("CRITERION", 10).unwrap();
        assert_eq!(docs_hits.len(), 1);
        assert_eq!(docs_hits[0].url.as_str(), "https://docs.rs/criterion");

        // Unicode case-insensitive search.
        let cafe_hits = history.search("CAFÉ", 10).unwrap();
        assert_eq!(cafe_hits.len(), 1);
        assert_eq!(cafe_hits[0].title, "Café Menu");

        // Bounds checks.
        let too_long = "a".repeat(MAX_SEARCH_QUERY_BYTES + 1);
        assert_eq!(
            history.search(&too_long, 10),
            Err(HistoryError::QueryTooLong {
                len: MAX_SEARCH_QUERY_BYTES + 1,
                max: MAX_SEARCH_QUERY_BYTES,
            })
        );
        assert_eq!(
            history.search("bad\nquery", 10),
            Err(HistoryError::QueryControlCharacter)
        );
    }

    #[test]
    fn deletes_by_id_url_host_origin_range_and_all_keeping_indices_consistent() {
        let mut history = HistoryManager::new();

        let id1 = history
            .record_from_input(
                "https://example.com:443/one",
                Some("One"),
                100,
                VisitKind::Link,
                false,
            )
            .unwrap()
            .unwrap();
        let id2 = history
            .record_from_input(
                "https://example.com/two",
                Some("Two"),
                200,
                VisitKind::Link,
                false,
            )
            .unwrap()
            .unwrap();
        let id3 = history
            .record_from_input(
                "http://example.com/three",
                Some("Three"),
                300,
                VisitKind::Link,
                false,
            )
            .unwrap()
            .unwrap();
        let id4 = history
            .record_from_input(
                "https://other.example/four",
                Some("Four"),
                400,
                VisitKind::Link,
                false,
            )
            .unwrap()
            .unwrap();
        let id5 = history
            .record_from_input(
                "https://[::1]:8443/five",
                Some("Five"),
                500,
                VisitKind::Link,
                false,
            )
            .unwrap()
            .unwrap();

        // Origin deletion respects scheme and port (443 default == explicit :443, http != https).
        let removed_origin = history.delete_by_origin(&parse_url("https://example.com/"));
        assert_eq!(removed_origin, 2);
        assert!(history.get(id1).is_none());
        assert!(history.get(id2).is_none());
        assert!(history.get(id3).is_some());
        assert!(history.get(id4).is_some());
        assert!(history.get(id5).is_some());

        // Ensure swap_remove kept id/url lookups accurate for remaining items.
        assert_eq!(
            history
                .find_by_url(&parse_url("https://[::1]:8443/five"))
                .unwrap()
                .id,
            id5
        );
        assert_eq!(
            history
                .delete_by_url(&parse_url("https://[::1]:8443/five"))
                .unwrap()
                .id,
            id5
        );

        // Delete by host removes remaining http://example.com entry.
        assert_eq!(history.delete_by_host("EXAMPLE.COM"), 1);
        assert!(history.get(id3).is_none());
        assert_eq!(history.len(), 1);

        // Range validation and range deletion.
        assert_eq!(
            history.clear_range(500, 100),
            Err(HistoryError::InvalidTimeRange {
                start_ms: 500,
                end_ms: 100,
            })
        );
        assert_eq!(history.clear_range(350, 450), Ok(1));
        assert!(history.get(id4).is_none());
        assert!(history.is_empty());

        let id6 = history
            .record_from_input("https://final.example/", None, 600, VisitKind::Typed, false)
            .unwrap()
            .unwrap();
        assert_eq!(history.delete_by_id(id6).unwrap().id, id6);
        assert_eq!(
            history.delete_by_id(id6),
            Err(HistoryError::EntryNotFound(id6))
        );

        history
            .record_from_input(
                "https://final.example/2",
                None,
                700,
                VisitKind::Typed,
                false,
            )
            .unwrap();
        assert_eq!(history.clear_all(), 1);
        assert!(history.is_empty());
    }
}
