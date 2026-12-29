use std::{
    fs,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use config::Config;
use domain::services::{scan_service::ScanReport, ServiceLayer};
use rocket::{data::ToByteUnit, get, http::Status, post, serde::json::Json, Data};
use rocket_okapi::openapi;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use shared::models::Track;
use tokio::runtime::Handle;
use walkdir::WalkDir;

use crate::utils::{
    cancellation::CancellationRegistry, database::Db, error::CustomError, error::Error,
    task_executor::TaskExecutor,
};

// ================================================================================================
// DTOs
// ================================================================================================

#[derive(Debug, Serialize, JsonSchema)]
pub struct LibraryCountsDto {
    /// Total number of tracks in the database (finalized + pending validation).
    pub tracks: i64,
    /// Number of finalized tracks (`needs_validation = false`).
    pub tracks_finalized: i64,
    /// Number of tracks awaiting manual validation (`needs_validation = true`).
    pub needs_validation: i64,
    pub albums: i64,
    pub artists: i64,
    pub playlists: i64,
    pub liked: i64,
    pub disliked: i64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ScanRequest {
    /// Override the library root to scan. Defaults to `general.base_library_dir`.
    pub library_root: Option<String>,
    /// When `true`, no mutations are applied to the database.
    #[serde(default)]
    pub dry_run: bool,
}

/// A finalized library track whose audio file is missing on disk. Unlike the
/// library list DTO this never probes the (absent) file for quality.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MissingTrackDto {
    pub id: Option<i32>,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    /// The recorded (now-missing) file path.
    pub file_path: Option<String>,
    /// Source URL a resync would re-download from, if known.
    pub source_url: Option<String>,
}

impl MissingTrackDto {
    fn from_track(t: &Track) -> Self {
        Self {
            id: t.id,
            title: t.title.clone(),
            artists: t.artists.iter().map(|a| a.name.clone()).collect(),
            album: t.album.as_ref().map(|a| a.title.clone()),
            file_path: t
                .file_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            source_url: t.get_source().and_then(|s| s.external_url),
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct IngestRequest {
    /// Path to the audio file to ingest.
    ///
    /// - If the path is **absolute**, it is used as-is.
    /// - If the path is **relative** (or just a filename), it is resolved against
    ///   `general.ingest_dir` from the configuration.
    pub file_path: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct IngestResult {
    pub title: String,
    pub artists: Vec<String>,
    pub needs_validation: bool,
}

/// A single audio file entry reported by `GET /api/library/ingest/files`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct IngestFileEntry {
    /// Filename only (no directory component).
    pub name: String,
    /// Absolute path on the server filesystem.
    pub path: String,
    /// Path relative to `ingest_dir` (includes sub-directory components).
    pub relative_path: String,
    /// File size in bytes.
    pub size_bytes: u64,
    /// Audio tags read from the file (best-effort; `null` if unreadable).
    pub tags: Option<IngestFileTags>,
}

/// Subset of audio tags extracted from a file in the ingest directory.
#[derive(Debug, Serialize, JsonSchema)]
pub struct IngestFileTags {
    pub title: Option<String>,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub date: Option<String>,
    pub genre: Option<String>,
    pub duration_secs: Option<u32>,
    pub track_number: Option<u32>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct IngestFilesResponse {
    /// Absolute path of the directory that was listed.
    pub ingest_dir: String,
    pub files: Vec<IngestFileEntry>,
}

// ================================================================================================
// Routes
// ================================================================================================

/// Return lightweight aggregate counts for the entire library in a single DB round-trip.
///
/// Used by the web UI sidebar and header so counters appear immediately without
/// fetching full collections.
#[openapi(tag = "library")]
#[get("/library/counts")]
pub async fn counts(
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<LibraryCountsDto>, Error> {
    let services = Arc::clone(services);
    db.run(
        move |conn| -> shared::types::SoundomeResult<LibraryCountsDto> {
            let tracks = services.track_service.count(conn)?;
            let needs_validation = services.track_service.count_pending_validations(conn)?;
            let albums = services.album_service.count(conn)?;
            let artists = services.artist_service.count(conn)?;
            let playlists = services.playlist_service.count(conn)?;
            let ratings = services.track_service.get_ratings(conn)?;
            let mut liked = 0i64;
            let mut disliked = 0i64;
            for (_, r) in ratings {
                match r {
                    shared::models::Rating::Liked => liked += 1,
                    shared::models::Rating::Disliked => disliked += 1,
                }
            }
            Ok(LibraryCountsDto {
                tracks,
                tracks_finalized: (tracks - needs_validation).max(0),
                needs_validation,
                albums,
                artists,
                playlists,
                liked,
                disliked,
            })
        },
    )
    .await
    .map(Json)
    .map_err(|err| {
        Error::Custom(CustomError {
            status: Status::InternalServerError,
            code: "Internal".to_string(),
            message: err.to_string(),
        })
    })
}

/// Scan the library directory and reconcile the filesystem against the database.
///
/// Returns a `ScanReport` that categorises every audio file found into one of:
/// `ok`, `path_changed`, `tag_conflict`, `missing`, `orphan`, `legacy_match`, `unmanaged`.
///
/// When `dry_run` is `false` (the default):
/// - `path_changed` entries automatically update `file_path` in the database.
/// - `tag_conflict` entries are flagged `needs_validation = true`.
#[openapi(tag = "library")]
#[post("/library/scan", data = "<body>")]
pub async fn scan(
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
    body: Json<ScanRequest>,
) -> Result<Json<ScanReport>, Error> {
    let services = Arc::clone(services);
    let library_root = body
        .library_root
        .clone()
        .unwrap_or_else(|| Config::get().general.base_library_dir.clone());
    let dry_run = body.dry_run;

    let report = db
        .run(move |conn| {
            services
                .scan_service
                .scan(conn, &PathBuf::from(&library_root), dry_run)
        })
        .await
        .map_err(Error::from)?;

    Ok(Json(report))
}

/// Finalized library tracks whose audio file is missing on disk (deleted or moved
/// away). Each can be repaired with `POST /library/tracks/<id>/resync`.
#[openapi(tag = "library")]
#[get("/library/missing")]
pub async fn missing_files(
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<Vec<MissingTrackDto>>, Error> {
    let services = Arc::clone(services);
    let tracks = db
        .run(move |conn| services.download_service.list_missing_files(conn))
        .await
        .map_err(Error::from)?;
    Ok(Json(
        tracks.iter().map(MissingTrackDto::from_track).collect(),
    ))
}

/// Re-download a library track from its original source and re-file it in place,
/// keeping its identity. Repairs a track whose audio file went missing.
#[openapi(tag = "library")]
#[post("/library/tracks/<id>/resync")]
pub async fn resync_track(
    id: i32,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
    executor: &rocket::State<Arc<TaskExecutor>>,
) -> Result<Json<MissingTrackDto>, Error> {
    let svc = Arc::clone(services);
    let svc_check = Arc::clone(services);
    let track = db
        .run(move |conn| svc.track_service.get_by_id(conn, id))
        .await
        .map_err(Error::from)?;

    let url = track
        .get_source()
        .and_then(|s| s.external_url)
        .ok_or_else(|| {
            Error::Custom(CustomError {
                status: Status::UnprocessableEntity,
                code: "NoSource".to_string(),
                message: "This track has no source URL to re-sync from.".to_string(),
            })
        })?;

    let repaired = executor
        .enqueue_single_track(url)
        .await
        .map_err(|_| {
            Error::Custom(CustomError {
                status: Status::InternalServerError,
                code: "TaskExecutorClosed".to_string(),
                message: "Task executor dropped the request before completion".to_string(),
            })
        })?
        .map_err(|err| {
            Error::Custom(CustomError {
                status: Status::InternalServerError,
                code: "ResyncFailed".to_string(),
                message: err.to_string(),
            })
        })?;

    // A re-download that could not retrieve audio (e.g. DRM-protected or dead
    // source) leaves the finalized row unchanged, so the file is still missing.
    // Surface that as a failure instead of a misleading success.
    if !svc_check.download_service.library_file_present(&repaired) {
        return Err(Error::Custom(CustomError {
            status: Status::UnprocessableEntity,
            code: "ResyncFailed".to_string(),
            message: "Re-downloaded, but no audio could be retrieved. The source may be \
                      DRM-protected or no longer available."
                .to_string(),
        }));
    }

    Ok(Json(MissingTrackDto::from_track(&repaired)))
}

/// Ingest a single local audio file into the library.
///
/// Reads the embedded tags, enriches via MusicBrainz, deduplicates against existing
/// tracks, and — when confident — tags, moves, and persists the file.
///
/// When metadata quality is insufficient, the track is persisted as
/// `needs_validation = true` and the file is staged for manual review.
///
/// **Path resolution**: if `file_path` is relative (or a bare filename), it is
/// resolved against `general.ingest_dir`; absolute paths are used as-is.
#[openapi(tag = "library")]
#[post("/library/ingest", data = "<body>")]
pub async fn ingest(
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
    body: Json<IngestRequest>,
) -> Result<Json<IngestResult>, Error> {
    let services = Arc::clone(services);

    // Resolve the file path: relative paths are anchored to ingest_dir.
    let raw = PathBuf::from(&body.file_path);
    let file_path = if raw.is_absolute() {
        raw
    } else {
        PathBuf::from(&Config::get().general.ingest_dir).join(raw)
    };

    let (track, _outcome) = db
        .run(move |conn| {
            tokio::task::block_in_place(|| {
                Handle::current().block_on(
                    services
                        .download_service
                        .ingest_local_file(conn, &file_path),
                )
            })
        })
        .await
        .map_err(Error::from)?;

    Ok(Json(IngestResult {
        title: track.title.clone(),
        artists: track.artists.iter().map(|a| a.name.clone()).collect(),
        needs_validation: track.needs_validation,
    }))
}

/// List all audio files currently present in the configured `ingest_dir`,
/// including files in sub-directories (recursive walk).
///
/// Returns file names, absolute paths, relative paths, sizes, and best-effort
/// audio tags read from each file. No database interaction.
#[openapi(tag = "library")]
#[get("/library/ingest/files")]
pub async fn list_ingest_files() -> Result<Json<IngestFilesResponse>, Error> {
    let ingest_dir = Config::get().general.ingest_dir.clone();
    let dir = PathBuf::from(&ingest_dir);

    // Resolve to an absolute path for display and for building canonical file paths.
    let ingest_dir_display = dir
        .canonicalize()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or(ingest_dir);

    let audio_extensions = ["mp3", "flac", "m4a", "mp4", "aac", "ogg", "opus", "wav"];

    let files = tokio::task::spawn_blocking(move || {
        let mut entries: Vec<IngestFileEntry> = Vec::new();
        if !dir.exists() {
            return entries;
        }

        // Canonicalize the root so all returned paths are true absolute paths,
        // regardless of whether `ingest_dir` was configured as a relative path.
        let canon_dir = dir.canonicalize().unwrap_or(dir.clone());

        for walk_entry in WalkDir::new(&canon_dir)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
        {
            let path = walk_entry.path().to_path_buf();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_lowercase())
                .unwrap_or_default();
            if !audio_extensions.contains(&ext.as_str()) {
                continue;
            }

            let size_bytes = walk_entry.metadata().map(|m| m.len()).unwrap_or(0);

            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();

            let relative_path = path
                .strip_prefix(&canon_dir)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| name.clone());

            // Best-effort tag read — never fail the whole listing for one bad file.
            let tags = tagger::file::get_track_from_file(&path)
                .ok()
                .map(|t| IngestFileTags {
                    title: if t.title.is_empty() {
                        None
                    } else {
                        Some(t.title)
                    },
                    artists: t.artists.into_iter().map(|a| a.name).collect(),
                    album: t.album.map(|a| a.title),
                    date: t.date,
                    genre: t.genre,
                    duration_secs: t.duration.map(|d| d as u32),
                    track_number: t.track_number.map(|n| n as u32),
                });

            entries.push(IngestFileEntry {
                name,
                path: path.to_string_lossy().to_string(),
                relative_path,
                size_bytes,
                tags,
            });
        }

        entries.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
        entries
    })
    .await
    .unwrap_or_default();

    Ok(Json(IngestFilesResponse {
        ingest_dir: ingest_dir_display,
        files,
    }))
}

/// Start a background task that ingests all audio files in `ingest_dir`.
///
/// Returns a `task_id` immediately. Poll `GET /api/tasks/:id` for progress and stats.
///
/// **Concurrency**: dispatched through the shared serial executor — will wait
/// in queue behind any playlist/artist/album sync currently in progress.
#[openapi(tag = "library")]
#[post("/library/ingest/all")]
pub async fn ingest_all(
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
    registry: &rocket::State<Arc<CancellationRegistry>>,
    executor: &rocket::State<Arc<TaskExecutor>>,
) -> Result<Json<serde_json::Value>, Error> {
    let services = Arc::clone(services);
    let registry = Arc::clone(registry);
    let executor = Arc::clone(executor);
    let ingest_dir = Config::get().general.ingest_dir.clone();

    let services_for_db = services.clone();
    let ingest_dir_clone = ingest_dir.clone();
    let task = db
        .run(move |conn| {
            services_for_db
                .task_service
                .create_ingest_dir(conn, &ingest_dir_clone)
        })
        .await
        .map_err(Error::from)?;

    let task_id = task.id.expect("created task must have an id");
    // Ingest currently has no cancellation checkpoint, but we register a flag
    // anyway to keep the registry consistent (and future-proof for cancellation).
    let _cancel_flag = registry.register(task_id);

    executor.enqueue_ingest_dir(task_id, PathBuf::from(ingest_dir));

    Ok(Json(serde_json::json!({ "task_id": task_id })))
}

/// One-shot maintenance: (re)embed cover art into every library file in place so
/// artwork survives offline, and fill any missing `cover` in the DB. Derives art
/// from each track's references (YouTube thumbnail / Spotify oEmbed) when the
/// stored cover is absent. Runs in the background on the serial task queue; never
/// re-downloads audio.
#[openapi(tag = "library")]
#[post("/library/embed-artwork")]
pub async fn embed_artwork(
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
    executor: &rocket::State<Arc<TaskExecutor>>,
) -> Result<Json<serde_json::Value>, Error> {
    let services = Arc::clone(services);
    let executor = Arc::clone(executor);
    let task = db
        .run(move |conn| {
            services.task_service.create_backfill(
                conn,
                shared::models::TaskType::EmbedArtworkBackfill,
                "Embed artwork",
            )
        })
        .await
        .map_err(Error::from)?;
    let task_id = task.id.expect("created task must have an id");
    executor.enqueue_embed_artwork(task_id);
    Ok(Json(serde_json::json!({ "task_id": task_id })))
}

/// Compute and store a Chromaprint acoustic fingerprint for every library file
/// that lacks one. This lets acoustic dedup recognize re-uploads of songs already
/// in the library (which predate fingerprinting). Runs in the background on the
/// serial task queue; never re-downloads or moves audio.
#[openapi(tag = "library")]
#[post("/library/backfill-fingerprints")]
pub async fn backfill_fingerprints(
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
    executor: &rocket::State<Arc<TaskExecutor>>,
) -> Result<Json<serde_json::Value>, Error> {
    let services = Arc::clone(services);
    let executor = Arc::clone(executor);
    let task = db
        .run(move |conn| {
            services.task_service.create_backfill(
                conn,
                shared::models::TaskType::FingerprintBackfill,
                "Fingerprint library",
            )
        })
        .await
        .map_err(Error::from)?;
    let task_id = task.id.expect("created task must have an id");
    executor.enqueue_backfill_fingerprints(task_id);
    Ok(Json(serde_json::json!({ "task_id": task_id })))
}

/// List finalized library tracks whose audio file exists on disk but lacks a
/// `.lrc` lyrics sidecar (paginated, with optional `q` filter).
#[openapi(tag = "library")]
#[get("/library/missing-lyrics?<limit>&<offset>&<q>")]
pub async fn missing_lyrics(
    limit: Option<usize>,
    offset: Option<usize>,
    q: Option<String>,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<domain::services::download_service::MissingLyricsPage>, Error> {
    let services = Arc::clone(services);
    let limit = limit.unwrap_or(50);
    let offset = offset.unwrap_or(0);
    let page = db
        .run(move |conn| {
            services
                .download_service
                .list_tracks_missing_lyrics(conn, limit, offset, q.as_deref())
        })
        .await
        .map_err(Error::from)?;
    Ok(Json(page))
}

/// Fetch synchronized `.lrc` lyrics from LRCLIB for every finalized library
/// track that lacks a `.lrc` sidecar. Runs in the background on the serial
/// task queue.
#[openapi(tag = "library")]
#[post("/library/backfill-lyrics")]
pub async fn backfill_lyrics(
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
    executor: &rocket::State<Arc<TaskExecutor>>,
) -> Result<Json<serde_json::Value>, Error> {
    let services = Arc::clone(services);
    let executor = Arc::clone(executor);
    let task = db
        .run(move |conn| {
            services.task_service.create_backfill(
                conn,
                shared::models::TaskType::LyricsBackfill,
                "Backfill lyrics",
            )
        })
        .await
        .map_err(Error::from)?;
    let task_id = task.id.expect("created task must have an id");
    executor.enqueue_backfill_lyrics(task_id);
    Ok(Json(serde_json::json!({ "task_id": task_id })))
}

/// Library-wide acoustic dedup: for each song, keep the best COMPLETE copy and
/// remove the rest. `apply=false` (the default) returns the plan without deleting
/// anything - always dry-run it first and review the removals. Runs synchronously
/// (uses stored fingerprints; no re-decoding).
#[post("/library/dedupe?<apply>&<loose>")]
pub async fn dedupe(
    apply: Option<bool>,
    loose: Option<bool>,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<domain::services::download_service::DedupeReport>, Error> {
    let services = Arc::clone(services);
    let apply = apply.unwrap_or(false);
    let loose = loose.unwrap_or(false);
    db.run(move |conn| services.download_service.dedupe_library(conn, apply, loose))
        .await
        .map(Json)
        .map_err(Error::from)
}

// ================================================================================================
// Upload (browser -> ingest dir)
// ================================================================================================

/// Build a server error carrying a human-readable message for the client.
fn err(msg: impl Into<String>) -> Error {
    Error::from(shared::errors::Error::Custom(msg.into()))
}

/// Root under `ingest_dir` where browser uploads are staged, isolated per session.
fn uploads_root() -> PathBuf {
    PathBuf::from(&Config::get().general.ingest_dir).join("_uploads")
}

/// Validate a session id: short, ASCII alnum/dash/underscore only (used as a folder name).
fn safe_session(session: &str) -> Result<String, Error> {
    let ok = !session.is_empty()
        && session.len() <= 64
        && session
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then(|| session.to_string())
        .ok_or_else(|| err("Invalid upload session id"))
}

/// Turn a client-supplied relative path into safe components (rejects traversal,
/// absolute paths, and prefixes). Sub-folders are preserved.
fn safe_relative(path: &str) -> Result<PathBuf, Error> {
    let mut out = PathBuf::new();
    for comp in Path::new(path).components() {
        match comp {
            Component::Normal(c) => out.push(c),
            _ => return Err(err("Invalid upload path")),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(err("Empty upload path"));
    }
    Ok(out)
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct UploadResponse {
    /// Absolute path where the file was stored on the server.
    pub stored_path: String,
    /// Number of bytes written.
    pub size_bytes: u64,
}

/// Stream one uploaded audio file into a per-session folder under
/// `ingest_dir/_uploads/<session>/`. The raw request body is the file bytes;
/// `session` scopes the batch and `path` is the client's relative path (sub-folders
/// preserved). Both are sanitized against path traversal. Ingest is triggered
/// separately via `POST /library/ingest/session`.
#[openapi(tag = "library")]
#[post("/library/upload?<session>&<path>", data = "<data>")]
pub async fn upload(
    session: String,
    path: String,
    data: Data<'_>,
) -> Result<Json<UploadResponse>, Error> {
    let session = safe_session(&session)?;
    let rel = safe_relative(&path)?;
    let dest = uploads_root().join(&session).join(&rel);

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| err(format!("Could not create upload dir: {e}")))?;
    }

    // Stream straight to disk; never buffer the whole file in memory.
    let capped = data
        .open(1.gibibytes())
        .into_file(&dest)
        .await
        .map_err(|e| err(format!("Upload failed: {e}")))?;

    if !capped.is_complete() {
        let _ = fs::remove_file(&dest);
        return Err(err("File exceeds the 1 GiB per-file upload limit"));
    }

    Ok(Json(UploadResponse {
        stored_path: dest.to_string_lossy().to_string(),
        size_bytes: capped.n.written,
    }))
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct IngestSessionRequest {
    /// The upload session id whose files should be ingested.
    pub session: String,
}

/// Ingest every audio file uploaded under `session`. Returns a `task_id` to poll
/// (`GET /api/tasks/:id`) for live progress and per-category results.
#[openapi(tag = "library")]
#[post("/library/ingest/session", format = "json", data = "<body>")]
pub async fn ingest_session(
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
    registry: &rocket::State<Arc<CancellationRegistry>>,
    executor: &rocket::State<Arc<TaskExecutor>>,
    body: Json<IngestSessionRequest>,
) -> Result<Json<serde_json::Value>, Error> {
    let session = safe_session(&body.session)?;
    let session_dir = uploads_root().join(&session);
    if !session_dir.is_dir() {
        return Err(err("Upload session not found"));
    }

    let services = Arc::clone(services);
    let registry = Arc::clone(registry);
    let executor = Arc::clone(executor);

    let services_for_db = services.clone();
    let session_dir_str = session_dir.to_string_lossy().to_string();
    let task = db
        .run(move |conn| {
            services_for_db
                .task_service
                .create_ingest_dir(conn, &session_dir_str)
        })
        .await
        .map_err(Error::from)?;

    let task_id = task.id.expect("created task must have an id");
    let _cancel_flag = registry.register(task_id);
    executor.enqueue_ingest_dir(task_id, session_dir);

    Ok(Json(serde_json::json!({ "task_id": task_id })))
}
