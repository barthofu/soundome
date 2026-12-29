//! Spotify Web API client backed by app `client_credentials` or user OAuth.
//!
//! Public catalogue searches (`search_tracks`, `search_artists`, `artist_icon`,
//! `search_albums`) and public catalogue fallbacks prefer the user's own Spotify
//! app credentials (`providers.spotify.{client_id,client_secret}`) via the
//! `client_credentials` flow whenever configured, so they use a separate rate
//! limit quota from librespot's shared desktop `client_id`. When app
//! credentials are not configured (or for private endpoints such as playlists),
//! requests fall back to the single user session obtained from the librespot
//! login (see [`super::session`]).
//!
//! Written with raw `reqwest` rather than rspotify: rspotify is a blocking
//! (ureq) client, and blocking calls on the async runtime stall Rocket's
//! workers. `super::session::saved_tracks` already talks to the Web API this
//! way; this module extends that to the catalogue endpoints.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use config::Config;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use shared::{
    errors::Error,
    http::HttpClientBuilder,
    models::{
        Album, AlbumType, Artist, Platform, Playlist, PlaylistTrack, Reference, ReferenceType,
        Track,
    },
    types::SoundomeResult,
};

use super::session;

/// Market used for track relinking/availability, matching the previous rspotify
/// behaviour (Country::France).
const MARKET: &str = "FR";

// ================================================================================================
// Raw response shapes (only the fields Soundome consumes)
// ================================================================================================

#[derive(Deserialize)]
struct SpImage {
    url: String,
}

#[derive(Deserialize)]
struct SpArtist {
    #[serde(default)]
    name: String,
    id: Option<String>,
    #[serde(default)]
    external_urls: HashMap<String, String>,
    /// Present only on the full artist object (search / GET /artists/{id}).
    #[serde(default)]
    images: Vec<SpImage>,
}

#[derive(Deserialize)]
struct SpAlbum {
    #[serde(default)]
    name: String,
    #[serde(default)]
    artists: Vec<SpArtist>,
    album_type: Option<String>,
    #[serde(default)]
    images: Vec<SpImage>,
    release_date: Option<String>,
    id: Option<String>,
    #[serde(default)]
    external_urls: HashMap<String, String>,
}

#[derive(Deserialize)]
struct SpTrack {
    #[serde(default)]
    name: String,
    #[serde(default)]
    artists: Vec<SpArtist>,
    /// Absent on tracks returned from an album's track listing.
    album: Option<SpAlbum>,
    #[serde(default)]
    duration_ms: i64,
    #[serde(default)]
    track_number: i64,
    #[serde(default)]
    disc_number: i64,
    id: Option<String>,
    #[serde(default)]
    external_urls: HashMap<String, String>,
    #[serde(default)]
    external_ids: HashMap<String, String>,
}

#[derive(Deserialize)]
struct SpPage<T> {
    #[serde(default = "Vec::new")]
    items: Vec<T>,
    #[serde(default)]
    next: Option<String>,
    #[serde(default)]
    total: u32,
    #[serde(default)]
    offset: u32,
}

#[derive(Deserialize)]
struct SpPlaylistItem {
    added_at: Option<String>,
    track: Option<SpTrack>,
}

#[derive(Deserialize)]
struct SpTracksSearch {
    tracks: SpPage<SpTrack>,
}

#[derive(Deserialize)]
struct SpArtistsSearch {
    artists: SpPage<SpArtist>,
}

#[derive(Deserialize)]
struct SpAlbumsSearch {
    albums: SpPage<SpAlbum>,
}

#[derive(Deserialize)]
struct SpPlaylistMeta {
    #[serde(default)]
    name: String,
    #[serde(default)]
    images: Vec<SpImage>,
}

// ================================================================================================
// Mapping to shared models
//
// Nested artists and albums always carry `Metadata` references; only the
// top-level track reference varies (a fetched source track is `Source`, a
// tagger match candidate is `Metadata`), so `map_track` takes the ref type.
// ================================================================================================

fn spotify_ref(
    ref_type: ReferenceType,
    id: Option<String>,
    urls: &HashMap<String, String>,
) -> Reference {
    Reference {
        id: None,
        ref_type,
        platform: Platform::Spotify,
        external_id: id,
        external_url: urls.get("spotify").cloned(),
    }
}

