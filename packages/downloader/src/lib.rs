pub mod cooldown;
pub mod deemix;
pub mod slskd;
pub mod soundcloud;
pub mod spotify;
mod utils;

pub use utils::ytdlp::{probe_available_quality, AvailableQuality};
pub mod youtube;
pub mod youtube_music;

use async_trait::async_trait;
use serde::Serialize;
use shared::{
    errors::Error,
    models::{Platform, Reference, ReferenceType, Track},
    types::SoundomeResult,
};
use std::path::PathBuf;
use std::time::Duration;

// this is the trait that all downloaders must implement
#[async_trait]
pub trait Provider {
    /// Search the best matching download url for the given track
    async fn search(&self, track: &Track) -> SoundomeResult<Reference>;

    /// Download the track from the given url at the given base directory
    async fn download(
        &mut self,
        url: &str,
        file_name: &str,
        base_library_dir: PathBuf,
    ) -> SoundomeResult<PathBuf>;

    /// Check if the given url is a valid url for the provider
    fn is_valid_url(url: &str) -> bool;
}

pub trait Matcher {
    /// Match the search results with the source track
    fn match_results(&self, search_results: Vec<Track>, source_track: Track) -> Option<Track>;
}

// ==============================
// Exposed functions
// ==============================

pub async fn search(track: &Track) -> SoundomeResult<Reference> {
    // providers
    let youtube = youtube::Youtube::new();
    let youtube_music = youtube_music::YoutubeMusic::new();

    let source = track.get_source();
    let source = source
        .as_ref()
        .ok_or(Error::Custom("track source not defined".to_string()))?;

    match source.platform {
        Platform::Spotify => {
            let dl_cfg = &config::Config::get().downloader;
            if spotify::is_direct_audio_enabled()
                && spotify::auth::is_connected()
                && spotify::is_audio_available()
            {
                let sp = spotify::Spotify;
                match sp.search(track).await {
                    Ok(reference) => return Ok(reference),
                    Err(e) => tracing::warn!(
                        "Spotify audio lookup failed for '{}': {}",
                        track.display(),
                        e
                    ),
                }
            }

            if !dl_cfg.allow_youtube_for_spotify {
                return Err(Error::Custom(format!(
                    "Spotify direct audio is disabled or unavailable, so '{}' cannot be \
                     downloaded from Spotify. Connect it in Tools, then Providers, or enable \
                     downloader.allow_youtube_for_spotify to match it on YouTube instead.",
                    track.display()
                )));
            }

            // we first try to search on youtube music
            match youtube_music.search(track).await {
                Ok(reference) => Ok(reference),
                Err(e) => {
                    // if it fails, we fallback to youtube
                    tracing::warn!(
                        "YouTube Music search failed for '{}', falling back to YouTube: {}",
                        track.display(),
                        e
                    );
                    youtube.search(track).await
                }
            }
        }
        Platform::Youtube => Ok(Reference {
            id: None,
            ref_type: shared::models::ReferenceType::Provider,
            platform: Platform::Youtube,
            external_id: source.external_id.clone(),
            external_url: source.external_url.clone(),
        }),
        Platform::YoutubeMusic => Ok(Reference {
            id: None,
            ref_type: shared::models::ReferenceType::Provider,
            platform: Platform::YoutubeMusic,
            external_id: source.external_id.clone(),
            external_url: source.external_url.clone(),
        }),
        Platform::SoundCloud => Ok(Reference {
            id: None,
            ref_type: shared::models::ReferenceType::Provider,
            platform: Platform::SoundCloud,
            external_id: source.external_id.clone(),
            external_url: source.external_url.clone(),
        }),
        Platform::Soulseek => {
            let s = slskd::Slskd::new();
            s.search(track).await
        }
        Platform::Deemix => {
            let d = deemix::Deemix::new();
            d.search(track).await
        }
        _ => Err(Error::Unknown),
    }
}

/// Snapshot of a download provider's availability and cooldown state.
#[derive(Debug, Clone, Serialize)]
pub struct ProviderStatus {
    pub id: String,
    pub platform: Platform,
    pub enabled: bool,
    pub configured: bool,
    pub priority: usize,
    pub cooldown_remaining_secs: Option<u64>,
}

