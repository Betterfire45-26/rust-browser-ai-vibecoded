use std::collections::HashMap;
use std::error::Error;
use std::fmt;

/// Minimum supported page zoom percentage.
pub const MIN_ZOOM_PERCENT: u16 = 25;
/// Maximum supported page zoom percentage.
pub const MAX_ZOOM_PERCENT: u16 = 500;
/// Default page zoom percentage.
pub const DEFAULT_ZOOM_PERCENT: u16 = 100;
/// Default maximum number of saved per-site zoom overrides.
pub const DEFAULT_MAX_SITE_OVERRIDES: usize = 4096;
/// Default maximum number of active per-tab zoom overrides.
pub const DEFAULT_MAX_TAB_OVERRIDES: usize = 1024;
/// Maximum accepted byte length for a site/origin zoom key.
pub const MAX_SITE_KEY_BYTES: usize = 255;

/// Standard discrete browser zoom steps in ascending order.
pub const STANDARD_ZOOM_STEPS: &[u16] = &[
    25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500,
];

/// Errors returned when validating zoom levels, site keys, or manager limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZoomError {
    OutOfRange { percent: u16, min: u16, max: u16 },
    InvalidScaleFactor,
    EmptySiteKey,
    SiteKeyTooLong { len: usize, max: usize },
    InvalidSiteKeyCharacter,
    MaxSiteOverridesZero,
    MaxTabOverridesZero,
    TabOverridesCapacityReached { max: usize },
}

impl fmt::Display for ZoomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfRange { percent, min, max } => {
                write!(f, "zoom level {percent}% is outside {min}%..={max}%")
            }
            Self::InvalidScaleFactor => {
                write!(f, "zoom scale factor must be a finite positive number")
            }
            Self::EmptySiteKey => write!(f, "site zoom key must not be empty"),
            Self::SiteKeyTooLong { len, max } => {
                write!(f, "site zoom key exceeds limit ({len} > {max} bytes)")
            }
            Self::InvalidSiteKeyCharacter => {
                write!(f, "site zoom key contains control or whitespace characters")
            }
            Self::MaxSiteOverridesZero => {
                write!(f, "maximum site zoom overrides must be at least 1")
            }
            Self::MaxTabOverridesZero => {
                write!(f, "maximum tab zoom overrides must be at least 1")
            }
            Self::TabOverridesCapacityReached { max } => {
                write!(f, "tab zoom override capacity reached ({max})")
            }
        }
    }
}

impl Error for ZoomError {}

/// Validated page zoom level represented as an integer percentage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ZoomLevel {
    percent: u16,
}

impl Default for ZoomLevel {
    fn default() -> Self {
        Self {
            percent: DEFAULT_ZOOM_PERCENT,
        }
    }
}

impl ZoomLevel {
    /// Creates a validated zoom level within [`MIN_ZOOM_PERCENT`]..=[`MAX_ZOOM_PERCENT`].
    pub fn new(percent: u16) -> Result<Self, ZoomError> {
        if !(MIN_ZOOM_PERCENT..=MAX_ZOOM_PERCENT).contains(&percent) {
            return Err(ZoomError::OutOfRange {
                percent,
                min: MIN_ZOOM_PERCENT,
                max: MAX_ZOOM_PERCENT,
            });
        }
        Ok(Self { percent })
    }

    /// Converts a floating-point scale factor (e.g. `1.25` -> `125%`) into a [`ZoomLevel`].
    pub fn from_scale_factor(scale: f64) -> Result<Self, ZoomError> {
        if !scale.is_finite() || scale <= 0.0 {
            return Err(ZoomError::InvalidScaleFactor);
        }

        let scaled = (scale * 100.0).round();
        if !scaled.is_finite() || scaled > f64::from(u16::MAX) {
            return Err(ZoomError::InvalidScaleFactor);
        }

        Self::new(scaled as u16)
    }

    /// Returns the zoom percentage (`25..=500`).
    pub fn percent(self) -> u16 {
        self.percent
    }

