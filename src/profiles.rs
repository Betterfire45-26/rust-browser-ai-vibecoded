//! Bounded in-memory browser profiles, private sessions, user settings, and clear-data controls.

use std::error::Error;
use std::fmt;

use crate::downloads::DownloadManager;
use crate::history::HistoryManager;
use crate::navigation::{NavigationError, Scheme, ValidatedUrl};
use crate::tabs::TabManager;
use crate::zoom::{ZoomLevel, ZoomManager};

/// Default maximum number of persistent profiles retained in memory.
pub const DEFAULT_MAX_PROFILES: usize = 16;
/// Default maximum number of concurrent private sessions.
pub const DEFAULT_MAX_PRIVATE_SESSIONS: usize = 16;
/// Maximum UTF-8 byte length for a profile display name.
pub const MAX_PROFILE_NAME_BYTES: usize = 64;
/// Maximum ASCII byte length for a profile storage slug.
pub const MAX_PROFILE_SLUG_BYTES: usize = 64;
/// Maximum UTF-8 byte length for a search engine display name.
pub const MAX_SEARCH_ENGINE_NAME_BYTES: usize = 64;
/// Default display name for a newly initialized primary profile.
pub const DEFAULT_PROFILE_NAME: &str = "Default";
/// Default storage slug for a newly initialized primary profile.
pub const DEFAULT_PROFILE_SLUG: &str = "default";
/// Default search engine display name.
pub const DEFAULT_SEARCH_ENGINE_NAME: &str = "DuckDuckGo";
/// Default search engine query URL.
pub const DEFAULT_SEARCH_ENGINE_URL: &str = "https://duckduckgo.com/?q=";

/// Non-zero opaque identifier assigned to a persistent browser profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProfileId(u64);

impl ProfileId {
    /// Creates a [`ProfileId`] if `raw` is non-zero.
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

impl fmt::Display for ProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Non-zero opaque identifier assigned to an ephemeral private browsing session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PrivateSessionId(u64);

impl PrivateSessionId {
    /// Creates a [`PrivateSessionId`] if `raw` is non-zero.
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

impl fmt::Display for PrivateSessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Capacity bounds enforced by [`ProfileManager`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileLimits {
    pub max_profiles: usize,
    pub max_private_sessions: usize,
}

impl Default for ProfileLimits {
    fn default() -> Self {
        Self {
            max_profiles: DEFAULT_MAX_PROFILES,
            max_private_sessions: DEFAULT_MAX_PRIVATE_SESSIONS,
        }
    }
}

impl ProfileLimits {
    /// Creates validated non-zero profile and private-session limits.
    pub fn new(max_profiles: usize, max_private_sessions: usize) -> Result<Self, ProfileError> {
        if max_profiles == 0 {
            return Err(ProfileError::MaxProfilesZero);
        }
        if max_private_sessions == 0 {
            return Err(ProfileError::MaxPrivateSessionsZero);
        }
        Ok(Self {
            max_profiles,
            max_private_sessions,
        })
    }
}

/// Behavior applied when opening a browser profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartupBehavior {
    #[default]
    NewTabPage,
    Homepage,
    RestorePreviousSession,
}

/// Configured search engine for address-bar queries within a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchEngine {
    name: String,
    query_url: ValidatedUrl,
}

impl Default for SearchEngine {
    fn default() -> Self {
        let query_url =
            ValidatedUrl::parse(DEFAULT_SEARCH_ENGINE_URL).expect("default search URL is valid");
        Self {
            name: DEFAULT_SEARCH_ENGINE_NAME.to_string(),
            query_url,
        }
    }
}

impl SearchEngine {
    /// Creates a validated search engine from a display name and pre-validated `http`/`https` URL.
    pub fn new(name: &str, query_url: ValidatedUrl) -> Result<Self, ProfileError> {
        let sanitized_name = sanitize_single_line(name, MAX_SEARCH_ENGINE_NAME_BYTES);
        if sanitized_name.is_empty() {
            return Err(ProfileError::EmptySearchEngineName);
        }
        if !is_network_url(&query_url) {
            return Err(ProfileError::UnsupportedUrlScheme);
        }
        Ok(Self {
            name: sanitized_name,
            query_url,
        })
    }

    /// Parses `raw_url` and constructs a validated [`SearchEngine`].
    pub fn from_input(name: &str, raw_url: &str) -> Result<Self, ProfileError> {
        let query_url = ValidatedUrl::parse(raw_url)?;
        Self::new(name, query_url)
    }

    /// Validates invariants of this search engine configuration.
    pub fn validate(&self) -> Result<(), ProfileError> {
        let sanitized_name = sanitize_single_line(&self.name, MAX_SEARCH_ENGINE_NAME_BYTES);
        if sanitized_name.is_empty() || sanitized_name != self.name {
            return Err(ProfileError::EmptySearchEngineName);
        }
        if !is_network_url(&self.query_url) {
            return Err(ProfileError::UnsupportedUrlScheme);
        }
        Ok(())
    }

    /// Returns the sanitized search engine display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the validated `http` or `https` search query URL.
    pub fn query_url(&self) -> &ValidatedUrl {
        &self.query_url
    }
}

/// Categories of browsing state targeted by clear-data controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClearDataCategories {
    pub history: bool,
    pub downloads: bool,
    pub site_zoom_overrides: bool,
    pub cookies_and_storage: bool,
    pub cache: bool,
}

