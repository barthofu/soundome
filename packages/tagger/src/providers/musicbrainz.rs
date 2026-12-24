use std::sync::OnceLock;
use std::time::Duration;

use chrono::Datelike;
use musicbrainz_rs::client::MusicBrainzClient;
use musicbrainz_rs::entity::recording::RecordingSearchQuery;
use musicbrainz_rs::entity::release::ReleaseStatus;
use musicbrainz_rs::entity::release_group::{ReleaseGroupPrimaryType, ReleaseGroupSecondaryType};
use musicbrainz_rs::entity::{artist_credit::ArtistCredit, recording::Recording, release::Release};
use musicbrainz_rs::prelude::*;
use shared::models::{AlbumType, Platform, Reference, ReferenceType, ISRC_PREFIX};
use shared::utils::enums::Match;
use shared::utils::string::{string_similarity, SimilarityAlgorithm};
use shared::{
    models::{Album, Artist, Track},
    utils::date::{format_date, Format},
};

use crate::TagProvider;

/// MusicBrainz enforces a strict 1 request/second rate limit per client.
/// Keep a small safety margin (1.1s) across all concurrent/sequential callers.
const MB_MIN_INTERVAL: Duration = Duration::from_millis(1100);
const MB_MAX_ATTEMPTS: usize = 3;
const MB_RETRY_BACKOFF_MS: [u64; 2] = [1500, 3000];
const MB_USER_AGENT: &str = concat!(
    "Soundome/",
    env!("CARGO_PKG_VERSION"),
    " ( https://github.com/soundome/soundome )"
);

static MB_RATE_LIMIT: OnceLock<tokio::sync::Mutex<Option<tokio::time::Instant>>> = OnceLock::new();
static MB_CLIENT: OnceLock<MusicBrainzClient> = OnceLock::new();

fn mb_client() -> &'static MusicBrainzClient {
    MB_CLIENT.get_or_init(|| {
        let mut client = MusicBrainzClient::default();
        client.musicbrainz_url = "https://musicbrainz.org/ws/2".to_string();
        client.max_retries = 3;
        if let Err(err) = client.set_user_agent(MB_USER_AGENT) {
            tracing::warn!("Failed to set MusicBrainz User-Agent: {err}");
        }
        client
    })
}

async fn throttle_musicbrainz() {
    let mutex = MB_RATE_LIMIT.get_or_init(|| tokio::sync::Mutex::new(None));
    let mut last = mutex.lock().await;
    if let Some(prev) = *last {
        let elapsed = prev.elapsed();
        if elapsed < MB_MIN_INTERVAL {
            tokio::time::sleep(MB_MIN_INTERVAL - elapsed).await;
        }
    }
    *last = Some(tokio::time::Instant::now());
}

async fn search_recordings_with_retry(query: String) -> Vec<Recording> {
    let client = mb_client();
    for attempt in 1..=MB_MAX_ATTEMPTS {
        throttle_musicbrainz().await;
        match Recording::search(query.clone())
            .execute_with_client(client)
            .await
        {
            Ok(res) => return res.entities,
            Err(err) if attempt < MB_MAX_ATTEMPTS => {
                let wait_ms = MB_RETRY_BACKOFF_MS[attempt - 1];
                tracing::warn!(
                    "MusicBrainz search failed (attempt {attempt}/{MB_MAX_ATTEMPTS}), retrying in {wait_ms}ms: {err}"
                );
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
            }
            Err(err) => {
                tracing::warn!(
                    "MusicBrainz search failed after {MB_MAX_ATTEMPTS} attempts for query {query:?}: {err}"
                );
                return Vec::new();
            }
        }
    }
    Vec::new()
}

#[derive(Default)]
pub struct MusicBrainz {
    // client: MusicBrainzClient
}

impl MusicBrainz {
    const EXACT_MATCH_THRESHOLD: f64 = 0.8;
    const PARTIAL_MATCH_THRESHOLD: f64 = 0.5;
    /// Minimum sanity-check similarity when matching via deterministic ISRC.
    const ISRC_SANITY_THRESHOLD: f64 = 0.55;

    pub fn new() -> Self {
        Self {}
    }

