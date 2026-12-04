use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};

/// Maximum accepted byte length for a single URL or address-bar input.
pub const MAX_INPUT_BYTES: usize = 8192;

/// Default maximum number of entries retained in a tab's navigation history.
pub const DEFAULT_MAX_HISTORY_ENTRIES: usize = 256;

const BLOCKED_NON_HIERARCHICAL_SCHEMES: &[&str] = &[
    "blob",
    "data",
    "file",
    "javascript",
    "magnet",
    "mailto",
    "tel",
    "vbscript",
];

/// Errors returned when validating URLs, resolving address-bar input, or configuring history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavigationError {
    EmptyInput,
    InputTooLong { len: usize, max: usize },
    ControlCharacter,
    BlockedScheme(String),
    InvalidUrl(&'static str),
    HistoryCapacityZero,
}

impl fmt::Display for NavigationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyInput => write!(f, "input is empty"),
            Self::InputTooLong { len, max } => {
                write!(f, "input length {len} exceeds maximum {max} bytes")
            }
            Self::ControlCharacter => write!(f, "input contains control characters"),
            Self::BlockedScheme(scheme) => write!(f, "scheme '{scheme}' is not permitted"),
            Self::InvalidUrl(reason) => write!(f, "invalid URL: {reason}"),
            Self::HistoryCapacityZero => write!(f, "history capacity must be greater than zero"),
        }
    }
}

impl std::error::Error for NavigationError {}

/// Permitted navigation URL schemes in the browser shell MVP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scheme {
    Http,
    Https,
    About,
}

impl Scheme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
            Self::About => "about",
        }
    }

    pub fn default_port(self) -> Option<u16> {
        match self {
            Self::Http => Some(80),
            Self::Https => Some(443),
            Self::About => None,
        }
    }
}

impl fmt::Display for Scheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Security origin derived from a validated URL.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Origin {
    Tuple {
        scheme: Scheme,
        host: String,
        port: u16,
    },
    Opaque,
}

impl Origin {
    /// Returns `true` only if both origins are identical non-opaque tuple origins.
    pub fn is_same_origin(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::Tuple { .. }, Self::Tuple { .. }) if self == other
        )
    }
}

/// Normalized, validated navigation URL restricted to safe shell schemes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedUrl {
    raw: String,
    scheme: Scheme,
    host: Option<String>,
    port: Option<u16>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
}

impl ValidatedUrl {
    /// Parses and normalizes an explicit URL (`http://`, `https://`, or `about:blank`).
    pub fn parse(input: &str) -> Result<Self, NavigationError> {
        validate_input_bounds(input)?;
        if input.is_empty() {
            return Err(NavigationError::EmptyInput);
        }

        let Some(colon_idx) = find_scheme_colon(input) else {
            return Err(NavigationError::InvalidUrl("missing URL scheme"));
        };

        let scheme_lower = input[..colon_idx].to_ascii_lowercase();
        let after_colon = &input[colon_idx + 1..];

        if !matches!(scheme_lower.as_str(), "about" | "http" | "https") {
            if after_colon.starts_with("//") || is_blocked_non_hierarchical_scheme(&scheme_lower) {
                return Err(NavigationError::BlockedScheme(scheme_lower));
            }
            return Err(NavigationError::InvalidUrl("missing URL scheme"));
        }

        if input.chars().any(char::is_whitespace) {
            return Err(NavigationError::InvalidUrl(
                "whitespace is not allowed in URL",
            ));
        }

        match scheme_lower.as_str() {
            "about" => {
                if after_colon == "blank" {
                    Ok(Self {
                        raw: "about:blank".to_string(),
                        scheme: Scheme::About,
                        host: None,
                        port: None,
                        path: "blank".to_string(),
                        query: None,
                        fragment: None,
                    })
                } else {
                    Err(NavigationError::BlockedScheme("about".to_string()))
                }
            }
            "http" | "https" => {
                let scheme = if scheme_lower == "http" {
                    Scheme::Http
                } else {
                    Scheme::Https
                };
                let Some(rest) = after_colon.strip_prefix("//") else {
                    return Err(NavigationError::InvalidUrl("missing '://' in URL"));
                };
                parse_network_url(scheme, rest)
            }
            _ => unreachable!(),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.raw
    }

    pub fn scheme(&self) -> Scheme {
        self.scheme
    }

    pub fn host(&self) -> Option<&str> {
        self.host.as_deref()
    }

    /// Returns the explicit non-default port if one is present.
    pub fn port(&self) -> Option<u16> {
        self.port
    }

    /// Returns the effective port (explicit port or scheme default) for network URLs.
    pub fn effective_port(&self) -> Option<u16> {
        self.port.or_else(|| self.scheme.default_port())
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }

    pub fn fragment(&self) -> Option<&str> {
        self.fragment.as_deref()
    }

    /// Extracts the security origin of this URL (`Opaque` for `about:blank`).
    pub fn origin(&self) -> Origin {
        match (&self.host, self.effective_port()) {
            (Some(host), Some(port)) => Origin::Tuple {
                scheme: self.scheme,
                host: host.clone(),
                port,
            },
            _ => Origin::Opaque,
        }
    }
}

impl fmt::Display for ValidatedUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

/// Result of resolving user input entered in the browser address/search bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressBarAction {
    Navigate(ValidatedUrl),
    Search(String),
}

