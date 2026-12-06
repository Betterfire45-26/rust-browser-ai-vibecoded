//! In-memory browser tab strip and per-tab navigation load-lifecycle state.

use std::fmt;

use crate::navigation::{
    resolve_address_input, AddressBarAction, NavigationError, NavigationHistory, ValidatedUrl,
};

pub const DEFAULT_MAX_TABS: usize = 256;
pub const DEFAULT_TAB_HISTORY_CAPACITY: usize = 128;
pub const MAX_TITLE_BYTES: usize = 512;
pub const MAX_ERROR_REASON_BYTES: usize = 1024;
pub const DEFAULT_NEW_TAB_TITLE: &str = "New Tab";

/// Non-zero identifier assigned monotonically to tabs within a [`TabManager`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(u64);

impl TabId {
    pub const fn new(raw: u64) -> Option<Self> {
        if raw == 0 {
            None
        } else {
            Some(Self(raw))
        }
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for TabId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabError {
    MaxTabsZero,
    HistoryCapacityZero,
    TooManyTabs { max: usize },
    TabNotFound(TabId),
    InvalidIndex { index: usize, len: usize },
    Navigation(NavigationError),
    CannotGoBack(TabId),
    CannotGoForward(TabId),
    NothingToReload(TabId),
    NotLoading(TabId),
    InvalidProgress(u8),
    EmptyErrorReason,
}

impl From<NavigationError> for TabError {
    fn from(err: NavigationError) -> Self {
        Self::Navigation(err)
    }
}

impl fmt::Display for TabError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaxTabsZero => write!(f, "maximum tab count must be greater than zero"),
            Self::HistoryCapacityZero => {
                write!(f, "tab history capacity must be greater than zero")
            }
            Self::TooManyTabs { max } => write!(f, "tab limit of {max} reached"),
            Self::TabNotFound(id) => write!(f, "tab {id} does not exist"),
            Self::InvalidIndex { index, len } => {
                write!(f, "tab index {index} is out of bounds for length {len}")
            }
            Self::Navigation(err) => write!(f, "navigation error: {err}"),
            Self::CannotGoBack(id) => write!(f, "tab {id} has no back history entry"),
            Self::CannotGoForward(id) => write!(f, "tab {id} has no forward history entry"),
            Self::NothingToReload(id) => write!(f, "tab {id} has no URL to reload"),
            Self::NotLoading(id) => write!(f, "tab {id} is not currently loading"),
            Self::InvalidProgress(value) => write!(f, "load progress {value}% exceeds 100%"),
            Self::EmptyErrorReason => write!(f, "error reason must not be empty"),
        }
    }
}

impl std::error::Error for TabError {}

