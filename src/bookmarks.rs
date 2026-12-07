//! Bounded in-memory bookmark management for Phase 1 browser shell state.

use std::collections::BTreeSet;
use std::fmt;

use crate::navigation::{NavigationError, ValidatedUrl};

/// Default maximum number of bookmarks stored in memory.
pub const DEFAULT_MAX_BOOKMARKS: usize = 10_000;

/// Maximum UTF-8 byte length stored for a bookmark title.
pub const MAX_TITLE_BYTES: usize = 256;

/// Maximum UTF-8 byte length stored for a bookmark folder name.
pub const MAX_FOLDER_BYTES: usize = 128;

/// Maximum UTF-8 byte length accepted for a bookmark search query.
pub const MAX_QUERY_BYTES: usize = 256;

/// Non-zero identifier assigned to a bookmark within a [`BookmarkManager`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BookmarkId(u64);

impl BookmarkId {
    /// Creates a [`BookmarkId`] if `raw` is non-zero.
    pub const fn new(raw: u64) -> Option<Self> {
        if raw == 0 {
            None
        } else {
            Some(Self(raw))
        }
    }

    /// Returns the underlying numeric identifier.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for BookmarkId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A validated bookmark entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    id: BookmarkId,
    url: ValidatedUrl,
    title: String,
    folder: Option<String>,
}

impl Bookmark {
    /// Returns the bookmark identifier.
    pub fn id(&self) -> BookmarkId {
        self.id
    }

    /// Returns the validated bookmark URL.
    pub fn url(&self) -> &ValidatedUrl {
        &self.url
    }

    /// Returns the sanitized bookmark title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns the optional sanitized folder name.
    pub fn folder(&self) -> Option<&str> {
        self.folder.as_deref()
    }
}

/// Errors produced by bookmark management operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookmarkError {
    /// Capacity was configured as zero.
    MaxBookmarksZero,
    /// Bookmark store has reached its configured capacity.
    CapacityExceeded { max: usize },
    /// No bookmark exists with the given identifier.
    BookmarkNotFound(BookmarkId),
    /// A bookmark with the same normalized URL already exists.
    DuplicateUrl(String),
    /// Title was empty after sanitization.
    EmptyTitle,
    /// Folder name was empty after sanitization.
    EmptyFolder,
    /// Search query exceeded [`MAX_QUERY_BYTES`].
    QueryTooLong { len: usize, max: usize },
    /// Search query contained control characters.
    ControlCharacterInQuery,
    /// Underlying URL validation failed.
    InvalidUrl(NavigationError),
    /// Bookmark ID space was exhausted.
    IdExhausted,
}

impl From<NavigationError> for BookmarkError {
    fn from(err: NavigationError) -> Self {
        Self::InvalidUrl(err)
    }
}

impl fmt::Display for BookmarkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaxBookmarksZero => write!(f, "bookmark capacity must be greater than zero"),
            Self::CapacityExceeded { max } => {
                write!(f, "bookmark limit of {max} entries reached")
            }
            Self::BookmarkNotFound(id) => write!(f, "bookmark {id} was not found"),
            Self::DuplicateUrl(url) => write!(f, "URL is already bookmarked: {url}"),
            Self::EmptyTitle => write!(f, "bookmark title cannot be empty"),
            Self::EmptyFolder => write!(f, "bookmark folder name cannot be empty"),
            Self::QueryTooLong { len, max } => {
                write!(f, "search query length ({len} bytes) exceeds limit ({max})")
            }
            Self::ControlCharacterInQuery => {
                write!(f, "search query cannot contain control characters")
            }
            Self::InvalidUrl(err) => write!(f, "invalid bookmark URL: {err}"),
            Self::IdExhausted => write!(f, "bookmark identifier space exhausted"),
        }
    }
}

impl std::error::Error for BookmarkError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidUrl(err) => Some(err),
            _ => None,
        }
    }
}

/// Bounded, in-memory collection of validated bookmarks.
#[derive(Debug, Clone)]
pub struct BookmarkManager {
    bookmarks: Vec<Bookmark>,
    next_id: u64,
    max_bookmarks: usize,
}