/// Classifies and validates raw user input from the address/search bar.
pub fn resolve_address_input(input: &str) -> Result<AddressBarAction, NavigationError> {
    validate_input_bounds(input)?;
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(NavigationError::EmptyInput);
    }

    if let Some(colon_idx) = find_scheme_colon(trimmed) {
        let scheme_lower = trimmed[..colon_idx].to_ascii_lowercase();
        let after_colon = &trimmed[colon_idx + 1..];
        if after_colon.starts_with("//")
            || scheme_lower == "about"
            || is_blocked_non_hierarchical_scheme(&scheme_lower)
        {
            return ValidatedUrl::parse(trimmed).map(AddressBarAction::Navigate);
        }
    }

    if trimmed.chars().any(char::is_whitespace) {
        return Ok(AddressBarAction::Search(trimmed.to_string()));
    }

    let auth_end = trimmed.find(['/', '?', '#']).unwrap_or(trimmed.len());
    let authority = &trimmed[..auth_end];
    let has_tail = auth_end < trimmed.len();

    if let Some(default_scheme) = infer_scheme_for_authority(authority, has_tail) {
        let candidate = format!("{default_scheme}://{trimmed}");
        let url = ValidatedUrl::parse(&candidate)?;
        return Ok(AddressBarAction::Navigate(url));
    }

    Ok(AddressBarAction::Search(trimmed.to_string()))
}

/// Bounded per-tab navigation history supporting back, forward, and replace operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationHistory {
    entries: Vec<ValidatedUrl>,
    current_index: Option<usize>,
    max_entries: usize,
}

impl Default for NavigationHistory {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            current_index: None,
            max_entries: DEFAULT_MAX_HISTORY_ENTRIES,
        }
    }
}

impl NavigationHistory {
    pub fn new(max_entries: usize) -> Result<Self, NavigationError> {
        if max_entries == 0 {
            return Err(NavigationError::HistoryCapacityZero);
        }
        Ok(Self {
            entries: Vec::new(),
            current_index: None,
            max_entries,
        })
    }

    pub fn max_entries(&self) -> usize {
        self.max_entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn current(&self) -> Option<&ValidatedUrl> {
        self.current_index.and_then(|idx| self.entries.get(idx))
    }

    pub fn can_go_back(&self) -> bool {
        matches!(self.current_index, Some(idx) if idx > 0)
    }

    pub fn can_go_forward(&self) -> bool {
        matches!(self.current_index, Some(idx) if idx + 1 < self.entries.len())
    }

    /// Pushes a new URL, dropping any forward entries and evicting the oldest entry if full.
    pub fn navigate(&mut self, url: ValidatedUrl) {
        if let Some(idx) = self.current_index {
            self.entries.truncate(idx + 1);
        }
        if self.entries.len() == self.max_entries {
            self.entries.remove(0);
        }
        self.entries.push(url);
        self.current_index = Some(self.entries.len() - 1);
    }

    /// Replaces the current entry in-place, or navigates if the history is empty.
    pub fn replace_current(&mut self, url: ValidatedUrl) {
        if let Some(idx) = self.current_index {
            self.entries[idx] = url;
        } else {
            self.navigate(url);
        }
    }

    pub fn go_back(&mut self) -> Option<&ValidatedUrl> {
        let idx = self.current_index?;
        if idx == 0 {
            return None;
        }
        let next_idx = idx - 1;
        self.current_index = Some(next_idx);
        self.entries.get(next_idx)
    }

    pub fn go_forward(&mut self) -> Option<&ValidatedUrl> {
        let idx = self.current_index?;
        let next_idx = idx + 1;
        if next_idx >= self.entries.len() {
            return None;
        }
        self.current_index = Some(next_idx);
        self.entries.get(next_idx)
    }
}

fn validate_input_bounds(input: &str) -> Result<(), NavigationError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(NavigationError::InputTooLong {
            len: input.len(),
            max: MAX_INPUT_BYTES,
        });
    }
    if input.chars().any(char::is_control) {
        return Err(NavigationError::ControlCharacter);
    }
    Ok(())
}

