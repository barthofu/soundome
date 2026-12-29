use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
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

impl Config {
    /// Where the SoundCloud `oauth_token` cookie submitted through the UI is
    /// stored. Kept next to the database so it survives restarts and lands on
    /// the same mounted volume in Docker.
    pub fn soundcloud_cookies_path(&self) -> PathBuf {
        Path::new(&self.database.url)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("soundcloud_cookies.txt")
    }

    /// The file to hand yt-dlp via `--cookies` for YouTube downloads, if any.
    ///
    /// Uses `downloader.youtube_cookies_file` when set, falling back to the
    /// shared `downloader.cookies_file`. Never falls back to SoundCloud's
    /// `soundcloud_cookies.txt`.
    pub fn resolved_youtube_cookies_file(&self) -> Option<PathBuf> {
        self.downloader
            .youtube_cookies_file
            .as_deref()
            .or(self.downloader.cookies_file.as_deref())
            .map(PathBuf::from)
    }

    /// The file to hand yt-dlp via `--cookies` for SoundCloud downloads, if any.
    ///
    /// Precedence: `downloader.soundcloud_cookies_file` ->
    /// `downloader.cookies_file` -> UI-stored `soundcloud_cookies.txt`.
    pub fn resolved_soundcloud_cookies_file(&self) -> Option<PathBuf> {
        if let Some(explicit) = self
            .downloader
            .soundcloud_cookies_file
            .as_deref()
            .or(self.downloader.cookies_file.as_deref())
        {
            return Some(PathBuf::from(explicit));
        }
        let stored = self.soundcloud_cookies_path();
        stored.is_file().then_some(stored)
    }

    /// Where Spotify app credentials submitted through the UI are stored.
    /// Kept beside the SoundCloud session for the same reasons.
    pub fn spotify_credentials_path(&self) -> PathBuf {
        Path::new(&self.database.url)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("spotify_credentials.json")
    }

    /// Directory holding librespot's reusable Spotify credentials blob
    /// (`credentials.json`). Kept beside the database for the same reasons as
    /// the other stored credentials: it survives restarts and lands on the same
    /// mounted volume in Docker.
    pub fn librespot_cache_dir(&self) -> PathBuf {
        Path::new(&self.database.url)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("spotify_librespot")
    }

    /// Where Last.fm API credentials (key + shared secret) submitted through the
    /// UI are stored. Kept beside the other stored credentials.
    pub fn lastfm_credentials_path(&self) -> PathBuf {
        Path::new(&self.database.url)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("lastfm_credentials.json")
    }

    /// Where the connected Last.fm user session (session key + username) is
    /// stored. The session key does not expire, so this persists the login.
    pub fn lastfm_session_path(&self) -> PathBuf {
        Path::new(&self.database.url)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("lastfm_session.json")
    }
}

// ===============================================================================
// General
// ===============================================================================

#[derive(Debug, Clone, Deserialize, Serialize)]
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

    /// Max parallel workers preparing files (tag-read + hash + fingerprint) during
    /// batch ingest. 0 = auto (CPU count, clamped). The DB commit stays serial.
    /// ENV: SOUNDOME__GENERAL__INGEST_CONCURRENCY
    #[serde(default = "GeneralConfig::default_ingest_concurrency")]
    pub ingest_concurrency: usize,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            base_library_dir: Self::default_base_library_dir(),
            temp_download_dir: Self::default_temp_download_dir(),
            ingest_dir: Self::default_ingest_dir(),
            ingest_concurrency: Self::default_ingest_concurrency(),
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
    fn default_ingest_concurrency() -> usize {
        0
    }
}

// ===============================================================================
// Logs
// ===============================================================================

#[derive(Debug, Clone, Deserialize, Serialize)]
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