impl Default for BookmarkManager {
    fn default() -> Self {
        Self {
            bookmarks: Vec::new(),
            next_id: 1,
            max_bookmarks: DEFAULT_MAX_BOOKMARKS,
        }
    }
}

impl BookmarkManager {
    /// Creates an empty manager with [`DEFAULT_MAX_BOOKMARKS`] capacity.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty manager with an explicit non-zero maximum bookmark count.
    pub fn with_capacity(max_bookmarks: usize) -> Result<Self, BookmarkError> {
        if max_bookmarks == 0 {
            return Err(BookmarkError::MaxBookmarksZero);
        }
        Ok(Self {
            bookmarks: Vec::new(),
            next_id: 1,
            max_bookmarks,
        })
    }

    /// Returns the number of stored bookmarks.
    pub fn len(&self) -> usize {
        self.bookmarks.len()
    }

    /// Returns `true` if there are no stored bookmarks.
    pub fn is_empty(&self) -> bool {
        self.bookmarks.is_empty()
    }

    /// Returns the configured maximum number of bookmarks.
    pub fn max_bookmarks(&self) -> usize {
        self.max_bookmarks
    }

    /// Returns all stored bookmarks in insertion order.
    pub fn all(&self) -> &[Bookmark] {
        &self.bookmarks
    }

    /// Adds a pre-validated URL as a bookmark, sanitizing optional title and folder metadata.
    pub fn add(
        &mut self,
        url: ValidatedUrl,
        title: Option<&str>,
        folder: Option<&str>,
    ) -> Result<&Bookmark, BookmarkError> {
        let folder = sanitize_optional_folder(folder)?;

        if self
            .bookmarks
            .iter()
            .any(|existing| existing.url.as_str() == url.as_str())
        {
            return Err(BookmarkError::DuplicateUrl(url.as_str().to_string()));
        }

        if self.bookmarks.len() >= self.max_bookmarks {
            return Err(BookmarkError::CapacityExceeded {
                max: self.max_bookmarks,
            });
        }

        let title = title
            .map(|raw| sanitize_single_line(raw, MAX_TITLE_BYTES))
            .filter(|clean| !clean.is_empty())
            .unwrap_or_else(|| default_title_for_url(&url));

        let id = BookmarkId::new(self.next_id).ok_or(BookmarkError::IdExhausted)?;
        self.next_id = self.next_id.checked_add(1).unwrap_or(0);

        let idx = self.bookmarks.len();
        self.bookmarks.push(Bookmark {
            id,
            url,
            title,
            folder,
        });
        Ok(&self.bookmarks[idx])
    }

    /// Parses and validates a raw URL string, then adds it as a bookmark.
    pub fn add_from_input(
        &mut self,
        raw_url: &str,
        title: Option<&str>,
        folder: Option<&str>,
    ) -> Result<&Bookmark, BookmarkError> {
        let url = ValidatedUrl::parse(raw_url)?;
        self.add(url, title, folder)
    }

    /// Looks up a bookmark by its identifier.
    pub fn get(&self, id: BookmarkId) -> Option<&Bookmark> {
        self.bookmarks.iter().find(|bookmark| bookmark.id == id)
    }

    /// Finds a bookmark matching the normalized URL.
    pub fn find_by_url(&self, url: &ValidatedUrl) -> Option<&Bookmark> {
        self.bookmarks
            .iter()
            .find(|bookmark| bookmark.url.as_str() == url.as_str())
    }

    /// Returns `true` if the normalized URL is currently bookmarked.
    pub fn is_bookmarked(&self, url: &ValidatedUrl) -> bool {
        self.find_by_url(url).is_some()
    }

    /// Renames an existing bookmark after sanitizing the new title.
    pub fn rename(&mut self, id: BookmarkId, new_title: &str) -> Result<(), BookmarkError> {
        let sanitized = sanitize_single_line(new_title, MAX_TITLE_BYTES);
        if sanitized.is_empty() {
            return Err(BookmarkError::EmptyTitle);
        }

        let bookmark = self
            .bookmarks
            .iter_mut()
            .find(|bookmark| bookmark.id == id)
            .ok_or(BookmarkError::BookmarkNotFound(id))?;
        bookmark.title = sanitized;
        Ok(())
    }

