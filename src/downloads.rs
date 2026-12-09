//! Bounded in-memory download management for Phase 1 browser shell state.

use std::fmt;

use crate::navigation::{resolve_address_input, AddressBarAction, ValidatedUrl};

/// Default maximum number of tracked downloads.
pub const DEFAULT_MAX_DOWNLOADS: usize = 256;

/// Default maximum permitted size for a single download (4 GiB).
pub const DEFAULT_MAX_DOWNLOAD_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Maximum UTF-8 byte length of a sanitized download filename.
pub const MAX_FILENAME_BYTES: usize = 128;

/// Maximum UTF-8 byte length of a sanitized download failure reason.
pub const MAX_ERROR_REASON_BYTES: usize = 256;

const FALLBACK_FILENAME: &str = "download";

/// Non-zero opaque identifier assigned to a download within a [`DownloadManager`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DownloadId(u64);

impl DownloadId {
    /// Creates a [`DownloadId`] if `raw` is non-zero.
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

impl fmt::Display for DownloadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Lifecycle state of a download item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadState {
    Pending {
        total_bytes: Option<u64>,
    },
    InProgress {
        received_bytes: u64,
        total_bytes: Option<u64>,
    },
    Paused {
        received_bytes: u64,
        total_bytes: Option<u64>,
    },
    Completed {
        total_bytes: u64,
    },
    Failed {
        received_bytes: u64,
        reason: String,
    },
    Cancelled {
        received_bytes: u64,
    },
}

impl DownloadState {
    /// Returns `true` if the download has reached a terminal state.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Completed { .. } | Self::Failed { .. } | Self::Cancelled { .. }
        )
    }

    /// Returns `true` if the download has not finished, failed, or been cancelled.
    pub fn is_active(&self) -> bool {
        !self.is_terminal()
    }

    /// Returns the number of bytes received so far.
    pub fn received_bytes(&self) -> u64 {
        match self {
            Self::Pending { .. } => 0,
            Self::InProgress { received_bytes, .. }
            | Self::Paused { received_bytes, .. }
            | Self::Failed { received_bytes, .. }
            | Self::Cancelled { received_bytes } => *received_bytes,
            Self::Completed { total_bytes } => *total_bytes,
        }
    }

    /// Returns completion percentage (`0..=100`) when total size is known.
    pub fn progress_percent(&self) -> Option<u8> {
        match self {
            Self::Completed { .. } => Some(100),
            Self::Pending {
                total_bytes: Some(_),
            } => Some(0),
            Self::InProgress {
                received_bytes,
                total_bytes: Some(total),
            }
            | Self::Paused {
                received_bytes,
                total_bytes: Some(total),
            } => {
                if *total == 0 {
                    Some(100)
                } else {
                    let pct = (u128::from(*received_bytes) * 100) / u128::from(*total);
                    Some(pct.min(100) as u8)
                }
            }
            _ => None,
        }
    }
}

/// Errors produced by [`DownloadManager`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    MaxDownloadsZero,
    MaxDownloadBytesZero,
    CapacityExceeded {
        max: usize,
    },
    DownloadNotFound(DownloadId),
    InvalidUrl,
    UnsupportedScheme,
    TotalBytesExceedsLimit {
        total: u64,
        max: u64,
    },
    ReceivedExceedsTotal {
        received: u64,
        total: u64,
    },
    InvalidStateTransition {
        id: DownloadId,
        action: &'static str,
    },
    EmptyErrorReason,
    IdExhausted,
}

