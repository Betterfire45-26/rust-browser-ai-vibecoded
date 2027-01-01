use std::fmt;

/// Default maximum number of simultaneously open windows.
pub const DEFAULT_MAX_WINDOWS: usize = 64;

/// Default maximum number of recently closed normal windows retained for reopening.
pub const DEFAULT_MAX_CLOSED_WINDOWS: usize = 32;

/// Minimum permitted window width in logical pixels.
pub const MIN_WINDOW_WIDTH: u32 = 320;

/// Minimum permitted window height in logical pixels.
pub const MIN_WINDOW_HEIGHT: u32 = 240;

/// Maximum permitted window width in logical pixels.
pub const MAX_WINDOW_WIDTH: u32 = 16_384;

/// Maximum permitted window height in logical pixels.
pub const MAX_WINDOW_HEIGHT: u32 = 16_384;

/// Minimum permitted window coordinate in logical pixels.
pub const MIN_WINDOW_COORD: i32 = -32_768;

/// Maximum permitted window coordinate in logical pixels.
pub const MAX_WINDOW_COORD: i32 = 32_768;

/// Default width for newly created windows.
pub const DEFAULT_WINDOW_WIDTH: u32 = 1280;

/// Default height for newly created windows.
pub const DEFAULT_WINDOW_HEIGHT: u32 = 800;

/// Default maximum UTF-8 byte length for sanitized window titles.
pub const MAX_WINDOW_TITLE_BYTES: usize = 256;

/// Fallback title when a window title is omitted or empty after sanitization.
pub const DEFAULT_WINDOW_TITLE: &str = "New Window";

/// Opaque non-zero identifier for an open browser window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(u64);

impl WindowId {
    /// Creates a `WindowId` from a raw non-zero value.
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

impl fmt::Display for WindowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Classification of a browser window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WindowKind {
    /// Standard persistent-profile browser window.
    #[default]
    Normal,
    /// Ephemeral private-browsing window excluded from closed-window history.
    Private,
    /// Auxiliary popup window excluded from closed-window history.
    Popup,
}

impl WindowKind {
    /// Returns `true` for private-browsing windows.
    pub const fn is_private(self) -> bool {
        matches!(self, Self::Private)
    }
}

/// Presentation state of a browser window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WindowState {
    #[default]
    Normal,
    Minimized,
    Maximized,
    Fullscreen,
}

/// Validated window position and size in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl WindowBounds {
    /// Validates and constructs window bounds within permitted coordinate and size ranges.
    pub fn new(x: i32, y: i32, width: u32, height: u32) -> Result<Self, WindowError> {
        if !(MIN_WINDOW_COORD..=MAX_WINDOW_COORD).contains(&x)
            || !(MIN_WINDOW_COORD..=MAX_WINDOW_COORD).contains(&y)
        {
            return Err(WindowError::CoordinatesOutOfBounds { x, y });
        }
        if !(MIN_WINDOW_WIDTH..=MAX_WINDOW_WIDTH).contains(&width)
            || !(MIN_WINDOW_HEIGHT..=MAX_WINDOW_HEIGHT).contains(&height)
        {
            return Err(WindowError::DimensionsOutOfBounds { width, height });
        }
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }

    /// Returns the right edge coordinate (`x + width`).
    pub const fn right(self) -> i32 {
        self.x + self.width as i32
    }

    /// Returns the bottom edge coordinate (`y + height`).
    pub const fn bottom(self) -> i32 {
        self.y + self.height as i32
    }
}

impl Default for WindowBounds {
    fn default() -> Self {
        Self {
            x: 100,
            y: 100,
            width: DEFAULT_WINDOW_WIDTH,
            height: DEFAULT_WINDOW_HEIGHT,
        }
    }
}

/// Configurable capacity and sizing limits for [`WindowManager`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowLimits {
    pub max_windows: usize,
    pub max_closed_windows: usize,
    pub max_title_bytes: usize,
}

impl Default for WindowLimits {
    fn default() -> Self {
        Self {
            max_windows: DEFAULT_MAX_WINDOWS,
            max_closed_windows: DEFAULT_MAX_CLOSED_WINDOWS,
            max_title_bytes: MAX_WINDOW_TITLE_BYTES,
        }
    }
}