    /// Returns the scale factor (`0.25..=5.0`).
    pub fn scale_factor(self) -> f64 {
        f64::from(self.percent) / 100.0
    }

    /// Returns the next higher step in [`STANDARD_ZOOM_STEPS`], clamped at [`MAX_ZOOM_PERCENT`].
    pub fn zoom_in(self) -> Self {
        let next = STANDARD_ZOOM_STEPS
            .iter()
            .copied()
            .find(|&step| step > self.percent)
            .unwrap_or(MAX_ZOOM_PERCENT);
        Self { percent: next }
    }

    /// Returns the next lower step in [`STANDARD_ZOOM_STEPS`], clamped at [`MIN_ZOOM_PERCENT`].
    pub fn zoom_out(self) -> Self {
        let prev = STANDARD_ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|&step| step < self.percent)
            .unwrap_or(MIN_ZOOM_PERCENT);
        Self { percent: prev }
    }

    /// Returns `true` if zooming in further is possible.
    pub fn can_zoom_in(self) -> bool {
        self.percent < MAX_ZOOM_PERCENT
    }

    /// Returns `true` if zooming out further is possible.
    pub fn can_zoom_out(self) -> bool {
        self.percent > MIN_ZOOM_PERCENT
    }

    /// Returns `true` if this equals [`DEFAULT_ZOOM_PERCENT`] (`100%`).
    pub fn is_default(self) -> bool {
        self.percent == DEFAULT_ZOOM_PERCENT
    }
}

impl fmt::Display for ZoomLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}%", self.percent)
    }
}

/// Strategy used when applying zoom to rendered content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum ZoomMode {
    #[default]
    FullPage,
    TextOnly,
}

/// Origin of the resolved zoom settings for a tab/page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZoomSource {
    #[default]
    Default,
    SiteOverride,
    TabOverride,
}

/// Effective zoom settings resolved for a page or tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PageZoomState {
    pub level: ZoomLevel,
    pub mode: ZoomMode,
    pub source: ZoomSource,
}

/// Capacity bounds for [`ZoomManager`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoomLimits {
    pub max_site_overrides: usize,
    pub max_tab_overrides: usize,
}

impl Default for ZoomLimits {
    fn default() -> Self {
        Self {
            max_site_overrides: DEFAULT_MAX_SITE_OVERRIDES,
            max_tab_overrides: DEFAULT_MAX_TAB_OVERRIDES,
        }
    }
}

/// Saved zoom override for a normalized site key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteZoomEntry {
    site: String,
    level: ZoomLevel,
    mode: ZoomMode,
    updated_at_seq: u64,
}

impl SiteZoomEntry {
    /// Returns the normalized site key.
    pub fn site(&self) -> &str {
        &self.site
    }

    /// Returns the saved zoom level.
    pub fn level(&self) -> ZoomLevel {
        self.level
    }

