//! `deemix` (Deezer) download provider.
//!
//! Integrates with a running `deemix` server over its HTTP API (`/api/...`)
//! using the shared proxy-aware `HttpClientBuilder` and express-session cookie
//! reuse.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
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

#[derive(Default)]
struct SessionState {
    url: String,
    cookie: String,
}

static SESSION: OnceLock<Mutex<SessionState>> = OnceLock::new();

fn session_lock() -> &'static Mutex<SessionState> {
    SESSION.get_or_init(|| Mutex::new(SessionState::default()))
}

fn current_cookie(base_url: &str) -> Option<String> {
    let mut guard = session_lock().lock().ok()?;
    if guard.url != base_url {
        guard.url = base_url.to_string();
        guard.cookie.clear();
        return None;
    }
    (!guard.cookie.is_empty()).then(|| guard.cookie.clone())
}

fn update_cookie(base_url: &str, headers: &reqwest::header::HeaderMap) {
    if let Some(raw) = headers
        .get(reqwest::header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(pair) = raw.split(';').next() {
            let trimmed = pair.trim();
            if !trimmed.is_empty() {
                if let Ok(mut guard) = session_lock().lock() {
                    guard.url = base_url.to_string();
                    guard.cookie = trimmed.to_string();
                }
            }
        }
    }
}

pub struct Deemix;

impl Deemix {
    pub fn new() -> Self {
        Self
    }

    pub fn is_configured() -> bool {
        Config::get().downloader.deemix.is_configured()
    }