fn parse_album_type(album_type: Option<&str>) -> AlbumType {
    match album_type {
        Some("album") => AlbumType::Album,
        Some("single") => AlbumType::Single,
        Some("compilation") => AlbumType::Compilation,
        _ => AlbumType::Unknown,
    }
}

fn map_artist(artist: &SpArtist) -> Artist {
    Artist {
        id: None,
        name: artist.name.clone(),
        icon: artist.images.first().map(|image| image.url.clone()),
        references: vec![spotify_ref(
            ReferenceType::Metadata,
            artist.id.clone(),
            &artist.external_urls,
        )],
    }
}

fn map_album(album: &SpAlbum) -> Album {
    Album {
        id: None,
        title: album.name.clone(),
        artists: album.artists.iter().map(map_artist).collect(),
        album_type: parse_album_type(album.album_type.as_deref()),
        cover: album.images.first().map(|image| image.url.clone()),
        date: album.release_date.clone(),
        references: vec![spotify_ref(
            ReferenceType::Metadata,
            album.id.clone(),
            &album.external_urls,
        )],
    }
}

/// `album_context` supplies the parent album for tracks returned from an album's
/// track listing (those omit their own `album` field).
fn map_track(track: &SpTrack, album_context: Option<&SpAlbum>, track_ref: ReferenceType) -> Track {
    let album = track.album.as_ref().or(album_context);
    let mut references = vec![spotify_ref(
        track_ref,
        track.id.clone(),
        &track.external_urls,
    )];

    if let Some(isrc) = track.external_ids.get("isrc") {
        let normalized = isrc.trim().replace('-', "").to_uppercase();
        if normalized.len() == 12 {
            references.push(Reference {
                id: None,
                ref_type: ReferenceType::Metadata,
                platform: Platform::Unknown,
                external_id: Some(normalized.clone()),
                external_url: Some(format!("{}{}", shared::models::ISRC_PREFIX, normalized)),
            });
        }
    }

    Track {
        id: None,
        needs_validation: false,
        validation_reason: None,
        soundome_id: None,
        title: track.name.clone(),
        artists: track.artists.iter().map(map_artist).collect(),
        album: album.map(map_album),
        genre: None,
        duration: Some((track.duration_ms / 1000) as i32),
        file_path: None,
        track_number: Some(track.track_number as i32),
        disc_number: Some(track.disc_number as i32),
        label: None,
        date: album.and_then(|a| a.release_date.clone()),
        cover: album.and_then(|a| a.images.first().map(|image| image.url.clone())),
        references,
    }
}

fn parse_added_at(value: Option<&str>) -> Option<DateTime<Utc>> {
    value
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc))
}

fn map_playlist_item(
    item: &SpPlaylistItem,
    position: u32,
    track_ref: ReferenceType,
) -> Option<PlaylistTrack> {
    let track = item.track.as_ref()?;
    Some(PlaylistTrack {
        // Spotify never exposes a lossless original.
        original_available: Some(false),
        id: None,
        track: map_track(track, None, track_ref),
        added_at: parse_added_at(item.added_at.as_deref()),
        position: Some(position),
    })
}

// ================================================================================================
// App client_credentials token (optional, separate quota from librespot)
// ================================================================================================

const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
const APP_TOKEN_EXPIRY_MARGIN: Duration = Duration::from_secs(60);

struct CachedAppToken {
    client_id: String,
    client_secret: String,
    access_token: String,
    expires_at: tokio::time::Instant,
}

#[derive(Deserialize)]
struct ClientCredentialsTokenResponse {
    access_token: String,
    #[serde(default = "default_token_expires_in")]
    expires_in: u64,
}

fn default_token_expires_in() -> u64 {
    3600
}

static APP_TOKEN_CACHE: OnceLock<tokio::sync::Mutex<Option<CachedAppToken>>> = OnceLock::new();

fn app_token_cache() -> &'static tokio::sync::Mutex<Option<CachedAppToken>> {
    APP_TOKEN_CACHE.get_or_init(|| tokio::sync::Mutex::new(None))
}

fn configured_app_credentials() -> Option<(String, String)> {
    let spotify = Config::get().providers.spotify.clone()?;
    let client_id = spotify.client_id.trim();
    let client_secret = spotify.client_secret.trim();
    if client_id.is_empty() || client_secret.is_empty() {
        return None;
    }
    Some((client_id.to_string(), client_secret.to_string()))
}