#[derive(Debug, Clone, Deserialize, Serialize)]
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

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[allow(unused)]
pub struct ProvidersConfig {
    pub spotify: Option<SpotifyConfig>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[allow(unused)]
pub struct SpotifyConfig {
    pub client_id: String,
    pub client_secret: String,
}

// ===============================================================================
// AI
// ===============================================================================

#[derive(Debug, Clone, Deserialize, Serialize)]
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

#[derive(Debug, Clone, Deserialize, Serialize)]
#[allow(unused)]
pub struct OpenRouterConfig {
    pub api_key: String,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub base_url: Option<String>,
    pub timeout: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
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

#[derive(Debug, Clone, Deserialize, Serialize)]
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

    /// Optional AcoustID API key (application key) used as an acoustic-fingerprint
    /// fallback when text-based metadata enrichment cannot find an exact match.
    /// ENV: SOUNDOME__TAGGER__ACOUSTID_API_KEY
    #[serde(default)]
    pub acoustid_api_key: Option<String>,

    /// Optional Soundex metadata server base URL (e.g. `http://localhost:8080`).
    /// Enabled when `"soundex"` is listed in `metadata_providers`.
    /// ENV: SOUNDOME__TAGGER__SOUNDEX_URL
    #[serde(default)]
    pub soundex_url: Option<String>,

    /// Optional Soundex API token (`sdx_live_...` or `sdx_anon_...`) for
    /// community submissions. When omitted and `soundex_contribute` is true,
    /// Soundome automatically registers an anonymous Soundex client token.
    /// ENV: SOUNDOME__TAGGER__SOUNDEX_TOKEN
    #[serde(default)]
    pub soundex_token: Option<String>,

    /// Whether Soundome may contribute discovered tracks/links to Soundex
    /// (using `soundex_token` if set, or an auto-registered anonymous token).
    /// ENV: SOUNDOME__TAGGER__SOUNDEX_CONTRIBUTE
    #[serde(default = "TaggerConfig::default_true")]
    pub soundex_contribute: bool,

    /// Fetch synchronized `.lrc` lyrics from LRCLIB after finalizing a track.
    /// Defaults to `true`.
    /// ENV: SOUNDOME__TAGGER__FETCH_LYRICS
    #[serde(default = "TaggerConfig::default_true")]
    pub fetch_lyrics: bool,
}

impl Default for TaggerConfig {
    fn default() -> Self {
        Self {
            metadata_providers: Self::default_providers(),
            ingest_metadata_providers: Self::default_ingest_providers(),
            acoustid_api_key: None,
            soundex_url: None,
            soundex_token: None,
            soundex_contribute: true,
            fetch_lyrics: true,
        }
    }
}

impl TaggerConfig {
    fn default_true() -> bool {
        true
    }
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

#[derive(Debug, Clone, Deserialize, Serialize)]
#[allow(unused)]
pub struct ProxyConfig {
    pub enabled: bool,
    pub urls: Vec<String>, // List of proxy URLs with embedded credentials if needed
    pub strategy: Option<ProxyStrategy>, // Proxy rotation strategy
    pub no_proxy: Option<Vec<String>>, // List of domains to exclude from proxy
}

#[derive(Debug, Clone, Deserialize, Serialize)]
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
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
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
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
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

/// Configuration for downloader tools and audio quality/format options.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[allow(unused)]
pub struct DownloaderConfig {
    #[serde(default)]
    pub ytdlp: YtDlpConfig,

    /// Output audio format. `"best"` (default) keeps the best *taggable* source
    /// audio without re-encoding.
    /// ENV: SOUNDOME__DOWNLOADER__AUDIO_FORMAT
    #[serde(default = "DownloaderConfig::default_audio_format")]
    pub audio_format: String,

    /// yt-dlp `--audio-quality` value (`"0"` = best VBR ... `"9"` = worst).
    /// Only applied when `audio_format` forces a transcode.
    /// ENV: SOUNDOME__DOWNLOADER__AUDIO_QUALITY
    #[serde(default = "DownloaderConfig::default_audio_quality")]
    pub audio_quality: String,

    /// Prefer a SoundCloud uploader's downloadable original file (often FLAC)
    /// over the streamed transcodes.
    /// ENV: SOUNDOME__DOWNLOADER__PREFER_ORIGINAL
    #[serde(default = "DownloaderConfig::default_prefer_original")]
    pub prefer_original: bool,