impl ClearDataCategories {
    /// No data categories selected.
    pub const NONE: Self = Self {
        history: false,
        downloads: false,
        site_zoom_overrides: false,
        cookies_and_storage: false,
        cache: false,
    };

    /// All supported data categories selected.
    pub const ALL: Self = Self {
        history: true,
        downloads: true,
        site_zoom_overrides: true,
        cookies_and_storage: true,
        cache: true,
    };

    /// Returns `true` when no clearable categories are selected.
    pub const fn is_empty(self) -> bool {
        !self.history
            && !self.downloads
            && !self.site_zoom_overrides
            && !self.cookies_and_storage
            && !self.cache
    }
}

/// Scope filter for a clear-data action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClearDataTimeframe {
    AllTime,
    Range { start_ms: u64, end_ms: u64 },
    Origin(ValidatedUrl),
}

/// Recorded clear-data action for a persistent profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClearDataRecord {
    pub profile_id: ProfileId,
    pub categories: ClearDataCategories,
    pub timeframe: ClearDataTimeframe,
    pub cleared_at_ms: u64,
}

/// Counts of entries removed across Phase 1 in-memory shell stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClearDataStats {
    pub history_removed: usize,
    pub downloads_removed: usize,
    pub site_zooms_removed: usize,
}

impl ClearDataRecord {
    /// Applies this clear-data request to the supplied in-memory shell managers.
    ///
    /// Cookie/storage and cache clearing are not yet backed by runtime stores and are
    /// represented as policy metadata only.
    pub fn apply_to_shell(
        &self,
        history: Option<&mut HistoryManager>,
        downloads: Option<&mut DownloadManager>,
        zoom: Option<&mut ZoomManager>,
    ) -> Result<ClearDataStats, ProfileError> {
        let mut stats = ClearDataStats::default();

        if self.categories.history {
            if let Some(history_mgr) = history {
                stats.history_removed = match &self.timeframe {
                    ClearDataTimeframe::AllTime => history_mgr.clear_all(),
                    ClearDataTimeframe::Range { start_ms, end_ms } => history_mgr
                        .clear_range(*start_ms, *end_ms)
                        .map_err(|_| ProfileError::InvalidTimeRange {
                            start_ms: *start_ms,
                            end_ms: *end_ms,
                        })?,
                    ClearDataTimeframe::Origin(url) => history_mgr.delete_by_origin(url),
                };
            }
        }

        if self.categories.downloads {
            if let Some(download_mgr) = downloads {
                if matches!(self.timeframe, ClearDataTimeframe::AllTime) {
                    stats.downloads_removed = download_mgr.clear_completed();
                }
            }
        }

        if self.categories.site_zoom_overrides {
            if let Some(zoom_mgr) = zoom {
                stats.site_zooms_removed = match &self.timeframe {
                    ClearDataTimeframe::AllTime => zoom_mgr.clear_site_zooms(),
                    ClearDataTimeframe::Origin(url) => match url.host() {
                        Some(host) => usize::from(zoom_mgr.remove_site_zoom(host).unwrap_or(false)),
                        None => 0,
                    },
                    ClearDataTimeframe::Range { .. } => 0,
                };
            }
        }

        Ok(stats)
    }
}

/// Counts of ephemeral state removed when closing private browsing sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PrivateCleanupStats {
    pub sessions_closed: usize,
    pub tabs_closed: usize,
    pub downloads_cleared: usize,
    pub tab_zooms_cleared: usize,
}

/// User-configurable preferences scoped to a browser profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSettings {
    pub startup_behavior: StartupBehavior,
    pub homepage: Option<ValidatedUrl>,
    pub search_engine: SearchEngine,
    pub default_zoom: ZoomLevel,
    pub block_third_party_cookies: bool,
    pub do_not_track: bool,
    pub https_only_mode: bool,
    pub save_browsing_history: bool,
    pub clear_on_exit: ClearDataCategories,
}

impl Default for ProfileSettings {
    fn default() -> Self {
        Self {
            startup_behavior: StartupBehavior::default(),
            homepage: None,
            search_engine: SearchEngine::default(),
            default_zoom: ZoomLevel::default(),
            block_third_party_cookies: true,
            do_not_track: false,
            https_only_mode: false,
            save_browsing_history: true,
            clear_on_exit: ClearDataCategories::NONE,
        }
    }
}

impl ProfileSettings {
    /// Validates settings invariants.
    pub fn validate(&self) -> Result<(), ProfileError> {
        self.search_engine.validate()?;
        if let Some(homepage) = &self.homepage {
            if !matches!(
                homepage.scheme(),
                Scheme::Http | Scheme::Https | Scheme::About
            ) {
                return Err(ProfileError::UnsupportedUrlScheme);
            }
        }
        Ok(())
    }

    fn into_private_snapshot(mut self) -> Self {
        self.save_browsing_history = false;
        self.block_third_party_cookies = true;
        self.clear_on_exit = ClearDataCategories::ALL;
        self
    }
}

