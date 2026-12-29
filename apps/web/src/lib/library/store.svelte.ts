import {
  getLibraryCounts,
  getTracksPage, updateTrack, cleanTrackWithAI, deleteTrack, setTrackRating,
  getAlbumsPage, getAlbum, getAlbumNames, getAlbumTracks, updateAlbum, deleteAlbum, mergeAlbums,
  getArtistsPage, getArtist, getArtistNames, getArtistAlbums, getArtistTracks, updateArtist, deleteArtist, mergeArtists,
  uploadArtistImage, uploadAlbumImage, uploadTrackImage,
  fetchArtistIconFromReferences, fetchAlbumCoverFromReferences,
  batchFetchArtistIcons, batchFetchAlbumCovers,
  getPlaylistsPage, getPlaylistFilters, getPlaylistTracks, deletePlaylist,
  addEntityReference, deleteEntityReference,
  type LibraryCountsDto,
} from '../api';
import type {
  LibraryTrackDto, UpdateTrackBody, TrackRating,
  LibraryAlbumDto, UpdateAlbumBody,
  LibraryArtistDto, UpdateArtistBody,
  LibraryPlaylistDto, PlaylistTrackDto,
  ReferenceDto, AddReferenceBody,
} from '../types';
import { type GlobalPlayer, type PlayerTrack } from '../player';
import { trackCoverSeed } from '../pixel-art';
import { entityCache } from './entityCache.svelte';
import { confirmAction, alertMessage } from '../confirmDialog.svelte';

export type Tab = 'all' | 'artists' | 'albums' | 'tracks' | 'playlists';
export type ViewMode = 'list' | 'grid';
export type SortDirection = 'asc' | 'desc';
export type ArtistSortBy = 'name' | 'track_count' | 'album_count';
export type AlbumSortBy = 'title' | 'date' | 'artist' | 'track_count';
export type TrackSortBy = 'title' | 'artist' | 'album' | 'date' | 'duration';
export type TrackFilter = 'all' | 'review' | 'lossless' | 'liked';
export type EditState =
  | { type: 'track'; item: LibraryTrackDto }
  | { type: 'album'; item: LibraryAlbumDto }
  | { type: 'artist'; item: LibraryArtistDto }
  | null;
export type HoveredItem = { type: 'track' | 'album' | 'artist'; id: number } | null;

const PAGE_SIZE = 60;
const STALE_MS = 60_000;
const SEARCH_DEBOUNCE_MS = 220;

function isAbortError(e: unknown): boolean {
  return e instanceof DOMException && e.name === 'AbortError';
}

// ── Playback ─────────────────────────────────────────────────────────────────
export interface LibraryPlayer {
  play(track: LibraryTrackDto, queue?: LibraryTrackDto[]): void;
  isCurrent(id: number): boolean;
  isPlaying(id: number): boolean;
}
export const LIBRARY_PLAYER = Symbol('library-player');

function ytThumb(refs: { external_url: string | null }[]): string | null {
  for (const r of refs) {
    const m = (r.external_url ?? '').match(/[?&]v=([A-Za-z0-9_-]{11})|youtu\.be\/([A-Za-z0-9_-]{11})/);
    const id = m?.[1] ?? m?.[2];
    if (id) return `https://i.ytimg.com/vi/${id}/hqdefault.jpg`;
  }
  return null;
}

function spotifyTrackUrl(refs: { external_url: string | null }[]): string | null {
  const r = refs.find((x) => (x.external_url ?? '').includes('open.spotify.com/track'));
  return r?.external_url ?? null;
}

export function toPlayerTrack(t: LibraryTrackDto): PlayerTrack {
  return {
    id: t.id,
    title: t.title,
    artist: t.artists.map((a) => a.name).join(', '),
    artwork: t.cover ?? ytThumb(t.references),
    coverSeed: trackCoverSeed(t),
    waveformUrl: `/api/tracks/${t.id}/waveform`,
    spotifyUrl: spotifyTrackUrl(t.references),
    durationSecs: t.duration,
    source: 'library',
  };
}

export function createLibraryPlayer(
  player: GlobalPlayer | undefined,
  queueFallback: () => LibraryTrackDto[],
): LibraryPlayer {
  return {
    play(track, queue) {
      if (!track.file_path) return;
      const list = (queue ?? queueFallback()).filter((t) => t.file_path);
      player?.play(toPlayerTrack(track), list.map(toPlayerTrack));
    },
    isCurrent: (id) => player?.isCurrent(id, 'library') ?? false,
    isPlaying: (id) => player?.isPlaying(id, 'library') ?? false,
  };
}

// ── Similarity helpers ───────────────────────────────────────────────────────
function _editDistance(a: string, b: string): number {
  const m = a.length, n = b.length;
  const dp: number[] = Array.from({ length: n + 1 }, (_, i) => i);
  for (let i = 1; i <= m; i++) {
    let prev = dp[0]; dp[0] = i;
    for (let j = 1; j <= n; j++) {
      const tmp = dp[j];
      dp[j] = a[i - 1] === b[j - 1] ? prev : 1 + Math.min(prev, dp[j], dp[j - 1]);
      prev = tmp;
    }
  }
  return dp[n];
}

export function areSimilarArtistNames(a: string, b: string): boolean {
  const norm = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, '');
  const na = norm(a), nb = norm(b);
  if (na === nb) return true;
  if (na.length < 2 || nb.length < 2) return false;
  const dist = _editDistance(na, nb);
  const maxLen = Math.max(na.length, nb.length);
  return dist <= 2 || (maxLen >= 8 && dist / maxLen <= 0.2);
}

export function areSimilarAlbumNames(a: string, b: string): boolean {
  return areSimilarArtistNames(a, b);
}

function mapTrackFilterToApi(f: TrackFilter): 'ok' | 'pending' | 'lossless' | 'liked' {
  if (f === 'review') return 'pending';
  if (f === 'lossless') return 'lossless';
  if (f === 'liked') return 'liked';
  return 'ok';
}