fn normalize_provider_platform(name: &str) -> Option<Platform> {
    match name.trim().to_lowercase().replace('_', "").as_str() {
        "slskd" | "soulseek" => Some(Platform::Soulseek),
        "deemix" | "deezer" => Some(Platform::Deemix),
        "spotify" => Some(Platform::Spotify),
        "youtubemusic" => Some(Platform::YoutubeMusic),
        "youtube" => Some(Platform::Youtube),
        "soundcloud" => Some(Platform::SoundCloud),
        _ => None,
    }
}

fn is_provider_enabled_and_configured(platform: &Platform) -> (bool, bool) {
    let dl_cfg = &config::Config::get().downloader;
    match platform {
        Platform::Soulseek => (dl_cfg.slskd.enabled, slskd::Slskd::is_configured()),
        Platform::Deemix => (dl_cfg.deemix.enabled, deemix::Deemix::is_configured()),
        Platform::Spotify => {
            let enabled = spotify::is_direct_audio_enabled();
            (
                enabled,
                enabled && spotify::auth::is_connected() && spotify::is_audio_available(),
            )
        }
        Platform::YoutubeMusic | Platform::Youtube => (true, true),
        Platform::SoundCloud => (true, true),
        _ => (false, false),
    }
}

/// Return the ordered list of configured download providers and their cooldowns.
pub fn provider_status() -> Vec<ProviderStatus> {
    let dl_cfg = &config::Config::get().downloader;
    dl_cfg
        .provider_order
        .iter()
        .enumerate()
        .filter_map(|(idx, raw)| {
            let platform = normalize_provider_platform(raw)?;
            let (enabled, configured) = is_provider_enabled_and_configured(&platform);
            Some(ProviderStatus {
                id: raw.clone(),
                cooldown_remaining_secs: cooldown::remaining_secs(&platform),
                platform,
                enabled,
                configured,
                priority: idx,
            })
        })
        .collect()
}

/// Test connectivity for a specific download provider.
pub async fn test_provider(platform: Platform) -> SoundomeResult<String> {
    match platform {
        Platform::Soulseek => slskd::Slskd::test_connection().await,
        Platform::Deemix => deemix::Deemix::test_connection().await,
        Platform::Spotify => {
            if spotify::auth::is_connected() && spotify::is_audio_available() {
                Ok("Spotify librespot session is connected".to_string())
            } else {
                Err(Error::ProviderUnavailable("Spotify audio".to_string()))
            }
        }
        Platform::Youtube | Platform::YoutubeMusic => {
            let ytdlp_path = shared::ytdlp_binary::path();
            Ok(format!("yt-dlp binary configured at {ytdlp_path}"))
        }
        Platform::SoundCloud => {
            let ytdlp_path = shared::ytdlp_binary::path();
            Ok(format!("SoundCloud uses yt-dlp at {ytdlp_path}"))
        }
        other => Err(Error::ProviderUnavailable(other.to_string())),
    }
}

fn record_busy_if_needed(platform: &Platform, err: &Error) {
    if let Error::ProviderBusy {
        retry_after_secs,
        reason,
        ..
    } = err
    {
        let secs = if *retry_after_secs > 0 {
            *retry_after_secs
        } else {
            config::Config::get().downloader.provider_cooldown_secs
        };
        tracing::warn!(
            "Placing provider {:?} in cooldown for {}s: {}",
            platform,
            secs,
            reason
        );
        cooldown::mark_busy(platform, Duration::from_secs(secs));
    }
}