/// Errors produced by window validation and lifecycle operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowError {
    MaxWindowsZero,
    MaxTitleBytesZero,
    MaxWindowsReached { max: usize },
    WindowNotFound(WindowId),
    NoClosedWindows,
    CoordinatesOutOfBounds { x: i32, y: i32 },
    DimensionsOutOfBounds { width: u32, height: u32 },
    IdExhausted,
}

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaxWindowsZero => write!(f, "max_windows must be greater than zero"),
            Self::MaxTitleBytesZero => write!(f, "max_title_bytes must be greater than zero"),
            Self::MaxWindowsReached { max } => {
                write!(f, "maximum open window limit ({max}) reached")
            }
            Self::WindowNotFound(id) => write!(f, "window {id} not found"),
            Self::NoClosedWindows => write!(f, "no closed windows available to reopen"),
            Self::CoordinatesOutOfBounds { x, y } => {
                write!(f, "window coordinates ({x}, {y}) are out of bounds")
            }
            Self::DimensionsOutOfBounds { width, height } => {
                write!(f, "window dimensions ({width}x{height}) are out of bounds")
            }
            Self::IdExhausted => write!(f, "window ID space exhausted"),
        }
    }
}

impl std::error::Error for WindowError {}

/// In-memory metadata for an open browser window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    id: WindowId,
    kind: WindowKind,
    state: WindowState,
    pre_fullscreen_state: WindowState,
    bounds: WindowBounds,
    restore_bounds: WindowBounds,
    title: String,
    is_focused: bool,
    always_on_top: bool,
}

impl Window {
    /// Returns the window's unique identifier.
    pub const fn id(&self) -> WindowId {
        self.id
    }

    /// Returns the window kind.
    pub const fn kind(&self) -> WindowKind {
        self.kind
    }

    /// Returns `true` if this is a private-browsing window.
    pub const fn is_private(&self) -> bool {
        self.kind.is_private()
    }

    /// Returns the current presentation state.
    pub const fn state(&self) -> WindowState {
        self.state
    }

    /// Returns the active window bounds.
    pub const fn bounds(&self) -> WindowBounds {
        self.bounds
    }

    /// Returns the bounds restored when leaving maximized, minimized, or fullscreen states.
    pub const fn restore_bounds(&self) -> WindowBounds {
        self.restore_bounds
    }

    /// Returns the sanitized window title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns `true` if this window currently holds focus.
    pub const fn is_focused(&self) -> bool {
        self.is_focused
    }

    /// Returns `true` if this window is pinned above other windows.
    pub const fn always_on_top(&self) -> bool {
        self.always_on_top
    }

    fn apply_state(&mut self, next_state: WindowState) {
        if self.state == WindowState::Normal && next_state != WindowState::Normal {
            self.restore_bounds = self.bounds;
        }

        match next_state {
            WindowState::Normal => {
                self.state = WindowState::Normal;
                self.bounds = self.restore_bounds;
                self.pre_fullscreen_state = WindowState::Normal;
            }
            WindowState::Minimized => {
                self.state = WindowState::Minimized;
            }
            WindowState::Maximized => {
                self.state = WindowState::Maximized;
            }
            WindowState::Fullscreen => {
                if self.state != WindowState::Fullscreen {
                    self.pre_fullscreen_state = if self.state == WindowState::Maximized {
                        WindowState::Maximized
                    } else {
                        WindowState::Normal
                    };
                }
                self.state = WindowState::Fullscreen;
            }
        }
    }

    fn exit_fullscreen(&mut self) {
        if self.state == WindowState::Fullscreen {
            let target = self.pre_fullscreen_state;
            self.apply_state(target);
        }
    }
}

/// Snapshot of a closed normal window stored for reopening.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedWindow {
    pub kind: WindowKind,
    pub restore_state: WindowState,
    pub bounds: WindowBounds,
    pub title: String,
}

/// Bounded in-memory manager for open browser windows, focus order, and closed-window restore.
#[derive(Debug, Clone)]
pub struct WindowManager {
    windows: Vec<Window>,
    focus_order: Vec<WindowId>,
    closed_windows: Vec<ClosedWindow>,
    next_window_id: u64,
    limits: WindowLimits,
}