/// Distinguishes how an in-flight load affects session history once committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadKind {
    NewNavigation,
    Reload,
    HistoryTraversal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadState {
    Idle,
    Loading {
        url: ValidatedUrl,
        kind: LoadKind,
        progress_percent: u8,
    },
    Error {
        url: ValidatedUrl,
        kind: LoadKind,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabAddressOutcome {
    StartedNavigation(ValidatedUrl),
    SearchQuery(String),
}

/// Represents a single browser tab's navigation history, privacy mode, and load state.
#[derive(Debug)]
pub struct Tab {
    id: TabId,
    title: String,
    history: NavigationHistory,
    load_state: LoadState,
    is_private: bool,
}

impl Tab {
    fn new(
        id: TabId,
        initial_url: Option<ValidatedUrl>,
        history_capacity: usize,
        is_private: bool,
    ) -> Result<Self, TabError> {
        let history = NavigationHistory::new(history_capacity)?;
        let (title, load_state) = match initial_url {
            Some(url) => (
                default_title_for_url(&url),
                LoadState::Loading {
                    url,
                    kind: LoadKind::NewNavigation,
                    progress_percent: 0,
                },
            ),
            None => (DEFAULT_NEW_TAB_TITLE.to_string(), LoadState::Idle),
        };

        Ok(Self {
            id,
            title,
            history,
            load_state,
            is_private,
        })
    }

    pub fn id(&self) -> TabId {
        self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn is_private(&self) -> bool {
        self.is_private
    }

    pub fn current_url(&self) -> Option<&ValidatedUrl> {
        self.history.current()
    }

    pub fn history(&self) -> &NavigationHistory {
        &self.history
    }

    pub fn load_state(&self) -> &LoadState {
        &self.load_state
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.load_state, LoadState::Loading { .. })
    }

    pub fn can_go_back(&self) -> bool {
        self.history.can_go_back()
    }

    pub fn can_go_forward(&self) -> bool {
        self.history.can_go_forward()
    }

    /// Starts loading a validated URL as a new navigation entry.
    pub fn navigate(&mut self, url: ValidatedUrl) {
        self.load_state = LoadState::Loading {
            url,
            kind: LoadKind::NewNavigation,
            progress_percent: 0,
        };
    }

    /// Resolves raw address-bar input and starts navigation if a URL was produced.
    pub fn submit_address_input(&mut self, input: &str) -> Result<TabAddressOutcome, TabError> {
        match resolve_address_input(input)? {
            AddressBarAction::Navigate(url) => {
                self.navigate(url.clone());
                Ok(TabAddressOutcome::StartedNavigation(url))
            }
            AddressBarAction::Search(query) => Ok(TabAddressOutcome::SearchQuery(query)),
        }
    }

    /// Updates progress (`0..=100`) for an active load.
    pub fn update_progress(&mut self, progress_percent: u8) -> Result<(), TabError> {
        if progress_percent > 100 {
            return Err(TabError::InvalidProgress(progress_percent));
        }
        match &mut self.load_state {
            LoadState::Loading {
                progress_percent: current,
                ..
            } => {
                *current = progress_percent;
                Ok(())
            }
            _ => Err(TabError::NotLoading(self.id)),
        }
    }

    /// Commits an active load, updating history for new navigations and sanitizing the title.
    pub fn finish_load(&mut self, title: Option<&str>) -> Result<ValidatedUrl, TabError> {
        let (url, kind) = match &self.load_state {
            LoadState::Loading { url, kind, .. } => (url.clone(), *kind),
            _ => return Err(TabError::NotLoading(self.id)),
        };

        if kind == LoadKind::NewNavigation {
            self.history.navigate(url.clone());
        }

        self.title = title
            .map(|raw| sanitize_single_line(raw, MAX_TITLE_BYTES))
            .filter(|cleaned| !cleaned.is_empty())
            .unwrap_or_else(|| default_title_for_url(&url));
        self.load_state = LoadState::Idle;
        Ok(url)
    }

    /// Transitions an active load into an error-page state without committing uncommitted URLs.
    pub fn fail_load(&mut self, reason: &str) -> Result<ValidatedUrl, TabError> {
        let (url, kind) = match &self.load_state {
            LoadState::Loading { url, kind, .. } => (url.clone(), *kind),
            _ => return Err(TabError::NotLoading(self.id)),
        };

        let sanitized_reason = sanitize_single_line(reason, MAX_ERROR_REASON_BYTES);
        if sanitized_reason.is_empty() {
            return Err(TabError::EmptyErrorReason);
        }

        let label = default_title_for_url(&url);
        self.title = truncate_utf8_bytes(&format!("Error: {label}"), MAX_TITLE_BYTES).to_string();
        self.load_state = LoadState::Error {
            url: url.clone(),
            kind,
            reason: sanitized_reason,
        };
        Ok(url)
    }

    /// Cancels an active load, returning to `Idle` while leaving committed history intact.
    pub fn stop_load(&mut self) -> Result<ValidatedUrl, TabError> {
        let url = match &self.load_state {
            LoadState::Loading { url, .. } => url.clone(),
            _ => return Err(TabError::NotLoading(self.id)),
        };
        self.load_state = LoadState::Idle;
        Ok(url)
    }

    /// Reloads the in-flight, failed, or currently committed URL for this tab.
    pub fn reload(&mut self) -> Result<ValidatedUrl, TabError> {
        let (target, kind) = match &self.load_state {
            LoadState::Loading { url, kind, .. } | LoadState::Error { url, kind, .. } => {
                (url.clone(), *kind)
            }
            LoadState::Idle => {
                let Some(url) = self.history.current().cloned() else {
                    return Err(TabError::NothingToReload(self.id));
                };
                (url, LoadKind::Reload)
            }
        };

        self.load_state = LoadState::Loading {
            url: target.clone(),
            kind,
            progress_percent: 0,
        };
        Ok(target)
    }

    /// Steps back in tab history and begins loading the target URL.
    pub fn go_back(&mut self) -> Result<ValidatedUrl, TabError> {
        let Some(url) = self.history.go_back().cloned() else {
            return Err(TabError::CannotGoBack(self.id));
        };
        self.load_state = LoadState::Loading {
            url: url.clone(),
            kind: LoadKind::HistoryTraversal,
            progress_percent: 0,
        };
        Ok(url)
    }

    /// Steps forward in tab history and begins loading the target URL.
    pub fn go_forward(&mut self) -> Result<ValidatedUrl, TabError> {
        let Some(url) = self.history.go_forward().cloned() else {
            return Err(TabError::CannotGoForward(self.id));
        };
        self.load_state = LoadState::Loading {
            url: url.clone(),
            kind: LoadKind::HistoryTraversal,
            progress_percent: 0,
        };
        Ok(url)
    }
}

/// Bounded collection of browser tabs with active-tab tracking.
#[derive(Debug)]
pub struct TabManager {
    tabs: Vec<Tab>,
    active_tab_id: Option<TabId>,
    next_tab_id: u64,
    max_tabs: usize,
    history_capacity_per_tab: usize,
}

impl Default for TabManager {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active_tab_id: None,
            next_tab_id: 1,
            max_tabs: DEFAULT_MAX_TABS,
            history_capacity_per_tab: DEFAULT_TAB_HISTORY_CAPACITY,
        }
    }
}

