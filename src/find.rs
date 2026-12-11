//! Bounded in-memory find-in-page search for Phase 1 browser shell features.

use std::fmt;

/// Default maximum searchable document text size in bytes (4 MiB).
pub const DEFAULT_MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;
/// Default maximum find-in-page query size in bytes (1 KiB).
pub const DEFAULT_MAX_QUERY_BYTES: usize = 1024;
/// Default maximum number of matches retained per search.
pub const DEFAULT_MAX_MATCHES: usize = 10_000;

/// Resource bounds enforced by [`FindSession`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindLimits {
    pub max_text_bytes: usize,
    pub max_query_bytes: usize,
    pub max_matches: usize,
}

impl FindLimits {
    /// Creates explicit non-zero resource bounds for find-in-page searches.
    pub fn new(
        max_text_bytes: usize,
        max_query_bytes: usize,
        max_matches: usize,
    ) -> Result<Self, FindError> {
        if max_text_bytes == 0 {
            return Err(FindError::ZeroLimit("max_text_bytes"));
        }
        if max_query_bytes == 0 {
            return Err(FindError::ZeroLimit("max_query_bytes"));
        }
        if max_matches == 0 {
            return Err(FindError::ZeroLimit("max_matches"));
        }
        Ok(Self {
            max_text_bytes,
            max_query_bytes,
            max_matches,
        })
    }
}

impl Default for FindLimits {
    fn default() -> Self {
        Self {
            max_text_bytes: DEFAULT_MAX_TEXT_BYTES,
            max_query_bytes: DEFAULT_MAX_QUERY_BYTES,
            max_matches: DEFAULT_MAX_MATCHES,
        }
    }
}

/// Configuration flags for a find-in-page search.
///
/// By default, searches are case-insensitive, do not require whole-word
/// boundaries, and wrap around at the start/end of results.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub wrap_around: bool,
}

impl Default for FindOptions {
    fn default() -> Self {
        Self {
            case_sensitive: false,
            whole_word: false,
            wrap_around: true,
        }
    }
}

/// UTF-8 byte span `[start..end)` of a single match in the searched text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindMatch {
    pub start: usize,
    pub end: usize,
}

impl FindMatch {
    /// Returns the byte length of the match.
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Returns `true` if the match covers zero bytes.
    pub fn is_empty(&self) -> bool {
        self.start >= self.end
    }

    /// Returns the matched substring if `self` is within valid UTF-8 boundaries of `text`.
    pub fn slice<'a>(&self, text: &'a str) -> Option<&'a str> {
        text.get(self.start..self.end)
    }
}

/// Errors returned when validating or navigating a find-in-page search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FindError {
    EmptyQuery,
    QueryControlCharacter,
    QueryTooLong { len: usize, max: usize },
    TextTooLong { len: usize, max: usize },
    ZeroLimit(&'static str),
    InvalidMatchIndex { index: usize, total: usize },
}

impl fmt::Display for FindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyQuery => write!(f, "find query cannot be empty"),
            Self::QueryControlCharacter => {
                write!(f, "find query cannot contain control characters")
            }
            Self::QueryTooLong { len, max } => {
                write!(f, "find query exceeds limit ({len} > {max} bytes)")
            }
            Self::TextTooLong { len, max } => {
                write!(f, "searchable text exceeds limit ({len} > {max} bytes)")
            }
            Self::ZeroLimit(field) => write!(f, "find limit `{field}` must be greater than zero"),
            Self::InvalidMatchIndex { index, total } => {
                write!(f, "match index {index} out of bounds for {total} matches")
            }
        }
    }
}

impl std::error::Error for FindError {}

/// Stateful find-in-page session tracking matches and the active match cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindSession {
    query: String,
    options: FindOptions,
    limits: FindLimits,
    matches: Vec<FindMatch>,
    active_index: Option<usize>,
    truncated: bool,
}

impl FindSession {
    /// Executes a find-in-page search using [`FindLimits::default`].
    pub fn new(text: &str, query: &str, options: FindOptions) -> Result<Self, FindError> {
        Self::with_limits(text, query, options, FindLimits::default())
    }

    /// Executes a find-in-page search using explicit resource limits.
    pub fn with_limits(
        text: &str,
        query: &str,
        options: FindOptions,
        limits: FindLimits,
    ) -> Result<Self, FindError> {
        validate_inputs(text, query, limits)?;
        let (matches, truncated) = collect_matches(text, query, options, limits.max_matches);
        let active_index = if matches.is_empty() { None } else { Some(0) };

        Ok(Self {
            query: query.to_string(),
            options,
            limits,
            matches,
            active_index,
            truncated,
        })
    }