impl Default for WindowManager {
    fn default() -> Self {
        Self {
            windows: Vec::new(),
            focus_order: Vec::new(),
            closed_windows: Vec::new(),
            next_window_id: 1,
            limits: WindowLimits::default(),
        }
    }
}

impl WindowManager {
    /// Creates an empty window manager with [`WindowLimits::default`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty window manager with explicit validated limits.
    pub fn with_limits(limits: WindowLimits) -> Result<Self, WindowError> {
        if limits.max_windows == 0 {
            return Err(WindowError::MaxWindowsZero);
        }
        if limits.max_title_bytes == 0 {
            return Err(WindowError::MaxTitleBytesZero);
        }
        Ok(Self {
            windows: Vec::new(),
            focus_order: Vec::new(),
            closed_windows: Vec::new(),
            next_window_id: 1,
            limits,
        })
    }

    /// Returns the configured limits.
    pub const fn limits(&self) -> WindowLimits {
        self.limits
    }

    /// Returns all open windows in creation order.
    pub fn windows(&self) -> &[Window] {
        &self.windows
    }

    /// Returns the number of currently open windows.
    pub fn len(&self) -> usize {
        self.windows.len()
    }

    /// Returns `true` if no windows are currently open.
    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    /// Looks up an open window by ID.
    pub fn window(&self, id: WindowId) -> Option<&Window> {
        self.windows.iter().find(|window| window.id == id)
    }

    /// Returns the ID of the currently focused window, if any.
    pub fn active_window_id(&self) -> Option<WindowId> {
        self.focus_order.last().copied()
    }

    /// Returns a reference to the currently focused window, if any.
    pub fn active_window(&self) -> Option<&Window> {
        let id = self.active_window_id()?;
        self.window(id)
    }

    /// Returns open window IDs ordered from least-recently-focused to most-recently-focused.
    pub fn focus_order(&self) -> &[WindowId] {
        &self.focus_order
    }

    /// Returns recently closed normal windows ordered from oldest to most recently closed.
    pub fn closed_windows(&self) -> &[ClosedWindow] {
        &self.closed_windows
    }

    /// Opens a new browser window.
    ///
    /// When `focus` is `true` or no window is currently open, the new window becomes focused.
    pub fn open_window(
        &mut self,
        kind: WindowKind,
        bounds: Option<WindowBounds>,
        title: Option<&str>,
        focus: bool,
    ) -> Result<WindowId, WindowError> {
        self.open_window_with_state(kind, WindowState::Normal, bounds, title, focus)
    }

    fn open_window_with_state(
        &mut self,
        kind: WindowKind,
        initial_state: WindowState,
        bounds: Option<WindowBounds>,
        title: Option<&str>,
        focus: bool,
    ) -> Result<WindowId, WindowError> {
        if self.windows.len() >= self.limits.max_windows {
            return Err(WindowError::MaxWindowsReached {
                max: self.limits.max_windows,
            });
        }

        let id = self.allocate_window_id()?;
        let initial_bounds = bounds.unwrap_or_default();
        let sanitized_title = sanitize_title(title.unwrap_or(""), self.limits.max_title_bytes);
        let should_focus = focus || self.focus_order.is_empty();

        let mut window = Window {
            id,
            kind,
            state: WindowState::Normal,
            pre_fullscreen_state: WindowState::Normal,
            bounds: initial_bounds,
            restore_bounds: initial_bounds,
            title: sanitized_title,
            is_focused: should_focus,
            always_on_top: false,
        };
        if initial_state != WindowState::Normal {
            window.apply_state(initial_state);
        }

        if should_focus {
            for existing in &mut self.windows {
                existing.is_focused = false;
            }
            self.focus_order.push(id);
        } else {
            self.focus_order.insert(0, id);
        }

        self.windows.push(window);
        Ok(id)
    }

    /// Moves focus to the specified window without altering its [`WindowState`].
    pub fn focus_window(&mut self, id: WindowId) -> Result<(), WindowError> {
        if !self.windows.iter().any(|window| window.id == id) {
            return Err(WindowError::WindowNotFound(id));
        }

        self.focus_order.retain(|&existing| existing != id);
        self.focus_order.push(id);
        self.sync_focus_flags();
        Ok(())
    }

