//! Synchronized lyrics client backed by LRCLIB (`https://lrclib.net`).
//!
//! Uses `shared::http::HttpClientBuilder` so requests honor Soundome's proxy
//! configuration.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use shared::{errors::Error, http::HttpClientBuilder, models::Track, types::SoundomeResult};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrclibResponse {
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
    instrumental: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct LyricsResult {
    pub synced: Option<String>,
    pub plain: Option<String>,
    pub instrumental: bool,
}

/// Fetch lyrics for `track` from LRCLIB. Returns `Ok(None)` when LRCLIB has no
/// entry for the track (HTTP 404).
pub async fn fetch_lyrics(track: &Track) -> SoundomeResult<Option<LyricsResult>> {
    let artist = track
        .artists
        .first()
        .map(|a| a.name.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or_default();
    let title = track.title.trim();
    if artist.is_empty() || title.is_empty() {
        return Ok(None);
    }

    let client = HttpClientBuilder::get_reqwest_client_builder()?
        .timeout(Duration::from_secs(10))
        .user_agent("Soundome/0.3 (https://github.com/barthofu/soundome)")
        .build()
        .map_err(|e| Error::Network(e.to_string()))?;

    let mut params: Vec<(&str, String)> = vec![
        ("artist_name", artist.to_string()),
        ("track_name", title.to_string()),
    ];
    if let Some(album) = track
        .album
        .as_ref()
        .map(|a| a.title.trim())
        .filter(|s| !s.is_empty())
    {
        params.push(("album_name", album.to_string()));
    }
    if let Some(dur) = track.duration.filter(|&d| d > 0) {
        params.push(("duration", dur.to_string()));
    }

    let resp = client
        .get("https://lrclib.net/api/get")
        .query(&params)
        .send()
        .await
        .map_err(|e| Error::Http("lrclib".to_string(), e.to_string()))?;

    if resp.status().as_u16() == 404 {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(Error::Http(
            "lrclib".to_string(),
            format!("status {}", resp.status()),
        ));
    }

    let body: LrclibResponse = resp
        .json()
        .await
        .map_err(|e| Error::Http("lrclib".to_string(), e.to_string()))?;

    let synced = body.synced_lyrics.filter(|s| !s.trim().is_empty());
    let plain = body.plain_lyrics.filter(|s| !s.trim().is_empty());
    let instrumental = body.instrumental.unwrap_or(false);

    if synced.is_none() && plain.is_none() && !instrumental {
        return Ok(None);
    }

    Ok(Some(LyricsResult {
        synced,
        plain,
        instrumental,
    }))
}

/// Write a `.lrc` sidecar file next to `audio_path` if one does not already
/// exist. Returns `Ok(Some(lrc_path))` when written, `Ok(None)` if skipped.
pub fn write_lrc_sidecar(audio_path: &Path, lrc_content: &str) -> SoundomeResult<Option<PathBuf>> {
    let trimmed = lrc_content.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let lrc_path = audio_path.with_extension("lrc");
    if lrc_path.exists() {
        return Ok(None);
    }
    std::fs::write(&lrc_path, format!("{trimmed}\n"))?;
    Ok(Some(lrc_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_empty_lrc_content() {
        let p = Path::new("/tmp/nonexistent-soundome-test.flac");
        assert!(write_lrc_sidecar(p, "   \n  ").unwrap().is_none());
    }
}
