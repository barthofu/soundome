use std::collections::HashMap;

use domain::ports::repositories::{Page, PlaylistFilterOptions, PlaylistQuery, PlaylistRepository};

use diesel::prelude::*;
use diesel::{ExpressionMethods, OptionalExtension, QueryDsl, RunQueryDsl, SqliteConnection};
use shared::{
    models::{Playlist, PlaylistConsistencyIssue},
    types::SoundomeResult,
};

use crate::{
    entities::{
        AlbumEntity, ArtistEntity, NewPlaylistEntity, NewPlaylistTrackEntity, PlaylistEntity,
        TrackEntity, TrackRefEntity,
    },
    mappers::map_error,
    schema,
};

#[derive(Default)]
pub struct DieselPlaylistRepository {}

impl DieselPlaylistRepository {
    pub fn new() -> Self {
        Self {}
    }
}

impl PlaylistRepository for DieselPlaylistRepository {
    fn get_all(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<Playlist>> {
        let entities = schema::playlist::table
            .order((
                schema::playlist::source.asc(),
                schema::playlist::owner.asc(),
                schema::playlist::name.asc(),
                schema::playlist::id.asc(),
            ))
            .load::<PlaylistEntity>(conn)
            .map_err(map_error)?;
        Ok(entities
            .into_iter()
            .map(PlaylistEntity::convert_to_domain)
            .collect())
    }

    fn get_by_id(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<Playlist> {
        let entity = schema::playlist::table
            .filter(schema::playlist::id.eq(id))
            .first::<PlaylistEntity>(conn)
            .map_err(map_error)?;
        Ok(PlaylistEntity::convert_to_domain(entity))
    }

    fn get_by_source_url(
        &self,
        conn: &mut SqliteConnection,
        url: &str,
    ) -> SoundomeResult<Option<Playlist>> {
        let entity = schema::playlist::table
            .filter(schema::playlist::source_url.eq(url))
            .first::<PlaylistEntity>(conn)
            .optional()
            .map_err(map_error)?;
        Ok(entity.map(PlaylistEntity::convert_to_domain))
    }

    fn create(&self, conn: &mut SqliteConnection, playlist: &Playlist) -> SoundomeResult<Playlist> {
        let new_entity = NewPlaylistEntity::convert_from_domain(playlist);
        diesel::insert_into(schema::playlist::table)
            .values(&new_entity)
            .execute(conn)
            .map_err(map_error)?;
        let created = schema::playlist::table
            .order(schema::playlist::id.desc())
            .first::<PlaylistEntity>(conn)
            .map_err(map_error)?;
        Ok(PlaylistEntity::convert_to_domain(created))
    }

    fn update_sync_metadata(
        &self,
        conn: &mut SqliteConnection,
        id: i32,
        name: &str,
        owner: Option<&str>,
        cover: Option<&str>,
    ) -> SoundomeResult<()> {
        diesel::update(schema::playlist::table.filter(schema::playlist::id.eq(id)))
            .set((
                schema::playlist::last_sync.eq(Some(chrono::Utc::now().naive_utc())),
                schema::playlist::name.eq(name),
                schema::playlist::owner.eq(owner),
                schema::playlist::cover.eq(cover),
            ))
            .execute(conn)
            .map_err(map_error)?;
        Ok(())
    }

    fn add_track(
        &self,
        conn: &mut SqliteConnection,
        playlist_id: i32,
        track_id: i32,
        position: Option<i32>,
    ) -> SoundomeResult<()> {
        let entity = NewPlaylistTrackEntity {
            track_id,
            playlist_id,
            position,
        };
        diesel::insert_or_ignore_into(schema::playlist_tracks::table)
            .values(&entity)
            .execute(conn)
            .map_err(map_error)?;
        Ok(())
    }

    fn get_tracks(
        &self,
        conn: &mut SqliteConnection,
        playlist_id: i32,
    ) -> SoundomeResult<Vec<shared::models::Track>> {
        // Load track entities joined via the junction table, ordered by position.
        let track_entities: Vec<TrackEntity> = schema::playlist_tracks::table
            .inner_join(
                schema::track::table.on(schema::playlist_tracks::track_id.eq(schema::track::id)),
            )
            .filter(schema::playlist_tracks::playlist_id.eq(playlist_id))
            .order(schema::playlist_tracks::position.asc())
            .select(schema::track::all_columns)
            .load(conn)
            .map_err(|e| {
                shared::errors::Error::Database(format!(
                    "Failed to load tracks for playlist {}: {}",
                    playlist_id, e
                ))
            })?;

        let mut result = Vec::with_capacity(track_entities.len());
        for track in track_entities {
            let album = if let Some(album_id) = track.album_id {
                schema::album::table
                    .filter(schema::album::id.eq(album_id))
                    .first::<AlbumEntity>(conn)
                    .ok()
            } else {
                None
            };

            let artists: Vec<ArtistEntity> = schema::artist_tracks::table
                .inner_join(
                    schema::artist::table
                        .on(schema::artist_tracks::artist_id.eq(schema::artist::id)),
                )
                .filter(schema::artist_tracks::track_id.eq(track.id))
                .select(schema::artist::all_columns)
                .load(conn)
                .map_err(|e| {
                    shared::errors::Error::Database(format!(
                        "Failed to load artists for track {}: {}",
                        track.id, e
                    ))
                })?;

            let references: Vec<TrackRefEntity> = schema::track_ref::table
                .filter(schema::track_ref::track_id.eq(track.id))
                .load(conn)
                .map_err(|e| {
                    shared::errors::Error::Database(format!(
                        "Failed to load references for track {}: {}",
                        track.id, e
                    ))
                })?;

            result.push(TrackEntity::convert_to_domain(
                track, album, artists, references,
            ));
        }

        Ok(result)
    }

    fn delete(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<()> {
        // Delete junction rows first, then the playlist row itself.
        diesel::delete(
            schema::playlist_tracks::table.filter(schema::playlist_tracks::playlist_id.eq(id)),
        )
        .execute(conn)
        .map_err(|e| {
            shared::errors::Error::Database(format!(
                "Failed to delete playlist tracks for playlist {}: {}",
                id, e
            ))
        })?;

        diesel::delete(schema::playlist::table.filter(schema::playlist::id.eq(id)))
            .execute(conn)
            .map_err(|e| {
                shared::errors::Error::Database(format!("Failed to delete playlist {}: {}", id, e))
            })?;

        Ok(())
    }

    fn count(&self, conn: &mut SqliteConnection) -> SoundomeResult<i64> {
        schema::playlist::table
            .count()
            .get_result(conn)
            .map_err(map_error)
    }

    fn get_page(
        &self,
        conn: &mut SqliteConnection,
        q: PlaylistQuery,
    ) -> SoundomeResult<Page<Playlist>> {
        let mut count_q = schema::playlist::table.into_boxed();
        if let Some(term) = &q.search {
            let like = format!("%{}%", term);
            count_q = count_q.filter(schema::playlist::name.like(like));
        }
        if let Some(source) = &q.source {
            count_q = count_q.filter(schema::playlist::source.eq(source));
        }
        if let Some(owner) = &q.owner {
            if owner == "__none__" {
                count_q = count_q.filter(
                    schema::playlist::owner
                        .is_null()
                        .or(schema::playlist::owner.eq("")),
                );
            } else {
                count_q = count_q.filter(schema::playlist::owner.eq(owner));
            }
        }
        let total: i64 = count_q.count().get_result(conn).map_err(map_error)?;

        let mut query = schema::playlist::table.into_boxed();
        if let Some(term) = &q.search {
            let like = format!("%{}%", term);
            query = query.filter(schema::playlist::name.like(like));
        }
        if let Some(source) = &q.source {
            query = query.filter(schema::playlist::source.eq(source));
        }
        if let Some(owner) = &q.owner {
            if owner == "__none__" {
                query = query.filter(
                    schema::playlist::owner
                        .is_null()
                        .or(schema::playlist::owner.eq("")),
                );
            } else {
                query = query.filter(schema::playlist::owner.eq(owner));
            }
        }
        let entities: Vec<PlaylistEntity> = query
            .order((
                schema::playlist::source.asc(),
                schema::playlist::owner.asc(),
                schema::playlist::name.asc(),
                schema::playlist::id.asc(),
            ))
            .limit(q.limit)
            .offset(q.offset)
            .load(conn)
            .map_err(map_error)?;

        let items = entities
            .into_iter()
            .map(PlaylistEntity::convert_to_domain)
            .collect();
        Ok(Page { items, total })
    }

    fn get_filter_options(
        &self,
        conn: &mut SqliteConnection,
        source: Option<&str>,
    ) -> SoundomeResult<PlaylistFilterOptions> {
        let sources: Vec<String> = schema::playlist::table
            .select(schema::playlist::source)
            .distinct()
            .order(schema::playlist::source.asc())
            .load(conn)
            .map_err(map_error)?;

        let mut owners_q = schema::playlist::table.into_boxed();
        if let Some(src) = source {
            owners_q = owners_q.filter(schema::playlist::source.eq(src));
        }
        let raw_owners: Vec<Option<String>> = owners_q
            .select(schema::playlist::owner)
            .distinct()
            .order(schema::playlist::owner.asc())
            .load(conn)
            .map_err(map_error)?;

        let mut has_unknown_owner = false;
        let mut owners = Vec::new();
        for owner in raw_owners {
            match owner.as_deref().map(str::trim) {
                Some(s) if !s.is_empty() => owners.push(s.to_string()),
                _ => has_unknown_owner = true,
            }
        }
        owners.sort();
        owners.dedup();

        Ok(PlaylistFilterOptions {
            sources,
            owners,
            has_unknown_owner,
        })
    }

    fn find_position_issues(
        &self,
        conn: &mut SqliteConnection,
    ) -> SoundomeResult<Vec<PlaylistConsistencyIssue>> {
        let playlists: Vec<PlaylistEntity> = schema::playlist::table
            .order(schema::playlist::name.asc())
            .load(conn)
            .map_err(map_error)?;
        let mut issues = Vec::new();
        for playlist in playlists {
            let positions: Vec<Option<i32>> = schema::playlist_tracks::table
                .filter(schema::playlist_tracks::playlist_id.eq(playlist.id))
                .select(schema::playlist_tracks::position)
                .load(conn)
                .map_err(map_error)?;
            let missing_positions = positions
                .iter()
                .filter(|position| position.is_none())
                .count();
            let mut counts = HashMap::new();
            for position in positions.iter().flatten() {
                *counts.entry(*position).or_insert(0_usize) += 1;
            }
            let mut duplicate_positions: Vec<i32> = counts
                .into_iter()
                .filter_map(|(position, count)| (count > 1).then_some(position))
                .collect();
            duplicate_positions.sort_unstable();
            if missing_positions > 0 || !duplicate_positions.is_empty() {
                issues.push(PlaylistConsistencyIssue {
                    playlist_id: playlist.id,
                    playlist_name: playlist.name,
                    track_count: positions.len(),
                    missing_positions,
                    duplicate_positions,
                });
            }
        }
        Ok(issues)
    }

    fn renumber_positions(
        &self,
        conn: &mut SqliteConnection,
        playlist_id: i32,
    ) -> SoundomeResult<()> {
        let track_ids: Vec<i32> = schema::playlist_tracks::table
            .filter(schema::playlist_tracks::playlist_id.eq(playlist_id))
            .order((
                schema::playlist_tracks::position.asc(),
                schema::playlist_tracks::track_id.asc(),
            ))
            .select(schema::playlist_tracks::track_id)
            .load(conn)
            .map_err(map_error)?;
        for (position, track_id) in track_ids.into_iter().enumerate() {
            diesel::update(
                schema::playlist_tracks::table
                    .filter(schema::playlist_tracks::playlist_id.eq(playlist_id))
                    .filter(schema::playlist_tracks::track_id.eq(track_id)),
            )
            .set(schema::playlist_tracks::position.eq(position as i32))
            .execute(conn)
            .map_err(map_error)?;
        }
        Ok(())
    }
}