    /// Updates and sanitizes the title of an open window.
    pub fn set_window_title(&mut self, id: WindowId, title: &str) -> Result<(), WindowError> {
        let max_title_bytes = self.limits.max_title_bytes;
        let window = self.window_mut(id)?;
        window.title = sanitize_title(title, max_title_bytes);
        Ok(())
    }

    /// Updates the normal bounds of an open window.
    ///
    /// When the window is in [`WindowState::Normal`], both `bounds` and `restore_bounds` are
    /// updated; in other states, `restore_bounds` is updated for when the window returns to normal.
    pub fn set_window_bounds(
        &mut self,
        id: WindowId,
        bounds: WindowBounds,
    ) -> Result<(), WindowError> {
        let window = self.window_mut(id)?;
        window.restore_bounds = bounds;
        if window.state == WindowState::Normal {
            window.bounds = bounds;
        }
        Ok(())
    }

    /// Transitions an open window to a new presentation state.
    pub fn set_window_state(
        &mut self,
        id: WindowId,
        state: WindowState,
    ) -> Result<(), WindowError> {
        let window = self.window_mut(id)?;
        window.apply_state(state);
        Ok(())
    }

    /// Exits fullscreen back to the pre-fullscreen state (`Normal` or `Maximized`).
    pub fn exit_fullscreen(&mut self, id: WindowId) -> Result<(), WindowError> {
        let window = self.window_mut(id)?;
        window.exit_fullscreen();
        Ok(())
    }

    /// Sets whether an open window stays pinned above other windows.
    pub fn set_always_on_top(
        &mut self,
        id: WindowId,
        always_on_top: bool,
    ) -> Result<(), WindowError> {
        let window = self.window_mut(id)?;
        window.always_on_top = always_on_top;
        Ok(())
    }

    /// Closes the specified window, transferring focus to the most recently focused remaining window.
    ///
    /// Closed [`WindowKind::Normal`] windows are recorded on the bounded restore stack when
    /// `max_closed_windows > 0`. [`WindowKind::Private`] and [`WindowKind::Popup`] windows are
    /// never recorded.
    pub fn close_window(&mut self, id: WindowId) -> Result<Window, WindowError> {
        let idx = self
            .windows
            .iter()
            .position(|window| window.id == id)
            .ok_or(WindowError::WindowNotFound(id))?;

        let mut removed = self.windows.remove(idx);
        removed.is_focused = false;
        self.focus_order.retain(|&existing| existing != id);
        self.sync_focus_flags();

        if removed.kind == WindowKind::Normal && self.limits.max_closed_windows > 0 {
            let restore_state = match removed.state {
                WindowState::Fullscreen => removed.pre_fullscreen_state,
                WindowState::Minimized => WindowState::Normal,
                other => other,
            };
            if self.closed_windows.len() >= self.limits.max_closed_windows {
                self.closed_windows.remove(0);
            }
            self.closed_windows.push(ClosedWindow {
                kind: removed.kind,
                restore_state,
                bounds: removed.restore_bounds,
                title: removed.title.clone(),
            });
        }

        Ok(removed)
    }

    /// Reopens the most recently closed normal window and focuses it.
    pub fn reopen_last_closed(&mut self) -> Result<WindowId, WindowError> {
        if self.windows.len() >= self.limits.max_windows {
            return Err(WindowError::MaxWindowsReached {
                max: self.limits.max_windows,
            });
        }
        if self.closed_windows.is_empty() {
            return Err(WindowError::NoClosedWindows);
        }
        if WindowId::new(self.next_window_id).is_none() {
            return Err(WindowError::IdExhausted);
        }

        let closed = self.closed_windows.pop().ok_or(WindowError::NoClosedWindows)?;

        self.open_window_with_state(
            closed.kind,
            closed.restore_state,
            Some(closed.bounds),
            Some(&closed.title),
            true,
        )
    }

    /// Closes all open private windows without adding them to closed-window history.
    ///
    /// Returns the number of private windows closed.
    pub fn close_private_windows(&mut self) -> usize {
        let before = self.windows.len();
        self.windows.retain(|window| !window.is_private());
        let closed_count = before - self.windows.len();
        if closed_count > 0 {
            let windows = &self.windows;
            self.focus_order
                .retain(|id| windows.iter().any(|window| window.id == *id));
            self.sync_focus_flags();
        }
        closed_count
    }