    /// Re-download a track already in the library when the source can supply
    /// better audio.
    /// ENV: SOUNDOME__DOWNLOADER__UPGRADE_EXISTING
    #[serde(default = "DownloaderConfig::default_upgrade_existing")]
    pub upgrade_existing: bool,

    /// How much better a lossy source must be before it replaces a lossy file,
    /// as a ratio of the stored bitrate. Lossless always wins regardless.
    /// ENV: SOUNDOME__DOWNLOADER__UPGRADE_BITRATE_MARGIN
    #[serde(default = "DownloaderConfig::default_upgrade_bitrate_margin")]
    pub upgrade_bitrate_margin: f32,

    /// Optional explicit override for direct Spotify audio download via librespot.
    /// When `Some(true/false)`, this config/env value takes priority over the
    /// dynamic UI toggle. When `None` (default), the dynamic UI toggle applies
    /// (which defaults to `false` due to `librespot#1649`).
    /// ENV: SOUNDOME__DOWNLOADER__PREFER_SPOTIFY_AUDIO
    #[serde(default)]
    pub prefer_spotify_audio: Option<bool>,

    /// Fallback to YouTube / YT Music matching via yt-dlp when Spotify direct
    /// audio (librespot) is unavailable or fails (e.g. librespot#1649).
    /// Defaults to `true`.
    /// ENV: SOUNDOME__DOWNLOADER__ALLOW_YOUTUBE_FOR_SPOTIFY
    #[serde(default = "DownloaderConfig::default_allow_youtube_for_spotify")]
    pub allow_youtube_for_spotify: bool,

    /// Require the 256k AAC master (itag 141) for YouTube downloads.
    /// ENV: SOUNDOME__DOWNLOADER__YOUTUBE_REQUIRE_256K
    #[serde(default)]
    pub youtube_require_256k: bool,

    /// Path to a Netscape-format cookies file passed to yt-dlp `--cookies`
    /// when no platform-specific cookies file is configured.
    /// ENV: SOUNDOME__DOWNLOADER__COOKIES_FILE
    pub cookies_file: Option<String>,

    /// Path to a Netscape-format cookies file passed to yt-dlp `--cookies`
    /// for YouTube / YT Music downloads (overrides `cookies_file`).
    /// ENV: SOUNDOME__DOWNLOADER__YOUTUBE_COOKIES_FILE
    pub youtube_cookies_file: Option<String>,

    /// Path to a Netscape-format cookies file passed to yt-dlp `--cookies`
    /// for SoundCloud downloads (overrides `cookies_file` and the UI-stored
    /// `soundcloud_cookies.txt`).
    /// ENV: SOUNDOME__DOWNLOADER__SOUNDCLOUD_COOKIES_FILE
    pub soundcloud_cookies_file: Option<String>,

    /// Ordered list of download provider names to try when resolving audio
    /// (e.g. for Spotify tracks or fallback chains).
    /// Supported values: "slskd" (or "soulseek"), "spotify", "youtube_music", "youtube".
    /// ENV: SOUNDOME__DOWNLOADER__PROVIDER_ORDER
    #[serde(default = "DownloaderConfig::default_provider_order")]
    pub provider_order: Vec<String>,

    /// How long (in seconds) a provider is placed in cooldown after hitting a
    /// rate-limit or bot-detection block (`Error::ProviderBusy`). Defaults to 900s (15 min).
    /// ENV: SOUNDOME__DOWNLOADER__PROVIDER_COOLDOWN_SECS
    #[serde(default = "DownloaderConfig::default_provider_cooldown_secs")]
    pub provider_cooldown_secs: u64,

    /// Optional Soulseek (slskd) provider configuration.
    #[serde(default)]
    pub slskd: SlskdConfig,

    /// Optional deemix (Deezer) provider configuration.
    #[serde(default)]
    pub deemix: DeemixConfig,