    /// Returns the saved zoom mode.
    pub fn mode(&self) -> ZoomMode {
        self.mode
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TabZoomOverride {
    level: ZoomLevel,
    mode: ZoomMode,
    is_private: bool,
}

/// Bounded in-memory zoom manager supporting global defaults, per-site persistence,
/// and ephemeral per-tab overrides (including private-session isolation).
#[derive(Debug, Clone)]
pub struct ZoomManager {
    default_level: ZoomLevel,
    default_mode: ZoomMode,
    limits: ZoomLimits,
    next_seq: u64,
    site_overrides: HashMap<String, SiteZoomEntry>,
    tab_overrides: HashMap<u64, TabZoomOverride>,
}

impl Default for ZoomManager {
    fn default() -> Self {
        Self::with_limits(ZoomLimits::default()).expect("default zoom limits must be non-zero")
    }
}

impl ZoomManager {
    /// Creates a zoom manager with [`ZoomLimits::default`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a zoom manager with explicit non-zero capacity bounds.
    pub fn with_limits(limits: ZoomLimits) -> Result<Self, ZoomError> {
        if limits.max_site_overrides == 0 {
            return Err(ZoomError::MaxSiteOverridesZero);
        }
        if limits.max_tab_overrides == 0 {
            return Err(ZoomError::MaxTabOverridesZero);
        }

        Ok(Self {
            default_level: ZoomLevel::default(),
            default_mode: ZoomMode::default(),
            limits,
            next_seq: 0,
            site_overrides: HashMap::new(),
            tab_overrides: HashMap::new(),
        })
    }

    /// Returns configured capacity bounds.
    pub fn limits(&self) -> ZoomLimits {
        self.limits
    }

    /// Returns the global default zoom level.
    pub fn default_level(&self) -> ZoomLevel {
        self.default_level
    }

    /// Returns the global default zoom mode.
    pub fn default_mode(&self) -> ZoomMode {
        self.default_mode
    }

    /// Updates the global default zoom level.
    pub fn set_default_level(&mut self, level: ZoomLevel) {
        self.default_level = level;
    }

    /// Updates the global default zoom mode.
    pub fn set_default_mode(&mut self, mode: ZoomMode) {
        self.default_mode = mode;
    }

    /// Returns the number of stored per-site overrides.
    pub fn site_override_count(&self) -> usize {
        self.site_overrides.len()
    }

    /// Returns the number of active per-tab overrides.
    pub fn tab_override_count(&self) -> usize {
        self.tab_overrides.len()
    }

    /// Looks up a persistent per-site override by site key.
    pub fn site_override(&self, site: &str) -> Result<Option<&SiteZoomEntry>, ZoomError> {
        let key = normalize_site_key(site)?;
        Ok(self.site_overrides.get(&key))
    }

    /// Returns all saved per-site overrides ordered from most recently updated to oldest.
    pub fn site_overrides(&self) -> Vec<&SiteZoomEntry> {
        let mut entries: Vec<&SiteZoomEntry> = self.site_overrides.values().collect();
        entries.sort_by(|a, b| {
            b.updated_at_seq
                .cmp(&a.updated_at_seq)
                .then_with(|| a.site.cmp(&b.site))
        });
        entries
    }

    /// Resolves the effective zoom state for an optional tab and optional site key.
    ///
    /// Precedence order: per-tab override -> per-site override -> global default.
    pub fn resolve_zoom(
        &self,
        tab_id: Option<u64>,
        site: Option<&str>,
    ) -> Result<PageZoomState, ZoomError> {
        let normalized_site = site.map(normalize_site_key).transpose()?;

        if let Some(tab_override) = tab_id.and_then(|id| self.tab_overrides.get(&id)) {
            return Ok(PageZoomState {
                level: tab_override.level,
                mode: tab_override.mode,
                source: ZoomSource::TabOverride,
            });
        }

        if let Some(site_override) = normalized_site
            .as_deref()
            .and_then(|key| self.site_overrides.get(key))
        {
            return Ok(PageZoomState {
                level: site_override.level,
                mode: site_override.mode,
                source: ZoomSource::SiteOverride,
            });
        }

        Ok(PageZoomState {
            level: self.default_level,
            mode: self.default_mode,
            source: ZoomSource::Default,
        })
    }

    /// Sets or clears a persistent per-site zoom override.
    ///
    /// When `is_private` is `true`, persistent site overrides are not modified.
    /// When `level` and effective `mode` match the global defaults, any redundant
    /// site override is removed.
    pub fn set_site_zoom(
        &mut self,
        site: &str,
        level: ZoomLevel,
        mode: Option<ZoomMode>,
        is_private: bool,
    ) -> Result<(), ZoomError> {
        let key = normalize_site_key(site)?;
        if is_private {
            return Ok(());
        }

        let effective_mode = mode.unwrap_or(self.default_mode);
        if level == self.default_level && effective_mode == self.default_mode {
            self.site_overrides.remove(&key);
            return Ok(());
        }

        let seq = self.bump_seq();
        if let Some(existing) = self.site_overrides.get_mut(&key) {
            existing.level = level;
            existing.mode = effective_mode;
            existing.updated_at_seq = seq;
            return Ok(());
        }

        while self.site_overrides.len() >= self.limits.max_site_overrides {
            self.evict_lru_site_override();
        }

        self.site_overrides.insert(
            key.clone(),
            SiteZoomEntry {
                site: key,
                level,
                mode: effective_mode,
                updated_at_seq: seq,
            },
        );
        Ok(())
    }

    /// Sets an ephemeral per-tab zoom override without modifying persistent site overrides.
    pub fn set_tab_override(
        &mut self,
        tab_id: u64,
        level: ZoomLevel,
        mode: Option<ZoomMode>,
        is_private: bool,
    ) -> Result<PageZoomState, ZoomError> {
        let effective_mode = mode.unwrap_or(self.default_mode);
        self.insert_tab_override(tab_id, level, effective_mode, is_private)?;
        Ok(PageZoomState {
            level,
            mode: effective_mode,
            source: ZoomSource::TabOverride,
        })
    }

    /// Applies a zoom change initiated from a tab.
    ///
    /// - Non-private tabs with a `site` key update the persistent per-site override
    ///   (or remove it if matching defaults) and clear any tab-specific override.
    /// - Private tabs and hostless tabs (`site == None`) store an ephemeral tab override
    ///   instead of writing to `site_overrides`.
    pub fn apply_tab_zoom(
        &mut self,
        tab_id: u64,
        site: Option<&str>,
        level: ZoomLevel,
        mode: Option<ZoomMode>,
        is_private: bool,
    ) -> Result<PageZoomState, ZoomError> {
        let normalized_site = site.map(normalize_site_key).transpose()?;
        let effective_mode = mode.unwrap_or(self.default_mode);

        if let (false, Some(key)) = (is_private, normalized_site.as_deref()) {
            self.tab_overrides.remove(&tab_id);
            self.set_site_zoom(key, level, Some(effective_mode), false)?;
            return self.resolve_zoom(Some(tab_id), Some(key));
        }

        let matches_site_or_default = match normalized_site.as_deref() {
            Some(key) => match self.site_overrides.get(key) {
                Some(site_override) => {
                    level == site_override.level && effective_mode == site_override.mode
                }
                None => level == self.default_level && effective_mode == self.default_mode,
            },
            None => level == self.default_level && effective_mode == self.default_mode,
        };

        if matches_site_or_default {
            self.tab_overrides.remove(&tab_id);
        } else {
            self.insert_tab_override(tab_id, level, effective_mode, is_private)?;
        }

        self.resolve_zoom(Some(tab_id), normalized_site.as_deref())
    }

    /// Steps the active zoom level for a tab up by one preset in [`STANDARD_ZOOM_STEPS`].
    pub fn zoom_in_tab(
        &mut self,
        tab_id: u64,
        site: Option<&str>,
        is_private: bool,
    ) -> Result<PageZoomState, ZoomError> {
        let current = self.resolve_zoom(Some(tab_id), site)?;
        let next = current.level.zoom_in();
        self.apply_tab_zoom(tab_id, site, next, Some(current.mode), is_private)
    }

    /// Steps the active zoom level for a tab down by one preset in [`STANDARD_ZOOM_STEPS`].
    pub fn zoom_out_tab(
        &mut self,
        tab_id: u64,
        site: Option<&str>,
        is_private: bool,
    ) -> Result<PageZoomState, ZoomError> {
        let current = self.resolve_zoom(Some(tab_id), site)?;
        let prev = current.level.zoom_out();
        self.apply_tab_zoom(tab_id, site, prev, Some(current.mode), is_private)
    }

    /// Resets zoom for a tab back to the global defaults.
    ///
    /// For non-private tabs with a `site` key, any persistent override for that site is
    /// removed. For private tabs, persistent site overrides remain untouched while a
    /// temporary tab override is stored if needed to mask a non-default site override.
    pub fn reset_tab_zoom(
        &mut self,
        tab_id: u64,
        site: Option<&str>,
        is_private: bool,
    ) -> Result<PageZoomState, ZoomError> {
        self.apply_tab_zoom(
            tab_id,
            site,
            self.default_level,
            Some(self.default_mode),
            is_private,
        )
    }

    /// Removes the persistent override for `site`, returning `true` if one existed.
    pub fn remove_site_zoom(&mut self, site: &str) -> Result<bool, ZoomError> {
        let key = normalize_site_key(site)?;
        Ok(self.site_overrides.remove(&key).is_some())
    }

    /// Clears all persistent per-site overrides and returns the count removed.
    pub fn clear_site_zooms(&mut self) -> usize {
        let count = self.site_overrides.len();
        self.site_overrides.clear();
        count
    }

    /// Removes any ephemeral override for `tab_id`, returning `true` if one existed.
    pub fn clear_tab_zoom(&mut self, tab_id: u64) -> bool {
        self.tab_overrides.remove(&tab_id).is_some()
    }

    /// Clears all ephemeral overrides associated with private tabs, returning count removed.
    pub fn clear_private_tab_zooms(&mut self) -> usize {
        let before = self.tab_overrides.len();
        self.tab_overrides.retain(|_, entry| !entry.is_private);
        before - self.tab_overrides.len()
    }

    fn insert_tab_override(
        &mut self,
        tab_id: u64,
        level: ZoomLevel,
        mode: ZoomMode,
        is_private: bool,
    ) -> Result<(), ZoomError> {
        if !self.tab_overrides.contains_key(&tab_id)
            && self.tab_overrides.len() >= self.limits.max_tab_overrides
        {
            return Err(ZoomError::TabOverridesCapacityReached {
                max: self.limits.max_tab_overrides,
            });
        }

        self.tab_overrides.insert(
            tab_id,
            TabZoomOverride {
                level,
                mode,
                is_private,
            },
        );
        Ok(())
    }

    fn bump_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.next_seq
    }

    fn evict_lru_site_override(&mut self) {
        if let Some(oldest_key) = self
            .site_overrides
            .iter()
            .min_by(|(key_a, entry_a), (key_b, entry_b)| {
                entry_a
                    .updated_at_seq
                    .cmp(&entry_b.updated_at_seq)
                    .then_with(|| key_a.cmp(key_b))
            })
            .map(|(key, _)| key.clone())
        {
            self.site_overrides.remove(&oldest_key);
        }
    }
}

fn normalize_site_key(site: &str) -> Result<String, ZoomError> {
    if site.is_empty() {
        return Err(ZoomError::EmptySiteKey);
    }
    if site.len() > MAX_SITE_KEY_BYTES {
        return Err(ZoomError::SiteKeyTooLong {
            len: site.len(),
            max: MAX_SITE_KEY_BYTES,
        });
    }
    if site.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return Err(ZoomError::InvalidSiteKeyCharacter);
    }

