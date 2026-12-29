use std::sync::Arc;

use domain::services::ServiceLayer;
use rocket::{get, http::Status, post, serde::json::Json};
use rocket_okapi::openapi;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use shared::models::Platform;

use crate::utils::{
    cancellation::CancellationRegistry, database::Db, error::CustomError,
    task_executor::TaskExecutor,
};

// ================================================================================================
// DTOs
// ================================================================================================

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DownloadRequest {
    pub url: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DownloadResult {
    pub title: String,
    pub artists: Vec<String>,
    pub needs_validation: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PlaylistDownloadResult {
    pub downloaded: usize,
    pub skipped: usize,
    pub failed: usize,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ProviderStatusDto {
    pub id: String,
    pub platform: Platform,
    pub enabled: bool,
    pub configured: bool,
    pub priority: usize,
    pub cooldown_remaining_secs: Option<u64>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ProviderTestResult {
    pub platform: Platform,
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Deserialize, JsonSchema, Default)]
pub struct QualityUpgradeRequest {
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct QualityConfigDto {
    pub minimum_bitrate_kbps: Option<u32>,
    pub require_lossless: bool,
    pub max_duration_diff_secs: i32,
    pub validate_container: bool,
    pub auto_upgrade_enabled: bool,
    pub auto_upgrade_target_lossless: bool,
    pub auto_upgrade_min_bitrate_kbps: u32,
    pub auto_upgrade_max_tracks_per_sweep: usize,
    pub auto_upgrade_providers: Vec<String>,
}

// ================================================================================================
// Helpers
// ================================================================================================

fn is_playlist_url(url: &str) -> bool {
    url.contains("/playlist/")
        || url.contains("/sets/")
        || (url.contains("list=") && !url.contains("list=OLAK5uy_"))
}

fn is_album_url(url: &str) -> bool {
    url.contains("open.spotify.com/album/")
        || (url.contains("music.youtube.com") && url.contains("list=OLAK5uy_"))
}

fn is_artist_url(url: &str) -> bool {
    url.contains("open.spotify.com/artist/")
        || url.contains("music.youtube.com/channel/")
        || (url.contains("soundcloud.com/")
            && !is_playlist_url(url)
            && !url.contains("/sets/")
            && url.trim_end_matches('/').split('/').count() == 4) // https://soundcloud.com/username
}

// ================================================================================================
// Routes
// ================================================================================================

/// Download a single track (synchronous), or start a background playlist/artist sync (returns a task_id).
///
/// **Concurrency**: every download is dispatched through the shared serial
/// executor (see `utils/task_executor.rs`). At most one job runs at a time,
/// which prevents SQLite lock contention and keeps external API usage below
/// rate-limit thresholds. Batch jobs (playlist/artist/album) return a
/// `task_id` immediately and run in the background; single-track downloads
/// block the HTTP response until the queue reaches them.
#[openapi]
#[post("/download", format = "json", data = "<body>")]
pub async fn download(
    body: Json<DownloadRequest>,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
    registry: &rocket::State<Arc<CancellationRegistry>>,
    executor: &rocket::State<Arc<TaskExecutor>>,
) -> Result<Json<serde_json::Value>, crate::utils::error::Error> {
    let url = body.into_inner().url;
    let services = Arc::clone(services);
    let registry = Arc::clone(registry);
    let executor = Arc::clone(executor);

    if is_playlist_url(&url) {
        // --- Async path: create task, enqueue, return task_id immediately ---

        let url_clone = url.clone();
        let services_for_db = services.clone();
        let task = db
            .run(move |conn| {
                services_for_db
                    .task_service
                    .create_playlist_sync(conn, &url_clone, None)
            })
            .await
            .map_err(|err| {
                crate::utils::error::Error::Custom(CustomError {
                    status: Status::InternalServerError,
                    code: "TaskCreateFailed".to_string(),
                    message: err.to_string(),
                })
            })?;

        let task_id = task.id.expect("created task must have an id");
        let cancel_flag = registry.register(task_id);
        executor.enqueue_playlist_sync(task_id, url, cancel_flag);

        Ok(Json(serde_json::json!({
            "type": "playlist",
            "task_id": task_id,
        })))
    } else if is_artist_url(&url) {
        // --- Async path: artist sync, create task, enqueue ---

        let url_clone = url.clone();
        let services_for_db = services.clone();
        let task = db
            .run(move |conn| {
                services_for_db
                    .task_service
                    .create_artist_sync(conn, &url_clone, None)
            })
            .await
            .map_err(|err| {
                crate::utils::error::Error::Custom(CustomError {
                    status: Status::InternalServerError,
                    code: "TaskCreateFailed".to_string(),
                    message: err.to_string(),
                })
            })?;

        let task_id = task.id.expect("created task must have an id");
        let cancel_flag = registry.register(task_id);
        executor.enqueue_artist_sync(task_id, url, cancel_flag);

        Ok(Json(serde_json::json!({
            "type": "artist",
            "task_id": task_id,
        })))
    } else if is_album_url(&url) {
        // --- Async path: album sync, create task, enqueue ---

        let url_clone = url.clone();
        let services_for_db = services.clone();
        let task = db
            .run(move |conn| {
                services_for_db
                    .task_service
                    .create_album_sync(conn, &url_clone, None)
            })
            .await
            .map_err(|err| {
                crate::utils::error::Error::Custom(CustomError {
                    status: Status::InternalServerError,
                    code: "TaskCreateFailed".to_string(),
                    message: err.to_string(),
                })
            })?;

        let task_id = task.id.expect("created task must have an id");
        let cancel_flag = registry.register(task_id);
        executor.enqueue_album_sync(task_id, url, cancel_flag);

        Ok(Json(serde_json::json!({
            "type": "album",
            "task_id": task_id,
        })))
    } else {
        // --- Sync path: single track download, enqueue and block until done ---
        // Routing through the executor guarantees the queue invariant even for
        // synchronous downloads (never bypasses the serial worker).
        let rx = executor.enqueue_single_track(url);
        let track = rx
            .await
            .map_err(|_| {
                crate::utils::error::Error::Custom(CustomError {
                    status: Status::InternalServerError,
                    code: "TaskExecutorClosed".to_string(),
                    message: "Task executor dropped the request before completion".to_string(),
                })
            })?
            .map_err(|err| {
                crate::utils::error::Error::Custom(CustomError {
                    status: Status::InternalServerError,
                    code: "DownloadFailed".to_string(),
                    message: err.to_string(),
                })
            })?;

        Ok(Json(serde_json::json!({
            "type": "track",
            "title": track.title,
            "artists": track.artists.iter().map(|a| a.name.clone()).collect::<Vec<_>>(),
            "needs_validation": track.needs_validation,
        })))
    }
}

/// List configured download providers in priority order, including active cooldowns.
#[openapi]
#[get("/providers/status")]
pub async fn providers_status() -> Json<Vec<ProviderStatusDto>> {
    let items = downloader::provider_status()
        .into_iter()
        .map(|s| ProviderStatusDto {
            id: s.id,
            platform: s.platform,
            enabled: s.enabled,
            configured: s.configured,
            priority: s.priority,
            cooldown_remaining_secs: s.cooldown_remaining_secs,
        })
        .collect();
    Json(items)
}

/// Test connectivity for a download provider (e.g. `slskd`, `spotify`, `youtube`).
#[openapi]
#[post("/providers/<platform>/test")]
pub async fn test_provider(
    platform: &str,
) -> Result<Json<ProviderTestResult>, crate::utils::error::Error> {
    let parsed = Platform::from_str(platform);
    if parsed == Platform::Unknown {
        return Err(crate::utils::error::Error::Custom(CustomError {
            status: Status::BadRequest,
            code: "UnknownProvider".to_string(),
            message: format!("Unknown provider: {platform}"),
        }));
    }
    match downloader::test_provider(parsed.clone()).await {
        Ok(message) => Ok(Json(ProviderTestResult {
            platform: parsed,
            ok: true,
            message,
        })),
        Err(err) => Ok(Json(ProviderTestResult {
            platform: parsed,
            ok: false,
            message: err.to_string(),
        })),
    }
}

/// Return the active audio quality profile and auto-upgrade configuration.
#[openapi]
#[get("/library/quality-config")]
pub async fn get_quality_config() -> Json<QualityConfigDto> {
    let q = &config::Config::get().downloader.quality;
    Json(QualityConfigDto {
        minimum_bitrate_kbps: q.minimum_bitrate_kbps,
        require_lossless: q.require_lossless,
        max_duration_diff_secs: q.max_duration_diff_secs,
        validate_container: q.validate_container,
        auto_upgrade_enabled: q.auto_upgrade.enabled,
        auto_upgrade_target_lossless: q.auto_upgrade.target_lossless,
        auto_upgrade_min_bitrate_kbps: q.auto_upgrade.min_bitrate_kbps,
        auto_upgrade_max_tracks_per_sweep: q.auto_upgrade.max_tracks_per_sweep,
        auto_upgrade_providers: q.auto_upgrade.providers.clone(),
    })
}

/// Enqueue a background quality-upgrade sweep (`task_id` returned immediately).
/// By default, respects `downloader.quality.auto_upgrade.enabled` (opt-out by default)
/// unless `{"force": true}` is passed.
#[openapi]
#[post("/library/quality-upgrade", format = "json", data = "<body>")]
pub async fn trigger_quality_upgrade(
    body: Option<Json<QualityUpgradeRequest>>,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
    registry: &rocket::State<Arc<CancellationRegistry>>,
    executor: &rocket::State<Arc<TaskExecutor>>,
) -> Result<Json<serde_json::Value>, crate::utils::error::Error> {
    let force = body.map(|b| b.into_inner().force).unwrap_or(false);
    if !config::Config::get()
        .downloader
        .quality
        .auto_upgrade
        .enabled
        && !force
    {
        return Ok(Json(serde_json::json!({
            "skipped": true,
            "reason": "auto_upgrade is disabled by default; enable downloader.quality.auto_upgrade.enabled or pass force=true",
        })));
    }

    let services_for_db = services.inner().clone();
    let task = db
        .run(move |conn| {
            services_for_db.task_service.create_backfill(
                conn,
                shared::models::TaskType::QualityUpgrade,
                "Quality upgrade sweep",
            )
        })
        .await
        .map_err(|err| {
            crate::utils::error::Error::Custom(CustomError {
                status: Status::InternalServerError,
                code: "TaskCreateFailed".to_string(),
                message: err.to_string(),
            })
        })?;

    let task_id = task.id.expect("created task must have an id");
    let cancel_flag = registry.register(task_id);
    executor.enqueue_quality_upgrade_sweep(task_id, force, cancel_flag);

    Ok(Json(serde_json::json!({
        "type": "quality_upgrade",
        "task_id": task_id,
    })))
}