    /// Moves an existing bookmark into a sanitized folder or unfiled (`None`).
    pub fn move_to_folder(
        &mut self,
        id: BookmarkId,
        folder: Option<&str>,
    ) -> Result<(), BookmarkError> {
        let sanitized_folder = sanitize_optional_folder(folder)?;
        let bookmark = self
            .bookmarks
            .iter_mut()
            .find(|bookmark| bookmark.id == id)
            .ok_or(BookmarkError::BookmarkNotFound(id))?;
        bookmark.folder = sanitized_folder;
        Ok(())
    }

    /// Removes and returns the bookmark with the given identifier.
    pub fn remove(&mut self, id: BookmarkId) -> Result<Bookmark, BookmarkError> {
        let idx = self
            .bookmarks
            .iter()
            .position(|bookmark| bookmark.id == id)
            .ok_or(BookmarkError::BookmarkNotFound(id))?;
        Ok(self.bookmarks.remove(idx))
    }

    /// Removes and returns the bookmark matching `url`, if present.
    pub fn remove_by_url(&mut self, url: &ValidatedUrl) -> Option<Bookmark> {
        let idx = self
            .bookmarks
            .iter()
            .position(|bookmark| bookmark.url.as_str() == url.as_str())?;
        Some(self.bookmarks.remove(idx))
    }

    /// Lists bookmarks in the given folder (`None` returns unfiled bookmarks).
    pub fn list_in_folder(&self, folder: Option<&str>) -> Vec<&Bookmark> {
        match folder {
            None => self
                .bookmarks
                .iter()
                .filter(|bookmark| bookmark.folder.is_none())
                .collect(),
            Some(raw) => {
                let target = sanitize_single_line(raw, MAX_FOLDER_BYTES);
                if target.is_empty() {
                    return Vec::new();
                }
                self.bookmarks
                    .iter()
                    .filter(|bookmark| bookmark.folder.as_deref() == Some(target.as_str()))
                    .collect()
            }
        }
    }

    /// Returns a sorted list of distinct non-empty folder names currently in use.
    pub fn folders(&self) -> Vec<&str> {
        let unique: BTreeSet<&str> = self
            .bookmarks
            .iter()
            .filter_map(|bookmark| bookmark.folder.as_deref())
            .collect();
        unique.into_iter().collect()
    }

    /// Searches bookmarks case-insensitively across title, URL, and folder name.
    pub fn search(&self, query: &str) -> Result<Vec<&Bookmark>, BookmarkError> {
        if query.len() > MAX_QUERY_BYTES {
            return Err(BookmarkError::QueryTooLong {
                len: query.len(),
                max: MAX_QUERY_BYTES,
            });
        }
        if query.chars().any(char::is_control) {
            return Err(BookmarkError::ControlCharacterInQuery);
        }

        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(Vec::new());
        }

        let matches = self
            .bookmarks
            .iter()
            .filter(|bookmark| {
                bookmark.title.to_lowercase().contains(&needle)
                    || bookmark.url.as_str().to_lowercase().contains(&needle)
                    || matches!(
                        bookmark.folder.as_deref(),
                        Some(folder) if folder.to_lowercase().contains(&needle)
                    )
            })
            .collect();
        Ok(matches)
    }

    /// Removes all stored bookmarks.
    pub fn clear(&mut self) {
        self.bookmarks.clear();
    }
}

fn sanitize_optional_folder(folder: Option<&str>) -> Result<Option<String>, BookmarkError> {
    match folder {
        Some(raw) => {
            let sanitized = sanitize_single_line(raw, MAX_FOLDER_BYTES);
            if sanitized.is_empty() {
                Err(BookmarkError::EmptyFolder)
            } else {
                Ok(Some(sanitized))
            }
        }
        None => Ok(None),
    }
}

