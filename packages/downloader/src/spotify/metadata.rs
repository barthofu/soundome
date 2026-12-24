//! Native Spotify catalogue provider backed by `librespot-metadata` (`spclient`).
//!
//! Reads playlists, tracks, albums, and artists over the live librespot session
//! instead of `https://api.spotify.com/v1/*`, avoiding the aggressive rate
//! limits applied to librespot's shared desktop `client_id` on the public Web
//! API.

use std::collections::HashSet;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use fetcher::spotify::webapi::SpotifyCatalogueProvider;
use librespot_core::{date::Date as SpDate, FileId, SpotifyId, SpotifyUri};
use librespot_metadata::{
    album::AlbumType as SpAlbumType, image::Images, Album as SpAlbum, Artist as SpArtist, Metadata,
    Playlist as SpPlaylist, Track as SpTrack,
};
use shared::{
    errors::Error,
    models::{
        Album, AlbumType, Artist, Platform, Playlist, PlaylistTrack, Reference, ReferenceType,
        Track, ISRC_PREFIX,
    },
    types::SoundomeResult,
};

use super::auth;

const SPOTIFY_IMAGE_CDN: &str = "https://i.scdn.co/image/";

pub struct LibrespotCatalogueProvider;

fn parse_spotify_id(id: &str, kind: &str) -> SoundomeResult<SpotifyId> {
    SpotifyId::from_base62(id)
        .map_err(|e| Error::Custom(format!("invalid Spotify {kind} id '{id}': {e:?}")))
}

fn spotify_ref(ref_type: ReferenceType, kind: &str, uri: &SpotifyUri) -> Reference {
    let id = uri.to_id().ok().filter(|s| !s.is_empty());
    let external_url = id
        .as_deref()
        .map(|id| format!("https://open.spotify.com/{kind}/{id}"));
    Reference {
        id: None,
        ref_type,
        platform: Platform::Spotify,
        external_id: id,
        external_url,
    }
}

fn best_image_url(primary: &Images, fallback: &Images) -> Option<String> {
    let images = if !primary.is_empty() {
        primary
    } else {
        fallback
    };
    images
        .iter()
        .max_by_key(|img| img.width.max(img.height))
        .and_then(|img| img.id.to_base16().ok())
        .filter(|hex| !hex.is_empty() && hex.chars().any(|c| c != '0'))
        .map(|hex| format!("{SPOTIFY_IMAGE_CDN}{hex}"))
}

fn playlist_cover_url(playlist: &SpPlaylist) -> Option<String> {
    if let Some(url) = playlist
        .attributes
        .picture_sizes
        .iter()
        .find_map(|p| (!p.url.is_empty()).then(|| p.url.clone()))
    {
        return Some(url);
    }

    if !playlist.attributes.picture.is_empty() {
        if let Ok(hex) = FileId::from_raw(&playlist.attributes.picture).to_base16() {
            if !hex.is_empty() && hex.chars().any(|c| c != '0') {
                return Some(format!("{SPOTIFY_IMAGE_CDN}{hex}"));
            }
        }
    }

    None
}

fn format_release_date(date: SpDate) -> Option<String> {
    let dt = date.as_utc();
    let year = dt.year();
    if year <= 0 {
        return None;
    }
    Some(format!("{:04}-{:02}-{:02}", year, dt.month() as u8, dt.day()))
}

fn map_added_at(date: SpDate) -> Option<DateTime<Utc>> {
    let ms = date.as_timestamp_ms();
    if ms <= 0 {
        return None;
    }
    DateTime::from_timestamp_millis(ms)
}

fn map_album_type(album_type: SpAlbumType) -> AlbumType {
    match album_type {
        SpAlbumType::ALBUM => AlbumType::Album,
        SpAlbumType::SINGLE => AlbumType::Single,
        SpAlbumType::COMPILATION => AlbumType::Compilation,
        SpAlbumType::EP => AlbumType::EP,
        _ => AlbumType::Unknown,
    }
}

