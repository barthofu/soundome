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
    Soundex(providers::soundex::Soundex),
}

impl MetadataProvider {
    async fn get_best_match_from_track(&self, track: &Track) -> Match<Track> {
        match self {
            Self::MusicBrainz(p) => p.get_best_match_from_track(track).await,
            Self::Bandcamp(p) => p.get_best_match_from_track(track).await,
            Self::Spotify(p) => p.get_best_match_from_track(track).await,
            Self::Soundex(p) => p.get_best_match_from_track(track).await,
        }
    }

    async fn get_matches_from_query(&self, query: &str) -> Vec<Track> {
        match self {
            Self::MusicBrainz(p) => p.get_matches_from_query(query).await,
            Self::Bandcamp(p) => p.get_matches_from_query(query).await,
            Self::Spotify(p) => p.get_matches_from_query(query).await,
            Self::Soundex(p) => p.get_matches_from_query(query).await,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::MusicBrainz(_) => "musicbrainz",
            Self::Bandcamp(_) => "bandcamp",
            Self::Spotify(_) => "spotify",
            Self::Soundex(_) => "soundex",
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
            "soundex" => providers::soundex::Soundex::new().map(MetadataProvider::Soundex),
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

/// Acoustic-fingerprint fallback via AcoustID → MusicBrainz.
/// When AcoustID returns an `Exact` match that still lacks complementary fields
/// (e.g. cover art or artist icons), query the remaining non-MusicBrainz
/// providers to fill them in without overwriting the MusicBrainz identity.
pub async fn lookup_by_fingerprint(
    raw_fp: &[u32],
    duration_secs: i32,
    track: &Track,
) -> Match<Track> {
    let result = providers::acoustid::lookup_by_fingerprint(raw_fp, duration_secs, track).await;
    let Match::Exact(mut exact) = result else {
        return result;
    };

    if needs_complementary_enrichment(&exact) {
        let providers = build_providers();
        for provider in &providers {
            if matches!(provider, MetadataProvider::MusicBrainz(_)) {
                continue;
            }
            if !needs_complementary_enrichment(&exact) {
                break;
            }
            match provider.get_best_match_from_track(&exact).await {
                Match::Exact(t) | Match::Partial(t) if exact.compare(&t) > 0.8 => {
                    merge_complementary_fields(&mut exact, &t);
                }
                _ => {}
            }
        }
    }

    Match::Exact(exact)
}

/// Minimum score for each partial candidate to qualify for cross-provider consensus.
const CONSENSUS_PARTIAL_MIN_SCORE: f64 = 0.72;
/// Minimum agreement score between two independent providers to promote a consensus match.
const CONSENSUS_AGREEMENT_THRESHOLD: f64 = 0.85;

/// Returns `true` when an enriched track still has missing complementary fields
/// that another enabled provider might supply.
fn needs_complementary_enrichment(track: &Track) -> bool {
    track.cover.is_none()
        || track.genre.is_none()
        || track.track_number.is_none()
        || track.disc_number.is_none()
        || track.label.is_none()
        || track.artists.iter().any(|a| a.icon.is_none())
}

/// Fill only missing (`None`) metadata fields and durable `Metadata` references
/// on `primary` from a corroborating `secondary` provider result, without
/// overwriting `primary`'s authoritative title, artists, or existing values.
fn merge_complementary_fields(primary: &mut Track, secondary: &Track) {
    if primary.cover.is_none() {
        primary.cover = secondary.cover.clone();
    }
    if primary.genre.is_none() {
        primary.genre = secondary.genre.clone();
    }
    if primary.date.is_none() {
        primary.date = secondary.date.clone();
    }
    if primary.duration.is_none() {
        primary.duration = secondary.duration;
    }
    if primary.track_number.is_none() {
        primary.track_number = secondary.track_number;
    }
    if primary.disc_number.is_none() {
        primary.disc_number = secondary.disc_number;
    }
    if primary.label.is_none() {
        primary.label = secondary.label.clone();
    }

    if let (Some(p_album), Some(s_album)) = (&mut primary.album, &secondary.album) {
        if p_album.compare(s_album) > 0.8 {
            if p_album.cover.is_none() {
                p_album.cover = s_album.cover.clone();
            }
            if p_album.date.is_none() {
                p_album.date = s_album.date.clone();
            }
        }
    } else if primary.album.is_none() {
        primary.album = secondary.album.clone();
    }

    for p_artist in &mut primary.artists {
        if p_artist.icon.is_some() {
            continue;
        }
        if let Some(s_artist) = secondary.artists.iter().find(|a| a.compare(p_artist) > 0.8) {
            if let Some(icon) = &s_artist.icon {
                p_artist.icon = Some(icon.clone());
            }
        }
    }

    primary.transpose_refs(secondary);
}

async fn run_providers(track: &Track, providers: &[MetadataProvider]) -> Match<Track> {
    if providers.is_empty() {
        tracing::warn!("No tagger metadata providers enabled in config");
        return Match::None;
    }

    let mut exact_match: Option<(usize, Track)> = None;
    let mut partials: Vec<(usize, f64, Track)> = Vec::new();

    // Fast-path: deterministic ISRC lookup on MusicBrainz when the source track carries one.
    if let Some(isrc) = track.get_isrc() {
        if let Some((idx, MetadataProvider::MusicBrainz(mb))) = providers
            .iter()
            .enumerate()
            .find(|(_, p)| matches!(p, MetadataProvider::MusicBrainz(_)))
        {
            match mb.get_best_match_by_isrc(&isrc, track).await {
                Match::Exact(t) => {
                    exact_match = Some((idx, t));
                }
                Match::Partial(t) => {
                    let score = track.compare(&t);
                    partials.push((idx, score, t));
                }
                Match::None => {}
            }
        }
    }

    for (idx, provider) in providers.iter().enumerate() {
        // If we already have an exact match from this provider (via ISRC), skip re-querying it.
        if exact_match.as_ref().is_some_and(|(i, _)| *i == idx) {
            continue;
        }

        // If we already have an exact match AND all complementary fields are filled, stop early.
        if let Some((_, ref exact)) = exact_match {
            if !needs_complementary_enrichment(exact) {
                break;
            }
        }

        match provider.get_best_match_from_track(track).await {
            Match::Exact(t) => {
                if let Some((_, ref mut exact)) = exact_match {
                    if exact.compare(&t) > 0.8 {
                        merge_complementary_fields(exact, &t);
                    }
                } else {
                    exact_match = Some((idx, t));
                }
            }
            Match::Partial(t) => {
                if let Some((_, ref mut exact)) = exact_match {
                    if exact.compare(&t) > 0.8 {
                        merge_complementary_fields(exact, &t);
                    }
                } else {
                    let score = track.compare(&t);
                    partials.push((idx, score, t));
                }
            }
            Match::None => {}
        }
    }

    if let Some((_, mut exact)) = exact_match {
        // Also merge any earlier partial from another provider if it agrees with the exact match.
        for (_, _, partial) in &partials {
            if exact.compare(partial) > 0.8 {
                merge_complementary_fields(&mut exact, partial);
            }
        }
        return Match::Exact(exact);
    }

    // Cross-provider consensus: if two independent providers return strong partials
    // that agree closely with each other (and have no version conflict with the source),
    // merge them and promote to Match::Exact.
    if partials.len() >= 2 {
        partials.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        for i in 0..partials.len() {
            let (idx_a, score_a, ref cand_a) = partials[i];
            if score_a < CONSENSUS_PARTIAL_MIN_SCORE
                || shared::models::version_qualifiers_conflict(&track.title, &cand_a.title)
            {
                continue;
            }
            for (idx_b, score_b, ref cand_b) in partials.iter().skip(i + 1) {
                if *idx_b == idx_a || *score_b < CONSENSUS_PARTIAL_MIN_SCORE {
                    continue;
                }
                if shared::models::version_qualifiers_conflict(&track.title, &cand_b.title) {
                    continue;
                }
                let agreement = cand_a.compare(cand_b);
                if agreement > CONSENSUS_AGREEMENT_THRESHOLD {
                    tracing::info!(
                        "Cross-provider consensus promoted '{}' to Exact (scores={:.2}/{:.2}, agreement={:.2})",
                        track.title,
                        score_a,
                        score_b,
                        agreement
                    );
                    let mut merged = cand_a.clone();
                    merge_complementary_fields(&mut merged, cand_b);
                    return Match::Exact(merged);
                }
            }
        }
    }

    // Otherwise return the highest-scoring Partial across all providers.
    partials
        .into_iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map_or(Match::None, |(_, _, t)| Match::Partial(t))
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