/// Search and download a track using `downloader.provider_order` with automatic
/// fallback and cooldown handling (`Error::ProviderBusy`).
///
/// Updates `track.references` with the winning `ReferenceType::Provider` on success.
pub async fn resolve_and_download(
    track: &mut Track,
    file_name: &str,
    output_dir: PathBuf,
) -> SoundomeResult<PathBuf> {
    let source_ref = track
        .get_source()
        .ok_or_else(|| Error::Custom("track source not defined".to_string()))?;

    let dl_cfg = &config::Config::get().downloader;

    // Build candidate provider list in priority order.
    let mut candidates: Vec<Platform> = Vec::new();
    match source_ref.platform {
        Platform::Spotify => {
            for raw in &dl_cfg.provider_order {
                let Some(p) = normalize_provider_platform(raw) else {
                    continue;
                };
                if matches!(p, Platform::Youtube | Platform::YoutubeMusic)
                    && !dl_cfg.allow_youtube_for_spotify
                {
                    continue;
                }
                let (_, configured) = is_provider_enabled_and_configured(&p);
                if configured && !candidates.contains(&p) {
                    candidates.push(p);
                }
            }
        }
        Platform::Youtube | Platform::YoutubeMusic | Platform::SoundCloud => {
            // For direct-audio sources, try higher-priority external providers (slskd/deemix)
            // first only if explicitly enabled & ranked above the direct source platform.
            for raw in &dl_cfg.provider_order {
                match normalize_provider_platform(raw) {
                    Some(Platform::Soulseek) if slskd::Slskd::is_configured() => {
                        candidates.push(Platform::Soulseek);
                    }
                    Some(Platform::Deemix) if deemix::Deemix::is_configured() => {
                        candidates.push(Platform::Deemix);
                    }
                    Some(ref p) if p == &source_ref.platform => break,
                    _ => {}
                }
            }
            if !candidates.contains(&source_ref.platform) {
                candidates.push(source_ref.platform.clone());
            }
        }
        Platform::Deemix => {
            if deemix::Deemix::is_configured() {
                candidates.push(Platform::Deemix);
            }
        }
        _ => return Err(Error::Unknown),
    }

    if candidates.is_empty() {
        return Err(Error::ProviderUnavailable(format!(
            "No download provider available for {:?}",
            source_ref.platform
        )));
    }

    let mut errors: Vec<String> = Vec::new();

    for platform in candidates {
        if let Some(rem) = cooldown::remaining_secs(&platform) {
            let msg = format!("{:?} in cooldown ({rem}s remaining)", platform);
            tracing::info!("Skipping {:?} for '{}': {}", platform, track.display(), msg);
            errors.push(msg);
            continue;
        }

        let provider_ref = match platform {
            Platform::Soulseek => slskd::Slskd::new().search(track).await,
            Platform::Deemix => deemix::Deemix::new().search(track).await,
            Platform::Spotify => spotify::Spotify.search(track).await,
            Platform::YoutubeMusic => youtube_music::YoutubeMusic::new().search(track).await,
            Platform::Youtube => youtube::Youtube::new().search(track).await,
            Platform::SoundCloud => Ok(Reference {
                id: None,
                ref_type: ReferenceType::Provider,
                platform: Platform::SoundCloud,
                external_id: source_ref.external_id.clone(),
                external_url: source_ref.external_url.clone(),
            }),
            _ => continue,
        };

        let provider_ref = match provider_ref {
            Ok(r) => r,
            Err(e) => {
                record_busy_if_needed(&platform, &e);
                tracing::warn!(
                    "Provider {:?} search failed for '{}': {}",
                    platform,
                    track.display(),
                    e
                );
                errors.push(format!("{:?}: {}", platform, e));
                continue;
            }
        };

        let effective_source = if source_ref.platform == Platform::SoundCloud
            && provider_ref.platform != Platform::SoundCloud
        {
            &source_ref
        } else {
            &source_ref
        };

        match download(
            effective_source,
            &provider_ref,
            file_name,
            output_dir.clone(),
        )
        .await
        {
            Ok(path) => {
                track
                    .references
                    .retain(|r| r.ref_type != ReferenceType::Provider);
                track.references.push(provider_ref);
                return Ok(path);
            }
            Err(Error::SoundCloudDrmProtected(msg)) if platform == Platform::SoundCloud => {
                return Err(Error::SoundCloudDrmProtected(msg));
            }
            Err(e) => {
                record_busy_if_needed(&platform, &e);
                tracing::warn!(
                    "Provider {:?} download failed for '{}': {}",
                    platform,
                    track.display(),
                    e
                );
                errors.push(format!("{:?}: {}", platform, e));
            }
        }
    }

    Err(Error::TrackDownloadFailed(format!(
        "All providers failed for '{}': {}",
        track.display(),
        errors.join("; ")
    )))
}

