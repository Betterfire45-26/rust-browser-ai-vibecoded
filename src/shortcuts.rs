//! Phase 1 keyboard shortcut modeling, chord parsing, and conflict-checked registry.

use std::fmt;

/// Default maximum number of shortcut bindings held by a [`ShortcutManager`].
pub const DEFAULT_MAX_BINDINGS: usize = 256;

/// Maximum accepted byte length for a raw key-chord string.
pub const MAX_CHORD_INPUT_BYTES: usize = 64;

/// Modifier keys associated with a [`KeyChord`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

impl Modifiers {
    /// No modifier keys pressed.
    pub const NONE: Self = Self {
        ctrl: false,
        alt: false,
        shift: false,
        meta: false,
    };

    /// Control modifier only.
    pub const CTRL: Self = Self {
        ctrl: true,
        alt: false,
        shift: false,
        meta: false,
    };

    /// Alt / Option modifier only.
    pub const ALT: Self = Self {
        ctrl: false,
        alt: true,
        shift: false,
        meta: false,
    };

    /// Shift modifier only.
    pub const SHIFT: Self = Self {
        ctrl: false,
        alt: false,
        shift: true,
        meta: false,
    };

    /// Meta / Command / Super modifier only.
    pub const META: Self = Self {
        ctrl: false,
        alt: false,
        shift: false,
        meta: true,
    };

    /// Returns `true` when no modifier flags are set.
    pub const fn is_empty(self) -> bool {
        !self.ctrl && !self.alt && !self.shift && !self.meta
    }

    /// Returns `true` when at least one non-Shift modifier (`ctrl`, `alt`, or `meta`) is set.
    pub const fn has_non_shift_modifier(self) -> bool {
        self.ctrl || self.alt || self.meta
    }

    /// Returns a copy with `ctrl` enabled.
    pub const fn with_ctrl(mut self) -> Self {
        self.ctrl = true;
        self
    }

    /// Returns a copy with `alt` enabled.
    pub const fn with_alt(mut self) -> Self {
        self.alt = true;
        self
    }

    /// Returns a copy with `shift` enabled.
    pub const fn with_shift(mut self) -> Self {
        self.shift = true;
        self
    }

    /// Returns a copy with `meta` enabled.
    pub const fn with_meta(mut self) -> Self {
        self.meta = true;
        self
    }
}

impl fmt::Display for Modifiers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        let parts = [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.meta, "Meta"),
        ];
        for (enabled, label) in parts {
            if enabled {
                if !first {
                    f.write_str("+")?;
                }
                f.write_str(label)?;
                first = false;
            }
        }
        Ok(())
    }
}

/// Primary key component of a [`KeyChord`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// Printable non-space ASCII character (ASCII letters normalized to lowercase).
    Char(char),
    /// Function key (`F1`..=`F24`).
    Function(u8),
    Enter,
    Escape,
    Tab,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Space,
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Char(ch) => {
                if ch.is_ascii_lowercase() {
                    write!(f, "{}", ch.to_ascii_uppercase())
                } else {
                    write!(f, "{ch}")
                }
            }
            Self::Function(num) => write!(f, "F{num}"),
            Self::Enter => f.write_str("Enter"),
            Self::Escape => f.write_str("Escape"),
            Self::Tab => f.write_str("Tab"),
            Self::Backspace => f.write_str("Backspace"),
            Self::Delete => f.write_str("Delete"),
            Self::Insert => f.write_str("Insert"),
            Self::Home => f.write_str("Home"),
            Self::End => f.write_str("End"),
            Self::PageUp => f.write_str("PageUp"),
            Self::PageDown => f.write_str("PageDown"),
            Self::ArrowUp => f.write_str("ArrowUp"),
            Self::ArrowDown => f.write_str("ArrowDown"),
            Self::ArrowLeft => f.write_str("ArrowLeft"),
            Self::ArrowRight => f.write_str("ArrowRight"),
            Self::Space => f.write_str("Space"),
        }
    }
}

