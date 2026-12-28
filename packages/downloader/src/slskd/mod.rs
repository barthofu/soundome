//! Soulseek (`slskd`) download provider.
//!
//! Integrates with a running `slskd` instance over its HTTP API (`/api/v0/...`)
//! using the shared proxy-aware `HttpClientBuilder`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use config::Config;
use serde::{Deserialize, Serialize};
use shared::{
    errors::Error,
    http::HttpClientBuilder,
    models::{Platform, Reference, ReferenceType, Track},
    types::SoundomeResult,
    utils::string::{string_similarity, SimilarityAlgorithm},
};

use crate::Provider;

const AUDIO_EXTENSIONS: &[&str] = &["flac", "wav", "aiff", "aif", "alac", "m4a", "mp3", "ogg", "opus"];
const LOSSLESS_EXTENSIONS: &[&str] = &["flac", "wav", "aiff", "aif", "alac"];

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
            return Err(Error::Http("slskd".to_string(), format!("unauthorized ({status})")));
        }
        if !status.is_success() {
            return Err(Error::Http("slskd".to_string(), format!("status {status}")));
        }
        Ok(format!("slskd reachable at {base}"))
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
    responses: Vec<SearchPeerResponse>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchPeerResponse {
    username: String,
    #[serde(default)]
    has_free_upload_slot: bool,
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
    filename: String,
    #[serde(default)]
    state: String,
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
    min_bitrate_kbps: Option<u32>,
) -> Option<i64> {
    if file.is_locked {
        return None;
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
    }
    if lossless {
        score += if prefer_lossless { 60 } else { 20 };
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
fn resolve_downloaded_file(remote_filename: &str, cfg: &config::models::SlskdConfig) -> Option<PathBuf> {
    let normalized = remote_filename.replace('\\', "/");

    if let (Some(remote_prefix), Some(local_prefix)) = (
        cfg.remote_path_prefix.as_deref(),
        cfg.local_path_prefix.as_deref(),
    ) {
        let rp = remote_prefix.trim_end_matches('/');
        if let Some(rel) = normalized.strip_prefix(rp) {
            let candidate = Path::new(local_prefix).join(rel.trim_start_matches('/'));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if let Some(download_dir) = cfg.download_dir.as_deref() {
        let dir = Path::new(download_dir);
        let parts: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
        // slskd typically stores files under `{download_dir}/{parent_folder}/{file}` or `{download_dir}/{file}`
        if parts.len() >= 2 {
            let two = dir.join(parts[parts.len() - 2]).join(parts[parts.len() - 1]);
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
    }

    let direct = PathBuf::from(&normalized);
    direct.is_file().then_some(direct)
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
                        cfg.min_bitrate_kbps,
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
        let _ = client
            .delete(format!("{base}/api/v0/searches/{}", final_state.id))
            .header("X-API-Key", &api_key)
            .send()
            .await;

        let chosen = best.ok_or_else(|| Error::NoMatch("slskd".to_string(), query))?;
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

        let deadline = Instant::now() + Duration::from_secs(cfg.download_timeout_secs.max(10));
        loop {
            if Instant::now() >= deadline {
                return Err(Error::TrackDownloadFailed(format!(
                    "slskd transfer timed out for {remote_filename}"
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
                let lower = tf.state.to_lowercase();
                if lower.contains("succeeded") {
                    break;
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
}