    Ok(site.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_level_validates_percent_bounds() {
        assert_eq!(ZoomLevel::default().percent(), 100);
        assert!(ZoomLevel::default().is_default());
        assert_eq!(ZoomLevel::new(25).unwrap().percent(), 25);
        assert_eq!(ZoomLevel::new(500).unwrap().percent(), 500);

        assert_eq!(
            ZoomLevel::new(0),
            Err(ZoomError::OutOfRange {
                percent: 0,
                min: MIN_ZOOM_PERCENT,
                max: MAX_ZOOM_PERCENT,
            })
        );
        assert_eq!(
            ZoomLevel::new(24),
            Err(ZoomError::OutOfRange {
                percent: 24,
                min: MIN_ZOOM_PERCENT,
                max: MAX_ZOOM_PERCENT,
            })
        );
        assert_eq!(
            ZoomLevel::new(501),
            Err(ZoomError::OutOfRange {
                percent: 501,
                min: MIN_ZOOM_PERCENT,
                max: MAX_ZOOM_PERCENT,
            })
        );
    }

    #[test]
    fn zoom_level_from_scale_factor_handles_valid_and_invalid_inputs() {
        assert_eq!(ZoomLevel::from_scale_factor(1.0).unwrap().percent(), 100);
        assert_eq!(ZoomLevel::from_scale_factor(1.25).unwrap().percent(), 125);
        assert_eq!(ZoomLevel::from_scale_factor(0.333).unwrap().percent(), 33);
        assert!((ZoomLevel::new(150).unwrap().scale_factor() - 1.5).abs() < f64::EPSILON);

        for invalid in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.0,
            -1.0,
            1000.0,
        ] {
            assert_eq!(
                ZoomLevel::from_scale_factor(invalid),
                Err(ZoomError::InvalidScaleFactor)
            );
        }

        assert_eq!(
            ZoomLevel::from_scale_factor(0.1),
            Err(ZoomError::OutOfRange {
                percent: 10,
                min: MIN_ZOOM_PERCENT,
                max: MAX_ZOOM_PERCENT,
            })
        );
        assert_eq!(
            ZoomLevel::from_scale_factor(6.0),
            Err(ZoomError::OutOfRange {
                percent: 600,
                min: MIN_ZOOM_PERCENT,
                max: MAX_ZOOM_PERCENT,
            })
        );
    }