impl fmt::Display for DownloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaxDownloadsZero => write!(f, "max_downloads must be greater than zero"),
            Self::MaxDownloadBytesZero => write!(f, "max_download_bytes must be non-zero"),
            Self::CapacityExceeded { max } => write!(f, "download list is full (max {max})"),
            Self::DownloadNotFound(id) => write!(f, "download {id} not found"),
            Self::InvalidUrl => write!(f, "invalid download URL"),
            Self::UnsupportedScheme => {
                write!(f, "only http and https URLs are supported for downloads")
            }
            Self::TotalBytesExceedsLimit { total, max } => {
                write!(
                    f,
                    "download size {total} bytes exceeds limit of {max} bytes"
                )
            }
            Self::ReceivedExceedsTotal { received, total } => {
                write!(
                    f,
                    "received {received} bytes exceeds declared total of {total} bytes"
                )
            }
            Self::InvalidStateTransition { id, action } => {
                write!(
                    f,
                    "cannot perform '{action}' on download {id} in current state"
                )
            }
            Self::EmptyErrorReason => write!(f, "download failure reason must not be empty"),
            Self::IdExhausted => write!(f, "download identifier space exhausted"),
        }
    }
}

impl std::error::Error for DownloadError {}

/// Metadata and lifecycle state for a single download entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    id: DownloadId,
    url: ValidatedUrl,
    filename: String,
    state: DownloadState,
    is_private: bool,
}

impl Download {
    pub fn id(&self) -> DownloadId {
        self.id
    }

    pub fn url(&self) -> &ValidatedUrl {
        &self.url
    }

    pub fn filename(&self) -> &str {
        &self.filename
    }

    pub fn state(&self) -> &DownloadState {
        &self.state
    }

    pub fn is_private(&self) -> bool {
        self.is_private
    }
}

/// Bounded in-memory manager for browser downloads.
#[derive(Debug, Clone)]
pub struct DownloadManager {
    downloads: Vec<Download>,
    next_download_id: u64,
    max_downloads: usize,
    max_download_bytes: u64,
}

impl Default for DownloadManager {
    fn default() -> Self {
        Self {
            downloads: Vec::new(),
            next_download_id: 1,
            max_downloads: DEFAULT_MAX_DOWNLOADS,
            max_download_bytes: DEFAULT_MAX_DOWNLOAD_BYTES,
        }
    }
}

impl DownloadManager {
    /// Creates an empty download manager with default capacity and byte limits.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty download manager with explicit non-zero limits.
    pub fn with_limits(
        max_downloads: usize,
        max_download_bytes: u64,
    ) -> Result<Self, DownloadError> {
        if max_downloads == 0 {
            return Err(DownloadError::MaxDownloadsZero);
        }
        if max_download_bytes == 0 {
            return Err(DownloadError::MaxDownloadBytesZero);
        }
        Ok(Self {
            downloads: Vec::new(),
            next_download_id: 1,
            max_downloads,
            max_download_bytes,
        })
    }

    pub fn max_downloads(&self) -> usize {
        self.max_downloads
    }

    pub fn max_download_bytes(&self) -> u64 {
        self.max_download_bytes
    }

    pub fn len(&self) -> usize {
        self.downloads.len()
    }

    pub fn is_empty(&self) -> bool {
        self.downloads.is_empty()
    }

    pub fn downloads(&self) -> &[Download] {
        &self.downloads
    }

    pub fn get(&self, id: DownloadId) -> Option<&Download> {
        self.downloads.iter().find(|download| download.id == id)
    }

    /// Parses and validates a raw URL string, then registers a new download.
    pub fn start_from_input(
        &mut self,
        raw_url: &str,
        suggested_filename: Option<&str>,
        total_bytes: Option<u64>,
        is_private: bool,
    ) -> Result<&Download, DownloadError> {
        let url = match resolve_address_input(raw_url) {
            Ok(AddressBarAction::Navigate(url)) => url,
            Ok(AddressBarAction::Search(_)) | Err(_) => return Err(DownloadError::InvalidUrl),
        };
        self.start(url, suggested_filename, total_bytes, is_private)
    }