    fn base_url() -> SoundomeResult<String> {
        let cfg = &Config::get().downloader.deemix;
        let url = cfg
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::ProviderUnavailable("deemix (missing url)".to_string()))?;
        Ok(url.trim_end_matches('/').to_string())
    }

    fn effective_bitrate() -> u8 {
        normalize_bitrate(Config::get().downloader.deemix.bitrate)
    }

    fn client() -> SoundomeResult<reqwest::Client> {
        HttpClientBuilder::get_reqwest_client_builder()?
            .timeout(Duration::from_secs(45))
            .build()
            .map_err(|e| Error::Network(e.to_string()))
    }

    async fn get_json_with_query<T: for<'de> Deserialize<'de>>(
        client: &reqwest::Client,
        base: &str,
        path: &str,
        query: &[(&str, &str)],
    ) -> SoundomeResult<T> {
        let mut req = client.get(format!("{base}{path}")).query(query);
        if let Some(cookie) = current_cookie(base) {
            req = req.header(reqwest::header::COOKIE, cookie);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| Error::Http("deemix".to_string(), e.to_string()))?;
        update_cookie(base, resp.headers());
        let resp = resp
            .error_for_status()
            .map_err(|e| Error::Http("deemix".to_string(), e.to_string()))?;
        resp.json()
            .await
            .map_err(|e| Error::Http("deemix".to_string(), e.to_string()))
    }

    async fn get_json<T: for<'de> Deserialize<'de>>(
        client: &reqwest::Client,
        base: &str,
        path: &str,
    ) -> SoundomeResult<T> {
        let mut req = client.get(format!("{base}{path}"));
        if let Some(cookie) = current_cookie(base) {
            req = req.header(reqwest::header::COOKIE, cookie);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| Error::Http("deemix".to_string(), e.to_string()))?;
        update_cookie(base, resp.headers());
        let resp = resp
            .error_for_status()
            .map_err(|e| Error::Http("deemix".to_string(), e.to_string()))?;
        resp.json()
            .await
            .map_err(|e| Error::Http("deemix".to_string(), e.to_string()))
    }

    async fn post_json<B: Serialize, T: for<'de> Deserialize<'de>>(
        client: &reqwest::Client,
        base: &str,
        path: &str,
        body: &B,
    ) -> SoundomeResult<T> {
        let mut req = client.post(format!("{base}{path}")).json(body);
        if let Some(cookie) = current_cookie(base) {
            req = req.header(reqwest::header::COOKIE, cookie);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| Error::Http("deemix".to_string(), e.to_string()))?;
        update_cookie(base, resp.headers());
        let resp = resp
            .error_for_status()
            .map_err(|e| Error::Http("deemix".to_string(), e.to_string()))?;
        resp.json()
            .await
            .map_err(|e| Error::Http("deemix".to_string(), e.to_string()))
    }

    async fn connect(client: &reqwest::Client, base: &str) -> SoundomeResult<ConnectResponse> {
        let first: ConnectResponse = Self::get_json(client, base, "/api/connect").await?;
        if first.autologin == Some(false) {
            return Ok(first);
        }
        let cfg_arl = Config::get()
            .downloader
            .deemix
            .arl
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let arl = cfg_arl.or_else(|| {
            first
                .single_user
                .as_ref()
                .and_then(|u| u.arl.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        });

        let Some(arl) = arl else {
            return Ok(first);
        };

        let mut req = client
            .post(format!("{base}/api/loginArl"))
            .json(&serde_json::json!({ "arl": arl }));
        if let Some(cookie) = current_cookie(base) {
            req = req.header(reqwest::header::COOKIE, cookie);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| Error::Http("deemix".to_string(), e.to_string()))?;
        update_cookie(base, resp.headers());
        let _ = resp
            .error_for_status()
            .map_err(|e| Error::Http("deemix".to_string(), e.to_string()))?;

        Self::get_json(client, base, "/api/connect").await
    }

    async fn require_session(
        client: &reqwest::Client,
        base: &str,
    ) -> SoundomeResult<ConnectResponse> {
        let connected = Self::connect(client, base).await?;
        if connected.deezer_available == Some(false) {
            return Err(Error::ProviderUnavailable(
                "deemix cannot reach Deezer".to_string(),
            ));
        }
        if connected.autologin != Some(false) {
            return Err(Error::ProviderUnavailable(
                "deemix is not logged in (configure downloader.deemix.arl or sign in via deemix UI)".to_string(),
            ));
        }
        Ok(connected)
    }

    /// Verify connectivity and Deezer session on `deemix`.
    pub async fn test_connection() -> SoundomeResult<String> {
        if !Self::is_configured() {
            return Err(Error::ProviderUnavailable("deemix".to_string()));
        }
        let base = Self::base_url()?;
        let client = Self::client()?;
        let connected = Self::require_session(&client, &base).await?;
        let user = connected
            .current_user
            .as_ref()
            .and_then(|u| u.name.as_deref())
            .unwrap_or("unknown");
        let version = connected
            .update
            .as_ref()
            .and_then(|u| u.deemix_version.as_deref())
            .unwrap_or("unknown");
        Ok(format!("deemix connected as {user} (v{version}) at {base}"))
    }

    /// Search for a complete album on Deezer via deemix and download all its
    /// tracks into `target_dir`. Returns `Ok(None)` if no matching album is found.
    pub async fn grab_album(
        album_artist: &str,
        album_title: &str,
        target_dir: &Path,
    ) -> SoundomeResult<Option<Vec<PathBuf>>> {
        if !Self::is_configured() {
            return Ok(None);
        }
        let cfg = &Config::get().downloader.deemix;
        let base = Self::base_url()?;
        let client = Self::client()?;
        let connected = Self::require_session(&client, &base).await?;
        let bitrate = Self::effective_bitrate();

        let query = format!("{album_artist} {album_title}").trim().to_string();
        if query.is_empty() {
            return Ok(None);
        }

        let resp: AlbumSearchResponse = Self::get_json_with_query(
            &client,
            &base,
            "/api/search",
            &[
                ("term", query.as_str()),
                ("type", "album"),
                ("start", "0"),
                ("nb", "5"),
            ],
        )
        .await?;

        let best = resp
            .data
            .iter()
            .filter_map(|alb| {
                if alb.id.is_empty() {
                    return None;
                }
                let t_sim = string_similarity(
                    &alb.title.to_lowercase(),
                    &album_title.to_lowercase(),
                    SimilarityAlgorithm::Smart,
                );
                let a_sim = alb
                    .artist
                    .as_ref()
                    .map(|a| {
                        string_similarity(
                            &a.name.to_lowercase(),
                            &album_artist.to_lowercase(),
                            SimilarityAlgorithm::Smart,
                        )
                    })
                    .unwrap_or(0.0);
                (t_sim >= 0.65 && (album_artist.is_empty() || a_sim >= 0.55))
                    .then_some((alb, (t_sim * 100.0 + a_sim * 80.0) as i64))
            })
            .max_by_key(|(_, s)| *s)
            .map(|(alb, _)| alb);

        let Some(album) = best else {
            return Ok(None);
        };

        let album_url = if album.link.trim().is_empty() {
            format!("https://www.deezer.com/album/{}", album.id)
        } else {
            album.link.trim().to_string()
        };

        let add_resp: AddToQueueResponse = Self::post_json(
            &client,
            &base,
            "/api/addToQueue",
            &AddToQueueRequest {
                url: &album_url,
                bitrate,
            },
        )
        .await?;

        if add_resp.result != Some(true) {
            return Err(Error::TrackDownloadFailed(describe_queue_error(
                add_resp.errid.as_deref(),
                connected.current_user.as_ref(),
                bitrate,
            )));
        }

        let uuid = format!("album_{}_{}", album.id.trim(), bitrate);
        let deadline = Instant::now() + Duration::from_secs(cfg.download_timeout_secs.max(30));
        let remote_files = loop {
            if Instant::now() >= deadline {
                return Err(Error::TrackDownloadFailed(format!(
                    "deemix album download timed out for {album_url}"
                )));
            }
            tokio::time::sleep(Duration::from_secs(3)).await;

            let queue_resp: QueueResponse = Self::get_json(&client, &base, "/api/getQueue").await?;
            let Some(item) = queue_resp.queue.get(&uuid) else {
                continue;
            };
            if item.failed > 0 && item.downloaded == 0 {
                return Err(Error::TrackDownloadFailed(format!(
                    "deemix album failed for {album_url}: {:?}",
                    item.errors
                )));
            }
            let status_lower = item.status.to_lowercase();
            if status_lower.contains("completed") && !item.files.is_empty() {
                break item
                    .files
                    .iter()
                    .map(|f| f.path.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect::<Vec<_>>();
            }
        };

        let _ = client
            .post(format!("{base}/api/removeFromQueue?uuid={uuid}"))
            .send()
            .await;

        tokio::fs::create_dir_all(target_dir).await?;
        let mut local_files = Vec::new();
        for remote in &remote_files {
            if let Some(src) = resolve_downloaded_file(remote, cfg) {
                let normalized = remote.replace('\\', "/");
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

impl Default for Deemix {
    fn default() -> Self {
        Self::new()
    }
}

fn normalize_bitrate(bitrate: u8) -> u8 {
    match bitrate {
        9 | 3 | 1 => bitrate,
        _ => 9,
    }
}

fn build_queue_uuid(track_id: &str, bitrate: u8) -> String {
    format!("track_{}_{}", track_id.trim(), normalize_bitrate(bitrate))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectResponse {
    autologin: Option<bool>,
    deezer_available: Option<bool>,
    single_user: Option<SingleUserInfo>,
    update: Option<UpdateInfo>,
    current_user: Option<DeemixUser>,
}

#[derive(Debug, Deserialize)]
struct SingleUserInfo {
    arl: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateInfo {
    deemix_version: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DeemixUser {
    name: Option<String>,
    can_stream_lossless: Option<bool>,
    can_stream_hq: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    error: Option<String>,
    #[serde(default)]
    data: Vec<DeemixTrack>,
}

#[derive(Debug, Deserialize)]
struct AlbumSearchResponse {
    #[serde(default)]
    data: Vec<DeemixAlbum>,
}

#[derive(Debug, Deserialize)]
struct DeemixAlbum {
    #[serde(deserialize_with = "deserialize_id")]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    link: String,
    #[serde(default)]
    artist: Option<DeemixArtist>,
}

#[derive(Debug, Deserialize)]
struct DeemixTrack {
    #[serde(deserialize_with = "deserialize_id")]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    link: String,
    #[serde(default)]
    duration: Option<u32>,
    #[serde(default)]
    readable: Option<bool>,
    #[serde(default)]
    artist: Option<DeemixArtist>,
}

#[derive(Debug, Deserialize)]
struct DeemixArtist {
    #[serde(default)]
    name: String,
}

fn deserialize_id<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = serde_json::Value::deserialize(deserializer)?;
    match val {
        serde_json::Value::String(s) => Ok(s),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        _ => Ok(String::new()),
    }
}

#[derive(Debug, Serialize)]
struct AddToQueueRequest<'a> {
    url: &'a str,
    bitrate: u8,
}

#[derive(Debug, Deserialize)]
struct AddToQueueResponse {
    result: Option<bool>,
    errid: Option<String>,
    data: Option<AddToQueueData>,
}

#[derive(Debug, Deserialize)]
struct AddToQueueData {
    obj: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct QueueResponse {
    #[serde(default)]
    queue: HashMap<String, QueueItem>,
}

#[derive(Debug, Deserialize)]
struct QueueItem {
    #[serde(default)]
    status: String,
    #[serde(default)]
    files: Vec<QueueFile>,
    #[serde(default)]
    errors: Vec<serde_json::Value>,
    #[serde(default)]
    failed: u64,
    #[serde(default)]
    downloaded: u64,
}

#[derive(Debug, Deserialize)]
struct QueueFile {
    #[serde(default)]
    path: String,
}

fn extract_deezer_track_id(url: &str) -> Option<&str> {
    let trimmed = url.trim();
    let idx = trimmed.find("deezer.com/")?;
    let after = &trimmed[idx + "deezer.com/".len()..];
    // Handle optional locale prefix like `en/track/12345` or `track/12345`
    let mut parts = after.split('/').filter(|s| !s.is_empty());
    while let Some(part) = parts.next() {
        if part == "track" {
            let id = parts.next()?.split(['?', '#']).next()?;
            if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
                return Some(id);
            }
        }
    }
    None
}

fn score_track(track: &Track, candidate: &DeemixTrack) -> Option<i64> {
    if candidate.id.is_empty() || candidate.readable == Some(false) {
        return None;
    }

    if let (Some(expected_s), Some(actual_s)) = (track.duration, candidate.duration) {
        if (expected_s as i64 - actual_s as i64).abs() > 15 {
            return None;
        }
    }

    let title_sim = string_similarity(
        &candidate.title.to_lowercase(),
        &track.title.to_lowercase(),
        SimilarityAlgorithm::Smart,
    );
    if title_sim < 0.50 {
        return None;
    }

    let cand_artist = candidate
        .artist
        .as_ref()
        .map(|a| a.name.to_lowercase())
        .unwrap_or_default();
    let artist_sim = track
        .artists
        .iter()
        .map(|a| {
            string_similarity(
                &cand_artist,
                &a.name.to_lowercase(),
                SimilarityAlgorithm::Smart,
            )
        })
        .fold(0.0_f64, f64::max);

    if !track.artists.is_empty() && artist_sim < 0.45 && title_sim < 0.80 {
        return None;
    }

    Some((title_sim * 100.0 + artist_sim * 80.0) as i64)
}

fn resolve_downloaded_file(
    remote_path: &str,
    cfg: &config::models::DeemixConfig,
) -> Option<PathBuf> {
    let normalized = remote_path.replace('\\', "/");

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
    }

    let direct = PathBuf::from(&normalized);
    direct.is_file().then_some(direct)
}

fn describe_queue_error(errid: Option<&str>, user: Option<&DeemixUser>, bitrate: u8) -> String {
    match errid.unwrap_or("").trim() {
        "CantStream" => {
            if bitrate == 9 && user.and_then(|u| u.can_stream_lossless) == Some(false) {
                "Deezer account cannot stream FLAC (set downloader.deemix.bitrate = 3 or 1)"
                    .to_string()
            } else if bitrate == 3 && user.and_then(|u| u.can_stream_hq) == Some(false) {
                "Deezer account cannot stream MP3 320 (set downloader.deemix.bitrate = 1)"
                    .to_string()
            } else {
                format!("Deezer account cannot stream at bitrate code {bitrate}")
            }
        }
        "NotLoggedIn" => "deemix is not logged in".to_string(),
        other if !other.is_empty() => format!("deemix rejected download: {other}"),
        _ => "deemix rejected download (unknown error)".to_string(),
    }
}

#[async_trait]
impl Provider for Deemix {
    async fn search(&self, track: &Track) -> SoundomeResult<Reference> {
        if !Self::is_configured() {
            return Err(Error::ProviderUnavailable("deemix".to_string()));
        }

        let base = Self::base_url()?;
        let client = Self::client()?;
        Self::require_session(&client, &base).await?;

        let artist_part = track
            .artists
            .first()
            .map(|a| a.name.as_str())
            .unwrap_or_default();
        let query = format!("{artist_part} {}", track.title).trim().to_string();
        if query.is_empty() {
            return Err(Error::NoMatch("deemix".to_string(), track.display()));
        }

        let resp: SearchResponse = Self::get_json_with_query(
            &client,
            &base,
            "/api/search",
            &[
                ("term", query.as_str()),
                ("type", "track"),
                ("start", "0"),
                ("nb", "15"),
            ],
        )
        .await?;
        if let Some(err) = resp.error.filter(|s| !s.is_empty()) {
            return Err(Error::Http("deemix".to_string(), err));
        }

        let best = resp
            .data
            .iter()
            .filter_map(|cand| score_track(track, cand).map(|score| (cand, score)))
            .max_by_key(|(_, score)| *score)
            .map(|(cand, _)| cand)
            .ok_or_else(|| Error::NoMatch("deemix".to_string(), query))?;

        let track_url = if best.link.trim().is_empty() {
            format!("https://www.deezer.com/track/{}", best.id)
        } else {
            best.link.trim().to_string()
        };

        Ok(Reference {
            id: None,
            ref_type: ReferenceType::Provider,
            platform: Platform::Deemix,
            external_id: Some(best.id.clone()),
            external_url: Some(track_url),
        })
    }

    async fn download(
        &mut self,
        url: &str,
        file_name: &str,
        base_library_dir: PathBuf,
    ) -> SoundomeResult<PathBuf> {
        if !Self::is_configured() {
            return Err(Error::ProviderUnavailable("deemix".to_string()));
        }

        let track_id =
            extract_deezer_track_id(url).ok_or_else(|| Error::InvalidUrl(url.to_string()))?;
        let cfg = &Config::get().downloader.deemix;
        let base = Self::base_url()?;
        let client = Self::client()?;
        let connected = Self::require_session(&client, &base).await?;
        let bitrate = Self::effective_bitrate();

        let add_resp: AddToQueueResponse = Self::post_json(
            &client,
            &base,
            "/api/addToQueue",
            &AddToQueueRequest { url, bitrate },
        )
        .await?;

        if add_resp.result != Some(true) {
            return Err(Error::TrackDownloadFailed(describe_queue_error(
                add_resp.errid.as_deref(),
                connected.current_user.as_ref(),
                bitrate,
            )));
        }

        let fallback_uuid = build_queue_uuid(track_id, bitrate);
        let uuid = add_resp
            .data
            .and_then(|d| d.obj)
            .and_then(|obj| match obj {
                serde_json::Value::Array(arr) => arr
                    .first()
                    .and_then(|v| v.get("uuid"))
                    .and_then(|u| u.as_str())
                    .map(ToOwned::to_owned),
                serde_json::Value::Object(map) => map
                    .get("uuid")
                    .and_then(|u| u.as_str())
                    .map(ToOwned::to_owned),
                _ => None,
            })
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback_uuid);

        let deadline = Instant::now() + Duration::from_secs(cfg.download_timeout_secs.max(10));
        let remote_file_path = loop {
            if Instant::now() >= deadline {
                return Err(Error::TrackDownloadFailed(format!(
                    "deemix transfer timed out for {url}"
                )));
            }
            tokio::time::sleep(Duration::from_secs(2)).await;

            let queue_resp: QueueResponse = Self::get_json(&client, &base, "/api/getQueue").await?;
            let Some(item) = queue_resp.queue.get(&uuid) else {
                continue;
            };

            if item.failed > 0 || !item.errors.is_empty() {
                return Err(Error::TrackDownloadFailed(format!(
                    "deemix failed downloading {url} (errors: {:?})",
                    item.errors
                )));
            }

            let status_lower = item.status.to_lowercase();
            let first_path = item
                .files
                .first()
                .map(|f| f.path.trim())
                .filter(|p| !p.is_empty());

            if let Some(p) = first_path {
                if status_lower.contains("completed") || item.downloaded > 0 {
                    break p.to_string();
                }
            }
        };

        // Best-effort cleanup of the queue item in deemix
        let _ = client
            .post(format!("{base}/api/removeFromQueue?uuid={uuid}"))
            .send()
            .await;

        let source_path = resolve_downloaded_file(&remote_file_path, cfg).ok_or_else(|| {
            Error::Config(format!(
                "deemix finished downloading '{remote_file_path}', but Soundome could not locate it on disk. \
                 Configure downloader.deemix.download_dir or remote_path_prefix/local_path_prefix."
            ))
        })?;

        tokio::fs::create_dir_all(&base_library_dir).await?;
        let ext = Path::new(&remote_file_path)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_else(|| if bitrate == 9 { "flac" } else { "mp3" }.to_string());
        let target_path = base_library_dir.join(format!("{file_name}.{ext}"));
        tokio::fs::copy(&source_path, &target_path).await?;
        Ok(target_path)
    }

    fn is_valid_url(url: &str) -> bool {
        extract_deezer_track_id(url).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_deezer_track_urls() {
        assert!(Deemix::is_valid_url(
            "https://www.deezer.com/track/12345678"
        ));
        assert!(Deemix::is_valid_url(
            "https://www.deezer.com/fr/track/12345678?utm_source=x"
        ));
        assert!(!Deemix::is_valid_url(
            "https://www.deezer.com/album/12345678"
        ));
        assert!(!Deemix::is_valid_url("https://open.spotify.com/track/abc"));
    }

    #[test]
    fn builds_expected_queue_uuid() {
        assert_eq!(build_queue_uuid("999", 9), "track_999_9");
        assert_eq!(build_queue_uuid("999", 99), "track_999_9");
        assert_eq!(build_queue_uuid("999", 3), "track_999_3");
    }
}