/// True when `providers.spotify.{client_id,client_secret}` are configured and non-empty.
pub fn has_app_credentials() -> bool {
    configured_app_credentials().is_some()
}

/// Obtain a cached or freshly minted Spotify Web API token using the app's
/// `client_credentials` grant. Never logs secrets.
async fn app_access_token() -> SoundomeResult<String> {
    let (client_id, client_secret) = configured_app_credentials()
        .ok_or_else(|| Error::Custom("Spotify app credentials are not configured".to_string()))?;

    let mut cache = app_token_cache().lock().await;
    if let Some(cached) = cache.as_ref() {
        if cached.client_id == client_id
            && cached.client_secret == client_secret
            && cached.expires_at > tokio::time::Instant::now()
        {
            return Ok(cached.access_token.clone());
        }
    }

    let client = HttpClientBuilder::get_reqwest_client()?;
    let response = client
        .post(TOKEN_URL)
        .basic_auth(&client_id, Some(&client_secret))
        .form(&[("grant_type", "client_credentials")])
        .send()
        .await
        .map_err(|e| Error::Network(format!("Spotify client_credentials request failed: {e}")))?;

    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        let preview: String = body.chars().take(200).collect();
        return Err(Error::Custom(format!(
            "Spotify client_credentials token request returned {status}: {preview}"
        )));
    }

    let token: ClientCredentialsTokenResponse = response.json().await.map_err(|e| {
        Error::Custom(format!(
            "Unreadable Spotify client_credentials token response: {e}"
        ))
    })?;

    let ttl = Duration::from_secs(token.expires_in)
        .saturating_sub(APP_TOKEN_EXPIRY_MARGIN)
        .max(Duration::from_secs(1));

    *cache = Some(CachedAppToken {
        client_id,
        client_secret,
        access_token: token.access_token.clone(),
        expires_at: tokio::time::Instant::now() + ttl,
    });

    Ok(token.access_token)
}

// ================================================================================================
// HTTP & Rate Limiting
// ================================================================================================

/// Minimum spacing between Web API requests to avoid burst 429s.
const MIN_REQUEST_INTERVAL: Duration = Duration::from_millis(350);
/// Maximum number of retries after an initial 429 rate-limit response.
const MAX_RATE_LIMIT_RETRIES: usize = 4;
/// Fallback delay when Spotify omits `Retry-After` on a transient 429.
const DEFAULT_RETRY_AFTER_SECS: u64 = 2;
/// Maximum single `Retry-After` delay we will wait inline during a request;
/// longer delays (such as Spotify's 30-60s rolling rate-limit windows) open
/// the fail-fast circuit-breaker immediately instead of stalling workers.
const MAX_INLINE_RETRY_AFTER_SECS: u64 = 10;
/// Maximum cumulative time a single `api_get` call will spend waiting out 429s.
const MAX_TOTAL_RETRY_WAIT_SECS: u64 = 20;
/// Fallback cooldown when Spotify omits `Retry-After` on `QUOTA_EXCEEDED`.
const DEFAULT_QUOTA_COOLDOWN_SECS: u64 = 60;
/// Upper bound on circuit-breaker cooldowns (1 hour).
const MAX_COOLDOWN_SECS: u64 = 3600;

#[derive(Default)]
struct RateLimitState {
    last_request: Option<tokio::time::Instant>,
    blocked_until: Option<tokio::time::Instant>,
    blocked_reason: Option<String>,
}

/// Separate rate-limit state for user OAuth (librespot) vs app
/// `client_credentials` so a 429 on one quota never blocks the other.
static USER_RATE_LIMIT_STATE: OnceLock<tokio::sync::Mutex<RateLimitState>> = OnceLock::new();
static APP_RATE_LIMIT_STATE: OnceLock<tokio::sync::Mutex<RateLimitState>> = OnceLock::new();

fn rate_limit_state(use_app_creds: bool) -> &'static tokio::sync::Mutex<RateLimitState> {
    if use_app_creds {
        APP_RATE_LIMIT_STATE.get_or_init(|| tokio::sync::Mutex::new(RateLimitState::default()))
    } else {
        USER_RATE_LIMIT_STATE.get_or_init(|| tokio::sync::Mutex::new(RateLimitState::default()))
    }
}

#[derive(Deserialize)]
struct SpErrorEnvelope {
    error: Option<SpErrorBody>,
}

