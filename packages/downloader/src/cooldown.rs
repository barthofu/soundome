//! In-memory provider cooldown registry.
//!
//! Inspired by Aurral's `SourceBusyError` handling: when a download provider
//! hits a rate-limit or bot-detection block (e.g. YouTube HTTP 429/403 or an
//! indexer quota), it is placed in cooldown so subsequent tracks in the same
//! playlist/batch immediately skip it and route to other configured providers.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use shared::models::Platform;

static COOLDOWNS: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();

fn map() -> &'static Mutex<HashMap<String, Instant>> {
    COOLDOWNS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn key_for(platform: &Platform) -> String {
    platform.as_ref().to_lowercase()
}

/// Mark a provider as busy for `duration`.
pub fn mark_busy(platform: &Platform, duration: Duration) {
    if duration.is_zero() {
        return;
    }
    let until = Instant::now() + duration;
    if let Ok(mut guard) = map().lock() {
        guard.insert(key_for(platform), until);
    }
}

/// Clear any active cooldown for `platform`.
pub fn clear(platform: &Platform) {
    if let Ok(mut guard) = map().lock() {
        guard.remove(&key_for(platform));
    }
}

/// Returns the remaining cooldown in seconds if `platform` is currently busy.
pub fn remaining_secs(platform: &Platform) -> Option<u64> {
    let key = key_for(platform);
    let now = Instant::now();
    let mut guard = map().lock().ok()?;
    match guard.get(&key).copied() {
        Some(until) if until > now => Some((until - now).as_secs().max(1)),
        Some(_) => {
            guard.remove(&key);
            None
        }
        None => None,
    }
}

/// True when `platform` is currently in cooldown.
pub fn is_busy(platform: &Platform) -> bool {
    remaining_secs(platform).is_some()
}

/// Snapshot of all active cooldowns as `(platform_key, remaining_secs)`.
pub fn active_cooldowns() -> HashMap<String, u64> {
    let now = Instant::now();
    let Ok(mut guard) = map().lock() else {
        return HashMap::new();
    };
    guard.retain(|_, until| *until > now);
    guard
        .iter()
        .map(|(k, until)| (k.clone(), (*until - now).as_secs().max(1)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cooldown_lifecycle() {
        let p = Platform::Bandcamp;
        clear(&p);
        assert!(!is_busy(&p));
        mark_busy(&p, Duration::from_secs(60));
        assert!(is_busy(&p));
        assert!(remaining_secs(&p).unwrap_or(0) >= 59);
        clear(&p);
        assert!(!is_busy(&p));
    }
}