fn default_title_for_url(url: &ValidatedUrl) -> String {
    let raw = url.host().unwrap_or_else(|| url.as_str());
    truncate_utf8_bytes(raw, MAX_TITLE_BYTES).to_string()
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
    let trimmed = cleaned.trim();
    truncate_utf8_bytes(trimmed, max_bytes)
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

    #[test]
    fn bookmark_id_rejects_zero_and_formats() {
        assert_eq!(BookmarkId::new(0), None);
        let id = BookmarkId::new(42).unwrap();
        assert_eq!(id.get(), 42);
        assert_eq!(id.to_string(), "42");
    }

    #[test]
    fn with_capacity_rejects_zero() {
        assert_eq!(
            BookmarkManager::with_capacity(0).unwrap_err(),
            BookmarkError::MaxBookmarksZero
        );
    }

    #[test]
    fn adds_bookmark_with_default_and_sanitized_title() {
        let mut manager = BookmarkManager::new();
        let first = manager
            .add_from_input("https://example.com/docs", None, None)
            .unwrap()
            .clone();
        assert_eq!(first.title(), "example.com");
        assert_eq!(first.folder(), None);
        assert_eq!(manager.len(), 1);

        let second = manager
            .add_from_input(
                "https://rust-lang.org/",
                Some("  Rust\n\tLang\x00  "),
                Some("  Dev\tDocs "),
            )
            .unwrap()
            .clone();
        assert_eq!(second.title(), "Rust  Lang");
        assert_eq!(second.folder(), Some("Dev Docs"));
    }

    #[test]
    fn add_from_input_rejects_unsafe_schemes_and_invalid_urls() {
        let mut manager = BookmarkManager::new();
        assert!(matches!(
            manager.add_from_input("javascript:alert(1)", Some("XSS"), None),
            Err(BookmarkError::InvalidUrl(_))
        ));
        assert!(matches!(
            manager.add_from_input("data:text/html,<h1>hi</h1>", None, None),
            Err(BookmarkError::InvalidUrl(_))
        ));
        assert!(matches!(
            manager.add_from_input("not a url", None, None),
            Err(BookmarkError::InvalidUrl(_))
        ));
        assert!(manager.is_empty());
    }

    #[test]
    fn rejects_duplicate_urls_after_normalization() {
        let mut manager = BookmarkManager::new();
        let url = ValidatedUrl::parse("https://example.com/path").unwrap();
        manager.add(url.clone(), Some("Example"), None).unwrap();

        let err = manager
            .add_from_input("HTTPS://Example.COM:443/path", Some("Duplicate"), None)
            .unwrap_err();
        assert_eq!(
            err,
            BookmarkError::DuplicateUrl("https://example.com/path".to_string())
        );
        assert!(manager.is_bookmarked(&url));
        assert_eq!(manager.len(), 1);
    }

    #[test]
    fn enforces_capacity_limit() {
        let mut manager = BookmarkManager::with_capacity(2).unwrap();
        manager
            .add_from_input("https://one.example/", None, None)
            .unwrap();
        manager
            .add_from_input("https://two.example/", None, None)
            .unwrap();

        let err = manager
            .add_from_input("https://three.example/", None, None)
            .unwrap_err();
        assert_eq!(err, BookmarkError::CapacityExceeded { max: 2 });
        assert_eq!(manager.len(), 2);
    }

    #[test]
    fn sanitizes_and_truncates_utf8_titles_and_folders_safely() {
        let mut manager = BookmarkManager::new();
        let long_title = "🦀".repeat(100);
        let long_folder = "é".repeat(100);

        let entry = manager
            .add_from_input(
                "https://example.com/",
                Some(&long_title),
                Some(&long_folder),
            )
            .unwrap()
            .clone();

        assert!(entry.title().len() <= MAX_TITLE_BYTES);
        assert!(entry.title().is_char_boundary(entry.title().len()));
        assert_eq!(entry.title().chars().count(), MAX_TITLE_BYTES / 4);

        let folder = entry.folder().unwrap();
        assert!(folder.len() <= MAX_FOLDER_BYTES);
        assert!(folder.is_char_boundary(folder.len()));
        assert_eq!(folder.chars().count(), MAX_FOLDER_BYTES / 2);
    }

    #[test]
    fn rejects_empty_folder_and_empty_rename_title() {
        let mut manager = BookmarkManager::new();
        assert_eq!(
            manager
                .add_from_input("https://example.com/", Some("Title"), Some(" \n\x07 "))
                .unwrap_err(),
            BookmarkError::EmptyFolder
        );

        let id = manager
            .add_from_input("https://example.com/", Some("Title"), None)
            .unwrap()
            .id();
        assert_eq!(
            manager.rename(id, "  \t\x00  ").unwrap_err(),
            BookmarkError::EmptyTitle
        );
        assert_eq!(
            manager.move_to_folder(id, Some("   ")).unwrap_err(),
            BookmarkError::EmptyFolder
        );
    }

    #[test]
    fn renames_moves_and_removes_bookmarks() {
        let mut manager = BookmarkManager::new();
        let id = manager
            .add_from_input("https://example.com/", Some("Old"), Some("Reading"))
            .unwrap()
            .id();

        manager.rename(id, "New Title").unwrap();
        manager.move_to_folder(id, None).unwrap();

        let updated = manager.get(id).unwrap();
        assert_eq!(updated.title(), "New Title");
        assert_eq!(updated.folder(), None);

        let removed = manager.remove(id).unwrap();
        assert_eq!(removed.id(), id);
        assert!(manager.is_empty());
        assert_eq!(
            manager.remove(id).unwrap_err(),
            BookmarkError::BookmarkNotFound(id)
        );

        let url = ValidatedUrl::parse("https://another.example/").unwrap();
        manager.add(url.clone(), None, None).unwrap();
        assert!(manager.remove_by_url(&url).is_some());
        assert!(manager.remove_by_url(&url).is_none());
    }

    #[test]
    fn lists_folders_and_bookmarks_in_folder() {
        let mut manager = BookmarkManager::new();
        manager
            .add_from_input("https://a.example/", Some("A"), Some("Zebra"))
            .unwrap();
        manager
            .add_from_input("https://b.example/", Some("B"), Some("Alpha"))
            .unwrap();
        manager
            .add_from_input("https://c.example/", Some("C"), Some("Alpha"))
            .unwrap();
        manager
            .add_from_input("https://d.example/", Some("D"), None)
            .unwrap();

        assert_eq!(manager.folders(), vec!["Alpha", "Zebra"]);
        assert_eq!(manager.list_in_folder(Some("Alpha")).len(), 2);
        assert_eq!(manager.list_in_folder(Some("Zebra")).len(), 1);
        assert_eq!(manager.list_in_folder(None).len(), 1);
        assert!(manager.list_in_folder(Some("   ")).is_empty());
    }

    #[test]
    fn searches_case_insensitively_across_title_url_and_folder() {
        let mut manager = BookmarkManager::new();
        manager
            .add_from_input(
                "https://doc.rust-lang.org/book/",
                Some("The Book"),
                Some("Rust"),
            )
            .unwrap();
        manager
            .add_from_input("https://servo.org/", Some("Servo Engine"), Some("Browsers"))
            .unwrap();

        assert!(manager.search("   ").unwrap().is_empty());
        assert_eq!(manager.search("RUST").unwrap().len(), 1);
        assert_eq!(manager.search("servo.org").unwrap().len(), 1);
        assert_eq!(manager.search("browsers").unwrap().len(), 1);
    }

    #[test]
    fn search_rejects_control_characters_and_oversized_queries() {
        let manager = BookmarkManager::new();
        assert_eq!(
            manager.search("rust\nlang").unwrap_err(),
            BookmarkError::ControlCharacterInQuery
        );

        let oversized = "a".repeat(MAX_QUERY_BYTES + 1);
        assert_eq!(
            manager.search(&oversized).unwrap_err(),
            BookmarkError::QueryTooLong {
                len: MAX_QUERY_BYTES + 1,
                max: MAX_QUERY_BYTES,
            }
        );
    }

    #[test]
    fn clear_removes_all_bookmarks_and_allows_readding() {
        let mut manager = BookmarkManager::new();
        manager
            .add_from_input("https://example.com/", Some("Example"), Some("General"))
            .unwrap();
        manager.clear();
        assert!(manager.is_empty());
        assert!(manager.folders().is_empty());

        manager
            .add_from_input("https://example.com/", Some("Example"), None)
            .unwrap();
        assert_eq!(manager.len(), 1);
    }
}