/// Target platform conventions for resolving `Primary` shortcuts and defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Platform {
    /// Linux / Windows conventions (`Ctrl` as primary modifier).
    #[default]
    Standard,
    /// macOS conventions (`Meta` / Command as primary modifier).
    MacOs,
}

impl Platform {
    /// Returns the primary modifier for this platform (`Ctrl` or `Meta`).
    pub const fn primary_modifier(self) -> Modifiers {
        match self {
            Self::Standard => Modifiers::CTRL,
            Self::MacOs => Modifiers::META,
        }
    }
}

/// Validated, canonicalized keyboard chord (`modifiers + key`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyChord {
    modifiers: Modifiers,
    key: Key,
}

impl KeyChord {
    /// Validates and normalizes a `(modifiers, key)` pair.
    pub fn new(modifiers: Modifiers, key: Key) -> Result<Self, ShortcutError> {
        let normalized_key = normalize_key(key)?;
        Ok(Self {
            modifiers,
            key: normalized_key,
        })
    }

    /// Parses a key-chord string such as `"Ctrl+Shift+T"` or `"F5"`.
    pub fn parse(input: &str) -> Result<Self, ShortcutError> {
        parse_chord_internal(input, None)
    }

    /// Parses a key-chord string, resolving `"Primary"` / `"Accel"` for `platform`.
    pub fn parse_for_platform(input: &str, platform: Platform) -> Result<Self, ShortcutError> {
        parse_chord_internal(input, Some(platform))
    }

    /// Returns the chord's modifier flags.
    pub const fn modifiers(self) -> Modifiers {
        self.modifiers
    }

    /// Returns the chord's canonicalized primary key.
    pub const fn key(self) -> Key {
        self.key
    }

    /// Returns `true` if this chord is safe to register as a global browser shortcut.
    ///
    /// Printable, editing, and navigation keys require a non-Shift modifier (`Ctrl`, `Alt`, or
    /// `Meta`) so normal text entry and form controls are not hijacked. `Escape` and function
    /// keys (`F1`..=`F24`) are permitted without modifiers.
    pub const fn is_safe_global_shortcut(self) -> bool {
        matches!(self.key, Key::Function(_) | Key::Escape)
            || self.modifiers.has_non_shift_modifier()
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.modifiers.is_empty() {
            write!(f, "{}", self.key)
        } else {
            write!(f, "{}+{}", self.modifiers, self.key)
        }
    }
}

/// Browser shell actions that can be triggered by keyboard shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrowserAction {
    NewTab,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PreviousTab,
    FocusAddressBar,
    NavigateBack,
    NavigateForward,
    Reload,
    HardReload,
    StopLoad,
    OpenFindInPage,
    FindNext,
    FindPrevious,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    BookmarkPage,
    OpenBookmarks,
    OpenDownloads,
    OpenHistory,
    Print,
    ToggleFullscreen,
    NewPrivateWindow,
    Quit,
}

/// A single binding associating a [`KeyChord`] with a [`BrowserAction`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ShortcutBinding {
    pub chord: KeyChord,
    pub action: BrowserAction,
}

/// Errors returned while constructing, parsing, or updating keyboard shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutError {
    MaxBindingsZero,
    CapacityExceeded {
        max: usize,
    },
    EmptyInput,
    InputTooLong {
        len: usize,
        max: usize,
    },
    ControlCharacter,
    EmptyToken,
    DuplicateModifier,
    MissingKey,
    UnknownToken,
    InvalidKey,
    UnsafeUnmodifiedKey,
    Conflict {
        chord: KeyChord,
        existing: BrowserAction,
    },
}

