use config::Config;
use shared::{models::Track, utils::enums::Match};
use std::collections::HashSet;

use crate::{providers, TagProvider};

/// A scored candidate returned by metadata providers.
#[derive(Debug, Clone)]
pub struct MatchCandidate {
    pub track: Track,
    pub score: f64,
    pub provider: String,
}

/// A single metadata provider variant, dispatched dynamically based on config.
enum MetadataProvider {
    MusicBrainz(providers::musicbrainz::MusicBrainz),
    Bandcamp(providers::bandcamp::Bandcamp),
    Spotify(providers::spotify::Spotify),
}

impl MetadataProvider {
    async fn get_best_match_from_track(&self, track: &Track) -> Match<Track> {
        match self {
            Self::MusicBrainz(p) => p.get_best_match_from_track(track).await,
            Self::Bandcamp(p) => p.get_best_match_from_track(track).await,
            Self::Spotify(p) => p.get_best_match_from_track(track).await,
        }
    }

    async fn get_matches_from_query(&self, query: &str) -> Vec<Track> {
        match self {
            Self::MusicBrainz(p) => p.get_matches_from_query(query).await,
            Self::Bandcamp(p) => p.get_matches_from_query(query).await,
            Self::Spotify(p) => p.get_matches_from_query(query).await,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::MusicBrainz(_) => "musicbrainz",
            Self::Bandcamp(_) => "bandcamp",
            Self::Spotify(_) => "spotify",
        }
    }
}

/// Instantiate all metadata providers that are enabled in config, in config order.
fn build_providers() -> Vec<MetadataProvider> {
    build_providers_from_list(&Config::get().tagger.metadata_providers.clone())
}

/// Instantiate providers from an explicit ordered list (used to override the default order).
fn build_providers_from_list(names: &[String]) -> Vec<MetadataProvider> {
    names
        .iter()
        .filter_map(|name| match name.as_str() {
            "musicbrainz" => Some(MetadataProvider::MusicBrainz(
                providers::musicbrainz::MusicBrainz::new(),
            )),
            "spotify" => providers::spotify::Spotify::new().map(MetadataProvider::Spotify),
            "bandcamp" => Some(MetadataProvider::Bandcamp(
                providers::bandcamp::Bandcamp::new(),
            )),
            other => {
                tracing::warn!(
                    "Unknown tagger metadata provider in config: {:?}, skipping",
                    other
                );
                None
            }
        })
        .collect()
}

/// Query all enabled metadata providers in priority order and return the first
/// `Exact` match found, falling back to the best `Partial` match across all providers.
pub async fn get_best_match_from_track(track: &Track) -> Match<Track> {
    run_providers(track, &build_providers()).await
}

/// Same as `get_best_match_from_track` but uses `ingest_metadata_providers` from config.
/// Intended for local-file ingest where Spotify should take priority.
pub async fn get_best_match_from_track_for_ingest(track: &Track) -> Match<Track> {
    let order = Config::get().tagger.ingest_metadata_providers.clone();
    run_providers(track, &build_providers_from_list(&order)).await
}

async fn run_providers(track: &Track, providers: &[MetadataProvider]) -> Match<Track> {
    if providers.is_empty() {
        tracing::warn!("No tagger metadata providers enabled in config");
        return Match::None;
    }

    let mut best_partial: Option<Track> = None;

    for provider in providers {
        match provider.get_best_match_from_track(track).await {
            Match::Exact(t) => {
                return Match::Exact(t);
            }
            Match::Partial(t) => {
                if best_partial.is_none() {
                    best_partial = Some(t);
                }
            }
            Match::None => {}
        }
    }

    match best_partial {
        Some(t) => Match::Partial(t),
        None => Match::None,
    }
}

/// Query all enabled metadata providers and return all candidates with their scores.
/// Used by the validation UI to let the user pick the correct match.
pub async fn get_candidates_for_track(track: &Track) -> Vec<MatchCandidate> {
    const MIN_SCORE_THRESHOLD: f64 = 0.5; // Filter out very low matches
    const MAX_CANDIDATES: usize = 20; // Limit to prevent overwhelming UI

    let providers = build_providers();

    if providers.is_empty() {
        tracing::warn!("No tagger metadata providers enabled in config");
        return Vec::new();
    }

    let query = format!(
        "{} {}",
        track.artists.first().map(|a| a.name.as_str()).unwrap_or(""),
        track.title,
    );

    let mut candidates: Vec<MatchCandidate> = Vec::new();

    for provider in &providers {
        let provider_name = provider.name();
        let results = provider.get_matches_from_query(&query).await;

        for candidate in results {
            let score = track.compare(&candidate);
            // Only include candidates above minimum threshold
            if score >= MIN_SCORE_THRESHOLD {
                candidates.push(MatchCandidate {
                    track: candidate,
                    score,
                    provider: provider_name.to_string(),
                });
            }
        }
    }

    // Sort by score descending
    candidates.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Collapse visually-identical hits
    let mut seen: HashSet<String> = HashSet::new();
    candidates.retain(|c| {
        let t = &c.track;
        let key = format!(
            "{}|{}|{}|{}|{}",
            t.title.to_lowercase(),
            t.artists
                .first()
                .map(|a| a.name.to_lowercase())
                .unwrap_or_default(),
            t.album
                .as_ref()
                .map(|a| a.title.to_lowercase())
                .unwrap_or_default(),
            t.date.clone().unwrap_or_default(),
            t.duration.unwrap_or(0),
        );
        seen.insert(key)
    });

    // Limit to top candidates
    candidates.truncate(MAX_CANDIDATES);
    candidates
}