    /// Re-runs the search with updated text, query, or options while preserving limits.
    ///
    /// If validation fails, the existing session state is left unchanged.
    pub fn update(
        &mut self,
        text: &str,
        query: &str,
        options: FindOptions,
    ) -> Result<(), FindError> {
        validate_inputs(text, query, self.limits)?;
        let (matches, truncated) = collect_matches(text, query, options, self.limits.max_matches);
        self.active_index = if matches.is_empty() { None } else { Some(0) };
        self.query = query.to_string();
        self.options = options;
        self.matches = matches;
        self.truncated = truncated;
        Ok(())
    }

    /// Returns the active search query.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Returns the active search options.
    pub fn options(&self) -> FindOptions {
        self.options
    }

    /// Returns the resource limits enforced by this session.
    pub fn limits(&self) -> FindLimits {
        self.limits
    }

    /// Returns all collected non-overlapping matches in document order.
    pub fn matches(&self) -> &[FindMatch] {
        &self.matches
    }

    /// Returns the number of collected matches.
    pub fn total_matches(&self) -> usize {
        self.matches.len()
    }

    /// Returns `true` if no matches were found.
    pub fn is_empty(&self) -> bool {
        self.matches.is_empty()
    }

    /// Returns `true` if additional matches existed beyond `limits.max_matches`.
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    /// Returns the zero-based index of the currently focused match.
    pub fn active_index(&self) -> Option<usize> {
        self.active_index
    }

    /// Returns the currently focused match, if any.
    pub fn active_match(&self) -> Option<FindMatch> {
        let idx = self.active_index?;
        self.matches.get(idx).copied()
    }

    /// Moves focus explicitly to `index`.
    pub fn set_active_match(&mut self, index: usize) -> Result<FindMatch, FindError> {
        let Some(&found) = self.matches.get(index) else {
            return Err(FindError::InvalidMatchIndex {
                index,
                total: self.matches.len(),
            });
        };
        self.active_index = Some(index);
        Ok(found)
    }

    /// Advances to the next match, wrapping to the first if `options.wrap_around` is enabled.
    ///
    /// Returns `None` when there are no matches or when at the last match without wrapping.
    pub fn next_match(&mut self) -> Option<FindMatch> {
        if self.matches.is_empty() {
            return None;
        }
        let current = self.active_index.unwrap_or(0);
        if current + 1 < self.matches.len() {
            let next = current + 1;
            self.active_index = Some(next);
            return Some(self.matches[next]);
        }
        if self.options.wrap_around {
            self.active_index = Some(0);
            return Some(self.matches[0]);
        }
        None
    }

    /// Moves to the previous match, wrapping to the last if `options.wrap_around` is enabled.
    ///
    /// Returns `None` when there are no matches or when at the first match without wrapping.
    pub fn prev_match(&mut self) -> Option<FindMatch> {
        if self.matches.is_empty() {
            return None;
        }
        let current = self.active_index.unwrap_or(0);
        if current > 0 {
            let prev = current - 1;
            self.active_index = Some(prev);
            return Some(self.matches[prev]);
        }
        if self.options.wrap_around {
            let last = self.matches.len() - 1;
            self.active_index = Some(last);
            return Some(self.matches[last]);
        }
        None
    }
}

/// Convenience helper returning all non-overlapping matches under default resource limits.
pub fn find_matches(
    text: &str,
    query: &str,
    options: FindOptions,
) -> Result<Vec<FindMatch>, FindError> {
    Ok(FindSession::new(text, query, options)?.matches)
}

fn validate_inputs(text: &str, query: &str, limits: FindLimits) -> Result<(), FindError> {
    if text.len() > limits.max_text_bytes {
        return Err(FindError::TextTooLong {
            len: text.len(),
            max: limits.max_text_bytes,
        });
    }
    if query.is_empty() {
        return Err(FindError::EmptyQuery);
    }
    if query.len() > limits.max_query_bytes {
        return Err(FindError::QueryTooLong {
            len: query.len(),
            max: limits.max_query_bytes,
        });
    }
    if query.chars().any(char::is_control) {
        return Err(FindError::QueryControlCharacter);
    }
    Ok(())
}