#[derive(Deserialize)]
struct SpErrorBody {
    reason: Option<String>,
}

fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
}

fn parse_rate_limit_reason(body: &str) -> Option<String> {
    serde_json::from_str::<SpErrorEnvelope>(body)
        .ok()
        .and_then(|env| env.error)
        .and_then(|err| err.reason)
}

async fn acquire_request_slot(path: &str, use_app_creds: bool) -> SoundomeResult<()> {
    let sleep_until = {
        let mut state = rate_limit_state(use_app_creds).lock().await;
        let now = tokio::time::Instant::now();

        if let Some(until) = state.blocked_until {
            if until > now {
                let remaining = until.saturating_duration_since(now).as_secs().max(1);
                let reason = state.blocked_reason.as_deref().unwrap_or("rate limited");
                let scope = if use_app_creds { "app" } else { "user" };
                return Err(Error::Network(format!(
                    "Spotify /v1/{path} ({scope}) skipped: Web API circuit-breaker open for {remaining}s ({reason})"
                )));
            }
            state.blocked_until = None;
            state.blocked_reason = None;
        }

        let next_slot = match state.last_request {
            Some(prev) => {
                let earliest = prev + MIN_REQUEST_INTERVAL;
                if earliest > now {
                    earliest
                } else {
                    now
                }
            }
            None => now,
        };
        state.last_request = Some(next_slot);
        (next_slot > now).then_some(next_slot)
    };

    if let Some(deadline) = sleep_until {
        tokio::time::sleep_until(deadline).await;
    }

    Ok(())
}

async fn open_circuit_breaker(wait_secs: u64, reason: &str, use_app_creds: bool) -> u64 {
    let clamped = wait_secs.clamp(1, MAX_COOLDOWN_SECS);
    let until = tokio::time::Instant::now() + Duration::from_secs(clamped);
    let mut state = rate_limit_state(use_app_creds).lock().await;
    let should_update = state.blocked_until.is_none_or(|prev| until > prev);
    if should_update {
        state.blocked_until = Some(until);
        state.blocked_reason = Some(reason.to_string());
    }
    clamped
}

async fn push_throttle_until(wait_secs: u64, use_app_creds: bool) {
    let resume_at = tokio::time::Instant::now() + Duration::from_secs(wait_secs);
    let mut state = rate_limit_state(use_app_creds).lock().await;
    let should_update = state.last_request.is_none_or(|prev| resume_at > prev);
    if should_update {
        state.last_request = Some(resume_at);
    }
}

