//! Soulseek (`slskd`) download provider.
//!
//! Integrates with a running `slskd` instance over its HTTP API (`/api/v0/...`)
//! using the shared proxy-aware `HttpClientBuilder`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use config::Config;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use shared::{
    errors::Error,
    http::HttpClientBuilder,
    models::{Platform, Reference, ReferenceType, Track},
    types::SoundomeResult,
    utils::string::{string_similarity, SimilarityAlgorithm},
};
use tokio::sync::Semaphore;

use crate::Provider;

const AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "wav", "aiff", "aif", "alac", "m4a", "mp3", "ogg", "opus",
];
const LOSSLESS_EXTENSIONS: &[&str] = &["flac", "wav", "aiff", "aif", "alac"];

/// `slskd` runs at most 2 concurrent Soulseek searches internally (`maximumConcurrentSearches = 2`);
/// additional searches are queued server-side and burn their `searchTimeout` while waiting.
const SLSKD_SEARCH_SLOTS: usize = 2;
const SEARCH_START_ATTEMPTS: usize = 3;
const SEARCH_START_RETRY_DELAY: Duration = Duration::from_secs(2);
const STATUS_POLL_INTERVAL: Duration = Duration::from_millis(250);
const RESPONSE_SETTLE_BUDGET: Duration = Duration::from_secs(8);
const RESPONSE_SETTLE_INTERVAL: Duration = Duration::from_millis(600);
const EMPTY_CONFIRMATION_BUDGET: Duration = Duration::from_secs(4);
const SEARCH_CEILING_GRACE: Duration = Duration::from_secs(10);

fn search_semaphore() -> &'static Arc<Semaphore> {
    static SEM: OnceLock<Arc<Semaphore>> = OnceLock::new();
    SEM.get_or_init(|| Arc::new(Semaphore::new(SLSKD_SEARCH_SLOTS)))
}

pub struct Slskd;

impl Slskd {
    pub fn new() -> Self {
        Self
    }

    pub fn is_configured() -> bool {
        Config::get().downloader.slskd.is_configured()
    }

