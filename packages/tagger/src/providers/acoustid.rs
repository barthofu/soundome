//! AcoustID acoustic-fingerprint metadata lookup.
//!
//! Takes a raw Chromaprint fingerprint (already computed by Soundome for
//! acoustic deduplication), submits it to `https://api.acoustid.org/v2/lookup`,
//! and resolves any high-confidence MusicBrainz Recording ID returned.

use std::sync::OnceLock;
use std::time::Duration;

use base64::Engine as _;
use config::Config;
use rusty_chromaprint::{Configuration, FingerprintCompressor};
use serde::Deserialize;
use shared::http::HttpClientBuilder;
use shared::models::Track;
use shared::utils::enums::Match;

use super::musicbrainz::MusicBrainz;

const ACOUSTID_LOOKUP_URL: &str = "https://api.acoustid.org/v2/lookup";
/// AcoustID allows up to 3 requests/second per application key.
const ACOUSTID_MIN_INTERVAL: Duration = Duration::from_millis(350);
/// Minimum AcoustID confidence score required to trust the acoustic match.
const ACOUSTID_MIN_CONFIDENCE: f64 = 0.90;
/// Maximum duration discrepancy (in seconds) tolerated when both durations are known.
const ACOUSTID_MAX_DURATION_DIFF_SECS: i32 = 8;

static ACOUSTID_RATE_LIMIT: OnceLock<tokio::sync::Mutex<Option<tokio::time::Instant>>> =
    OnceLock::new();

async fn throttle_acoustid() {
    let mutex = ACOUSTID_RATE_LIMIT.get_or_init(|| tokio::sync::Mutex::new(None));
    let mut last = mutex.lock().await;
    if let Some(prev) = *last {
        let elapsed = prev.elapsed();
        if elapsed < ACOUSTID_MIN_INTERVAL {
            tokio::time::sleep(ACOUSTID_MIN_INTERVAL - elapsed).await;
        }
    }
    *last = Some(tokio::time::Instant::now());
}

#[derive(Debug, Deserialize)]
struct AcoustIdResponse {
    status: String,
    #[serde(default)]
    results: Vec<AcoustIdResult>,
}

#[derive(Debug, Deserialize)]
struct AcoustIdResult {
    #[serde(default)]
    score: f64,
    #[serde(default)]
    recordings: Vec<AcoustIdRecording>,
}

#[derive(Debug, Deserialize)]
struct AcoustIdRecording {
    id: String,
}

/// Look up a track by its raw Chromaprint fingerprint and duration (seconds).
/// Returns `Match::Exact` only when AcoustID reports high confidence (`>= 0.90`),
/// MusicBrainz resolves the recording, and basic sanity checks (duration, version
/// qualifiers) pass.
pub async fn lookup_by_fingerprint(
    raw_fp: &[u32],
    duration_secs: i32,
    track: &Track,
) -> Match<Track> {
    let api_key = match Config::get()
        .tagger
        .acoustid_api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        Some(key) => key.to_string(),
        None => return Match::None,
    };

    if raw_fp.is_empty() || duration_secs <= 0 {
        return Match::None;
    }

    let config = Configuration::preset_test2();
    let compressed = FingerprintCompressor::from(&config).compress(raw_fp);
    let encoded_fp = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(compressed);

    let client = match HttpClientBuilder::get_reqwest_client() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("AcoustID: failed to build HTTP client: {e}");
            return Match::None;
        }
    };

    throttle_acoustid().await;

    let duration_str = duration_secs.to_string();
    let response = match client
        .post(ACOUSTID_LOOKUP_URL)
        .form(&[
            ("client", api_key.as_str()),
            ("meta", "recordings"),
            ("duration", duration_str.as_str()),
            ("fingerprint", encoded_fp.as_str()),
        ])
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(e) => {
            tracing::warn!("AcoustID lookup request failed: {e}");
            return Match::None;
        }
    };

    if !response.status().is_success() {
        tracing::warn!("AcoustID lookup returned HTTP {}", response.status());
        return Match::None;
    }

    let payload: AcoustIdResponse = match response.json().await {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("AcoustID response parse error: {e}");
            return Match::None;
        }
    };

    if payload.status != "ok" {
        tracing::warn!("AcoustID returned non-ok status: {}", payload.status);
        return Match::None;
    }

    let best_mbid = payload
        .results
        .into_iter()
        .filter(|r| r.score >= ACOUSTID_MIN_CONFIDENCE && !r.recordings.is_empty())
        .max_by(|a, b| {
            a.score
                .partial_cmp(&b.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .and_then(|r| {
            let score = r.score;
            r.recordings.into_iter().next().map(|rec| (score, rec.id))
        });

    let Some((confidence, mbid)) = best_mbid else {
        return Match::None;
    };

    let mb = MusicBrainz::new();
    let preferred_album = track.album.as_ref().map(|a| a.title.as_str());
    let Some(mb_track) = mb.fetch_recording_by_id(&mbid, preferred_album).await else {
        return Match::None;
    };

    // Guard against obvious duration mismatches or conflicting version qualifiers
    // even on an acoustic hit (e.g. radio edit vs extended mix).
    if let Some(mb_dur) = mb_track.duration {
        if (mb_dur - duration_secs).abs() > ACOUSTID_MAX_DURATION_DIFF_SECS {
            tracing::warn!(
                "AcoustID matched {} (confidence={:.2}) but duration differs ({}s vs {}s) — downgrading to Partial",
                mbid,
                confidence,
                mb_dur,
                duration_secs
            );
            return Match::Partial(mb_track);
        }
    }

    if shared::models::track::version_qualifiers_conflict(&track.title, &mb_track.title) {
        tracing::warn!(
            "AcoustID matched {} (confidence={:.2}) but version qualifiers conflict ('{}' vs '{}') — downgrading to Partial",
            mbid,
            confidence,
            track.title,
            mb_track.title
        );
        return Match::Partial(mb_track);
    }

    tracing::info!(
        "AcoustID exact match for '{}' -> '{}' (mbid={}, confidence={:.2})",
        track.title,
        mb_track.title,
        mbid,
        confidence
    );
    Match::Exact(mb_track)
}
