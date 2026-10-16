use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[allow(unused)]
pub struct Config {
    #[serde(default)]
    pub general: GeneralConfig,
    #[serde(default)]
    pub logs: LogsConfig,
    #[serde(default)]
    pub database: DatabaseConfig,
    #[serde(default)]
    pub providers: ProvidersConfig,
    #[serde(default)]
    pub ai: AiConfig,
    pub proxy: Option<ProxyConfig>,
    #[serde(default)]
    pub tagger: TaggerConfig,
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub playlists: PlaylistsConfig,
    #[serde(default)]
    pub downloader: DownloaderConfig,
}

// ===============================================================================
// General
// ===============================================================================

#[derive(Debug, Clone, Deserialize)]
#[allow(unused)]
pub struct GeneralConfig {
    #[serde(default = "GeneralConfig::default_base_library_dir")]
    pub base_library_dir: String,
    #[serde(default = "GeneralConfig::default_temp_download_dir")]
    pub temp_download_dir: String,
    /// Directory watched for local audio files to ingest.
    /// Files submitted via `POST /api/library/ingest` without an explicit path
    /// are resolved relative to this directory.
    /// Defaults to `./ingest`.
    /// ENV: SOUNDOME__GENERAL__INGEST_DIR
    #[serde(default = "GeneralConfig::default_ingest_dir")]
    pub ingest_dir: String,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            base_library_dir: Self::default_base_library_dir(),
            temp_download_dir: Self::default_temp_download_dir(),
            ingest_dir: Self::default_ingest_dir(),
        }
    }
}

impl GeneralConfig {
    fn default_base_library_dir() -> String {
        "./library".to_string()
    }
    fn default_temp_download_dir() -> String {
        "./temp".to_string()
    }
    fn default_ingest_dir() -> String {
        "./ingest".to_string()
    }
}

// ===============================================================================
// Logs
// ===============================================================================

#[derive(Debug, Clone, Deserialize)]
#[allow(unused)]
pub struct LogsConfig {
    #[serde(default = "LogsConfig::default_level")]
    pub level: String,
    #[serde(default)]
    pub enable_reqwest_logging: bool,
}

impl Default for LogsConfig {
    fn default() -> Self {
        Self {
            level: Self::default_level(),
            enable_reqwest_logging: false,
        }
    }
}

impl LogsConfig {
    fn default_level() -> String {
        "info".to_string()
    }
}

// ===============================================================================
// Database
// ===============================================================================

#[derive(Debug, Clone, Deserialize)]
#[allow(unused)]
pub struct DatabaseConfig {
    #[serde(default = "DatabaseConfig::default_url")]
    pub url: String,
    pub pool_size: Option<u32>,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            url: Self::default_url(),
            pool_size: None,
        }
    }
}

impl DatabaseConfig {
    fn default_url() -> String {
        "./data/soundome.db".to_string()
    }
}

// ===============================================================================
// Providers
// ===============================================================================

#[derive(Debug, Clone, Deserialize, Default)]
#[allow(unused)]
pub struct ProvidersConfig {
    pub spotify: Option<SpotifyConfig>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(unused)]
pub struct SpotifyConfig {
    pub client_id: String,
    pub client_secret: String,
}

// ===============================================================================
// AI
// ===============================================================================

#[derive(Debug, Clone, Deserialize)]
#[allow(unused)]
pub struct AiConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Ordered list of AI provider names to try. The first available provider is used;
    /// if it fails, the next one is attempted. Supported values: "ollama", "openrouter".
    #[serde(default = "AiConfig::default_provider_order")]
    pub provider_order: Vec<String>,
    pub openrouter: Option<OpenRouterConfig>,
    pub ollama: Option<OllamaConfig>,
    /// Maximum number of tracks sent to the AI in a single metadata cleanup request.
    /// Keeping this small helps the model maintain track boundaries and avoids
    /// "leaking" artist names across unrelated tracks in the same batch.
    /// ENV: SOUNDOME__AI__CLEANUP_BATCH_SIZE
    #[serde(default = "AiConfig::default_cleanup_batch_size")]
    pub cleanup_batch_size: usize,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider_order: Self::default_provider_order(),
            openrouter: None,
            ollama: None,
            cleanup_batch_size: Self::default_cleanup_batch_size(),
        }
    }
}

impl AiConfig {
    fn default_provider_order() -> Vec<String> {
        vec!["openrouter".to_string()]
    }

    fn default_cleanup_batch_size() -> usize {
        10
    }
}

#[derive(Debug, Clone, Deserialize)]
#[allow(unused)]
pub struct OpenRouterConfig {
    pub api_key: String,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub base_url: Option<String>,
    pub timeout: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(unused)]
pub struct OllamaConfig {
    /// Base URL of the Ollama instance, e.g. "http://192.168.1.10". Default: "http://localhost".
    pub host: Option<String>,
    /// Port of the Ollama instance. Default: 11434.
    pub port: Option<u16>,
    /// Model identifier, e.g. "llama3.2" or "qwen2.5:7b".
    pub model: Option<String>,
    /// HTTP request timeout in seconds.
    pub timeout: Option<u64>,
}