fn find_scheme_colon(input: &str) -> Option<usize> {
    let prefix_limit = input.find(['/', '?', '#']).unwrap_or(input.len());
    let prefix = &input[..prefix_limit];
    let colon_idx = prefix.find(':')?;
    let candidate = &prefix[..colon_idx];
    let mut chars = candidate.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
        Some(colon_idx)
    } else {
        None
    }
}

fn is_blocked_non_hierarchical_scheme(scheme_lower: &str) -> bool {
    BLOCKED_NON_HIERARCHICAL_SCHEMES.contains(&scheme_lower)
}

fn parse_network_url(scheme: Scheme, rest: &str) -> Result<ValidatedUrl, NavigationError> {
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..auth_end];
    let tail = &rest[auth_end..];

    if authority.is_empty() {
        return Err(NavigationError::InvalidUrl("missing host"));
    }
    if authority.contains('@') {
        return Err(NavigationError::InvalidUrl(
            "userinfo in authority is not allowed",
        ));
    }

    let (host, parsed_port) = parse_authority(authority)?;
    let port = match parsed_port {
        Some(p) if Some(p) == scheme.default_port() => None,
        other => other,
    };

    let (before_hash, fragment) = match tail.find('#') {
        Some(idx) => (&tail[..idx], Some(tail[idx + 1..].to_string())),
        None => (tail, None),
    };
    let (path_raw, query) = match before_hash.find('?') {
        Some(idx) => (
            &before_hash[..idx],
            Some(before_hash[idx + 1..].to_string()),
        ),
        None => (before_hash, None),
    };

    let path = if path_raw.is_empty() {
        "/".to_string()
    } else {
        path_raw.to_string()
    };

    let mut raw = format!("{scheme}://{host}");
    if let Some(p) = port {
        raw.push(':');
        raw.push_str(&p.to_string());
    }
    raw.push_str(&path);
    if let Some(q) = &query {
        raw.push('?');
        raw.push_str(q);
    }
    if let Some(frag) = &fragment {
        raw.push('#');
        raw.push_str(frag);
    }

    Ok(ValidatedUrl {
        raw,
        scheme,
        host: Some(host),
        port,
        path,
        query,
        fragment,
    })
}

fn parse_authority(authority: &str) -> Result<(String, Option<u16>), NavigationError> {
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some(close_idx) = after_open.find(']') else {
            return Err(NavigationError::InvalidUrl("unclosed IPv6 host bracket"));
        };
        let addr_str = &after_open[..close_idx];
        let addr = addr_str
            .parse::<Ipv6Addr>()
            .map_err(|_| NavigationError::InvalidUrl("invalid IPv6 host"))?;
        let after_close = &after_open[close_idx + 1..];
        let port = if after_close.is_empty() {
            None
        } else if let Some(port_str) = after_close.strip_prefix(':') {
            Some(parse_port(port_str)?)
        } else {
            return Err(NavigationError::InvalidUrl(
                "unexpected characters after IPv6 host",
            ));
        };
        return Ok((format!("[{addr}]"), port));
    }

    let (host_raw, port) = match authority.split_once(':') {
        Some((h, p)) => {
            if p.contains(':') {
                return Err(NavigationError::InvalidUrl("invalid host or port"));
            }
            (h, Some(parse_port(p)?))
        }
        None => (authority, None),
    };

    let host = normalize_and_validate_host(host_raw)?;
    Ok((host, port))
}