    #[test]
    fn zoom_steps_advance_and_clamp_cleanly() {
        let mut level = ZoomLevel::default();
        assert!(level.can_zoom_in());
        assert!(level.can_zoom_out());

        level = level.zoom_in();
        assert_eq!(level.percent(), 110);
        level = level.zoom_in();
        assert_eq!(level.percent(), 125);

        let max = ZoomLevel::new(MAX_ZOOM_PERCENT).unwrap();
        assert!(!max.can_zoom_in());
        assert_eq!(max.zoom_in(), max);

        let min = ZoomLevel::new(MIN_ZOOM_PERCENT).unwrap();
        assert!(!min.can_zoom_out());
        assert_eq!(min.zoom_out(), min);

        let custom = ZoomLevel::new(105).unwrap();
        assert_eq!(custom.zoom_in().percent(), 110);
        assert_eq!(custom.zoom_out().percent(), 100);
    }

    #[test]
    fn site_key_validation_and_normalization() {
        let mut manager = ZoomManager::new();
        assert_eq!(manager.site_override(""), Err(ZoomError::EmptySiteKey));
        assert_eq!(
            manager.site_override("example.com\n"),
            Err(ZoomError::InvalidSiteKeyCharacter)
        );
        assert_eq!(
            manager.site_override("example.com "),
            Err(ZoomError::InvalidSiteKeyCharacter)
        );

        let oversized = "a".repeat(MAX_SITE_KEY_BYTES + 1);
        assert_eq!(
            manager.site_override(&oversized),
            Err(ZoomError::SiteKeyTooLong {
                len: MAX_SITE_KEY_BYTES + 1,
                max: MAX_SITE_KEY_BYTES,
            })
        );

        manager
            .set_site_zoom("Example.COM", ZoomLevel::new(125).unwrap(), None, false)
            .unwrap();
        let entry = manager.site_override("example.com").unwrap().unwrap();
        assert_eq!(entry.site(), "example.com");
        assert_eq!(entry.level().percent(), 125);
        assert_eq!(entry.mode(), ZoomMode::FullPage);
    }