fn collect_matches(
    text: &str,
    query: &str,
    options: FindOptions,
    max_matches: usize,
) -> (Vec<FindMatch>, bool) {
    let mut matches = Vec::new();
    let mut truncated = false;

    if options.case_sensitive {
        let mut cursor = 0usize;
        while cursor < text.len() {
            let Some(rel) = text[cursor..].find(query) else {
                break;
            };
            let start = cursor + rel;
            let end = start + query.len();
            if !options.whole_word || is_whole_word_match(text, start, end) {
                if matches.len() == max_matches {
                    truncated = true;
                    break;
                }
                matches.push(FindMatch { start, end });
                cursor = end;
                continue;
            }
            let Some(ch) = text[start..].chars().next() else {
                break;
            };
            cursor = start + ch.len_utf8();
        }
        return (matches, truncated);
    }

    if text.is_ascii() && query.is_ascii() {
        let text_bytes = text.as_bytes();
        let query_bytes = query.as_bytes();
        let qlen = query_bytes.len();
        if let Some(limit) = text_bytes.len().checked_sub(qlen) {
            let mut cursor = 0usize;
            while cursor <= limit {
                let end = cursor + qlen;
                if text_bytes[cursor..end].eq_ignore_ascii_case(query_bytes)
                    && (!options.whole_word || is_whole_word_match(text, cursor, end))
                {
                    if matches.len() == max_matches {
                        truncated = true;
                        break;
                    }
                    matches.push(FindMatch { start: cursor, end });
                    cursor = end;
                    continue;
                }
                cursor += 1;
            }
        }
        return (matches, truncated);
    }

    let query_lower: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    let mut cursor = 0usize;
    while cursor < text.len() {
        if let Some(end) = match_case_insensitive_at(text, cursor, &query_lower) {
            if !options.whole_word || is_whole_word_match(text, cursor, end) {
                if matches.len() == max_matches {
                    truncated = true;
                    break;
                }
                matches.push(FindMatch { start: cursor, end });
                cursor = end;
                continue;
            }
        }
        let Some(ch) = text[cursor..].chars().next() else {
            break;
        };
        cursor += ch.len_utf8();
    }

    (matches, truncated)
}