/// Persistent browser profile metadata and settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    id: ProfileId,
    name: String,
    slug: String,
    settings: ProfileSettings,
    created_at_ms: u64,
    last_used_ms: u64,
    last_cleared_at_ms: Option<u64>,
}

impl Profile {
    pub fn id(&self) -> ProfileId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn slug(&self) -> &str {
        &self.slug
    }

    pub fn settings(&self) -> &ProfileSettings {
        &self.settings
    }

    pub fn created_at_ms(&self) -> u64 {
        self.created_at_ms
    }

    pub fn last_used_ms(&self) -> u64 {
        self.last_used_ms
    }

    pub fn last_cleared_at_ms(&self) -> Option<u64> {
        self.last_cleared_at_ms
    }

    pub const fn is_private(&self) -> bool {
        false
    }
}

/// Ephemeral private browsing session associated with a parent persistent profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivateSession {
    id: PrivateSessionId,
    parent_profile_id: ProfileId,
    created_at_ms: u64,
    settings: ProfileSettings,
}

impl PrivateSession {
    pub fn id(&self) -> PrivateSessionId {
        self.id
    }

    pub fn parent_profile_id(&self) -> ProfileId {
        self.parent_profile_id
    }

    pub fn created_at_ms(&self) -> u64 {
        self.created_at_ms
    }

    pub fn settings(&self) -> &ProfileSettings {
        &self.settings
    }

    pub const fn is_private(&self) -> bool {
        true
    }
}

/// Errors returned by [`ProfileManager`] and settings validation operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    MaxProfilesZero,
    MaxPrivateSessionsZero,
    MaxProfilesReached { max: usize },
    MaxPrivateSessionsReached { max: usize },
    ProfileNotFound(ProfileId),
    PrivateSessionNotFound(PrivateSessionId),
    EmptyProfileName,
    InvalidSlug,
    SlugTooLong { len: usize, max: usize },
    DuplicateSlug(String),
    EmptySearchEngineName,
    UnsupportedUrlScheme,
    EmptyClearSelection,
    InvalidTimeRange { start_ms: u64, end_ms: u64 },
    OpaqueOriginNotAllowed,
    InvalidUrl(NavigationError),
    IdExhausted,
}

impl From<NavigationError> for ProfileError {
    fn from(err: NavigationError) -> Self {
        Self::InvalidUrl(err)
    }
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaxProfilesZero => write!(f, "maximum profile count must be greater than zero"),
            Self::MaxPrivateSessionsZero => {
                write!(f, "maximum private session count must be greater than zero")
            }
            Self::MaxProfilesReached { max } => {
                write!(f, "profile limit reached (max {max})")
            }
            Self::MaxPrivateSessionsReached { max } => {
                write!(f, "private session limit reached (max {max})")
            }
            Self::ProfileNotFound(id) => write!(f, "profile {id} not found"),
            Self::PrivateSessionNotFound(id) => write!(f, "private session {id} not found"),
            Self::EmptyProfileName => write!(f, "profile name cannot be empty"),
            Self::InvalidSlug => write!(
                f,
                "profile slug must use ASCII letters, digits, '-' or '_' without leading/trailing separators"
            ),
            Self::SlugTooLong { len, max } => {
                write!(f, "profile slug length ({len} bytes) exceeds limit ({max})")
            }
            Self::DuplicateSlug(slug) => write!(f, "profile slug '{slug}' already exists"),
            Self::EmptySearchEngineName => write!(f, "search engine name cannot be empty"),
            Self::UnsupportedUrlScheme => {
                write!(f, "URL scheme is not supported for this profile setting")
            }
            Self::EmptyClearSelection => {
                write!(f, "at least one data category must be selected to clear")
            }
            Self::InvalidTimeRange { start_ms, end_ms } => {
                write!(f, "invalid clear-data time range: {start_ms} > {end_ms}")
            }
            Self::OpaqueOriginNotAllowed => {
                write!(f, "clear-data origin filter requires an http or https URL")
            }
            Self::InvalidUrl(err) => write!(f, "invalid profile URL: {err}"),
            Self::IdExhausted => write!(f, "profile identifier space exhausted"),
        }
    }
}

impl Error for ProfileError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidUrl(err) => Some(err),
            _ => None,
        }
    }
}

/// Bounded in-memory manager for persistent profiles, private sessions, and user settings.
#[derive(Debug, Clone)]
pub struct ProfileManager {
    profiles: Vec<Profile>,
    private_sessions: Vec<PrivateSession>,
    active_profile_id: Option<ProfileId>,
    next_profile_id: u64,
    next_private_session_id: u64,
    limits: ProfileLimits,
}

impl Default for ProfileManager {
    fn default() -> Self {
        Self::with_limits(ProfileLimits::default()).expect("default profile limits must be valid")
    }
}

impl ProfileManager {
    /// Creates an empty manager with [`ProfileLimits::default`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty manager with explicit non-zero limits.
    pub fn with_limits(limits: ProfileLimits) -> Result<Self, ProfileError> {
        if limits.max_profiles == 0 {
            return Err(ProfileError::MaxProfilesZero);
        }
        if limits.max_private_sessions == 0 {
            return Err(ProfileError::MaxPrivateSessionsZero);
        }
        Ok(Self {
            profiles: Vec::new(),
            private_sessions: Vec::new(),
            active_profile_id: None,
            next_profile_id: 1,
            next_private_session_id: 1,
            limits,
        })
    }