impl fmt::Display for ShortcutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::MaxBindingsZero => f.write_str("maximum shortcut binding count must be non-zero"),
            Self::CapacityExceeded { max } => {
                write!(f, "shortcut registry capacity exceeded (max {max})")
            }
            Self::EmptyInput => f.write_str("shortcut chord input is empty"),
            Self::InputTooLong { len, max } => {
                write!(f, "shortcut chord input too long ({len} bytes > {max})")
            }
            Self::ControlCharacter => {
                f.write_str("shortcut chord input must not contain control characters")
            }
            Self::EmptyToken => f.write_str("shortcut chord contains an empty '+'-separated token"),
            Self::DuplicateModifier => {
                f.write_str("shortcut chord contains a duplicate modifier key")
            }
            Self::MissingKey => f.write_str("shortcut chord is missing a primary key"),
            Self::UnknownToken => {
                f.write_str("shortcut chord contains an unrecognized key or modifier")
            }
            Self::InvalidKey => {
                f.write_str("shortcut key is outside the valid ASCII/function range")
            }
            Self::UnsafeUnmodifiedKey => f.write_str(
                "global browser shortcuts require Ctrl, Alt, or Meta for non-function keys",
            ),
            Self::Conflict { chord, existing } => {
                write!(f, "shortcut {chord} is already bound to {existing:?}")
            }
        }
    }
}

impl std::error::Error for ShortcutError {}

/// Bounded, conflict-checked registry mapping [`KeyChord`]s to [`BrowserAction`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutManager {
    bindings: Vec<ShortcutBinding>,
    max_bindings: usize,
}

impl Default for ShortcutManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ShortcutManager {
    /// Creates a registry populated with default bindings for [`Platform::Standard`].
    pub fn new() -> Self {
        Self::for_platform(Platform::Standard)
    }

    /// Creates a registry populated with default bindings for `platform`.
    pub fn for_platform(platform: Platform) -> Self {
        let mut manager =
            Self::empty(DEFAULT_MAX_BINDINGS).expect("DEFAULT_MAX_BINDINGS must be non-zero");
        manager.install_defaults(platform);
        manager
    }

    /// Creates an empty registry with an explicit non-zero maximum binding capacity.
    pub fn empty(max_bindings: usize) -> Result<Self, ShortcutError> {
        if max_bindings == 0 {
            return Err(ShortcutError::MaxBindingsZero);
        }
        Ok(Self {
            bindings: Vec::new(),
            max_bindings,
        })
    }

    /// Returns the number of registered bindings.
    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    /// Returns `true` when no bindings are registered.
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    /// Returns the maximum number of bindings allowed in this registry.
    pub fn capacity(&self) -> usize {
        self.max_bindings
    }

    /// Returns all currently registered bindings in insertion order.
    pub fn bindings(&self) -> &[ShortcutBinding] {
        &self.bindings
    }

    /// Registers a new shortcut binding, rejecting unsafe keys, conflicts, and capacity overflow.
    pub fn bind(&mut self, chord: KeyChord, action: BrowserAction) -> Result<(), ShortcutError> {
        if !chord.is_safe_global_shortcut() {
            return Err(ShortcutError::UnsafeUnmodifiedKey);
        }
        if let Some(existing) = self.lookup(chord) {
            return Err(ShortcutError::Conflict { chord, existing });
        }
        if self.bindings.len() >= self.max_bindings {
            return Err(ShortcutError::CapacityExceeded {
                max: self.max_bindings,
            });
        }
        self.bindings.push(ShortcutBinding { chord, action });
        Ok(())
    }

    /// Parses `chord_input` for `platform` and registers a new binding.
    pub fn bind_str(
        &mut self,
        chord_input: &str,
        platform: Platform,
        action: BrowserAction,
    ) -> Result<KeyChord, ShortcutError> {
        let chord = KeyChord::parse_for_platform(chord_input, platform)?;
        self.bind(chord, action)?;
        Ok(chord)
    }

