//! Soundex metadata provider for Soundome.
//!
//! Queries a Soundex server (`/v1/search`, `/v1/tracks/{id}`, `/v1/lookup/ids`,
//! `/v1/lookup/fingerprint`) and optionally submits community track/link
//! discoveries (`POST /v1/submissions`) when `tagger.soundex_token` is set.

use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use config::Config;
use serde::{Deserialize, Serialize};
use shared::http::HttpClientBuilder;
use shared::models::{
    Album, AlbumType, Artist, Platform, Reference, ReferenceType, Track, ISRC_PREFIX,
};
use shared::utils::enums::Match;
use shared::utils::string::{string_similarity, SimilarityAlgorithm};

use crate::TagProvider;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CANDIDATE_FETCHES: usize = 3;

static ANON_TOKEN_CACHE: OnceLock<RwLock<Option<String>>> = OnceLock::new();
static ANON_REGISTER_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

pub fn set_cached_anon_token(token: String) {
    let trimmed = token.trim().to_string();
    if trimmed.is_empty() {
        return;
    }
    let lock = ANON_TOKEN_CACHE.get_or_init(|| RwLock::new(None));
    if let Ok(mut guard) = lock.write() {
        *guard = Some(trimmed);
    }
}

pub struct Soundex {
    base_url: String,
    token: Option<String>,
    contribute: bool,
}

#[derive(Debug, Deserialize)]
struct RegisterAnonymousResponse {
    token: String,
    claim_code: String,
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    hits: Vec<SearchHit>,
}

#[derive(Debug, Deserialize)]
struct SearchHit {
    id: String,
}

#[derive(Debug, Deserialize)]
struct LookupIdsResponse {
    #[serde(default)]
    matches: Vec<LookupMatch>,
}

#[derive(Debug, Deserialize)]
struct LookupMatch {
    entity_type: String,
    id: String,
}

#[derive(Debug, Deserialize)]
struct SoundexTrackDetails {
    id: String,
    title: String,
    duration_ms: Option<i32>,
    isrc: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    artists: Vec<SoundexArtistSummary>,
    #[serde(default)]
    releases: Vec<SoundexReleaseSummary>,
    #[serde(default)]
    external_refs: Vec<SoundexExternalRef>,
}

#[derive(Debug, Deserialize)]
struct SoundexArtistSummary {
    id: String,
    name: String,
}

#[derive(Debug, Deserialize)]
struct SoundexReleaseSummary {
    id: String,
    title: String,
    release_type: Option<String>,
    release_date: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SoundexExternalRef {
    platform: String,
    external_id: String,
    url: Option<String>,
    ref_kind: String,
    health_status: String,
}

#[derive(Debug, Serialize)]
struct LookupIdsRequest<'a> {
    keys: Vec<&'a str>,
}

#[derive(Debug, Serialize)]
struct TrackCreateSubmission<'a> {
    kind: &'static str,
    title: &'a str,
    artist_name: &'a str,
    duration_ms: Option<i32>,
    isrc: Option<String>,
    url: &'a str,
    tags: Vec<String>,
}

impl Soundex {
    const EXACT_MATCH_THRESHOLD: f64 = 0.8;
    const PARTIAL_MATCH_THRESHOLD: f64 = 0.5;

    pub fn new() -> Option<Self> {
        let cfg = &Config::get().tagger;
        let base_url = cfg
            .soundex_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?
            .trim_end_matches('/')
            .to_string();
        let token = cfg
            .soundex_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        Some(Self {
            base_url,
            token,
            contribute: cfg.soundex_contribute,
        })
    }