/// Search and download a track using an explicit ordered list of provider names
/// (used by background quality upgrades).
pub async fn resolve_and_download_with_providers(
    track: &mut Track,
    file_name: &str,
    output_dir: PathBuf,
    provider_names: &[String],
) -> SoundomeResult<PathBuf> {
    let source_ref = track
        .get_source()
        .ok_or_else(|| Error::Custom("track source not defined".to_string()))?;

    let mut errors: Vec<String> = Vec::new();
    for raw in provider_names {
        let Some(platform) = normalize_provider_platform(raw) else {
            continue;
        };
        let (_, configured) = is_provider_enabled_and_configured(&platform);
        if !configured {
            continue;
        }
        if let Some(rem) = cooldown::remaining_secs(&platform) {
            errors.push(format!("{:?} in cooldown ({rem}s remaining)", platform));
            continue;
        }

        let provider_ref = match platform {
            Platform::Soulseek => slskd::Slskd::new().search(track).await,
            Platform::Deemix => deemix::Deemix::new().search(track).await,
            Platform::Spotify => spotify::Spotify.search(track).await,
            Platform::YoutubeMusic => youtube_music::YoutubeMusic::new().search(track).await,
            Platform::Youtube => youtube::Youtube::new().search(track).await,
            _ => continue,
        };

        let provider_ref = match provider_ref {
            Ok(r) => r,
            Err(e) => {
                record_busy_if_needed(&platform, &e);
                errors.push(format!("{:?}: {}", platform, e));
                continue;
            }
        };

        match download(&source_ref, &provider_ref, file_name, output_dir.clone()).await {
            Ok(path) => {
                track
                    .references
                    .retain(|r| r.ref_type != ReferenceType::Provider);
                track.references.push(provider_ref);
                return Ok(path);
            }
            Err(e) => {
                record_busy_if_needed(&platform, &e);
                errors.push(format!("{:?}: {}", platform, e));
            }
        }
    }

    Err(Error::TrackDownloadFailed(format!(
        "No upgrade provider succeeded for '{}': {}",
        track.display(),
        errors.join("; ")
    )))
}

/// Result of an album-level grab from a bulk-capable provider (`slskd` or `deemix`).
#[derive(Debug, Clone)]
pub struct AlbumGrabResult {
    pub provider: Platform,
    pub files: Vec<PathBuf>,
}