fn parse_port(port_str: &str) -> Result<u16, NavigationError> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(NavigationError::InvalidUrl("invalid port"));
    }
    let port: u16 = port_str
        .parse()
        .map_err(|_| NavigationError::InvalidUrl("port out of range"))?;
    if port == 0 {
        return Err(NavigationError::InvalidUrl("port 0 is not permitted"));
    }
    Ok(port)
}

fn normalize_and_validate_host(host_raw: &str) -> Result<String, NavigationError> {
    if host_raw.is_empty() || host_raw.len() > 253 {
        return Err(NavigationError::InvalidUrl("invalid host length"));
    }
    if host_raw.starts_with('.') || host_raw.ends_with('.') || host_raw.contains("..") {
        return Err(NavigationError::InvalidUrl("malformed host label"));
    }

    let host = host_raw.to_ascii_lowercase();
    let mut all_numeric_labels = true;
    let mut label_count = 0usize;

    for label in host.split('.') {
        label_count += 1;
        if label.is_empty() || label.len() > 63 {
            return Err(NavigationError::InvalidUrl("invalid host label length"));
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err(NavigationError::InvalidUrl(
                "host label cannot start or end with '-'",
            ));
        }
        if !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(NavigationError::InvalidUrl("invalid character in host"));
        }
        if !label.bytes().all(|b| b.is_ascii_digit()) {
            all_numeric_labels = false;
        }
    }

    if all_numeric_labels && (label_count != 4 || host.parse::<Ipv4Addr>().is_err()) {
        return Err(NavigationError::InvalidUrl("invalid IPv4 host"));
    }

    Ok(host)
}