    /// Creates a manager pre-populated with an active `"Default"` profile.
    pub fn with_default_profile(created_at_ms: u64) -> Self {
        let mut manager = Self::new();
        manager
            .create_profile(
                DEFAULT_PROFILE_NAME,
                Some(DEFAULT_PROFILE_SLUG),
                ProfileSettings::default(),
                created_at_ms,
            )
            .expect("built-in default profile must be valid");
        manager
    }

    pub fn limits(&self) -> ProfileLimits {
        self.limits
    }

    pub fn profiles(&self) -> &[Profile] {
        &self.profiles
    }

    pub fn private_sessions(&self) -> &[PrivateSession] {
        &self.private_sessions
    }

    pub fn profile(&self, id: ProfileId) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    pub fn profile_by_slug(&self, slug: &str) -> Option<&Profile> {
        let normalized = normalize_slug(slug).ok()?;
        self.profiles
            .iter()
            .find(|profile| profile.slug == normalized)
    }

    pub fn private_session(&self, id: PrivateSessionId) -> Option<&PrivateSession> {
        self.private_sessions
            .iter()
            .find(|session| session.id == id)
    }

    pub fn active_profile_id(&self) -> Option<ProfileId> {
        self.active_profile_id
    }

    pub fn active_profile(&self) -> Option<&Profile> {
        let id = self.active_profile_id?;
        self.profile(id)
    }

    /// Creates a new persistent profile, validating its name, slug, settings, and capacity.
    ///
    /// When `slug` is `None`, a safe unique ASCII slug is derived from `name`.
    pub fn create_profile(
        &mut self,
        name: &str,
        slug: Option<&str>,
        settings: ProfileSettings,
        created_at_ms: u64,
    ) -> Result<&Profile, ProfileError> {
        if self.profiles.len() >= self.limits.max_profiles {
            return Err(ProfileError::MaxProfilesReached {
                max: self.limits.max_profiles,
            });
        }

        let clean_name = sanitize_single_line(name, MAX_PROFILE_NAME_BYTES);
        if clean_name.is_empty() {
            return Err(ProfileError::EmptyProfileName);
        }

        settings.validate()?;

        let resolved_slug = match slug {
            Some(raw) => {
                let normalized = normalize_slug(raw)?;
                if self.slug_exists(&normalized) {
                    return Err(ProfileError::DuplicateSlug(normalized));
                }
                normalized
            }
            None => self.derive_unique_slug(&clean_name),
        };

        let id = ProfileId::new(self.next_profile_id).ok_or(ProfileError::IdExhausted)?;
        self.next_profile_id = self.next_profile_id.checked_add(1).unwrap_or(0);

        let idx = self.profiles.len();
        self.profiles.push(Profile {
            id,
            name: clean_name,
            slug: resolved_slug,
            settings,
            created_at_ms,
            last_used_ms: created_at_ms,
            last_cleared_at_ms: None,
        });

        if self.active_profile_id.is_none() {
            self.active_profile_id = Some(id);
        }

        Ok(&self.profiles[idx])
    }

    /// Selects `id` as the active persistent profile and updates its `last_used_ms`.
    pub fn set_active_profile(
        &mut self,
        id: ProfileId,
        accessed_at_ms: u64,
    ) -> Result<&Profile, ProfileError> {
        let idx = self.profile_index(id)?;
        let profile = &mut self.profiles[idx];
        profile.last_used_ms = profile.last_used_ms.max(accessed_at_ms);
        self.active_profile_id = Some(id);
        Ok(&self.profiles[idx])
    }

    /// Renames a persistent profile after sanitizing `new_name`.
    pub fn rename_profile(
        &mut self,
        id: ProfileId,
        new_name: &str,
    ) -> Result<&Profile, ProfileError> {
        let clean_name = sanitize_single_line(new_name, MAX_PROFILE_NAME_BYTES);
        if clean_name.is_empty() {
            return Err(ProfileError::EmptyProfileName);
        }
        let idx = self.profile_index(id)?;
        self.profiles[idx].name = clean_name;
        Ok(&self.profiles[idx])
    }

    /// Replaces the user settings for a persistent profile after validating invariants.
    pub fn update_profile_settings(
        &mut self,
        id: ProfileId,
        settings: ProfileSettings,
    ) -> Result<&Profile, ProfileError> {
        settings.validate()?;
        let idx = self.profile_index(id)?;
        self.profiles[idx].settings = settings;
        Ok(&self.profiles[idx])
    }

    /// Resets a persistent profile's settings back to [`ProfileSettings::default`].
    pub fn reset_profile_settings(&mut self, id: ProfileId) -> Result<&Profile, ProfileError> {
        let idx = self.profile_index(id)?;
        self.profiles[idx].settings = ProfileSettings::default();
        Ok(&self.profiles[idx])
    }