async fn api_get_with_auth<T: DeserializeOwned>(
    path: &str,
    query: &[(&str, &str)],
    use_app_creds: bool,
) -> SoundomeResult<T> {
    let client = HttpClientBuilder::get_reqwest_client()?;
    let mut total_waited_secs = 0u64;
    let scope = if use_app_creds { "app" } else { "user" };

    for attempt in 0..=MAX_RATE_LIMIT_RETRIES {
        acquire_request_slot(path, use_app_creds).await?;
        let token = if use_app_creds {
            app_access_token().await?
        } else {
            session::access_token().await?
        };

        let response = client
            .get(format!("https://api.spotify.com/v1/{path}"))
            .bearer_auth(token)
            .query(query)
            .send()
            .await
            .map_err(|e| Error::Network(format!("Spotify request /v1/{path} failed: {e}")))?;

        let status = response.status();
        if status.as_u16() == 429 {
            let retry_after = parse_retry_after(response.headers());
            let body = response.text().await.unwrap_or_default();
            let reason = parse_rate_limit_reason(&body);
            let body_preview: String = body.chars().take(200).collect();

            if reason.as_deref() == Some("QUOTA_EXCEEDED") {
                let cooldown = open_circuit_breaker(
                    retry_after.unwrap_or(DEFAULT_QUOTA_COOLDOWN_SECS),
                    "QUOTA_EXCEEDED",
                    use_app_creds,
                )
                .await;
                tracing::warn!(
                    "Spotify /v1/{path} ({scope}) quota exceeded (429 QUOTA_EXCEEDED); pausing Web API calls for {cooldown}s (body: {body_preview})"
                );
                return Err(Error::Network(format!(
                    "Spotify /v1/{path} ({scope}) quota exceeded (429), paused for {cooldown}s"
                )));
            }

            let wait_secs = retry_after.unwrap_or(DEFAULT_RETRY_AFTER_SECS).max(1);
            if wait_secs > MAX_INLINE_RETRY_AFTER_SECS {
                let cooldown = open_circuit_breaker(wait_secs, "rate limit", use_app_creds).await;
                tracing::warn!(
                    "Spotify /v1/{path} ({scope}) rate limited (429, retry-after={wait_secs}s > {MAX_INLINE_RETRY_AFTER_SECS}s); opening circuit-breaker for {cooldown}s (body: {body_preview})"
                );
                return Err(Error::Network(format!(
                    "Spotify /v1/{path} ({scope}) rate limited (429), paused for {cooldown}s"
                )));
            }

            total_waited_secs += wait_secs;
            if attempt >= MAX_RATE_LIMIT_RETRIES || total_waited_secs > MAX_TOTAL_RETRY_WAIT_SECS {
                let cooldown =
                    open_circuit_breaker(wait_secs.max(30), "rate limit", use_app_creds).await;
                tracing::warn!(
                    "Spotify /v1/{path} ({scope}) rate limited (429) after {attempt} retries ({total_waited_secs}s waited); pausing for {cooldown}s (body: {body_preview})"
                );
                return Err(Error::Network(format!(
                    "Spotify /v1/{path} ({scope}) returned 429 Too Many Requests after retries"
                )));
            }

            tracing::warn!(
                "Spotify /v1/{path} ({scope}) rate limited (429), waiting {wait_secs}s (retry {}/{MAX_RATE_LIMIT_RETRIES}, body: {body_preview})",
                attempt + 1
            );
            push_throttle_until(wait_secs, use_app_creds).await;
            tokio::time::sleep(Duration::from_secs(wait_secs)).await;
            continue;
        }

        if !status.is_success() {
            return Err(Error::NotFound(format!(
                "Spotify /v1/{path} returned {status}"
            )));
        }

        return response.json::<T>().await.map_err(|e| {
            Error::Custom(format!("Unreadable Spotify response for /v1/{path}: {e}"))
        });
    }

    Err(Error::Network(format!(
        "Spotify /v1/{path} ({scope}) returned 429 Too Many Requests"
    )))
}

async fn api_get<T: DeserializeOwned>(path: &str, query: &[(&str, &str)]) -> SoundomeResult<T> {
    api_get_with_auth(path, query, false).await
}

/// For public catalogue endpoints (especially `/v1/search`): prefer the user's
/// own app `client_credentials` token when configured so requests use a quota
/// separate from librespot's shared desktop `client_id`.
async fn api_get_public<T: DeserializeOwned>(
    path: &str,
    query: &[(&str, &str)],
) -> SoundomeResult<T> {
    api_get_with_auth(path, query, has_app_credentials()).await
}

// ================================================================================================
// Native catalogue provider (librespot spclient)
// ================================================================================================

/// Native Spotify catalogue backend registered by `downloader` at startup.
///
/// The public Web API (`api.spotify.com/v1/*`) aggressively rate-limits tokens
/// minted through librespot's shared desktop `client_id`. When a native
/// `librespot-metadata` (`spclient`) provider is registered, catalogue reads
/// (playlists, tracks, albums, artists) go through `spclient` directly instead
/// of hitting `api.spotify.com/v1/*`.
#[async_trait]
pub trait SpotifyCatalogueProvider: Send + Sync {
    async fn get_track(&self, id: &str, track_ref: ReferenceType) -> SoundomeResult<Track>;
    async fn get_playlist(&self, id: &str, source_url: &str) -> SoundomeResult<Playlist>;
    async fn get_playlist_tracks(
        &self,
        id: &str,
        track_ref: ReferenceType,
    ) -> SoundomeResult<Vec<PlaylistTrack>>;
    async fn get_artist(&self, id: &str) -> SoundomeResult<Artist>;
    async fn get_artist_tracks(
        &self,
        id: &str,
        track_ref: ReferenceType,
    ) -> SoundomeResult<Vec<Track>>;
    async fn get_album(&self, id: &str) -> SoundomeResult<Album>;
    async fn get_album_tracks(
        &self,
        id: &str,
        track_ref: ReferenceType,
    ) -> SoundomeResult<Vec<Track>>;
}

static CATALOGUE_PROVIDER: OnceLock<Arc<dyn SpotifyCatalogueProvider>> = OnceLock::new();

