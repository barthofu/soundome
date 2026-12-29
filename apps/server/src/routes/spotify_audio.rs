//! Spotify audio (librespot) session credential endpoints.
//!
//! This is the Premium librespot audio session, which streams tracks directly
//! from Spotify as AAC. It is separate from the metadata-only Spotify provider
//! (`routes::spotify`): connecting here authorizes a real playback session, so
//! it requires a Spotify Premium account. Login is a paste-back flow: the UI
//! opens the authorize URL, the user approves and copies the redirect URL back
//! into the UI, which posts it here. Once connected, tracks whose source is
//! Spotify download directly from Spotify instead of being matched on YouTube.

use std::sync::Arc;

use domain::services::ServiceLayer;
use downloader::spotify::{self, auth};
use rocket::{delete, get, http::Status, patch, post, serde::json::Json};
use rocket_okapi::openapi;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::utils::{
    database::Db,
    error::{CustomError, Error},
};

#[derive(Serialize, JsonSchema)]
pub struct SpotifyAudioLogin {
    /// Where the browser must go to approve the streaming session.
    pub authorize_url: String,
}

#[derive(Serialize, JsonSchema)]
pub struct SpotifyAudioStatus {
    /// True when a reusable librespot credentials blob is stored.
    pub connected: bool,
    /// Spotify account username the stored credentials belong to, when known.
    pub username: Option<String>,
    /// Effective direct-audio download flag (config override if set, else dynamic toggle).
    pub direct_audio_enabled: bool,
    /// Dynamic runtime toggle value persisted on disk (defaults to `false`).
    pub dynamic_enabled: bool,
    /// Explicit override from `downloader.prefer_spotify_audio` (config.toml / env), if any.
    pub config_override: Option<bool>,
    /// True when `librespot#1649` tripped automatic disablement during this session.
    pub auto_disabled: bool,
}

impl SpotifyAudioStatus {
    fn current() -> Self {
        Self {
            connected: auth::is_connected(),
            username: auth::connected_username(),
            direct_audio_enabled: spotify::is_direct_audio_enabled(),
            dynamic_enabled: spotify::get_dynamic_direct_audio_enabled(),
            config_override: spotify::direct_audio_config_override(),
            auto_disabled: spotify::is_auto_disabled_by_1649(),
        }
    }
}

fn bad_request(code: &str, message: String) -> Error {
    Error::Custom(CustomError {
        status: Status::BadRequest,
        code: code.to_string(),
        message,
    })
}

fn internal(message: String) -> Error {
    Error::Custom(CustomError {
        status: Status::InternalServerError,
        code: "Internal".to_string(),
        message,
    })
}

/// Current Spotify audio (librespot) connection state.
#[openapi]
#[get("/providers/spotify-audio")]
pub fn get_status() -> Json<SpotifyAudioStatus> {
    Json(SpotifyAudioStatus::current())
}

/// Start the login and hand back the URL to approve.
///
/// The UI opens this URL; after approving, the browser lands on Spotify's
/// registered `127.0.0.1:8898` redirect, which the user pastes back to
/// [`callback`]. No server-side listener is involved, so this works remotely.
#[openapi]
#[post("/providers/spotify-audio/login")]
pub fn login() -> Result<Json<SpotifyAudioLogin>, Error> {
    let authorize_url =
        auth::begin_login().map_err(|e| bad_request("LoginUnavailable", e.to_string()))?;

    Ok(Json(SpotifyAudioLogin { authorize_url }))
}

#[derive(Deserialize, JsonSchema)]
pub struct SpotifyAudioCallback {
    /// The full URL Spotify redirected the browser to after approval
    /// (`http://127.0.0.1:8898/login?code=...&state=...`), or the bare code.
    pub redirect_url: String,
}

/// Finish the login from the redirect URL the user pasted back.
#[openapi]
#[post("/providers/spotify-audio/callback", data = "<body>")]
pub async fn callback(body: Json<SpotifyAudioCallback>) -> Result<Json<SpotifyAudioStatus>, Error> {
    let username = auth::complete_login(body.redirect_url.trim())
        .await
        .map_err(|e| bad_request("LoginFailed", e.to_string()))?;

    tracing::info!("Spotify audio (librespot) connected for {username}");

    Ok(Json(SpotifyAudioStatus::current()))
}

#[derive(Deserialize, JsonSchema)]
pub struct SpotifyAudioToggle {
    pub enabled: bool,
}

/// Enable or disable direct Spotify (librespot) audio downloads at runtime.
///
/// Overridden by `downloader.prefer_spotify_audio` when explicitly set in
/// `config.toml` or environment variables.
#[openapi]
#[patch("/providers/spotify-audio", data = "<body>")]
pub async fn set_direct_audio(
    body: Json<SpotifyAudioToggle>,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<SpotifyAudioStatus>, Error> {
    let enabled = body.enabled;
    let services_for_db = services.inner().clone();
    db.run(move |conn| {
        services_for_db.app_setting_repo.set(
            conn,
            "downloader.prefer_spotify_audio",
            if enabled { "true" } else { "false" },
        )
    })
    .await
    .map_err(|e| internal(e.to_string()))?;

    spotify::set_dynamic_direct_audio_enabled(enabled);
    tracing::info!("Spotify direct audio (librespot) dynamic toggle set to {enabled}");
    Ok(Json(SpotifyAudioStatus::current()))
}

/// Forget the stored Spotify audio (librespot) credentials.
#[openapi]
#[delete("/providers/spotify-audio")]
pub fn disconnect() -> Result<Json<SpotifyAudioStatus>, Error> {
    auth::clear().map_err(|e| internal(e.to_string()))?;

    tracing::info!("Spotify audio (librespot) credentials cleared");

    Ok(Json(SpotifyAudioStatus::current()))
}