    #[test]
    fn zoom_manager_precedence_tab_over_site_over_default() {
        let mut manager = ZoomManager::new();
        manager.set_default_level(ZoomLevel::new(110).unwrap());
        manager.set_default_mode(ZoomMode::TextOnly);

        let default_state = manager.resolve_zoom(Some(1), Some("example.com")).unwrap();
        assert_eq!(default_state.level.percent(), 110);
        assert_eq!(default_state.mode, ZoomMode::TextOnly);
        assert_eq!(default_state.source, ZoomSource::Default);

        manager
            .set_site_zoom(
                "example.com",
                ZoomLevel::new(150).unwrap(),
                Some(ZoomMode::FullPage),
                false,
            )
            .unwrap();
        let site_state = manager.resolve_zoom(Some(1), Some("example.com")).unwrap();
        assert_eq!(site_state.level.percent(), 150);
        assert_eq!(site_state.mode, ZoomMode::FullPage);
        assert_eq!(site_state.source, ZoomSource::SiteOverride);

        let tab_state = manager
            .set_tab_override(1, ZoomLevel::new(200).unwrap(), None, false)
            .unwrap();
        assert_eq!(tab_state.source, ZoomSource::TabOverride);

        let resolved = manager.resolve_zoom(Some(1), Some("example.com")).unwrap();
        assert_eq!(resolved.level.percent(), 200);
        assert_eq!(resolved.mode, ZoomMode::TextOnly);
        assert_eq!(resolved.source, ZoomSource::TabOverride);

        // Other tabs on the same site still inherit the persistent site override.
        let other_tab = manager.resolve_zoom(Some(2), Some("example.com")).unwrap();
        assert_eq!(other_tab.level.percent(), 150);
        assert_eq!(other_tab.source, ZoomSource::SiteOverride);
    }