    /// Returns `(token, newly_registered)` so callers with DB access can persist
    /// newly registered anonymous tokens in SQLite `app_setting`.
    async fn ensure_token(&self, client: &reqwest::Client) -> Option<(String, bool)> {
        if let Some(token) = &self.token {
            return Some((token.clone(), false));
        }
        if !self.contribute {
            return None;
        }

        if let Some(cached) = ANON_TOKEN_CACHE
            .get_or_init(|| RwLock::new(None))
            .read()
            .ok()
            .and_then(|g| g.clone())
        {
            return Some((cached, false));
        }

        let _reg_guard = ANON_REGISTER_LOCK
            .get_or_init(|| tokio::sync::Mutex::new(()))
            .lock()
            .await;

        if let Some(cached) = ANON_TOKEN_CACHE
            .get_or_init(|| RwLock::new(None))
            .read()
            .ok()
            .and_then(|g| g.clone())
        {
            return Some((cached, false));
        }

        let url = format!("{}/v1/clients/register-anonymous", self.base_url);
        let resp = client.post(&url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body: RegisterAnonymousResponse = resp.json().await.ok()?;
        tracing::info!(
            claim_code = %body.claim_code,
            "Registered anonymous Soundex client token (claimable on Soundex Web UI)"
        );
        set_cached_anon_token(body.token.clone());
        Some((body.token, true))
    }

    fn client(&self) -> Option<reqwest::Client> {
        let builder = match HttpClientBuilder::get_reqwest_client_builder() {
            Ok(b) => b,
            Err(err) => {
                tracing::warn!("Soundex: failed to create HTTP client builder: {err}");
                return None;
            }
        };
        match builder.timeout(REQUEST_TIMEOUT).build() {
            Ok(c) => Some(c),
            Err(err) => {
                tracing::warn!("Soundex: failed to build HTTP client: {err}");
                None
            }
        }
    }

    async fn fetch_track(&self, client: &reqwest::Client, id: &str) -> Option<Track> {
        let url = format!("{}/v1/tracks/{id}", self.base_url);
        let resp = client.get(&url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let details: SoundexTrackDetails = resp.json().await.ok()?;
        Some(convert_details_to_track(details))
    }

    pub async fn get_best_match_by_isrc(&self, isrc: &str, track: &Track) -> Match<Track> {
        let Some(client) = self.client() else {
            return Match::None;
        };
        let key = format!("isrc:{}", isrc.trim().to_uppercase());
        let url = format!("{}/v1/lookup/ids", self.base_url);
        let Ok(resp) = client
            .post(&url)
            .json(&LookupIdsRequest { keys: vec![&key] })
            .send()
            .await
        else {
            return Match::None;
        };
        let Ok(body) = resp.json::<LookupIdsResponse>().await else {
            return Match::None;
        };
        let Some(hit) = body.matches.into_iter().find(|m| m.entity_type == "track") else {
            return Match::None;
        };
        let Some(candidate) = self.fetch_track(&client, &hit.id).await else {
            return Match::None;
        };
        let score = track.compare(&candidate);
        if !shared::models::version_qualifiers_conflict(&track.title, &candidate.title)
            && score >= 0.55
        {
            Match::Exact(candidate)
        } else if score > Self::PARTIAL_MATCH_THRESHOLD {
            Match::Partial(candidate)
        } else {
            Match::None
        }
    }

    /// Community submission of a newly discovered track (e.g. SoundCloud).
    /// Uses `soundex_token` if configured, or auto-registers an anonymous client token.
    /// Returns `Some(new_token)` if a fresh anonymous token was registered (to persist in `app_setting`).
    pub async fn submit_track(&self, track: &Track) -> Option<String> {
        let client = self.client()?;
        let (token, newly_registered) = self.ensure_token(&client).await?;
        let artist = track.artists.first()?;
        let source_url = track
            .references
            .iter()
            .find(|r| r.ref_type == ReferenceType::Source)
            .and_then(|r| r.external_url.as_deref())?;
        let isrc = track
            .references
            .iter()
            .find_map(|r| {
                r.external_url
                    .as_deref()
                    .and_then(|u| u.strip_prefix(ISRC_PREFIX))
                    .map(ToString::to_string)
            });

        let payload = TrackCreateSubmission {
            kind: "track_create",
            title: &track.title,
            artist_name: &artist.name,
            duration_ms: track.duration.map(|s| s * 1000),
            isrc,
            url: source_url,
            tags: track.genre.clone().into_iter().collect(),
        };

        let url = format!("{}/v1/submissions", self.base_url);
        if let Err(err) = client
            .post(&url)
            .bearer_auth(&token)
            .json(&payload)
            .send()
            .await
        {
            tracing::debug!("Soundex opt-in submission failed (non-fatal): {err}");
        }
        newly_registered.then_some(token)
    }
}

fn convert_details_to_track(d: SoundexTrackDetails) -> Track {
    let artists = d
        .artists
        .into_iter()
        .map(|a| Artist {
            id: None,
            name: a.name,
            icon: None,
            references: vec![Reference {
                id: None,
                ref_type: ReferenceType::Metadata,
                platform: Platform::MusicBrainz,
                external_id: Some(a.id),
                external_url: None,
            }],
        })
        .collect();

    let album = d.releases.into_iter().next().map(|r| Album {
        id: None,
        title: r.title,
        artists: Vec::new(),
        date: r.release_date,
        album_type: match r.release_type.as_deref() {
            Some("Album") => AlbumType::Album,
            Some("EP") => AlbumType::EP,
            Some("Single") => AlbumType::Single,
            _ => AlbumType::Unknown,
        },
        cover: None,
        references: vec![Reference {
            id: None,
            ref_type: ReferenceType::Metadata,
            platform: Platform::MusicBrainz,
            external_id: Some(r.id),
            external_url: None,
        }],
    });

    let mut references = Vec::new();
    if let Some(isrc) = &d.isrc {
        let norm = isrc.trim().to_uppercase();
        if norm.len() == 12 {
            references.push(Reference {
                id: None,
                ref_type: ReferenceType::Metadata,
                platform: Platform::Unknown,
                external_id: Some(norm.clone()),
                external_url: Some(format!("{ISRC_PREFIX}{norm}")),
            });
        }
    }

    for ext in d.external_refs {
        if ext.health_status == "dead" {
            continue;
        }
        let platform = Platform::from_str(&ext.platform);
        let ref_type = if ext.ref_kind == "audio_stream" {
            ReferenceType::Reference
        } else {
            ReferenceType::Metadata
        };
        references.push(Reference {
            id: None,
            ref_type,
            platform,
            external_id: Some(ext.external_id),
            external_url: ext.url,
        });
    }

    // Ensure at least the Soundex ID is kept if no MusicBrainz ref was attached.
    if !references.iter().any(|r| r.platform == Platform::MusicBrainz) {
        references.push(Reference {
            id: None,
            ref_type: ReferenceType::Metadata,
            platform: Platform::Unknown,
            external_id: Some(d.id),
            external_url: None,
        });
    }

    Track {
        id: None,
        needs_validation: false,
        validation_reason: None,
        soundome_id: None,
        title: d.title,
        artists,
        album,
        genre: d.tags.into_iter().next(),
        date: None,
        track_number: None,
        disc_number: None,
        cover: None,
        duration: d.duration_ms.map(|ms| ms / 1000),
        label: None,
        file_path: None,
        references,
    }
}

impl TagProvider for Soundex {
    async fn get_best_match_from_track(&self, track: &Track) -> Match<Track> {
        if let Some(isrc) = track.references.iter().find_map(|r| {
            r.external_url
                .as_deref()
                .and_then(|u| u.strip_prefix(ISRC_PREFIX))
        }) {
            let isrc_match = self.get_best_match_by_isrc(isrc, track).await;
            if matches!(isrc_match, Match::Exact(_)) {
                return isrc_match;
            }
        }

        let Some(first_artist) = track.artists.first() else {
            return Match::None;
        };
        let query = format!("{} {}", first_artist.name, track.title);
        let candidates = self.get_matches_from_query(&query).await;

        let best = candidates
            .into_iter()
            .filter_map(|cand| {
                let score = track.compare(&cand);
                (score > 0.0).then_some((score, cand))
            })
            .max_by(|(a, _), (b, _)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        best.map_or(Match::None, |(score, cand)| {
            if score > track.exact_match_threshold(&cand) {
                Match::Exact(cand)
            } else if score > Self::PARTIAL_MATCH_THRESHOLD {
                Match::Partial(cand)
            } else {
                Match::None
            }
        })
    }

    async fn get_matches_from_query(&self, query: &str) -> Vec<Track> {
        let Some(client) = self.client() else {
            return Vec::new();
        };
        let url = format!("{}/v1/search", self.base_url);
        let Ok(resp) = client
            .get(&url)
            .query(&[("q", query), ("type", "track"), ("limit", "10")])
            .send()
            .await
        else {
            return Vec::new();
        };
        let Ok(body) = resp.json::<SearchResponse>().await else {
            return Vec::new();
        };

        let mut tracks = Vec::new();
        for hit in body.hits.into_iter().take(MAX_CANDIDATE_FETCHES) {
            if let Some(track) = self.fetch_track(&client, &hit.id).await {
                tracks.push(track);
            }
        }
        tracks
    }

    async fn get_match_from_query(&self, query: &str) -> Match<Track> {
        let tracks = self.get_matches_from_query(query).await;
        let best = tracks
            .into_iter()
            .filter_map(|t| {
                let artist = t.artists.first()?;
                let score = string_similarity(
                    query,
                    &format!("{} {}", artist.name, t.title),
                    SimilarityAlgorithm::SorensenDice,
                );
                Some((score, t))
            })
            .max_by(|(a, _), (b, _)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        best.map_or(Match::None, |(score, t)| {
            if score > Self::EXACT_MATCH_THRESHOLD {
                Match::Exact(t)
            } else if score > Self::PARTIAL_MATCH_THRESHOLD {
                Match::Partial(t)
            } else {
                Match::None
            }
        })
    }
}
