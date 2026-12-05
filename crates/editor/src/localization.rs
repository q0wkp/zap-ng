//! Text this crate shows in the interface, translated by the application.
//!
//! The crate has no translation system of its own: the application registers a
//! localizer with [`set_localizer`] that maps a fixed key (and, for text that
//! depends on a number, a count) to the text in the user's language. Without
//! one, or for a key it does not know, the English fallback is used.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Returns the localized text for `key`, given `count` for text that depends on a number.
pub type Localizer = fn(key: &str, count: Option<usize>) -> Option<String>;

static LOCALIZER: OnceLock<Localizer> = OnceLock::new();
static STATIC_CACHE: OnceLock<Mutex<HashMap<&'static str, &'static str>>> = OnceLock::new();

/// Registers the application's localizer. Only the first call takes effect.
pub fn set_localizer(localizer: Localizer) {
    let _ = LOCALIZER.set(localizer);
}

pub(crate) fn localized(key: &str, fallback: &str) -> String {
    LOCALIZER
        .get()
        .and_then(|f| f(key, None))
        .unwrap_or_else(|| fallback.to_string())
}

pub(crate) fn localized_count(
    key: &str,
    count: usize,
    fallback: impl FnOnce() -> String,
) -> String {
    LOCALIZER
        .get()
        .and_then(|f| f(key, Some(count)))
        .unwrap_or_else(fallback)
}

/// Like [`localized`], for places that need a `&'static str`. Each key is translated once
/// and kept for the life of the process, so the set of keys must be fixed.
pub(crate) fn localized_static(key: &'static str, fallback: &'static str) -> &'static str {
    let Some(localizer) = LOCALIZER.get() else {
        return fallback;
    };
    let cache = STATIC_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let Ok(mut cache) = cache.lock() else {
        return fallback;
    };
    *cache
        .entry(key)
        .or_insert_with(|| match localizer(key, None) {
            Some(text) => &*Box::leak(text.into_boxed_str()),
            None => fallback,
        })
}
