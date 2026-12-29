import type {
  PendingValidationDto,
  PatchValidationBody,
  MatchCandidateDto,
  TaskDto,
  LibraryTrackDto,
  UpdateTrackBody,
  LibraryAlbumDto,
  UpdateAlbumBody,
  LibraryArtistDto,
  UpdateArtistBody,
  LibraryPlaylistDto,
  PlaylistFiltersDto,
  PlaylistTrackDto,
  ReferenceDto,
  AddReferenceBody,
  StructuralFindingDto,
  DuplicateEntityType,
  DuplicateGroupDto,
  DedupIgnoreDto,
  ReferenceAuditViewDto,
  OrphanCleanupResultDto,
  OrphanedEntityDto,
  PlaylistConsistencyIssueDto,
  AiCleanupLogDto,
} from './types';

export interface PageResult<T> {
  items: T[];
  total: number;
  page: number;
  page_size: number;
}

function buildQuery(params: Record<string, string | number | undefined>): string {
  const usp = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) {
    if (v !== undefined && v !== '') usp.set(k, String(v));
  }
  const s = usp.toString();
  return s ? `?${s}` : '';
}

async function fetchAllPages<T>(fetchPage: (page: number, pageSize: number) => Promise<PageResult<T>>): Promise<T[]> {
  const pageSize = 200;
  const first = await fetchPage(1, pageSize);
  const items = [...first.items];
  const totalPages = Math.ceil(first.total / pageSize);
  for (let p = 2; p <= totalPages; p++) {
    const next = await fetchPage(p, pageSize);
    items.push(...next.items);
  }
  return items;
}

const BASE = '/api';

export async function getPendingValidations(): Promise<PendingValidationDto[]> {
  const res = await fetch(`${BASE}/validations`);
  if (!res.ok) throw new Error(`Failed to fetch validations: ${res.statusText}`);
  return res.json();
}

