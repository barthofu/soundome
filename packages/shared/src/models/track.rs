use std::{collections::BTreeSet, fs::File, path::PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strum::AsRefStr;

use crate::{
    models::{album::Album, artist::Artist, Platform},
    utils::string::{string_similarity, SimilarityAlgorithm},
};

use super::{Reference, ReferenceType};

// ================================================================================================
// Audio quality
// ================================================================================================

const LOSSLESS_CODECS: &[symphonia::core::codecs::CodecType] = {
    use symphonia::core::codecs::*;
    &[
        CODEC_TYPE_FLAC,
        CODEC_TYPE_ALAC,
        CODEC_TYPE_WAVPACK,
        CODEC_TYPE_MONKEYS_AUDIO,
        CODEC_TYPE_TTA,
        CODEC_TYPE_PCM_U8,
        CODEC_TYPE_PCM_S16LE,
        CODEC_TYPE_PCM_S16BE,
        CODEC_TYPE_PCM_S24LE,
        CODEC_TYPE_PCM_S24BE,
        CODEC_TYPE_PCM_S32LE,
        CODEC_TYPE_PCM_S32BE,
        CODEC_TYPE_PCM_F32LE,
        CODEC_TYPE_PCM_F64LE,
    ]
};

/// Measured properties of an audio file, ordered worst to best.
/// Field order is the comparison order: `lossless` outranks `bitrate_bps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct AudioQuality {
    pub lossless: bool,
    pub bitrate_bps: u32,
}

// ================================================================================================
// Enums
// ================================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, AsRefStr)]
pub enum TrackSource {
    Local,
    Spotify,
    Youtube,
    YoutubeMusic,
    SoundCloud,
    Unknown,
}

impl TrackSource {
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(source: &str) -> Self {
        // See `Platform::from_str` for why underscores are stripped before matching.
        match source.to_lowercase().replace('_', "").as_str() {
            "local" => TrackSource::Local,
            "spotify" => TrackSource::Spotify,
            "youtube" => TrackSource::Youtube,
            "youtubemusic" => TrackSource::YoutubeMusic,
            "soundcloud" => TrackSource::SoundCloud,
            _ => TrackSource::Unknown,
        }
    }

    pub fn from_string(source: String) -> Self {
        TrackSource::from_str(&source)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, AsRefStr)]
pub enum TrackProvider {
    Youtube,
    YoutubeMusic,
    SoundCloud,
    Unknown,
}

impl TrackProvider {
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(provider: &str) -> Self {
        // See `Platform::from_str` for why underscores are stripped before matching.
        match provider.to_lowercase().replace('_', "").as_str() {
            "youtube" => TrackProvider::Youtube,
            "youtubemusic" => TrackProvider::YoutubeMusic,
            "soundcloud" => TrackProvider::SoundCloud,
            _ => TrackProvider::Unknown,
        }
    }

    pub fn from_string(provider: String) -> Self {
        TrackProvider::from_str(&provider)
    }
}

/// A user's like or dislike on a library track (absent = unrated).
/// Persisted as lowercase text in the DB and serialized identically over the API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Rating {
    Liked,
    Disliked,
}

impl Rating {
    pub fn as_db(self) -> &'static str {
        match self {
            Rating::Liked => "liked",
            Rating::Disliked => "disliked",
        }
    }

    pub fn from_db(s: &str) -> Option<Self> {
        match s {
            "liked" => Some(Rating::Liked),
            "disliked" => Some(Rating::Disliked),
            _ => None,
        }
    }
}

// ================================================================================================
// Structs
// ================================================================================================

/// Prefix used when persisting an ISRC inside `Reference.external_url`.
pub const ISRC_PREFIX: &str = "isrc:";

/// Cap applied to `Track::compare` when two titles carry conflicting version
/// qualifiers (e.g. original vs remix/live/acoustic/slowed). Always stays below
/// the `0.8` exact-match threshold so conflicting versions are routed to manual
/// validation rather than silently auto-matched.
const VERSION_CONFLICT_SCORE_CAP: f64 = 0.75;