// ===============================================================================
// Tagger
// ===============================================================================

#[derive(Debug, Clone, Deserialize)]
#[allow(unused)]
pub struct TaggerConfig {
    /// List of enabled metadata provider names, in priority order.
    /// Supported values: "musicbrainz", "bandcamp", "spotify"
    #[serde(default = "TaggerConfig::default_providers")]
    pub metadata_providers: Vec<String>,

    /// Provider order used specifically for local-file ingest.
    /// Defaults to `["spotify", "musicbrainz", "bandcamp"]` so that Spotify's
    /// richer metadata (cover art, ISRC, track_number) takes priority over
    /// MusicBrainz when ingesting files from disk.
    /// ENV: SOUNDOME__TAGGER__INGEST_METADATA_PROVIDERS
    #[serde(default = "TaggerConfig::default_ingest_providers")]
    pub ingest_metadata_providers: Vec<String>,
}

impl Default for TaggerConfig {
    fn default() -> Self {
        Self {
            metadata_providers: Self::default_providers(),
            ingest_metadata_providers: Self::default_ingest_providers(),
        }
    }
}

impl TaggerConfig {
    fn default_providers() -> Vec<String> {
        vec![
            "musicbrainz".to_string(),
            "bandcamp".to_string(),
            "spotify".to_string(),
        ]
    }

    fn default_ingest_providers() -> Vec<String> {
        vec![
            "spotify".to_string(),
            "musicbrainz".to_string(),
            "bandcamp".to_string(),
        ]
    }
}

// ===============================================================================
// Proxy
// ===============================================================================

#[derive(Debug, Clone, Deserialize)]
#[allow(unused)]
pub struct ProxyConfig {
    pub enabled: bool,
    pub urls: Vec<String>, // List of proxy URLs with embedded credentials if needed
    pub strategy: Option<ProxyStrategy>, // Proxy rotation strategy
    pub no_proxy: Option<Vec<String>>, // List of domains to exclude from proxy
}

#[derive(Debug, Clone, Deserialize)]
#[allow(unused)]
pub enum ProxyStrategy {
    #[serde(rename = "round_robin")]
    RoundRobin,
    #[serde(rename = "random")]
    Random,
    #[serde(rename = "sticky_per_hour")]
    StickyPerHour,
    #[serde(rename = "first_available")]
    FirstAvailable,
}

// ===============================================================================
// Server
// ===============================================================================

/// Optional server binding overrides. When omitted, Rocket.toml values apply.
#[derive(Debug, Clone, Deserialize, Default)]
#[allow(unused)]
pub struct ServerConfig {
    /// IP address or hostname to bind. E.g. "0.0.0.0" or "127.0.0.1".
    /// ENV: SOUNDOME__SERVER__HOST
    pub host: Option<String>,
    /// TCP port to listen on.
    /// ENV: SOUNDOME__SERVER__PORT
    pub port: Option<u16>,
}

// ===============================================================================
// Playlists
// ===============================================================================

/// Configuration for playlist-related features.
#[derive(Debug, Clone, Deserialize, Default)]
#[allow(unused)]
pub struct PlaylistsConfig {
    /// Output root where `.m3u8` playlist files are grouped by platform and owner.
    /// May be relative (to the working directory) or absolute.
    /// Defaults to `{base_library_dir}/.playlists/` when absent.
    pub m3u8_dir: Option<String>,
}

// ===============================================================================
// Downloader
// ===============================================================================

/// Configuration for external downloader tools (currently: yt-dlp).
#[derive(Debug, Clone, Deserialize, Default)]
#[allow(unused)]
pub struct DownloaderConfig {
    #[serde(default)]
    pub ytdlp: YtDlpConfig,
}

/// Allows overriding the `yt-dlp` binary embedded in the Docker image with a
/// custom build (e.g. a nightly release that contains a fix for a YouTube
/// countermeasure) without rebuilding/redeploying the image.
///
/// When `binary_url` is set, Soundome downloads the binary once at startup,
/// caches it under `{database_dir}/bin/`, and uses it instead of the `yt-dlp`
/// found on `PATH`. Changing `binary_url` (e.g. bumping to a newer nightly)
/// only requires restarting the container, not rebuilding it.
///
/// If the download or checksum verification fails, Soundome logs an error and
/// falls back to the `yt-dlp` binary on `PATH`.
///
/// ENV: SOUNDOME__DOWNLOADER__YTDLP__BINARY_URL / SOUNDOME__DOWNLOADER__YTDLP__SHA256
#[derive(Debug, Clone, Deserialize, Default)]
#[allow(unused)]
pub struct YtDlpConfig {
    /// URL to a static yt-dlp binary release asset (e.g. a `yt-dlp_musllinux`
    /// GitHub release asset, or a nightly build). Downloaded once per
    /// distinct URL and cached on disk across restarts.
    pub binary_url: Option<String>,
    /// Optional sha256 checksum (hex) of the binary at `binary_url`. Strongly
    /// recommended: without it, a warning is logged and the download is used
    /// unverified.
    pub sha256: Option<String>,
}