    /// Audio quality profile, post-download validation, and background auto-upgrades.
    #[serde(default)]
    pub quality: QualityConfig,
}

impl Default for DownloaderConfig {
    fn default() -> Self {
        Self {
            ytdlp: YtDlpConfig::default(),
            audio_format: Self::default_audio_format(),
            audio_quality: Self::default_audio_quality(),
            prefer_original: Self::default_prefer_original(),
            upgrade_existing: Self::default_upgrade_existing(),
            upgrade_bitrate_margin: Self::default_upgrade_bitrate_margin(),
            prefer_spotify_audio: None,
            allow_youtube_for_spotify: Self::default_allow_youtube_for_spotify(),
            youtube_require_256k: false,
            cookies_file: None,
            youtube_cookies_file: None,
            soundcloud_cookies_file: None,
            provider_order: Self::default_provider_order(),
            provider_cooldown_secs: Self::default_provider_cooldown_secs(),
            slskd: SlskdConfig::default(),
            deemix: DeemixConfig::default(),
            quality: QualityConfig::default(),
        }
    }
}

impl DownloaderConfig {
    fn default_audio_format() -> String {
        "best".to_string()
    }
    fn default_audio_quality() -> String {
        "0".to_string()
    }
    fn default_prefer_original() -> bool {
        true
    }
    fn default_upgrade_existing() -> bool {
        true
    }
    fn default_upgrade_bitrate_margin() -> f32 {
        1.15
    }
    fn default_allow_youtube_for_spotify() -> bool {
        true
    }
    fn default_provider_order() -> Vec<String> {
        vec![
            "slskd".to_string(),
            "deemix".to_string(),
            "spotify".to_string(),
            "youtube_music".to_string(),
            "youtube".to_string(),
        ]
    }
    fn default_provider_cooldown_secs() -> u64 {
        900
    }

    /// True when the source codec is kept as-is (no re-encode).
    pub fn is_native(&self) -> bool {
        let f = self.audio_format.trim();
        f.is_empty() || f.eq_ignore_ascii_case("best")
    }

    /// The yt-dlp `-f` format selector.
    pub fn format_selector(&self) -> String {
        if self.is_native() {
            let mut parts: Vec<&str> = Vec::new();
            if self.prefer_original {
                parts.extend([
                    "download[ext=flac]",
                    "download[ext=wav]",
                    "download[ext=aiff]",
                    "download[ext=aif]",
                    "download[ext=m4a]",
                    "download[ext=mp3]",
                ]);
            }
            parts.extend(["bestaudio[ext=m4a]", "bestaudio[ext=mp3]"]);
            parts.join("/")
        } else if self.prefer_original {
            "download/bestaudio/best".to_string()
        } else {
            "bestaudio/best".to_string()
        }
    }