    /// Registers a new download for a pre-validated `http` or `https` URL.
    pub fn start(
        &mut self,
        url: ValidatedUrl,
        suggested_filename: Option<&str>,
        total_bytes: Option<u64>,
        is_private: bool,
    ) -> Result<&Download, DownloadError> {
        if self.downloads.len() >= self.max_downloads {
            return Err(DownloadError::CapacityExceeded {
                max: self.max_downloads,
            });
        }

        let url_str = url.as_str();
        if !url_str.starts_with("http://") && !url_str.starts_with("https://") {
            return Err(DownloadError::UnsupportedScheme);
        }

        if let Some(total) = total_bytes {
            if total > self.max_download_bytes {
                return Err(DownloadError::TotalBytesExceedsLimit {
                    total,
                    max: self.max_download_bytes,
                });
            }
        }

        let base_filename = suggested_filename
            .and_then(try_sanitize_filename)
            .or_else(|| filename_from_url(&url).and_then(|name| try_sanitize_filename(&name)))
            .unwrap_or_else(|| FALLBACK_FILENAME.to_string());
        let filename = self.deduplicate_filename(&base_filename);

        let id = DownloadId::new(self.next_download_id).ok_or(DownloadError::IdExhausted)?;
        self.next_download_id = self.next_download_id.checked_add(1).unwrap_or(0);

        let idx = self.downloads.len();
        self.downloads.push(Download {
            id,
            url,
            filename,
            state: DownloadState::Pending { total_bytes },
            is_private,
        });

        Ok(&self.downloads[idx])
    }

    /// Transitions a `Pending` download to `InProgress`, optionally updating known total size.
    pub fn begin_transfer(
        &mut self,
        id: DownloadId,
        total_bytes: Option<u64>,
    ) -> Result<(), DownloadError> {
        if let Some(total) = total_bytes {
            if total > self.max_download_bytes {
                return Err(DownloadError::TotalBytesExceedsLimit {
                    total,
                    max: self.max_download_bytes,
                });
            }
        }

        let download = self.download_mut(id)?;
        match download.state {
            DownloadState::Pending {
                total_bytes: existing_total,
            } => {
                download.state = DownloadState::InProgress {
                    received_bytes: 0,
                    total_bytes: total_bytes.or(existing_total),
                };
                Ok(())
            }
            _ => Err(DownloadError::InvalidStateTransition {
                id,
                action: "begin_transfer",
            }),
        }
    }

    /// Updates received byte count for a `Pending` or `InProgress` download.
    pub fn record_progress(
        &mut self,
        id: DownloadId,
        received_bytes: u64,
    ) -> Result<(), DownloadError> {
        if received_bytes > self.max_download_bytes {
            return Err(DownloadError::TotalBytesExceedsLimit {
                total: received_bytes,
                max: self.max_download_bytes,
            });
        }

        let download = self.download_mut(id)?;
        match download.state {
            DownloadState::Pending { total_bytes }
            | DownloadState::InProgress { total_bytes, .. } => {
                if let Some(total) = total_bytes {
                    if received_bytes > total {
                        return Err(DownloadError::ReceivedExceedsTotal {
                            received: received_bytes,
                            total,
                        });
                    }
                }
                download.state = DownloadState::InProgress {
                    received_bytes,
                    total_bytes,
                };
                Ok(())
            }
            _ => Err(DownloadError::InvalidStateTransition {
                id,
                action: "record_progress",
            }),
        }
    }

    /// Pauses an active `InProgress` download.
    pub fn pause(&mut self, id: DownloadId) -> Result<(), DownloadError> {
        let download = self.download_mut(id)?;
        match download.state {
            DownloadState::InProgress {
                received_bytes,
                total_bytes,
            } => {
                download.state = DownloadState::Paused {
                    received_bytes,
                    total_bytes,
                };
                Ok(())
            }
            _ => Err(DownloadError::InvalidStateTransition {
                id,
                action: "pause",
            }),
        }
    }