/// Try downloading a full album release in one shot via configured album-capable
/// providers (`slskd`, `deemix`) in `downloader.provider_order`.
/// Returns `Ok(None)` when no album release was grabbed (caller falls back to
/// track-by-track downloads).
pub async fn try_album_grab(
    album_artist: &str,
    album_title: &str,
    expected_count: usize,
    staging_dir: PathBuf,
) -> SoundomeResult<Option<AlbumGrabResult>> {
    let dl_cfg = &config::Config::get().downloader;
    for raw in &dl_cfg.provider_order {
        let Some(platform) = normalize_provider_platform(raw) else {
            continue;
        };
        if cooldown::is_busy(&platform) {
            continue;
        }
        match platform {
            Platform::Soulseek if slskd::Slskd::is_configured() => {
                match slskd::Slskd::grab_album(
                    album_artist,
                    album_title,
                    expected_count,
                    &staging_dir,
                )
                .await
                {
                    Ok(Some(files)) => {
                        return Ok(Some(AlbumGrabResult {
                            provider: Platform::Soulseek,
                            files,
                        }));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        record_busy_if_needed(&Platform::Soulseek, &e);
                        tracing::warn!("slskd album grab failed for '{}': {}", album_title, e);
                    }
                }
            }
            Platform::Deemix if deemix::Deemix::is_configured() => {
                match deemix::Deemix::grab_album(album_artist, album_title, &staging_dir).await {
                    Ok(Some(files)) => {
                        return Ok(Some(AlbumGrabResult {
                            provider: Platform::Deemix,
                            files,
                        }));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        record_busy_if_needed(&Platform::Deemix, &e);
                        tracing::warn!("deemix album grab failed for '{}': {}", album_title, e);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(None)
}

/// Search YouTube Music then YouTube for a matching audio source, bypassing
/// direct Spotify audio (used as a runtime fallback when `librespot` fails, e.g. librespot#1649).
pub async fn search_youtube_fallback(track: &Track) -> SoundomeResult<Reference> {
    let youtube = youtube::Youtube::new();
    let youtube_music = youtube_music::YoutubeMusic::new();
    match youtube_music.search(track).await {
        Ok(reference) => Ok(reference),
        Err(e) => {
            tracing::warn!(
                "YouTube Music fallback search failed for '{}', falling back to YouTube: {}",
                track.display(),
                e
            );
            youtube.search(track).await
        }
    }
}

pub async fn download(
    source: &Reference,
    provider: &Reference,
    track_title: &str,
    output_dir: PathBuf,
) -> SoundomeResult<PathBuf> {
    if source.ref_type != ReferenceType::Source {
        return Err(Error::Custom(
            "source reference type must be Source".to_string(),
        ));
    }

    if provider.ref_type != ReferenceType::Provider {
        return Err(Error::Custom(
            "provider reference type must be Provider".to_string(),
        ));
    }

    let url = provider
        .external_url
        .clone()
        .ok_or(Error::Custom("track source url not defined".to_string()))?;

    match source.platform {
        Platform::Spotify => match provider.platform {
            Platform::Soulseek => {
                let mut s = slskd::Slskd::new();
                s.download(&url, track_title, output_dir).await
            }
            Platform::Deemix => {
                let mut d = deemix::Deemix::new();
                d.download(&url, track_title, output_dir).await
            }
            Platform::Spotify => {
                let mut sp = spotify::Spotify;
                sp.download(&url, track_title, output_dir).await
            }
            Platform::YoutubeMusic => {
                let mut youtube_music = youtube_music::YoutubeMusic::new();
                youtube_music.download(&url, track_title, output_dir).await
            }
            _ => {
                let mut youtube = youtube::Youtube::new();
                youtube.download(&url, track_title, output_dir).await
            }
        },
        Platform::Youtube => match provider.platform {
            Platform::Soulseek => {
                let mut s = slskd::Slskd::new();
                s.download(&url, track_title, output_dir).await
            }
            Platform::Deemix => {
                let mut d = deemix::Deemix::new();
                d.download(&url, track_title, output_dir).await
            }
            _ => {
                let mut youtube = youtube::Youtube::new();
                youtube.download(&url, track_title, output_dir).await
            }
        },
        Platform::YoutubeMusic => match provider.platform {
            Platform::Soulseek => {
                let mut s = slskd::Slskd::new();
                s.download(&url, track_title, output_dir).await
            }
            Platform::Deemix => {
                let mut d = deemix::Deemix::new();
                d.download(&url, track_title, output_dir).await
            }
            _ => {
                let mut youtube_music = youtube_music::YoutubeMusic::new();
                youtube_music.download(&url, track_title, output_dir).await
            }
        },
        Platform::SoundCloud => {
            // DRM fallback: if the provider resolved to YouTube/YTMusic/Soulseek/Deemix, use that downloader.
            match provider.platform {
                Platform::Soulseek => {
                    let mut s = slskd::Slskd::new();
                    s.download(&url, track_title, output_dir).await
                }
                Platform::Deemix => {
                    let mut d = deemix::Deemix::new();
                    d.download(&url, track_title, output_dir).await
                }
                Platform::Youtube => {
                    let mut youtube = youtube::Youtube::new();
                    youtube.download(&url, track_title, output_dir).await
                }
                Platform::YoutubeMusic => {
                    let mut youtube_music = youtube_music::YoutubeMusic::new();
                    youtube_music.download(&url, track_title, output_dir).await
                }
                _ => {
                    let mut soundcloud = soundcloud::SoundCloud::new().await?;
                    soundcloud.download(&url, track_title, output_dir).await
                }
            }
        }
        Platform::Soulseek => {
            let mut s = slskd::Slskd::new();
            s.download(&url, track_title, output_dir).await
        }
        Platform::Deemix => {
            let mut d = deemix::Deemix::new();
            d.download(&url, track_title, output_dir).await
        }
        _ => Err(Error::Unknown),
    }
}

/// Search YouTube Music and YouTube for all candidates matching the track.
/// Returns raw results without similarity filtering so the user can pick manually.
/// Results from YouTube Music are listed first.
pub async fn search_youtube_candidates(track: &Track) -> SoundomeResult<Vec<Track>> {
    let youtube = youtube::Youtube::new();
    let youtube_music = youtube_music::YoutubeMusic::new();

    let mut all: Vec<Track> = Vec::new();

    match youtube_music.search_all(track).await {
        Ok(results) => all.extend(results),
        Err(e) => tracing::warn!("YouTube Music candidate search failed: {}", e),
    }

    match youtube.search_all(track).await {
        Ok(results) => all.extend(results),
        Err(e) => tracing::warn!("YouTube candidate search failed: {}", e),
    }

    Ok(all)
}
