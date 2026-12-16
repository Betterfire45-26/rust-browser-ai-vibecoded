use crate::navigation::ValidatedUrl;
use std::fmt;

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
///