    /// Deletes a persistent profile and closes any attached private sessions.
    pub fn delete_profile(&mut self, id: ProfileId) -> Result<(Profile, usize), ProfileError> {
        let idx = self.profile_index(id)?;
        let removed = self.profiles.remove(idx);

        let before_private = self.private_sessions.len();
        self.private_sessions
            .retain(|session| session.parent_profile_id != id);
        let closed_private = before_private - self.private_sessions.len();

        if self.active_profile_id == Some(id) {
            self.active_profile_id = self.profiles.first().map(|profile| profile.id);
        }

        Ok((removed, closed_private))
    }

    /// Opens an ephemeral private session inheriting isolated privacy defaults from `parent_profile_id`.
    pub fn open_private_session(
        &mut self,
        parent_profile_id: ProfileId,
        created_at_ms: u64,
    ) -> Result<&PrivateSession, ProfileError> {
        if self.private_sessions.len() >= self.limits.max_private_sessions {
            return Err(ProfileError::MaxPrivateSessionsReached {
                max: self.limits.max_private_sessions,
            });
        }

        let parent_settings = self
            .profile(parent_profile_id)
            .ok_or(ProfileError::ProfileNotFound(parent_profile_id))?
            .settings
            .clone();

        let id =
            PrivateSessionId::new(self.next_private_session_id).ok_or(ProfileError::IdExhausted)?;
        self.next_private_session_id = self.next_private_session_id.checked_add(1).unwrap_or(0);

        let idx = self.private_sessions.len();
        self.private_sessions.push(PrivateSession {
            id,
            parent_profile_id,
            created_at_ms,
            settings: parent_settings.into_private_snapshot(),
        });

        Ok(&self.private_sessions[idx])
    }

    /// Closes a single ephemeral private session.
    pub fn close_private_session(
        &mut self,
        id: PrivateSessionId,
    ) -> Result<PrivateSession, ProfileError> {
        let idx = self
            .private_sessions
            .iter()
            .position(|session| session.id == id)
            .ok_or(ProfileError::PrivateSessionNotFound(id))?;
        Ok(self.private_sessions.remove(idx))
    }

    /// Closes all active private sessions and returns how many were closed.
    pub fn close_all_private_sessions(&mut self) -> usize {
        let count = self.private_sessions.len();
        self.private_sessions.clear();
        count
    }

    /// Closes all active private sessions and cleans private-session state across shell stores.
    pub fn close_private_sessions_and_cleanup(
        &mut self,
        tabs: Option<&mut TabManager>,
        downloads: Option<&mut DownloadManager>,
        zoom: Option<&mut ZoomManager>,
    ) -> PrivateCleanupStats {
        let sessions_closed = self.close_all_private_sessions();
        let tabs_closed = tabs.map_or(0, TabManager::close_private_tabs);
        let downloads_cleared = downloads.map_or(0, DownloadManager::clear_private);
        let tab_zooms_cleared = zoom.map_or(0, ZoomManager::clear_private_tab_zooms);

        PrivateCleanupStats {
            sessions_closed,
            tabs_closed,
            downloads_cleared,
            tab_zooms_cleared,
        }
    }

    /// Validates and records a clear-data operation for `id`.
    pub fn record_clear_data(
        &mut self,
        id: ProfileId,
        categories: ClearDataCategories,
        timeframe: ClearDataTimeframe,
        cleared_at_ms: u64,
    ) -> Result<ClearDataRecord, ProfileError> {
        if categories.is_empty() {
            return Err(ProfileError::EmptyClearSelection);
        }

        match &timeframe {
            ClearDataTimeframe::AllTime => {}
            ClearDataTimeframe::Range { start_ms, end_ms } => {
                if start_ms > end_ms {
                    return Err(ProfileError::InvalidTimeRange {
                        start_ms: *start_ms,
                        end_ms: *end_ms,
                    });
                }
            }
            ClearDataTimeframe::Origin(url) => {
                if !is_network_url(url) {
                    return Err(ProfileError::OpaqueOriginNotAllowed);
                }
            }
        }

        let idx = self.profile_index(id)?;
        let profile = &mut self.profiles[idx];
        profile.last_cleared_at_ms = Some(
            profile
                .last_cleared_at_ms
                .map_or(cleared_at_ms, |prev| prev.max(cleared_at_ms)),
        );

        Ok(ClearDataRecord {
            profile_id: id,
            categories,
            timeframe,
            cleared_at_ms,
        })
    }

    fn profile_index(&self, id: ProfileId) -> Result<usize, ProfileError> {
        self.profiles
            .iter()
            .position(|profile| profile.id == id)
            .ok_or(ProfileError::ProfileNotFound(id))
    }

    fn slug_exists(&self, slug: &str) -> bool {
        self.profiles.iter().any(|profile| profile.slug == slug)
    }