fn match_case_insensitive_at(text: &str, start: usize, query_lower: &[char]) -> Option<usize> {
    let mut qi = 0usize;
    for (rel_idx, ch) in text[start..].char_indices() {
        for lc in ch.to_lowercase() {
            if qi >= query_lower.len() || lc != query_lower[qi] {
                return None;
            }
            qi += 1;
        }
        if qi == query_lower.len() {
            return Some(start + rel_idx + ch.len_utf8());
        }
    }
    None
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_whole_word_match(text: &str, start: usize, end: usize) -> bool {
    let prev_is_word = text[..start].chars().next_back().is_some_and(is_word_char);
    let next_is_word = text[end..].chars().next().is_some_and(is_word_char);
    !prev_is_word && !next_is_word
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_limits_and_inputs() {
        assert_eq!(
            FindLimits::new(0, 10, 10),
            Err(FindError::ZeroLimit("max_text_bytes"))
        );
        assert_eq!(
            FindLimits::new(10, 0, 10),
            Err(FindError::ZeroLimit("max_query_bytes"))
        );
        assert_eq!(
            FindLimits::new(10, 10, 0),
            Err(FindError::ZeroLimit("max_matches"))
        );

        assert_eq!(
            FindSession::new("hello", "", FindOptions::default()),
            Err(FindError::EmptyQuery)
        );
        assert_eq!(
            FindSession::new("hello", "a\nb", FindOptions::default()),
            Err(FindError::QueryControlCharacter)
        );

        let limits = FindLimits::new(10, 4, 5).expect("valid limits");
        assert_eq!(
            FindSession::with_limits("hello", "hello", FindOptions::default(), limits),
            Err(FindError::QueryTooLong { len: 5, max: 4 })
        );
        assert_eq!(
            FindSession::with_limits("0123456789a", "a", FindOptions::default(), limits),
            Err(FindError::TextTooLong { len: 11, max: 10 })
        );
    }

    #[test]
    fn finds_case_insensitive_and_case_sensitive_non_overlapping() {
        let text = "Rust rust RUST";
        let insensitive = find_matches(text, "rust", FindOptions::default()).expect("search ok");
        assert_eq!(
            insensitive,
            vec![
                FindMatch { start: 0, end: 4 },
                FindMatch { start: 5, end: 9 },
                FindMatch { start: 10, end: 14 },
            ]
        );

        let sensitive = find_matches(
            text,
            "rust",
            FindOptions {
                case_sensitive: true,
                ..FindOptions::default()
            },
        )
        .expect("search ok");
        assert_eq!(sensitive, vec![FindMatch { start: 5, end: 9 }]);

        let non_overlapping =
            find_matches("aaaa", "aa", FindOptions::default()).expect("search ok");
        assert_eq!(
            non_overlapping,
            vec![
                FindMatch { start: 0, end: 2 },
                FindMatch { start: 2, end: 4 },
            ]
        );
    }

    #[test]
    fn preserves_utf8_byte_offsets_for_unicode_case_folding() {
        let text = "Café CAFÉ ẞ";
        let cafe = find_matches(text, "café", FindOptions::default()).expect("search ok");
        assert_eq!(cafe.len(), 2);
        assert_eq!(cafe[0].slice(text), Some("Café"));
        assert_eq!(cafe[1].slice(text), Some("CAFÉ"));

        let sharp_s = find_matches(text, "ß", FindOptions::default()).expect("search ok");
        assert_eq!(sharp_s.len(), 1);
        assert_eq!(sharp_s[0].slice(text), Some("ẞ"));

        // Must not split multi-byte characters that expand when lowercased (U+0130 -> "i\u{307}").
        let dotted = "İstanbul";
        let i_matches = find_matches(dotted, "i", FindOptions::default()).expect("search ok");
        assert!(i_matches.is_empty());
        let full_i_matches =
            find_matches(dotted, "i\u{307}", FindOptions::default()).expect("search ok");
        assert_eq!(full_i_matches.len(), 1);
        assert_eq!(full_i_matches[0].slice(dotted), Some("İ"));
    }

    #[test]
    fn respects_whole_word_boundaries() {
        let text = "bar foobar bar_baz (bar) bar-baz";
        let options = FindOptions {
            whole_word: true,
            ..FindOptions::default()
        };
        let matches = find_matches(text, "bar", options).expect("search ok");
        let slices: Vec<_> = matches.iter().filter_map(|m| m.slice(text)).collect();
        assert_eq!(slices, vec!["bar", "bar", "bar"]);
        assert_eq!(matches[0], FindMatch { start: 0, end: 3 });
        assert_eq!(matches[1], FindMatch { start: 20, end: 23 });
        assert_eq!(matches[2], FindMatch { start: 25, end: 28 });
    }

    #[test]
    fn navigates_matches_with_and_without_wrapping() {
        let mut session =
            FindSession::new("one two one", "one", FindOptions::default()).expect("session ok");
        assert_eq!(session.total_matches(), 2);
        assert_eq!(session.active_index(), Some(0));
        assert_eq!(session.active_match(), Some(FindMatch { start: 0, end: 3 }));

        assert_eq!(session.next_match(), Some(FindMatch { start: 8, end: 11 }));
        assert_eq!(session.active_index(), Some(1));

        // Wrap forward to start.
        assert_eq!(session.next_match(), Some(FindMatch { start: 0, end: 3 }));
        assert_eq!(session.active_index(), Some(0));

        // Wrap backward to end.
        assert_eq!(session.prev_match(), Some(FindMatch { start: 8, end: 11 }));
        assert_eq!(session.active_index(), Some(1));

        // Disable wrapping and check boundary behavior.
        session
            .update(
                "one two one",
                "one",
                FindOptions {
                    wrap_around: false,
                    ..FindOptions::default()
                },
            )
            .expect("update ok");
        assert_eq!(session.prev_match(), None);
        assert_eq!(session.active_index(), Some(0));
        assert_eq!(session.next_match(), Some(FindMatch { start: 8, end: 11 }));
        assert_eq!(session.next_match(), None);
        assert_eq!(session.active_index(), Some(1));

        assert_eq!(
            session.set_active_match(2),
            Err(FindError::InvalidMatchIndex { index: 2, total: 2 })
        );
    }

    #[test]
    fn enforces_max_matches_and_preserves_state_on_failed_update() {
        let limits = FindLimits::new(1024, 64, 2).expect("valid limits");
        let mut session = FindSession::with_limits("a a a", "a", FindOptions::default(), limits)
            .expect("session ok");
        assert_eq!(session.total_matches(), 2);
        assert!(session.is_truncated());

        // Exact limit without overflow is not marked truncated.
        session
            .update("a a", "a", FindOptions::default())
            .expect("update ok");
        assert_eq!(session.total_matches(), 2);
        assert!(!session.is_truncated());

        // Failed update leaves previous state intact.
        assert_eq!(
            session.update("a a", "", FindOptions::default()),
            Err(FindError::EmptyQuery)
        );
        assert_eq!(session.query(), "a");
        assert_eq!(session.total_matches(), 2);
    }
}
