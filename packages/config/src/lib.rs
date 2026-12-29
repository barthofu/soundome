use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock, RwLock};

// exports
pub mod models;

// re-exports
pub use models::Config;

pub static GLOBAL_CONFIG: OnceLock<RwLock<Arc<Config>>> = OnceLock::new();

/// Where a resolved configuration value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigSource {
    Env,
    Database,
    File,
    Default,
}

/// Keys that are strictly boot-time / infrastructure and must never be overridden from SQLite.
const DB_EXCLUDED_PREFIXES: &[&str] = &["database."];

/// Internal runtime keys stored in `app_setting` that are managed by dedicated subsystems
/// rather than deserialized into `Config` fields.
const DB_SKIPPED_KEYS: &[&str] = &[
    "downloader.prefer_spotify_audio",
    "tagger.soundex_anon_token",
];

fn is_db_allowed_key(key: &str) -> bool {
    !DB_EXCLUDED_PREFIXES
        .iter()
        .any(|prefix| key.starts_with(prefix))
        && !DB_SKIPPED_KEYS.contains(&key)
}

#[derive(Debug, Clone)]
struct DbConfigSource {
    values: config::Map<String, config::Value>,
}

impl DbConfigSource {
    fn from_entries(entries: &[(String, String)]) -> Self {
        let mut root: config::Map<String, config::Value> = config::Map::new();
        for (key, raw) in entries {
            let key = key.trim();
            if key.is_empty() || !is_db_allowed_key(key) {
                continue;
            }
            if let Some(val) = parse_setting_value(raw) {
                insert_nested(&mut root, key, val);
            }
        }
        Self { values: root }
    }
}

impl config::Source for DbConfigSource {
    fn clone_into_box(&self) -> Box<dyn config::Source + Send + Sync> {
        Box::new(self.clone())
    }

    fn collect(&self) -> Result<config::Map<String, config::Value>, config::ConfigError> {
        Ok(self.values.clone())
    }
}

fn parse_setting_value(raw: &str) -> Option<config::Value> {
    let trimmed = raw.trim();
    if let Ok(json_val) = serde_json::from_str::<serde_json::Value>(trimmed) {
        return json_to_config_value(json_val);
    }
    Some(config::Value::new(
        Some(&"database".to_string()),
        config::ValueKind::String(raw.to_string()),
    ))
}

fn json_to_config_value(val: serde_json::Value) -> Option<config::Value> {
    let origin = Some("database".to_string());
    let kind = match val {
        serde_json::Value::Null => return None,
        serde_json::Value::Bool(b) => config::ValueKind::Boolean(b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                config::ValueKind::I64(i)
            } else if let Some(u) = n.as_u64() {
                config::ValueKind::U64(u)
            } else if let Some(f) = n.as_f64() {
                config::ValueKind::Float(f)
            } else {
                return None;
            }
        }
        serde_json::Value::String(s) => config::ValueKind::String(s),
        serde_json::Value::Array(arr) => {
            let items = arr.into_iter().filter_map(json_to_config_value).collect();
            config::ValueKind::Array(items)
        }
        serde_json::Value::Object(obj) => {
            let mut map = config::Map::new();
            for (k, v) in obj {
                if let Some(cv) = json_to_config_value(v) {
                    map.insert(k, cv);
                }
            }
            config::ValueKind::Table(map)
        }
    };
    Some(config::Value::new(origin.as_ref(), kind))
}

fn insert_nested(
    map: &mut config::Map<String, config::Value>,
    dotted_key: &str,
    val: config::Value,
) {
    let parts: Vec<&str> = dotted_key.split('.').collect();
    insert_parts(map, &parts, val);
}

fn insert_parts(map: &mut config::Map<String, config::Value>, parts: &[&str], val: config::Value) {
    let Some((&head, tail)) = parts.split_first() else {
        return;
    };
    if tail.is_empty() {
        map.insert(head.to_string(), val);
        return;
    }
    let entry = map
        .entry(head.to_string())
        .or_insert_with(|| config::Value::new(None, config::ValueKind::Table(config::Map::new())));
    if !matches!(entry.kind, config::ValueKind::Table(_)) {
        *entry = config::Value::new(None, config::ValueKind::Table(config::Map::new()));
    }
    if let config::ValueKind::Table(ref mut sub) = entry.kind {
        insert_parts(sub, tail, val);
    }
}

fn config_path() -> String {
    std::env::var("SOUNDOME_CONFIG_PATH").unwrap_or_else(|_| String::from("./config.toml"))
}

fn build_with_db(entries: &[(String, String)]) -> Result<Config, config::ConfigError> {
    let path = config_path();
    let mut builder =
        config::Config::builder().add_source(config::File::with_name(&path).required(false));

    if !entries.is_empty() {
        builder = builder.add_source(DbConfigSource::from_entries(entries));
    }

    builder = builder.add_source(config::Environment::with_prefix("SOUNDOME").separator("__"));

    builder.build()?.try_deserialize()
}

fn collect_config_value_keys(val: &config::Value, prefix: &str, out: &mut HashSet<String>) {
    match &val.kind {
        config::ValueKind::Table(map) => {
            for (k, v) in map {
                let next = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                collect_config_value_keys(v, &next, out);
            }
        }
        _ => {
            if !prefix.is_empty() {
                out.insert(prefix.to_string());
            }
        }
    }
}

