use std::sync::Arc;

use diesel::SqliteConnection;
use shared::{
    models::{
        AiCleanupLogEntry, Album, Artist, DataQualityEntityType, DedupIgnoreEntry, Playlist,
        ReferenceAuditResult, StructuralFinding, SyncSchedule, SyncSettings, Task, Track,
    },
    types::SoundomeResult,
};

pub struct RepositoryLayer {
    pub track: Arc<dyn TrackRepository>,
    pub album: Arc<dyn AlbumRepository>,
    pub artist: Arc<dyn ArtistRepository>,
    pub playlist: Arc<dyn PlaylistRepository>,
    pub task: Arc<dyn TaskRepository>,
    pub sync_schedule: Arc<dyn SyncScheduleRepository>,
    pub sync_settings: Arc<dyn SyncSettingsRepository>,
    pub data_quality: Arc<dyn DataQualityRepository>,
    pub app_setting: Arc<dyn AppSettingRepository>,
}

// ================================================================================================
// Pagination / search / sort — shared shapes for list endpoints
// ================================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

impl SortDir {
    pub fn as_sql(&self) -> &'static str {
        match self {
            SortDir::Asc => "ASC",
            SortDir::Desc => "DESC",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackSortBy {
    Title,
    Artist,
    Album,
    Date,
    Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlbumSortBy {
    Title,
    Date,
    Artist,
    TrackCount,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtistSortBy {
    Name,
    TrackCount,
    AlbumCount,
}

/// A page of results plus the total row count matching the same filters
/// (used by the frontend to know when it has reached the end of a list).
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: i64,
}

#[derive(Debug, Clone)]
pub struct TrackQuery {
    pub offset: i64,
    pub limit: i64,
    /// Matches against title OR any linked artist's name.
    pub search: Option<String>,
    pub sort_by: TrackSortBy,
    pub sort_dir: SortDir,
    /// `Some(true)`/`Some(false)` restricts to validated/pending tracks; `None` = all.
    pub needs_validation: Option<bool>,
    /// Optional rating filter (`Liked` / `Disliked`).
    pub rating: Option<shared::models::Rating>,
    /// When `true`, restricts to lossless audio file extensions (`.flac`, `.wav`, `.wave`, `.aiff`, `.alac`).
    pub lossless_only: bool,
}

#[derive(Debug, Clone)]
pub struct AlbumQuery {
    pub offset: i64,
    pub limit: i64,
    /// Matches against title OR any linked artist's name.
    pub search: Option<String>,
    pub sort_by: AlbumSortBy,
    pub sort_dir: SortDir,
}

#[derive(Debug, Clone)]
pub struct ArtistQuery {
    pub offset: i64,
    pub limit: i64,
    pub search: Option<String>,
    pub sort_by: ArtistSortBy,
    pub sort_dir: SortDir,
}

#[derive(Debug, Clone)]
pub struct PlaylistQuery {
    pub offset: i64,
    pub limit: i64,
    pub search: Option<String>,
    pub source: Option<String>,
    pub owner: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PlaylistFilterOptions {
    pub sources: Vec<String>,
    pub owners: Vec<String>,
    pub has_unknown_owner: bool,
}

/// Lightweight `(id, name)` pair used by the duplicate-detection ("find similar")
/// workflow, which needs every row's identity but none of its heavy fields.
#[derive(Debug, Clone)]
pub struct NamePair {
    pub id: i32,
    pub name: String,
}

// ================================================================================================

pub trait TrackRepository: Send + Sync {
    fn get_by_id(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<Track>;
    fn get_all(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<Track>>;
    fn create(&self, conn: &mut SqliteConnection, new_track: &Track) -> SoundomeResult<Track>;
    fn update(
        &self,
        conn: &mut SqliteConnection,
        id: i32,
        updated_track: &Track,
    ) -> SoundomeResult<Track>;
    fn delete(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<()>;

    fn get_recent(&self, conn: &mut SqliteConnection, limit: i64) -> SoundomeResult<Vec<Track>>;
    fn get_pending_validations(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<Track>>;
    fn get_by_url(&self, conn: &mut SqliteConnection, url: &str) -> SoundomeResult<Track>;
    fn count(&self, conn: &mut SqliteConnection) -> SoundomeResult<i64>;
    fn count_pending_validations(&self, conn: &mut SqliteConnection) -> SoundomeResult<i64>;
    /// Set (or clear, with `None`) the user's like/dislike rating for a track.
    fn set_rating(
        &self,
        conn: &mut SqliteConnection,
        id: i32,
        rating: Option<shared::models::Rating>,
    ) -> SoundomeResult<()>;
    /// All non-null ratings as `(track_id, rating)` pairs.
    fn get_ratings(
        &self,
        conn: &mut SqliteConnection,
    ) -> SoundomeResult<Vec<(i32, shared::models::Rating)>>;
    /// Fetch stored acoustic-fingerprint references as `(track_id, encoded_fingerprint)`
    /// for tracks whose duration is within `[min_secs, max_secs]` or unknown.
    fn fingerprint_candidates(
        &self,
        conn: &mut SqliteConnection,
        min_secs: i32,
        max_secs: i32,
    ) -> SoundomeResult<Vec<(i32, String)>>;
    /// Count tracks whose `file_path` equals `file_path`, optionally excluding one id.
    fn count_by_file_path(
        &self,
        conn: &mut SqliteConnection,
        file_path: &str,
        exclude_id: Option<i32>,
    ) -> SoundomeResult<i64>;
    fn create_references(
        &self,
        conn: &mut SqliteConnection,
        track_id: i32,
        references: &[shared::models::Reference],
    ) -> SoundomeResult<()>;
    /// Replace all references for a track (delete existing, then insert provided ones)
    fn set_references(
        &self,
        conn: &mut SqliteConnection,
        track_id: i32,
        references: &[shared::models::Reference],
    ) -> SoundomeResult<()>;
    /// Look up a track by its `soundome_id` anchor UUID.
    fn get_by_soundome_id(
        &self,
        conn: &mut SqliteConnection,
        soundome_id: &str,
    ) -> SoundomeResult<Option<Track>>;
    /// Return all tracks that have a non-null `file_path` (i.e. finalized tracks).
    fn get_all_finalized(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<Track>>;
    /// Delete a single reference row by its own ID.
    fn delete_reference(&self, conn: &mut SqliteConnection, ref_id: i32) -> SoundomeResult<()>;
    /// Paginated, searched, sorted, filtered listing for the library UI.
    /// Returns the hydrated page plus the total count matching the same filters.
    fn get_page(
        &self,
        conn: &mut SqliteConnection,
        query: TrackQuery,
    ) -> SoundomeResult<Page<Track>>;
    /// All tracks linked to a given artist (used by the artist drill-down view).
    fn get_by_artist(
        &self,
        conn: &mut SqliteConnection,
        artist_id: i32,
    ) -> SoundomeResult<Vec<Track>>;
    /// All tracks linked to a given album (used by the album drill-down view).
    fn get_by_album(
        &self,
        conn: &mut SqliteConnection,
        album_id: i32,
    ) -> SoundomeResult<Vec<Track>>;
    /// Merge source tracks into `target_id`, applying the already-selected
    /// quality winner's metadata/references while preserving playlist links.
    fn merge_into(
        &self,
        conn: &mut SqliteConnection,
        source_ids: &[i32],
        target_id: i32,
        merged_track: &Track,
    ) -> SoundomeResult<()>;
    // /// Find a track by unique fields (e.g. title + artists + album)
    // fn find_by_unique_fields(&self, conn: &mut SqliteConnection, track: &Track) -> SoundomeResult<Option<Track>>;
}

pub trait AlbumRepository: Send + Sync {
    fn get_by_id(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<Album>;
    fn get_all(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<Album>>;
    fn create(&self, conn: &mut SqliteConnection, new_album: &Album) -> SoundomeResult<Album>;
    fn update(
        &self,
        conn: &mut SqliteConnection,
        id: i32,
        updated_album: &Album,
    ) -> SoundomeResult<Album>;
    fn delete(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<()>;

    fn get_by_url(&self, conn: &mut SqliteConnection, url: &str) -> SoundomeResult<Album>;
    fn create_references(
        &self,
        conn: &mut SqliteConnection,
        album_id: i32,
        references: &[shared::models::Reference],
    ) -> SoundomeResult<()>;
    fn create_or_ignore(&self, conn: &mut SqliteConnection, album: &Album)
        -> SoundomeResult<Album>;
    fn count(&self, conn: &mut SqliteConnection) -> SoundomeResult<i64>;
    /// Count the number of tracks linked to this album.
    fn count_tracks(&self, conn: &mut SqliteConnection, album_id: i32) -> SoundomeResult<i64>;
    /// Find an existing album by title **and** primary artist name(s).
    ///
    /// Returns the first album whose normalised title matches **and** whose
    /// artist set intersects with `artist_names` (case-insensitive).  Returns
    /// `None` when no such album exists.
    fn find_by_title_and_artists(
        &self,
        conn: &mut SqliteConnection,
        title: &str,
        artist_names: &[String],
    ) -> SoundomeResult<Option<Album>>;
    /// Replace all references for an album (delete existing, then insert provided ones)
    fn set_references(
        &self,
        conn: &mut SqliteConnection,
        album_id: i32,
        references: &[shared::models::Reference],
    ) -> SoundomeResult<()>;
    /// Delete a single reference row by its own ID.
    fn delete_reference(&self, conn: &mut SqliteConnection, ref_id: i32) -> SoundomeResult<()>;
    // /// Find an album by unique fields (e.g. title + artists + date)
    // fn find_by_unique_fields(&self, conn: &mut SqliteConnection, album: &Album) -> SoundomeResult<Option<Album>>;
    /// Merge all source albums into `target_id`: re-point tracks, artist relations, and references, then delete sources.
    fn merge_into(
        &self,
        conn: &mut SqliteConnection,
        source_ids: &[i32],
        target_id: i32,
    ) -> SoundomeResult<()>;
    /// Paginated, searched, sorted listing for the library UI.
    fn get_page(
        &self,
        conn: &mut SqliteConnection,
        query: AlbumQuery,
    ) -> SoundomeResult<Page<Album>>;
    /// Lightweight `(id, title)` pairs for every album — used by the duplicate-detection workflow.
    fn get_names(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<NamePair>>;
    /// All albums linked to a given artist (used by the artist drill-down view).
    fn get_by_artist(
        &self,
        conn: &mut SqliteConnection,
        artist_id: i32,
    ) -> SoundomeResult<Vec<Album>>;
}

pub trait ArtistRepository: Send + Sync {
    fn get_by_id(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<Artist>;
    fn get_all(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<Artist>>;
    fn create(&self, conn: &mut SqliteConnection, new_artist: &Artist) -> SoundomeResult<Artist>;
    fn update(
        &self,
        conn: &mut SqliteConnection,
        id: i32,
        updated_artist: &Artist,
    ) -> SoundomeResult<Artist>;
    fn delete(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<()>;

    fn get_by_url(&self, conn: &mut SqliteConnection, url: &str) -> SoundomeResult<Artist>;
    fn create_references(
        &self,
        conn: &mut SqliteConnection,
        artist_id: i32,
        references: &[shared::models::Reference],
    ) -> SoundomeResult<()>;
    fn create_track_relationship(
        &self,
        conn: &mut SqliteConnection,
        artist_id: i32,
        track_id: i32,
    ) -> SoundomeResult<()>;
    fn create_album_relationship(
        &self,
        conn: &mut SqliteConnection,
        artist_id: i32,
        album_id: i32,
    ) -> SoundomeResult<()>;
    fn create_or_ignore(
        &self,
        conn: &mut SqliteConnection,
        artist: &Artist,
    ) -> SoundomeResult<Artist>;
    /// Replace all references for an artist (delete existing, then insert provided ones)
    fn set_references(
        &self,
        conn: &mut SqliteConnection,
        artist_id: i32,
        references: &[shared::models::Reference],
    ) -> SoundomeResult<()>;
    /// Replace all artists attached to a given track
    fn set_track_artists(
        &self,
        conn: &mut SqliteConnection,
        track_id: i32,
        artist_ids: &[i32],
    ) -> SoundomeResult<()>;
    /// Replace all artists attached to a given album
    fn set_album_artists(
        &self,
        conn: &mut SqliteConnection,
        album_id: i32,
        artist_ids: &[i32],
    ) -> SoundomeResult<()>;
    /// Merge all source artists into `target_id`: re-point tracks, albums, and references, then delete sources.
    fn merge_into(
        &self,
        conn: &mut SqliteConnection,
        source_ids: &[i32],
        target_id: i32,
    ) -> SoundomeResult<()>;
    fn count(&self, conn: &mut SqliteConnection) -> SoundomeResult<i64>;
    /// Count the number of tracks linked to this artist (via artist_tracks).
    fn count_tracks(&self, conn: &mut SqliteConnection, artist_id: i32) -> SoundomeResult<i64>;
    /// Delete a single reference row by its own ID.
    fn delete_reference(&self, conn: &mut SqliteConnection, ref_id: i32) -> SoundomeResult<()>;
    /// Paginated, searched, sorted listing for the library UI.
    fn get_page(
        &self,
        conn: &mut SqliteConnection,
        query: ArtistQuery,
    ) -> SoundomeResult<Page<Artist>>;
    /// Lightweight `(id, name)` pairs for every artist — used by the duplicate-detection workflow.
    fn get_names(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<NamePair>>;
    // /// Find an artist by unique fields (e.g. name)
    // fn find_by_unique_fields(&self, conn: &mut SqliteConnection, artist: &Artist) -> SoundomeResult<Option<Artist>>;
}

// ================================================================================================

pub trait PlaylistRepository: Send + Sync {
    fn get_all(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<Playlist>>;
    fn get_by_id(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<Playlist>;
    /// Returns `None` if no playlist with this source URL exists yet.
    fn get_by_source_url(
        &self,
        conn: &mut SqliteConnection,
        url: &str,
    ) -> SoundomeResult<Option<Playlist>>;
    fn create(&self, conn: &mut SqliteConnection, playlist: &Playlist) -> SoundomeResult<Playlist>;
    fn update_sync_metadata(
        &self,
        conn: &mut SqliteConnection,
        id: i32,
        name: &str,
        owner: Option<&str>,
        cover: Option<&str>,
    ) -> SoundomeResult<()>;
    /// Link a track to a playlist. Silently ignores duplicate entries.
    fn add_track(
        &self,
        conn: &mut SqliteConnection,
        playlist_id: i32,
        track_id: i32,
        position: Option<i32>,
    ) -> SoundomeResult<()>;
    /// Return all finalized tracks belonging to a playlist, ordered by position.
    fn get_tracks(
        &self,
        conn: &mut SqliteConnection,
        playlist_id: i32,
    ) -> SoundomeResult<Vec<Track>>;
    fn delete(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<()>;
    fn count(&self, conn: &mut SqliteConnection) -> SoundomeResult<i64>;
    /// Paginated, searched listing for the library UI.
    fn get_page(
        &self,
        conn: &mut SqliteConnection,
        query: PlaylistQuery,
    ) -> SoundomeResult<Page<Playlist>>;
    /// Distinct sources and owners available for filtering playlists.
    fn get_filter_options(
        &self,
        conn: &mut SqliteConnection,
        source: Option<&str>,
    ) -> SoundomeResult<PlaylistFilterOptions>;
    /// Lists playlists with missing or duplicate junction-table positions.
    fn find_position_issues(
        &self,
        conn: &mut SqliteConnection,
    ) -> SoundomeResult<Vec<shared::models::PlaylistConsistencyIssue>>;
    /// Rewrites one playlist's positions into a deterministic, zero-based sequence.
    fn renumber_positions(
        &self,
        conn: &mut SqliteConnection,
        playlist_id: i32,
    ) -> SoundomeResult<()>;
}

// ================================================================================================

pub trait TaskRepository: Send + Sync {
    fn create(&self, conn: &mut SqliteConnection, task: &Task) -> SoundomeResult<Task>;
    fn get_by_id(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<Task>;
    fn get_all(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<Task>>;
    fn set_running(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<()>;
    fn update_progress(
        &self,
        conn: &mut SqliteConnection,
        id: i32,
        progress: i32,
        total: i32,
    ) -> SoundomeResult<()>;
    fn set_completed(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<()>;
    fn set_failed(&self, conn: &mut SqliteConnection, id: i32, error: &str) -> SoundomeResult<()>;
    fn set_cancelled(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<()>;
    fn get_by_status(&self, conn: &mut SqliteConnection, status: &str)
        -> SoundomeResult<Vec<Task>>;
    fn reset_for_retry(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<()>;
    fn count_by_status(&self, conn: &mut SqliteConnection, status: &str) -> SoundomeResult<i64>;
    /// Update the task label in-place (e.g. to the fetched playlist/artist/album name).
    fn update_label(&self, conn: &mut SqliteConnection, id: i32, label: &str)
        -> SoundomeResult<()>;
    /// Persist the live per-category stats (downloaded / to_validate / skipped / errors).
    fn update_stats(
        &self,
        conn: &mut SqliteConnection,
        id: i32,
        stats: &shared::models::TaskStats,
    ) -> SoundomeResult<()>;
}

// ================================================================================================

pub trait SyncScheduleRepository: Send + Sync {
    fn get_all(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<SyncSchedule>>;
    fn get_by_id(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<SyncSchedule>;
    fn create(
        &self,
        conn: &mut SqliteConnection,
        schedule: &SyncSchedule,
    ) -> SoundomeResult<SyncSchedule>;
    fn update(
        &self,
        conn: &mut SqliteConnection,
        id: i32,
        schedule: &SyncSchedule,
    ) -> SoundomeResult<SyncSchedule>;
    fn delete(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<()>;
    /// Returns all enabled subscriptions (everything the global cron pass should sync).
    fn get_enabled(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<SyncSchedule>>;
    /// Record that a subscription ran now.
    fn mark_ran(&self, conn: &mut SqliteConnection, id: i32) -> SoundomeResult<()>;
    /// Look up an existing artist subscription for a given (artist_id, reference_id) pair, if any.
    fn find_artist_subscription(
        &self,
        conn: &mut SqliteConnection,
        artist_id: i32,
        reference_id: i32,
    ) -> SoundomeResult<Option<SyncSchedule>>;
    /// Look up an existing subscription for a given (entity_type, url) pair, if any.
    fn find_by_url(
        &self,
        conn: &mut SqliteConnection,
        entity_type: shared::models::SyncEntityType,
        url: &str,
    ) -> SoundomeResult<Option<SyncSchedule>>;
}

// ================================================================================================

pub trait SyncSettingsRepository: Send + Sync {
    fn get(&self, conn: &mut SqliteConnection) -> SoundomeResult<SyncSettings>;
    fn update(
        &self,
        conn: &mut SqliteConnection,
        settings: &SyncSettings,
    ) -> SoundomeResult<SyncSettings>;
    /// Record that the global cron pass ran now and compute the next run time.
    fn mark_ran(&self, conn: &mut SqliteConnection) -> SoundomeResult<()>;
}

pub trait AppSettingRepository: Send + Sync {
    fn get(&self, conn: &mut SqliteConnection, key: &str) -> SoundomeResult<Option<String>>;
    fn set(&self, conn: &mut SqliteConnection, key: &str, value: &str) -> SoundomeResult<()>;
    fn list_all(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<(String, String)>>;
    fn delete(&self, conn: &mut SqliteConnection, key: &str) -> SoundomeResult<()>;
}

// ================================================================================================

/// Backs the "Data Quality" area: structural reference audits, the manual
/// duplicate-review ignore list, the remote reference audit cache, and the AI
/// cleanup change log. See `docs/workflows/download.md` and the Data Quality
/// implementation plan for the full picture.
pub trait DataQualityRepository: Send + Sync {
    /// Runs every structural check (A-D) directly against current data:
    /// conflicting references, multiple platform references on one entity,
    /// platform/URL mismatches, and tracks missing a `Source` reference.
    /// Pure reads, no network calls, safe to run on every page load.
    fn find_structural_findings(
        &self,
        conn: &mut SqliteConnection,
    ) -> SoundomeResult<Vec<StructuralFinding>>;

    /// Marks a pair of entities as "not a duplicate" so future duplicate scans
    /// exclude this pair. `id_a`/`id_b` are normalized (`id_a < id_b`) by the
    /// implementation, so callers do not need to worry about ordering.
    fn add_dedup_ignore(
        &self,
        conn: &mut SqliteConnection,
        entity_type: DataQualityEntityType,
        id_a: i32,
        id_b: i32,
    ) -> SoundomeResult<()>;

    /// Returns every ignored pair for a given entity type.
    fn list_dedup_ignored(
        &self,
        conn: &mut SqliteConnection,
        entity_type: DataQualityEntityType,
    ) -> SoundomeResult<Vec<DedupIgnoreEntry>>;

    /// Removes a previously ignored pair so it can be suggested again.
    fn remove_dedup_ignore(
        &self,
        conn: &mut SqliteConnection,
        entity_type: DataQualityEntityType,
        id_a: i32,
        id_b: i32,
    ) -> SoundomeResult<()>;

    /// Inserts or refreshes the cached remote-audit result for a single reference.
    fn upsert_reference_audit(
        &self,
        conn: &mut SqliteConnection,
        result: &ReferenceAuditResult,
    ) -> SoundomeResult<()>;

    /// Lists cached remote-audit results, optionally filtered by entity type.
    fn list_reference_audit(
        &self,
        conn: &mut SqliteConnection,
        entity_type: Option<DataQualityEntityType>,
    ) -> SoundomeResult<Vec<ReferenceAuditResult>>;
    /// Update the review state of an existing cached reference result.
    fn set_reference_audit_status(
        &self,
        conn: &mut SqliteConnection,
        audit_id: i32,
        status: shared::models::ReferenceAuditStatus,
        similarity_score: Option<f64>,
    ) -> SoundomeResult<()>;
    /// Remove cached data when its owning reference has been deleted.
    fn delete_reference_audit(
        &self,
        conn: &mut SqliteConnection,
        entity_type: DataQualityEntityType,
        reference_id: i32,
    ) -> SoundomeResult<()>;

    /// Appends one entry to the AI cleanup change log.
    fn create_ai_cleanup_log(
        &self,
        conn: &mut SqliteConnection,
        entry: &AiCleanupLogEntry,
    ) -> SoundomeResult<()>;

    /// Returns the most recent AI cleanup log entries, newest first.
    fn list_ai_cleanup_log(
        &self,
        conn: &mut SqliteConnection,
        limit: i64,
    ) -> SoundomeResult<Vec<AiCleanupLogEntry>>;
}