    /// Clears the recently closed window restore stack.
    pub fn clear_closed_windows(&mut self) {
        self.closed_windows.clear();
    }

    fn allocate_window_id(&mut self) -> Result<WindowId, WindowError> {
        let raw = self.next_window_id;
        let id = WindowId::new(raw).ok_or(WindowError::IdExhausted)?;
        self.next_window_id = raw.checked_add(1).unwrap_or(0);
        Ok(id)
    }

    fn window_mut(&mut self, id: WindowId) -> Result<&mut Window, WindowError> {
        self.windows
            .iter_mut()
            .find(|window| window.id == id)
            .ok_or(WindowError::WindowNotFound(id))
    }

    fn sync_focus_flags(&mut self) {
        let active_id = self.focus_order.last().copied();
        for window in &mut self.windows {
            window.is_focused = Some(window.id) == active_id;
        }
    }
}

fn sanitize_title(raw: &str, max_bytes: usize) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(max_bytes));
    for ch in raw.chars() {
        if matches!(ch, '\n' | '\r' | '\t') {
            cleaned.push(' ');
        } else if !ch.is_control() {
            cleaned.push(ch);
        }
    }

    let trimmed = cleaned.trim();
    let bounded = truncate_utf8_bytes(trimmed, max_bytes).trim_end();
    if bounded.is_empty() {
        truncate_utf8_bytes(DEFAULT_WINDOW_TITLE, max_bytes).to_string()
    } else {
        bounded.to_string()
    }
}