impl TabManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_limits(max_tabs: usize, history_capacity_per_tab: usize) -> Result<Self, TabError> {
        if max_tabs == 0 {
            return Err(TabError::MaxTabsZero);
        }
        if history_capacity_per_tab == 0 {
            return Err(TabError::HistoryCapacityZero);
        }
        Ok(Self {
            tabs: Vec::new(),
            active_tab_id: None,
            next_tab_id: 1,
            max_tabs,
            history_capacity_per_tab,
        })
    }

    pub fn max_tabs(&self) -> usize {
        self.max_tabs
    }

    pub fn history_capacity_per_tab(&self) -> usize {
        self.history_capacity_per_tab
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn active_tab_id(&self) -> Option<TabId> {
        self.active_tab_id
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        let id = self.active_tab_id?;
        self.tab(id)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let id = self.active_tab_id?;
        self.tab_mut(id)
    }

    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    /// Opens a new tab, activating it when `activate` is true or when no active tab exists.
    pub fn open_tab(
        &mut self,
        initial_url: Option<ValidatedUrl>,
        is_private: bool,
        activate: bool,
    ) -> Result<TabId, TabError> {
        if self.tabs.len() >= self.max_tabs {
            return Err(TabError::TooManyTabs { max: self.max_tabs });
        }

        let Some(next_id) = self.next_tab_id.checked_add(1) else {
            return Err(TabError::TooManyTabs { max: self.max_tabs });
        };

        let id = TabId(self.next_tab_id);
        self.next_tab_id = next_id;

        let tab = Tab::new(id, initial_url, self.history_capacity_per_tab, is_private)?;
        self.tabs.push(tab);

        if activate || self.active_tab_id.is_none() {
            self.active_tab_id = Some(id);
        }

        Ok(id)
    }

    pub fn set_active_tab(&mut self, id: TabId) -> Result<(), TabError> {
        if self.tabs.iter().any(|tab| tab.id == id) {
            self.active_tab_id = Some(id);
            Ok(())
        } else {
            Err(TabError::TabNotFound(id))
        }
    }

    /// Closes the specified tab and selects an adjacent tab if the active tab was closed.
    pub fn close_tab(&mut self, id: TabId) -> Result<Tab, TabError> {
        let idx = self.tab_index(id)?;
        let removed = self.tabs.remove(idx);

        if self.active_tab_id == Some(id) {
            self.active_tab_id = if self.tabs.is_empty() {
                None
            } else if idx < self.tabs.len() {
                Some(self.tabs[idx].id)
            } else {
                Some(self.tabs[idx - 1].id)
            };
        }

        Ok(removed)
    }

    /// Moves a tab to `new_index`, preserving active-tab selection.
    pub fn move_tab(&mut self, id: TabId, new_index: usize) -> Result<(), TabError> {
        let old_index = self.tab_index(id)?;
        if new_index >= self.tabs.len() {
            return Err(TabError::InvalidIndex {
                index: new_index,
                len: self.tabs.len(),
            });
        }
        if old_index != new_index {
            let tab = self.tabs.remove(old_index);
            self.tabs.insert(new_index, tab);
        }
        Ok(())
    }

    /// Closes all private tabs and returns how many were removed.
    pub fn close_private_tabs(&mut self) -> usize {
        let before = self.tabs.len();
        self.tabs.retain(|tab| !tab.is_private);
        let closed = before - self.tabs.len();

        if let Some(active_id) = self.active_tab_id {
            let still_present = self.tabs.iter().any(|tab| tab.id == active_id);
            if !still_present {
                self.active_tab_id = self.tabs.first().map(|tab| tab.id);
            }
        }

        closed
    }

    fn tab_index(&self, id: TabId) -> Result<usize, TabError> {
        let pos = self.tabs.iter().position(|tab| tab.id == id);
        pos.ok_or(TabError::TabNotFound(id))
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
    truncate_utf8_bytes(cleaned.trim(), max_bytes).to_string()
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

    fn url(raw: &str) -> ValidatedUrl {
        ValidatedUrl::parse(raw).unwrap()
    }

    #[test]
    fn tab_id_rejects_zero_and_formats() {
        assert_eq!(TabId::new(0), None);
        let id = TabId::new(42).unwrap();
        assert_eq!(id.get(), 42);
        assert_eq!(id.to_string(), "42");
    }

    #[test]
    fn tab_manager_validates_limits_and_tracks_active_tab() {
        assert_eq!(
            TabManager::with_limits(0, 8).unwrap_err(),
            TabError::MaxTabsZero
        );
        assert_eq!(
            TabManager::with_limits(8, 0).unwrap_err(),
            TabError::HistoryCapacityZero
        );

        let mut manager = TabManager::with_limits(3, 4).unwrap();
        assert!(manager.is_empty());
        assert_eq!(manager.active_tab_id(), None);

        let t1 = manager.open_tab(None, false, false).unwrap();
        assert_eq!(manager.active_tab_id(), Some(t1));

        let t2 = manager
            .open_tab(Some(url("https://example.com/two")), false, false)
            .unwrap();
        assert_eq!(manager.active_tab_id(), Some(t1));

        let t3 = manager.open_tab(None, true, true).unwrap();
        assert_eq!(manager.active_tab_id(), Some(t3));
        assert_eq!(manager.len(), 3);

        assert_eq!(
            manager.open_tab(None, false, true),
            Err(TabError::TooManyTabs { max: 3 })
        );

        manager.set_active_tab(t2).unwrap();
        assert_eq!(manager.active_tab_id(), Some(t2));

        let bogus = TabId::new(999).unwrap();
        assert_eq!(
            manager.set_active_tab(bogus),
            Err(TabError::TabNotFound(bogus))
        );

        // Closing active middle tab activates the next tab (t3).
        let closed_t2 = manager.close_tab(t2).unwrap();
        assert_eq!(closed_t2.id(), t2);
        assert_eq!(manager.active_tab_id(), Some(t3));

        // Closing active last tab falls back to previous tab (t1).
        manager.close_tab(t3).unwrap();
        assert_eq!(manager.active_tab_id(), Some(t1));

        // Closing final tab clears active selection.
        manager.close_tab(t1).unwrap();
        assert_eq!(manager.active_tab_id(), None);
        assert!(manager.is_empty());
        assert_eq!(
            manager.close_tab(t1).unwrap_err(),
            TabError::TabNotFound(t1)
        );
    }

    #[test]
    fn tab_manager_reorders_tabs_and_closes_private_tabs() {
        let mut manager = TabManager::new();
        let t1 = manager.open_tab(None, false, true).unwrap();
        let t2 = manager.open_tab(None, true, true).unwrap();
        let t3 = manager.open_tab(None, false, false).unwrap();

        manager.move_tab(t3, 0).unwrap();
        let order: Vec<TabId> = manager.tabs().iter().map(Tab::id).collect();
        assert_eq!(order, vec![t3, t1, t2]);
        assert_eq!(manager.active_tab_id(), Some(t2));

        assert_eq!(
            manager.move_tab(t1, 3),
            Err(TabError::InvalidIndex { index: 3, len: 3 })
        );
        let missing = TabId::new(77).unwrap();
        assert_eq!(
            manager.move_tab(missing, 0),
            Err(TabError::TabNotFound(missing))
        );

        let closed = manager.close_private_tabs();
        assert_eq!(closed, 1);
        let remaining: Vec<TabId> = manager.tabs().iter().map(Tab::id).collect();
        assert_eq!(remaining, vec![t3, t1]);
        assert_eq!(manager.active_tab_id(), Some(t3));
    }

    #[test]
    fn tab_address_bar_progress_and_title_sanitization() {
        let mut manager = TabManager::new();
        let id = manager.open_tab(None, false, true).unwrap();
        let tab = manager.active_tab_mut().unwrap();

        assert_eq!(tab.title(), DEFAULT_NEW_TAB_TITLE);
        assert_eq!(tab.current_url(), None);
        assert_eq!(tab.reload(), Err(TabError::NothingToReload(id)));
        assert_eq!(tab.update_progress(10), Err(TabError::NotLoading(id)));

        let search = tab.submit_address_input("  rust browser engine ").unwrap();
        assert_eq!(
            search,
            TabAddressOutcome::SearchQuery("rust browser engine".to_string())
        );
        assert!(!tab.is_loading());

        assert_eq!(
            tab.submit_address_input("javascript:alert(1)"),
            Err(TabError::Navigation(NavigationError::BlockedScheme(
                "javascript".to_string()
            )))
        );

        let nav = tab.submit_address_input("example.com/docs").unwrap();
        let expected = url("https://example.com/docs");
        assert_eq!(nav, TabAddressOutcome::StartedNavigation(expected.clone()));
        assert!(tab.is_loading());

        tab.update_progress(65).unwrap();
        assert_eq!(
            tab.load_state(),
            &LoadState::Loading {
                url: expected.clone(),
                kind: LoadKind::NewNavigation,
                progress_percent: 65,
            }
        );
        assert_eq!(
            tab.update_progress(101),
            Err(TabError::InvalidProgress(101))
        );

        let finished = tab.finish_load(Some("  Docs\nTitle\x07\tPage  ")).unwrap();
        assert_eq!(finished, expected);
        assert_eq!(tab.load_state(), &LoadState::Idle);
        assert_eq!(tab.title(), "Docs Title Page");
        assert_eq!(tab.current_url(), Some(&expected));
    }

    #[test]
    fn tab_back_forward_reload_stop_and_error_lifecycle() {
        let mut manager = TabManager::new();
        let id = manager
            .open_tab(Some(url("https://one.example/")), false, true)
            .unwrap();
        let tab = manager.active_tab_mut().unwrap();

        tab.finish_load(None).unwrap();
        assert_eq!(tab.title(), "one.example");

        let two = url("https://two.example/page");
        tab.navigate(two.clone());
        tab.finish_load(Some("Two")).unwrap();
        assert!(tab.can_go_back());
        assert!(!tab.can_go_forward());

        // Going back loads page one without pushing a duplicate entry.
        let back_target = tab.go_back().unwrap();
        assert_eq!(back_target, url("https://one.example/"));
        tab.finish_load(Some("One")).unwrap();
        assert!(!tab.can_go_back());
        assert!(tab.can_go_forward());
        assert_eq!(tab.history().len(), 2);

        let fwd_target = tab.go_forward().unwrap();
        assert_eq!(fwd_target, two);
        tab.finish_load(Some("Two")).unwrap();
        assert_eq!(tab.history().len(), 2);

        // Stopping an uncommitted navigation preserves history at page two.
        let three = url("https://three.example/");
        tab.navigate(three.clone());
        assert_eq!(tab.stop_load().unwrap(), three);
        assert_eq!(tab.load_state(), &LoadState::Idle);
        assert_eq!(tab.current_url(), Some(&two));
        assert_eq!(tab.stop_load(), Err(TabError::NotLoading(id)));

        // Failing a new navigation records Error state; reloading retries and commits on success.
        tab.navigate(three.clone());
        assert_eq!(tab.fail_load(""), Err(TabError::EmptyErrorReason));
        assert!(tab.is_loading());

        assert_eq!(tab.fail_load("TLS\x00 handshake\nfailed").unwrap(), three);
        assert_eq!(
            tab.load_state(),
            &LoadState::Error {
                url: three.clone(),
                kind: LoadKind::NewNavigation,
                reason: "TLS handshake failed".to_string(),
            }
        );
        assert_eq!(tab.current_url(), Some(&two));

        assert_eq!(tab.reload().unwrap(), three);
        tab.finish_load(Some("Three")).unwrap();
        assert_eq!(tab.current_url(), Some(&three));
        assert_eq!(tab.history().len(), 3);

        // Reloading a committed page does not duplicate history.
        assert_eq!(tab.reload().unwrap(), three);
        tab.finish_load(Some("Three Reloaded")).unwrap();
        assert_eq!(tab.history().len(), 3);
        assert_eq!(tab.title(), "Three Reloaded");
    }

    #[test]
    fn tab_truncates_multibyte_titles_and_error_reasons_on_utf8_boundaries() {
        let mut manager = TabManager::new();
        manager
            .open_tab(Some(url("https://example.com/")), false, true)
            .unwrap();
        let tab = manager.active_tab_mut().unwrap();

        let long_title = "🦀".repeat(200);
        tab.finish_load(Some(&long_title)).unwrap();
        assert!(tab.title().len() <= MAX_TITLE_BYTES);
        assert_eq!(tab.title().len() % 4, 0);

        tab.navigate(url("https://example.com/fail"));
        let long_reason = "é".repeat(800);
        tab.fail_load(&long_reason).unwrap();
        match tab.load_state() {
            LoadState::Error { reason, .. } => {
                assert!(reason.len() <= MAX_ERROR_REASON_BYTES);
                assert_eq!(reason.len() % 2, 0);
            }
            other => panic!("expected error load state, got {other:?}"),
        }
    }
}