fn infer_scheme_for_authority(authority: &str, has_tail: bool) -> Option<&'static str> {
    let Ok((host, port)) = parse_authority(authority) else {
        return None;
    };

    if host == "localhost" {
        return Some("http");
    }
    if let Some(ip) = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .and_then(|inner| inner.parse::<Ipv6Addr>().ok())
    {
        return Some(if ip.is_loopback() { "http" } else { "https" });
    }
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return Some(if ip.is_loopback() { "http" } else { "https" });
    }

    if port.is_some() || has_tail {
        return Some("https");
    }

    let last_label = host.rsplit('.').next()?;
    if host.contains('.')
        && last_label.len() >= 2
        && last_label.bytes().all(|b| b.is_ascii_alphabetic())
    {
        Some("https")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_normalizes_https_and_http_urls() {
        let url = ValidatedUrl::parse("HTTPS://Example.COM:443/docs?q=rust#intro").unwrap();
        assert_eq!(url.as_str(), "https://example.com/docs?q=rust#intro");
        assert_eq!(url.scheme(), Scheme::Https);
        assert_eq!(url.host(), Some("example.com"));
        assert_eq!(url.port(), None);
        assert_eq!(url.effective_port(), Some(443));
        assert_eq!(url.path(), "/docs");
        assert_eq!(url.query(), Some("q=rust"));
        assert_eq!(url.fragment(), Some("intro"));

        let custom_port = ValidatedUrl::parse("http://Example.COM:8080").unwrap();
        assert_eq!(custom_port.as_str(), "http://example.com:8080/");
        assert_eq!(custom_port.port(), Some(8080));
        assert_eq!(custom_port.effective_port(), Some(8080));
        assert_eq!(custom_port.path(), "/");
    }

    #[test]
    fn parses_ipv4_and_ipv6_hosts() {
        let v4 = ValidatedUrl::parse("http://127.0.0.1:80/api").unwrap();
        assert_eq!(v4.as_str(), "http://127.0.0.1/api");
        assert_eq!(v4.host(), Some("127.0.0.1"));

        let v6 = ValidatedUrl::parse("https://[2001:0DB8::1]:8443/test").unwrap();
        assert_eq!(v6.as_str(), "https://[2001:db8::1]:8443/test");
        assert_eq!(v6.host(), Some("[2001:db8::1]"));
        assert_eq!(v6.port(), Some(8443));
    }

    #[test]
    fn parses_about_blank_with_opaque_origin() {
        let blank_a = ValidatedUrl::parse("ABOUT:blank").unwrap();
        let blank_b = ValidatedUrl::parse("about:blank").unwrap();
        assert_eq!(blank_a.as_str(), "about:blank");
        assert_eq!(blank_a.origin(), Origin::Opaque);
        assert!(!blank_a.origin().is_same_origin(&blank_b.origin()));
    }

    #[test]
    fn checks_same_origin_boundaries() {
        let a = ValidatedUrl::parse("https://example.com/one").unwrap();
        let b = ValidatedUrl::parse("https://EXAMPLE.COM:443/two").unwrap();
        let c = ValidatedUrl::parse("http://example.com/one").unwrap();
        let d = ValidatedUrl::parse("https://example.com:8443/one").unwrap();
        let e = ValidatedUrl::parse("https://sub.example.com/one").unwrap();

        assert!(a.origin().is_same_origin(&b.origin()));
        assert!(!a.origin().is_same_origin(&c.origin()));
        assert!(!a.origin().is_same_origin(&d.origin()));
        assert!(!a.origin().is_same_origin(&e.origin()));
    }

    #[test]
    fn rejects_blocked_schemes_and_malformed_inputs() {
        for blocked in [
            "javascript:alert(1)",
            "JAVASCRIPT:void(0)",
            "data:text/html,<script>alert(1)</script>",
            "vbscript:msgbox(1)",
            "file:///etc/passwd",
            "ftp://example.com/archive.tar.gz",
            "about:config",
        ] {
            let parsed = ValidatedUrl::parse(blocked);
            assert!(
                matches!(parsed, Err(NavigationError::BlockedScheme(_))),
                "expected BlockedScheme for {blocked}"
            );
        }

        assert_eq!(ValidatedUrl::parse(""), Err(NavigationError::EmptyInput));
        assert_eq!(
            ValidatedUrl::parse("https://example.com/\0"),
            Err(NavigationError::ControlCharacter)
        );
        assert_eq!(
            ValidatedUrl::parse("https://example.com/\n"),
            Err(NavigationError::ControlCharacter)
        );
        assert!(matches!(
            ValidatedUrl::parse("https://user:pass@example.com/"),
            Err(NavigationError::InvalidUrl(_))
        ));
        assert!(matches!(
            ValidatedUrl::parse("https://example.com/hello world"),
            Err(NavigationError::InvalidUrl(_))
        ));
        assert!(matches!(
            ValidatedUrl::parse("https://999.999.999.999/"),
            Err(NavigationError::InvalidUrl(_))
        ));
        assert!(matches!(
            ValidatedUrl::parse("https://example.com:0/"),
            Err(NavigationError::InvalidUrl(_))
        ));
        assert!(matches!(
            ValidatedUrl::parse("https://[::1/"),
            Err(NavigationError::InvalidUrl(_))
        ));
        assert!(matches!(
            ValidatedUrl::parse("https://12345/"),
            Err(NavigationError::InvalidUrl(_))
        ));

        let oversized = format!("https://example.com/{}", "a".repeat(MAX_INPUT_BYTES));
        assert!(matches!(
            ValidatedUrl::parse(&oversized),
            Err(NavigationError::InputTooLong { .. })
        ));
    }

    #[test]
    fn resolves_address_bar_navigation_and_search_inputs() {
        let nav_explicit = ValidatedUrl::parse("https://example.com/docs").unwrap();
        assert_eq!(
            resolve_address_input("  https://example.com/docs  ").unwrap(),
            AddressBarAction::Navigate(nav_explicit)
        );

        let nav_domain = ValidatedUrl::parse("https://example.com/").unwrap();
        assert_eq!(
            resolve_address_input("example.com").unwrap(),
            AddressBarAction::Navigate(nav_domain)
        );

        let nav_at_path = ValidatedUrl::parse("https://example.com/user@name?x=1#top").unwrap();
        assert_eq!(
            resolve_address_input("example.com/user@name?x=1#top").unwrap(),
            AddressBarAction::Navigate(nav_at_path)
        );

        let nav_local = ValidatedUrl::parse("http://localhost:8080/health").unwrap();
        assert_eq!(
            resolve_address_input("localhost:8080/health").unwrap(),
            AddressBarAction::Navigate(nav_local)
        );

        let nav_v4 = ValidatedUrl::parse("http://127.0.0.1:3000/").unwrap();
        assert_eq!(
            resolve_address_input("127.0.0.1:3000").unwrap(),
            AddressBarAction::Navigate(nav_v4)
        );

        let nav_v6 = ValidatedUrl::parse("http://[::1]:9000/").unwrap();
        assert_eq!(
            resolve_address_input("[::1]:9000").unwrap(),
            AddressBarAction::Navigate(nav_v6)
        );

        let nav_blank = ValidatedUrl::parse("about:blank").unwrap();
        assert_eq!(
            resolve_address_input("about:blank").unwrap(),
            AddressBarAction::Navigate(nav_blank)
        );

        assert_eq!(
            resolve_address_input("rust browser architecture").unwrap(),
            AddressBarAction::Search("rust browser architecture".to_string())
        );
        assert_eq!(
            resolve_address_input("rust").unwrap(),
            AddressBarAction::Search("rust".to_string())
        );
        assert_eq!(
            resolve_address_input("v1.2").unwrap(),
            AddressBarAction::Search("v1.2".to_string())
        );
        assert_eq!(
            resolve_address_input("alice@example.com").unwrap(),
            AddressBarAction::Search("alice@example.com".to_string())
        );
        assert_eq!(
            resolve_address_input("rust:ownership").unwrap(),
            AddressBarAction::Search("rust:ownership".to_string())
        );
    }

    #[test]
    fn address_bar_enforces_security_boundaries() {
        assert_eq!(
            resolve_address_input("   "),
            Err(NavigationError::EmptyInput)
        );
        assert_eq!(
            resolve_address_input("javascript: alert(1)"),
            Err(NavigationError::BlockedScheme("javascript".to_string()))
        );
        assert_eq!(
            resolve_address_input("data:text/html,<h1>hi world</h1>"),
            Err(NavigationError::BlockedScheme("data".to_string()))
        );
        assert!(matches!(
            resolve_address_input("https://trusted.com@evil.com/login"),
            Err(NavigationError::InvalidUrl(_))
        ));
        assert_eq!(
            resolve_address_input("example.com\t"),
            Err(NavigationError::ControlCharacter)
        );
    }

    #[test]
    fn navigation_history_tracks_back_forward_replace_and_capacity() {
        assert_eq!(
            NavigationHistory::new(0),
            Err(NavigationError::HistoryCapacityZero)
        );

        let mut history = NavigationHistory::new(3).unwrap();
        assert!(history.is_empty());
        assert_eq!(history.current(), None);
        assert!(!history.can_go_back());
        assert!(!history.can_go_forward());
        assert_eq!(history.go_back(), None);
        assert_eq!(history.go_forward(), None);

        let u1 = ValidatedUrl::parse("https://one.example/").unwrap();
        let u2 = ValidatedUrl::parse("https://two.example/").unwrap();
        let u3 = ValidatedUrl::parse("https://three.example/").unwrap();
        let u4 = ValidatedUrl::parse("https://four.example/").unwrap();

        history.navigate(u1.clone());
        history.navigate(u2.clone());
        history.navigate(u3.clone());
        assert_eq!(history.len(), 3);
        assert_eq!(history.current(), Some(&u3));
        assert!(history.can_go_back());
        assert!(!history.can_go_forward());

        assert_eq!(history.go_back(), Some(&u2));
        assert!(history.can_go_back());
        assert!(history.can_go_forward());
        assert_eq!(history.go_forward(), Some(&u3));

        // Navigating after going back truncates forward history.
        assert_eq!(history.go_back(), Some(&u2));
        history.navigate(u4.clone());
        assert_eq!(history.len(), 3);
        assert_eq!(history.current(), Some(&u4));
        assert!(!history.can_go_forward());

        // Exceeding capacity evicts the oldest entry.
        history.navigate(u3.clone());
        assert_eq!(history.len(), 3);
        assert_eq!(history.current(), Some(&u3));
        assert_eq!(history.go_back(), Some(&u4));
        assert_eq!(history.go_back(), Some(&u2));
        assert_eq!(history.go_back(), None);

        // Replacing current preserves prior history.
        history.replace_current(u1.clone());
        assert_eq!(history.current(), Some(&u1));
        assert_eq!(history.go_forward(), Some(&u4));
    }
}