    /// Binds `chord` to `action`, replacing any existing action on `chord`.
    pub fn replace(
        &mut self,
        chord: KeyChord,
        action: BrowserAction,
    ) -> Result<Option<BrowserAction>, ShortcutError> {
        if !chord.is_safe_global_shortcut() {
            return Err(ShortcutError::UnsafeUnmodifiedKey);
        }
        if let Some(binding) = self.bindings.iter_mut().find(|b| b.chord == chord) {
            let previous = binding.action;
            binding.action = action;
            return Ok(Some(previous));
        }
        if self.bindings.len() >= self.max_bindings {
            return Err(ShortcutError::CapacityExceeded {
                max: self.max_bindings,
            });
        }
        self.bindings.push(ShortcutBinding { chord, action });
        Ok(None)
    }

    /// Removes the binding for `chord`, returning its action if one existed.
    pub fn unbind(&mut self, chord: KeyChord) -> Option<BrowserAction> {
        let idx = self.bindings.iter().position(|b| b.chord == chord)?;
        Some(self.bindings.remove(idx).action)
    }

    /// Looks up the action bound to `chord`.
    pub fn lookup(&self, chord: KeyChord) -> Option<BrowserAction> {
        self.bindings
            .iter()
            .find(|binding| binding.chord == chord)
            .map(|binding| binding.action)
    }

    /// Normalizes `(modifiers, key)` and looks up its bound action.
    pub fn lookup_raw(&self, modifiers: Modifiers, key: Key) -> Option<BrowserAction> {
        let chord = KeyChord::new(modifiers, key).ok()?;
        self.lookup(chord)
    }

    /// Returns all key chords currently bound to `action`.
    pub fn chords_for_action(&self, action: BrowserAction) -> Vec<KeyChord> {
        self.bindings
            .iter()
            .filter(|binding| binding.action == action)
            .map(|binding| binding.chord)
            .collect()
    }

    /// Clears all custom bindings and restores default bindings for `platform`.
    pub fn reset_defaults(&mut self, platform: Platform) {
        self.bindings.clear();
        self.install_defaults(platform);
    }

    fn install_defaults(&mut self, platform: Platform) {
        let primary = platform.primary_modifier();
        let platform_defaults = match platform {
            Platform::Standard => [
                (Modifiers::ALT, Key::ArrowLeft, BrowserAction::NavigateBack),
                (
                    Modifiers::ALT,
                    Key::ArrowRight,
                    BrowserAction::NavigateForward,
                ),
                (
                    Modifiers::NONE,
                    Key::Function(11),
                    BrowserAction::ToggleFullscreen,
                ),
            ],
            Platform::MacOs => [
                (Modifiers::META, Key::ArrowLeft, BrowserAction::NavigateBack),
                (
                    Modifiers::META,
                    Key::ArrowRight,
                    BrowserAction::NavigateForward,
                ),
                (
                    Modifiers::CTRL.with_meta(),
                    Key::Char('f'),
                    BrowserAction::ToggleFullscreen,
                ),
            ],
        };

        let defaults = [
            (primary, Key::Char('t'), BrowserAction::NewTab),
            (primary, Key::Char('w'), BrowserAction::CloseTab),
            (
                primary.with_shift(),
                Key::Char('t'),
                BrowserAction::ReopenClosedTab,
            ),
            (Modifiers::CTRL, Key::Tab, BrowserAction::NextTab),
            (
                Modifiers::CTRL.with_shift(),
                Key::Tab,
                BrowserAction::PreviousTab,
            ),
            (primary, Key::Char('l'), BrowserAction::FocusAddressBar),
            (primary, Key::Char('r'), BrowserAction::Reload),
            (Modifiers::NONE, Key::Function(5), BrowserAction::Reload),
            (
                primary.with_shift(),
                Key::Char('r'),
                BrowserAction::HardReload,
            ),
            (Modifiers::NONE, Key::Escape, BrowserAction::StopLoad),
            (primary, Key::Char('f'), BrowserAction::OpenFindInPage),
            (Modifiers::NONE, Key::Function(3), BrowserAction::FindNext),
            (
                Modifiers::SHIFT,
                Key::Function(3),
                BrowserAction::FindPrevious,
            ),
            (primary, Key::Char('='), BrowserAction::ZoomIn),
            (primary, Key::Char('+'), BrowserAction::ZoomIn),
            (primary, Key::Char('-'), BrowserAction::ZoomOut),
            (primary, Key::Char('0'), BrowserAction::ZoomReset),
            (primary, Key::Char('d'), BrowserAction::BookmarkPage),
            (
                primary.with_shift(),
                Key::Char('o'),
                BrowserAction::OpenBookmarks,
            ),
            (primary, Key::Char('j'), BrowserAction::OpenDownloads),
            (primary, Key::Char('h'), BrowserAction::OpenHistory),
            (primary, Key::Char('p'), BrowserAction::Print),
            (
                primary.with_shift(),
                Key::Char('n'),
                BrowserAction::NewPrivateWindow,
            ),
            (primary, Key::Char('q'), BrowserAction::Quit),
        ];

        for (modifiers, key, action) in defaults.into_iter().chain(platform_defaults) {
            if self.bindings.len() >= self.max_bindings {
                break;
            }
            let chord =
                KeyChord::new(modifiers, key).expect("built-in default shortcut key must be valid");
            self.bind(chord, action)
                .expect("built-in default shortcut must be safe and conflict-free");
        }
    }
}