    /// Resumes a `Paused` download back to `InProgress`.
    pub fn resume(&mut self, id: DownloadId) -> Result<(), DownloadError> {
        let download = self.download_mut(id)?;
        match download.state {
            DownloadState::Paused {
                received_bytes,
                total_bytes,
            } => {
                download.state = DownloadState::InProgress {
                    received_bytes,
                    total_bytes,
                };
                Ok(())
            }
            _ => Err(DownloadError::InvalidStateTransition {
                id,
                action: "resume",
            }),
        }
    }

    /// Marks a download as completed when all expected bytes have been received.
    pub fn complete(&mut self, id: DownloadId) -> Result<(), DownloadError> {
        let download = self.download_mut(id)?;
        match download.state {
            DownloadState::Pending {
                total_bytes: None | Some(0),
            } => {
                download.state = DownloadState::Completed { total_bytes: 0 };
                Ok(())
            }
            DownloadState::InProgress {
                received_bytes,
                total_bytes,
            }
            | DownloadState::Paused {
                received_bytes,
                total_bytes,
            } => match total_bytes {
                Some(total) if received_bytes != total => {
                    Err(DownloadError::InvalidStateTransition {
                        id,
                        action: "complete",
                    })
                }
                Some(total) => {
                    download.state = DownloadState::Completed { total_bytes: total };
                    Ok(())
                }
                None => {
                    download.state = DownloadState::Completed {
                        total_bytes: received_bytes,
                    };
                    Ok(())
                }
            },
            _ => Err(DownloadError::InvalidStateTransition {
                id,
                action: "complete",
            }),
        }
    }

    /// Marks an active download as failed with a sanitized single-line error reason.
    pub fn fail(&mut self, id: DownloadId, reason: &str) -> Result<(), DownloadError> {
        let sanitized_reason = sanitize_single_line(reason, MAX_ERROR_REASON_BYTES);
        if sanitized_reason.is_empty() {
            return Err(DownloadError::EmptyErrorReason);
        }

        let download = self.download_mut(id)?;
        let received_bytes = match download.state {
            DownloadState::Pending { .. } => 0,
            DownloadState::InProgress { received_bytes, .. }
            | DownloadState::Paused { received_bytes, .. } => received_bytes,
            _ => {
                return Err(DownloadError::InvalidStateTransition { id, action: "fail" });
            }
        };

        download.state = DownloadState::Failed {
            received_bytes,
            reason: sanitized_reason,
        };
        Ok(())
    }

    /// Cancels an active download.
    pub fn cancel(&mut self, id: DownloadId) -> Result<(), DownloadError> {
        let download = self.download_mut(id)?;
        let received_bytes = match download.state {
            DownloadState::Pending { .. } => 0,
            DownloadState::InProgress { received_bytes, .. }
            | DownloadState::Paused { received_bytes, .. } => received_bytes,
            _ => {
                return Err(DownloadError::InvalidStateTransition {
                    id,
                    action: "cancel",
                });
            }
        };

        download.state = DownloadState::Cancelled { received_bytes };
        Ok(())
    }

    /// Removes a download entry regardless of state.
    pub fn remove(&mut self, id: DownloadId) -> Result<Download, DownloadError> {
        let pos = self
            .downloads
            .iter()
            .position(|download| download.id == id)
            .ok_or(DownloadError::DownloadNotFound(id))?;
        Ok(self.downloads.remove(pos))
    }

    /// Removes all terminal (`Completed`, `Failed`, `Cancelled`) downloads and returns how many were removed.
    pub fn clear_completed(&mut self) -> usize {
        let before = self.downloads.len();
        self.downloads
            .retain(|download| !download.state.is_terminal());
        before - self.downloads.len()
    }

    /// Removes all private-session downloads and returns how many were removed.
    pub fn clear_private(&mut self) -> usize {
        let before = self.downloads.len();
        self.downloads.retain(|download| !download.is_private);
        before - self.downloads.len()
    }