/// Register the native `spclient`-backed Spotify catalogue provider. Idempotent.
pub fn set_catalogue_provider(provider: Arc<dyn SpotifyCatalogueProvider>) {
    let _ = CATALOGUE_PROVIDER.set(provider);
}

// ================================================================================================
// Public API
// ================================================================================================

pub async fn get_track(id: &str, track_ref: ReferenceType) -> SoundomeResult<Track> {
    if let Some(provider) = CATALOGUE_PROVIDER.get() {
        return provider.get_track(id, track_ref).await;
    }
    let track: SpTrack = api_get_public(&format!("tracks/{id}"), &[("market", MARKET)]).await?;
    Ok(map_track(&track, None, track_ref))
}

pub async fn search_tracks(
    query: &str,
    limit: u32,
    track_ref: ReferenceType,
) -> SoundomeResult<Vec<Track>> {
    let limit = limit.to_string();
    let res: SpTracksSearch = api_get_public(
        "search",
        &[
            ("q", query),
            ("type", "track"),
            ("limit", &limit),
            ("offset", "0"),
        ],
    )
    .await?;
    Ok(res
        .tracks
        .items
        .iter()
        .map(|track| map_track(track, None, track_ref.clone()))
        .collect())
}

pub async fn get_playlist(id: &str, source_url: &str) -> SoundomeResult<Playlist> {
    if let Some(provider) = CATALOGUE_PROVIDER.get() {
        return provider.get_playlist(id, source_url).await;
    }
    // `fields` keeps the payload tiny and dodges rspotify's historical panic on
    // playlists that omit `tracks`.
    let meta: SpPlaylistMeta =
        api_get(&format!("playlists/{id}"), &[("fields", "id,name,images")]).await?;
    Ok(Playlist {
        id: None,
        name: meta.name,
        source: Platform::Spotify,
        owner: None,
        source_url: Some(source_url.to_string()),
        cover: meta.images.first().map(|image| image.url.clone()),
    })
}

pub async fn get_playlist_tracks(
    id: &str,
    track_ref: ReferenceType,
) -> SoundomeResult<Vec<PlaylistTrack>> {
    if let Some(provider) = CATALOGUE_PROVIDER.get() {
        return provider.get_playlist_tracks(id, track_ref).await;
    }
    let mut all = Vec::new();
    let mut offset: u32 = 0;
    let limit: u32 = 50;

    loop {
        let (limit_s, offset_s) = (limit.to_string(), offset.to_string());
        let page: SpPage<SpPlaylistItem> = api_get(
            &format!("playlists/{id}/tracks"),
            &[
                ("market", MARKET),
                ("limit", &limit_s),
                ("offset", &offset_s),
            ],
        )
        .await?;

        for (i, item) in page.items.iter().enumerate() {
            if let Some(track) = map_playlist_item(item, offset + i as u32, track_ref.clone()) {
                all.push(track);
            }
        }

        if page.next.is_none() || page.items.is_empty() {
            break;
        }
        offset += limit;
    }

    Ok(all)
}

pub async fn get_artist(id: &str) -> SoundomeResult<Artist> {
    if let Some(provider) = CATALOGUE_PROVIDER.get() {
        return provider.get_artist(id).await;
    }
    let artist: SpArtist = api_get_public(&format!("artists/{id}"), &[]).await?;
    Ok(map_artist(&artist))
}

pub async fn get_artist_tracks(id: &str, track_ref: ReferenceType) -> SoundomeResult<Vec<Track>> {
    if let Some(provider) = CATALOGUE_PROVIDER.get() {
        return provider.get_artist_tracks(id, track_ref).await;
    }
    let mut all = Vec::new();
    let mut offset: u32 = 0;
    let limit: u32 = 50;

    loop {
        let (limit_s, offset_s) = (limit.to_string(), offset.to_string());
        let albums: SpPage<SpAlbum> = api_get_public(
            &format!("artists/{id}/albums"),
            &[
                ("include_groups", "album,single"),
                ("market", MARKET),
                ("limit", &limit_s),
                ("offset", &offset_s),
            ],
        )
        .await?;

        for album in &albums.items {
            let Some(album_id) = album.id.as_deref() else {
                continue;
            };
            // First page of tracks per album, matching the previous behaviour.
            let tracks: SpPage<SpTrack> = api_get_public(
                &format!("albums/{album_id}/tracks"),
                &[("market", MARKET), ("limit", "50"), ("offset", "0")],
            )
            .await?;
            for track in &tracks.items {
                all.push(map_track(track, Some(album), track_ref.clone()));
            }
        }

        if albums.items.is_empty() || albums.offset + albums.items.len() as u32 >= albums.total {
            break;
        }
        offset += limit;
    }

    Ok(all)
}