    fn base_url() -> SoundomeResult<String> {
        let cfg = &Config::get().downloader.slskd;
        let url = cfg
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::ProviderUnavailable("slskd (missing url)".to_string()))?;
        Ok(url.trim_end_matches('/').to_string())
    }

    fn api_key() -> SoundomeResult<String> {
        let cfg = &Config::get().downloader.slskd;
        cfg.api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(|| Error::ProviderUnavailable("slskd (missing api_key)".to_string()))
    }

    fn client() -> SoundomeResult<reqwest::Client> {
        HttpClientBuilder::get_reqwest_client_builder()?
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| Error::Network(e.to_string()))
    }

    /// Verify connectivity and API key against `slskd`.
    pub async fn test_connection() -> SoundomeResult<String> {
        if !Self::is_configured() {
            return Err(Error::ProviderUnavailable("slskd".to_string()));
        }
        let base = Self::base_url()?;
        let api_key = Self::api_key()?;
        let client = Self::client()?;
        let resp = client
            .get(format!("{base}/api/v0/application"))
            .header("X-API-Key", &api_key)
            .send()
            .await
            .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?;

        let status = resp.status();
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(Error::Http(
                "slskd".to_string(),
                format!("unauthorized ({status})"),
            ));
        }
        if !status.is_success() {
            return Err(Error::Http("slskd".to_string(), format!("status {status}")));
        }
        Ok(format!("slskd reachable at {base}"))
    }

    /// Search for a complete album folder on Soulseek and download all audio files
    /// into `target_dir`. Returns `Ok(None)` if no suitable album folder is found.
    pub async fn grab_album(
        album_artist: &str,
        album_title: &str,
        expected_count: usize,
        target_dir: &Path,
    ) -> SoundomeResult<Option<Vec<PathBuf>>> {
        if !Self::is_configured() {
            return Ok(None);
        }
        let cfg = &Config::get().downloader.slskd;
        let base = Self::base_url()?;
        let api_key = Self::api_key()?;
        let client = Self::client()?;

        let query = format!("{album_artist} {album_title}").trim().to_string();
        if query.is_empty() {
            return Ok(None);
        }

        let timeout_secs = cfg.search_timeout_secs.max(5);
        let req = SearchRequest {
            search_text: query,
            filter_responses: true,
            search_timeout: timeout_secs * 1000,
        };

        let created: SearchStateResponse = client
            .post(format!("{base}/api/v0/searches"))
            .header("X-API-Key", &api_key)
            .json(&req)
            .send()
            .await
            .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?
            .error_for_status()
            .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?
            .json()
            .await
            .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?;

        let deadline = Instant::now() + Duration::from_secs(timeout_secs);
        let mut final_state = created;
        while !final_state.is_complete && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(800)).await;
            let resp = client
                .get(format!(
                    "{base}/api/v0/searches/{}?includeResponses=true",
                    final_state.id
                ))
                .header("X-API-Key", &api_key)
                .send()
                .await
                .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?
                .error_for_status()
                .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?;
            final_state = resp
                .json()
                .await
                .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?;
        }

        let min_files = expected_count.min(2).max(1);
        let album_lower = album_title.to_lowercase();
        let artist_lower = album_artist.to_lowercase();

        // Group files by (username, parent_directory)
        let mut groups: std::collections::HashMap<(&str, String), (bool, Vec<&SlskdFile>)> =
            std::collections::HashMap::new();
        for peer in &final_state.responses {
            for file in &peer.files {
                if file.is_locked {
                    continue;
                }
                let Some(ext) = file_extension(&file.filename) else {
                    continue;
                };
                if !AUDIO_EXTENSIONS.contains(&ext.as_str()) {
                    continue;
                }
                let norm = file.filename.replace('\\', "/");
                let parent = Path::new(&norm)
                    .parent()
                    .and_then(|p| p.to_str())
                    .unwrap_or("")
                    .to_string();
                let entry = groups
                    .entry((&peer.username, parent))
                    .or_insert_with(|| (peer.has_free_upload_slot, Vec::new()));
                entry.1.push(file);
            }
        }

        let best_group = groups
            .into_iter()
            .filter_map(|((username, parent), (free_slot, files))| {
                if files.len() < min_files {
                    return None;
                }
                let parent_lower = parent.to_lowercase();
                if !parent_lower.contains(&album_lower) && !album_lower.is_empty() {
                    return None;
                }
                let lossless_count = files
                    .iter()
                    .filter(|f| {
                        file_extension(&f.filename)
                            .as_deref()
                            .is_some_and(is_lossless)
                    })
                    .count();
                let mut score: i64 = (files.len() as i64) * 20 + (lossless_count as i64) * 30;
                if parent_lower.contains(&artist_lower) {
                    score += 40;
                }
                if free_slot {
                    score += 30;
                }
                if expected_count > 0 && files.len() >= expected_count {
                    score += 50;
                }
                Some((score, username, files))
            })
            .max_by_key(|(score, _, _)| *score);

        let _ = client
            .delete(format!("{base}/api/v0/searches/{}", final_state.id))
            .header("X-API-Key", &api_key)
            .send()
            .await;

        let Some((_, username, files)) = best_group else {
            return Ok(None);
        };

        let items: Vec<EnqueueDownloadItem> = files
            .iter()
            .map(|f| EnqueueDownloadItem {
                filename: f.filename.clone(),
                size: f.size,
            })
            .collect();

        client
            .post(format!("{base}/api/v0/transfers/downloads/{username}"))
            .header("X-API-Key", &api_key)
            .json(&items)
            .send()
            .await
            .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?
            .error_for_status()
            .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?;

        let dl_deadline = Instant::now() + Duration::from_secs(cfg.download_timeout_secs.max(30));
        let wanted: std::collections::HashSet<&str> =
            files.iter().map(|f| f.filename.as_str()).collect();

        loop {
            if Instant::now() >= dl_deadline {
                return Err(Error::TrackDownloadFailed(
                    "slskd album grab timed out".to_string(),
                ));
            }
            tokio::time::sleep(Duration::from_secs(3)).await;

            let transfers: UserTransfers = client
                .get(format!("{base}/api/v0/transfers/downloads/{username}"))
                .header("X-API-Key", &api_key)
                .send()
                .await
                .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?
                .error_for_status()
                .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?
                .json()
                .await
                .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?;

            let mut succeeded = 0usize;
            for tf in transfers.directories.iter().flat_map(|d| d.files.iter()) {
                if !wanted.contains(tf.filename.as_str()) {
                    continue;
                }
                let lower = tf.state.to_lowercase();
                if lower.contains("errored")
                    || lower.contains("cancelled")
                    || lower.contains("rejected")
                    || lower.contains("timedout")
                {
                    return Err(Error::TrackDownloadFailed(format!(
                        "slskd album transfer failed ({}) for {}",
                        tf.state, tf.filename
                    )));
                }
                if lower.contains("succeeded") {
                    succeeded += 1;
                }
            }
            if succeeded >= wanted.len() {
                break;
            }
        }

        tokio::fs::create_dir_all(target_dir).await?;
        let mut local_files = Vec::new();
        for f in &files {
            if let Some(src) = resolve_downloaded_file(&f.filename, cfg) {
                let normalized = f.filename.replace('\\', "/");
                let name = Path::new(&normalized)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("track.flac");
                let dst = target_dir.join(name);
                tokio::fs::copy(&src, &dst).await?;
                local_files.push(dst);
            }
        }

        Ok((!local_files.is_empty()).then_some(local_files))
    }
}