/// Returns `true` if `phrase` appears in `haystack` bounded by non-alphanumeric
/// characters (or string edges). Both arguments must already be lowercased.
fn contains_whole_phrase(haystack: &str, phrase: &str) -> bool {
    let bytes = haystack.as_bytes();
    let plen = phrase.len();
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(phrase) {
        let abs = start + pos;
        let left_ok = abs == 0
            || haystack[..abs]
                .chars()
                .next_back()
                .map_or(true, |c| !c.is_alphanumeric());
        let right_idx = abs + plen;
        let right_ok = right_idx >= bytes.len()
            || haystack[right_idx..]
                .chars()
                .next()
                .map_or(true, |c| !c.is_alphanumeric());
        if left_ok && right_ok {
            return true;
        }
        start = abs + 1;
        while start < bytes.len() && !haystack.is_char_boundary(start) {
            start += 1;
        }
    }
    false
}

/// Extract text inside `(...)`, `[...]`, or after a dash separator (` - `, ` – `, ` — `)
/// where version/edition qualifiers typically live.
fn version_qualifier_segments(title_lower: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut rest = title_lower;
        while let Some(i) = rest.find(open) {
            let after = &rest[i + open.len_utf8()..];
            if let Some(j) = after.find(close) {
                segments.push(after[..j].trim());
                rest = &after[j + close.len_utf8()..];
            } else {
                break;
            }
        }
    }
    for sep in [" - ", " – ", " — "] {
        if let Some((_, tail)) = title_lower.split_once(sep) {
            segments.push(tail.trim());
        }
    }
    segments
}

/// Extract canonical version/edition qualifiers from a track title.
fn extract_version_qualifiers(title: &str) -> BTreeSet<&'static str> {
    let lower = title.to_lowercase();
    let mut qualifiers = BTreeSet::new();

    // Unambiguous version markers: safe to detect anywhere as whole words/phrases.
    const ALWAYS_MARKERS: &[(&str, &str)] = &[
        ("remix", "remix"),
        ("instrumental", "instrumental"),
        ("acoustic", "acoustic"),
        ("acapella", "acapella"),
        ("a cappella", "acapella"),
        ("nightcore", "nightcore"),
        ("karaoke", "karaoke"),
        ("unplugged", "acoustic"),
        ("radio edit", "radio_edit"),
        ("sped up", "sped_up"),
        ("speed up", "sped_up"),
        ("slowed", "slowed"),
        ("bootleg", "bootleg"),
        ("mashup", "mashup"),
        ("rework", "remix"),
        ("extended mix", "extended"),
        ("club mix", "club_mix"),
        ("dub mix", "dub"),
        ("vip mix", "vip"),
    ];

    for &(needle, canonical) in ALWAYS_MARKERS {
        if contains_whole_phrase(&lower, needle) {
            qualifiers.insert(canonical);
        }
    }

    // Context-sensitive markers: only treat as version qualifiers when inside
    // parentheticals/brackets or after a dash separator, so literal titles like
    // "Live Forever" or "Cover Me" are not misclassified.
    const SCOPED_MARKERS: &[(&str, &str)] = &[
        ("live", "live"),
        ("demo", "demo"),
        ("vip", "vip"),
        ("dub", "dub"),
        ("extended", "extended"),
        ("cover", "cover"),
        ("stripped", "acoustic"),
        ("orchestral", "orchestral"),
        ("clean", "clean"),
        ("explicit", "explicit"),
    ];

    let segments = version_qualifier_segments(&lower);
    for seg in segments {
        for &(needle, canonical) in SCOPED_MARKERS {
            if contains_whole_phrase(seg, needle) {
                qualifiers.insert(canonical);
            }
        }
    }

    qualifiers
}