    /// `Some((codec, quality))` when a transcode is requested, otherwise `None`.
    pub fn transcode_target(&self) -> Option<(&str, &str)> {
        if self.is_native() {
            None
        } else {
            Some((self.audio_format.trim(), self.audio_quality.trim()))
        }
    }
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
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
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

/// Configuration for the Soulseek (`slskd`) download provider.
///
/// ENV: `SOUNDOME__DOWNLOADER__SLSKD__*`
#[derive(Debug, Clone, Deserialize, Serialize)]
#[allow(unused)]
pub struct SlskdConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Base URL of the slskd instance, e.g. `"http://localhost:5030"`.
    pub url: Option<String>,
    /// API key configured in `slskd.yml` (`web.authentication.api_keys`).
    pub api_key: Option<String>,
    /// Directory where `slskd` writes completed downloads as seen by Soundome.
    /// Used when `slskd` and Soundome share a filesystem / Docker volume.
    pub download_dir: Option<String>,
    /// Optional path prefix as seen by `slskd` (e.g. `"/downloads"`), mapped to
    /// `local_path_prefix` on the Soundome host.
    pub remote_path_prefix: Option<String>,
    /// Local path prefix on the Soundome host corresponding to `remote_path_prefix`.
    pub local_path_prefix: Option<String>,
    /// Search timeout in seconds. Defaults to 15.
    #[serde(default = "SlskdConfig::default_search_timeout_secs")]
    pub search_timeout_secs: u64,
    /// Transfer completion timeout in seconds. Defaults to 300.
    #[serde(default = "SlskdConfig::default_download_timeout_secs")]
    pub download_timeout_secs: u64,
    /// Maximum time in seconds to wait while a transfer remains queued remotely before
    /// cancelling and falling back to another provider. Defaults to 25.
    #[serde(default = "SlskdConfig::default_queue_timeout_secs")]
    pub queue_timeout_secs: u64,
    /// Maximum remote peer queue length accepted when the peer has no free upload slot.
    /// Defaults to `Some(100)` (`0` or `None` disables the limit).
    #[serde(default = "SlskdConfig::default_max_queue_length")]
    pub max_queue_length: Option<u32>,
    /// Minimum accepted bitrate in kbps for lossy files (e.g. 256 or 320).
    pub min_bitrate_kbps: Option<u32>,
    /// Prefer lossless files (FLAC/WAV/AIFF/ALAC) over lossy ones. Defaults to `true`.
    #[serde(default = "SlskdConfig::default_prefer_lossless")]
    pub prefer_lossless: bool,
    /// Prefer lossy (compressed) files over lossless ones. Defaults to `false`.
    /// Ignored when `prefer_lossless` is `true`. Setting both to `false` keeps the neutral scoring.
    #[serde(default)]
    pub prefer_compressed: bool,
}

impl Default for SlskdConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            url: None,
            api_key: None,
            download_dir: None,
            remote_path_prefix: None,
            local_path_prefix: None,
            search_timeout_secs: Self::default_search_timeout_secs(),
            download_timeout_secs: Self::default_download_timeout_secs(),
            queue_timeout_secs: Self::default_queue_timeout_secs(),
            max_queue_length: Self::default_max_queue_length(),
            min_bitrate_kbps: None,
            prefer_lossless: Self::default_prefer_lossless(),
            prefer_compressed: false,
        }
    }
}

impl SlskdConfig {
    fn default_search_timeout_secs() -> u64 {
        15
    }
    fn default_download_timeout_secs() -> u64 {
        300
    }
    fn default_queue_timeout_secs() -> u64 {
        25
    }
    fn default_max_queue_length() -> Option<u32> {
        Some(100)
    }
    fn default_prefer_lossless() -> bool {
        true
    }

    pub fn is_configured(&self) -> bool {
        self.enabled
            && self.url.as_deref().is_some_and(|s| !s.trim().is_empty())
            && self
                .api_key
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }
}

/// Configuration for the `deemix` (Deezer) download provider.
///
/// ENV: `SOUNDOME__DOWNLOADER__DEEMIX__*`
#[derive(Debug, Clone, Deserialize, Serialize)]
#[allow(unused)]
pub struct DeemixConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Base URL of the deemix instance, e.g. `"http://localhost:6595"`.
    pub url: Option<String>,
    /// Optional Deezer ARL token. When omitted, Soundome uses the session
    /// already logged in on the deemix server (or its `singleUser.arl`).
    pub arl: Option<String>,
    /// Target Deezer bitrate code: `9` = FLAC (default), `3` = MP3 320, `1` = MP3 128.
    #[serde(default = "DeemixConfig::default_bitrate")]
    pub bitrate: u8,
    /// Directory where `deemix` writes completed downloads as seen by Soundome.
    pub download_dir: Option<String>,
    /// Optional path prefix as seen by `deemix` (e.g. `"/downloads"`), mapped to
    /// `local_path_prefix` on the Soundome host.
    pub remote_path_prefix: Option<String>,
    /// Local path prefix on the Soundome host corresponding to `remote_path_prefix`.
    pub local_path_prefix: Option<String>,
    /// Download completion timeout in seconds. Defaults to 180.
    #[serde(default = "DeemixConfig::default_download_timeout_secs")]
    pub download_timeout_secs: u64,
}