    fn download_mut(&mut self, id: DownloadId) -> Result<&mut Download, DownloadError> {
        self.downloads
            .iter_mut()
            .find(|download| download.id == id)
            .ok_or(DownloadError::DownloadNotFound(id))
    }

    fn filename_exists(&self, candidate: &str) -> bool {
        self.downloads
            .iter()
            .any(|download| download.filename == candidate)
    }

    fn deduplicate_filename(&self, candidate: &str) -> String {
        if !self.filename_exists(candidate) {
            return candidate.to_string();
        }

        let (stem, ext) = split_filename_extension(candidate);
        for index in 1..=self.downloads.len() + 1 {
            let suffix = format!(" ({index})");
            let stem_budget = MAX_FILENAME_BYTES.saturating_sub(suffix.len() + ext.len());
            let trimmed_stem = truncate_utf8_bytes(stem, stem_budget).trim_end_matches(['.', ' ']);
            let formatted = if trimmed_stem.is_empty() {
                format!("{FALLBACK_FILENAME}{suffix}{ext}")
            } else {
                format!("{trimmed_stem}{suffix}{ext}")
            };
            let bounded = truncate_filename(&formatted, MAX_FILENAME_BYTES);
            if !self.filename_exists(&bounded) {
                return bounded;
            }
        }

        truncate_filename(candidate, MAX_FILENAME_BYTES)
    }
}

fn filename_from_url(url: &ValidatedUrl) -> Option<String> {
    let without_query = url.as_str().split(['?', '#']).next()?;
    let (_, after_scheme) = without_query.split_once("://")?;
    let (_, path) = after_scheme.split_once('/')?;
    path.split('/')
        .rfind(|segment| !segment.is_empty())
        .map(str::to_string)
}

fn try_sanitize_filename(raw: &str) -> Option<String> {
    let basename = raw
        .split(['/', '\\'])
        .rfind(|segment| !segment.is_empty())
        .unwrap_or("");

    let cleaned: String = basename
        .chars()
        .filter(|&ch| !ch.is_control() && !is_bidi_control(ch))
        .map(|ch| {
            if matches!(ch, ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                ch
            }
        })
        .collect();

    let trimmed = cleaned.trim_matches(|ch: char| ch.is_whitespace() || ch == '.');
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return None;
    }

    let safe_reserved = prefix_if_windows_reserved(trimmed);
    let truncated = truncate_filename(&safe_reserved, MAX_FILENAME_BYTES);
    let final_name = prefix_if_windows_reserved(&truncated);
    Some(truncate_filename(&final_name, MAX_FILENAME_BYTES))
}