fn normalize_key(key: Key) -> Result<Key, ShortcutError> {
    match key {
        Key::Char(' ') => Ok(Key::Space),
        Key::Char(ch) => {
            if !ch.is_ascii() || ch.is_ascii_control() || ch.is_ascii_whitespace() {
                return Err(ShortcutError::InvalidKey);
            }
            Ok(Key::Char(ch.to_ascii_lowercase()))
        }
        Key::Function(n) => {
            if (1..=24).contains(&n) {
                Ok(Key::Function(n))
            } else {
                Err(ShortcutError::InvalidKey)
            }
        }
        other => Ok(other),
    }
}

fn parse_chord_internal(
    input: &str,
    platform: Option<Platform>,
) -> Result<KeyChord, ShortcutError> {
    if input.len() > MAX_CHORD_INPUT_BYTES {
        return Err(ShortcutError::InputTooLong {
            len: input.len(),
            max: MAX_CHORD_INPUT_BYTES,
        });
    }
    if input.chars().any(char::is_control) {
        return Err(ShortcutError::ControlCharacter);
    }

    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ShortcutError::EmptyInput);
    }

    let tokens = tokenize_chord(trimmed)?;
    let (modifier_tokens, key_token) = match tokens.split_last() {
        Some((last, rest)) => (rest, *last),
        None => return Err(ShortcutError::EmptyInput),
    };

    let mut modifiers = Modifiers::NONE;
    for &token in modifier_tokens {
        apply_modifier_token(&mut modifiers, token, platform)?;
    }

    if is_modifier_token(key_token, platform) {
        return Err(ShortcutError::MissingKey);
    }

    let key = parse_key_token(key_token)?;
    KeyChord::new(modifiers, key)
}

fn tokenize_chord(trimmed: &str) -> Result<Vec<&str>, ShortcutError> {
    let mut tokens = Vec::new();
    let mut rest = trimmed;

    loop {
        if rest == "+" {
            tokens.push("+");
            break;
        }
        match rest.find('+') {
            Some(idx) => {
                let token = rest[..idx].trim();
                if token.is_empty() {
                    return Err(ShortcutError::EmptyToken);
                }
                tokens.push(token);
                rest = rest[idx + 1..].trim_start();
                if rest.is_empty() {
                    return Err(ShortcutError::EmptyToken);
                }
            }
            None => {
                let token = rest.trim();
                if token.is_empty() {
                    return Err(ShortcutError::EmptyToken);
                }
                tokens.push(token);
                break;
            }
        }
    }

    Ok(tokens)
}