export async function approveValidation(
  id: number,
  patch: PatchValidationBody,
): Promise<PendingValidationDto> {
  const res = await fetch(`${BASE}/validations/${id}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(patch),
  });
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  return res.json();
}

export async function rejectValidation(id: number): Promise<void> {
  const res = await fetch(`${BASE}/validations/${id}`, { method: 'DELETE' });
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
}

export async function getMatchCandidates(id: number): Promise<MatchCandidateDto[]> {
  const res = await fetch(`${BASE}/validations/${id}/matches`);
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  return res.json();
}

export async function getYoutubeCandidates(id: number): Promise<MatchCandidateDto[]> {
  const res = await fetch(`${BASE}/validations/${id}/youtube-candidates`);
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  return res.json();
}

export type DownloadResultTrack = {
  type: 'track';
  title: string;
  artists: string[];
  needs_validation: boolean;
};

export type DownloadResultPlaylist = {
  type: 'playlist';
  task_id: number;
};

export type DownloadResult = DownloadResultTrack | DownloadResultPlaylist;

export async function downloadUrl(url: string): Promise<DownloadResult> {
  const res = await fetch(`${BASE}/download`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ url }),
  });
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  return res.json();
}

export type RecentTrack = {
  id: number;
  title: string;
  artists: { id: number | null; name: string }[];
  album: { id: number | null; title: string } | null;
  cover: string | null;
  duration: number | null;
  needs_validation: boolean;
  validation_reason: string | null;
};

export async function getProviders(): Promise<string[]> {
  const res = await fetch(`${BASE}/providers`);
  if (!res.ok) return [];
  const data: { providers: string[] } = await res.json();
  return data.providers;
}

export async function getRecentTracks(limit = 20): Promise<RecentTrack[]> {
  const res = await fetch(`${BASE}/tracks/recent?limit=${limit}`);
  if (!res.ok) throw new Error(`Failed to fetch recent tracks: ${res.statusText}`);
  return res.json();
}

export async function getTasks(): Promise<TaskDto[]> {
  const res = await fetch(`${BASE}/tasks`);
  if (!res.ok) throw new Error(`Failed to fetch tasks: ${res.statusText}`);
  return res.json();
}

export async function retryTask(id: number): Promise<TaskDto> {
  const res = await fetch(`${BASE}/tasks/${id}/retry`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function cancelTask(id: number): Promise<TaskDto> {
  const res = await fetch(`${BASE}/tasks/${id}/cancel`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export interface LibraryCountsDto {
  tracks: number;
  tracks_finalized: number;
  needs_validation: number;
  albums: number;
  artists: number;
  playlists: number;
  liked: number;
  disliked: number;
}

export async function getLibraryCounts(signal?: AbortSignal): Promise<LibraryCountsDto> {
  const res = await fetch(`${BASE}/library/counts`, { signal });
  if (!res.ok) throw new Error(`Failed to fetch library counts: ${res.statusText}`);
  return res.json();
}

export async function getActiveTasksCount(): Promise<number> {
  const res = await fetch(`${BASE}/tasks/active-count`);
  if (!res.ok) throw new Error(`Failed to fetch active tasks count: ${res.statusText}`);
  const data: { count: number } = await res.json();
  return data.count;
}

// ================================================================================================
// Library — Tracks
// ================================================================================================

export interface TrackListParams {
  page?: number;
  pageSize?: number;
  q?: string;
  sortBy?: string;
  sortDir?: 'asc' | 'desc';
  filter?: 'all' | 'ok' | 'pending' | 'liked' | 'disliked' | 'lossless';
  signal?: AbortSignal;
}

export async function getTracksPage(params: TrackListParams = {}): Promise<PageResult<LibraryTrackDto>> {
  const qs = buildQuery({
    page: params.page,
    page_size: params.pageSize,
    q: params.q,
    sort_by: params.sortBy,
    sort_dir: params.sortDir,
    filter: params.filter,
  });
  const res = await fetch(`${BASE}/tracks${qs}`, { signal: params.signal });
  if (!res.ok) throw new Error(`Failed to fetch tracks: ${res.statusText}`);
  return res.json();
}

export async function getTracks(): Promise<LibraryTrackDto[]> {
  return fetchAllPages((page, pageSize) => getTracksPage({ page, pageSize }));
}

export async function updateTrack(id: number, body: UpdateTrackBody): Promise<LibraryTrackDto> {
  const res = await fetch(`${BASE}/tracks/${id}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export interface AiCleanResult {
  title: string;
  artists: string[];
}

/** Ask the AI backend to clean/standardize a track's title and artists. Returns
 * a suggestion for review; does not persist. Throws if AI is not configured. */
export async function cleanTrackWithAI(
  id: number,
  input: { title: string; artists: string[] },
): Promise<AiCleanResult> {
  const res = await fetch(`${BASE}/tracks/${id}/ai-clean`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function deleteTrack(id: number): Promise<void> {
  const res = await fetch(`${BASE}/tracks/${id}`, { method: 'DELETE' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
}

export async function setTrackRating(
  id: number,
  rating: 'liked' | 'disliked' | null,
): Promise<LibraryTrackDto> {
  const res = await fetch(`${BASE}/tracks/${id}/rating`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ rating }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

// ================================================================================================
// Library — Albums
// ================================================================================================

export interface AlbumListParams {
  page?: number;
  pageSize?: number;
  q?: string;
  sortBy?: string;
  sortDir?: 'asc' | 'desc';
  signal?: AbortSignal;
}

export async function getAlbumsPage(params: AlbumListParams = {}): Promise<PageResult<LibraryAlbumDto>> {
  const qs = buildQuery({
    page: params.page,
    page_size: params.pageSize,
    q: params.q,
    sort_by: params.sortBy,
    sort_dir: params.sortDir,
  });
  const res = await fetch(`${BASE}/albums${qs}`, { signal: params.signal });
  if (!res.ok) throw new Error(`Failed to fetch albums: ${res.statusText}`);
  return res.json();
}

export async function getAlbum(id: number, signal?: AbortSignal): Promise<LibraryAlbumDto> {
  const res = await fetch(`${BASE}/albums/${id}`, { signal });
  if (!res.ok) throw new Error(`Failed to fetch album ${id}: ${res.statusText}`);
  return res.json();
}

export async function getAlbumNames(): Promise<{ id: number; title: string }[]> {
  const res = await fetch(`${BASE}/albums/names`);
  if (!res.ok) throw new Error(`Failed to fetch album names: ${res.statusText}`);
  return res.json();
}

export async function getAlbumTracks(id: number): Promise<LibraryTrackDto[]> {
  const res = await fetch(`${BASE}/albums/${id}/tracks`);
  if (!res.ok) throw new Error(`Failed to fetch album tracks: ${res.statusText}`);
  return res.json();
}

export async function getAlbums(): Promise<LibraryAlbumDto[]> {
  return fetchAllPages((page, pageSize) => getAlbumsPage({ page, pageSize }));
}

export async function updateAlbum(id: number, body: UpdateAlbumBody): Promise<LibraryAlbumDto> {
  const res = await fetch(`${BASE}/albums/${id}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function deleteAlbum(id: number): Promise<void> {
  const res = await fetch(`${BASE}/albums/${id}`, { method: 'DELETE' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
}

export async function mergeAlbums(
  sourceIds: number[],
  targetId: number,
): Promise<LibraryAlbumDto> {
  const res = await fetch(`${BASE}/albums/merge`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ source_ids: sourceIds, target_id: targetId }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

// ================================================================================================
// Library — Artists
// ================================================================================================

export interface ArtistListParams {
  page?: number;
  pageSize?: number;
  q?: string;
  sortBy?: string;
  sortDir?: 'asc' | 'desc';
  signal?: AbortSignal;
}

export async function getArtistsPage(params: ArtistListParams = {}): Promise<PageResult<LibraryArtistDto>> {
  const qs = buildQuery({
    page: params.page,
    page_size: params.pageSize,
    q: params.q,
    sort_by: params.sortBy,
    sort_dir: params.sortDir,
  });
  const res = await fetch(`${BASE}/artists${qs}`, { signal: params.signal });
  if (!res.ok) throw new Error(`Failed to fetch artists: ${res.statusText}`);
  return res.json();
}

export async function getArtist(id: number, signal?: AbortSignal): Promise<LibraryArtistDto> {
  const res = await fetch(`${BASE}/artists/${id}`, { signal });
  if (!res.ok) throw new Error(`Failed to fetch artist ${id}: ${res.statusText}`);
  return res.json();
}

export async function getArtistNames(): Promise<{ id: number; name: string }[]> {
  const res = await fetch(`${BASE}/artists/names`);
  if (!res.ok) throw new Error(`Failed to fetch artist names: ${res.statusText}`);
  return res.json();
}

export async function getArtistTracks(id: number): Promise<LibraryTrackDto[]> {
  const res = await fetch(`${BASE}/artists/${id}/tracks`);
  if (!res.ok) throw new Error(`Failed to fetch artist tracks: ${res.statusText}`);
  return res.json();
}

export async function getArtistAlbums(id: number): Promise<LibraryAlbumDto[]> {
  const res = await fetch(`${BASE}/artists/${id}/albums`);
  if (!res.ok) throw new Error(`Failed to fetch artist albums: ${res.statusText}`);
  return res.json();
}

export async function getArtists(): Promise<LibraryArtistDto[]> {
  return fetchAllPages((page, pageSize) => getArtistsPage({ page, pageSize }));
}

export async function updateArtist(id: number, body: UpdateArtistBody): Promise<LibraryArtistDto> {
  const res = await fetch(`${BASE}/artists/${id}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function deleteArtist(id: number): Promise<void> {
  const res = await fetch(`${BASE}/artists/${id}`, { method: 'DELETE' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
}

export async function mergeArtists(
  sourceIds: number[],
  targetId: number,
): Promise<LibraryArtistDto> {
  const res = await fetch(`${BASE}/artists/merge`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ source_ids: sourceIds, target_id: targetId }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

// ================================================================================================
// Image uploads
// ================================================================================================

export interface ImageResponse {
  url: string;
}

async function uploadImage(endpoint: string, file: File): Promise<ImageResponse> {
  const form = new FormData();
  form.append('file', file);
  const res = await fetch(endpoint, { method: 'POST', body: form });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function uploadArtistImage(id: number, file: File): Promise<ImageResponse> {
  return uploadImage(`${BASE}/artists/${id}/image`, file);
}

export async function uploadAlbumImage(id: number, file: File): Promise<ImageResponse> {
  return uploadImage(`${BASE}/albums/${id}/image`, file);
}

export async function uploadTrackImage(id: number, file: File): Promise<ImageResponse> {
  return uploadImage(`${BASE}/tracks/${id}/image`, file);
}

/**
 * Best-effort: resolve an artist's photo from its existing references (Spotify,
 * SoundCloud, YouTube Music) and persist it as the artist's icon.
 * Throws when no reference resolves to an image (404) or on network/DB error.
 */
export async function fetchArtistIconFromReferences(id: number): Promise<ImageResponse> {
  const res = await fetch(`${BASE}/artists/${id}/fetch-icon`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

/**
 * Best-effort: resolve an album's cover from its existing references (Spotify,
 * SoundCloud, YouTube Music) and persist it as the album's cover.
 * Throws when no reference resolves to an image (404) or on network/DB error.
 */
export async function fetchAlbumCoverFromReferences(id: number): Promise<ImageResponse> {
  const res = await fetch(`${BASE}/albums/${id}/fetch-cover`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export type BatchThumbnailResult = {
  count: number;
  skipped: number;
};

/**
 * Batch fetch: for each artist without an icon, try to resolve one from its
 * existing references (Spotify, SoundCloud, YouTube Music).
 * Returns the number of artists now with an icon and the number that remain without.
 */
export async function batchFetchArtistIcons(): Promise<BatchThumbnailResult> {
  const res = await fetch(`${BASE}/batch/fetch-artist-icons`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

/**
 * Batch fetch: for each album without a cover, try to resolve one from its
 * existing references (Spotify, SoundCloud, YouTube Music).
 * Returns the number of albums now with a cover and the number that remain without.
 */
export async function batchFetchAlbumCovers(): Promise<BatchThumbnailResult> {
  const res = await fetch(`${BASE}/batch/fetch-album-covers`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

// ================================================================================================
// Library — Playlists
// ================================================================================================

export async function getPlaylistsPage(
  params: {
    page?: number;
    pageSize?: number;
    q?: string;
    source?: string;
    owner?: string;
    signal?: AbortSignal;
  } = {},
): Promise<PageResult<LibraryPlaylistDto>> {
  const qs = buildQuery({
    page: params.page,
    page_size: params.pageSize,
    q: params.q,
    source: params.source,
    owner: params.owner,
  });
  const res = await fetch(`${BASE}/playlists${qs}`, { signal: params.signal });
  if (!res.ok) throw new Error(`Failed to fetch playlists: ${res.statusText}`);
  return res.json();
}

export async function getPlaylistFilters(
  source?: string,
  signal?: AbortSignal,
): Promise<PlaylistFiltersDto> {
  const qs = buildQuery({ source });
  const res = await fetch(`${BASE}/playlists/filters${qs}`, { signal });
  if (!res.ok) throw new Error(`Failed to fetch playlist filters: ${res.statusText}`);
  return res.json();
}

export async function getPlaylists(): Promise<LibraryPlaylistDto[]> {
  return fetchAllPages((page, pageSize) => getPlaylistsPage({ page, pageSize }));
}

export async function getPlaylistTracks(id: number): Promise<PlaylistTrackDto[]> {
  const res = await fetch(`${BASE}/playlists/${id}/tracks`);
  if (!res.ok) throw new Error(`Failed to fetch playlist tracks: ${res.statusText}`);
  return res.json();
}

export async function deletePlaylist(id: number, deleteTracks = false): Promise<void> {
  const url = deleteTracks ? `${BASE}/playlists/${id}?delete_tracks=true` : `${BASE}/playlists/${id}`;
  const res = await fetch(url, { method: 'DELETE' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
}

// ================================================================================================
// References (tracks, albums, artists)
// ================================================================================================

export async function getEntityReferences(
  entity: 'tracks' | 'albums' | 'artists',
  id: number,
): Promise<ReferenceDto[]> {
  const res = await fetch(`${BASE}/${entity}/${id}/references`);
  if (!res.ok) throw new Error(`Failed to fetch references: ${res.statusText}`);
  return res.json();
}

export async function addEntityReference(
  entity: 'tracks' | 'albums' | 'artists',
  id: number,
  body: AddReferenceBody,
): Promise<ReferenceDto[]> {
  const res = await fetch(`${BASE}/${entity}/${id}/references`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function deleteEntityReference(
  entity: 'tracks' | 'albums' | 'artists',
  entityId: number,
  refId: number,
): Promise<void> {
  const res = await fetch(`${BASE}/${entity}/${entityId}/references/${refId}`, {
    method: 'DELETE',
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
}

// ================================================================================================
// Sync Schedules
// ================================================================================================

export type SyncEntityType = 'playlist' | 'artist';

export interface SyncScheduleDto {
  id: number;
  entity_type: SyncEntityType;
  artist_id: number | null;
  reference_id: number | null;
  url: string;
  playlist_url?: string;
  label: string | null;
  interval_hours?: number | null;
  cron_expression?: string | null;
  enabled: boolean;
  last_run: string | null;
  next_run?: string | null;
  created_at: string | null;
}

export async function getSyncSchedules(): Promise<SyncScheduleDto[]> {
  const res = await fetch(`${BASE}/sync-schedules`);
  if (!res.ok) throw new Error(`Failed to fetch sync schedules: ${res.statusText}`);
  return res.json();
}

export async function createSyncSchedule(
  body:
    | { url: string; label?: string | null }
    | { artist_id: number; reference_id: number; label?: string | null }
    | {
        playlist_url: string;
        label?: string | null;
        interval_hours?: number;
        cron_expression?: string;
      },
): Promise<SyncScheduleDto> {
  const res = await fetch(`${BASE}/sync-schedules`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function updateSyncSchedule(
  id: number,
  patch: { label?: string; interval_hours?: number; cron_expression?: string; enabled?: boolean },
): Promise<SyncScheduleDto> {
  const res = await fetch(`${BASE}/sync-schedules/${id}`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(patch),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function deleteSyncSchedule(id: number): Promise<void> {
  const res = await fetch(`${BASE}/sync-schedules/${id}`, { method: 'DELETE' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
}

export async function triggerSyncSchedule(id: number): Promise<{ task_id: number }> {
  const res = await fetch(`${BASE}/sync-schedules/${id}/trigger`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

// ================================================================================================
// Ingest
// ================================================================================================

export interface IngestFileTags {
  title: string | null;
  artists: string[];
  album: string | null;
  date: string | null;
  genre: string | null;
  duration_secs: number | null;
  track_number: number | null;
}

export interface IngestFileEntry {
  name: string;
  path: string;
  relative_path: string;
  size_bytes: number;
  tags: IngestFileTags | null;
}

export interface IngestFilesResponse {
  ingest_dir: string;
  files: IngestFileEntry[];
}

export interface IngestResult {
  title: string;
  artists: string[];
  needs_validation: boolean;
}

export async function listIngestFiles(): Promise<IngestFilesResponse> {
  const res = await fetch(`${BASE}/library/ingest/files`);
  if (!res.ok) throw new Error(`Failed to list ingest files: ${res.statusText}`);
  return res.json();
}

export async function ingestFile(filePath: string): Promise<IngestResult> {
  const res = await fetch(`${BASE}/library/ingest`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ file_path: filePath }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function ingestAll(): Promise<{ task_id: number }> {
  const res = await fetch(`${BASE}/library/ingest/all`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export interface UploadResponse {
  stored_path: string;
  size_bytes: number;
}

/**
 * Upload one file into a session folder on the server. Uses XHR (not fetch) so
 * we get real upload progress. Returns a handle whose `promise` resolves when the
 * file is stored, plus an `abort()` to cancel it.
 */
export function uploadFile(
  session: string,
  relativePath: string,
  file: File,
  onProgress?: (loaded: number, total: number) => void,
): { promise: Promise<UploadResponse>; abort: () => void } {
  const xhr = new XMLHttpRequest();
  const url = `${BASE}/library/upload?session=${encodeURIComponent(session)}&path=${encodeURIComponent(relativePath)}`;
  const promise = new Promise<UploadResponse>((resolve, reject) => {
    xhr.open('POST', url);
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable && onProgress) onProgress(e.loaded, e.total);
    };
    xhr.onload = () => {
      if (xhr.status >= 200 && xhr.status < 300) {
        try {
          resolve(JSON.parse(xhr.responseText) as UploadResponse);
        } catch {
          resolve({ stored_path: '', size_bytes: file.size });
        }
      } else {
        let msg = xhr.statusText;
        try {
          msg = JSON.parse(xhr.responseText).message ?? msg;
        } catch {
          /* keep statusText */
        }
        reject(new Error(msg || `Upload failed (${xhr.status})`));
      }
    };
    xhr.onerror = () => reject(new Error('Network error during upload'));
    xhr.onabort = () => reject(new DOMException('Upload aborted', 'AbortError'));
    xhr.send(file);
  });
  return { promise, abort: () => xhr.abort() };
}

/** Ingest every file uploaded under `session`. Returns a task_id to poll. */
export async function ingestSession(session: string): Promise<{ task_id: number }> {
  const res = await fetch(`${BASE}/library/ingest/session`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ session }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

// ================================================================================================
// Storage Stats
// ================================================================================================

export interface ArtistStorageDto {
  id: number;
  name: string;
  bytes: number;
  percent: number;
}

export interface StorageStatsDto {
  total_bytes: number;
  total_formatted: string;
  artists: ArtistStorageDto[];
}

export async function getStorageStats(): Promise<StorageStatsDto> {
  const res = await fetch(`${BASE}/library/storage-stats`);
  if (!res.ok) throw new Error(`Failed to fetch storage stats: ${res.statusText}`);
  return res.json();
}

/** Start a one-shot pass that embeds cover art into every library file. Returns the tracking task id. */
export async function embedArtwork(): Promise<{ task_id: number }> {
  const res = await fetch(`${BASE}/library/embed-artwork`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

/**
 * Start a one-shot pass that computes an acoustic fingerprint for every library
 * file that lacks one, so re-uploads of songs already in the library are detected.
 * Returns the tracking task id.
 */
export async function backfillFingerprints(): Promise<{ task_id: number }> {
  const res = await fetch(`${BASE}/library/backfill-fingerprints`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export interface MissingLyricsTrackDto {
  id: number;
  title: string;
  artists: string[];
  album: string | null;
  file_path: string;
}

export interface MissingLyricsPageDto {
  total: number;
  limit: number;
  offset: number;
  items: MissingLyricsTrackDto[];
}

/** List finalized library tracks whose audio file has no `.lrc` lyrics sidecar (paginated). */
export async function getMissingLyricsTracks(
  opts: { limit?: number; offset?: number; q?: string } = {},
): Promise<MissingLyricsPageDto> {
  const params = new URLSearchParams();
  if (opts.limit !== undefined) params.set('limit', String(opts.limit));
  if (opts.offset !== undefined) params.set('offset', String(opts.offset));
  if (opts.q?.trim()) params.set('q', opts.q.trim());
  const qs = params.toString();
  const res = await fetch(`${BASE}/library/missing-lyrics${qs ? `?${qs}` : ''}`);
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

/** Start a one-shot pass that fetches `.lrc` lyrics via LRCLIB for tracks missing one. */
export async function backfillLyrics(): Promise<{ task_id: number }> {
  const res = await fetch(`${BASE}/library/backfill-lyrics`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export interface MissingTrackDto {
  id: number | null;
  title: string;
  artists: string[];
  album: string | null;
  file_path: string | null;
  source_url: string | null;
}

/** Finalized library tracks whose audio file is missing on disk. */
export async function getMissingTracks(): Promise<MissingTrackDto[]> {
  const res = await fetch(`${BASE}/library/missing`);
  if (!res.ok) throw new Error(`Failed to fetch missing tracks: ${res.statusText}`);
  return res.json();
}

/** Re-download a library track from its source and re-file it in place. */
export async function resyncTrack(id: number): Promise<MissingTrackDto> {
  const res = await fetch(`${BASE}/library/tracks/${id}/resync`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function getVersion(): Promise<string> {
  const res = await fetch(`${BASE}/version`);
  if (!res.ok) return '';
  const data: { version: string } = await res.json();
  return data.version;
}

// ================================================================================================
// Providers: SoundCloud
// ================================================================================================

export interface SoundcloudStatusDto {
  connected: boolean;
  username: string | null;
}

export async function getSoundcloudStatus(): Promise<SoundcloudStatusDto> {
  const res = await fetch(`${BASE}/providers/soundcloud`);
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  return res.json();
}

export async function connectSoundcloud(token: string): Promise<SoundcloudStatusDto> {
  const res = await fetch(`${BASE}/providers/soundcloud`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ token }),
  });
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  return res.json();
}

export async function disconnectSoundcloud(): Promise<SoundcloudStatusDto> {
  const res = await fetch(`${BASE}/providers/soundcloud`, { method: 'DELETE' });
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  return res.json();
}

// ================================================================================================
// Providers: Spotify audio (librespot)
// ================================================================================================

export interface SpotifyAudioStatusDto {
  connected: boolean;
  username: string | null;
  direct_audio_enabled: boolean;
  dynamic_enabled: boolean;
  config_override: boolean | null;
  auto_disabled: boolean;
}

export async function getSpotifyAudioStatus(): Promise<SpotifyAudioStatusDto> {
  const res = await fetch(`${BASE}/providers/spotify-audio`);
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  return res.json();
}

export async function setSpotifyAudioEnabled(enabled: boolean): Promise<SpotifyAudioStatusDto> {
  const res = await fetch(`${BASE}/providers/spotify-audio`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ enabled }),
  });
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  return res.json();
}

/**
 * Start the librespot login. Returns the URL to approve. After approving, the
 * browser lands on the 127.0.0.1:8898 redirect; the user pastes that URL back
 * to `completeSpotifyAudio`.
 */
export async function connectSpotifyAudio(): Promise<string> {
  const res = await fetch(`${BASE}/providers/spotify-audio/login`, { method: 'POST' });
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  const body: { authorize_url: string } = await res.json();
  return body.authorize_url;
}

/** Finish the librespot login with the redirect URL the user pasted back. */
export async function completeSpotifyAudio(
  redirectUrl: string,
): Promise<SpotifyAudioStatusDto> {
  const res = await fetch(`${BASE}/providers/spotify-audio/callback`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ redirect_url: redirectUrl }),
  });
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  return res.json();
}

export async function disconnectSpotifyAudio(): Promise<SpotifyAudioStatusDto> {
  const res = await fetch(`${BASE}/providers/spotify-audio`, { method: 'DELETE' });
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  return res.json();
}

// ================================================================================================
// SoundCloud stream
// ================================================================================================

export interface SoundcloudStreamDto {
  url: string;
}

/**
 * Resolve a signed, directly playable stream URL for one liked track.
 * The URL expires, so resolve it again when playback fails.
 */
export async function getSoundcloudStreamUrl(id: number): Promise<string> {
  const res = await fetch(`${BASE}/soundcloud/likes/${id}/stream`);
  if (!res.ok) {
    const body = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(body.message ?? res.statusText);
  }
  const data: SoundcloudStreamDto = await res.json();
  return data.url;
}

// ── Last.fm ───────────────────────────────────────────────────────────────────

export interface LastfmStatusDto {
  configured: boolean;
  connected: boolean;
  username: string | null;
}

export async function getLastfmStatus(): Promise<LastfmStatusDto> {
  const res = await fetch(`${BASE}/providers/lastfm`);
  if (!res.ok) throw new Error(`Failed to fetch Last.fm status: ${res.statusText}`);
  return res.json();
}

export async function setLastfmCredentials(
  apiKey: string,
  apiSecret: string,
): Promise<LastfmStatusDto> {
  const res = await fetch(`${BASE}/providers/lastfm/credentials`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ api_key: apiKey, api_secret: apiSecret }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function lastfmLogin(): Promise<{ url: string; token: string }> {
  const res = await fetch(`${BASE}/providers/lastfm/login`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function lastfmComplete(token: string): Promise<LastfmStatusDto> {
  const res = await fetch(`${BASE}/providers/lastfm/callback`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ token }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function disconnectLastfm(): Promise<LastfmStatusDto> {
  const res = await fetch(`${BASE}/providers/lastfm`, { method: 'DELETE' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export interface ScrobblePayload {
  artist: string;
  track: string;
  album?: string | null;
  duration_secs?: number | null;
  timestamp: number;
}

export async function lastfmNowPlaying(body: Omit<ScrobblePayload, 'timestamp'>): Promise<void> {
  const res = await fetch(`${BASE}/lastfm/now-playing`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
}

export async function lastfmScrobble(scrobbles: ScrobblePayload[]): Promise<void> {
  const res = await fetch(`${BASE}/lastfm/scrobble`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ scrobbles }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
}

// ── Sync Settings (v2) ────────────────────────────────────────────────────────

export interface SyncSettingsDto {
  cron_expression: string;
  enabled: boolean;
  last_run: string | null;
  next_run: string | null;
}

export async function getSyncSettings(): Promise<SyncSettingsDto> {
  const res = await fetch(`${BASE}/sync-settings`);
  if (!res.ok) throw new Error(`Failed to fetch sync settings: ${res.statusText}`);
  return res.json();
}

export async function updateSyncSettings(
  patch: { cron_expression?: string; enabled?: boolean },
): Promise<SyncSettingsDto> {
  const res = await fetch(`${BASE}/sync-settings`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(patch),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function triggerAllSyncSchedules(): Promise<{ task_ids: number[] }> {
  const res = await fetch(`${BASE}/sync-settings/trigger`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

// ── Data Quality ─────────────────────────────────────────────────────────────

export async function getStructuralFindings(): Promise<StructuralFindingDto[]> {
  const res = await fetch(`${BASE}/data-quality/audit/structural`);
  if (!res.ok) throw new Error(`Failed to fetch structural findings: ${res.statusText}`);
  return res.json();
}

export async function getDuplicateGroups(
  entityType: DuplicateEntityType,
): Promise<DuplicateGroupDto[]> {
  const res = await fetch(`${BASE}/data-quality/duplicates/${entityType}`);
  if (!res.ok) throw new Error(`Failed to fetch ${entityType} duplicates: ${res.statusText}`);
  return res.json();
}

export async function getIgnoredDuplicates(
  entityType: DuplicateEntityType,
): Promise<DedupIgnoreDto[]> {
  const res = await fetch(`${BASE}/data-quality/duplicates/${entityType}/ignored`);
  if (!res.ok) throw new Error(`Failed to fetch ignored ${entityType} pairs: ${res.statusText}`);
  return res.json();
}

export async function ignoreDuplicatePair(
  entityType: DuplicateEntityType,
  idA: number,
  idB: number,
): Promise<void> {
  const res = await fetch(`${BASE}/data-quality/duplicates/${entityType}/ignore`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ id_a: idA, id_b: idB }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
}

export async function restoreIgnoredDuplicate(
  entityType: DuplicateEntityType,
  idA: number,
  idB: number,
): Promise<void> {
  const res = await fetch(
    `${BASE}/data-quality/duplicates/${entityType}/ignore/${idA}/${idB}`,
    { method: 'DELETE' },
  );
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
}

export async function mergeTracks(sourceIds: number[], targetId: number): Promise<LibraryTrackDto> {
  const res = await fetch(`${BASE}/tracks/merge`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ source_ids: sourceIds, target_id: targetId }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function startRemoteReferenceAudit(): Promise<{ task_id: number }> {
  const res = await fetch(`${BASE}/data-quality/audit/remote/run`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function getRemoteReferenceAudit(): Promise<ReferenceAuditViewDto[]> {
  const res = await fetch(`${BASE}/data-quality/audit/remote`);
  if (!res.ok) throw new Error(`Failed to fetch remote audit results: ${res.statusText}`);
  return res.json();
}

async function postRemoteAuditAction(path: string): Promise<void> {
  const res = await fetch(`${BASE}${path}`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
}

export async function applyRemoteAuditName(auditId: number): Promise<void> {
  await postRemoteAuditAction(`/data-quality/audit/remote/${auditId}/apply`);
}

export async function dismissRemoteAuditResult(auditId: number): Promise<void> {
  await postRemoteAuditAction(`/data-quality/audit/remote/${auditId}/dismiss`);
}

export async function deleteAuditedReference(auditId: number): Promise<void> {
  await postRemoteAuditAction(`/data-quality/audit/remote/${auditId}/delete-reference`);
}

export async function getOrphans(): Promise<OrphanedEntityDto[]> {
  const res = await fetch(`${BASE}/data-quality/orphans`);
  if (!res.ok) throw new Error(`Failed to fetch orphans: ${res.statusText}`);
  return res.json();
}

export async function cleanupOrphans(): Promise<OrphanCleanupResultDto> {
  const res = await fetch(`${BASE}/data-quality/orphans/cleanup`, { method: 'POST' });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function getPlaylistConsistencyIssues(): Promise<PlaylistConsistencyIssueDto[]> {
  const res = await fetch(`${BASE}/data-quality/playlists/issues`);
  if (!res.ok) throw new Error(`Failed to fetch playlist issues: ${res.statusText}`);
  return res.json();
}

export async function renumberPlaylist(id: number): Promise<void> {
  await postRemoteAuditAction(`/data-quality/playlists/${id}/renumber`);
}

export async function getAiCleanupLog(limit = 50): Promise<AiCleanupLogDto[]> {
  const res = await fetch(`${BASE}/data-quality/ai-cleanup-log?limit=${limit}`);
  if (!res.ok) throw new Error(`Failed to fetch AI cleanup log: ${res.statusText}`);
  return res.json();
}

// ── Dynamic App Settings ─────────────────────────────────────────────────────

export type ConfigSource = 'env' | 'database' | 'file' | 'default';

export interface AppSettingsResponseDto {
  config: Record<string, unknown>;
  sources: Record<string, ConfigSource>;
  restart_required_keys: string[];
  readonly_keys: string[];
  secret_keys: string[];
}

export async function getAppSettings(): Promise<AppSettingsResponseDto> {
  const res = await fetch(`${BASE}/settings`);
  if (!res.ok) throw new Error(`Failed to fetch settings: ${res.statusText}`);
  return res.json();
}

export async function updateAppSettings(
  updates: Record<string, unknown>,
): Promise<AppSettingsResponseDto> {
  const res = await fetch(`${BASE}/settings`, {
    method: 'PATCH',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ updates }),
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

export async function resetAppSetting(key: string): Promise<AppSettingsResponseDto> {
  const res = await fetch(`${BASE}/settings/${encodeURIComponent(key)}`, {
    method: 'DELETE',
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ message: res.statusText }));
    throw new Error(err.message ?? res.statusText);
  }
  return res.json();
}