    fn derive_unique_slug(&self, clean_name: &str) -> String {
        let mut base = String::new();
        let mut prev_sep = false;

        for ch in clean_name.chars() {
            if ch.is_ascii_alphanumeric() {
                base.push(ch.to_ascii_lowercase());
                prev_sep = false;
            } else if !base.is_empty() && !prev_sep {
                base.push('-');
                prev_sep = true;
            }
        }

        let trimmed = base.trim_matches(['-', '_']);
        let mut candidate = if trimmed.is_empty() {
            "profile".to_string()
        } else if is_windows_reserved_stem(trimmed) {
            format!("p-{trimmed}")
        } else {
            trimmed.to_string()
        };

        candidate.truncate(MAX_PROFILE_SLUG_BYTES);
        candidate = candidate.trim_matches(['-', '_']).to_string();
        if candidate.is_empty() {
            candidate = "profile".to_string();
        }

        if !self.slug_exists(&candidate) {
            return candidate;
        }

        for index in 2..=self.profiles.len() + 2 {
            let suffix = format!("-{index}");
            let budget = MAX_PROFILE_SLUG_BYTES.saturating_sub(suffix.len());
            let mut prefix = candidate[..candidate.len().min(budget)]
                .trim_end_matches(['-', '_'])
                .to_string();
            if prefix.is_empty() {
                prefix = "p".to_string();
            }
            let with_suffix = format!("{prefix}{suffix}");
            if !self.slug_exists(&with_suffix) {
                return with_suffix;
            }
        }

        candidate
    }
}

fn is_network_url(url: &ValidatedUrl) -> bool {
    matches!(url.scheme(), Scheme::Http | Scheme::Https)
}