fn collect_json_keys(val: &serde_json::Value, prefix: &str, out: &mut HashSet<String>) {
    match val {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                let next = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                collect_json_keys(v, &next, out);
            }
        }
        _ => {
            if !prefix.is_empty() {
                out.insert(prefix.to_string());
            }
        }
    }
}

impl Config {
    pub fn init() -> Result<(), config::ConfigError> {
        let config = Arc::new(Self::load()?);
        if let Some(lock) = GLOBAL_CONFIG.get() {
            let mut guard = lock
                .write()
                .map_err(|_| config::ConfigError::Message("Config lock poisoned".into()))?;
            *guard = config;
            return Ok(());
        }
        GLOBAL_CONFIG
            .set(RwLock::new(config))
            .map_err(|_| config::ConfigError::Message("Failed to set global config".into()))
    }

    pub fn load() -> Result<Self, config::ConfigError> {
        build_with_db(&[])
    }

    pub fn validate_with_db(entries: &[(String, String)]) -> Result<Self, config::ConfigError> {
        build_with_db(entries)
    }

    pub fn reload_from_db(entries: &[(String, String)]) -> Result<Arc<Self>, config::ConfigError> {
        let new_cfg = Arc::new(build_with_db(entries)?);
        let lock = GLOBAL_CONFIG.get_or_init(|| RwLock::new(new_cfg.clone()));
        let mut guard = lock
            .write()
            .map_err(|_| config::ConfigError::Message("Config lock poisoned".into()))?;
        *guard = new_cfg.clone();
        Ok(new_cfg)
    }

    pub fn get() -> Arc<Self> {
        Self::try_get().expect("Config is not initialized")
    }

    pub fn try_get() -> Option<Arc<Self>> {
        let lock = GLOBAL_CONFIG.get()?;
        let guard = lock.read().ok()?;
        Some(Arc::clone(&guard))
    }

    /// Inspect which layer (`env`, `database`, `file`, `default`) supplies each known config key.
    pub fn inspect_sources(
        entries: &[(String, String)],
    ) -> Result<HashMap<String, ConfigSource>, config::ConfigError> {
        let path = config_path();

        let mut file_keys = HashSet::new();
        if let Ok(file_cfg) = config::Config::builder()
            .add_source(config::File::with_name(&path).required(false))
            .build()
        {
            if let Ok(val) = file_cfg.try_deserialize::<config::Value>() {
                collect_config_value_keys(&val, "", &mut file_keys);
            }
        }

        let mut env_keys = HashSet::new();
        if let Ok(env_cfg) = config::Config::builder()
            .add_source(config::Environment::with_prefix("SOUNDOME").separator("__"))
            .build()
        {
            if let Ok(val) = env_cfg.try_deserialize::<config::Value>() {
                collect_config_value_keys(&val, "", &mut env_keys);
            }
        }

        let db_keys: HashSet<String> = entries
            .iter()
            .map(|(k, _)| k.trim().to_string())
            .filter(|k| !k.is_empty() && is_db_allowed_key(k))
            .collect();

        let resolved = build_with_db(entries)?;
        let mut all_keys = HashSet::new();
        if let Ok(json_val) = serde_json::to_value(&resolved) {
            collect_json_keys(&json_val, "", &mut all_keys);
        }
        all_keys.extend(file_keys.iter().cloned());
        all_keys.extend(db_keys.iter().cloned());
        all_keys.extend(env_keys.iter().cloned());

        let mut sources = HashMap::with_capacity(all_keys.len());
        for key in all_keys {
            let src = if env_keys.contains(&key) {
                ConfigSource::Env
            } else if db_keys.contains(&key) {
                ConfigSource::Database
            } else if file_keys.contains(&key) {
                ConfigSource::File
            } else {
                ConfigSource::Default
            };
            sources.insert(key, src);
        }
        Ok(sources)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_loads_without_file() {
        let result = Config::load();
        assert!(
            result.is_ok(),
            "Config should load successfully even when no file exists"
        );

        let config = result.unwrap();
        assert!(
            !config.database.url.is_empty(),
            "Database URL should have a default"
        );
        assert!(
            !config.general.base_library_dir.is_empty(),
            "Base library dir should have a default"
        );
    }

    #[test]
    fn test_config_database_defaults() {
        let result = Config::load();
        assert!(result.is_ok());

        let config = result.unwrap();
        assert_eq!(config.database.url, "./data/soundome.db");
    }

    #[test]
    fn test_config_general_defaults() {
        let result = Config::load();
        assert!(result.is_ok());

        let config = result.unwrap();
        assert_eq!(config.general.base_library_dir, "./library");
        assert_eq!(config.general.temp_download_dir, "./temp");
    }

    #[test]
    fn test_db_overrides_applied_and_database_keys_excluded() {
        let entries = vec![
            (
                "downloader.audio_format".to_string(),
                "\"flac\"".to_string(),
            ),
            (
                "downloader.provider_cooldown_secs".to_string(),
                "120".to_string(),
            ),
            ("database.url".to_string(), "\"/tmp/evil.db\"".to_string()),
        ];

        let cfg = Config::validate_with_db(&entries).expect("valid db overrides");
        assert_eq!(cfg.downloader.audio_format, "flac");
        assert_eq!(cfg.downloader.provider_cooldown_secs, 120);
        // database.url must remain protected from DB overrides
        assert_eq!(cfg.database.url, "./data/soundome.db");
    }
}