impl Default for Slskd {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SearchRequest {
    search_text: String,
    filter_responses: bool,
    search_timeout: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchStateResponse {
    id: String,
    #[serde(default)]
    is_complete: bool,
    #[serde(default)]
    ended_at: Option<String>,
    #[serde(default)]
    response_count: usize,
    #[serde(default)]
    file_count: usize,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    responses: Vec<SearchPeerResponse>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchPeerResponse {
    username: String,
    #[serde(default)]
    has_free_upload_slot: bool,
    #[serde(default)]
    queue_length: u32,
    #[serde(default)]
    upload_speed: u64,
    #[serde(default)]
    files: Vec<SlskdFile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SlskdFile {
    filename: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    bit_rate: Option<u32>,
    #[serde(default)]
    length: Option<u32>,
    #[serde(default)]
    is_locked: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct EnqueueDownloadItem {
    filename: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UserTransfers {
    #[serde(default)]
    directories: Vec<TransferDirectory>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferDirectory {
    #[serde(default)]
    files: Vec<TransferFile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransferFile {
    #[serde(default)]
    id: Option<String>,
    filename: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    bytes_transferred: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate<'a> {
    username: &'a str,
    filename: &'a str,
    size: u64,
    score: i64,
}

fn file_extension(filename: &str) -> Option<String> {
    let normalized = filename.replace('\\', "/");
    Path::new(&normalized)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
}

fn file_stem_name(filename: &str) -> String {
    let normalized = filename.replace('\\', "/");
    Path::new(&normalized)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string()
}

fn is_lossless(ext: &str) -> bool {
    LOSSLESS_EXTENSIONS.contains(&ext)
}

fn score_candidate(
    track: &Track,
    peer: &SearchPeerResponse,
    file: &SlskdFile,
    prefer_lossless: bool,
    prefer_compressed: bool,
    min_bitrate_kbps: Option<u32>,
    max_queue_length: Option<u32>,
) -> Option<i64> {
    if file.is_locked {
        return None;
    }
    if !peer.has_free_upload_slot {
        if let Some(max_q) = max_queue_length.filter(|&m| m > 0) {
            if peer.queue_length > max_q {
                return None;
            }
        }
    }
    let ext = file_extension(&file.filename)?;
    if !AUDIO_EXTENSIONS.contains(&ext.as_str()) {
        return None;
    }

    let lossless = is_lossless(&ext);
    if !lossless {
        if let (Some(min_br), Some(actual_br)) = (min_bitrate_kbps, file.bit_rate) {
            if actual_br < min_br {
                return None;
            }
        }
    }

    // Duration check when both sides report duration (track.duration is in seconds or ms;
    // Soundome stores Track.duration in seconds).
    if let (Some(expected_s), Some(actual_s)) = (track.duration, file.length) {
        let diff = (expected_s as i64 - actual_s as i64).abs();
        if diff > 15 {
            return None;
        }
    }

    let stem = file_stem_name(&file.filename);
    let normalized_path = file.filename.replace('\\', "/").to_lowercase();
    let title_sim = string_similarity(
        &stem.to_lowercase(),
        &track.title.to_lowercase(),
        SimilarityAlgorithm::Smart,
    );
    let title_contains = normalized_path.contains(&track.title.to_lowercase());
    if title_sim < 0.45 && !title_contains {
        return None;
    }

    let artist_match = track
        .artists
        .iter()
        .any(|a| normalized_path.contains(&a.name.to_lowercase()));
    if !track.artists.is_empty() && !artist_match && title_sim < 0.70 {
        return None;
    }

    let mut score: i64 = (title_sim * 100.0) as i64;
    if artist_match {
        score += 40;
    }
    if peer.has_free_upload_slot {
        score += 30;
    } else if peer.queue_length > 0 {
        score -= (peer.queue_length.min(200) / 5) as i64;
    }
    if lossless {
        score += if prefer_lossless {
            60
        } else if prefer_compressed {
            -40
        } else {
            20
        };
    } else if let Some(br) = file.bit_rate {
        score += (br.min(320) / 10) as i64;
    }
    if peer.upload_speed > 0 {
        score += 5;
    }

    Some(score)
}

/// Encode `slskd://{username}/{size}/{filename}` into a provider URL so
/// `download()` has everything it needs without an extra lookup.
fn encode_slskd_url(username: &str, size: u64, filename: &str) -> String {
    format!("slskd://{username}/{size}/{filename}")
}

fn parse_slskd_url(url: &str) -> SoundomeResult<(&str, u64, &str)> {
    let rest = url
        .strip_prefix("slskd://")
        .ok_or_else(|| Error::InvalidUrl(url.to_string()))?;
    let (username, rest) = rest
        .split_once('/')
        .ok_or_else(|| Error::InvalidUrl(url.to_string()))?;
    let (size_str, filename) = rest
        .split_once('/')
        .ok_or_else(|| Error::InvalidUrl(url.to_string()))?;
    let size = size_str
        .parse::<u64>()
        .map_err(|_| Error::InvalidUrl(url.to_string()))?;
    if username.is_empty() || filename.is_empty() {
        return Err(Error::InvalidUrl(url.to_string()));
    }
    Ok((username, size, filename))
}

/// Resolve the completed file on the local filesystem using `remote_path_prefix`
/// -> `local_path_prefix` mapping and/or `download_dir`.
///
/// Note that `slskd` reports `remote_filename` as the remote Soulseek peer's
/// shared path (e.g. `music\toneden\track.wav`), not `slskd`'s own container
/// path. `slskd` writes completed files under its download directory as
/// `{download_dir}/{parent_folder}/{file}` or `{download_dir}/{file}`.
/// When `download_dir` is omitted and only `remote_path_prefix` +
/// `local_path_prefix` are configured (common in container setups), we also
/// probe `local_path_prefix` (and any `download_dir` remapped through
/// `remote_path_prefix` -> `local_path_prefix`) as a base download directory.
fn resolve_downloaded_file(
    remote_filename: &str,
    cfg: &config::models::SlskdConfig,
) -> Option<PathBuf> {
    let normalized = remote_filename.replace('\\', "/");

    let mapped_prefix = match (
        cfg.remote_path_prefix
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        cfg.local_path_prefix
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    ) {
        (Some(rp), Some(lp)) => Some((rp.replace('\\', "/").trim_end_matches('/').to_string(), lp)),
        _ => None,
    };

    if let Some((ref rp, lp)) = mapped_prefix {
        if let Some(rel) = normalized.strip_prefix(rp.as_str()) {
            let candidate = Path::new(lp).join(rel.trim_start_matches('/'));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let mut base_dirs: Vec<PathBuf> = Vec::new();
    if let Some(download_dir) = cfg
        .download_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some((ref rp, lp)) = mapped_prefix {
            let norm_dd = download_dir.replace('\\', "/");
            if let Some(rel) = norm_dd.strip_prefix(rp.as_str()) {
                base_dirs.push(Path::new(lp).join(rel.trim_start_matches('/')));
            }
        }
        base_dirs.push(PathBuf::from(download_dir));
    }
    if let Some(lp) = cfg
        .local_path_prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let lp_buf = PathBuf::from(lp);
        if !base_dirs.contains(&lp_buf) {
            base_dirs.push(lp_buf);
        }
    }

    let parts: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
    for dir in base_dirs {
        // slskd typically stores files under `{download_dir}/{parent_folder}/{file}` or `{download_dir}/{file}`
        if parts.len() >= 2 {
            let two = dir
                .join(parts[parts.len() - 2])
                .join(parts[parts.len() - 1]);
            if two.is_file() {
                return Some(two);
            }
        }
        if let Some(last) = parts.last() {
            let one = dir.join(last);
            if one.is_file() {
                return Some(one);
            }
        }
        if parts.len() > 2 && !parts[0].ends_with(':') {
            let full = parts.iter().fold(dir.clone(), |acc, p| acc.join(p));
            if full.is_file() {
                return Some(full);
            }
        }
    }

    let direct = PathBuf::from(&normalized);
    direct.is_file().then_some(direct)
}

fn found_something(state: &SearchStateResponse) -> bool {
    state.response_count > 0
        || state.file_count > 0
        || state
            .state
            .as_deref()
            .is_some_and(|s| s.to_ascii_lowercase().contains("limitreached"))
}

async fn start_search_with_retry(
    client: &reqwest::Client,
    base: &str,
    api_key: &str,
    req: &SearchRequest,
) -> SoundomeResult<SearchStateResponse> {
    for attempt in 1..=SEARCH_START_ATTEMPTS {
        let resp = client
            .post(format!("{base}/api/v0/searches"))
            .header("X-API-Key", api_key)
            .json(req)
            .send()
            .await
            .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?;

        if resp.status() == StatusCode::TOO_MANY_REQUESTS && attempt < SEARCH_START_ATTEMPTS {
            tracing::debug!(
                attempt,
                "slskd was busy starting another search (429), retrying in {}s",
                SEARCH_START_RETRY_DELAY.as_secs()
            );
            tokio::time::sleep(SEARCH_START_RETRY_DELAY).await;
            continue;
        }

        return resp
            .error_for_status()
            .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?
            .json()
            .await
            .map_err(|e| Error::Http("slskd".to_string(), e.to_string()));
    }

    Err(Error::Http(
        "slskd".to_string(),
        "exhausted search start retries".to_string(),
    ))
}

async fn get_search_state(
    client: &reqwest::Client,
    base: &str,
    api_key: &str,
    search_id: &str,
    include_responses: bool,
) -> SoundomeResult<SearchStateResponse> {
    client
        .get(format!(
            "{base}/api/v0/searches/{search_id}?includeResponses={include_responses}"
        ))
        .header("X-API-Key", api_key)
        .send()
        .await
        .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?
        .error_for_status()
        .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?
        .json()
        .await
        .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))
}

/// Poll `slskd` with `includeResponses=false` until the search completes and `ended_at`
/// is recorded (signaling that responses have been flushed to `slskd`'s store) or the
/// settle budget elapses. Drops `slot_permit` as soon as `is_complete` becomes `true` so
/// the next queued search can use `slskd`'s search slot while this one settles.
async fn wait_for_search_end(
    client: &reqwest::Client,
    base: &str,
    api_key: &str,
    search_id: &str,
    ceiling: Duration,
    mut slot_permit: Option<tokio::sync::OwnedSemaphorePermit>,
) -> SoundomeResult<Option<SearchStateResponse>> {
    let started = Instant::now();
    let mut completed_at: Option<Instant> = None;

    loop {
        let status = get_search_state(client, base, api_key, search_id, false).await?;

        if status.is_complete && completed_at.is_none() {
            completed_at = Some(Instant::now());
            drop(slot_permit.take());
        }

        if status.ended_at.is_some()
            || completed_at.is_some_and(|t| t.elapsed() >= RESPONSE_SETTLE_BUDGET)
        {
            return Ok(Some(status));
        }

        if completed_at.is_none() && started.elapsed() >= ceiling {
            return Ok(None);
        }

        tokio::time::sleep(STATUS_POLL_INTERVAL).await;
    }
}

/// Fetch responses once `slskd` has finished writing them, or poll until the response
/// count settles when `ended_at` was not yet observed (`slskd` write-behind).
async fn fetch_settled_responses(
    client: &reqwest::Client,
    base: &str,
    api_key: &str,
    ended: SearchStateResponse,
) -> SearchStateResponse {
    let search_id = ended.id.clone();

    if ended.ended_at.is_some() {
        let started = Instant::now();
        while started.elapsed() < RESPONSE_SETTLE_BUDGET {
            match get_search_state(client, base, api_key, &search_id, true).await {
                Ok(full) => return full,
                Err(e) => {
                    tracing::debug!(search_id, error = %e, "Retrying slskd response fetch");
                    tokio::time::sleep(RESPONSE_SETTLE_INTERVAL).await;
                }
            }
        }
        return ended;
    }

    let mut best = get_search_state(client, base, api_key, &search_id, true)
        .await
        .ok();
    let mut best_count = best.as_ref().map_or(0, |s| s.responses.len());
    let mut expected = ended
        .response_count
        .max(best.as_ref().map_or(0, |s| s.response_count));
    let mut has_results = found_something(&ended) || best.as_ref().is_some_and(found_something);

    let started = Instant::now();
    while best_count < expected
        || (best_count == 0 && (has_results || started.elapsed() < EMPTY_CONFIRMATION_BUDGET))
    {
        if started.elapsed() >= RESPONSE_SETTLE_BUDGET {
            break;
        }
        tokio::time::sleep(RESPONSE_SETTLE_INTERVAL).await;

        let Ok(refetched) = get_search_state(client, base, api_key, &search_id, true).await else {
            continue;
        };
        let count = refetched.responses.len();
        expected = expected.max(refetched.response_count);
        has_results |= found_something(&refetched);

        if count > best_count {
            best = Some(refetched);
            best_count = count;
            continue;
        }

        if best_count > 0 {
            break;
        }
    }

    best.unwrap_or(ended)
}

async fn cancel_and_delete_search(
    client: &reqwest::Client,
    base: &str,
    api_key: &str,
    search_id: &str,
) {
    let _ = client
        .put(format!("{base}/api/v0/searches/{search_id}"))
        .header("X-API-Key", api_key)
        .send()
        .await;
    delete_search(client, base, api_key, search_id).await;
}

async fn delete_search(client: &reqwest::Client, base: &str, api_key: &str, search_id: &str) {
    let _ = client
        .delete(format!("{base}/api/v0/searches/{search_id}"))
        .header("X-API-Key", api_key)
        .send()
        .await;
}

async fn cancel_and_remove_transfer(
    client: &reqwest::Client,
    base: &str,
    api_key: &str,
    username: &str,
    transfer_id: Option<&str>,
) {
    let Some(id) = transfer_id else {
        return;
    };
    let _ = client
        .delete(format!(
            "{base}/api/v0/transfers/downloads/{username}/{id}?remove=true"
        ))
        .header("X-API-Key", api_key)
        .send()
        .await;
}

#[async_trait]
impl Provider for Slskd {
    async fn search(&self, track: &Track) -> SoundomeResult<Reference> {
        if !Self::is_configured() {
            return Err(Error::ProviderUnavailable("slskd".to_string()));
        }

        let cfg = &Config::get().downloader.slskd;
        let base = Self::base_url()?;
        let api_key = Self::api_key()?;
        let client = Self::client()?;

        let artist_part = track
            .artists
            .first()
            .map(|a| a.name.as_str())
            .unwrap_or_default();
        let query = format!("{artist_part} {}", track.title).trim().to_string();
        if query.is_empty() {
            return Err(Error::NoMatch("slskd".to_string(), track.display()));
        }

        let timeout_secs = cfg.search_timeout_secs.max(3);
        let req = SearchRequest {
            search_text: query.clone(),
            filter_responses: true,
            search_timeout: timeout_secs * 1000,
        };

        let slot_permit = search_semaphore()
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| {
                Error::Http("slskd".to_string(), format!("search semaphore closed: {e}"))
            })?;

        let created = start_search_with_retry(&client, &base, &api_key, &req).await?;
        let search_id = created.id.clone();
        let ceiling = Duration::from_secs(timeout_secs) + SEARCH_CEILING_GRACE;

        let Some(ended) = wait_for_search_end(
            &client,
            &base,
            &api_key,
            &search_id,
            ceiling,
            Some(slot_permit),
        )
        .await?
        else {
            tracing::debug!(
                search_id,
                query = %query,
                ceiling_secs = ceiling.as_secs(),
                "slskd search did not complete within ceiling, cancelling"
            );
            cancel_and_delete_search(&client, &base, &api_key, &search_id).await;
            return Err(Error::NoMatch("slskd".to_string(), query));
        };

        let final_state = fetch_settled_responses(&client, &base, &api_key, ended).await;
        let peer_count = final_state.responses.len();
        let total_files: usize = final_state.responses.iter().map(|p| p.files.len()).sum();

        tracing::debug!(
            search_id,
            query = %query,
            is_complete = final_state.is_complete,
            ended_at = ?final_state.ended_at,
            response_count = final_state.response_count,
            peer_count,
            total_files,
            "slskd search finished"
        );

        let best = final_state
            .responses
            .iter()
            .flat_map(|peer| {
                peer.files.iter().filter_map(move |file| {
                    score_candidate(
                        track,
                        peer,
                        file,
                        cfg.prefer_lossless,
                        cfg.prefer_compressed,
                        cfg.min_bitrate_kbps,
                        cfg.max_queue_length,
                    )
                    .map(|score| Candidate {
                        username: &peer.username,
                        filename: &file.filename,
                        size: file.size,
                        score,
                    })
                })
            })
            .max_by_key(|c| c.score);

        // Best-effort cleanup of the search state on slskd
        delete_search(&client, &base, &api_key, &search_id).await;

        let chosen = best.ok_or_else(|| {
            tracing::debug!(
                search_id,
                query = %query,
                peer_count,
                total_files,
                min_bitrate_kbps = ?cfg.min_bitrate_kbps,
                max_queue_length = ?cfg.max_queue_length,
                track_duration = ?track.duration,
                "slskd returned no acceptable candidate"
            );
            Error::NoMatch("slskd".to_string(), query)
        })?;
        let url = encode_slskd_url(chosen.username, chosen.size, chosen.filename);

        Ok(Reference {
            id: None,
            ref_type: ReferenceType::Provider,
            platform: Platform::Soulseek,
            external_id: Some(format!("{}::{}", chosen.username, chosen.filename)),
            external_url: Some(url),
        })
    }

    async fn download(
        &mut self,
        url: &str,
        file_name: &str,
        base_library_dir: PathBuf,
    ) -> SoundomeResult<PathBuf> {
        if !Self::is_configured() {
            return Err(Error::ProviderUnavailable("slskd".to_string()));
        }

        let (username, size, remote_filename) = parse_slskd_url(url)?;
        let cfg = &Config::get().downloader.slskd;
        let base = Self::base_url()?;
        let api_key = Self::api_key()?;
        let client = Self::client()?;

        let body = vec![EnqueueDownloadItem {
            filename: remote_filename.to_string(),
            size,
        }];

        client
            .post(format!("{base}/api/v0/transfers/downloads/{username}"))
            .header("X-API-Key", &api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?
            .error_for_status()
            .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?;

        let started_at = Instant::now();
        let queue_timeout = Duration::from_secs(cfg.queue_timeout_secs.max(5));
        let deadline = started_at + Duration::from_secs(cfg.download_timeout_secs.max(10));
        let mut transfer_started = false;
        let mut last_transfer_id: Option<String> = None;

        loop {
            if Instant::now() >= deadline {
                cancel_and_remove_transfer(
                    &client,
                    &base,
                    &api_key,
                    username,
                    last_transfer_id.as_deref(),
                )
                .await;
                return Err(Error::TrackDownloadFailed(format!(
                    "slskd transfer timed out for {remote_filename}"
                )));
            }

            if !transfer_started && started_at.elapsed() >= queue_timeout {
                cancel_and_remove_transfer(
                    &client,
                    &base,
                    &api_key,
                    username,
                    last_transfer_id.as_deref(),
                )
                .await;
                return Err(Error::TrackDownloadFailed(format!(
                    "slskd transfer remained queued after {}s for {remote_filename}",
                    queue_timeout.as_secs()
                )));
            }

            tokio::time::sleep(Duration::from_secs(2)).await;

            let transfers: UserTransfers = client
                .get(format!("{base}/api/v0/transfers/downloads/{username}"))
                .header("X-API-Key", &api_key)
                .send()
                .await
                .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?
                .error_for_status()
                .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?
                .json()
                .await
                .map_err(|e| Error::Http("slskd".to_string(), e.to_string()))?;

            let file_state = transfers
                .directories
                .iter()
                .flat_map(|d| d.files.iter())
                .find(|f| f.filename == remote_filename);

            if let Some(tf) = file_state {
                if let Some(id) = &tf.id {
                    last_transfer_id = Some(id.clone());
                }
                let lower = tf.state.to_lowercase();
                if lower.contains("succeeded") {
                    break;
                }
                if lower.contains("inprogress") || tf.bytes_transferred > 0 {
                    transfer_started = true;
                }
                if lower.contains("errored")
                    || lower.contains("cancelled")
                    || lower.contains("rejected")
                    || lower.contains("timedout")
                {
                    return Err(Error::TrackDownloadFailed(format!(
                        "slskd transfer failed ({}) for {remote_filename}",
                        tf.state
                    )));
                }
            }
        }

        let source_path = resolve_downloaded_file(remote_filename, cfg).ok_or_else(|| {
            Error::Config(format!(
                "slskd finished downloading '{remote_filename}', but Soundome could not locate it on disk. \
                 Configure downloader.slskd.download_dir or remote_path_prefix/local_path_prefix."
            ))
        })?;

        tokio::fs::create_dir_all(&base_library_dir).await?;
        let ext = file_extension(remote_filename).unwrap_or_else(|| "flac".to_string());
        let target_path = base_library_dir.join(format!("{file_name}.{ext}"));
        tokio::fs::copy(&source_path, &target_path).await?;
        Ok(target_path)
    }

    fn is_valid_url(url: &str) -> bool {
        parse_slskd_url(url).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_slskd_url() {
        let url = encode_slskd_url("alice", 123456, "Music/Artist/01 - Song.flac");
        assert!(Slskd::is_valid_url(&url));
        let (user, size, file) = parse_slskd_url(&url).unwrap();
        assert_eq!(user, "alice");
        assert_eq!(size, 123456);
        assert_eq!(file, "Music/Artist/01 - Song.flac");
    }

    #[test]
    fn rejects_invalid_slskd_url() {
        assert!(!Slskd::is_valid_url("https://example.com/a.flac"));
        assert!(!Slskd::is_valid_url("slskd://alice/notanumber/a.flac"));
    }

    #[test]
    fn resolves_downloaded_file_via_local_path_prefix_fallback() {
        let root = std::env::temp_dir().join(format!("soundome_slskd_test_{}", std::process::id()));
        let target_dir = root.join("toneden");
        std::fs::create_dir_all(&target_dir).unwrap();
        let file_path = target_dir.join("3228 - Track.wav");
        std::fs::write(&file_path, b"wav").unwrap();

        let cfg = config::models::SlskdConfig {
            remote_path_prefix: Some("/music/downloads".to_string()),
            local_path_prefix: Some(root.to_string_lossy().to_string()),
            ..Default::default()
        };

        let resolved = resolve_downloaded_file(r"music\toneden\3228 - Track.wav", &cfg);
        assert_eq!(resolved.as_deref(), Some(file_path.as_path()));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn resolves_downloaded_file_via_remapped_download_dir() {
        let root =
            std::env::temp_dir().join(format!("soundome_slskd_test_remap_{}", std::process::id()));
        let target_dir = root.join("sub").join("toneden");
        std::fs::create_dir_all(&target_dir).unwrap();
        let file_path = target_dir.join("track.flac");
        std::fs::write(&file_path, b"flac").unwrap();

        let cfg = config::models::SlskdConfig {
            download_dir: Some("/music/downloads/sub".to_string()),
            remote_path_prefix: Some("/music/downloads".to_string()),
            local_path_prefix: Some(root.to_string_lossy().to_string()),
            ..Default::default()
        };

        let resolved = resolve_downloaded_file(r"music\toneden\track.flac", &cfg);
        assert_eq!(resolved.as_deref(), Some(file_path.as_path()));

        let _ = std::fs::remove_dir_all(&root);
    }
}
