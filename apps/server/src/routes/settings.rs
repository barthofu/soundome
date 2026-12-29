use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use config::{Config, ConfigSource};
use domain::services::ServiceLayer;
use rocket::{delete, get, http::Status, patch, serde::json::Json};
use rocket_okapi::openapi;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::utils::{database::Db, error::CustomError};

const SECRET_MASK: &str = "••••••••";

const SECRET_KEYS: &[&str] = &[
    "providers.spotify.client_secret",
    "ai.openrouter.api_key",
    "tagger.acoustid_api_key",
    "tagger.soundex_token",
    "downloader.slskd.api_key",
    "downloader.deemix.arl",
];

const READONLY_KEYS: &[&str] = &["database.url", "database.pool_size"];

const RESTART_REQUIRED_KEYS: &[&str] = &[
    "server.host",
    "server.port",
    "logs.level",
    "logs.enable_reqwest_logging",
    "downloader.ytdlp.binary_url",
    "downloader.ytdlp.sha256",
    "general.base_library_dir",
];

// ================================================================================================
// DTOs
// ================================================================================================

#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConfigSourceDto {
    Env,
    Database,
    File,
    Default,
}

impl From<ConfigSource> for ConfigSourceDto {
    fn from(value: ConfigSource) -> Self {
        match value {
            ConfigSource::Env => Self::Env,
            ConfigSource::Database => Self::Database,
            ConfigSource::File => Self::File,
            ConfigSource::Default => Self::Default,
        }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AppSettingsResponse {
    /// Effective resolved configuration (with secret values redacted).
    pub config: serde_json::Value,
    /// Winning layer (`env`, `database`, `file`, `default`) per dotted config key.
    pub sources: HashMap<String, ConfigSourceDto>,
    /// Dotted keys that only take effect after a server restart.
    pub restart_required_keys: Vec<String>,
    /// Dotted keys that cannot be overridden in SQLite.
    pub readonly_keys: Vec<String>,
    /// Dotted keys whose values are redacted in `config`.
    pub secret_keys: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateAppSettingsBody {
    /// Map of dotted config keys (e.g. `"downloader.audio_format"`) to new JSON values.
    /// Set a key to `null` to delete its SQLite override and fall back to `config.toml` / default.
    pub updates: HashMap<String, serde_json::Value>,
}

// ================================================================================================
// Helpers
// ================================================================================================

fn redact_secrets(root: &mut serde_json::Value) {
    for &key in SECRET_KEYS {
        if let Some(val) = get_nested_mut(root, key) {
            match val {
                serde_json::Value::String(s) if !s.is_empty() => {
                    *s = SECRET_MASK.to_string();
                }
                _ => {}
            }
        }
    }
    if let Some(serde_json::Value::Array(urls)) = get_nested_mut(root, "proxy.urls") {
        for item in urls.iter_mut() {
            if let serde_json::Value::String(u) = item {
                *u = redact_proxy_url(u);
            }
        }
    }
}

fn redact_proxy_url(raw: &str) -> String {
    if let Some((scheme_and_creds, host)) = raw.rsplit_once('@') {
        if let Some((scheme, _creds)) = scheme_and_creds.split_once("://") {
            return format!("{scheme}://{SECRET_MASK}@{host}");
        }
        return format!("{SECRET_MASK}@{host}");
    }
    raw.to_string()
}

fn get_nested_mut<'a>(
    root: &'a mut serde_json::Value,
    dotted_key: &str,
) -> Option<&'a mut serde_json::Value> {
    let mut current = root;
    for part in dotted_key.split('.') {
        current = current.as_object_mut()?.get_mut(part)?;
    }
    Some(current)
}

fn build_response(
    entries: &[(String, String)],
) -> Result<AppSettingsResponse, crate::utils::error::Error> {
    let cfg = Config::get();
    let mut json_cfg = serde_json::to_value(&*cfg).map_err(|e| {
        crate::utils::error::Error::Custom(CustomError {
            status: Status::InternalServerError,
            code: "SerializationError".into(),
            message: format!("Failed to serialize config: {e}"),
        })
    })?;
    redact_secrets(&mut json_cfg);

    let raw_sources = Config::inspect_sources(entries).map_err(|e| {
        crate::utils::error::Error::Custom(CustomError {
            status: Status::InternalServerError,
            code: "ConfigError".into(),
            message: format!("Failed to inspect config sources: {e}"),
        })
    })?;

    let sources = raw_sources
        .into_iter()
        .map(|(k, v)| (k, ConfigSourceDto::from(v)))
        .collect();

    Ok(AppSettingsResponse {
        config: json_cfg,
        sources,
        restart_required_keys: RESTART_REQUIRED_KEYS
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        readonly_keys: READONLY_KEYS.iter().map(|s| (*s).to_string()).collect(),
        secret_keys: SECRET_KEYS.iter().map(|s| (*s).to_string()).collect(),
    })
}

fn bad_request(message: impl Into<String>) -> crate::utils::error::Error {
    crate::utils::error::Error::Custom(CustomError {
        status: Status::BadRequest,
        code: "InvalidSetting".into(),
        message: message.into(),
    })
}

fn internal_err(message: impl Into<String>) -> crate::utils::error::Error {
    crate::utils::error::Error::Custom(CustomError {
        status: Status::InternalServerError,
        code: "DatabaseError".into(),
        message: message.into(),
    })
}

// ================================================================================================
// Routes
// ================================================================================================

/// Get the effective application configuration, with secret values redacted and
/// the winning source (`env`, `database`, `file`, `default`) per key.
#[openapi]
#[get("/settings")]
pub async fn get_app_settings(
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<AppSettingsResponse>, crate::utils::error::Error> {
    let services = Arc::clone(services);
    let entries = db
        .run(move |conn| services.app_setting_repo.list_all(conn))
        .await
        .map_err(|e| internal_err(e.to_string()))?;

    build_response(&entries).map(Json)
}

/// Update one or more dynamic application settings in SQLite and reload the
/// live configuration (`Env > Database > config.toml > Defaults`).
#[openapi]
#[patch("/settings", data = "<body>")]
pub async fn update_app_settings(
    body: Json<UpdateAppSettingsBody>,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<AppSettingsResponse>, crate::utils::error::Error> {
    if body.updates.is_empty() {
        return get_app_settings(db, services).await;
    }

    for key in body.updates.keys() {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return Err(bad_request("Setting key cannot be empty"));
        }
        if trimmed.starts_with("database.") {
            return Err(bad_request(format!(
                "'{trimmed}' is a boot-only setting and cannot be overridden in the database"
            )));
        }
    }

    let services_for_read = Arc::clone(services);
    let existing = db
        .run(move |conn| services_for_read.app_setting_repo.list_all(conn))
        .await
        .map_err(|e| internal_err(e.to_string()))?;

    let mut candidate_map: BTreeMap<String, String> = existing.into_iter().collect();
    let mut to_set: Vec<(String, String)> = Vec::new();
    let mut to_delete: Vec<String> = Vec::new();

    for (raw_key, val) in &body.updates {
        let key = raw_key.trim().to_string();

        if val.is_null() {
            candidate_map.remove(&key);
            to_delete.push(key);
            continue;
        }

        if SECRET_KEYS.contains(&key.as_str()) && val.as_str() == Some(SECRET_MASK) {
            continue;
        }

        if key == "proxy.urls" {
            if let Some(arr) = val.as_array() {
                if arr
                    .iter()
                    .any(|item| item.as_str().is_some_and(|s| s.contains(SECRET_MASK)))
                {
                    // Skip masked proxy URLs so we don't overwrite real credentials with the mask.
                    continue;
                }
            }
        }

        let encoded = serde_json::to_string(val)
            .map_err(|e| bad_request(format!("Failed to encode '{key}': {e}")))?;
        candidate_map.insert(key.clone(), encoded.clone());
        to_set.push((key, encoded));
    }

    let candidate_entries: Vec<(String, String)> = candidate_map.into_iter().collect();

    // Validate full config merge before writing anything to SQLite.
    Config::validate_with_db(&candidate_entries)
        .map_err(|e| bad_request(format!("Invalid configuration: {e}")))?;

    let services_for_write = Arc::clone(services);
    db.run(move |conn| -> shared::types::SoundomeResult<()> {
        for key in &to_delete {
            services_for_write.app_setting_repo.delete(conn, key)?;
        }
        for (key, value) in &to_set {
            services_for_write.app_setting_repo.set(conn, key, value)?;
        }
        Ok(())
    })
    .await
    .map_err(|e| internal_err(e.to_string()))?;

    Config::reload_from_db(&candidate_entries)
        .map_err(|e| internal_err(format!("Failed to reload config: {e}")))?;
    shared::http::ProxyRotator::reload();

    build_response(&candidate_entries).map(Json)
}

/// Remove a single SQLite override so the setting reverts to `config.toml` or its default.
#[openapi]
#[delete("/settings/<key>")]
pub async fn reset_app_setting(
    key: String,
    db: Db,
    services: &rocket::State<Arc<ServiceLayer>>,
) -> Result<Json<AppSettingsResponse>, crate::utils::error::Error> {
    let key = key.trim().to_string();
    if key.is_empty() {
        return Err(bad_request("Setting key cannot be empty"));
    }

    let services_for_write = Arc::clone(services);
    let key_clone = key.clone();
    let entries = db
        .run(
            move |conn| -> shared::types::SoundomeResult<Vec<(String, String)>> {
                services_for_write
                    .app_setting_repo
                    .delete(conn, &key_clone)?;
                services_for_write.app_setting_repo.list_all(conn)
            },
        )
        .await
        .map_err(|e| internal_err(e.to_string()))?;

    Config::reload_from_db(&entries)
        .map_err(|e| internal_err(format!("Failed to reload config: {e}")))?;
    shared::http::ProxyRotator::reload();

    build_response(&entries).map(Json)
}