    #[test]
    fn private_sessions_do_not_persist_site_overrides_and_clear_cleanly() {
        let mut manager = ZoomManager::new();
        manager
            .set_site_zoom("docs.rs", ZoomLevel::new(150).unwrap(), None, false)
            .unwrap();

        // Direct set_site_zoom in private mode is ignored.
        manager
            .set_site_zoom("private.example", ZoomLevel::new(175).unwrap(), None, true)
            .unwrap();
        assert_eq!(manager.site_override("private.example").unwrap(), None);

        // Zooming in a private tab creates an ephemeral tab override only.
        let zoomed = manager
            .zoom_in_tab(10, Some("private.example"), true)
            .unwrap();
        assert_eq!(zoomed.level.percent(), 110);
        assert_eq!(zoomed.source, ZoomSource::TabOverride);
        assert_eq!(manager.site_override("private.example").unwrap(), None);

        // Resetting a private tab on a site with a persistent override masks it locally
        // without deleting the persistent override.
        let reset = manager.reset_tab_zoom(11, Some("docs.rs"), true).unwrap();
        assert_eq!(reset.level.percent(), 100);
        assert_eq!(reset.source, ZoomSource::TabOverride);
        assert_eq!(
            manager
                .site_override("docs.rs")
                .unwrap()
                .unwrap()
                .level()
                .percent(),
            150
        );

        // Non-private hostless tab override is preserved when clearing private tabs.
        manager
            .apply_tab_zoom(20, None, ZoomLevel::new(125).unwrap(), None, false)
            .unwrap();
        assert_eq!(manager.clear_private_tab_zooms(), 2);
        assert_eq!(manager.tab_override_count(), 1);
        assert_eq!(
            manager
                .resolve_zoom(Some(20), None)
                .unwrap()
                .level
                .percent(),
            125
        );
    }

    #[test]
    fn site_overrides_evict_least_recently_updated_at_capacity() {
        let mut manager = ZoomManager::with_limits(ZoomLimits {
            max_site_overrides: 2,
            max_tab_overrides: 4,
        })
        .unwrap();

        manager
            .set_site_zoom("a.example", ZoomLevel::new(110).unwrap(), None, false)
            .unwrap();
        manager
            .set_site_zoom("b.example", ZoomLevel::new(125).unwrap(), None, false)
            .unwrap();
        // Refresh a.example so b.example becomes the least recently updated.
        manager
            .set_site_zoom("a.example", ZoomLevel::new(150).unwrap(), None, false)
            .unwrap();
        manager
            .set_site_zoom("c.example", ZoomLevel::new(175).unwrap(), None, false)
            .unwrap();

        assert_eq!(manager.site_override_count(), 2);
        assert_eq!(manager.site_override("b.example").unwrap(), None);
        assert_eq!(
            manager
                .site_override("a.example")
                .unwrap()
                .unwrap()
                .level()
                .percent(),
            150
        );
        assert_eq!(
            manager
                .site_override("c.example")
                .unwrap()
                .unwrap()
                .level()
                .percent(),
            175
        );

        let ordered = manager.site_overrides();
        assert_eq!(ordered.len(), 2);
        assert_eq!(ordered[0].site(), "c.example");
        assert_eq!(ordered[1].site(), "a.example");
    }