fn is_modifier_token(token: &str, platform: Option<Platform>) -> bool {
    match token.to_ascii_lowercase().as_str() {
        "ctrl" | "control" | "alt" | "option" | "opt" | "shift" | "meta" | "cmd" | "command"
        | "super" | "win" => true,
        "primary" | "accel" => platform.is_some(),
        _ => false,
    }
}

fn apply_modifier_token(
    modifiers: &mut Modifiers,
    token: &str,
    platform: Option<Platform>,
) -> Result<(), ShortcutError> {
    match token.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => set_modifier_flag(&mut modifiers.ctrl),
        "alt" | "option" | "opt" => set_modifier_flag(&mut modifiers.alt),
        "shift" => set_modifier_flag(&mut modifiers.shift),
        "meta" | "cmd" | "command" | "super" | "win" => set_modifier_flag(&mut modifiers.meta),
        "primary" | "accel" => match platform {
            Some(Platform::Standard) => set_modifier_flag(&mut modifiers.ctrl),
            Some(Platform::MacOs) => set_modifier_flag(&mut modifiers.meta),
            None => Err(ShortcutError::UnknownToken),
        },
        _ => Err(ShortcutError::UnknownToken),
    }
}

fn set_modifier_flag(flag: &mut bool) -> Result<(), ShortcutError> {
    if *flag {
        return Err(ShortcutError::DuplicateModifier);
    }
    *flag = true;
    Ok(())
}