fn map_artist(artist: &SpArtist) -> Artist {
    Artist {
        id: None,
        name: artist.name.clone(),
        icon: best_image_url(&artist.portraits, &artist.portrait_group),
        references: vec![spotify_ref(ReferenceType::Metadata, "artist", &artist.id)],
    }
}

fn map_album(album: &SpAlbum) -> Album {
    Album {
        id: None,
        title: album.name.clone(),
        artists: album.artists.iter().map(map_artist).collect(),
        album_type: map_album_type(album.album_type),
        cover: best_image_url(&album.covers, &album.cover_group),
        date: format_release_date(album.date),
        references: vec![spotify_ref(ReferenceType::Metadata, "album", &album.id)],
    }
}

fn map_track(track: &SpTrack, album_context: Option<&SpAlbum>, track_ref: ReferenceType) -> Track {
    let album = album_context.or_else(|| (!track.album.name.is_empty()).then_some(&track.album));
    let mut references = vec![spotify_ref(track_ref, "track", &track.id)];

    if let Some(ext) = track
        .external_ids
        .iter()
        .find(|e| e.external_type.eq_ignore_ascii_case("isrc"))
    {
        let normalized = ext.id.trim().replace('-', "").to_uppercase();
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

    let label = album.and_then(|a| (!a.label.is_empty()).then(|| a.label.clone()));

    Track {
        id: None,
        needs_validation: false,
        validation_reason: None,
        soundome_id: None,
        title: track.name.clone(),
        artists: track.artists.iter().map(map_artist).collect(),
        album: album.map(map_album),
        genre: None,
        duration: (track.duration > 0).then_some(track.duration / 1000),
        file_path: None,
        track_number: (track.number > 0).then_some(track.number),
        disc_number: (track.disc_number > 0).then_some(track.disc_number),
        label,
        date: album.and_then(|a| format_release_date(a.date)),
        cover: album.and_then(|a| best_image_url(&a.covers, &a.cover_group)),
        references,
    }
}

#[async_trait]
impl SpotifyCatalogueProvider for LibrespotCatalogueProvider {
    async fn get_track(&self, id: &str, track_ref: ReferenceType) -> SoundomeResult<Track> {
        let sid = parse_spotify_id(id, "track")?;
        let session = auth::session().await?;
        let track = SpTrack::get(&session, &SpotifyUri::Track { id: sid })
            .await
            .map_err(|e| Error::Custom(format!("Spotify spclient track '{id}' failed: {e}")))?;
        Ok(map_track(&track, None, track_ref))
    }

    async fn get_playlist(&self, id: &str, source_url: &str) -> SoundomeResult<Playlist> {
        let sid = parse_spotify_id(id, "playlist")?;
        let session = auth::session().await?;
        let playlist = SpPlaylist::get(
            &session,
            &SpotifyUri::Playlist {
                user: None,
                id: sid,
            },
        )
        .await
        .map_err(|e| Error::Custom(format!("Spotify spclient playlist '{id}' failed: {e}")))?;

        let owner = match &playlist.id {
            SpotifyUri::Playlist {
                user: Some(user), ..
            } if !user.is_empty() => Some(user.clone()),
            _ => None,
        };

        Ok(Playlist {
            id: None,
            name: playlist.name().to_string(),
            source: Platform::Spotify,
            owner,
            source_url: Some(source_url.to_string()),
            cover: playlist_cover_url(&playlist),
        })
    }

    async fn get_playlist_tracks(
        &self,
        id: &str,
        track_ref: ReferenceType,
    ) -> SoundomeResult<Vec<PlaylistTrack>> {
        let sid = parse_spotify_id(id, "playlist")?;
        let session = auth::session().await?;
        let playlist = SpPlaylist::get(
            &session,
            &SpotifyUri::Playlist {
                user: None,
                id: sid,
            },
        )
        .await
        .map_err(|e| Error::Custom(format!("Spotify spclient playlist '{id}' failed: {e}")))?;

        let mut out = Vec::with_capacity(playlist.contents.items.len());
        for (pos, item) in playlist.contents.items.iter().enumerate() {
            if !matches!(item.id, SpotifyUri::Track { .. }) {
                continue;
            }
            match SpTrack::get(&session, &item.id).await {
                Ok(track) => {
                    out.push(PlaylistTrack {
                        // Spotify never exposes a lossless original.
                        original_available: Some(false),
                        id: None,
                        track: map_track(&track, None, track_ref.clone()),
                        added_at: map_added_at(item.attributes.timestamp),
                        position: Some(pos as u32),
                    });
                }
                Err(e) => {
                    tracing::warn!(
                        "Spotify spclient track metadata failed in playlist '{id}' at pos {pos}: {e}"
                    );
                }
            }
        }

        Ok(out)
    }

    async fn get_artist(&self, id: &str) -> SoundomeResult<Artist> {
        let sid = parse_spotify_id(id, "artist")?;
        let session = auth::session().await?;
        let artist = SpArtist::get(&session, &SpotifyUri::Artist { id: sid })
            .await
            .map_err(|e| Error::Custom(format!("Spotify spclient artist '{id}' failed: {e}")))?;
        Ok(map_artist(&artist))
    }

    async fn get_artist_tracks(
        &self,
        id: &str,
        track_ref: ReferenceType,
    ) -> SoundomeResult<Vec<Track>> {
        let sid = parse_spotify_id(id, "artist")?;
        let session = auth::session().await?;
        let artist = SpArtist::get(&session, &SpotifyUri::Artist { id: sid })
            .await
            .map_err(|e| Error::Custom(format!("Spotify spclient artist '{id}' failed: {e}")))?;

        let mut seen_albums: HashSet<SpotifyUri> = HashSet::new();
        let mut album_uris: Vec<SpotifyUri> = Vec::new();
        for group in artist.albums.iter().chain(artist.singles.iter()) {
            if let Some(uri) = group.first() {
                if seen_albums.insert(uri.clone()) {
                    album_uris.push(uri.clone());
                }
            }
        }

        let mut out = Vec::new();
        for album_uri in album_uris {
            let album = match SpAlbum::get(&session, &album_uri).await {
                Ok(album) => album,
                Err(e) => {
                    tracing::warn!(
                        "Spotify spclient album metadata failed for artist '{id}': {e}"
                    );
                    continue;
                }
            };

            for track_uri in album.tracks() {
                if !matches!(track_uri, SpotifyUri::Track { .. }) {
                    continue;
                }
                match SpTrack::get(&session, track_uri).await {
                    Ok(track) => out.push(map_track(&track, Some(&album), track_ref.clone())),
                    Err(e) => {
                        tracing::warn!(
                            "Spotify spclient track metadata failed for artist '{id}': {e}"
                        );
                    }
                }
            }
        }

        Ok(out)
    }

    async fn get_album(&self, id: &str) -> SoundomeResult<Album> {
        let sid = parse_spotify_id(id, "album")?;
        let session = auth::session().await?;
        let album = SpAlbum::get(&session, &SpotifyUri::Album { id: sid })
            .await
            .map_err(|e| Error::Custom(format!("Spotify spclient album '{id}' failed: {e}")))?;
        Ok(map_album(&album))
    }

    async fn get_album_tracks(
        &self,
        id: &str,
        track_ref: ReferenceType,
    ) -> SoundomeResult<Vec<Track>> {
        let sid = parse_spotify_id(id, "album")?;
        let session = auth::session().await?;
        let album = SpAlbum::get(&session, &SpotifyUri::Album { id: sid })
            .await
            .map_err(|e| Error::Custom(format!("Spotify spclient album '{id}' failed: {e}")))?;

        let mut out = Vec::new();
        for track_uri in album.tracks() {
            if !matches!(track_uri, SpotifyUri::Track { .. }) {
                continue;
            }
            match SpTrack::get(&session, track_uri).await {
                Ok(track) => out.push(map_track(&track, Some(&album), track_ref.clone())),
                Err(e) => {
                    tracing::warn!("Spotify spclient track metadata failed in album '{id}': {e}");
                }
            }
        }

        Ok(out)
    }
}