    #[test]
    fn tab_overrides_enforce_capacity_and_allow_updates_at_capacity() {
        let mut manager = ZoomManager::with_limits(ZoomLimits {
            max_site_overrides: 4,
            max_tab_overrides: 2,
        })
        .unwrap();

        manager
            .set_tab_override(1, ZoomLevel::new(110).unwrap(), None, false)
            .unwrap();
        manager
            .set_tab_override(2, ZoomLevel::new(125).unwrap(), None, false)
            .unwrap();

        // Updating an existing tab override at capacity succeeds.
        manager
            .set_tab_override(1, ZoomLevel::new(150).unwrap(), None, false)
            .unwrap();

        assert_eq!(
            manager.set_tab_override(3, ZoomLevel::new(175).unwrap(), None, false),
            Err(ZoomError::TabOverridesCapacityReached { max: 2 })
        );

        assert!(manager.clear_tab_zoom(1));
        assert!(!manager.clear_tab_zoom(1));
        manager
            .set_tab_override(3, ZoomLevel::new(175).unwrap(), None, false)
            .unwrap();
    }

    #[test]
    fn matching_default_clears_redundant_non_private_overrides() {
        let mut manager = ZoomManager::new();
        let zoomed = manager.zoom_in_tab(1, Some("example.com"), false).unwrap();
        assert_eq!(zoomed.level.percent(), 110);
        assert_eq!(manager.site_override_count(), 1);

        let zoomed_back = manager.zoom_out_tab(1, Some("example.com"), false).unwrap();
        assert_eq!(zoomed_back.level.percent(), 100);
        assert_eq!(zoomed_back.source, ZoomSource::Default);
        assert_eq!(manager.site_override_count(), 0);

        manager
            .set_site_zoom("a.example", ZoomLevel::new(125).unwrap(), None, false)
            .unwrap();
        assert!(manager.remove_site_zoom("a.example").unwrap());
        assert!(!manager.remove_site_zoom("a.example").unwrap());
        manager
            .set_site_zoom("b.example", ZoomLevel::new(150).unwrap(), None, false)
            .unwrap();
        assert_eq!(manager.clear_site_zooms(), 1);
    }

    #[test]
    fn with_limits_rejects_zero_capacities() {
        assert_eq!(
            ZoomManager::with_limits(ZoomLimits {
                max_site_overrides: 0,
                max_tab_overrides: 1,
            })
            .unwrap_err(),
            ZoomError::MaxSiteOverridesZero
        );
        assert_eq!(
            ZoomManager::with_limits(ZoomLimits {
                max_site_overrides: 1,
                max_tab_overrides: 0,
            })
            .unwrap_err(),
            ZoomError::MaxTabOverridesZero
        );
    }

    #[test]
    fn zoom_error_and_level_display_formatting() {
        assert_eq!(ZoomLevel::new(125).unwrap().to_string(), "125%");
        assert_eq!(
            ZoomError::OutOfRange {
                percent: 10,
                min: 25,
                max: 500
            }
            .to_string(),
            "zoom level 10% is outside 25%..=500%"
        );
        assert_eq!(
            ZoomError::TabOverridesCapacityReached { max: 4 }.to_string(),
            "tab zoom override capacity reached (4)"
        );
    }
}