impl Default for DeemixConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            url: None,
            arl: None,
            bitrate: Self::default_bitrate(),
            download_dir: None,
            remote_path_prefix: None,
            local_path_prefix: None,
            download_timeout_secs: Self::default_download_timeout_secs(),
        }
    }
}

impl DeemixConfig {
    fn default_bitrate() -> u8 {
        9
    }
    fn default_download_timeout_secs() -> u64 {
        180
    }

    pub fn is_configured(&self) -> bool {
        self.enabled && self.url.as_deref().is_some_and(|s| !s.trim().is_empty())
    }
}

/// Audio quality profile and post-download validation rules.
///
/// ENV: `SOUNDOME__DOWNLOADER__QUALITY__*`
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[allow(unused)]
pub struct QualityConfig {
    /// Minimum accepted bitrate in kbps for lossy downloads (e.g. `192` or `256`).
    /// Downloads below this threshold are routed to manual validation.
    pub minimum_bitrate_kbps: Option<u32>,
    /// Require lossless audio; lossy downloads are routed to manual validation.
    #[serde(default)]
    pub require_lossless: bool,
    /// Maximum allowed difference (in seconds) between expected track duration
    /// and the downloaded audio file before routing to manual validation.
    #[serde(default = "QualityConfig::default_max_duration_diff_secs")]
    pub max_duration_diff_secs: i32,
    /// Probe every staged audio file with `symphonia` to ensure it is readable.
    #[serde(default = "QualityConfig::default_validate_container")]
    pub validate_container: bool,
    /// Background automatic quality upgrade settings (opt-out by default).
    #[serde(default)]
    pub auto_upgrade: AutoUpgradeConfig,
}

impl Default for QualityConfig {
    fn default() -> Self {
        Self {
            minimum_bitrate_kbps: None,
            require_lossless: false,
            max_duration_diff_secs: Self::default_max_duration_diff_secs(),
            validate_container: Self::default_validate_container(),
            auto_upgrade: AutoUpgradeConfig::default(),
        }
    }
}

impl QualityConfig {
    fn default_max_duration_diff_secs() -> i32 {
        12
    }
    fn default_validate_container() -> bool {
        true
    }
}

/// Automatic background quality upgrade settings.
///
/// Disabled (`enabled = false`) by default (opt-in / opt-out safe default).
/// ENV: `SOUNDOME__DOWNLOADER__QUALITY__AUTO_UPGRADE__*`
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[allow(unused)]
pub struct AutoUpgradeConfig {
    /// Enable background quality upgrades. Defaults to `false`.
    #[serde(default)]
    pub enabled: bool,
    /// Target lossless quality when upgrading. Defaults to `true`.
    #[serde(default = "AutoUpgradeConfig::default_target_lossless")]
    pub target_lossless: bool,
    /// Minimum bitrate (kbps) to target when `target_lossless` is `false` (or as floor).
    #[serde(default = "AutoUpgradeConfig::default_min_bitrate_kbps")]
    pub min_bitrate_kbps: u32,
    /// Maximum number of tracks to attempt per sweep. Defaults to `20`.
    #[serde(default = "AutoUpgradeConfig::default_max_tracks_per_sweep")]
    pub max_tracks_per_sweep: usize,
    /// Ordered list of providers used for quality upgrades.
    #[serde(default = "AutoUpgradeConfig::default_providers")]
    pub providers: Vec<String>,
}

impl Default for AutoUpgradeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            target_lossless: Self::default_target_lossless(),
            min_bitrate_kbps: Self::default_min_bitrate_kbps(),
            max_tracks_per_sweep: Self::default_max_tracks_per_sweep(),
            providers: Self::default_providers(),
        }
    }
}

impl AutoUpgradeConfig {
    fn default_target_lossless() -> bool {
        true
    }
    fn default_min_bitrate_kbps() -> u32 {
        320
    }
    fn default_max_tracks_per_sweep() -> usize {
        20
    }
    fn default_providers() -> Vec<String> {
        vec!["slskd".to_string(), "deemix".to_string()]
    }
}
