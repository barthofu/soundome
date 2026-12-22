use std::sync::Arc;

use domain::ports::repositories::PlaylistQuery;
use domain::services::ServiceLayer;
use rocket::{delete, get, http::Status, post, serde::json::Json};
use rocket_okapi::openapi;
use schemars::JsonSchema;
use serde::Serialize;

use crate::utils::{
    database::Db,
    error::CustomError,
    response::{
        normalize_search, resolve_offset, resolve_page, resolve_page_size, PageDto, Success,
    },
};

// ================================================================================================
// DTOs
// ================================================================================================

#[derive(Debug, Serialize, JsonSchema)]
pub struct PlaylistDto {
    pub id: i32,
    pub name: String,
    pub source: String,
    pub owner: Option<String>,
    pub source_url: Option<String>,
    pub cover: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PlaylistTrackArtistDto {
    pub id: Option<i32>,
    pub name: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PlaylistTrackAlbumDto {
    pub id: Option<i32>,
    pub title: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PlaylistTrackDto {
    pub id: i32,
    pub title: String,
    pub artists: Vec<PlaylistTrackArtistDto>,
    pub album: Option<PlaylistTrackAlbumDto>,
    pub duration: Option<i32>,
    pub cover: Option<String>,
    pub genre: Option<String>,
    pub file_path: Option<String>,
    pub needs_validation: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PlaylistFiltersDto {
    pub sources: Vec<String>,
    pub owners: Vec<String>,
    pub has_unknown_owner: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ExportResult {
    pub path: String,
}

// ================================================================================================
// Routes
// ================================================================================================

/// List all playlists in the library.
#[openapi]
#[get("/playlists?<page>&<page_size>&<q>&<source>&<owner>")]
pub async fn get_all(
    page: Option<i64>,
    page_size: Option<i64>,
    q: Option<String>,
    source: Option<String>,
    owner: Option<String>,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<PageDto<PlaylistDto>>, crate::utils::error::Error> {
    let services = Arc::clone(services);

    let page = resolve_page(page);
    let page_size = resolve_page_size(page_size);
    let query = PlaylistQuery {
        offset: resolve_offset(page, page_size),
        limit: page_size,
        search: normalize_search(&q),
        source: normalize_search(&source),
        owner: normalize_search(&owner),
    };

    db.run(move |conn| services.playlist_service.get_page(conn, query))
        .await
        .map(|result| {
            Json(PageDto {
                items: result
                    .items
                    .into_iter()
                    .filter_map(|p| {
                        Some(PlaylistDto {
                            id: p.id?,
                            name: p.name,
                            source: p.source.as_ref().to_string(),
                            owner: p.owner,
                            source_url: p.source_url,
                            cover: p.cover,
                        })
                    })
                    .collect(),
                total: result.total,
                page,
                page_size,
            })
        })
        .map_err(|err: shared::errors::Error| {
            crate::utils::error::Error::Custom(CustomError {
                status: Status::InternalServerError,
                code: "Internal".to_string(),
                message: err.to_string(),
            })
        })
}

/// Distinct sources and owners available for filtering playlists.
#[openapi]
#[get("/playlists/filters?<source>")]
pub async fn get_filters(
    source: Option<String>,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<PlaylistFiltersDto>, crate::utils::error::Error> {
    let services = Arc::clone(services);
    let source = normalize_search(&source);

    db.run(move |conn| {
        services
            .playlist_service
            .get_filter_options(conn, source.as_deref())
    })
    .await
    .map(|opts| {
        Json(PlaylistFiltersDto {
            sources: opts.sources,
            owners: opts.owners,
            has_unknown_owner: opts.has_unknown_owner,
        })
    })
    .map_err(|err: shared::errors::Error| {
        crate::utils::error::Error::Custom(CustomError {
            status: Status::InternalServerError,
            code: "Internal".to_string(),
            message: err.to_string(),
        })
    })
}

/// Get all tracks for a playlist.
#[openapi]
#[get("/playlists/<id>/tracks")]
pub async fn get_tracks(
    id: i32,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<Vec<PlaylistTrackDto>>, crate::utils::error::Error> {
    let services = Arc::clone(services);

    db.run(move |conn| services.playlist_service.get_tracks(conn, id))
        .await
        .map(|tracks| {
            Json(
                tracks
                    .into_iter()
                    .filter_map(|t| {
                        Some(PlaylistTrackDto {
                            id: t.id?,
                            title: t.title,
                            artists: t
                                .artists
                                .into_iter()
                                .map(|a| PlaylistTrackArtistDto {
                                    id: a.id,
                                    name: a.name,
                                })
                                .collect(),
                            album: t.album.map(|a| PlaylistTrackAlbumDto {
                                id: a.id,
                                title: a.title,
                            }),
                            duration: t.duration,
                            cover: t.cover,
                            genre: t.genre,
                            file_path: t.file_path.and_then(|p| p.to_str().map(|s| s.to_string())),
                            needs_validation: t.needs_validation,
                        })
                    })
                    .collect(),
            )
        })
        .map_err(|err: shared::errors::Error| match err {
            shared::errors::Error::NotFound(_) => crate::utils::error::Error::Custom(CustomError {
                status: Status::NotFound,
                code: "NotFound".to_string(),
                message: err.to_string(),
            }),
            _ => crate::utils::error::Error::Custom(CustomError {
                status: Status::InternalServerError,
                code: "Internal".to_string(),
                message: err.to_string(),
            }),
        })
}

/// Regenerate the M3U8 playlist file for a single playlist.
#[openapi]
#[post("/playlists/<id>/export")]
pub async fn export(
    id: i32,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<Success>, crate::utils::error::Error> {
    let services = Arc::clone(services);

    db.run(move |conn| services.playlist_service.export_m3u8(conn, id))
        .await
        .map(|_| Json(Success { success: true }))
        .map_err(|err: shared::errors::Error| match err {
            shared::errors::Error::Database(_) => crate::utils::error::Error::Custom(CustomError {
                status: Status::NotFound,
                code: "NotFound".to_string(),
                message: err.to_string(),
            }),
            _ => crate::utils::error::Error::Custom(CustomError {
                status: Status::InternalServerError,
                code: "Internal".to_string(),
                message: err.to_string(),
            }),
        })
}

/// Delete a playlist (and its track associations).
///
/// Pass `?delete_tracks=true` to also delete every track that belongs to this
/// playlist from the library. Defaults to `false` (tracks are kept).
#[openapi]
#[delete("/playlists/<id>?<delete_tracks>")]
pub async fn delete(
    id: i32,
    delete_tracks: Option<bool>,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<Success>, crate::utils::error::Error> {
    let services = Arc::clone(services);
    let delete_tracks = delete_tracks.unwrap_or(false);
    db.run(move |conn| {
        services
            .playlist_service
            .delete_by_id(conn, id, delete_tracks)
    })
    .await
    .map(|_| Json(Success { success: true }))
    .map_err(|err| {
        crate::utils::error::Error::Custom(CustomError {
            status: Status::InternalServerError,
            code: "Internal".to_string(),
            message: err.to_string(),
        })
    })
}