    /// Score candidates from a set of MusicBrainz recordings against `track`
    /// and return `(best_score, best_track)`.
    fn best_candidate(track: &Track, recordings: &[Recording]) -> Option<(f64, Track)> {
        let preferred_album = track.album.as_ref().map(|a| a.title.as_str());
        recordings
            .iter()
            .filter_map(|recording| {
                let comparing_track = convert_to_track(recording, preferred_album);
                let match_score = track.compare(&comparing_track);
                if match_score > 0.0 {
                    Some((match_score, comparing_track))
                } else {
                    None
                }
            })
            .max_by(|(score_a, _), (score_b, _)| {
                score_a
                    .partial_cmp(score_b)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    }

    /// Direct lookup by ISRC (deterministic recording identifier).
    /// Performs a light sanity check against `track` to guard against
    /// mis-tagged ISRCs or version conflicts before promoting to `Match::Exact`.
    pub async fn get_best_match_by_isrc(&self, isrc: &str, track: &Track) -> Match<Track> {
        let query = RecordingSearchQuery::query_builder().isrc(isrc).build();
        let recordings = search_recordings_with_retry(query).await;
        if recordings.is_empty() {
            return Match::None;
        }

        let Some((best_score, best_track)) = Self::best_candidate(track, &recordings) else {
            return Match::None;
        };

        if !shared::models::version_qualifiers_conflict(&track.title, &best_track.title)
            && best_score >= Self::ISRC_SANITY_THRESHOLD
        {
            tracing::info!(
                "MusicBrainz ISRC match for '{}' (isrc={}, score={:.2})",
                track.title,
                isrc,
                best_score
            );
            Match::Exact(best_track)
        } else if best_score > Self::PARTIAL_MATCH_THRESHOLD {
            Match::Partial(best_track)
        } else {
            Match::None
        }
    }

    /// Fetch a specific MusicBrainz recording by MBID (used e.g. after AcoustID lookup).
    pub async fn fetch_recording_by_id(
        &self,
        mbid: &str,
        preferred_album: Option<&str>,
    ) -> Option<Track> {
        let client = mb_client();
        for attempt in 1..=MB_MAX_ATTEMPTS {
            throttle_musicbrainz().await;
            let res = Recording::fetch()
                .id(mbid)
                .with_artists()
                .with_releases()
                .with_medias()
                .with_tags()
                .with_genres()
                .with_isrcs()
                .execute_with_client(client)
                .await;
            match res {
                Ok(recording) => return Some(convert_to_track(&recording, preferred_album)),
                Err(err) if attempt < MB_MAX_ATTEMPTS => {
                    let wait_ms = MB_RETRY_BACKOFF_MS[attempt - 1];
                    tracing::warn!(
                        "MusicBrainz fetch for {mbid} failed (attempt {attempt}/{MB_MAX_ATTEMPTS}), retrying in {wait_ms}ms: {err}"
                    );
                    tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                }
                Err(err) => {
                    tracing::warn!(
                        "MusicBrainz fetch for {mbid} failed after {MB_MAX_ATTEMPTS} attempts: {err}"
                    );
                    return None;
                }
            }
        }
        None
    }
}

impl TagProvider for MusicBrainz {
    async fn get_best_match_from_track(&self, track: &Track) -> Match<Track> {
        // Need at least one artist to build a meaningful query
        let first_artist = match track.artists.first() {
            Some(artist) => &artist.name,
            None => return Match::None,
        };

        // Pass 1: structured query with release when album is known.
        let mut best: Option<(f64, Track)> = None;
        if let Some(album) = &track.album {
            let query = RecordingSearchQuery::query_builder()
                .recording(&track.title)
                .and()
                .artist(first_artist)
                .and()
                .release(&album.title)
                .build();
            let recordings = search_recordings_with_retry(query).await;
            best = Self::best_candidate(track, &recordings);
        }

        // Pass 2 (fallback): if Pass 1 did not reach an exact match (or album was
        // absent), retry with recording + artist only so minor album title
        // differences (e.g. "(Deluxe Edition)", singles) don't cause 0 results.
        let pass1_is_exact = best
            .as_ref()
            .is_some_and(|(score, cand)| *score > track.exact_match_threshold(cand));

        if !pass1_is_exact {
            let query = RecordingSearchQuery::query_builder()
                .recording(&track.title)
                .and()
                .artist(first_artist)
                .build();
            let recordings = search_recordings_with_retry(query).await;
            if let Some(pass2) = Self::best_candidate(track, &recordings) {
                let replace = match &best {
                    Some((s1, _)) => pass2.0 > *s1,
                    None => true,
                };
                if replace {
                    best = Some(pass2);
                }
            }
        }

        best.map_or(Match::None, |(best_score, best_track)| {
            let exact_threshold = track.exact_match_threshold(&best_track);
            if best_score > exact_threshold {
                Match::Exact(best_track)
            } else if best_score > Self::PARTIAL_MATCH_THRESHOLD {
                Match::Partial(best_track)
            } else {
                Match::None
            }
        })
    }

    async fn get_match_from_query(&self, query: &str) -> Match<Track> {
        let normalized_query = query.replace("- ", "");
        let tracks = self.get_matches_from_query(query).await;

        let best_match = tracks
            .iter()
            .filter_map(|track| {
                let first_artist = track.artists.first()?;
                let match_score = string_similarity(
                    &normalized_query,
                    &format!("{} {}", first_artist.name, track.title),
                    SimilarityAlgorithm::SorensenDice,
                );
                Some((match_score, track))
            })
            .max_by(|(score_a, _), (score_b, _)| {
                score_a
                    .partial_cmp(score_b)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

        best_match.map_or(Match::None, |(best_score, best_track)| {
            if best_score > Self::EXACT_MATCH_THRESHOLD {
                Match::Exact(best_track.clone())
            } else if best_score > Self::PARTIAL_MATCH_THRESHOLD {
                Match::Partial(best_track.clone())
            } else {
                Match::None
            }
        })
    }

    async fn get_matches_from_query(&self, query: &str) -> Vec<Track> {
        // Parse query to extract artist and title
        // Expected format: "Artist Title" or "Artist - Title"
        let parts: Vec<&str> = if query.contains(" - ") {
            query.splitn(2, " - ").collect()
        } else {
            // Split on first space and treat rest as title
            let mut parts = query.splitn(2, ' ').collect::<Vec<&str>>();
            if parts.len() == 1 {
                parts.push(""); // No artist found
            }
            parts
        };

        let artist = parts[0].trim();
        let title = parts.get(1).map(|s| s.trim()).unwrap_or("");

        // Build structured query for better precision
        let mut query_builder = RecordingSearchQuery::query_builder();

        let built_query = if !title.is_empty() {
            query_builder.recording(title);
            if !artist.is_empty() {
                query_builder.and().artist(artist);
            }
            query_builder.build()
        } else if !artist.is_empty() {
            // Fallback to artist-only search if no title found
            query_builder.artist(artist).build()
        } else {
            // Fallback to free-text search as last resort
            format!("query={}", query)
        };

        let recordings = search_recordings_with_retry(built_query).await;
        recordings
            .iter()
            .map(|r| convert_to_track(r, None))
            .collect()
    }
}

// ================================================================================================
// Release selection & Mappers
// ================================================================================================

/// Score a MusicBrainz release so we pick the canonical studio/original release
/// (or the one matching `preferred_album`) instead of arbitrarily taking
/// `releases.first()` (which is frequently a compilation, bootleg, or reissue).
fn score_release(release: &Release, preferred_album: Option<&str>) -> i32 {
    let mut score: i32 = 0;

    if let Some(pref) = preferred_album {
        let sim = string_similarity(pref, &release.title, SimilarityAlgorithm::Smart);
        if sim > 0.85 {
            score += 100;
        } else if sim > 0.65 {
            score += 40;
        }
    }

    match release.status {
        Some(ReleaseStatus::Official) => score += 30,
        Some(ReleaseStatus::Promotion) => score -= 10,
        Some(ReleaseStatus::Bootleg) => score -= 40,
        Some(ReleaseStatus::PseudoRelease) => score -= 50,
        _ => {}
    }

    if let Some(rg) = &release.release_group {
        match rg.primary_type {
            Some(ReleaseGroupPrimaryType::Album) => score += 20,
            Some(ReleaseGroupPrimaryType::Ep) => score += 15,
            Some(ReleaseGroupPrimaryType::Single) => score += 10,
            Some(ReleaseGroupPrimaryType::Broadcast) | Some(ReleaseGroupPrimaryType::Other) => {
                score -= 10
            }
            _ => {}
        }

        for secondary in &rg.secondary_types {
            match secondary {
                ReleaseGroupSecondaryType::Compilation => score -= 35,
                ReleaseGroupSecondaryType::DjMix => score -= 40,
                ReleaseGroupSecondaryType::Live => score -= 25,
                ReleaseGroupSecondaryType::Remix => score -= 20,
                ReleaseGroupSecondaryType::Soundtrack => score -= 15,
                ReleaseGroupSecondaryType::Demo => score -= 15,
                ReleaseGroupSecondaryType::MixtapeStreet => score -= 10,
                _ => {}
            }
        }
    }

    if let Some(date) = &release.date {
        score += 5;
        let year = date.year();
        // Mild preference for earlier (original) releases over later reissues.
        score += (2050 - year).clamp(0, 100) / 10;
    }

    score
}

fn select_best_release<'a>(
    releases: &'a [Release],
    preferred_album: Option<&str>,
) -> Option<&'a Release> {
    releases
        .iter()
        .max_by_key(|r| score_release(r, preferred_album))
}

fn release_album_type(release: &Release) -> AlbumType {
    let Some(rg) = &release.release_group else {
        return AlbumType::Unknown;
    };

    for secondary in &rg.secondary_types {
        match secondary {
            ReleaseGroupSecondaryType::Compilation => return AlbumType::Compilation,
            ReleaseGroupSecondaryType::Live => return AlbumType::Live,
            ReleaseGroupSecondaryType::Remix => return AlbumType::Remix,
            ReleaseGroupSecondaryType::Soundtrack => return AlbumType::Soundtrack,
            ReleaseGroupSecondaryType::DjMix => return AlbumType::DJMix,
            ReleaseGroupSecondaryType::MixtapeStreet => return AlbumType::Mixtape,
            _ => {}
        }
    }

    match rg.primary_type {
        Some(ReleaseGroupPrimaryType::Album) => AlbumType::Album,
        Some(ReleaseGroupPrimaryType::Single) => AlbumType::Single,
        Some(ReleaseGroupPrimaryType::Ep) => AlbumType::EP,
        _ => AlbumType::Unknown,
    }
}

fn extract_genre(recording: &Recording) -> Option<String> {
    if let Some(genres) = &recording.genres {
        if let Some(best) = genres.iter().max_by_key(|g| g.count.unwrap_or(0)) {
            if !best.name.trim().is_empty() {
                return Some(best.name.clone());
            }
        }
    }

    if let Some(tags) = &recording.tags {
        if let Some(best) = tags
            .iter()
            .filter(|t| !t.name.trim().is_empty())
            .max_by_key(|t| t.count.or(t.score).unwrap_or(0))
        {
            return Some(best.name.clone());
        }
    }

    None
}

fn convert_to_artist(artist: &ArtistCredit) -> Artist {
    Artist {
        id: None,
        name: artist.artist.name.clone(),
        icon: None,
        references: vec![Reference {
            id: None,
            ref_type: ReferenceType::Metadata,
            platform: Platform::MusicBrainz,
            external_id: Some(artist.artist.id.clone()),
            external_url: Some("https://musicbrainz.org/artist/".to_string() + &artist.artist.id),
        }],
    }
}

fn convert_to_album(release: &Release) -> Album {
    Album {
        id: None,
        title: release.title.clone(),
        artists: release
            .artist_credit
            .clone()
            .map(|a| a.iter().map(convert_to_artist).collect())
            .unwrap_or_default(),
        date: release
            .date
            .as_ref()
            .map(|date| format_date(date, Format::DATE)),
        album_type: release_album_type(release),
        cover: None,
        references: vec![Reference {
            id: None,
            ref_type: ReferenceType::Metadata,
            platform: Platform::MusicBrainz,
            external_id: Some(release.id.clone()),
            external_url: Some("https://musicbrainz.org/release/".to_string() + &release.id),
        }],
    }
}

fn convert_to_track(recording: &Recording, preferred_album: Option<&str>) -> Track {
    let release = recording
        .releases
        .as_deref()
        .and_then(|releases| select_best_release(releases, preferred_album));

    let album = release.map(convert_to_album);
    let artists = recording
        .artist_credit
        .as_ref()
        .map(|credits| credits.iter().map(convert_to_artist).collect())
        .unwrap_or_default();

    let first_media = release.and_then(|r| r.media.as_deref()?.first());
    // `media.position` is the disc number (1-based), NOT the track number.
    let disc_number = first_media.and_then(|m| m.position).map(|pos| pos as i32);
    // Extract track position from the media's track list or `track_offset`, leaving
    // `None` when absent instead of fabricating `Some(1)`.
    let track_number = first_media.and_then(|m| {
        m.tracks
            .as_deref()
            .and_then(|tracks| tracks.first())
            .map(|t| t.position as i32)
            .or_else(|| m.track_offset.map(|offset| (offset + 1) as i32))
    });

    let mut references = vec![Reference {
        id: None,
        ref_type: ReferenceType::Metadata,
        platform: Platform::MusicBrainz,
        external_id: Some(recording.id.clone()),
        external_url: Some("https://musicbrainz.org/recording/".to_string() + &recording.id),
    }];

    if let Some(isrc) = recording.isrcs.as_deref().and_then(|list| list.first()) {
        let normalized = isrc.trim().replace('-', "").to_uppercase();
        if normalized.len() == 12 {
            references.push(Reference {
                id: None,
                ref_type: ReferenceType::Metadata,
                platform: Platform::Unknown,
                external_id: Some(normalized.clone()),
                external_url: Some(format!("{ISRC_PREFIX}{normalized}")),
            });
        }
    }

    Track {
        id: None,
        needs_validation: false,
        validation_reason: None,
        soundome_id: None,
        title: recording.title.clone(),
        artists,
        album,
        genre: extract_genre(recording),
        date: recording
            .first_release_date
            .as_ref()
            .map(|date| format_date(date, Format::DATE))
            .or_else(|| {
                release
                    .and_then(|r| r.date.as_ref())
                    .map(|date| format_date(date, Format::DATE))
            }),
        track_number,
        disc_number,
        cover: None,
        duration: recording.length.map(|length| length as i32 / 1000),
        label: None,
        file_path: None,
        references,
    }
}