/// Returns `true` when two track titles carry conflicting version/edition
/// qualifiers (e.g. an original track vs. a remix, live, acoustic, or slowed version).
pub fn version_qualifiers_conflict(title1: &str, title2: &str) -> bool {
    extract_version_qualifiers(title1) != extract_version_qualifiers(title2)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: Option<i32>,

    // Validation (for later manual review in the web UI)
    pub needs_validation: bool,
    pub validation_reason: Option<String>,

    // Bidirectional filesystem anchor — written as a custom tag at finalization
    pub soundome_id: Option<String>,

    // Audio metadata
    pub title: String,
    pub artists: Vec<Artist>,
    pub album: Option<Album>,
    pub date: Option<String>,
    pub genre: Option<String>,
    pub cover: Option<String>,
    pub duration: Option<i32>,
    pub track_number: Option<i32>,
    pub disc_number: Option<i32>,
    pub label: Option<String>,

    // Utils
    pub file_path: Option<PathBuf>,
    pub references: Vec<Reference>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SimplifiedTrack {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
}

// ================================================================================================
// Implementations
// ================================================================================================

struct Weights;
impl Weights {
    const TITLE: f64 = 1.0;
    const ARTISTS: f64 = 0.7;
    const ALBUM: f64 = 0.4;
    const DURATION: f64 = 1.0;
    const RELEASE_DATE: f64 = 0.3;
    /// When both tracks have a track number, a mismatch is a strong negative signal.
    /// Two tracks on the same album by the same artist should differ here.
    const TRACK_NUMBER: f64 = 0.8;
}

impl Track {
    pub fn get_primary_artist(&self) -> Artist {
        self.album
            .as_ref()
            .and_then(|a| a.artists.first())
            .cloned()
            .unwrap_or_else(|| self.artists.first().unwrap().clone())
    }

    pub fn get_source(&self) -> Option<Reference> {
        self.references
            .iter()
            .find(|r| r.ref_type == ReferenceType::Source)
            .cloned()
    }

    pub fn get_sources(&self) -> Vec<Reference> {
        self.references
            .iter()
            .filter(|r| r.ref_type == ReferenceType::Source)
            .cloned()
            .collect()
    }

    pub fn get_source_platform(&self) -> Platform {
        self.get_source()
            .map(|s| s.platform)
            .unwrap_or(Platform::Unknown)
    }

    pub fn get_provider(&self) -> Option<Reference> {
        self.references
            .iter()
            .find(|r| r.ref_type == ReferenceType::Provider)
            .cloned()
    }

    pub fn get_providers(&self) -> Vec<Reference> {
        self.references
            .iter()
            .filter(|r| r.ref_type == ReferenceType::Provider)
            .cloned()
            .collect()
    }

    pub fn get_metadata(&self) -> Option<Reference> {
        self.references
            .iter()
            .find(|r| r.ref_type == ReferenceType::Metadata)
            .cloned()
    }

    pub fn get_year(&self) -> Option<String> {
        self.date
            .as_ref()
            .and_then(|d| d.split('-').next().map(|s| s.to_string()))
    }

    /// Return the normalized uppercase ISRC attached to this track, if any.
    pub fn get_isrc(&self) -> Option<String> {
        self.references.iter().find_map(|r| {
            let url = r.external_url.as_deref()?;
            let code = url.strip_prefix(ISRC_PREFIX)?;
            let normalized = code.trim().replace('-', "").to_uppercase();
            if normalized.len() == 12 {
                Some(normalized)
            } else {
                None
            }
        })
    }

    /// Return the exact-match score threshold appropriate for comparing `self`
    /// and `other`. When neither duration nor album can corroborate the match,
    /// require a stricter text score to avoid false positives on title+artist alone.
    pub fn exact_match_threshold(&self, other: &Track) -> f64 {
        let has_duration = self.duration.is_some() && other.duration.is_some();
        let has_album = self.album.is_some() && other.album.is_some();
        if has_duration || has_album {
            0.8
        } else {
            0.9
        }
    }

    /// Probe the audio file for the properties that decide which of two copies
    /// of the same track to keep. Returns `None` when the file is missing or
    /// cannot be demuxed.
    pub fn audio_quality(&self) -> Option<AudioQuality> {
        let path = self.file_path.as_ref()?;

        use symphonia::core::io::MediaSourceStream;
        use symphonia::core::probe::Hint;

        let file = File::open(path).ok()?;
        let file_len = file.metadata().ok()?.len();
        let mss = MediaSourceStream::new(Box::new(file), Default::default());

        let mut hint = Hint::new();
        if let Some(ext) = PathBuf::from(path).extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }

        let probed = symphonia::default::get_probe()
            .format(&hint, mss, &Default::default(), &Default::default())
            .ok()?;
        let params = &probed
            .format
            .default_track()
            .or_else(|| probed.format.tracks().first())?
            .codec_params;

        let frames = params.n_frames?;
        let sample_rate = params.sample_rate? as u64;
        if frames == 0 || sample_rate == 0 {
            return None;
        }
        let seconds = frames as f64 / sample_rate as f64;
        let bitrate_bps = (file_len as f64 * 8.0 / seconds) as u32;

        Some(AudioQuality {
            lossless: LOSSLESS_CODECS.contains(&params.codec),
            bitrate_bps,
        })
    }

    pub fn get_bitrate(&self) -> Option<u32> {
        self.audio_quality().map(|q| q.bitrate_bps)
    }

    /// Probe the actual audio duration (in whole seconds) of a local file using
    /// `symphonia`. Returns `None` when the file cannot be opened or demuxed.
    pub fn probe_audio_duration(path: &std::path::Path) -> Option<i32> {
        use symphonia::core::io::MediaSourceStream;
        use symphonia::core::probe::Hint;

        let file = File::open(path).ok()?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());

        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }

        let probed = symphonia::default::get_probe()
            .format(&hint, mss, &Default::default(), &Default::default())
            .ok()?;
        let params = &probed
            .format
            .default_track()
            .or_else(|| probed.format.tracks().first())?
            .codec_params;

        let frames = params.n_frames?;
        let sample_rate = params.sample_rate? as u64;
        if frames == 0 || sample_rate == 0 {
            return None;
        }
        Some((frames as f64 / sample_rate as f64).round() as i32)
    }

    /// Display a track in a user-friendly format
    pub fn display(&self) -> String {
        let artists = self
            .artists
            .iter()
            .map(|artist| artist.name.clone())
            .collect::<Vec<String>>()
            .join(", ");
        let date = self.date.clone().unwrap_or_else(|| "Unknown".to_string());
        format!("{} by {} ({})", self.title, artists, date)
    }

    /// Returns a normalized similarity score (between 0 and 1) of the match between two tracks
    pub fn compare(&self, other_track: &Track) -> f64 {
        let mut score = 0.0;
        let mut total_weight = 0.0;

        // Title comparison
        score += Weights::TITLE
            * string_similarity(&self.title, &other_track.title, SimilarityAlgorithm::Smart);
        total_weight += Weights::TITLE;

        // Artists comparison (sort artists to handle different order)
        let mut self_artists = self
            .artists
            .iter()
            .map(|artist| artist.name.clone())
            .collect::<Vec<String>>();
        let mut other_artists = other_track
            .artists
            .iter()
            .map(|artist| artist.name.clone())
            .collect::<Vec<String>>();
        self_artists.sort_by_key(|a| a.to_lowercase());
        other_artists.sort_by_key(|a| a.to_lowercase());
        score += Weights::ARTISTS
            * string_similarity(
                &self_artists.join("; "),
                &other_artists.join("; "),
                SimilarityAlgorithm::Smart,
            );
        total_weight += Weights::ARTISTS;

        // Album comparison (if both tracks have an album)
        if let (Some(album1), Some(album2)) = (&self.album, &other_track.album) {
            score += Weights::ALBUM
                * string_similarity(&album1.title, &album2.title, SimilarityAlgorithm::Smart);
            total_weight += Weights::ALBUM;
        }

        // Duration comparison (within tolerance ranges)
        // All duration values are in seconds throughout the codebase.
        if let (Some(duration1), Some(duration2)) = (self.duration, other_track.duration) {
            let diff = (duration1 - duration2).abs();
            let duration_score = if diff <= 2 {
                // within 2 s — effectively the same track
                Weights::DURATION
            } else if diff <= 5 {
                // within 5 s — likely the same (intro / outro differences)
                Weights::DURATION * 0.5
            } else {
                // beyond 5 s tolerance — clearly different recordings; add the
                // weight to the denominator but contribute nothing to the score
                // so it acts as a penalty rather than being ignored.
                0.0
            };
            // Always include DURATION in the denominator so that a large diff
            // lowers the overall score rather than being silently skipped.
            score += duration_score;
            total_weight += Weights::DURATION;
        }

        // Release date comparison (year-level with ±1 year tolerance and mismatch penalty)
        if let (Some(y1), Some(y2)) = (
            self.get_year().and_then(|y| y.parse::<i32>().ok()),
            other_track.get_year().and_then(|y| y.parse::<i32>().ok()),
        ) {
            let diff = (y1 - y2).abs();
            let date_score = if diff == 0 {
                Weights::RELEASE_DATE
            } else if diff == 1 {
                Weights::RELEASE_DATE * 0.5
            } else {
                0.0
            };
            score += date_score;
            total_weight += Weights::RELEASE_DATE;
        }

        // Track number: when both sides provide it, a match is a strong positive signal
        // and a mismatch is a strong negative one — this is the key discriminant between
        // two different tracks on the same album by the same artist.
        if let (Some(tn1), Some(tn2)) = (self.track_number, other_track.track_number) {
            total_weight += Weights::TRACK_NUMBER;
            if tn1 == tn2 {
                score += Weights::TRACK_NUMBER;
            }
            // mismatch contributes 0 — effectively penalises the total score
        }

        // Return normalized score (0.0 if no valid comparison)
        let normalized = if total_weight == 0.0 {
            0.0
        } else {
            score / total_weight
        };

        // Guard against auto-matching conflicting versions (e.g. original vs remix/live/slowed).
        if version_qualifiers_conflict(&self.title, &other_track.title) {
            normalized.min(VERSION_CONFLICT_SCORE_CAP)
        } else {
            normalized
        }
    }

    /// Transpose metadata from another track, keeping the cautious artist-matching
    /// behavior: an artist is only updated in place when a similar one is found in `other`,
    /// and artists from `other` that have no match in `self` are not added.
    pub fn transpose_metadata(&mut self, other: &Track) {
        self.transpose_metadata_impl(other, false);
    }

    /// Transpose metadata from another track, treating `other` as an authoritative,
    /// high-confidence source (e.g. an exact match from a metadata enricher such as
    /// MusicBrainz or Spotify).
    ///
    /// Unlike [`Track::transpose_metadata`], the artist list is fully replaced by
    /// `other`'s artists: cleaner/enriched names always win over noisy source names,
    /// even when they don't pass the similarity threshold. Existing artist ids and
    /// references are preserved when a similar artist can still be matched.
    pub fn transpose_metadata_from_source(&mut self, other: &Track) {
        self.transpose_metadata_impl(other, true);
    }

    fn transpose_metadata_impl(&mut self, other: &Track, replace_artists: bool) {
        self.title = other.title.clone();

        if let Some(val) = &other.date {
            self.date = Some(val.clone());
        };
        if let Some(val) = &other.genre {
            self.genre = Some(val.clone());
        };
        if let Some(val) = &other.cover {
            self.cover = Some(val.clone());
        };
        if let Some(val) = other.duration {
            self.duration = Some(val);
        };
        if let Some(val) = other.track_number {
            self.track_number = Some(val);
        };
        if let Some(val) = other.disc_number {
            self.disc_number = Some(val);
        };
        if let Some(val) = &other.label {
            self.label = Some(val.clone());
        };

        // only add new references, do not overwrite existing ones
        self.transpose_refs(other);

        // transpose album
        if let Some(val) = &other.album {
            match &mut self.album {
                Some(album) => album.transpose_metadata(val),
                None => self.album = Some(val.clone()),
            }
        }

        const SIMILARITY_THRESHOLD: f64 = 0.8;

        if replace_artists {
            // High-confidence match: `other`'s artist list is authoritative. Rebuild the
            // artist list from `other`, preserving existing id/references when a similar
            // artist is already known, but always taking the (cleaner) name/icon from `other`.
            let new_artists = other
                .artists
                .iter()
                .map(|other_artist| {
                    let mut artist = self
                        .artists
                        .iter()
                        .find(|a| a.compare(other_artist) > SIMILARITY_THRESHOLD)
                        .cloned()
                        .unwrap_or_else(|| Artist {
                            id: None,
                            name: other_artist.name.clone(),
                            icon: None,
                            references: Vec::new(),
                        });
                    artist.transpose_metadata(other_artist);
                    artist
                })
                .collect();
            self.artists = new_artists;
        } else {
            // Cautious mode: for each artist of self, if a similar one exists in other, transpose it.
            for artist in &mut self.artists {
                if let Some(matching_artist) = other
                    .artists
                    .iter()
                    .find(|a| a.compare(artist) > SIMILARITY_THRESHOLD)
                {
                    artist.transpose_metadata(matching_artist);
                }
            }
        }
    }

    /// Transpose references from another track (add only new references)
    pub fn transpose_refs(&mut self, other: &Track) {
        for ref_item in &other.references {
            let reference_already_exists = self.references.iter().any(|r| {
                r.platform == ref_item.platform
                    && r.external_id == ref_item.external_id
                    && r.ref_type == ref_item.ref_type
            });
            if !reference_already_exists {
                self.references.push(ref_item.clone());
            }
        }

        // Also merge references on nested album
        if let Some(other_album) = &other.album {
            match &mut self.album {
                Some(self_album) => {
                    for ref_item in &other_album.references {
                        let exists = self_album.references.iter().any(|r| {
                            r.platform == ref_item.platform
                                && r.external_id == ref_item.external_id
                                && r.ref_type == ref_item.ref_type
                        });
                        if !exists {
                            self_album.references.push(ref_item.clone());
                        }
                    }
                }
                None => self.album = Some(other_album.clone()),
            }
        }

        // And merge references on artists (match by similarity)
        const SIMILARITY_THRESHOLD: f64 = 0.8;
        for self_artist in &mut self.artists {
            if let Some(other_artist) = other
                .artists
                .iter()
                .find(|a| a.compare(self_artist) > SIMILARITY_THRESHOLD)
            {
                for ref_item in &other_artist.references {
                    let exists = self_artist.references.iter().any(|r| {
                        r.platform == ref_item.platform
                            && r.external_id == ref_item.external_id
                            && r.ref_type == ref_item.ref_type
                    });
                    if !exists {
                        self_artist.references.push(ref_item.clone());
                    }
                }
            }
        }
    }

    /// Transpose references from another track, but only for track and artists (not album).
    /// Used for partial matches where we don't want to introduce potentially incorrect album data.
    pub fn transpose_refs_without_album(&mut self, other: &Track) {
        // Merge track-level references
        for ref_item in &other.references {
            let reference_already_exists = self.references.iter().any(|r| {
                r.platform == ref_item.platform
                    && r.external_id == ref_item.external_id
                    && r.ref_type == ref_item.ref_type
            });
            if !reference_already_exists {
                self.references.push(ref_item.clone());
            }
        }

        // Merge references on artists (match by similarity)
        const SIMILARITY_THRESHOLD: f64 = 0.8;
        for self_artist in &mut self.artists {
            if let Some(other_artist) = other
                .artists
                .iter()
                .find(|a| a.compare(self_artist) > SIMILARITY_THRESHOLD)
            {
                for ref_item in &other_artist.references {
                    let exists = self_artist.references.iter().any(|r| {
                        r.platform == ref_item.platform
                            && r.external_id == ref_item.external_id
                            && r.ref_type == ref_item.ref_type
                    });
                    if !exists {
                        self_artist.references.push(ref_item.clone());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artist(name: &str) -> Artist {
        Artist {
            id: None,
            name: name.to_string(),
            icon: None,
            references: Vec::new(),
        }
    }

    fn track(title: &str, artists: Vec<Artist>) -> Track {
        Track {
            id: None,
            needs_validation: false,
            validation_reason: None,
            soundome_id: None,
            title: title.to_string(),
            artists,
            album: None,
            date: None,
            genre: None,
            cover: None,
            duration: None,
            track_number: None,
            disc_number: None,
            label: None,
            file_path: None,
            references: Vec::new(),
        }
    }

    #[test]
    fn transpose_metadata_from_source_replaces_noisy_artist_name() {
        // e.g. SoundCloud's noisy artist name vs. Spotify's clean one
        let mut self_track = track("Some Song", vec![artist("Artist A (Official)")]);
        let other_track = track("Some Song", vec![artist("Artist Alpha")]);

        self_track.transpose_metadata_from_source(&other_track);

        assert_eq!(self_track.artists.len(), 1);
        assert_eq!(self_track.artists[0].name, "Artist Alpha");
    }

    #[test]
    fn transpose_metadata_cautious_keeps_noisy_artist_name_when_not_similar() {
        let mut self_track = track("Some Song", vec![artist("Artist A (Official)")]);
        let other_track = track("Some Song", vec![artist("Artist Alpha")]);

        self_track.transpose_metadata(&other_track);

        assert_eq!(self_track.artists.len(), 1);
        assert_eq!(self_track.artists[0].name, "Artist A (Official)");
    }

    #[test]
    fn transpose_metadata_from_source_replaces_title_and_metadata() {
        let mut self_track = track("Noisy Title", vec![artist("Artist A")]);
        let mut other_track = track("Clean Title", vec![artist("Artist A")]);
        other_track.genre = Some("Pop".to_string());
        other_track.label = Some("Some Label".to_string());

        self_track.transpose_metadata_from_source(&other_track);

        assert_eq!(self_track.title, "Clean Title");
        assert_eq!(self_track.genre, Some("Pop".to_string()));
        assert_eq!(self_track.label, Some("Some Label".to_string()));
    }

    #[test]
    fn compare_ignores_artist_order() {
        let t1 = track("Collab", vec![artist("Alpha"), artist("Beta")]);
        let t2 = track("Collab", vec![artist("Beta"), artist("Alpha")]);
        assert_eq!(t1.compare(&t2), 1.0);
    }

    #[test]
    fn compare_caps_score_on_version_conflict() {
        let orig = track("Midnight City", vec![artist("M83")]);
        let remix = track("Midnight City (Eric Prydz Remix)", vec![artist("M83")]);
        let live = track("Midnight City (Live)", vec![artist("M83")]);

        assert!(version_qualifiers_conflict(&orig.title, &remix.title));
        assert!(version_qualifiers_conflict(&orig.title, &live.title));
        assert!(orig.compare(&remix) <= 0.75);
        assert!(orig.compare(&live) <= 0.75);
    }

    #[test]
    fn literal_titles_do_not_trigger_version_conflict() {
        assert!(!version_qualifiers_conflict("Live Forever", "Live Forever"));
        assert!(!version_qualifiers_conflict("Cover Me", "Cover Me"));
        assert!(!version_qualifiers_conflict(
            "Bohemian Rhapsody",
            "Bohemian Rhapsody (Remastered 2011)"
        ));
    }

    #[test]
    fn compare_matches_dates_by_year_and_penalizes_large_gaps() {
        let mut t1 = track("Song", vec![artist("Artist")]);
        t1.date = Some("2023".to_string());
        let mut t2 = track("Song", vec![artist("Artist")]);
        t2.date = Some("2023-05-12".to_string());
        assert_eq!(t1.compare(&t2), 1.0);

        let mut t3 = track("Song", vec![artist("Artist")]);
        t3.date = Some("2010-01-01".to_string());
        assert!(t1.compare(&t3) < 0.9);
    }
}