fn truncate_utf8_bytes(input: &str, max_bytes: usize) -> &str {
    if input.len() <= max_bytes {
        return input;
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_reject_zero_values() {
        let err = WindowManager::with_limits(WindowLimits {
            max_windows: 0,
            ..WindowLimits::default()
        })
        .unwrap_err();
        assert_eq!(err, WindowError::MaxWindowsZero);

        let err = WindowManager::with_limits(WindowLimits {
            max_title_bytes: 0,
            ..WindowLimits::default()
        })
        .unwrap_err();
        assert_eq!(err, WindowError::MaxTitleBytesZero);
    }

    #[test]
    fn bounds_validation_enforces_coordinate_and_dimension_limits() {
        let ok = WindowBounds::new(-100, 50, 800, 600).unwrap();
        assert_eq!(ok.right(), 700);
        assert_eq!(ok.bottom(), 650);

        assert_eq!(
            WindowBounds::new(MIN_WINDOW_COORD - 1, 0, 800, 600).unwrap_err(),
            WindowError::CoordinatesOutOfBounds {
                x: MIN_WINDOW_COORD - 1,
                y: 0
            }
        );
        assert_eq!(
            WindowBounds::new(0, MAX_WINDOW_COORD + 1, 800, 600).unwrap_err(),
            WindowError::CoordinatesOutOfBounds {
                x: 0,
                y: MAX_WINDOW_COORD + 1
            }
        );
        assert_eq!(
            WindowBounds::new(0, 0, MIN_WINDOW_WIDTH - 1, 600).unwrap_err(),
            WindowError::DimensionsOutOfBounds {
                width: MIN_WINDOW_WIDTH - 1,
                height: 600
            }
        );
        assert_eq!(
            WindowBounds::new(0, 0, 800, MAX_WINDOW_HEIGHT + 1).unwrap_err(),
            WindowError::DimensionsOutOfBounds {
                width: 800,
                height: MAX_WINDOW_HEIGHT + 1
            }
        );
    }

    #[test]
    fn open_focus_and_mru_fallback_on_close() {
        let mut manager = WindowManager::new();
        let w1 = manager.open_window(WindowKind::Normal, None, Some("First"), true).unwrap();
        let w2 = manager.open_window(WindowKind::Normal, None, Some("Second"), true).unwrap();
        let w3 = manager.open_window(WindowKind::Normal, None, Some("Background"), false).unwrap();

        assert_eq!(manager.active_window_id(), Some(w2));
        assert!(manager.window(w2).unwrap().is_focused());
        assert!(!manager.window(w1).unwrap().is_focused());
        assert!(!manager.window(w3).unwrap().is_focused());
        assert_eq!(manager.focus_order(), &[w3, w1, w2]);

        manager.focus_window(w3).unwrap();
        assert_eq!(manager.active_window_id(), Some(w3));
        assert_eq!(manager.focus_order(), &[w1, w2, w3]);

        manager.close_window(w3).unwrap();
        assert_eq!(manager.active_window_id(), Some(w2));
        assert!(manager.window(w2).unwrap().is_focused());
        assert!(!manager.window(w1).unwrap().is_focused());
    }

    #[test]
    fn window_limit_is_enforced() {
        let mut manager = WindowManager::with_limits(WindowLimits {
            max_windows: 2,
            ..WindowLimits::default()
        })
        .unwrap();

        manager.open_window(WindowKind::Normal, None, None, true).unwrap();
        manager.open_window(WindowKind::Normal, None, None, true).unwrap();

        let err = manager.open_window(WindowKind::Normal, None, None, true).unwrap_err();
        assert_eq!(err, WindowError::MaxWindowsReached { max: 2 });
    }

    #[test]
    fn title_sanitization_strips_controls_and_preserves_utf8_boundaries() {
        let mut manager = WindowManager::with_limits(WindowLimits {
            max_title_bytes: 10,
            ..WindowLimits::default()
        })
        .unwrap();

        let w1 = manager
            .open_window(WindowKind::Normal, None, Some("  \x00\x1b\n\t  "), true)
            .unwrap();
        assert_eq!(manager.window(w1).unwrap().title(), "New Window");

        manager.set_window_title(w1, "🦀🦀🦀🦀").unwrap();
        // Each crab emoji is 4 bytes, so 10 bytes fits 2 crabs (8 bytes).
        assert_eq!(manager.window(w1).unwrap().title(), "🦀🦀");

        manager.set_window_title(w1, "A\nB\x07C").unwrap();
        assert_eq!(manager.window(w1).unwrap().title(), "A BC");
    }

    #[test]
    fn state_transitions_and_restore_bounds_behave_consistently() {
        let mut manager = WindowManager::new();
        let initial = WindowBounds::new(40, 60, 1024, 768).unwrap();
        let w1 = manager.open_window(WindowKind::Normal, Some(initial), Some("Docs"), true).unwrap();

        manager.set_window_state(w1, WindowState::Maximized).unwrap();
        assert_eq!(manager.window(w1).unwrap().state(), WindowState::Maximized);
        assert_eq!(manager.window(w1).unwrap().restore_bounds(), initial);

        // Entering fullscreen from maximized remembers pre_fullscreen_state = Maximized.
        manager.set_window_state(w1, WindowState::Fullscreen).unwrap();
        assert_eq!(manager.window(w1).unwrap().state(), WindowState::Fullscreen);

        manager.exit_fullscreen(w1).unwrap();
        assert_eq!(manager.window(w1).unwrap().state(), WindowState::Maximized);

        // Updating bounds while maximized updates restore_bounds without dropping Maximized.
        let updated = WindowBounds::new(120, 140, 900, 700).unwrap();
        manager.set_window_bounds(w1, updated).unwrap();
        assert_eq!(manager.window(w1).unwrap().bounds(), initial);
        assert_eq!(manager.window(w1).unwrap().restore_bounds(), updated);

        manager.set_window_state(w1, WindowState::Normal).unwrap();
        assert_eq!(manager.window(w1).unwrap().state(), WindowState::Normal);
        assert_eq!(manager.window(w1).unwrap().bounds(), updated);
    }

    #[test]
    fn closed_normal_windows_are_bounded_and_reopen_in_lifo_order() {
        let mut manager = WindowManager::with_limits(WindowLimits {
            max_windows: 4,
            max_closed_windows: 2,
            max_title_bytes: MAX_WINDOW_TITLE_BYTES,
        })
        .unwrap();

        let b1 = WindowBounds::new(10, 10, 640, 480).unwrap();
        let b2 = WindowBounds::new(20, 20, 800, 600).unwrap();
        let b3 = WindowBounds::new(30, 30, 1000, 700).unwrap();

        let w1 = manager.open_window(WindowKind::Normal, Some(b1), Some("One"), true).unwrap();
        let w2 = manager.open_window(WindowKind::Normal, Some(b2), Some("Two"), true).unwrap();
        let w3 = manager.open_window(WindowKind::Normal, Some(b3), Some("Three"), true).unwrap();
        manager.set_window_state(w3, WindowState::Maximized).unwrap();

        manager.close_window(w1).unwrap();
        manager.close_window(w2).unwrap();
        manager.close_window(w3).unwrap();

        // Capacity is 2, so "One" was evicted.
        assert_eq!(manager.closed_windows().len(), 2);
        assert_eq!(manager.closed_windows()[0].title, "Two");
        assert_eq!(manager.closed_windows()[1].title, "Three");

        let reopened_three = manager.reopen_last_closed().unwrap();
        let w_three = manager.window(reopened_three).unwrap();
        assert_eq!(w_three.title(), "Three");
        assert_eq!(w_three.state(), WindowState::Maximized);
        assert_eq!(w_three.restore_bounds(), b3);
        assert!(w_three.is_focused());

        let reopened_two = manager.reopen_last_closed().unwrap();
        assert_eq!(manager.window(reopened_two).unwrap().title(), "Two");
        assert_eq!(manager.window(reopened_two).unwrap().bounds(), b2);

        assert_eq!(
            manager.reopen_last_closed().unwrap_err(),
            WindowError::NoClosedWindows
        );
    }

    #[test]
    fn private_and_popup_windows_are_excluded_from_restore_and_purged_cleanly() {
        let mut manager = WindowManager::new();
        let normal = manager.open_window(WindowKind::Normal, None, Some("Public"), true).unwrap();
        let popup = manager.open_window(WindowKind::Popup, None, Some("Auth Popup"), true).unwrap();
        let private_a = manager
            .open_window(WindowKind::Private, None, Some("Private A"), true)
            .unwrap();
        let _private_b = manager
            .open_window(WindowKind::Private, None, Some("Private B"), true)
            .unwrap();

        manager.close_window(popup).unwrap();
        manager.close_window(private_a).unwrap();
        assert!(manager.closed_windows().is_empty());

        let purged = manager.close_private_windows();
        assert_eq!(purged, 1);
        assert_eq!(manager.len(), 1);
        assert_eq!(manager.active_window_id(), Some(normal));
        assert!(manager.window(normal).unwrap().is_focused());
        assert!(manager.closed_windows().is_empty());
    }

    #[test]
    fn reopen_at_capacity_preserves_closed_window_stack() {
        let mut manager = WindowManager::with_limits(WindowLimits {
            max_windows: 1,
            max_closed_windows: 4,
            max_title_bytes: MAX_WINDOW_TITLE_BYTES,
        })
        .unwrap();

        let w1 = manager.open_window(WindowKind::Normal, None, Some("Saved"), true).unwrap();
        manager.close_window(w1).unwrap();

        let _occupant = manager
            .open_window(WindowKind::Normal, None, Some("Occupant"), true)
            .unwrap();

        let err = manager.reopen_last_closed().unwrap_err();
        assert_eq!(err, WindowError::MaxWindowsReached { max: 1 });
        assert_eq!(manager.closed_windows().len(), 1);
        assert_eq!(manager.closed_windows()[0].title, "Saved");
    }

    #[test]
    fn missing_window_and_disabled_closed_history_return_expected_results() {
        let mut manager = WindowManager::with_limits(WindowLimits {
            max_windows: 4,
            max_closed_windows: 0,
            max_title_bytes: MAX_WINDOW_TITLE_BYTES,
        })
        .unwrap();

        let missing = WindowId::new(99).unwrap();
        assert_eq!(
            manager.focus_window(missing).unwrap_err(),
            WindowError::WindowNotFound(missing)
        );
        assert_eq!(
            manager.close_window(missing).unwrap_err(),
            WindowError::WindowNotFound(missing)
        );

        let w1 = manager
            .open_window(WindowKind::Normal, None, Some("Ephemeral History"), true)
            .unwrap();
        manager.close_window(w1).unwrap();
        assert!(manager.closed_windows().is_empty());
        assert_eq!(
            manager.reopen_last_closed().unwrap_err(),
            WindowError::NoClosedWindows
        );
    }
}