pub async fn search_artists(query: &str, limit: u32) -> SoundomeResult<Vec<Artist>> {
    let limit = limit.to_string();
    let res: SpArtistsSearch = api_get_public(
        "search",
        &[
            ("q", query),
            ("type", "artist"),
            ("limit", &limit),
            ("offset", "0"),
        ],
    )
    .await?;
    Ok(res.artists.items.iter().map(map_artist).collect())
}

/// Best-effort artist image lookup by name, for tagger icon enrichment.
pub async fn artist_icon(name: &str) -> Option<String> {
    let res: SpArtistsSearch = api_get_public(
        "search",
        &[
            ("q", name),
            ("type", "artist"),
            ("limit", "1"),
            ("offset", "0"),
        ],
    )
    .await
    .ok()?;
    res.artists
        .items
        .into_iter()
        .next()
        .and_then(|artist| artist.images.into_iter().next().map(|image| image.url))
}

pub async fn get_album(id: &str) -> SoundomeResult<Album> {
    if let Some(provider) = CATALOGUE_PROVIDER.get() {
        return provider.get_album(id).await;
    }
    let album: SpAlbum = api_get_public(&format!("albums/{id}"), &[]).await?;
    Ok(map_album(&album))
}

pub async fn search_albums(query: &str, limit: u32) -> SoundomeResult<Vec<Album>> {
    let limit = limit.to_string();
    let res: SpAlbumsSearch = api_get_public(
        "search",
        &[
            ("q", query),
            ("type", "album"),
            ("limit", &limit),
            ("offset", "0"),
        ],
    )
    .await?;
    Ok(res.albums.items.iter().map(map_album).collect())
}

pub async fn get_album_tracks(id: &str, track_ref: ReferenceType) -> SoundomeResult<Vec<Track>> {
    if let Some(provider) = CATALOGUE_PROVIDER.get() {
        return provider.get_album_tracks(id, track_ref).await;
    }
    // Album context (tracks from the listing omit their own album field).
    let album: SpAlbum = api_get_public(&format!("albums/{id}"), &[]).await?;

    let mut all = Vec::new();
    let mut offset: u32 = 0;
    let limit: u32 = 50;

    loop {
        let (limit_s, offset_s) = (limit.to_string(), offset.to_string());
        let page: SpPage<SpTrack> = api_get_public(
            &format!("albums/{id}/tracks"),
            &[
                ("market", MARKET),
                ("limit", &limit_s),
                ("offset", &offset_s),
            ],
        )
        .await?;

        for track in &page.items {
            all.push(map_track(track, Some(&album), track_ref.clone()));
        }

        if page.items.is_empty() || page.offset + page.items.len() as u32 >= page.total {
            break;
        }
        offset += limit;
    }

    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderMap, HeaderValue};

    #[test]
    fn parse_retry_after_reads_valid_integer() {
        let mut headers = HeaderMap::new();
        headers.insert("retry-after", HeaderValue::from_static(" 12 "));
        assert_eq!(parse_retry_after(&headers), Some(12));
    }

    #[test]
    fn parse_retry_after_ignores_missing_or_invalid() {
        let mut headers = HeaderMap::new();
        assert_eq!(parse_retry_after(&headers), None);
        headers.insert("retry-after", HeaderValue::from_static("soon"));
        assert_eq!(parse_retry_after(&headers), None);
    }

    #[test]
    fn parse_rate_limit_reason_detects_quota_exceeded() {
        let body =
            r#"{"error":{"status":429,"message":"Too many requests","reason":"QUOTA_EXCEEDED"}}"#;
        assert_eq!(
            parse_rate_limit_reason(body).as_deref(),
            Some("QUOTA_EXCEEDED")
        );
    }

    #[test]
    fn parse_rate_limit_reason_handles_absent_reason_and_bad_json() {
        let body = r#"{"error":{"status":429,"message":"Too many requests"}}"#;
        assert_eq!(parse_rate_limit_reason(body), None);
        assert_eq!(parse_rate_limit_reason("not json"), None);
    }
}