function createLibraryStore() {
  const defaultTab = (): Tab =>
    typeof window !== 'undefined' && window.matchMedia('(max-width: 860px)').matches
      ? 'albums'
      : 'all';

  const _initHash = (() => {
    const raw = location.hash.replace('#', '');
    const p = raw.split('/');
    const matched = (['all', 'artists', 'albums', 'tracks', 'playlists'] as const).find(x => x === p[0]);
    const t = matched ?? defaultTab();
    const aid = t === 'artists' && p[1] ? (parseInt(p[1]) || null) : null;
    const bid =
      t === 'albums' && p[1] ? (parseInt(p[1]) || null) :
      t === 'artists' && p[2] === 'album' && p[3] ? (parseInt(p[3]) || null) : null;
    const pid = t === 'playlists' && p[1] ? (parseInt(p[1]) || null) : null;
    return { tab: t, artistId: aid, albumId: bid, playlistId: pid };
  })();

  // ── View & navigation state ────────────────────────────────────────────────
  let tab: Tab = $state(_initHash.tab);
  let tracksView: ViewMode = $state('list');
  let albumsView: ViewMode = $state('grid');
  let artistsView: ViewMode = $state('grid');

  let artistsSortBy: ArtistSortBy = $state('name');
  let artistsSortDir: SortDirection = $state('asc');
  let albumsSortBy: AlbumSortBy = $state('title');
  let albumsSortDir: SortDirection = $state('asc');
  let tracksSortBy: TrackSortBy = $state('title');
  let tracksSortDir: SortDirection = $state('asc');

  let trackSearch = $state('');
  let trackFilter = $state<TrackFilter>('all');
  let albumSearch = $state('');
  let artistSearch = $state('');
  let playlistSearch = $state('');
  let playlistSource = $state('');
  let playlistOwner = $state('');

  let onTrackDisliked: ((id: number) => void) | null = null;

  // ── Global lightweight counts (never wiped to 0 on refresh/tab switch) ─────
  let counts: LibraryCountsDto = $state({
    tracks: 0,
    tracks_finalized: 0,
    needs_validation: 0,
    albums: 0,
    artists: 0,
    playlists: 0,
    liked: 0,
    disliked: 0,
  });
  let countsLoaded = $state(false);
  let countsFetchedAt = 0;
  let countsInFlight: Promise<void> | null = null;

  // ── Per-tab paginated state (normalized IDs backed by entityCache) ─────────
  let trackIds: number[] = $state([]);
  let tracksTotal = $state(0);
  let tracksPage = 0;
  let tracksLoaded = $state(false);
  let tracksLoading = $state(false);
  let tracksLoadingMore = $state(false);
  let tracksRevalidating = $state(false);
  let tracksError: string | null = $state(null);
  let tracksFetchedAt = 0;
  let tracksAbort: AbortController | null = null;
  let hiddenReviewMatches = $state(0);

  let albumIds: number[] = $state([]);
  let albumsTotal = $state(0);
  let albumsPage = 0;
  let albumsLoaded = $state(false);
  let albumsLoading = $state(false);
  let albumsLoadingMore = $state(false);
  let albumsRevalidating = $state(false);
  let albumsError: string | null = $state(null);
  let albumsFetchedAt = 0;
  let albumsAbort: AbortController | null = null;

  let artistIds: number[] = $state([]);
  let artistsTotal = $state(0);
  let artistsPage = 0;
  let artistsLoaded = $state(false);
  let artistsLoading = $state(false);
  let artistsLoadingMore = $state(false);
  let artistsRevalidating = $state(false);
  let artistsError: string | null = $state(null);
  let artistsFetchedAt = 0;
  let artistsAbort: AbortController | null = null;

  let playlistIds: number[] = $state([]);
  let playlistsTotal = $state(0);
  let playlistsPage = 0;
  let playlistsLoaded = $state(false);
  let playlistsLoading = $state(false);
  let playlistsLoadingMore = $state(false);
  let playlistsRevalidating = $state(false);
  let playlistsError: string | null = $state(null);
  let playlistsFetchedAt = 0;
  let playlistsAbort: AbortController | null = null;
  let playlistSources: string[] = $state([]);
  let playlistOwners: string[] = $state([]);
  let playlistHasUnknownOwner = $state(false);
  let playlistFiltersAbort: AbortController | null = null;

  // ── Drill-down state (artist / album / playlist) ───────────────────────────
  let drillArtistId: number | null = $state(_initHash.artistId);
  let drillAlbumId: number | null = $state(_initHash.albumId);
  let drillPlaylistId: number | null = $state(_initHash.playlistId);

  let drillArtistAlbumIds: number[] = $state([]);
  let drillArtistTrackIds: number[] = $state([]);
  let drillArtistLoading = $state(false);
  let drillArtistLoadedId: number | null = null;

  let drillAlbumTrackIds: number[] = $state([]);
  let drillAlbumLoading = $state(false);
  let drillAlbumLoadedId: number | null = null;

  let drillPlaylistTracks: PlaylistTrackDto[] = $state([]);
  let drillPlaylistTracksLoading = $state(false);
  let drillPlaylistTracksError: string | null = $state(null);

  // ── Global refresh state ───────────────────────────────────────────────────
  let refreshing = $state(false);
  let lastRefreshed: Date | null = $state(null);

  // ── Edit / batch / hover state ─────────────────────────────────────────────
  let editState: EditState = $state(null);
  let editSaving = $state(false);
  let aiCleaning = $state(false);
  let imageUploading = $state(false);
  let thumbnailFetching = $state(false);
  let trackDraft: UpdateTrackBody = $state({});
  let albumDraft: UpdateAlbumBody = $state({});
  let artistDraft: UpdateArtistBody = $state({});

  let batchFetchingArtists = $state(false);
  let batchFetchingAlbums = $state(false);
  let batchFetchResult: { count: number; skipped: number } | null = $state(null);

  let hoveredItem: HoveredItem = $state(null);

  // ── Selection / merge / on-demand similarity state ─────────────────────────
  let selectedArtistIds: Set<number> = $state(new Set());
  let mergePicking = $state(false);
  let mergeSaving = $state(false);
  let similarFilterActive = $state(false);
  let similarArtistIds: Set<number> = $state(new Set());
  let similarArtistsComputed = false;

  let selectedAlbumIds: Set<number> = $state(new Set());
  let albumMergePicking = $state(false);
  let albumMergeSaving = $state(false);
  let albumSimilarFilterActive = $state(false);
  let similarAlbumIds: Set<number> = $state(new Set());
  let similarAlbumsComputed = false;

  // ── Debounce timers (non-reactive) ─────────────────────────────────────────
  let trackSearchTimer: ReturnType<typeof setTimeout> | null = null;
  let albumSearchTimer: ReturnType<typeof setTimeout> | null = null;
  let artistSearchTimer: ReturnType<typeof setTimeout> | null = null;
  let playlistSearchTimer: ReturnType<typeof setTimeout> | null = null;

  // ── Derived lists (resolved live from entityCache) ─────────────────────────
  let tracks = $derived(
    trackIds
      .map((id) => entityCache.getTrack(id))
      .filter((t): t is LibraryTrackDto => t !== undefined),
  );
  let albums = $derived(
    albumIds
      .map((id) => entityCache.getAlbum(id))
      .filter((a): a is LibraryAlbumDto => a !== undefined),
  );
  let artists = $derived(
    artistIds
      .map((id) => entityCache.getArtist(id))
      .filter((a): a is LibraryArtistDto => a !== undefined),
  );
  let playlists = $derived(
    playlistIds
      .map((id) => entityCache.getPlaylist(id))
      .filter((p): p is LibraryPlaylistDto => p !== undefined),
  );

  let tracksHasMore = $derived(trackIds.length < tracksTotal);
  let albumsHasMore = $derived(albumIds.length < albumsTotal);
  let artistsHasMore = $derived(artistIds.length < artistsTotal);
  let playlistsHasMore = $derived(playlistIds.length < playlistsTotal);

  let drillArtist = $derived(
    drillArtistId != null ? (entityCache.getArtist(drillArtistId) ?? null) : null,
  );
  let drillAlbum = $derived(
    drillAlbumId != null ? (entityCache.getAlbum(drillAlbumId) ?? null) : null,
  );
  let drillPlaylist = $derived(
    drillPlaylistId != null ? (entityCache.getPlaylist(drillPlaylistId) ?? null) : null,
  );

  let artistAlbums = $derived(
    drillArtistAlbumIds
      .map((id) => entityCache.getAlbum(id))
      .filter((a): a is LibraryAlbumDto => a !== undefined),
  );
  let artistTracks = $derived(
    drillArtistTrackIds
      .map((id) => entityCache.getTrack(id))
      .filter((t): t is LibraryTrackDto => t !== undefined),
  );
  let albumTracks = $derived(
    drillAlbumTrackIds
      .map((id) => entityCache.getTrack(id))
      .filter((t): t is LibraryTrackDto => t !== undefined),
  );

  let artistTracksByAlbum = $derived.by(() => {
    if (!drillArtist) return [];
    type Group = { albumId: number | null; albumTitle: string | null; albumCover: string | null; tracks: LibraryTrackDto[] };
    const map = new Map<string, Group>();
    for (const t of artistTracks) {
      const key = t.album?.id != null ? String(t.album.id) : '__none__';
      if (!map.has(key)) map.set(key, { albumId: t.album?.id ?? null, albumTitle: t.album?.title ?? null, albumCover: null, tracks: [] });
      map.get(key)!.tracks.push(t);
    }
    const result: Group[] = [];
    for (const [, grp] of map) {
      const fullAlbum = grp.albumId != null ? entityCache.getAlbum(grp.albumId) : null;
      result.push({ ...grp, albumCover: fullAlbum?.cover ?? null });
    }
    result.sort((a, b) => {
      if (a.albumId === null) return 1;
      if (b.albumId === null) return -1;
      const aDate = entityCache.getAlbum(a.albumId)?.date ?? '';
      const bDate = entityCache.getAlbum(b.albumId)?.date ?? '';
      if (aDate !== bDate) return aDate < bDate ? -1 : 1;
      return (a.albumTitle ?? '') < (b.albumTitle ?? '') ? -1 : 1;
    });
    return result;
  });

  // Server already filters & sorts; `filtered*` getters stay as aliases for UI compatibility.
  let filteredTracks = $derived(tracks);
  let filteredAlbums = $derived(albums);
  let filteredArtists = $derived(artists);
  let filteredPlaylists = $derived(playlists);

  let needsReviewCount = $derived(counts.needs_validation);
  let likedTracks = $derived(tracks.filter((t) => t.rating === 'liked'));
  let dislikedTracks = $derived(tracks.filter((t) => t.rating === 'disliked'));

  // ── Counts loading (ultra-fast single SQLite round-trip) ───────────────────
  async function loadCounts(force = false): Promise<void> {
    if (!force && countsLoaded && Date.now() - countsFetchedAt < STALE_MS) return;
    if (countsInFlight) return countsInFlight;
    countsInFlight = (async () => {
      try {
        counts = await getLibraryCounts();
        countsLoaded = true;
        countsFetchedAt = Date.now();
      } catch {
        // Keep previous counts on transient network failure — never zero them out.
      } finally {
        countsInFlight = null;
      }
    })();
    return countsInFlight;
  }

  // ── Paginated loaders (SWR: never wipe existing rows!) ─────────────────────
  async function loadTracks(options: { reset?: boolean; background?: boolean } = {}) {
    const { reset = true, background = false } = options;
    if (reset) {
      tracksAbort?.abort();
      tracksAbort = new AbortController();
    }
    const signal = tracksAbort?.signal;
    const isInitial = !tracksLoaded && trackIds.length === 0;
    if (reset) {
      if (isInitial && !background) tracksLoading = true;
      else tracksRevalidating = true;
    } else {
      tracksLoadingMore = true;
    }
    tracksError = null;

    const targetPage = reset ? 1 : tracksPage + 1;
    const q = trackSearch.trim() || undefined;
    const apiFilter = mapTrackFilterToApi(trackFilter);

    try {
      const res = await getTracksPage({
        page: targetPage,
        pageSize: PAGE_SIZE,
        q,
        sortBy: tracksSortBy,
        sortDir: tracksSortDir,
        filter: apiFilter,
        signal,
      });
      if (signal?.aborted) return;
      entityCache.upsertTracks(res.items);
      const newIds = res.items.map((t) => t.id);
      if (reset) {
        trackIds = newIds;
      } else {
        const seen = new Set(trackIds);
        trackIds = [...trackIds, ...newIds.filter((id) => !seen.has(id))];
      }
      tracksTotal = res.total;
      tracksPage = res.page;
      tracksLoaded = true;
      tracksFetchedAt = Date.now();
      lastRefreshed = new Date();

      // Check if a search hides pending-review matches
      if (reset && q && trackFilter !== 'review' && counts.needs_validation > 0) {
        getTracksPage({ page: 1, pageSize: 1, q, filter: 'pending', signal })
          .then((r) => { if (!signal?.aborted) hiddenReviewMatches = r.total; })
          .catch(() => {});
      } else if (reset) {
        hiddenReviewMatches = 0;
      }
    } catch (e) {
      if (isAbortError(e)) return;
      tracksError = e instanceof Error ? e.message : String(e);
      tracksLoaded = true;
    } finally {
      if (!signal?.aborted) {
        tracksLoading = false;
        tracksLoadingMore = false;
        tracksRevalidating = false;
      }
    }
  }

  async function loadMoreTracks() {
    if (!tracksHasMore || tracksLoading || tracksLoadingMore) return;
    await loadTracks({ reset: false });
  }

  async function loadAlbums(options: { reset?: boolean; background?: boolean } = {}) {
    const { reset = true, background = false } = options;
    if (reset) {
      albumsAbort?.abort();
      albumsAbort = new AbortController();
    }
    const signal = albumsAbort?.signal;
    const isInitial = !albumsLoaded && albumIds.length === 0;
    if (reset) {
      if (isInitial && !background) albumsLoading = true;
      else albumsRevalidating = true;
    } else {
      albumsLoadingMore = true;
    }
    albumsError = null;

    const targetPage = reset ? 1 : albumsPage + 1;
    const q = albumSearch.trim() || undefined;

    try {
      const res = await getAlbumsPage({
        page: targetPage,
        pageSize: PAGE_SIZE,
        q,
        sortBy: albumsSortBy,
        sortDir: albumsSortDir,
        signal,
      });
      if (signal?.aborted) return;
      entityCache.upsertAlbums(res.items);
      const newIds = res.items.map((a) => a.id);
      if (reset) {
        albumIds = newIds;
      } else {
        const seen = new Set(albumIds);
        albumIds = [...albumIds, ...newIds.filter((id) => !seen.has(id))];
      }
      albumsTotal = res.total;
      albumsPage = res.page;
      albumsLoaded = true;
      albumsFetchedAt = Date.now();
      lastRefreshed = new Date();
    } catch (e) {
      if (isAbortError(e)) return;
      albumsError = e instanceof Error ? e.message : String(e);
      albumsLoaded = true;
    } finally {
      if (!signal?.aborted) {
        albumsLoading = false;
        albumsLoadingMore = false;
        albumsRevalidating = false;
      }
    }
  }

  async function loadMoreAlbums() {
    if (!albumsHasMore || albumsLoading || albumsLoadingMore) return;
    await loadAlbums({ reset: false });
  }

  async function loadArtists(options: { reset?: boolean; background?: boolean } = {}) {
    const { reset = true, background = false } = options;
    if (reset) {
      artistsAbort?.abort();
      artistsAbort = new AbortController();
    }
    const signal = artistsAbort?.signal;
    const isInitial = !artistsLoaded && artistIds.length === 0;
    if (reset) {
      if (isInitial && !background) artistsLoading = true;
      else artistsRevalidating = true;
    } else {
      artistsLoadingMore = true;
    }
    artistsError = null;

    const targetPage = reset ? 1 : artistsPage + 1;
    const q = artistSearch.trim() || undefined;

    try {
      const res = await getArtistsPage({
        page: targetPage,
        pageSize: PAGE_SIZE,
        q,
        sortBy: artistsSortBy,
        sortDir: artistsSortDir,
        signal,
      });
      if (signal?.aborted) return;
      entityCache.upsertArtists(res.items);
      const newIds = res.items.map((a) => a.id);
      if (reset) {
        artistIds = newIds;
      } else {
        const seen = new Set(artistIds);
        artistIds = [...artistIds, ...newIds.filter((id) => !seen.has(id))];
      }
      artistsTotal = res.total;
      artistsPage = res.page;
      artistsLoaded = true;
      artistsFetchedAt = Date.now();
      lastRefreshed = new Date();
    } catch (e) {
      if (isAbortError(e)) return;
      artistsError = e instanceof Error ? e.message : String(e);
      artistsLoaded = true;
    } finally {
      if (!signal?.aborted) {
        artistsLoading = false;
        artistsLoadingMore = false;
        artistsRevalidating = false;
      }
    }
  }

  async function loadMoreArtists() {
    if (!artistsHasMore || artistsLoading || artistsLoadingMore) return;
    await loadArtists({ reset: false });
  }

  async function loadPlaylistFilters() {
    playlistFiltersAbort?.abort();
    playlistFiltersAbort = new AbortController();
    const signal = playlistFiltersAbort.signal;
    try {
      const res = await getPlaylistFilters(playlistSource || undefined, signal);
      if (signal.aborted) return;
      playlistSources = res.sources;
      playlistOwners = res.owners;
      playlistHasUnknownOwner = res.has_unknown_owner;
    } catch {
      // Keep previous filter options on transient failure or abort.
    }
  }

  async function loadPlaylists(options: { reset?: boolean; background?: boolean } = {}) {
    const { reset = true, background = false } = options;
    if (reset) {
      playlistsAbort?.abort();
      playlistsAbort = new AbortController();
      void loadPlaylistFilters();
    }
    const signal = playlistsAbort?.signal;
    const isInitial = !playlistsLoaded && playlistIds.length === 0;
    if (reset) {
      if (isInitial && !background) playlistsLoading = true;
      else playlistsRevalidating = true;
    } else {
      playlistsLoadingMore = true;
    }
    playlistsError = null;

    const targetPage = reset ? 1 : playlistsPage + 1;
    const q = playlistSearch.trim() || undefined;
    const source = playlistSource || undefined;
    const owner = playlistOwner || undefined;

    try {
      const res = await getPlaylistsPage({
        page: targetPage,
        pageSize: PAGE_SIZE,
        q,
        source,
        owner,
        signal,
      });
      if (signal?.aborted) return;
      entityCache.upsertPlaylists(res.items);
      const newIds = res.items.map((p) => p.id);
      if (reset) {
        playlistIds = newIds;
      } else {
        const seen = new Set(playlistIds);
        playlistIds = [...playlistIds, ...newIds.filter((id) => !seen.has(id))];
      }
      playlistsTotal = res.total;
      playlistsPage = res.page;
      playlistsLoaded = true;
      playlistsFetchedAt = Date.now();
      lastRefreshed = new Date();
    } catch (e) {
      if (isAbortError(e)) return;
      playlistsError = e instanceof Error ? e.message : String(e);
      playlistsLoaded = true;
    } finally {
      if (!signal?.aborted) {
        playlistsLoading = false;
        playlistsLoadingMore = false;
        playlistsRevalidating = false;
      }
    }
  }

  async function loadMorePlaylists() {
    if (!playlistsHasMore || playlistsLoading || playlistsLoadingMore) return;
    await loadPlaylists({ reset: false });
  }

  // ── Drill-down loaders ─────────────────────────────────────────────────────
  async function loadDrillArtist(id: number, force = false) {
    if (!force && drillArtistLoadedId === id && !drillArtistLoading) return;
    drillArtistLoading = true;
    try {
      const [artistObj, aAlbums, aTracks] = await Promise.all([
        entityCache.getArtist(id) ? Promise.resolve(entityCache.getArtist(id)!) : getArtist(id),
        getArtistAlbums(id),
        getArtistTracks(id),
      ]);
      entityCache.upsertArtist(artistObj);
      entityCache.upsertAlbums(aAlbums);
      entityCache.upsertTracks(aTracks);
      if (drillArtistId === id) {
        drillArtistAlbumIds = aAlbums.map((a) => a.id);
        drillArtistTrackIds = aTracks.map((t) => t.id);
        drillArtistLoadedId = id;
      }
    } catch {
      // Keep any cached partial view
    } finally {
      drillArtistLoading = false;
    }
  }

  async function loadDrillAlbum(id: number, force = false) {
    if (!force && drillAlbumLoadedId === id && !drillAlbumLoading) return;
    drillAlbumLoading = true;
    try {
      const [albumObj, aTracks] = await Promise.all([
        entityCache.getAlbum(id) ? Promise.resolve(entityCache.getAlbum(id)!) : getAlbum(id),
        getAlbumTracks(id),
      ]);
      entityCache.upsertAlbum(albumObj);
      entityCache.upsertTracks(aTracks);
      if (drillAlbumId === id) {
        drillAlbumTrackIds = aTracks.map((t) => t.id);
        drillAlbumLoadedId = id;
      }
    } catch {
      // Keep any cached partial view
    } finally {
      drillAlbumLoading = false;
    }
  }

  async function loadDrillPlaylistTracks(id: number) {
    drillPlaylistTracksLoading = true;
    drillPlaylistTracksError = null;
    try {
      drillPlaylistTracks = await getPlaylistTracks(id);
    } catch (e) {
      drillPlaylistTracksError = e instanceof Error ? e.message : String(e);
    } finally {
      drillPlaylistTracksLoading = false;
    }
  }

  // ── On-demand similarity scan (uses lightweight /names endpoints) ──────────
  async function ensureSimilarArtists() {
    if (similarArtistsComputed) return;
    try {
      const pairs = await getArtistNames();
      const ids = new Set<number>();
      for (let i = 0; i < pairs.length; i++) {
        for (let j = i + 1; j < pairs.length; j++) {
          if (areSimilarArtistNames(pairs[i].name, pairs[j].name)) {
            ids.add(pairs[i].id);
            ids.add(pairs[j].id);
          }
        }
      }
      similarArtistIds = ids;
      similarArtistsComputed = true;
    } catch {
      // ignore
    }
  }

  async function ensureSimilarAlbums() {
    if (similarAlbumsComputed) return;
    try {
      const pairs = await getAlbumNames();
      const ids = new Set<number>();
      for (let i = 0; i < pairs.length; i++) {
        for (let j = i + 1; j < pairs.length; j++) {
          if (areSimilarAlbumNames(pairs[i].title, pairs[j].title)) {
            ids.add(pairs[i].id);
            ids.add(pairs[j].id);
          }
        }
      }
      similarAlbumIds = ids;
      similarAlbumsComputed = true;
    } catch {
      // ignore
    }
  }

  // ── SWR tab orchestration (0ms when fresh, background refresh when stale) ──
  function ensureTabLoaded(target: Tab = tab) {
    void loadCounts();
    const now = Date.now();
    if (target === 'all') {
      if (!playlistsLoaded) void loadPlaylists({ reset: true });
      else if (now - playlistsFetchedAt > STALE_MS) void loadPlaylists({ reset: true, background: true });
      if (!artistsLoaded) void loadArtists({ reset: true });
      else if (now - artistsFetchedAt > STALE_MS) void loadArtists({ reset: true, background: true });
      if (!albumsLoaded) void loadAlbums({ reset: true });
      else if (now - albumsFetchedAt > STALE_MS) void loadAlbums({ reset: true, background: true });
      if (!tracksLoaded) void loadTracks({ reset: true });
      else if (now - tracksFetchedAt > STALE_MS) void loadTracks({ reset: true, background: true });
    } else if (target === 'tracks') {
      if (!tracksLoaded) void loadTracks({ reset: true });
      else if (now - tracksFetchedAt > STALE_MS) void loadTracks({ reset: true, background: true });
    } else if (target === 'albums') {
      if (!albumsLoaded) void loadAlbums({ reset: true });
      else if (now - albumsFetchedAt > STALE_MS) void loadAlbums({ reset: true, background: true });
      if (drillAlbumId != null) void loadDrillAlbum(drillAlbumId);
    } else if (target === 'artists') {
      if (!artistsLoaded) void loadArtists({ reset: true });
      else if (now - artistsFetchedAt > STALE_MS) void loadArtists({ reset: true, background: true });
      if (drillArtistId != null) void loadDrillArtist(drillArtistId);
      if (drillAlbumId != null) void loadDrillAlbum(drillAlbumId);
    } else {
      if (!playlistsLoaded) void loadPlaylists({ reset: true });
      else if (now - playlistsFetchedAt > STALE_MS) void loadPlaylists({ reset: true, background: true });
      if (drillPlaylistId != null && drillPlaylistTracks.length === 0 && !drillPlaylistTracksLoading) {
        void loadDrillPlaylistTracks(drillPlaylistId);
      }
    }
  }

  function invalidateAll() {
    tracksFetchedAt = 0;
    albumsFetchedAt = 0;
    artistsFetchedAt = 0;
    playlistsFetchedAt = 0;
    countsFetchedAt = 0;
    similarArtistsComputed = false;
    similarAlbumsComputed = false;
  }

  /**
   * Non-destructive refresh: keeps existing lists & counts on screen while
   * revalidating counts + the active tab in the background, and marks other
   * tabs stale so they refresh lazily when visited.
   */
  async function loadAll(force = false) {
    if (refreshing) return;
    if (!force) {
      ensureTabLoaded(tab);
      return;
    }
    refreshing = true;
    invalidateAll();
    try {
      const jobs: Promise<unknown>[] = [loadCounts(true)];
      if (tab === 'all') {
        jobs.push(
          loadPlaylists({ reset: true, background: true }),
          loadArtists({ reset: true, background: true }),
          loadAlbums({ reset: true, background: true }),
          loadTracks({ reset: true, background: true }),
        );
      } else if (tab === 'tracks') jobs.push(loadTracks({ reset: true, background: true }));
      else if (tab === 'albums') jobs.push(loadAlbums({ reset: true, background: true }));
      else if (tab === 'artists') jobs.push(loadArtists({ reset: true, background: true }));
      else jobs.push(loadPlaylists({ reset: true, background: true }));

      if (drillArtistId != null) jobs.push(loadDrillArtist(drillArtistId, true));
      if (drillAlbumId != null) jobs.push(loadDrillAlbum(drillAlbumId, true));
      if (drillPlaylistId != null) jobs.push(loadDrillPlaylistTracks(drillPlaylistId));

      await Promise.all(jobs);
      lastRefreshed = new Date();
    } finally {
      refreshing = false;
    }
  }

  function handleRefresh() {
    void loadAll(true);
  }

  // ── URL navigation ─────────────────────────────────────────────────────────
  function buildHash(t: Tab, artistId?: number, albumId?: number, playlistId?: number): string {
    if (t === 'all') return '#all';
    if (t === 'artists') {
      if (artistId && albumId) return `#artists/${artistId}/album/${albumId}`;
      if (artistId) return `#artists/${artistId}`;
      return '#artists';
    }
    if (t === 'albums') { if (albumId) return `#albums/${albumId}`; return '#albums'; }
    if (t === 'playlists') { if (playlistId) return `#playlists/${playlistId}`; return '#playlists'; }
    return '#tracks';
  }

  function navigate(t: Tab, artistId?: number, albumId?: number, playlistId?: number) {
    const h = buildHash(t, artistId, albumId, playlistId);
    if (location.hash !== h) history.pushState(null, '', h);
    tab = t;
    drillArtistId = artistId ?? null;
    drillAlbumId = albumId ?? null;
    drillPlaylistId = playlistId ?? null;
    editState = null;
    ensureTabLoaded(t);
  }

  function applyHash() {
    editState = null;
    const raw = location.hash.replace('#', '');
    if (!raw) {
      const def = defaultTab();
      tab = def; drillArtistId = null; drillAlbumId = null; drillPlaylistId = null;
      ensureTabLoaded(def);
      return;
    }
    const p = raw.split('/');
    const t = (['all', 'artists', 'albums', 'tracks', 'playlists'] as const).find(x => x === p[0]) ?? defaultTab();
    if (t === 'all') {
      tab = 'all'; drillArtistId = null; drillAlbumId = null; drillPlaylistId = null;
    } else if (t === 'tracks') {
      tab = 'tracks'; drillArtistId = null; drillAlbumId = null; drillPlaylistId = null;
    } else if (t === 'playlists') {
      tab = 'playlists'; drillArtistId = null; drillAlbumId = null;
      drillPlaylistId = p[1] ? (parseInt(p[1]) || null) : null;
    } else if (t === 'albums') {
      tab = 'albums'; drillArtistId = null;
      drillAlbumId = p[1] ? (parseInt(p[1]) || null) : null; drillPlaylistId = null;
    } else {
      tab = 'artists';
      drillArtistId = p[1] ? (parseInt(p[1]) || null) : null;
      drillAlbumId = (p[2] === 'album' && p[3]) ? (parseInt(p[3]) || null) : null;
      drillPlaylistId = null;
    }
    ensureTabLoaded(t);
  }

  function switchTab(t: Tab) { navigate(t); clearArtistSelection(); clearAlbumSelection(); }
  function clearDrill() { navigate(tab); }

  function drillIntoArtist(a: LibraryArtistDto) {
    entityCache.upsertArtist(a);
    navigate('artists', a.id);
  }
  function drillIntoAlbum(album: LibraryAlbumDto) {
    entityCache.upsertAlbum(album);
    if (tab === 'albums') navigate('albums', undefined, album.id);
    else navigate('artists', drillArtistId ?? undefined, album.id);
  }
  function backToArtist() { if (drillArtistId) navigate('artists', drillArtistId); }
  function backToRoot() { navigate(tab); }
  function drillIntoPlaylist(p: LibraryPlaylistDto) {
    entityCache.upsertPlaylist(p);
    drillPlaylistTracks = [];
    navigate('playlists', undefined, undefined, p.id);
    void loadDrillPlaylistTracks(p.id);
  }

  // ── Search / Sort / Filter setters (trigger server queries cleanly) ────────
  function setTrackSearch(v: string) {
    trackSearch = v;
    if (trackSearchTimer) clearTimeout(trackSearchTimer);
    trackSearchTimer = setTimeout(() => { void loadTracks({ reset: true, background: true }); }, SEARCH_DEBOUNCE_MS);
  }
  function setTrackFilter(v: TrackFilter) {
    if (trackFilter === v) return;
    trackFilter = v;
    void loadTracks({ reset: true, background: true });
  }
  function setTracksSortBy(v: TrackSortBy) {
    if (tracksSortBy === v) return;
    tracksSortBy = v;
    void loadTracks({ reset: true, background: true });
  }
  function setTracksSortDir(v: SortDirection) {
    if (tracksSortDir === v) return;
    tracksSortDir = v;
    void loadTracks({ reset: true, background: true });
  }

  function setAlbumSearch(v: string) {
    albumSearch = v;
    if (albumSearchTimer) clearTimeout(albumSearchTimer);
    albumSearchTimer = setTimeout(() => { void loadAlbums({ reset: true, background: true }); }, SEARCH_DEBOUNCE_MS);
  }
  function setAlbumsSortBy(v: AlbumSortBy) {
    if (albumsSortBy === v) return;
    albumsSortBy = v;
    void loadAlbums({ reset: true, background: true });
  }
  function setAlbumsSortDir(v: SortDirection) {
    if (albumsSortDir === v) return;
    albumsSortDir = v;
    void loadAlbums({ reset: true, background: true });
  }

  function setArtistSearch(v: string) {
    artistSearch = v;
    if (artistSearchTimer) clearTimeout(artistSearchTimer);
    artistSearchTimer = setTimeout(() => { void loadArtists({ reset: true, background: true }); }, SEARCH_DEBOUNCE_MS);
  }
  function setArtistsSortBy(v: ArtistSortBy) {
    if (artistsSortBy === v) return;
    artistsSortBy = v;
    void loadArtists({ reset: true, background: true });
  }
  function setArtistsSortDir(v: SortDirection) {
    if (artistsSortDir === v) return;
    artistsSortDir = v;
    void loadArtists({ reset: true, background: true });
  }

  function setPlaylistSearch(v: string) {
    playlistSearch = v;
    if (playlistSearchTimer) clearTimeout(playlistSearchTimer);
    playlistSearchTimer = setTimeout(() => { void loadPlaylists({ reset: true, background: true }); }, SEARCH_DEBOUNCE_MS);
  }
  function setPlaylistSource(v: string) {
    if (playlistSource === v) return;
    playlistSource = v;
    playlistOwner = '';
    void loadPlaylists({ reset: true, background: true });
  }
  function setPlaylistOwner(v: string) {
    if (playlistOwner === v) return;
    playlistOwner = v;
    void loadPlaylists({ reset: true, background: true });
  }

  // ── Edit helpers ───────────────────────────────────────────────────────────
  function startEditTrack(t: LibraryTrackDto) {
    trackDraft = {
      title: t.title, artists: t.artists.map(a => a.name),
      album_title: t.album?.title ?? undefined, genre: t.genre ?? undefined,
      date: t.date ?? undefined, track_number: t.track_number ?? undefined,
      disc_number: t.disc_number ?? undefined, label: t.label ?? undefined,
      cover: t.cover ?? undefined,
    };
    editState = { type: 'track', item: t };
  }
  function startEditAlbum(a: LibraryAlbumDto) {
    albumDraft = { title: a.title, date: a.date ?? undefined, cover: a.cover ?? undefined };
    editState = { type: 'album', item: a };
  }
  function startEditArtist(a: LibraryArtistDto) {
    artistDraft = { name: a.name, icon: a.icon ?? undefined };
    editState = { type: 'artist', item: a };
  }
  function openEditForHovered() {
    if (!hoveredItem) return;
    if (hoveredItem.type === 'track') { const t = entityCache.getTrack(hoveredItem.id); if (t) startEditTrack(t); }
    else if (hoveredItem.type === 'album') { const a = entityCache.getAlbum(hoveredItem.id); if (a) startEditAlbum(a); }
    else { const a = entityCache.getArtist(hoveredItem.id); if (a) startEditArtist(a); }
  }
  async function saveEdit() {
    if (!editState) return;
    const state = editState;
    editSaving = true;
    try {
      if (state.type === 'track') {
        const updated = await updateTrack(state.item.id, trackDraft);
        entityCache.upsertTrack(updated);
      } else if (state.type === 'album') {
        const updated = await updateAlbum(state.item.id, albumDraft);
        entityCache.upsertAlbum(updated);
      } else {
        const updated = await updateArtist(state.item.id, artistDraft);
        entityCache.upsertArtist(updated);
      }
      editState = null;
    } catch (err) {
      void alertMessage(err instanceof Error ? err.message : String(err));
    } finally { editSaving = false; }
  }

  async function aiCleanTrack() {
    if (!editState || editState.type !== 'track') return;
    aiCleaning = true;
    try {
      const cleaned = await cleanTrackWithAI(editState.item.id, {
        title: trackDraft.title ?? editState.item.title,
        artists: trackDraft.artists ?? editState.item.artists.map((a) => a.name),
      });
      trackDraft.title = cleaned.title;
      trackDraft.artists = cleaned.artists;
    } catch (err) {
      void alertMessage(err instanceof Error ? err.message : String(err));
    } finally {
      aiCleaning = false;
    }
  }

  // ── Image upload & thumbnail fetch ─────────────────────────────────────────
  async function uploadImage(file: File) {
    if (!editState) return;
    const state = editState;
    imageUploading = true;
    try {
      if (state.type === 'artist') {
        const { url } = await uploadArtistImage(state.item.id, file);
        const updated = { ...state.item, icon: url };
        entityCache.upsertArtist(updated);
        editState = { type: 'artist', item: updated };
        artistDraft.icon = url;
      } else if (state.type === 'album') {
        const { url } = await uploadAlbumImage(state.item.id, file);
        const updated = { ...state.item, cover: url };
        entityCache.upsertAlbum(updated);
        editState = { type: 'album', item: updated };
        albumDraft.cover = url;
      } else {
        const { url } = await uploadTrackImage(state.item.id, file);
        const updated = { ...state.item, cover: url };
        entityCache.upsertTrack(updated);
        editState = { type: 'track', item: updated };
        trackDraft.cover = url;
      }
    } catch (err) {
      void alertMessage(err instanceof Error ? err.message : String(err));
    } finally {
      imageUploading = false;
    }
  }

  async function fetchThumbnailFromReferences() {
    if (!editState) return;
    const state = editState;
    thumbnailFetching = true;
    try {
      if (state.type === 'artist') {
        const { url } = await fetchArtistIconFromReferences(state.item.id);
        const updated = { ...state.item, icon: url };
        entityCache.upsertArtist(updated);
        editState = { type: 'artist', item: updated };
        artistDraft.icon = url;
      } else if (state.type === 'album') {
        const { url } = await fetchAlbumCoverFromReferences(state.item.id);
        const updated = { ...state.item, cover: url };
        entityCache.upsertAlbum(updated);
        editState = { type: 'album', item: updated };
        albumDraft.cover = url;
      }
    } catch (err) {
      void alertMessage(err instanceof Error ? err.message : String(err));
    } finally {
      thumbnailFetching = false;
    }
  }

  async function batchFetchArtistIconsAction() {
    batchFetchingArtists = true;
    batchFetchResult = null;
    try {
      const result = await batchFetchArtistIcons();
      batchFetchResult = result;
      await loadArtists({ reset: true, background: true });
    } catch (err) {
      void alertMessage(err instanceof Error ? err.message : String(err));
    } finally {
      batchFetchingArtists = false;
    }
  }

  async function batchFetchAlbumCoversAction() {
    batchFetchingAlbums = true;
    batchFetchResult = null;
    try {
      const result = await batchFetchAlbumCovers();
      batchFetchResult = result;
      await loadAlbums({ reset: true, background: true });
    } catch (err) {
      void alertMessage(err instanceof Error ? err.message : String(err));
    } finally {
      batchFetchingAlbums = false;
    }
  }

  // ── Rating & Delete handlers ───────────────────────────────────────────────
  async function setRating(track: LibraryTrackDto, rating: TrackRating | null) {
    const prev = track.rating;
    const updated = { ...track, rating };
    entityCache.upsertTrack(updated);
    // Optimistically adjust aggregate counts
    if (prev === 'liked') counts.liked = Math.max(0, counts.liked - 1);
    if (prev === 'disliked') counts.disliked = Math.max(0, counts.disliked - 1);
    if (rating === 'liked') counts.liked += 1;
    if (rating === 'disliked') counts.disliked += 1;

    if (rating === 'disliked') onTrackDisliked?.(track.id);
    try {
      const serverTrack = await setTrackRating(track.id, rating);
      entityCache.upsertTrack(serverTrack);
    } catch (e) {
      entityCache.upsertTrack({ ...track, rating: prev });
      void loadCounts(true);
      void alertMessage(e instanceof Error ? e.message : String(e));
    }
  }

  async function handleDeleteTrack(id: number) {
    if (!await confirmAction({ title: 'Delete track', message: 'Delete this track from the library?', confirmLabel: 'Delete', danger: true })) return;
    try {
      await deleteTrack(id);
      entityCache.removeTrack(id);
      trackIds = trackIds.filter((x) => x !== id);
      drillArtistTrackIds = drillArtistTrackIds.filter((x) => x !== id);
      drillAlbumTrackIds = drillAlbumTrackIds.filter((x) => x !== id);
      tracksTotal = Math.max(0, tracksTotal - 1);
      void loadCounts(true);
    } catch (e) { void alertMessage(e instanceof Error ? e.message : String(e)); }
  }

  async function handleDeleteAlbum(id: number) {
    if (!await confirmAction({ title: 'Delete album', message: 'Delete this album? Tracks will remain but lose their album association.', confirmLabel: 'Delete', danger: true })) return;
    try {
      await deleteAlbum(id);
      entityCache.removeAlbum(id);
      albumIds = albumIds.filter((x) => x !== id);
      drillArtistAlbumIds = drillArtistAlbumIds.filter((x) => x !== id);
      albumsTotal = Math.max(0, albumsTotal - 1);
      if (drillAlbumId === id) navigate(tab, drillArtistId ?? undefined);
      void loadCounts(true);
    } catch (e) { void alertMessage(e instanceof Error ? e.message : String(e)); }
  }

  async function handleDeleteArtist(id: number) {
    if (!await confirmAction({ title: 'Delete artist', message: 'Delete this artist?', confirmLabel: 'Delete', danger: true })) return;
    try {
      await deleteArtist(id);
      entityCache.removeArtist(id);
      artistIds = artistIds.filter((x) => x !== id);
      artistsTotal = Math.max(0, artistsTotal - 1);
      if (drillArtistId === id) navigate('artists');
      void loadCounts(true);
    } catch (e) { void alertMessage(e instanceof Error ? e.message : String(e)); }
  }

  async function handleDeletePlaylist(id: number) {
    if (!await confirmAction({ title: 'Delete playlist', message: 'Delete this playlist?', confirmLabel: 'Delete', danger: true })) return;
    const deleteTracks = await confirmAction({
      title: 'Delete playlist tracks?',
      message: 'Also delete the tracks that belong to this playlist?',
      confirmLabel: 'Delete playlist & tracks',
      cancelLabel: 'Keep tracks',
      danger: true,
    });
    try {
      await deletePlaylist(id, deleteTracks);
      entityCache.removePlaylist(id);
      playlistIds = playlistIds.filter((x) => x !== id);
      playlistsTotal = Math.max(0, playlistsTotal - 1);
      if (drillPlaylistId === id) navigate('playlists');
      if (deleteTracks) invalidateAll();
      void loadCounts(true);
    } catch (e) { void alertMessage(e instanceof Error ? e.message : String(e)); }
  }

  // ── Artist selection / merge ───────────────────────────────────────────────
  function toggleArtistSelection(id: number) {
    const next = new Set(selectedArtistIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selectedArtistIds = next;
    if (selectedArtistIds.size < 2) mergePicking = false;
  }
  function clearArtistSelection() {
    selectedArtistIds = new Set();
    mergePicking = false;
  }
  function startMergePicking() {
    if (selectedArtistIds.size >= 2) mergePicking = true;
  }
  function cancelMergePicking() { mergePicking = false; }
  async function pickMergeTarget(targetId: number) {
    if (!mergePicking || !selectedArtistIds.has(targetId)) return;
    const sourceIds = [...selectedArtistIds].filter(id => id !== targetId);
    const targetName = entityCache.getArtist(targetId)?.name ?? String(targetId);
    const sourceNames = sourceIds.map(id => entityCache.getArtist(id)?.name ?? String(id)).join(', ');
    if (!await confirmAction({ title: 'Merge artists', message: `Merge "${sourceNames}" into "${targetName}"?\n\nThis cannot be undone.`, confirmLabel: 'Merge', danger: true })) return;
    mergeSaving = true;
    try {
      const updated = await mergeArtists(sourceIds, targetId);
      for (const sid of sourceIds) entityCache.removeArtist(sid);
      entityCache.upsertArtist(updated);
      artistIds = artistIds.filter((id) => !sourceIds.includes(id));
      artistsTotal = Math.max(0, artistsTotal - sourceIds.length);
      similarArtistsComputed = false;
      clearArtistSelection();
      void loadCounts(true);
    } catch (e) {
      void alertMessage(e instanceof Error ? e.message : String(e));
    } finally {
      mergeSaving = false;
    }
  }

  // ── Album selection / merge ────────────────────────────────────────────────
  function toggleAlbumSelection(id: number) {
    const next = new Set(selectedAlbumIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selectedAlbumIds = next;
    if (selectedAlbumIds.size < 2) albumMergePicking = false;
  }
  function clearAlbumSelection() {
    selectedAlbumIds = new Set();
    albumMergePicking = false;
  }
  function startAlbumMergePicking() {
    if (selectedAlbumIds.size >= 2) albumMergePicking = true;
  }
  function cancelAlbumMergePicking() { albumMergePicking = false; }
  async function pickAlbumMergeTarget(targetId: number) {
    if (!albumMergePicking || !selectedAlbumIds.has(targetId)) return;
    const sourceIds = [...selectedAlbumIds].filter(id => id !== targetId);
    const targetTitle = entityCache.getAlbum(targetId)?.title ?? String(targetId);
    const sourceTitles = sourceIds.map(id => entityCache.getAlbum(id)?.title ?? String(id)).join(', ');
    if (!await confirmAction({ title: 'Merge albums', message: `Merge "${sourceTitles}" into "${targetTitle}"?\n\nThis cannot be undone.`, confirmLabel: 'Merge', danger: true })) return;
    albumMergeSaving = true;
    try {
      const updated = await mergeAlbums(sourceIds, targetId);
      for (const sid of sourceIds) entityCache.removeAlbum(sid);
      entityCache.upsertAlbum(updated);
      albumIds = albumIds.filter((id) => !sourceIds.includes(id));
      albumsTotal = Math.max(0, albumsTotal - sourceIds.length);
      similarAlbumsComputed = false;
      clearAlbumSelection();
      void loadCounts(true);
    } catch (e) {
      void alertMessage(e instanceof Error ? e.message : String(e));
    } finally {
      albumMergeSaving = false;
    }
  }

  // ── Reference helpers ──────────────────────────────────────────────────────
  async function addReference(
    entity: 'tracks' | 'albums' | 'artists',
    id: number,
    body: AddReferenceBody,
  ): Promise<void> {
    const updatedRefs = await addEntityReference(entity, id, body);
    _applyRefUpdate(entity, id, updatedRefs);
  }

  async function deleteReference(
    entity: 'tracks' | 'albums' | 'artists',
    entityId: number,
    ref: ReferenceDto,
  ): Promise<void> {
    if (ref.id == null) return;
    await deleteEntityReference(entity, entityId, ref.id);
    const existing = entity === 'tracks'
      ? entityCache.getTrack(entityId)?.references
      : entity === 'albums'
        ? entityCache.getAlbum(entityId)?.references
        : entityCache.getArtist(entityId)?.references;
    const updatedRefs = (existing ?? []).filter((r) => r.id !== ref.id);
    _applyRefUpdate(entity, entityId, updatedRefs);
  }

  function _applyRefUpdate(
    entity: 'tracks' | 'albums' | 'artists',
    id: number,
    refs: ReferenceDto[],
  ): void {
    if (entity === 'tracks') {
      const cur = entityCache.getTrack(id);
      if (cur) entityCache.upsertTrack({ ...cur, references: refs });
      if (editState?.type === 'track' && editState.item.id === id) {
        editState = { ...editState, item: { ...editState.item, references: refs } };
      }
    } else if (entity === 'albums') {
      const cur = entityCache.getAlbum(id);
      if (cur) entityCache.upsertAlbum({ ...cur, references: refs });
      if (editState?.type === 'album' && editState.item.id === id) {
        editState = { ...editState, item: { ...editState.item, references: refs } };
      }
    } else {
      const cur = entityCache.getArtist(id);
      if (cur) entityCache.upsertArtist({ ...cur, references: refs });
      if (editState?.type === 'artist' && editState.item.id === id) {
        editState = { ...editState, item: { ...editState.item, references: refs } };
      }
    }
  }

  // ── Utilities ──────────────────────────────────────────────────────────────
  function fmtDuration(secs: number | null): string {
    if (secs == null) return '\u2014';
    const m = Math.floor(secs / 60);
    const s = secs % 60;
    return `${m}:${String(s).padStart(2, '0')}`;
  }
  function isRemote(url: string | null | undefined): boolean {
    return url != null && (url.startsWith('http://') || url.startsWith('https://'));
  }
  function getCachedTrack(id: number): LibraryTrackDto | undefined {
    return entityCache.getTrack(id);
  }

  // ── Public API ─────────────────────────────────────────────────────────────
  return {
    get tab() { return tab; },
    get tracksView() { return tracksView; }, set tracksView(v: ViewMode) { tracksView = v; },
    get albumsView() { return albumsView; }, set albumsView(v: ViewMode) { albumsView = v; },
    get artistsView() { return artistsView; }, set artistsView(v: ViewMode) { artistsView = v; },

    get counts() { return counts; },
    get countsLoaded() { return countsLoaded; },

    get artistsSortBy() { return artistsSortBy; }, set artistsSortBy(v: ArtistSortBy) { setArtistsSortBy(v); },
    get artistsSortDir() { return artistsSortDir; }, set artistsSortDir(v: SortDirection) { setArtistsSortDir(v); },
    get albumsSortBy() { return albumsSortBy; }, set albumsSortBy(v: AlbumSortBy) { setAlbumsSortBy(v); },
    get albumsSortDir() { return albumsSortDir; }, set albumsSortDir(v: SortDirection) { setAlbumsSortDir(v); },
    get tracksSortBy() { return tracksSortBy; }, set tracksSortBy(v: TrackSortBy) { setTracksSortBy(v); },
    get tracksSortDir() { return tracksSortDir; }, set tracksSortDir(v: SortDirection) { setTracksSortDir(v); },

    get tracks() { return tracks; },
    get tracksTotal() { return tracksTotal; },
    get tracksHasMore() { return tracksHasMore; },
    get tracksLoaded() { return tracksLoaded; },
    get tracksLoading() { return tracksLoading; },
    get tracksLoadingMore() { return tracksLoadingMore; },
    get tracksRevalidating() { return tracksRevalidating; },
    get tracksError() { return tracksError; },

    get albums() { return albums; },
    get albumsTotal() { return albumsTotal; },
    get albumsHasMore() { return albumsHasMore; },
    get albumsLoaded() { return albumsLoaded; },
    get albumsLoading() { return albumsLoading; },
    get albumsLoadingMore() { return albumsLoadingMore; },
    get albumsRevalidating() { return albumsRevalidating; },
    get albumsError() { return albumsError; },

    get artists() { return artists; },
    get artistsTotal() { return artistsTotal; },
    get artistsHasMore() { return artistsHasMore; },
    get artistsLoaded() { return artistsLoaded; },
    get artistsLoading() { return artistsLoading; },
    get artistsLoadingMore() { return artistsLoadingMore; },
    get artistsRevalidating() { return artistsRevalidating; },
    get artistsError() { return artistsError; },

    get playlists() { return playlists; },
    get playlistsTotal() { return playlistsTotal; },
    get playlistsHasMore() { return playlistsHasMore; },
    get playlistsLoaded() { return playlistsLoaded; },
    get playlistsLoading() { return playlistsLoading; },
    get playlistsLoadingMore() { return playlistsLoadingMore; },
    get playlistsRevalidating() { return playlistsRevalidating; },
    get playlistsError() { return playlistsError; },

    get drillPlaylistId() { return drillPlaylistId; },
    get drillPlaylist() { return drillPlaylist; },
    get drillPlaylistTracks() { return drillPlaylistTracks; },
    get drillPlaylistTracksLoading() { return drillPlaylistTracksLoading; },
    get drillPlaylistTracksError() { return drillPlaylistTracksError; },
    get drillArtistLoading() { return drillArtistLoading; },
    get drillAlbumLoading() { return drillAlbumLoading; },

    get trackSearch() { return trackSearch; }, set trackSearch(v: string) { setTrackSearch(v); },
    get trackFilter() { return trackFilter; }, set trackFilter(v: TrackFilter) { setTrackFilter(v); },
    get albumSearch() { return albumSearch; }, set albumSearch(v: string) { setAlbumSearch(v); },
    get artistSearch() { return artistSearch; }, set artistSearch(v: string) { setArtistSearch(v); },
    get playlistSearch() { return playlistSearch; }, set playlistSearch(v: string) { setPlaylistSearch(v); },
    get playlistSource() { return playlistSource; }, set playlistSource(v: string) { setPlaylistSource(v); },
    get playlistOwner() { return playlistOwner; }, set playlistOwner(v: string) { setPlaylistOwner(v); },
    get playlistSources() { return playlistSources; },
    get playlistOwners() { return playlistOwners; },
    get playlistHasUnknownOwner() { return playlistHasUnknownOwner; },

    get drillArtistId() { return drillArtistId; },
    get drillAlbumId() { return drillAlbumId; },
    get drillArtist() { return drillArtist; },
    get drillAlbum() { return drillAlbum; },
    get artistAlbums() { return artistAlbums; },
    get artistTracks() { return artistTracks; },
    get albumTracks() { return albumTracks; },
    get artistTracksByAlbum() { return artistTracksByAlbum; },
    get filteredTracks() { return filteredTracks; },
    set onTrackDisliked(fn: ((id: number) => void) | null) { onTrackDisliked = fn; },
    get needsReviewCount() { return needsReviewCount; },
    get hiddenReviewMatches() { return hiddenReviewMatches; },
    get likedTracks() { return likedTracks; },
    get dislikedTracks() { return dislikedTracks; },
    setRating,
    get filteredAlbums() { return filteredAlbums; },
    get filteredArtists() { return filteredArtists; },
    get filteredPlaylists() { return filteredPlaylists; },

    get editState() { return editState; }, set editState(v: EditState) { editState = v; },
    get editSaving() { return editSaving; },
    get aiCleaning() { return aiCleaning; },
    get imageUploading() { return imageUploading; },
    get thumbnailFetching() { return thumbnailFetching; },
    get trackDraft() { return trackDraft; },
    get albumDraft() { return albumDraft; },
    get artistDraft() { return artistDraft; },

    get batchFetchingArtists() { return batchFetchingArtists; },
    get batchFetchingAlbums() { return batchFetchingAlbums; },
    get batchFetchResult() { return batchFetchResult; },

    get hoveredItem() { return hoveredItem; }, set hoveredItem(v: HoveredItem) { hoveredItem = v; },

    get selectedArtistIds() { return selectedArtistIds; },
    get mergePicking() { return mergePicking; },
    get mergeSaving() { return mergeSaving; },
    get similarFilterActive() { return similarFilterActive; },
    set similarFilterActive(v: boolean) {
      similarFilterActive = v;
      if (v) void ensureSimilarArtists();
    },
    get similarArtistIds() { return similarArtistIds; },

    get selectedAlbumIds() { return selectedAlbumIds; },
    get albumMergePicking() { return albumMergePicking; },
    get albumMergeSaving() { return albumMergeSaving; },
    get albumSimilarFilterActive() { return albumSimilarFilterActive; },
    set albumSimilarFilterActive(v: boolean) {
      albumSimilarFilterActive = v;
      if (v) void ensureSimilarAlbums();
    },
    get similarAlbumIds() { return similarAlbumIds; },

    get refreshing() { return refreshing; },
    get lastRefreshed() { return lastRefreshed; },

    navigate, applyHash, switchTab, clearDrill, handleRefresh, loadAll,
    ensureTabLoaded, invalidateAll, loadCounts,
    drillIntoArtist, drillIntoAlbum, backToArtist, backToRoot,
    drillIntoPlaylist,
    loadTracks, loadMoreTracks,
    loadAlbums, loadMoreAlbums,
    loadArtists, loadMoreArtists,
    loadPlaylists, loadMorePlaylists,
    startEditTrack, startEditAlbum, startEditArtist,
    openEditForHovered, saveEdit, uploadImage, fetchThumbnailFromReferences,
    aiCleanTrack,
    batchFetchArtistIconsAction, batchFetchAlbumCoversAction,
    handleDeleteTrack, handleDeleteAlbum, handleDeleteArtist, handleDeletePlaylist,
    toggleArtistSelection, clearArtistSelection, startMergePicking, cancelMergePicking, pickMergeTarget,
    toggleAlbumSelection, clearAlbumSelection, startAlbumMergePicking, cancelAlbumMergePicking, pickAlbumMergeTarget,
    fmtDuration, isRemote, getCachedTrack,
    addReference, deleteReference,
  };
}

export const lib = createLibraryStore();