fn is_bidi_control(ch: char) -> bool {
    matches!(
        ch,
        '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

fn prefix_if_windows_reserved(name: &str) -> String {
    let first_part = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    if is_windows_reserved_stem(first_part) {
        format!("_{name}")
    } else {
        name.to_string()
    }
}

fn is_windows_reserved_stem(stem: &str) -> bool {
    matches!(
        stem.to_ascii_lowercase().as_str(),
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

fn split_filename_extension(name: &str) -> (&str, &str) {
    if let Some(dot_idx) = name.rfind('.') {
        let ext = &name[dot_idx..];
        if dot_idx > 0 && ext.len() <= 16 {
            return (&name[..dot_idx], ext);
        }
    }
    (name, "")
}

fn truncate_filename(name: &str, max_bytes: usize) -> String {
    if name.len() <= max_bytes {
        return name.to_string();
    }

    let (stem, ext) = split_filename_extension(name);
    if !ext.is_empty() && ext.len() < max_bytes {
        let stem_budget = max_bytes - ext.len();
        let trimmed_stem = truncate_utf8_bytes(stem, stem_budget).trim_end_matches(['.', ' ']);
        if !trimmed_stem.is_empty() {
            return format!("{trimmed_stem}{ext}");
        }
    }

    let truncated = truncate_utf8_bytes(name, max_bytes).trim_end_matches(['.', ' ']);
    if truncated.is_empty() {
        truncate_utf8_bytes(FALLBACK_FILENAME, max_bytes).to_string()
    } else {
        truncated.to_string()
    }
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
    fn download_id_rejects_zero_and_formats() {
        assert_eq!(DownloadId::new(0), None);
        let id = DownloadId::new(42).unwrap();
        assert_eq!(id.get(), 42);
        assert_eq!(id.to_string(), "42");
    }

    #[test]
    fn rejects_zero_limits() {
        assert_eq!(
            DownloadManager::with_limits(0, 1024).unwrap_err(),
            DownloadError::MaxDownloadsZero
        );
        assert_eq!(
            DownloadManager::with_limits(8, 0).unwrap_err(),
            DownloadError::MaxDownloadBytesZero
        );
    }

    #[test]
    fn validates_urls_and_rejects_search_or_unsupported_scheme() {
        let mut manager = DownloadManager::new();

        assert_eq!(
            manager.start_from_input("rust browser", None, None, false),
            Err(DownloadError::InvalidUrl)
        );
        assert_eq!(
            manager.start_from_input("javascript:alert(1)", None, None, false),
            Err(DownloadError::InvalidUrl)
        );
        assert_eq!(
            manager.start_from_input("about:blank", None, None, false),
            Err(DownloadError::UnsupportedScheme)
        );

        let entry = manager
            .start_from_input(
                "example.com/releases/app.tar.gz?v=1",
                None,
                Some(512),
                false,
            )
            .expect("valid host/path input should resolve to https URL");
        assert_eq!(
            entry.url().as_str(),
            "https://example.com/releases/app.tar.gz?v=1"
        );
        assert_eq!(entry.filename(), "app.tar.gz");
        assert_eq!(
            entry.state(),
            &DownloadState::Pending {
                total_bytes: Some(512)
            }
        );
        assert_eq!(entry.state().progress_percent(), Some(0));
    }

    #[test]
    fn enforces_capacity_and_byte_limits() {
        let mut manager = DownloadManager::with_limits(1, 100).unwrap();

        assert_eq!(
            manager.start_from_input("https://example.com/big.bin", None, Some(101), false),
            Err(DownloadError::TotalBytesExceedsLimit {
                total: 101,
                max: 100,
            })
        );

        let id = manager
            .start_from_input("https://example.com/ok.bin", None, None, false)
            .unwrap()
            .id();

        assert_eq!(
            manager.start_from_input("https://example.com/second.bin", None, None, false),
            Err(DownloadError::CapacityExceeded { max: 1 })
        );

        assert_eq!(
            manager.begin_transfer(id, Some(150)),
            Err(DownloadError::TotalBytesExceedsLimit {
                total: 150,
                max: 100,
            })
        );
        manager.begin_transfer(id, Some(80)).unwrap();

        assert_eq!(
            manager.record_progress(id, 101),
            Err(DownloadError::TotalBytesExceedsLimit {
                total: 101,
                max: 100,
            })
        );
        assert_eq!(
            manager.record_progress(id, 81),
            Err(DownloadError::ReceivedExceedsTotal {
                received: 81,
                total: 80,
            })
        );
    }

    #[test]
    fn lifecycle_transitions_and_progress_calculation() {
        let mut manager = DownloadManager::new();
        let id = manager
            .start_from_input("https://example.com/installer.msi", None, Some(1000), false)
            .unwrap()
            .id();

        assert!(manager.get(id).unwrap().state().is_active());
        assert_eq!(
            manager.pause(id),
            Err(DownloadError::InvalidStateTransition {
                id,
                action: "pause",
            })
        );
        assert_eq!(
            manager.complete(id),
            Err(DownloadError::InvalidStateTransition {
                id,
                action: "complete",
            })
        );

        manager.begin_transfer(id, None).unwrap();
        manager.record_progress(id, 250).unwrap();
        assert_eq!(
            manager.get(id).unwrap().state().progress_percent(),
            Some(25)
        );
        assert_eq!(manager.get(id).unwrap().state().received_bytes(), 250);

        manager.pause(id).unwrap();
        assert_eq!(
            manager.record_progress(id, 500),
            Err(DownloadError::InvalidStateTransition {
                id,
                action: "record_progress",
            })
        );

        manager.resume(id).unwrap();
        manager.record_progress(id, 1000).unwrap();
        manager.complete(id).unwrap();

        let done = manager.get(id).unwrap();
        assert!(done.state().is_terminal());
        assert_eq!(done.state().progress_percent(), Some(100));
        assert_eq!(done.state().received_bytes(), 1000);
        assert_eq!(
            manager.cancel(id),
            Err(DownloadError::InvalidStateTransition {
                id,
                action: "cancel",
            })
        );
    }

    #[test]
    fn complete_allows_zero_byte_pending_and_unknown_total() {
        let mut manager = DownloadManager::new();
        let empty_id = manager
            .start_from_input("https://example.com/empty.txt", None, Some(0), false)
            .unwrap()
            .id();
        manager.complete(empty_id).unwrap();
        assert_eq!(
            manager.get(empty_id).unwrap().state(),
            &DownloadState::Completed { total_bytes: 0 }
        );

        let stream_id = manager
            .start_from_input("https://example.com/stream.bin", None, None, false)
            .unwrap()
            .id();
        manager.record_progress(stream_id, 42).unwrap();
        assert_eq!(
            manager.get(stream_id).unwrap().state().progress_percent(),
            None
        );
        manager.complete(stream_id).unwrap();
        assert_eq!(
            manager.get(stream_id).unwrap().state(),
            &DownloadState::Completed { total_bytes: 42 }
        );
    }

    #[test]
    fn fail_sanitizes_reason_and_rejects_empty_reason() {
        let mut manager = DownloadManager::new();
        let id = manager
            .start_from_input("https://example.com/file.bin", None, None, false)
            .unwrap()
            .id();

        assert_eq!(
            manager.fail(id, " \n\t\x00 "),
            Err(DownloadError::EmptyErrorReason)
        );

        let long_reason = format!("TLS error:\n\x07 {}", "é".repeat(200));
        manager.fail(id, &long_reason).unwrap();
        match manager.get(id).unwrap().state() {
            DownloadState::Failed {
                received_bytes,
                reason,
            } => {
                assert_eq!(*received_bytes, 0);
                assert!(!reason.contains('\n'));
                assert!(!reason.contains('\x07'));
                assert!(reason.len() <= MAX_ERROR_REASON_BYTES);
            }
            other => panic!("expected Failed state, got {other:?}"),
        }
    }

    #[test]
    fn sanitizes_dangerous_and_long_filenames() {
        let mut manager = DownloadManager::new();

        let traversal = manager
            .start_from_input(
                "https://example.com/a",
                Some("../../../etc/passwd"),
                None,
                false,
            )
            .unwrap();
        assert_eq!(traversal.filename(), "passwd");

        let backslash = manager
            .start_from_input(
                "https://example.com/b",
                Some(r"C:\temp\..\evil.exe"),
                None,
                false,
            )
            .unwrap();
        assert_eq!(backslash.filename(), "evil.exe");

        let bidi = manager
            .start_from_input(
                "https://example.com/c",
                Some("\u{202E}fdp.exe"),
                None,
                false,
            )
            .unwrap();
        assert_eq!(bidi.filename(), "fdp.exe");

        let reserved_with_ext = manager
            .start_from_input("https://example.com/d", Some("CON.txt"), None, false)
            .unwrap();
        assert_eq!(reserved_with_ext.filename(), "_CON.txt");

        let reserved_spaced = manager
            .start_from_input("https://example.com/d2", Some("nul .txt"), None, false)
            .unwrap();
        assert_eq!(reserved_spaced.filename(), "_nul .txt");

        let reserved_bare = manager
            .start_from_input("https://example.com/e", Some("nul"), None, false)
            .unwrap();
        assert_eq!(reserved_bare.filename(), "_nul");

        let unsafe_chars = manager
            .start_from_input(
                "https://example.com/f",
                Some("a:b*c?d\"e<f>g|h.txt"),
                None,
                false,
            )
            .unwrap();
        assert_eq!(unsafe_chars.filename(), "a_b_c_d_e_f_g_h.txt");

        let fallback = manager
            .start_from_input("https://example.com/", Some("..."), None, false)
            .unwrap();
        assert_eq!(fallback.filename(), "download");

        let long_utf8 = format!("{}.txt", "🦀".repeat(50));
        let truncated = manager
            .start_from_input("https://example.com/g", Some(&long_utf8), None, false)
            .unwrap();
        assert!(truncated.filename().len() <= MAX_FILENAME_BYTES);
        assert!(truncated.filename().ends_with(".txt"));
    }

    #[test]
    fn deduplicates_colliding_filenames() {
        let mut manager = DownloadManager::new();

        let first = manager
            .start_from_input("https://example.com/report.pdf", None, None, false)
            .unwrap()
            .filename()
            .to_string();
        let second = manager
            .start_from_input("https://example.com/report.pdf", None, None, false)
            .unwrap()
            .filename()
            .to_string();
        let third = manager
            .start_from_input("https://example.com/report.pdf", None, None, false)
            .unwrap()
            .filename()
            .to_string();

        assert_eq!(first, "report.pdf");
        assert_eq!(second, "report (1).pdf");
        assert_eq!(third, "report (2).pdf");

        let max_stem = format!("{}.bin", "x".repeat(MAX_FILENAME_BYTES + 20));
        let long_a = manager
            .start_from_input("https://example.com/1", Some(&max_stem), None, false)
            .unwrap()
            .filename()
            .to_string();
        let long_b = manager
            .start_from_input("https://example.com/2", Some(&max_stem), None, false)
            .unwrap()
            .filename()
            .to_string();
        assert_ne!(long_a, long_b);
        assert!(long_a.len() <= MAX_FILENAME_BYTES);
        assert!(long_b.len() <= MAX_FILENAME_BYTES);
        assert!(long_b.ends_with(" (1).bin"));
    }

    #[test]
    fn clear_completed_clear_private_and_remove() {
        let mut manager = DownloadManager::new();

        let active_public = manager
            .start_from_input("https://example.com/active.zip", None, Some(10), false)
            .unwrap()
            .id();
        let done_public = manager
            .start_from_input("https://example.com/done.zip", None, Some(0), false)
            .unwrap()
            .id();
        let cancelled_private = manager
            .start_from_input("https://example.com/priv.zip", None, None, true)
            .unwrap()
            .id();
        let active_private = manager
            .start_from_input("https://example.com/priv2.zip", None, None, true)
            .unwrap()
            .id();

        manager.complete(done_public).unwrap();
        manager.cancel(cancelled_private).unwrap();

        assert_eq!(manager.clear_completed(), 2);
        assert!(manager.get(done_public).is_none());
        assert!(manager.get(cancelled_private).is_none());
        assert!(manager.get(active_private).is_some());

        assert_eq!(manager.clear_private(), 1);
        assert!(manager.get(active_private).is_none());
        assert_eq!(manager.len(), 1);

        let removed = manager.remove(active_public).unwrap();
        assert_eq!(removed.id(), active_public);
        assert!(manager.is_empty());
        assert_eq!(
            manager.remove(active_public),
            Err(DownloadError::DownloadNotFound(active_public))
        );
    }
}