fn parse_key_token(token: &str) -> Result<Key, ShortcutError> {
    let lower = token.to_ascii_lowercase();
    match lower.as_str() {
        "enter" | "return" => return Ok(Key::Enter),
        "esc" | "escape" => return Ok(Key::Escape),
        "tab" => return Ok(Key::Tab),
        "backspace" => return Ok(Key::Backspace),
        "del" | "delete" => return Ok(Key::Delete),
        "ins" | "insert" => return Ok(Key::Insert),
        "home" => return Ok(Key::Home),
        "end" => return Ok(Key::End),
        "pageup" | "pgup" => return Ok(Key::PageUp),
        "pagedown" | "pgdn" => return Ok(Key::PageDown),
        "up" | "arrowup" => return Ok(Key::ArrowUp),
        "down" | "arrowdown" => return Ok(Key::ArrowDown),
        "left" | "arrowleft" => return Ok(Key::ArrowLeft),
        "right" | "arrowright" => return Ok(Key::ArrowRight),
        "space" | "spacebar" => return Ok(Key::Space),
        "plus" => return Ok(Key::Char('+')),
        "minus" => return Ok(Key::Char('-')),
        "equal" | "equals" => return Ok(Key::Char('=')),
        _ => {}
    }

    if let Some(digits) = lower.strip_prefix('f') {
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            if !digits.starts_with('0') {
                if let Ok(num) = digits.parse::<u8>() {
                    if (1..=24).contains(&num) {
                        return Ok(Key::Function(num));
                    }
                }
            }
            return Err(ShortcutError::InvalidKey);
        }
    }

    let mut chars = token.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        return normalize_key(Key::Char(ch));
    }

    Err(ShortcutError::UnknownToken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_registries_populate_without_conflicts_for_all_platforms() {
        let standard = ShortcutManager::for_platform(Platform::Standard);
        assert_eq!(
            standard.lookup(KeyChord::parse("Ctrl+T").unwrap()),
            Some(BrowserAction::NewTab)
        );
        assert_eq!(
            standard.lookup(KeyChord::parse("Alt+ArrowLeft").unwrap()),
            Some(BrowserAction::NavigateBack)
        );
        assert_eq!(
            standard.lookup(KeyChord::parse("F11").unwrap()),
            Some(BrowserAction::ToggleFullscreen)
        );

        let mac = ShortcutManager::for_platform(Platform::MacOs);
        assert_eq!(
            mac.lookup(KeyChord::parse("Meta+T").unwrap()),
            Some(BrowserAction::NewTab)
        );
        assert_eq!(
            mac.lookup(KeyChord::parse("Meta+ArrowLeft").unwrap()),
            Some(BrowserAction::NavigateBack)
        );
        assert_eq!(
            mac.lookup(KeyChord::parse("Ctrl+Meta+F").unwrap()),
            Some(BrowserAction::ToggleFullscreen)
        );
        assert_eq!(
            mac.lookup(KeyChord::parse("Ctrl+Tab").unwrap()),
            Some(BrowserAction::NextTab)
        );
    }

    #[test]
    fn parses_canonicalizes_and_round_trips_chords() {
        let samples = [
            ("ctrl+shift+t", "Ctrl+Shift+T"),
            ("ALT + arrowleft", "Alt+ArrowLeft"),
            ("cmd+r", "Meta+R"),
            ("Ctrl++", "Ctrl++"),
            ("Ctrl+Plus", "Ctrl++"),
            ("f12", "F12"),
            ("esc", "Escape"),
            ("ctrl+space", "Ctrl+Space"),
            ("Ctrl+Shift+Tab", "Ctrl+Shift+Tab"),
        ];

        for (raw, expected) in samples {
            let chord = KeyChord::parse(raw).expect("sample chord should parse");
            let formatted = chord.to_string();
            assert_eq!(formatted, expected);
            let reparsed = KeyChord::parse(&formatted).expect("formatted chord should re-parse");
            assert_eq!(reparsed, chord);
        }
    }

    #[test]
    fn primary_modifier_resolves_per_platform() {
        let std_chord = KeyChord::parse_for_platform("Primary+L", Platform::Standard).unwrap();
        assert_eq!(std_chord.modifiers(), Modifiers::CTRL);
        assert_eq!(std_chord.key(), Key::Char('l'));

        let mac_chord = KeyChord::parse_for_platform("Accel+L", Platform::MacOs).unwrap();
        assert_eq!(mac_chord.modifiers(), Modifiers::META);
        assert_eq!(mac_chord.key(), Key::Char('l'));

        assert_eq!(
            KeyChord::parse("Primary+L"),
            Err(ShortcutError::UnknownToken)
        );
    }

    #[test]
    fn rejects_malformed_and_bounded_chord_inputs() {
        assert_eq!(KeyChord::parse(""), Err(ShortcutError::EmptyInput));
        assert_eq!(KeyChord::parse("   "), Err(ShortcutError::EmptyInput));
        assert_eq!(
            KeyChord::parse("Ctrl+\nT"),
            Err(ShortcutError::ControlCharacter)
        );
        assert_eq!(KeyChord::parse("Ctrl+"), Err(ShortcutError::EmptyToken));
        assert_eq!(KeyChord::parse("+A"), Err(ShortcutError::EmptyToken));
        assert_eq!(KeyChord::parse("Ctrl++A"), Err(ShortcutError::EmptyToken));
        assert_eq!(
            KeyChord::parse("Ctrl+Ctrl+A"),
            Err(ShortcutError::DuplicateModifier)
        );
        assert_eq!(
            KeyChord::parse("Ctrl+Shift"),
            Err(ShortcutError::MissingKey)
        );
        assert_eq!(
            KeyChord::parse("Ctrl+BogusKey"),
            Err(ShortcutError::UnknownToken)
        );
        assert_eq!(KeyChord::parse("F0"), Err(ShortcutError::InvalidKey));
        assert_eq!(KeyChord::parse("F01"), Err(ShortcutError::InvalidKey));
        assert_eq!(KeyChord::parse("F25"), Err(ShortcutError::InvalidKey));
        assert_eq!(KeyChord::parse("Ctrl+é"), Err(ShortcutError::InvalidKey));

        let oversized = "Ctrl+".repeat(20);
        assert_eq!(
            KeyChord::parse(&oversized),
            Err(ShortcutError::InputTooLong {
                len: oversized.len(),
                max: MAX_CHORD_INPUT_BYTES,
            })
        );
    }

    #[test]
    fn enforces_global_shortcut_safety_boundary() {
        let mut manager = ShortcutManager::empty(16).unwrap();

        let unsafe_chords = [
            KeyChord::new(Modifiers::NONE, Key::Char('a')).unwrap(),
            KeyChord::new(Modifiers::SHIFT, Key::Char('a')).unwrap(),
            KeyChord::new(Modifiers::NONE, Key::Space).unwrap(),
            KeyChord::new(Modifiers::NONE, Key::Enter).unwrap(),
            KeyChord::new(Modifiers::NONE, Key::Backspace).unwrap(),
            KeyChord::new(Modifiers::SHIFT, Key::ArrowLeft).unwrap(),
        ];

        for chord in unsafe_chords {
            assert_eq!(
                manager.bind(chord, BrowserAction::Reload),
                Err(ShortcutError::UnsafeUnmodifiedKey)
            );
            assert_eq!(
                manager.replace(chord, BrowserAction::Reload),
                Err(ShortcutError::UnsafeUnmodifiedKey)
            );
        }

        // Function keys and Escape remain valid without modifiers.
        let esc = KeyChord::new(Modifiers::NONE, Key::Escape).unwrap();
        let shift_f3 = KeyChord::new(Modifiers::SHIFT, Key::Function(3)).unwrap();
        assert_eq!(manager.bind(esc, BrowserAction::StopLoad), Ok(()));
        assert_eq!(manager.bind(shift_f3, BrowserAction::FindPrevious), Ok(()));
    }

    #[test]
    fn supports_conflict_detection_replace_unbind_and_capacity_limits() {
        assert_eq!(
            ShortcutManager::empty(0),
            Err(ShortcutError::MaxBindingsZero)
        );

        let mut manager = ShortcutManager::empty(2).unwrap();
        assert!(manager.is_empty());

        let chord_a = manager
            .bind_str("Primary+R", Platform::Standard, BrowserAction::Reload)
            .unwrap();
        assert_eq!(
            manager.bind(chord_a, BrowserAction::HardReload),
            Err(ShortcutError::Conflict {
                chord: chord_a,
                existing: BrowserAction::Reload,
            })
        );

        assert_eq!(
            manager.replace(chord_a, BrowserAction::HardReload),
            Ok(Some(BrowserAction::Reload))
        );
        assert_eq!(manager.lookup(chord_a), Some(BrowserAction::HardReload));

        // Raw lookup normalizes uppercase char keys.
        assert_eq!(
            manager.lookup_raw(Modifiers::CTRL, Key::Char('R')),
            Some(BrowserAction::HardReload)
        );

        let chord_b = manager
            .bind_str("F5", Platform::Standard, BrowserAction::HardReload)
            .unwrap();
        assert_eq!(
            manager.chords_for_action(BrowserAction::HardReload),
            vec![chord_a, chord_b]
        );

        let chord_c = KeyChord::parse("Ctrl+T").unwrap();
        assert_eq!(
            manager.bind(chord_c, BrowserAction::NewTab),
            Err(ShortcutError::CapacityExceeded { max: 2 })
        );

        assert_eq!(manager.unbind(chord_a), Some(BrowserAction::HardReload));
        assert_eq!(manager.len(), 1);
        assert_eq!(manager.bind(chord_c, BrowserAction::NewTab), Ok(()));
        assert_eq!(manager.len(), 2);
    }

    #[test]
    fn reset_defaults_restores_clean_platform_state() {
        let mut manager = ShortcutManager::for_platform(Platform::Standard);
        let reload = KeyChord::parse("Ctrl+R").unwrap();
        manager.unbind(reload);
        assert_eq!(manager.lookup(reload), None);

        manager.reset_defaults(Platform::MacOs);
        assert_eq!(manager.lookup(reload), None);
        assert_eq!(
            manager.lookup(KeyChord::parse("Meta+R").unwrap()),
            Some(BrowserAction::Reload)
        );
    }
}