fn normalize_slug(raw: &str) -> Result<String, ProfileError> {
    if raw.len() > MAX_PROFILE_SLUG_BYTES {
        return Err(ProfileError::SlugTooLong {
            len: raw.len(),
            max: MAX_PROFILE_SLUG_BYTES,
        });
    }
    if raw.is_empty() {
        return Err(ProfileError::InvalidSlug);
    }

    let bytes = raw.as_bytes();
    if matches!(bytes.first(), Some(b'-' | b'_')) || matches!(bytes.last(), Some(b'-' | b'_')) {
        return Err(ProfileError::InvalidSlug);
    }

    let mut normalized = String::with_capacity(raw.len());
    for &b in bytes {
        if b.is_ascii_alphanumeric() {
            normalized.push(char::from(b.to_ascii_lowercase()));
        } else if b == b'-' || b == b'_' {
            normalized.push(char::from(b));
        } else {
            return Err(ProfileError::InvalidSlug);
        }
    }

    if is_windows_reserved_stem(&normalized) {
        return Err(ProfileError::InvalidSlug);
    }

    Ok(normalized)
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
    use crate::history::VisitKind;

    #[test]
    fn ids_reject_zero_and_format() {
        assert_eq!(ProfileId::new(0), None);
        assert_eq!(PrivateSessionId::new(0), None);

        let pid = ProfileId::new(7).unwrap();
        assert_eq!(pid.get(), 7);
        assert_eq!(pid.to_string(), "7");

        let sid = PrivateSessionId::new(9).unwrap();
        assert_eq!(sid.get(), 9);
        assert_eq!(sid.to_string(), "9");
    }

    #[test]
    fn validates_zero_limits() {
        assert_eq!(
            ProfileLimits::new(0, 4).unwrap_err(),
            ProfileError::MaxProfilesZero
        );
        assert_eq!(
            ProfileLimits::new(4, 0).unwrap_err(),
            ProfileError::MaxPrivateSessionsZero
        );
        assert_eq!(
            ProfileManager::with_limits(ProfileLimits {
                max_profiles: 0,
                max_private_sessions: 4,
            })
            .unwrap_err(),
            ProfileError::MaxProfilesZero
        );
    }

    #[test]
    fn creates_profiles_derives_safe_slugs_and_enforces_limits() {
        let mut manager = ProfileManager::with_limits(ProfileLimits::new(3, 2).unwrap()).unwrap();
        assert!(manager.profiles().is_empty());
        assert_eq!(manager.active_profile_id(), None);

        let p1 = manager
            .create_profile(
                "  Work\nProfile\x07 ",
                None,
                ProfileSettings::default(),
                100,
            )
            .unwrap()
            .clone();
        assert_eq!(p1.name(), "Work Profile");
        assert_eq!(p1.slug(), "work-profile");
        assert!(!p1.is_private());
        assert_eq!(manager.active_profile_id(), Some(p1.id()));

        let p2 = manager
            .create_profile("Work Profile", None, ProfileSettings::default(), 200)
            .unwrap()
            .clone();
        assert_eq!(p2.slug(), "work-profile-2");

        let p3 = manager
            .create_profile("🦀", Some("Custom_Dev-01"), ProfileSettings::default(), 300)
            .unwrap()
            .clone();
        assert_eq!(p3.slug(), "custom_dev-01");
        assert_eq!(
            manager.profile_by_slug("CUSTOM_DEV-01").map(Profile::id),
            Some(p3.id())
        );

        assert_eq!(
            manager
                .create_profile("Fourth", None, ProfileSettings::default(), 400)
                .unwrap_err(),
            ProfileError::MaxProfilesReached { max: 3 }
        );
    }

    #[test]
    fn rejects_invalid_names_slugs_and_duplicate_slugs() {
        let mut manager = ProfileManager::with_default_profile(100);
        assert_eq!(manager.profiles().len(), 1);
        assert_eq!(
            manager.active_profile().unwrap().slug(),
            DEFAULT_PROFILE_SLUG
        );

        assert_eq!(
            manager
                .create_profile(" \n\t\x00 ", None, ProfileSettings::default(), 200)
                .unwrap_err(),
            ProfileError::EmptyProfileName
        );

        assert_eq!(
            manager
                .create_profile("Dup", Some("DEFAULT"), ProfileSettings::default(), 200)
                .unwrap_err(),
            ProfileError::DuplicateSlug("default".to_string())
        );

        for bad_slug in [
            "", "../etc", "a/b", "a\\b", "-bad", "bad-", "con", "NUL", "a b",
        ] {
            assert_eq!(
                manager
                    .create_profile("Bad", Some(bad_slug), ProfileSettings::default(), 200)
                    .unwrap_err(),
                ProfileError::InvalidSlug,
                "expected InvalidSlug for {bad_slug:?}"
            );
        }

        let long_slug = "a".repeat(MAX_PROFILE_SLUG_BYTES + 1);
        assert_eq!(
            manager
                .create_profile("Long", Some(&long_slug), ProfileSettings::default(), 200)
                .unwrap_err(),
            ProfileError::SlugTooLong {
                len: MAX_PROFILE_SLUG_BYTES + 1,
                max: MAX_PROFILE_SLUG_BYTES,
            }
        );

        // Windows reserved display name derives a prefixed safe slug.
        let safe = manager
            .create_profile("CON", None, ProfileSettings::default(), 200)
            .unwrap();
        assert_eq!(safe.slug(), "p-con");
    }

    #[test]
    fn validates_search_engine_and_profile_settings() {
        assert_eq!(
            SearchEngine::from_input(" \x00 ", "https://example.com/?q=").unwrap_err(),
            ProfileError::EmptySearchEngineName
        );
        assert_eq!(
            SearchEngine::from_input("Blank", "about:blank").unwrap_err(),
            ProfileError::UnsupportedUrlScheme
        );
        assert!(matches!(
            SearchEngine::from_input("Bad", "javascript:alert(1)").unwrap_err(),
            ProfileError::InvalidUrl(_)
        ));

        let engine = SearchEngine::from_input("  Kagi\nSearch ", "https://kagi.com/search?q=")
            .expect("valid search engine");
        assert_eq!(engine.name(), "Kagi Search");

        let mut manager = ProfileManager::with_default_profile(100);
        let id = manager.active_profile_id().unwrap();

        let updated = ProfileSettings {
            startup_behavior: StartupBehavior::Homepage,
            homepage: Some(ValidatedUrl::parse("about:blank").unwrap()),
            search_engine: engine,
            default_zoom: ZoomLevel::new(125).unwrap(),
            block_third_party_cookies: true,
            do_not_track: true,
            https_only_mode: true,
            save_browsing_history: false,
            clear_on_exit: ClearDataCategories {
                cache: true,
                ..ClearDataCategories::NONE
            },
        };
        manager
            .update_profile_settings(id, updated.clone())
            .unwrap();
        assert_eq!(manager.profile(id).unwrap().settings(), &updated);

        manager.rename_profile(id, "Primary").unwrap();
        assert_eq!(manager.profile(id).unwrap().name(), "Primary");

        manager.reset_profile_settings(id).unwrap();
        assert_eq!(
            manager.profile(id).unwrap().settings(),
            &ProfileSettings::default()
        );
    }

    #[test]
    fn truncates_multibyte_names_safely() {
        let mut manager = ProfileManager::new();
        let long_name = "🦀".repeat(40);
        let profile = manager
            .create_profile(&long_name, None, ProfileSettings::default(), 10)
            .unwrap();
        assert!(profile.name().len() <= MAX_PROFILE_NAME_BYTES);
        assert!(profile.name().is_char_boundary(profile.name().len()));
        assert_eq!(profile.slug(), "profile");
    }

    #[test]
    fn private_sessions_isolate_settings_enforce_bounds_and_cleanup() {
        let mut manager = ProfileManager::with_limits(ProfileLimits::new(4, 2).unwrap()).unwrap();
        let p1 = manager
            .create_profile("Main", None, ProfileSettings::default(), 100)
            .unwrap()
            .id();
        let p2 = manager
            .create_profile("Alt", None, ProfileSettings::default(), 150)
            .unwrap()
            .id();

        let missing_pid = ProfileId::new(999).unwrap();
        assert_eq!(
            manager.open_private_session(missing_pid, 200).unwrap_err(),
            ProfileError::ProfileNotFound(missing_pid)
        );

        let s1 = manager.open_private_session(p1, 200).unwrap().clone();
        assert!(s1.is_private());
        assert_eq!(s1.parent_profile_id(), p1);
        assert!(!s1.settings().save_browsing_history);
        assert!(s1.settings().block_third_party_cookies);
        assert_eq!(s1.settings().clear_on_exit, ClearDataCategories::ALL);
        // Parent profile remains persistent and unchanged.
        assert!(
            manager
                .profile(p1)
                .unwrap()
                .settings()
                .save_browsing_history
        );

        let s2 = manager.open_private_session(p2, 250).unwrap().id();
        assert_eq!(
            manager.open_private_session(p1, 300).unwrap_err(),
            ProfileError::MaxPrivateSessionsReached { max: 2 }
        );

        // Deleting p1 closes s1 but leaves s2 intact and updates active profile to p2.
        let (deleted, closed_sessions) = manager.delete_profile(p1).unwrap();
        assert_eq!(deleted.id(), p1);
        assert_eq!(closed_sessions, 1);
        assert!(manager.private_session(s1.id()).is_none());
        assert!(manager.private_session(s2).is_some());
        assert_eq!(manager.active_profile_id(), Some(p2));

        // Cleanup across shell managers removes all private state while keeping public state.
        let mut tabs = TabManager::new();
        tabs.open_tab(None, false, true).unwrap();
        tabs.open_tab(None, true, true).unwrap();

        let mut downloads = DownloadManager::new();
        downloads
            .start_from_input("https://example.com/public.zip", None, None, false)
            .unwrap();
        downloads
            .start_from_input("https://example.com/private.zip", None, None, true)
            .unwrap();

        let mut zoom = ZoomManager::new();
        zoom.apply_tab_zoom(1, None, ZoomLevel::new(125).unwrap(), None, false)
            .unwrap();
        zoom.apply_tab_zoom(2, None, ZoomLevel::new(150).unwrap(), None, true)
            .unwrap();

        let cleanup = manager.close_private_sessions_and_cleanup(
            Some(&mut tabs),
            Some(&mut downloads),
            Some(&mut zoom),
        );
        assert_eq!(
            cleanup,
            PrivateCleanupStats {
                sessions_closed: 1,
                tabs_closed: 1,
                downloads_cleared: 1,
                tab_zooms_cleared: 1,
            }
        );
        assert!(manager.private_sessions().is_empty());
        assert_eq!(tabs.len(), 1);
        assert_eq!(downloads.len(), 1);
        assert_eq!(zoom.tab_override_count(), 1);
    }

    #[test]
    fn clear_data_validates_bounds_and_executes_against_shell_stores() {
        let mut manager = ProfileManager::with_default_profile(100);
        let id = manager.active_profile_id().unwrap();

        assert_eq!(
            manager
                .record_clear_data(
                    id,
                    ClearDataCategories::NONE,
                    ClearDataTimeframe::AllTime,
                    500
                )
                .unwrap_err(),
            ProfileError::EmptyClearSelection
        );
        assert_eq!(
            manager
                .record_clear_data(
                    id,
                    ClearDataCategories::ALL,
                    ClearDataTimeframe::Range {
                        start_ms: 500,
                        end_ms: 400,
                    },
                    500
                )
                .unwrap_err(),
            ProfileError::InvalidTimeRange {
                start_ms: 500,
                end_ms: 400,
            }
        );
        assert_eq!(
            manager
                .record_clear_data(
                    id,
                    ClearDataCategories::ALL,
                    ClearDataTimeframe::Origin(ValidatedUrl::parse("about:blank").unwrap()),
                    500
                )
                .unwrap_err(),
            ProfileError::OpaqueOriginNotAllowed
        );

        let mut history = HistoryManager::new();
        history
            .record_from_input("https://one.example/", None, 100, VisitKind::Typed, false)
            .unwrap();
        history
            .record_from_input("https://two.example/", None, 200, VisitKind::Link, false)
            .unwrap();

        let mut downloads = DownloadManager::new();
        let done_dl = downloads
            .start_from_input("https://one.example/file.zip", None, Some(0), false)
            .unwrap()
            .id();
        downloads.complete(done_dl).unwrap();
        downloads
            .start_from_input("https://two.example/active.zip", None, Some(100), false)
            .unwrap();

        let mut zoom = ZoomManager::new();
        zoom.set_site_zoom("one.example", ZoomLevel::new(150).unwrap(), None, false)
            .unwrap();
        zoom.set_site_zoom("two.example", ZoomLevel::new(125).unwrap(), None, false)
            .unwrap();

        // Origin-scoped clear removes matching history and site zoom only.
        let origin_record = manager
            .record_clear_data(
                id,
                ClearDataCategories {
                    history: true,
                    site_zoom_overrides: true,
                    ..ClearDataCategories::NONE
                },
                ClearDataTimeframe::Origin(ValidatedUrl::parse("https://one.example/").unwrap()),
                600,
            )
            .unwrap();
        let origin_stats = origin_record
            .apply_to_shell(Some(&mut history), Some(&mut downloads), Some(&mut zoom))
            .unwrap();
        assert_eq!(
            origin_stats,
            ClearDataStats {
                history_removed: 1,
                downloads_removed: 0,
                site_zooms_removed: 1,
            }
        );
        assert_eq!(manager.profile(id).unwrap().last_cleared_at_ms(), Some(600));

        // All-time clear removes remaining history, completed downloads, and site zooms.
        let all_record = manager
            .record_clear_data(
                id,
                ClearDataCategories::ALL,
                ClearDataTimeframe::AllTime,
                700,
            )
            .unwrap();
        let all_stats = all_record
            .apply_to_shell(Some(&mut history), Some(&mut downloads), Some(&mut zoom))
            .unwrap();
        assert_eq!(
            all_stats,
            ClearDataStats {
                history_removed: 1,
                downloads_removed: 1,
                site_zooms_removed: 1,
            }
        );
        assert!(history.is_empty());
        assert_eq!(downloads.len(), 1);
        assert_eq!(zoom.site_override_count(), 0);
        assert_eq!(manager.profile(id).unwrap().last_cleared_at_ms(), Some(700));
    }
}
